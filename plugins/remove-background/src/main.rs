mod models;

use image::{GrayImage, RgbImage, imageops::FilterType};
use painter_plugin_api::{API_VERSION, JobProgress, Request, Response, Settings, pixel_count};
use std::{
    error::Error,
    fs,
    io::{self, BufRead, Write},
    path::Path,
};
use tract_onnx::prelude::*;

type Result<T> = std::result::Result<T, Box<dyn Error>>;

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
        let path = selected.local_weights(progress)?;
        progress(JobProgress::Loading)?;
        let (size, _, _) = selected.family.input();
        let model = tract_onnx::onnx()
            .model_for_path(path)?
            .with_input_fact(0, f32::fact([1, 3, size as usize, size as usize]).into())?
            .into_optimized()?
            .into_runnable()?;
        self.model = Some((selected, model));
        Ok(())
    }

    fn mask(
        &mut self,
        width: u32,
        height: u32,
        input: &Path,
        settings: &Settings,
        progress: &mut impl FnMut(JobProgress) -> Result<()>,
    ) -> Result<GrayImage> {
        let count = pixel_count(width, height).ok_or("Unsupported image dimensions")?;
        if fs::metadata(input)?.len() != (count * 4) as u64 {
            return Err("Invalid RGBA input length".into());
        }
        self.prepare(settings, progress)?;
        progress(JobProgress::Processing)?;
        let rgb = fs::read(input)?
            .as_chunks::<4>()
            .0
            .iter()
            .flat_map(|pixel| pixel[..3].iter().copied())
            .collect();
        let rgb = RgbImage::from_raw(width, height, rgb).ok_or("Invalid RGB image")?;
        let (model, runtime) = self.model.as_ref().ok_or("Model is unavailable")?;
        let (size, mean, deviation) = model.family.input();
        let resized = image::imageops::resize(&rgb, size, size, FilterType::Lanczos3);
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
        let mut mask = image::imageops::resize(&small, width, height, FilterType::Lanczos3);
        if settings
            .get("hard_mask")
            .and_then(|v| v.as_bool())
            .unwrap_or(false)
        {
            let cutoff = settings
                .get("threshold")
                .and_then(|v| v.as_u64())
                .unwrap_or(50)
                .clamp(1, 99)
                * 255
                / 100;
            for alpha in mask.as_mut() {
                *alpha = if u64::from(*alpha) >= cutoff { 255 } else { 0 };
            }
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
            } => {
                if action != "remove-background" {
                    return Err("Unknown action".into());
                }
                let mask = self.mask(width, height, &input, &settings, progress)?;
                fs::write(output, mask.as_raw())?;
                Ok(Response::Complete)
            }
        }
    }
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
