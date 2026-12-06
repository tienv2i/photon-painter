mod engine;

use engine::{AlphaMaps, Mask, MaskScope, SizeChoice};
use painter_plugin_api::{API_VERSION, JobProgress, Request, Response, Settings, pixel_count};
use std::{
    error::Error,
    fs,
    io::{self, BufRead, Write},
    path::{Path, PathBuf},
};

type Result<T> = std::result::Result<T, Box<dyn Error>>;

struct InvokeJob<'a> {
    action: &'a str,
    settings: &'a Settings,
    width: u32,
    height: u32,
    input: &'a Path,
    output: &'a Path,
    mask: Option<&'a Path>,
}

struct Worker {
    assets: PathBuf,
    alpha: Option<AlphaMaps>,
}

impl Worker {
    fn new() -> Self {
        Self {
            assets: std::env::current_dir().unwrap_or_default().join("assets"),
            alpha: None,
        }
    }

    fn prepare(&mut self, progress: &mut impl FnMut(JobProgress) -> Result<()>) -> Result<()> {
        if self.alpha.is_none() {
            progress(JobProgress::Loading)?;
            self.alpha = Some(AlphaMaps::load(&self.assets)?);
        }
        Ok(())
    }

    fn invoke(
        &mut self,
        job: InvokeJob<'_>,
        progress: &mut impl FnMut(JobProgress) -> Result<()>,
    ) -> Result<()> {
        let InvokeJob {
            action,
            settings,
            width,
            height,
            input,
            output,
            mask,
        } = job;
        if !matches!(action, "dewatermark-gemini" | "dewatermark-gemini-studio") {
            return Err("Unknown dewatermark action".into());
        }
        let count = pixel_count(width, height).ok_or("Unsupported image dimensions")?;
        let bytes = fs::read(input)?;
        if bytes.len() != count * 4 {
            return Err("Invalid RGBA input length".into());
        }
        self.prepare(progress)?;
        progress(JobProgress::Processing)?;

        let choice = SizeChoice::parse(settings.get("logo_size").and_then(|v| v.as_str()));
        let force = settings
            .get("force_remove")
            .and_then(|v| v.as_bool())
            .unwrap_or(false);
        let logo_value = settings
            .get("logo_value")
            .and_then(|v| v.as_i64())
            .unwrap_or(255)
            .clamp(128, 255) as f32;
        let scope = MaskScope::parse(settings.get("mask_scope").and_then(|v| v.as_str()));
        let painted = match mask {
            Some(path) => {
                let gray = fs::read(path)?;
                Some(Mask::new(width, height, gray).ok_or("Invalid mask length")?)
            }
            None => None,
        };
        let painted = painted.filter(|mask| !mask.is_empty());
        let alpha = self.alpha.as_ref().ok_or("Alpha maps are unavailable")?;
        let size = engine::resolve_size(width, height, choice);
        let map = alpha.get(size);
        let (restored, detection, pixels) = engine::remove_with_mask(
            &bytes,
            width,
            height,
            map,
            size,
            logo_value,
            force,
            painted.as_ref(),
            scope,
        );
        eprintln!(
            "gemini-dewatermark: {}×{} logo={}×{} score={:.1} detected={} restored={pixels} masked={}",
            width,
            height,
            size.0,
            size.1,
            detection.score,
            detection.detected,
            painted.is_some()
        );
        fs::write(output, restored)?;
        Ok(())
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
            Request::Prepare { .. } => {
                self.prepare(progress)?;
                Ok(Response::Ready)
            }
            Request::Invoke {
                action,
                settings,
                width,
                height,
                input,
                output,
                mask,
            } => {
                self.invoke(
                    InvokeJob {
                        action: &action,
                        settings: &settings,
                        width,
                        height,
                        input: &input,
                        output: &output,
                        mask: mask.as_deref(),
                    },
                    progress,
                )?;
                Ok(Response::Complete)
            }
        }
    }
}

fn main() -> Result<()> {
    let mut worker = Worker::new();
    let mut stdout = io::stdout().lock();
    for line in io::stdin().lock().lines() {
        let response = serde_json::from_str(&line?)
            .map_err(Into::into)
            .and_then(|request| {
                worker.request(request, &mut |progress| {
                    send(&mut stdout, &Response::Progress { progress })
                })
            })
            .unwrap_or_else(|error| Response::Error {
                message: error.to_string(),
            });
        send(&mut stdout, &response)?;
    }
    Ok(())
}

fn send(output: &mut impl Write, response: &Response) -> Result<()> {
    serde_json::to_writer(&mut *output, response)?;
    writeln!(output)?;
    output.flush()?;
    Ok(())
}
