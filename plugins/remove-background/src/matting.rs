//! Trimap, ViTMatte inference, feathering and rembg-style color decontamination.

use crate::Result;
use image::{GrayImage, RgbImage};
use std::path::Path;
use tract_onnx::prelude::*;

pub const VITMATTE_SIDE: u32 = 1024;

/// Build a ViTMatte trimap: `255` inside (foreground), `0` outside (background),
/// `128` in the unknown band around the alpha edge.
pub fn trimap(alpha: &GrayImage, fg: u8, bg: u8, erode_px: u32) -> GrayImage {
    let (width, height) = alpha.dimensions();
    let fg = fg.clamp(bg.saturating_add(1), 255);
    let bg = bg.min(fg - 1);
    let binary: Vec<bool> = alpha
        .as_raw()
        .iter()
        .map(|&value| value >= ((u16::from(fg) + u16::from(bg)) / 2) as u8)
        .collect();
    let radius = erode_px.max(1);
    let (inner, outer) = (
        erode(&binary, width, height, radius),
        dilate(&binary, width, height, radius),
    );
    let mut map = Vec::with_capacity(binary.len());
    for index in 0..binary.len() {
        let value = if alpha.as_raw()[index] >= fg {
            255
        } else if alpha.as_raw()[index] <= bg {
            0
        } else if inner[index] {
            255
        } else if !outer[index] {
            0
        } else {
            128
        };
        map.push(value);
    }
    GrayImage::from_raw(width, height, map).unwrap_or_else(|| GrayImage::new(width, height))
}

/// Separable binary erosion (square kernel approximated by two passes).
fn erode(binary: &[bool], width: u32, height: u32, radius: u32) -> Vec<bool> {
    let horizontal = scan(binary, width, height, radius, true, false);
    scan(&horizontal, width, height, radius, false, false)
}

fn dilate(binary: &[bool], width: u32, height: u32, radius: u32) -> Vec<bool> {
    let horizontal = scan(binary, width, height, radius, true, true);
    scan(&horizontal, width, height, radius, false, true)
}

fn scan(
    input: &[bool],
    width: u32,
    height: u32,
    radius: u32,
    horizontal: bool,
    dilate: bool,
) -> Vec<bool> {
    let mut output = vec![false; input.len()];
    let (count, lines) = if horizontal {
        (width, height)
    } else {
        (height, width)
    };
    for line in 0..lines {
        for index in 0..count {
            let lo = index.saturating_sub(radius);
            let hi = (index + radius).min(count - 1);
            let mut result = dilate;
            for probe in lo..=hi {
                let value = if horizontal {
                    input[(line * width + probe) as usize]
                } else {
                    input[(probe * width + line) as usize]
                };
                if dilate && value {
                    result = true;
                    break;
                }
                if !dilate && !value {
                    result = false;
                    break;
                }
            }
            if horizontal {
                output[(line * width + index) as usize] = result;
            } else {
                output[(index * width + line) as usize] = result;
            }
        }
    }
    output
}

/// How a ViTMatte export expects its inputs.
enum Layout {
    /// Single `[1,4,H,W]` tensor (RGB then trimap concatenated on the channel axis).
    Packed,
    /// Separate image and trimap inputs; `trimap` is the trimap's input index.
    Split { trimap: usize, planar: bool },
}

/// Load a ViTMatte ONNX model and run it on the whole image + trimap.
///
/// The matting network refines the `unknown` band of the trimap, but its raw output
/// can drift where the trimap says definite foreground/background. The result is
/// blended with the coarse trimap map and constrained by it, so the base segmentation
/// still wins at the extremes (rembg's `alpha_matting_cutout` behaviour).
pub fn vitmatte_alpha(
    model: &Path,
    rgb: &RgbImage,
    trimap: &GrayImage,
    progress: &mut impl FnMut(painter_plugin_api::JobProgress) -> Result<()>,
) -> Result<GrayImage> {
    let side = VITMATTE_SIDE as usize;
    let resized_rgb = image::imageops::resize(
        rgb,
        side as u32,
        side as u32,
        image::imageops::FilterType::Lanczos3,
    );
    let resized_trimap = image::imageops::resize(
        trimap,
        side as u32,
        side as u32,
        image::imageops::FilterType::Nearest,
    );
    let mean = [0.5f32, 0.5, 0.5];
    let std = [0.5f32, 0.5, 0.5];
    let image_input: Vec<f32> = (0..3)
        .flat_map(|channel| {
            resized_rgb.pixels().map(move |pixel| {
                (f32::from(pixel[channel]) / 255.0 - mean[channel]) / std[channel]
            })
        })
        .collect();
    let trimap_input: Vec<f32> = resized_trimap
        .as_raw()
        .iter()
        .map(|&value| f32::from(value) / 255.0)
        .collect();
    progress(painter_plugin_api::JobProgress::Loading)?;
    // Two export styles exist for ViTMatte:
    //  * transformers/HuggingFace ONNX: one `pixel_values` input, 4 channels
    //    (RGB + trimap concatenated) — e.g. Xenova/vitmatte-*-composition-1k;
    //  * rembg/TorchScript ONNX: separate image and trimap inputs.
    // Detect the style from the graph and feed the tensors accordingly.
    let (runnable, layout) = {
        let base = tract_onnx::onnx().model_for_path(model)?;
        let count = base.inputs.len();
        if count == 1 {
            let model = base
                .with_input_fact(0, f32::fact([1, 4, side, side]).into())?
                .into_optimized()?
                .into_runnable()?;
            (model, Layout::Packed)
        } else {
            // rembg-style: trimap is the last float input; the image is the first.
            let trimap = count - 1;
            let planar = base
                .input_fact(trimap)
                .is_ok_and(|fact| fact.shape.dims().count() >= 4);
            let model = base
                .with_input_fact(0, f32::fact([1, 3, side, side]).into())?
                .with_input_fact(
                    trimap,
                    f32::fact(if planar {
                        vec![1, 1, side, side]
                    } else {
                        vec![1, side, side]
                    })
                    .into(),
                )?
                .into_optimized()?
                .into_runnable()?;
            (model, Layout::Split { trimap, planar })
        }
    };
    progress(painter_plugin_api::JobProgress::Processing)?;
    let image_tensor = Tensor::from_shape(&[1, 3, side, side], &image_input)?;
    let inputs = match layout {
        Layout::Packed => {
            let mut packed = Vec::with_capacity(4 * side * side);
            packed.extend_from_slice(&image_input);
            packed.extend_from_slice(&trimap_input);
            tvec!(Tensor::from_shape(&[1, 4, side, side], &packed)?.into())
        }
        Layout::Split { trimap, planar } => {
            let trimap_tensor = if planar {
                Tensor::from_shape(&[1, 1, side, side], &trimap_input)?
            } else {
                Tensor::from_shape(&[1, side, side], &trimap_input)?
            };
            if trimap == 0 {
                tvec!(trimap_tensor.into(), image_tensor.into())
            } else {
                tvec!(image_tensor.into(), trimap_tensor.into())
            }
        }
    };
    let outputs = runnable.run(inputs)?;
    let first = outputs.first().ok_or("ViTMatte returned no output")?;
    let shape = first.shape().to_vec();
    let data = first.view().as_slice::<f32>()?;
    // Accept [1,1,H,W] and [1,H,W]; a flat [1,1,N] is assumed to be a 1024² map.
    let (rows, cols, offset) = match shape.as_slice() {
        [1, 1, rows, cols] => (*rows, *cols, 0),
        [1, rows, cols] => (*rows, *cols, 0),
        _ => return Err("Unexpected ViTMatte output shape".into()),
    };
    let count = rows * cols;
    let values = data
        .get(offset..offset + count)
        .ok_or("Invalid ViTMatte output")?;
    let (mut low, mut high) = (f32::INFINITY, f32::NEG_INFINITY);
    for &value in values {
        if !value.is_finite() {
            return Err("ViTMatte produced a non-finite alpha".into());
        }
        low = low.min(value);
        high = high.max(value);
    }
    let range = (high - low).max(f32::EPSILON);
    let raw: Vec<u8> = values
        .iter()
        .map(|&value| (((value - low) / range) * 255.0).clamp(0.0, 255.0) as u8)
        .collect();
    let small = GrayImage::from_raw(u32::try_from(cols)?, u32::try_from(rows)?, raw)
        .ok_or("Invalid ViTMatte mask dimensions")?;
    let alpha = image::imageops::resize(
        &small,
        rgb.width(),
        rgb.height(),
        image::imageops::FilterType::Lanczos3,
    );
    Ok(constrain_alpha(alpha, trimap))
}

/// Keep the network's soft values inside the unknown band only: definite foreground
/// stays near opaque, definite background stays near transparent.
fn constrain_alpha(mut alpha: GrayImage, trimap: &GrayImage) -> GrayImage {
    let region = trimap.as_raw();
    for (index, value) in alpha.as_mut().iter_mut().enumerate() {
        *value = match region.get(index) {
            Some(255) => (*value).max(200),
            Some(0) => (*value).min(40),
            _ => *value,
        };
    }
    alpha
}

/// Un-blend the background colour from semi-transparent edge pixels:
/// `F = (C - (1 - a) * B) / a`, using the nearest background pixel as `B`
/// (the rembg `decontaminate` rule). RGB only; alpha is untouched.
pub fn decontaminate(rgb: &mut RgbImage, alpha: &GrayImage) {
    let (width, height) = rgb.dimensions();
    let raw = rgb.as_mut();
    let a = alpha.as_raw();
    // Background estimate for every pixel: a 3×3 average of fully transparent
    // neighbours, skipping pixels with no such neighbour. Averaging only transparent
    // pixels (never the pixel itself or the subject) keeps the unblend stable.
    let transparent: Vec<bool> = a.iter().map(|&value| value <= 8).collect();
    let mut nearest: Vec<Option<[f32; 3]>> = vec![None; raw.len() / 3];
    for y in 0..height as i32 {
        for x in 0..width as i32 {
            let index = (y as u32 * width + x as u32) as usize;
            let mut sum = [0f32; 3];
            let mut count = 0f32;
            for dy in -1..=1 {
                for dx in -1..=1 {
                    if dx == 0 && dy == 0 {
                        continue;
                    }
                    let (sx, sy) = (x + dx, y + dy);
                    if sx < 0 || sy < 0 || sx >= width as i32 || sy >= height as i32 {
                        continue;
                    }
                    let sample = (sy as u32 * width + sx as u32) as usize;
                    if !transparent[sample] {
                        continue;
                    }
                    for c in 0..3 {
                        sum[c] += f32::from(raw[sample * 3 + c]);
                    }
                    count += 1.0;
                }
            }
            if count > 0.0 {
                nearest[index] = Some([sum[0] / count, sum[1] / count, sum[2] / count]);
            }
        }
    }
    for index in 0..a.len() {
        let alpha = f32::from(a[index]) / 255.0;
        if alpha <= 0.01 || alpha >= 0.99 {
            continue;
        }
        let Some(bg) = nearest[index] else { continue };
        for c in 0..3 {
            let color = f32::from(raw[index * 3 + c]);
            let value = (color - (1.0 - alpha) * bg[c]) / alpha;
            raw[index * 3 + c] = value.clamp(0.0, 255.0) as u8;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trimap_marks_edges_unknown_and_constrains_alpha() {
        // Rows: 0/128/255, 128/128/255, 0/0/255. The lone 128 border pixel sits inside
        // the dilate(d)-but-not-erode(e) band, so it is unknown.
        let alpha = GrayImage::from_raw(3, 3, vec![0, 128, 255, 128, 128, 255, 0, 0, 255]).unwrap();
        let map = trimap(&alpha, 240, 10, 1);
        assert_eq!(map.as_raw(), &[0, 128, 255, 128, 128, 255, 0, 0, 255]);
        let refined = GrayImage::from_raw(5, 1, vec![250, 250, 128, 20, 250]).unwrap();
        let constrained = constrain_alpha(refined, &map);
        assert_eq!(constrained.as_raw(), &[40, 250, 200, 20, 250]);
    }

    #[test]
    fn decontaminate_unblends_edge_colors() {
        // 1×9: an opaque pixel, a half-transparent red fringe, then transparent pixels.
        let mut rgb = RgbImage::from_raw(1, 9, [255, 0, 0, 128, 0, 0, 0, 0, 0].repeat(3)).unwrap();
        let alpha = GrayImage::from_raw(1, 9, vec![255, 128, 0, 0, 0, 0, 0, 0, 0]).unwrap();
        decontaminate(&mut rgb, &alpha);
        // 128 / 0.5019 ≈ 255 (8-bit alpha rounding keeps it just under).
        assert!(rgb.get_pixel(0, 1)[0] >= 250, "{:?}", rgb.get_pixel(0, 1));
    }
}
