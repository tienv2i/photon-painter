//! Native Rust lossless Gemini / Imagen 3 / Banana 3 watermark removal via Reverse Alpha Blending (`L2`, zero GUI).
//!
//! Supports both Classic Gemini (`48×48 @ margin 32`, `96×96 @ margin 64`, ~50% peak opacity) and
//! Banana 3 (`48×48 @ margin 96`, ~30% peak opacity) using embedded `bg_{48,96}.alpha` maps and a
//! multi-candidate intensity + gradient NCC + boundary edge-drop detector (`0%` GUI).

use serde::{Deserialize, Serialize};

use crate::geom::PixelRect;

const BG_48_ALPHA: &[u8; 48 * 48] = include_bytes!("../assets/gemini/bg_48.alpha");
const BG_96_ALPHA: &[u8; 96 * 96] = include_bytes!("../assets/gemini/bg_96.alpha");

const ALPHA_THRESHOLD: f32 = 0.002;
const MAX_ALPHA: f32 = 0.99;
/// Banana 3 uses the `48×48` sparkle at ~30% peak opacity vs ~50.6% (`129/255`) in `bg_48.alpha`.
const BANANA3_ALPHA_SCALE: f32 = 0.595;
const DETECT_SCORE_THRESHOLD: f32 = 25.0;
const DETECT_GNCC_THRESHOLD: f32 = 0.25;
const DETECT_EDGE_DROP_THRESHOLD: f32 = 0.15;

/// Watermark preset selection for Gemini reverse alpha blending.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GeminiWatermarkSize {
    #[default]
    Auto,
    /// Gemini Banana 3 (`48×48`, margin `96 px`, ~30% opacity).
    Banana3,
    /// Classic Gemini small (`48×48`, margin `32 px`, ~50% opacity).
    Small,
    /// Classic Gemini large (`96×96`, margin `64 px`, ~50% opacity).
    Large,
}

impl GeminiWatermarkSize {
    pub const ALL_CANDIDATES: &'static [Self] = &[Self::Banana3, Self::Large, Self::Small];

    pub const fn id(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Banana3 => "banana3",
            Self::Small => "small",
            Self::Large => "large",
        }
    }

    pub fn from_id(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "auto" => Some(Self::Auto),
            "banana3" | "banana" | "48@96" => Some(Self::Banana3),
            "small" | "48" | "48x48" => Some(Self::Small),
            "large" | "96" | "96x96" => Some(Self::Large),
            _ => None,
        }
    }

    /// Resolves `Auto` using Gemini's classic dimension rule (for callers without pixel data).
    pub const fn resolve(self, width: u32, height: u32) -> Self {
        match self {
            Self::Auto => {
                if width > 1024 && height > 1024 {
                    Self::Large
                } else {
                    Self::Small
                }
            }
            concrete => concrete,
        }
    }

    /// Returns `(dimension_px, corner_margin_px)` for a concrete preset.
    pub const fn metrics(self) -> (u32, u32) {
        match self {
            Self::Banana3 => (48, 96),
            Self::Large => (96, 64),
            Self::Small | Self::Auto => (48, 32),
        }
    }

    /// Returns the baseline alpha multiplier relative to the embedded `bg_{48,96}.alpha` map.
    pub const fn default_alpha_scale(self) -> f32 {
        match self {
            Self::Banana3 => BANANA3_ALPHA_SCALE,
            Self::Small | Self::Large | Self::Auto => 1.0,
        }
    }

    fn alpha_bytes(self) -> &'static [u8] {
        match self {
            Self::Large => BG_96_ALPHA,
            Self::Banana3 | Self::Small | Self::Auto => BG_48_ALPHA,
        }
    }
}

/// How Gemini reverse alpha blending handles pixels with alpha `< 255` (transparent PNGs / logos).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GeminiAlphaMode {
    /// Exact Porter-Duff reverse alpha un-compositing: restores both source alpha and straight RGB
    /// when a watermark was `source-over` composited onto opaque or transparent pixels.
    #[default]
    Uncomposite,
    /// Legacy RGB-only reverse alpha blending; preserves the input alpha channel untouched.
    RgbOnly,
    /// Reverse-blends RGB only on pixels with non-zero alpha, leaving fully transparent pixels untouched.
    SkipTransparent,
}

impl GeminiAlphaMode {
    pub const ALL: &'static [Self] = &[Self::Uncomposite, Self::RgbOnly, Self::SkipTransparent];

    pub const fn id(self) -> &'static str {
        match self {
            Self::Uncomposite => "uncomposite",
            Self::RgbOnly => "rgb_only",
            Self::SkipTransparent => "skip_transparent",
        }
    }

    pub fn from_id(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "uncomposite" | "reverse_alpha" | "transparent" | "auto" => Some(Self::Uncomposite),
            "rgb_only" | "rgb" | "legacy" | "preserve_alpha" => Some(Self::RgbOnly),
            "skip_transparent" | "skip" => Some(Self::SkipTransparent),
            _ => None,
        }
    }
}

/// Configurable parameters for Gemini Dewatermark.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct GeminiDewatermarkParams {
    pub size: GeminiWatermarkSize,
    pub auto_detect: bool,
    pub force: bool,
    pub logo_value: f32,
    /// Multiplier applied to the resolved preset's alpha map (`0.5..=1.5`, default `1.0`).
    #[serde(default = "default_one")]
    pub alpha_scale: f32,
    /// Alpha handling mode for images with transparent or semi-transparent pixels.
    #[serde(default)]
    pub alpha_mode: GeminiAlphaMode,
    pub offset_x: i32,
    pub offset_y: i32,
    pub passes: u8,
}

const fn default_one() -> f32 {
    1.0
}

impl Default for GeminiDewatermarkParams {
    fn default() -> Self {
        Self {
            size: GeminiWatermarkSize::Auto,
            auto_detect: true,
            force: false,
            logo_value: 255.0,
            alpha_scale: 1.0,
            alpha_mode: GeminiAlphaMode::Uncomposite,
            offset_x: 0,
            offset_y: 0,
            passes: 1,
        }
    }
}

/// Diagnostic result from Gemini watermark detection & removal.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct GeminiDetectionReport {
    pub detected: bool,
    pub applied: bool,
    pub score: f32,
    pub resolved_size: GeminiWatermarkSize,
    pub rect: PixelRect,
    pub template_corr: f32,
    pub diff_corr: f32,
}

/// Computes the target ROI rectangle for `size` in document pixel coordinates.
pub fn watermark_rect(width: u32, height: u32, size: GeminiWatermarkSize, offset_x: i32, offset_y: i32) -> PixelRect {
    let concrete = size.resolve(width, height);
    let (dim, margin) = concrete.metrics();
    if width < dim || height < dim {
        return PixelRect::EMPTY;
    }
    let max_x = (width - dim) as i32;
    let max_y = (height - dim) as i32;
    let base_x = (width as i32) - (dim as i32) - (margin as i32) + offset_x;
    let base_y = (height as i32) - (dim as i32) - (margin as i32) + offset_y;
    let x0 = base_x.clamp(0, max_x);
    let y0 = base_y.clamp(0, max_y);
    PixelRect::new(x0, y0, x0 + dim as i32, y0 + dim as i32)
}

fn reverse_blend_pixel(channel: u8, alpha: f32, logo_value: f32) -> u8 {
    if alpha < ALPHA_THRESHOLD {
        return channel;
    }
    let a = alpha.min(MAX_ALPHA);
    let orig = (f32::from(channel) - a * logo_value) / (1.0 - a);
    orig.clamp(0.0, 255.0).round() as u8
}

/// Reverses watermark compositing on one straight RGBA8 pixel according to `mode`.
fn reverse_blend_rgba_pixel(px: [u8; 4], alpha_wm: f32, logo_value: f32, mode: GeminiAlphaMode) -> [u8; 4] {
    if alpha_wm < ALPHA_THRESHOLD {
        return px;
    }
    let a_wm = alpha_wm.min(MAX_ALPHA);
    match mode {
        GeminiAlphaMode::RgbOnly => [
            reverse_blend_pixel(px[0], a_wm, logo_value),
            reverse_blend_pixel(px[1], a_wm, logo_value),
            reverse_blend_pixel(px[2], a_wm, logo_value),
            px[3],
        ],
        GeminiAlphaMode::SkipTransparent => {
            if px[3] == 0 {
                px
            } else {
                [
                    reverse_blend_pixel(px[0], a_wm, logo_value),
                    reverse_blend_pixel(px[1], a_wm, logo_value),
                    reverse_blend_pixel(px[2], a_wm, logo_value),
                    px[3],
                ]
            }
        }
        GeminiAlphaMode::Uncomposite => {
            if px[3] == 255 {
                return [
                    reverse_blend_pixel(px[0], a_wm, logo_value),
                    reverse_blend_pixel(px[1], a_wm, logo_value),
                    reverse_blend_pixel(px[2], a_wm, logo_value),
                    255,
                ];
            }
            let a_out = f32::from(px[3]) / 255.0;
            let denom = 1.0 - a_wm;
            let a_src = ((a_out - a_wm) / denom).clamp(0.0, 1.0);
            if a_src <= ALPHA_THRESHOLD {
                return [0, 0, 0, 0];
            }
            let scale = a_src * denom;
            let logo_n = logo_value / 255.0;
            let unblend = |c: u8| -> u8 {
                let premul_out = (f32::from(c) / 255.0) * a_out;
                let premul_src = premul_out - a_wm * logo_n;
                ((premul_src / scale).clamp(0.0, 1.0) * 255.0).round() as u8
            };
            [unblend(px[0]), unblend(px[1]), unblend(px[2]), (a_src * 255.0).round().clamp(0.0, 255.0) as u8]
        }
    }
}

fn pearson_corr(xs: &[f32], ys: &[f32]) -> f32 {
    if xs.len() != ys.len() || xs.is_empty() {
        return 0.0;
    }
    let n = xs.len() as f32;
    let mean_x = xs.iter().sum::<f32>() / n;
    let mean_y = ys.iter().sum::<f32>() / n;
    let (mut cov, mut var_x, mut var_y) = (0.0f32, 0.0f32, 0.0f32);
    for (&x, &y) in xs.iter().zip(ys.iter()) {
        let dx = x - mean_x;
        let dy = y - mean_y;
        cov += dx * dy;
        var_x += dx * dx;
        var_y += dy * dy;
    }
    let denom = (var_x * var_y).sqrt();
    if denom > 1e-6 { (cov / denom).clamp(-1.0, 1.0) } else { 0.0 }
}

fn central_gradients(buf: &[f32], dim: usize) -> (Vec<f32>, Vec<f32>) {
    let inner = dim.saturating_sub(2);
    let mut gx = Vec::with_capacity(inner * inner);
    let mut gy = Vec::with_capacity(inner * inner);
    for y in 1..dim.saturating_sub(1) {
        for x in 1..dim.saturating_sub(1) {
            gx.push(buf[y * dim + (x + 1)] - buf[y * dim + (x - 1)]);
            gy.push(buf[(y + 1) * dim + x] - buf[(y - 1) * dim + x]);
        }
    }
    (gx, gy)
}

fn score_signal_pair(obs: &[f32], rec: &[f32], alpha_f: &[f32], dim: usize) -> (f32, f32, f32, f32) {
    let ncc = pearson_corr(obs, alpha_f);
    let (gx, gy) = central_gradients(obs, dim);
    let (rgx, rgy) = central_gradients(rec, dim);
    let (agx, agy) = central_gradients(alpha_f, dim);
    let gncc = 0.5 * (pearson_corr(&gx, &agx) + pearson_corr(&gy, &agy));

    let amag_max = agx.iter().zip(agy.iter()).map(|(&x, &y)| x.hypot(y)).fold(0.0f32, f32::max);
    let edge_thr = amag_max * 0.25;
    let (mut e_before_sum, mut e_after_sum, mut e_n) = (0.0f32, 0.0f32, 0usize);
    for i in 0..gx.len() {
        if agx[i].hypot(agy[i]) > edge_thr {
            e_before_sum += gx[i].hypot(gy[i]);
            e_after_sum += rgx[i].hypot(rgy[i]);
            e_n += 1;
        }
    }
    let e_before = if e_n > 0 { e_before_sum / (e_n as f32) } else { 0.0 };
    let e_after = if e_n > 0 { e_after_sum / (e_n as f32) } else { 0.0 };
    let edge_drop = if e_before > 0.5 { ((e_before - e_after) / e_before).clamp(-4.0, 1.0) } else { 0.0 };
    let mut raw_score = (0.35 * ncc.max(0.0) + 0.45 * gncc.max(0.0) + 0.20 * edge_drop.max(0.0)) * 100.0;
    if edge_drop < 0.0 {
        raw_score += edge_drop * 40.0;
    }
    (raw_score, ncc, gncc, edge_drop)
}

fn evaluate_candidate(
    rgba: &[u8],
    width: u32,
    height: u32,
    candidate: GeminiWatermarkSize,
    params: GeminiDewatermarkParams,
) -> (f32, GeminiDetectionReport) {
    let rect = watermark_rect(width, height, candidate, params.offset_x, params.offset_y);
    let empty = GeminiDetectionReport {
        detected: false,
        applied: false,
        score: 0.0,
        resolved_size: candidate,
        rect,
        template_corr: 0.0,
        diff_corr: 0.0,
    };
    let expected_len = (width as usize).saturating_mul(height as usize).saturating_mul(4);
    if rect.is_empty() || rgba.len() < expected_len {
        return (-1000.0, empty);
    }

    let dim = rect.width() as usize;
    let count = dim * dim;
    let alpha_u8 = candidate.alpha_bytes();
    let eff_scale = (candidate.default_alpha_scale() * params.alpha_scale.clamp(0.5, 1.5)).clamp(0.05, 2.0);
    let logo_val = params.logo_value.clamp(128.0, 255.0);

    let mut gray = Vec::with_capacity(count);
    let mut rec_gray = Vec::with_capacity(count);
    let mut obs_alpha = Vec::with_capacity(count);
    let mut rec_alpha = Vec::with_capacity(count);
    let mut alpha_f = Vec::with_capacity(count);
    let mut transparent_pixels = 0usize;
    let mut non_opaque_pixels = 0usize;

    for ry in 0..dim {
        let y = (rect.y0 as usize) + ry;
        for rx in 0..dim {
            let x = (rect.x0 as usize) + rx;
            let idx = (y * (width as usize) + x) * 4;
            let px = [rgba[idx], rgba[idx + 1], rgba[idx + 2], rgba[idx + 3]];
            if px[3] == 0 {
                transparent_pixels += 1;
            }
            if px[3] < 255 {
                non_opaque_pixels += 1;
            }
            let a = (f32::from(alpha_u8[ry * dim + rx]) / 255.0 * eff_scale).clamp(0.0, MAX_ALPHA);
            let rec = reverse_blend_rgba_pixel(px, a, logo_val, params.alpha_mode);
            gray.push(0.299 * f32::from(px[0]) + 0.587 * f32::from(px[1]) + 0.114 * f32::from(px[2]));
            rec_gray.push(0.299 * f32::from(rec[0]) + 0.587 * f32::from(rec[1]) + 0.114 * f32::from(rec[2]));
            obs_alpha.push(f32::from(px[3]));
            rec_alpha.push(f32::from(rec[3]));
            alpha_f.push(a);
        }
    }

    if transparent_pixels == count {
        return (0.0, empty);
    }

    let (rgb_raw, rgb_ncc, rgb_gncc, rgb_drop) = score_signal_pair(&gray, &rec_gray, &alpha_f, dim);
    let (raw_score, ncc, gncc, edge_drop) =
        if non_opaque_pixels > 0 && params.alpha_mode == GeminiAlphaMode::Uncomposite {
            let (a_raw, a_ncc, a_gncc, a_drop) = score_signal_pair(&obs_alpha, &rec_alpha, &alpha_f, dim);
            if a_raw > rgb_raw { (a_raw, a_ncc, a_gncc, a_drop) } else { (rgb_raw, rgb_ncc, rgb_gncc, rgb_drop) }
        } else {
            (rgb_raw, rgb_ncc, rgb_gncc, rgb_drop)
        };
    let score = raw_score.clamp(0.0, 100.0);
    let detected =
        score >= DETECT_SCORE_THRESHOLD && gncc >= DETECT_GNCC_THRESHOLD && edge_drop >= DETECT_EDGE_DROP_THRESHOLD;

    (
        raw_score,
        GeminiDetectionReport {
            detected,
            applied: false,
            score,
            resolved_size: candidate,
            rect,
            template_corr: ncc,
            diff_corr: gncc,
        },
    )
}

/// Runs the multi-candidate Gemini watermark detector on `rgba` (`w × h`, 4 bytes/pixel).
pub fn detect_gemini_watermark(
    rgba: &[u8],
    width: u32,
    height: u32,
    params: GeminiDewatermarkParams,
) -> GeminiDetectionReport {
    if params.size != GeminiWatermarkSize::Auto {
        return evaluate_candidate(rgba, width, height, params.size, params).1;
    }
    let mut best: Option<(f32, GeminiDetectionReport)> = None;
    for &cand in GeminiWatermarkSize::ALL_CANDIDATES {
        let (dim, margin) = cand.metrics();
        if width < dim + margin || height < dim + margin {
            continue;
        }
        let res = evaluate_candidate(rgba, width, height, cand, params);
        if best.as_ref().is_none_or(|b| res.0 > b.0) {
            best = Some(res);
        }
    }
    match best {
        Some((_, rep)) if rep.detected => rep,
        _ => evaluate_candidate(rgba, width, height, params.size.resolve(width, height), params).1,
    }
}

/// Applies Gemini Reverse Alpha Blending in-place on `rgba` (`w × h`, 4 bytes/pixel).
///
/// Returns `(report, dirty_rect)`. When `auto_detect && !force` and no watermark is detected,
/// `rgba` is untouched and `dirty_rect` is `PixelRect::EMPTY`.
pub fn apply_gemini_dewatermark_rgba8(
    rgba: &mut [u8],
    width: u32,
    height: u32,
    params: GeminiDewatermarkParams,
) -> (GeminiDetectionReport, PixelRect) {
    let mut report = detect_gemini_watermark(rgba, width, height, params);
    if report.rect.is_empty() {
        return (report, PixelRect::EMPTY);
    }
    if params.auto_detect && !params.force && !report.detected {
        return (report, PixelRect::EMPTY);
    }

    let dim = report.rect.width() as usize;
    let alpha_u8 = report.resolved_size.alpha_bytes();
    let eff_scale = (report.resolved_size.default_alpha_scale() * params.alpha_scale.clamp(0.5, 1.5)).clamp(0.05, 2.0);
    let logo_val = params.logo_value.clamp(128.0, 255.0);
    let passes = params.passes.clamp(1, 3);

    for _ in 0..passes {
        for ry in 0..dim {
            let y = (report.rect.y0 as usize) + ry;
            for rx in 0..dim {
                let x = (report.rect.x0 as usize) + rx;
                let a = (f32::from(alpha_u8[ry * dim + rx]) / 255.0 * eff_scale).clamp(0.0, MAX_ALPHA);
                if a < ALPHA_THRESHOLD {
                    continue;
                }
                let idx = (y * (width as usize) + x) * 4;
                let px = [rgba[idx], rgba[idx + 1], rgba[idx + 2], rgba[idx + 3]];
                let out = reverse_blend_rgba_pixel(px, a, logo_val, params.alpha_mode);
                rgba[idx..idx + 4].copy_from_slice(&out);
            }
        }
    }

    report.applied = true;
    (report, report.rect)
}

/// Synthetically stamps the Gemini watermark onto `rgba` (used for unit tests & verification).
#[cfg(test)]
pub(crate) fn add_synthetic_gemini_watermark_rgba8(
    rgba: &mut [u8],
    width: u32,
    height: u32,
    size: GeminiWatermarkSize,
    logo_value: f32,
) -> PixelRect {
    let resolved = size.resolve(width, height);
    let rect = watermark_rect(width, height, resolved, 0, 0);
    if rect.is_empty() {
        return rect;
    }
    let dim = rect.width() as usize;
    let alpha_u8 = resolved.alpha_bytes();
    let eff_scale = resolved.default_alpha_scale();
    for ry in 0..dim {
        let y = (rect.y0 as usize) + ry;
        for rx in 0..dim {
            let x = (rect.x0 as usize) + rx;
            let a = (f32::from(alpha_u8[ry * dim + rx]) / 255.0 * eff_scale).clamp(0.0, MAX_ALPHA);
            let idx = (y * (width as usize) + x) * 4;
            let a_src = f32::from(rgba[idx + 3]) / 255.0;
            let a_out = a + a_src * (1.0 - a);
            if a_out <= 1e-6 {
                continue;
            }
            for c in 0..3 {
                let premul = a * (logo_value / 255.0) + (f32::from(rgba[idx + c]) / 255.0) * a_src * (1.0 - a);
                rgba[idx + c] = ((premul / a_out).clamp(0.0, 1.0) * 255.0).round() as u8;
            }
            rgba[idx + 3] = (a_out.clamp(0.0, 1.0) * 255.0).round() as u8;
        }
    }
    rect
}

#[cfg(test)]
mod tests {
    use super::*;

    fn gradient_canvas(w: u32, h: u32) -> Vec<u8> {
        let mut buf = vec![0u8; (w as usize) * (h as usize) * 4];
        for y in 0..h {
            for x in 0..w {
                let idx = ((y * w + x) as usize) * 4;
                let v = ((x * 90 / w.max(1)) + (y * 90 / h.max(1)) + 20).min(180) as u8;
                buf[idx] = v;
                buf[idx + 1] = v.saturating_add(5);
                buf[idx + 2] = v.saturating_add(10);
                buf[idx + 3] = 255;
            }
        }
        buf
    }

    #[test]
    fn gemini_small_watermark_detects_and_recovers_losslessly() {
        let (w, h) = (256u32, 256u32);
        let original = gradient_canvas(w, h);
        let mut wm = original.clone();
        let rect = add_synthetic_gemini_watermark_rgba8(&mut wm, w, h, GeminiWatermarkSize::Auto, 255.0);
        assert_eq!(rect, PixelRect::new(176, 176, 224, 224));

        let (report, dirty) = apply_gemini_dewatermark_rgba8(&mut wm, w, h, GeminiDewatermarkParams::default());
        assert!(report.detected, "expected watermark detection, score={}", report.score);
        assert_eq!(report.resolved_size, GeminiWatermarkSize::Small);
        assert!(report.applied);
        assert_eq!(dirty, rect);

        let max_err = original.iter().zip(wm.iter()).map(|(&a, &b)| a.abs_diff(b)).max().unwrap_or(0);
        assert!(max_err <= 2, "expected near-lossless recovery (<=2 LSB), got max_err={max_err}");
    }

    #[test]
    fn gemini_banana3_watermark_auto_detects_and_recovers_without_large_confusion() {
        let (w, h) = (1200u32, 1200u32);
        let original = gradient_canvas(w, h);
        let mut wm = original.clone();
        let rect = add_synthetic_gemini_watermark_rgba8(&mut wm, w, h, GeminiWatermarkSize::Banana3, 255.0);
        assert_eq!(rect, PixelRect::new(1056, 1056, 1104, 1104));

        let (report, dirty) = apply_gemini_dewatermark_rgba8(&mut wm, w, h, GeminiDewatermarkParams::default());
        assert!(report.detected, "expected Banana 3 detection, score={}", report.score);
        assert_eq!(report.resolved_size, GeminiWatermarkSize::Banana3);
        assert!(report.applied);
        assert_eq!(dirty, rect);

        let max_err = original.iter().zip(wm.iter()).map(|(&a, &b)| a.abs_diff(b)).max().unwrap_or(0);
        assert!(max_err <= 2, "expected near-lossless Banana 3 recovery, got max_err={max_err}");
    }

    #[test]
    fn gemini_clean_image_skips_unless_forced() {
        let (w, h) = (256u32, 256u32);
        let original = gradient_canvas(w, h);
        let mut buf = original.clone();
        let (report, dirty) = apply_gemini_dewatermark_rgba8(&mut buf, w, h, GeminiDewatermarkParams::default());
        assert!(!report.detected, "clean gradient must not false-positive, score={}", report.score);
        assert!(!report.applied);
        assert!(dirty.is_empty());
        assert_eq!(buf, original);

        let forced = GeminiDewatermarkParams { force: true, ..GeminiDewatermarkParams::default() };
        let (report_f, dirty_f) = apply_gemini_dewatermark_rgba8(&mut buf, w, h, forced);
        assert!(report_f.applied);
        assert!(!dirty_f.is_empty());
    }

    #[test]
    fn gemini_size_rule_matches_1024_threshold() {
        assert_eq!(GeminiWatermarkSize::Auto.resolve(1024, 1024), GeminiWatermarkSize::Small);
        assert_eq!(GeminiWatermarkSize::Auto.resolve(1025, 1024), GeminiWatermarkSize::Small);
        assert_eq!(GeminiWatermarkSize::Auto.resolve(1025, 1025), GeminiWatermarkSize::Large);
    }

    #[test]
    fn gemini_transparent_background_uncomposites_cleanly() {
        let (w, h) = (256u32, 256u32);
        let original = vec![0u8; (w * h * 4) as usize];
        let mut wm = original.clone();
        let rect = add_synthetic_gemini_watermark_rgba8(&mut wm, w, h, GeminiWatermarkSize::Small, 255.0);
        // Watermark sparkle must have non-zero alpha before removal.
        assert!(wm.as_chunks::<4>().0.iter().any(|px| px[3] > 20));

        let (report, dirty) = apply_gemini_dewatermark_rgba8(&mut wm, w, h, GeminiDewatermarkParams::default());
        assert!(report.detected, "expected detection on transparent background, score={}", report.score);
        assert!(report.applied);
        assert_eq!(dirty, rect);
        assert!(wm.iter().all(|&b| b == 0), "expected fully restored transparent (0,0,0,0) canvas");
    }

    #[test]
    fn gemini_semitransparent_edges_recover_and_modes_respect_alpha() {
        let (w, h) = (256u32, 256u32);
        let mut original = vec![0u8; (w * h * 4) as usize];
        for y in 0..h {
            for x in 0..w {
                let idx = ((y * w + x) as usize) * 4;
                if x % 2 == 0 {
                    original[idx] = 200;
                    original[idx + 1] = 100;
                    original[idx + 2] = 60;
                    original[idx + 3] = 128;
                }
            }
        }
        let mut wm = original.clone();
        let _ = add_synthetic_gemini_watermark_rgba8(&mut wm, w, h, GeminiWatermarkSize::Small, 255.0);

        let mut rgb_only = wm.clone();
        let before_alpha: Vec<u8> = rgb_only.as_chunks::<4>().0.iter().map(|p| p[3]).collect();
        let _ = apply_gemini_dewatermark_rgba8(
            &mut rgb_only,
            w,
            h,
            GeminiDewatermarkParams { alpha_mode: GeminiAlphaMode::RgbOnly, force: true, ..Default::default() },
        );
        let after_alpha: Vec<u8> = rgb_only.as_chunks::<4>().0.iter().map(|p| p[3]).collect();
        assert_eq!(before_alpha, after_alpha, "RgbOnly must preserve input alpha untouched");

        let mut uncomp = wm;
        let (rep, _) = apply_gemini_dewatermark_rgba8(&mut uncomp, w, h, GeminiDewatermarkParams::default());
        assert!(rep.applied);
        let max_alpha_err = original
            .as_chunks::<4>()
            .0
            .iter()
            .zip(uncomp.as_chunks::<4>().0.iter())
            .map(|(a, b)| a[3].abs_diff(b[3]))
            .max()
            .unwrap_or(255);
        assert!(max_alpha_err <= 2, "expected near-lossless alpha recovery, max_alpha_err={max_alpha_err}");
        let max_rgb_err = original
            .as_chunks::<4>()
            .0
            .iter()
            .zip(uncomp.as_chunks::<4>().0.iter())
            .filter(|(a, _)| a[3] > 0)
            .flat_map(|(a, b)| [a[0].abs_diff(b[0]), a[1].abs_diff(b[1]), a[2].abs_diff(b[2])])
            .max()
            .unwrap_or(255);
        assert!(max_rgb_err <= 4, "expected clean straight RGB recovery on semi-transparent edge, err={max_rgb_err}");
    }

    #[test]
    fn gemini_skip_transparent_and_empty_transparent_canvas() {
        let (w, h) = (256u32, 256u32);
        let empty = vec![0u8; (w * h * 4) as usize];
        let mut buf = empty.clone();
        let (rep, dirty) = apply_gemini_dewatermark_rgba8(&mut buf, w, h, GeminiDewatermarkParams::default());
        assert!(!rep.detected);
        assert!(!rep.applied);
        assert!(dirty.is_empty());

        let mut forced = empty;
        let _ = apply_gemini_dewatermark_rgba8(
            &mut forced,
            w,
            h,
            GeminiDewatermarkParams { alpha_mode: GeminiAlphaMode::SkipTransparent, force: true, ..Default::default() },
        );
        assert!(forced.iter().all(|&b| b == 0));
    }
}
