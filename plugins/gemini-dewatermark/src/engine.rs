//! Reverse alpha blending and Gemini watermark detection.
//!
//! Ported from `gemini-dewatermark` / `py-gemini-watermark-remover`:
//! `original = (watermarked - alpha * logo) / (1 - alpha)`.
//! Alpha maps are the real 48×48 and 96×96 Gemini sparkle captures.

use image::GenericImageView;
use std::path::Path;

pub const SMALL: (u32, u32, u32) = (48, 48, 32);
pub const LARGE: (u32, u32, u32) = (96, 96, 64);
const ALPHA_THRESHOLD: f32 = 0.002;
const MAX_ALPHA: f32 = 0.99;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MaskScope {
    Region,
    Bbox,
}

impl MaskScope {
    pub fn parse(raw: Option<&str>) -> Self {
        match raw.unwrap_or("region").trim().to_ascii_lowercase().as_str() {
            "bbox" => Self::Bbox,
            _ => Self::Region,
        }
    }
}

/// Pixels the user painted in the host canvas (Gray8, 0 = untouched).
pub struct Mask {
    width: u32,
    height: u32,
    pixels: Vec<u8>,
}

impl Mask {
    pub fn new(width: u32, height: u32, pixels: Vec<u8>) -> Option<Self> {
        (pixels.len() == width as usize * height as usize).then_some(Self {
            width,
            height,
            pixels,
        })
    }

    pub fn is_empty(&self) -> bool {
        !self.pixels.iter().any(|&value| value > 0)
    }

    fn at(&self, x: u32, y: u32) -> f32 {
        if x >= self.width || y >= self.height {
            return 0.0;
        }
        f32::from(self.pixels[y as usize * self.width as usize + x as usize]) / 255.0
    }

    fn bbox(&self) -> Option<(u32, u32, u32, u32)> {
        let (mut x0, mut y0, mut x1, mut y1) = (u32::MAX, u32::MAX, 0, 0);
        for y in 0..self.height {
            for x in 0..self.width {
                if self.pixels[y as usize * self.width as usize + x as usize] > 0 {
                    x0 = x0.min(x);
                    y0 = y0.min(y);
                    x1 = x1.max(x + 1);
                    y1 = y1.max(y + 1);
                }
            }
        }
        (x0 < x1 && y0 < y1).then_some((x0, y0, x1, y1))
    }

    /// Resolve where the logo sits when the user painted a mask.
    fn placement(
        &self,
        width: u32,
        height: u32,
        size: (u32, u32, u32),
        scope: MaskScope,
    ) -> Option<(u32, u32)> {
        match scope {
            MaskScope::Region => position(width, height, size),
            MaskScope::Bbox => {
                let (x0, y0, x1, y1) = self.bbox()?;
                if (x1 - x0) < 4 || (y1 - y0) < 4 {
                    return None;
                }
                let (wm_w, wm_h, _) = size;
                Some((
                    (x0 + (x1 - x0).saturating_sub(wm_w) / 2).min(width.saturating_sub(wm_w)),
                    (y0 + (y1 - y0).saturating_sub(wm_h) / 2).min(height.saturating_sub(wm_h)),
                ))
            }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SizeChoice {
    Auto,
    Small,
    Large,
}

impl SizeChoice {
    pub fn parse(raw: Option<&str>) -> Self {
        match raw.unwrap_or("auto").trim().to_ascii_lowercase().as_str() {
            "small" => Self::Small,
            "large" => Self::Large,
            _ => Self::Auto,
        }
    }
}

pub struct AlphaMaps {
    small: Vec<f32>,
    large: Vec<f32>,
}

impl AlphaMaps {
    pub fn load(assets: &Path) -> Result<Self, String> {
        Ok(Self {
            small: load_alpha(&assets.join("bg_48.png"), 48, 48)?,
            large: load_alpha(&assets.join("bg_96.png"), 96, 96)?,
        })
    }

    pub fn get(&self, size: (u32, u32, u32)) -> &[f32] {
        if size.0 >= 96 {
            &self.large
        } else {
            &self.small
        }
    }
}

fn load_alpha(path: &Path, width: u32, height: u32) -> Result<Vec<f32>, String> {
    let image = image::open(path).map_err(|err| format!("{}: {err}", path.display()))?;
    if image.dimensions() != (width, height) {
        return Err(format!("{} must be {width}×{height}", path.display()));
    }
    let rgba = image.to_rgba8();
    Ok(rgba
        .pixels()
        .map(|pixel| {
            let [r, g, b, _] = pixel.0;
            f32::from(r.max(g).max(b)) / 255.0
        })
        .collect())
}

pub fn resolve_size(width: u32, height: u32, choice: SizeChoice) -> (u32, u32, u32) {
    match choice {
        SizeChoice::Small => SMALL,
        SizeChoice::Large => LARGE,
        SizeChoice::Auto if width > 1024 && height > 1024 => LARGE,
        SizeChoice::Auto => SMALL,
    }
}

fn position(width: u32, height: u32, size: (u32, u32, u32)) -> Option<(u32, u32)> {
    let (wm_w, wm_h, margin) = size;
    let x = width.checked_sub(wm_w)?.checked_sub(margin)?;
    let y = height.checked_sub(wm_h)?.checked_sub(margin)?;
    Some((x, y))
}

#[derive(Clone, Copy, Debug)]
pub struct Detection {
    pub detected: bool,
    pub score: f32,
}

/// Multi-method detector ported from `gemini_watermark_remover`.
/// Detect the watermark, optionally only inside the user-painted mask.
#[allow(clippy::too_many_arguments)]
pub fn detect_with_mask(
    rgba: &[u8],
    width: u32,
    height: u32,
    alpha: &[f32],
    size: (u32, u32, u32),
    logo_value: f32,
    mask: Option<&Mask>,
    scope: MaskScope,
) -> Detection {
    let placed = match mask {
        Some(mask) if !mask.is_empty() => mask.placement(width, height, size, scope),
        _ => position(width, height, size),
    };
    let Some((x, y)) = placed else {
        return Detection {
            detected: false,
            score: 0.0,
        };
    };
    let (wm_w, wm_h, _) = size;
    let roi = Roi {
        rgba,
        width,
        x,
        y,
        w: wm_w,
        h: wm_h,
    };
    let count = (wm_w * wm_h) as usize;
    let weight = |index: usize| {
        mask.map_or(1.0, |mask| {
            mask.at(
                x + (index % wm_w as usize) as u32,
                y + (index / wm_w as usize) as u32,
            )
        })
    };
    let gray: Vec<f32> = (0..count)
        .map(|index| {
            let [r, g, b, _] = roi.pixel(index);
            let luminance = 0.299 * f32::from(r) + 0.587 * f32::from(g) + 0.114 * f32::from(b);
            luminance * weight(index)
        })
        .collect();
    let recovered = roi.restore_roi(alpha, logo_value);
    let diff: Vec<f32> = (0..count)
        .map(|index| {
            let before = roi.pixel(index);
            let [r, g, b, _] = recovered_pixel(&recovered, index);
            ((f32::from(before[0]) - f32::from(r)).abs()
                + (f32::from(before[1]) - f32::from(g)).abs()
                + (f32::from(before[2]) - f32::from(b)).abs())
                / 3.0
                * weight(index)
        })
        .collect();

    let roi_std = std_dev(&gray);
    let is_uniform = roi_std < 15.0;
    let template_corr = correlation(&gray, alpha).unwrap_or(0.0);

    let mut score = 0.0_f32;
    if std_dev(&diff) > 1.0
        && std_dev(alpha) > 0.01
        && !is_uniform
        && template_corr > 0.1
        && let Some(corr) = correlation(&diff, alpha)
    {
        if corr > 0.7 {
            score += 35.0;
        } else if corr > 0.5 {
            score += 25.0;
        } else if corr > 0.3 {
            score += 15.0;
        }
    }
    let max_diff = diff.iter().copied().fold(0.0_f32, f32::max);
    let high_mean = mean_where(&diff, alpha, |v| v > 0.3).unwrap_or(0.0);
    if (5.0..150.0).contains(&high_mean) && !is_uniform && template_corr > 0.1 {
        score += 15.0;
    }
    if (10.0..200.0).contains(&max_diff) && !is_uniform && template_corr > 0.1 {
        score += 10.0;
    }
    // Template correlation.
    if template_corr > 0.5 {
        score += 20.0;
    } else if template_corr > 0.3 {
        score += 12.0;
    } else if template_corr > 0.15 {
        score += 5.0;
    }
    // Brightness pattern.
    let (Some(high_mean), Some(low_mean)) = (
        mean_where(&gray, alpha, |v| v > 0.3),
        mean_where(&gray, alpha, |v| v < 0.1),
    ) else {
        return Detection {
            detected: score >= 50.0,
            score,
        };
    };
    let brightness = high_mean - low_mean;
    if brightness > 30.0 {
        score += 15.0;
    } else if brightness > 15.0 {
        score += 10.0;
    } else if brightness > 5.0 {
        score += 5.0;
    }
    let high_std = std_where(&gray, alpha, |v| v > 0.3);
    if high_std < 30.0 {
        score += 10.0;
    } else if high_std < 50.0 {
        score += 5.0;
    }
    // Edge density proxy (local gradient magnitude) and smoothness.
    let edge = edge_density(&gray, wm_w as usize, wm_h as usize);
    if edge < 0.05 {
        score += 10.0;
    } else if edge < 0.10 {
        score += 5.0;
    } else if edge > 0.15 {
        score -= 15.0;
    } else if edge > 0.10 {
        score -= 5.0;
    }
    // Saturation analysis (colourful content is unlikely a watermark).
    let (sat_mean, sat_std) = saturation(&roi, count);
    if sat_std > 30.0 || sat_mean > 50.0 {
        score -= 15.0;
    }
    // Local contrast (Laplacian proxy).
    let lap = laplacian_std(&gray, wm_w as usize, wm_h as usize);
    if lap > 20.0 {
        score -= 15.0;
    } else if lap > 10.0 {
        score -= 5.0;
    }
    // Radial gradient dominance.
    let radial = radial_ratio(&gray, wm_w as usize, wm_h as usize);
    if radial > 0.6 {
        score += 10.0;
    } else if radial > 0.4 {
        score += 5.0;
    }
    Detection {
        detected: score >= 50.0,
        score,
    }
}

/// Apply reverse alpha blending over the watermark ROI, returning RGBA.
/// Reverse alpha blending restricted to the user-painted mask when one is supplied.
#[allow(clippy::too_many_arguments)]
pub fn remove_with_mask(
    rgba: &[u8],
    width: u32,
    height: u32,
    alpha: &[f32],
    size: (u32, u32, u32),
    logo_value: f32,
    force: bool,
    mask: Option<&Mask>,
    scope: MaskScope,
) -> (Vec<u8>, Detection, u32) {
    let detection = detect_with_mask(rgba, width, height, alpha, size, logo_value, mask, scope);
    let mut out = rgba.to_vec();
    let placed = match mask {
        Some(mask) if !mask.is_empty() => mask.placement(width, height, size, scope),
        _ => position(width, height, size),
    };
    let Some((x, y)) = placed else {
        return (out, detection, 0);
    };
    if !detection.detected && !force {
        return (out, detection, 0);
    }
    let (wm_w, wm_h, _) = size;
    let stride = width as usize * 4;
    let mut restored = 0u32;
    for row in 0..wm_h as usize {
        for col in 0..wm_w as usize {
            let index = row * wm_w as usize + col;
            let a = alpha[index];
            if a < ALPHA_THRESHOLD {
                continue;
            }
            let weight = mask.map_or(1.0, |mask| mask.at(x + col as u32, y + row as u32));
            if weight <= 0.0 {
                continue;
            }
            let a = a.min(MAX_ALPHA) * weight;
            let offset = (y as usize + row) * stride + (x as usize + col) * 4;
            for channel in 0..3 {
                let source = f32::from(out[offset + channel]);
                let original = (source - a * logo_value) / (1.0 - a);
                out[offset + channel] = original.clamp(0.0, 255.0).round() as u8;
            }
            restored += 1;
        }
    }
    (out, detection, restored)
}

struct Roi<'a> {
    rgba: &'a [u8],
    width: u32,
    x: u32,
    y: u32,
    w: u32,
    h: u32,
}

impl Roi<'_> {
    fn pixel(&self, index: usize) -> [u8; 4] {
        let row = index / self.w as usize;
        let col = index % self.w as usize;
        let offset =
            (self.y as usize + row) * self.width as usize * 4 + (self.x as usize + col) * 4;
        [
            self.rgba[offset],
            self.rgba[offset + 1],
            self.rgba[offset + 2],
            self.rgba[offset + 3],
        ]
    }

    fn restore_roi(&self, alpha: &[f32], logo_value: f32) -> Vec<u8> {
        let count = (self.w * self.h) as usize;
        let mut out = Vec::with_capacity(count * 4);
        for (index, &a) in alpha.iter().enumerate().take(count) {
            let pixel = self.pixel(index);
            if a >= ALPHA_THRESHOLD {
                let a = a.min(MAX_ALPHA);
                for source in pixel.iter().take(3) {
                    let restored = (f32::from(*source) - a * logo_value) / (1.0 - a);
                    out.push(restored.clamp(0.0, 255.0).round() as u8);
                }
                out.push(pixel[3]);
            } else {
                out.extend_from_slice(&pixel);
            }
        }
        out
    }
}

fn recovered_pixel(recovered: &[u8], index: usize) -> [u8; 4] {
    let offset = index * 4;
    [
        recovered[offset],
        recovered[offset + 1],
        recovered[offset + 2],
        recovered[offset + 3],
    ]
}

fn mean(values: &[f32]) -> f32 {
    if values.is_empty() {
        0.0
    } else {
        values.iter().sum::<f32>() / values.len() as f32
    }
}

fn std_dev(values: &[f32]) -> f32 {
    if values.is_empty() {
        return 0.0;
    }
    let mean = mean(values);
    (values.iter().map(|v| (v - mean).powi(2)).sum::<f32>() / values.len() as f32).sqrt()
}

fn correlation(a: &[f32], b: &[f32]) -> Option<f32> {
    if a.len() != b.len() || a.is_empty() {
        return None;
    }
    let mean_a = mean(a);
    let mean_b = mean(b);
    let mut numerator = 0.0;
    let mut norm_a = 0.0;
    let mut norm_b = 0.0;
    for (x, y) in a.iter().zip(b) {
        let dx = x - mean_a;
        let dy = y - mean_b;
        numerator += dx * dy;
        norm_a += dx * dx;
        norm_b += dy * dy;
    }
    let denominator = (norm_a * norm_b).sqrt();
    (denominator > f32::EPSILON).then(|| numerator / denominator)
}

fn mean_where(values: &[f32], weights: &[f32], predicate: impl Fn(f32) -> bool) -> Option<f32> {
    let mut sum = 0.0;
    let mut count = 0;
    for (value, weight) in values.iter().zip(weights) {
        if predicate(*weight) {
            sum += value;
            count += 1;
        }
    }
    (count > 0).then(|| sum / count as f32)
}

fn std_where(values: &[f32], weights: &[f32], predicate: impl Fn(f32) -> bool) -> f32 {
    let selected: Vec<f32> = values
        .iter()
        .zip(weights)
        .filter(|(_, weight)| predicate(**weight))
        .map(|(value, _)| *value)
        .collect();
    std_dev(&selected)
}

fn edge_density(gray: &[f32], w: usize, h: usize) -> f32 {
    if w < 2 || h < 2 {
        return 0.0;
    }
    let mut edges = 0u32;
    let mut total = 0u32;
    for y in 0..h - 1 {
        for x in 0..w - 1 {
            let index = y * w + x;
            let gx = gray[index + 1] - gray[index];
            let gy = gray[index + w] - gray[index];
            if (gx * gx + gy * gy).sqrt() > 24.0 {
                edges += 1;
            }
            total += 1;
        }
    }
    edges as f32 / total.max(1) as f32
}

fn saturation(roi: &Roi<'_>, count: usize) -> (f32, f32) {
    let values: Vec<f32> = (0..count)
        .map(|index| {
            let [r, g, b, _] = roi.pixel(index);
            let (r, g, b) = (f32::from(r), f32::from(g), f32::from(b));
            let max = r.max(g).max(b);
            let min = r.min(g).min(b);
            if max <= 0.0 {
                0.0
            } else {
                (max - min) / max * 255.0
            }
        })
        .collect();
    (mean(&values), std_dev(&values))
}

fn laplacian_std(gray: &[f32], w: usize, h: usize) -> f32 {
    if w < 3 || h < 3 {
        return 0.0;
    }
    let mut laplacian = Vec::with_capacity((w - 2) * (h - 2));
    for y in 1..h - 1 {
        for x in 1..w - 1 {
            let index = y * w + x;
            let value = 4.0 * gray[index]
                - gray[index - 1]
                - gray[index + 1]
                - gray[index - w]
                - gray[index + w];
            laplacian.push(value.abs());
        }
    }
    std_dev(&laplacian)
}

fn radial_ratio(gray: &[f32], w: usize, h: usize) -> f32 {
    if w < 3 || h < 3 {
        return 0.0;
    }
    let (cx, cy) = (w as f32 / 2.0, h as f32 / 2.0);
    let mut radial = 0.0;
    let mut magnitude = 0.0;
    let mut count = 0;
    for y in 1..h - 1 {
        for x in 1..w - 1 {
            let index = y * w + x;
            let gx = (gray[index + 1] - gray[index - 1]) / 2.0;
            let gy = (gray[index + w] - gray[index - w]) / 2.0;
            let (dx, dy) = (x as f32 - cx, y as f32 - cy);
            let distance = (dx * dx + dy * dy).sqrt().max(1e-6);
            radial += (gx * dx / distance + gy * dy / distance).abs();
            magnitude += (gx * gx + gy * gy).sqrt();
            count += 1;
        }
    }
    if count == 0 || magnitude <= 1.0 * count as f32 {
        return 0.0;
    }
    radial / magnitude
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn auto_size_follows_gemini_threshold() {
        assert_eq!(resolve_size(1024, 1024, SizeChoice::Auto), SMALL);
        assert_eq!(resolve_size(1025, 1025, SizeChoice::Auto), LARGE);
        assert_eq!(resolve_size(2048, 1024, SizeChoice::Auto), SMALL);
        assert_eq!(resolve_size(300, 300, SizeChoice::Large), LARGE);
    }

    #[test]
    fn reverse_alpha_restores_blended_pixel() {
        let (w, h) = (160u32, 160u32);
        let mut alpha = vec![0.0f32; 48 * 48];
        // Give every sample a meaningful alpha, like the real sparkle map.
        for (index, value) in alpha.iter_mut().enumerate() {
            *value = 0.2 + 0.7 * ((index % 48) as f32 / 47.0);
        }
        let (x, y) = position(w, h, SMALL).unwrap();
        let mut rgba = vec![0u8; (w * h * 4) as usize];
        for pixel in rgba.chunks_mut(4) {
            pixel[0] = 100;
            pixel[1] = 120;
            pixel[2] = 140;
            pixel[3] = 255;
        }
        // Blend the watermark into the ROI exactly as Gemini does.
        for row in 0..48usize {
            for col in 0..48usize {
                let a = alpha[row * 48 + col];
                let offset = (y as usize + row) * w as usize * 4 + (x as usize + col) * 4;
                for (channel, base) in [100.0f32, 120.0, 140.0].into_iter().enumerate() {
                    rgba[offset + channel] =
                        (a * 255.0 + (1.0 - a) * base).clamp(0.0, 255.0).round() as u8;
                }
            }
        }
        let (out, _, restored) = remove_with_mask(
            &rgba,
            w,
            h,
            &alpha,
            SMALL,
            255.0,
            true,
            None,
            MaskScope::Region,
        );
        assert!(restored > 0);
        for row in 0..48usize {
            for col in 0..48usize {
                let a = alpha[row * 48 + col];
                let offset = (y as usize + row) * w as usize * 4 + (x as usize + col) * 4;
                // Compare against the exact inverse of the quantized blend.
                let blended = f32::from(rgba[offset]);
                let expected = ((blended - a * 255.0) / (1.0 - a)).clamp(0.0, 255.0);
                let diff = (f32::from(out[offset]) - expected).abs();
                assert!(
                    diff <= 1.0,
                    "row {row} col {col} restored {} expected {expected}",
                    out[offset]
                );
            }
        }
    }

    fn painted(width: u32, height: u32, x0: u32, y0: u32, x1: u32, y1: u32) -> Mask {
        let mut pixels = vec![0u8; (width * height) as usize];
        for y in y0..y1 {
            for x in x0..x1 {
                pixels[(y * width + x) as usize] = 255;
            }
        }
        Mask::new(width, height, pixels).unwrap()
    }

    #[test]
    fn mask_region_skips_pixels_outside_the_paint() {
        let (w, h) = (160u32, 160u32);
        let alpha = vec![0.8f32; 48 * 48];
        let (x, y) = position(w, h, SMALL).unwrap();
        let mut rgba = vec![200u8; (w * h * 4) as usize];
        for pixel in rgba.chunks_mut(4) {
            pixel[3] = 255;
        }
        // Paint only the left half of the logo.
        let mask = painted(w, h, x, y, x + 24, y + 48);
        let (out, _, restored) = remove_with_mask(
            &rgba,
            w,
            h,
            &alpha,
            SMALL,
            255.0,
            true,
            Some(&mask),
            MaskScope::Region,
        );
        assert!(restored > 0 && restored < 48 * 48);
        let left = ((y as usize) * w as usize + x as usize) * 4;
        let right = ((y as usize) * w as usize + (x + 40) as usize) * 4;
        assert_ne!(out[left], rgba[left]);
        assert_eq!(out[right], rgba[right]);
    }

    #[test]
    fn bbox_scope_moves_the_logo_into_the_paint() {
        let (w, h) = (400u32, 400u32);
        let mask = painted(w, h, 40, 40, 140, 140);
        let placed = mask.placement(w, h, SMALL, MaskScope::Bbox).unwrap();
        assert_eq!(placed, (66, 66));
        let expected = position(w, h, SMALL).unwrap();
        assert_eq!(
            mask.placement(w, h, SMALL, MaskScope::Region),
            Some(expected)
        );
    }

    #[test]
    fn empty_mask_behaves_like_no_mask() {
        let mask = painted(64, 64, 0, 0, 0, 0);
        assert!(mask.is_empty());
        assert_eq!(mask.placement(64, 64, SMALL, MaskScope::Bbox), None);
    }

    #[test]
    fn clean_image_is_untouched_without_force() {
        let (w, h) = (200, 200);
        let rgba = vec![128u8; (w * h * 4) as usize];
        let alpha = vec![0.5f32; 48 * 48];
        let (out, _, restored) = remove_with_mask(
            &rgba,
            w,
            h,
            &alpha,
            SMALL,
            255.0,
            false,
            None,
            MaskScope::Region,
        );
        assert_eq!(restored, 0);
        assert_eq!(out, rgba);
    }
}
