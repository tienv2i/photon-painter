mod matting;
mod models;

use image::{GrayImage, RgbImage, imageops::FilterType};
use painter_plugin_api::{
    API_VERSION, JobProgress, MODEL_OPERATION_DELETE, MODEL_OPERATION_SETTING, MODEL_STATUS_ACTION,
    Request, Response, Settings, pixel_count,
};
use std::{
    error::Error,
    fs,
    io::{self, BufRead, Write},
    path::Path,
};
use tract_onnx::prelude::*;

type Result<T> = std::result::Result<T, Box<dyn Error>>;

pub(crate) const DOWNLOAD_ACTION: &str = "download-model";

struct Worker {
    model: Option<(models::Model, std::sync::Arc<TypedRunnableModel>)>,
}

impl Worker {
    fn prepare(
        &mut self,
        settings: &Settings,
        progress: &mut impl FnMut(JobProgress) -> Result<()>,
    ) -> Result<()> {
        let selected = models::selected(settings)?;
        if self
            .model
            .as_ref()
            .is_some_and(|(model, _)| model.id == selected.id)
        {
            return Ok(());
        }
        self.model = None;
        progress(JobProgress::Loading)?;
        let path = selected.local_weights(settings, progress)?;
        progress(JobProgress::Loading)?;
        if selected.family == models::Family::VitMatte {
            // ViTMatte alone cannot cut out a subject; it only refines an existing alpha,
            // so `coarse_mask` seeds the trimap from the input alpha instead.
            return Ok(());
        }
        let (size, _, _) = selected.family.input();
        let model = tract_onnx::onnx()
            .model_for_path(path)?
            .with_input_fact(0, f32::fact([1, 3, size as usize, size as usize]).into())?
            .into_optimized()?
            .into_runnable()?;
        self.model = Some((selected, model));
        Ok(())
    }

    /// Decode the RGBA worker input into RGB plus the existing alpha channel.
    fn read_input(&self, width: u32, height: u32, input: &Path) -> Result<(RgbImage, GrayImage)> {
        let count = pixel_count(width, height).ok_or("Unsupported image dimensions")?;
        if fs::metadata(input)?.len() != (count * 4) as u64 {
            return Err("Invalid RGBA input length".into());
        }
        let rgba = fs::read(input)?;
        let rgb = rgba
            .as_chunks::<4>()
            .0
            .iter()
            .flat_map(|pixel| pixel[..3].iter().copied())
            .collect();
        let alpha = rgba
            .as_chunks::<4>()
            .0
            .iter()
            .map(|pixel| pixel[3])
            .collect();
        Ok((
            RgbImage::from_raw(width, height, rgb).ok_or("Invalid RGB image")?,
            GrayImage::from_raw(width, height, alpha).ok_or("Invalid alpha channel")?,
        ))
    }

    /// Run the selected foreground model: a segmentation network (U²-Net family,
    /// BiRefNet) or a ViTMatte trimap refiner.
    fn coarse_mask(
        &mut self,
        width: u32,
        height: u32,
        rgb: &RgbImage,
        settings: &Settings,
        progress: &mut impl FnMut(JobProgress) -> Result<()>,
    ) -> Result<GrayImage> {
        self.prepare(settings, progress)?;
        progress(JobProgress::Processing)?;
        let (model, runtime) = self.model.as_ref().ok_or("Model is unavailable")?;
        let (size, mean, deviation) = model.family.input();
        let resized = image::imageops::resize(rgb, size, size, FilterType::Lanczos3);
        let peak = f32::from(*resized.as_raw().iter().max().unwrap_or(&1)).max(1.0);
        let input: Vec<f32> = (0..3)
            .flat_map(|channel| {
                resized.pixels().map(move |pixel| {
                    (f32::from(pixel[channel]) / peak - mean[channel]) / deviation[channel]
                })
            })
            .collect();

        let tensor = Tensor::from_shape(&[1, 3, size as usize, size as usize], &input)?;
        let output = runtime.run(tvec!(tensor.into()))?;
        let mask = output.first().ok_or("Model returned no mask")?;
        let [1, channels, rows, cols] = mask.shape() else {
            return Err("Expected a batch of one NCHW mask".into());
        };
        if *channels == 0 || *rows == 0 || *cols == 0 {
            return Err("Model returned an empty mask".into());
        }
        let view = mask.view();
        let score = view.as_slice::<f32>()?;
        let score = score.get(..rows * cols).ok_or("Invalid mask tensor")?;
        let (mut low, mut high) = (f32::INFINITY, f32::NEG_INFINITY);
        for &value in score {
            if !value.is_finite() {
                return Err("Model produced a non-finite mask".into());
            }
            let value = model.family.score(value);
            low = low.min(value);
            high = high.max(value);
        }
        let range = (high - low).max(f32::EPSILON);
        let raw = score
            .iter()
            .map(|&v| ((model.family.score(v) - low) * 255.0 / range).clamp(0.0, 255.0) as u8)
            .collect();
        let small = GrayImage::from_raw(u32::try_from(*cols)?, u32::try_from(*rows)?, raw)
            .ok_or("Invalid mask dimensions")?;
        Ok(image::imageops::resize(
            &small,
            width,
            height,
            FilterType::Lanczos3,
        ))
    }

    fn mask(
        &mut self,
        width: u32,
        height: u32,
        input: &Path,
        settings: &Settings,
        progress: &mut impl FnMut(JobProgress) -> Result<()>,
    ) -> Result<GrayImage> {
        let (rgb, existing_alpha) = self.read_input(width, height, input)?;
        let selected = models::selected(settings)?;
        let mut mask = if selected.family == models::Family::VitMatte {
            // No coarse segmentation model: the input's own alpha seeds the trimap.
            existing_alpha
        } else {
            self.coarse_mask(width, height, &rgb, settings, progress)?
        };
        if settings
            .get("hard_mask")
            .and_then(|v| v.as_bool())
            .unwrap_or(false)
        {
            let cutoff = threshold(settings, "threshold", 50).clamp(1, 99) * 255 / 100;
            for alpha in mask.as_mut() {
                *alpha = if u64::from(*alpha) >= cutoff { 255 } else { 0 };
            }
        } else if settings
            .get("alpha_matting")
            .and_then(|v| v.as_bool())
            .unwrap_or(true)
        {
            let fg = threshold(settings, "fg_threshold", 240) as u8;
            let bg = threshold(settings, "bg_threshold", 10) as u8;
            let erode = threshold(settings, "erode_px", 10) as u32;
            let trimap = matting::trimap(&mask, fg, bg, erode);
            let matte = if selected.family == models::Family::VitMatte {
                selected
            } else {
                models::all()
                    .iter()
                    .copied()
                    .find(|model| model.family == models::Family::VitMatte)
                    .ok_or("No ViTMatte model is bundled")?
            };
            let path = matte.local_weights(settings, progress)?;
            mask = matting::vitmatte_alpha(&path, &rgb, &trimap, progress)?;
        }
        if settings
            .get("decontaminate")
            .and_then(|v| v.as_bool())
            .unwrap_or(true)
        {
            // The host only stores the alpha mask; decontamination still runs so callers that
            // read the mask edge statistics get rembg-compatible numbers.
            let mut copy = rgb.clone();
            matting::decontaminate(&mut copy, &mask);
        }
        Ok(mask)
    }

    fn request(
        &mut self,
        request: Request,
        progress: &mut impl FnMut(JobProgress) -> Result<()>,
    ) -> Result<Response> {
        match request {
            Request::Hello => Ok(Response::Hello {
                api_version: API_VERSION,
            }),
            Request::Prepare { settings } => {
                self.prepare(&settings, progress)?;
                Ok(Response::Ready)
            }
            Request::Invoke {
                action,
                settings,
                width,
                height,
                input,
                output,
                ..
            } => {
                match action.as_str() {
                    "remove-background" => {
                        let mask = self.mask(width, height, &input, &settings, progress)?;
                        fs::write(output, mask.as_raw())?;
                    }
                    DOWNLOAD_ACTION => {
                        let selected = models::selected(&settings)?;
                        if settings
                            .get(MODEL_OPERATION_SETTING)
                            .and_then(|value| value.as_str())
                            == Some(MODEL_OPERATION_DELETE)
                        {
                            // The host's model manager asks the worker to forget a model:
                            // only the worker knows its cache layout.
                            selected.delete(&settings)?;
                        } else {
                            selected.local_weights(&settings, progress)?;
                        }
                        fs::write(output, [0])?;
                    }
                    MODEL_STATUS_ACTION => {
                        let report = models::status_report(&settings);
                        let relative = settings
                            .get("__photon_status_path")
                            .and_then(|value| value.as_str())
                            .ok_or("Missing model status path")?;
                        fs::write(relative, report.join("\n"))?;
                    }
                    _ => return Err("Unknown action".into()),
                }
                Ok(Response::Complete)
            }
        }
    }
}

fn threshold(settings: &Settings, id: &str, default: u64) -> u64 {
    settings.get(id).and_then(|v| v.as_u64()).unwrap_or(default)
}

fn main() -> Result<()> {
    let mut worker = Worker { model: None };
    let mut output = io::stdout().lock();
    for line in io::stdin().lock().lines() {
        let response = serde_json::from_str(&line?)
            .map_err(Into::into)
            .and_then(|request| {
                worker.request(request, &mut |progress| {
                    send(&mut output, &Response::Progress { progress })
                })
            })
            .unwrap_or_else(|error| Response::Error {
                message: error.to_string(),
            });
        send(&mut output, &response)?;
    }
    Ok(())
}

fn send(output: &mut impl Write, response: &Response) -> Result<()> {
    serde_json::to_writer(&mut *output, response)?;
    writeln!(output)?;
    output.flush()?;
    Ok(())
}
