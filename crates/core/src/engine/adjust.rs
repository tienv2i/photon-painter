//! Histograms, LUT helpers, and Color/Tonal Adjustment Filters implementing `PixelFilter`.

use crate::engine::filter::PixelFilter;
use crate::engine::selection::SelectionMask;
use crate::engine::surface::PixelRect;

/// 256-bin histogram for Rec.709 luma and R/G/B channels.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Histogram256 {
    pub luma: [u32; 256],
    pub r: [u32; 256],
    pub g: [u32; 256],
    pub b: [u32; 256],
    pub total_pixels: u64,
}

impl Default for Histogram256 {
    fn default() -> Self {
        Self {
            luma: [0; 256],
            r: [0; 256],
            g: [0; 256],
            b: [0; 256],
            total_pixels: 0,
        }
    }
}

#[inline]
fn rec709_luma(r: u8, g: u8, b: u8) -> u8 {
    (0.2126 * r as f32 + 0.7152 * g as f32 + 0.0722 * b as f32)
        .round()
        .clamp(0.0, 255.0) as u8
}

/// Compute a 256-bin histogram over `roi` of an RGBA8 buffer, skipping fully transparent (`a == 0`)
/// pixels and pixels outside `selection`.
pub fn compute_histogram_rgba(
    rgba: &[u8],
    width: u32,
    height: u32,
    roi: PixelRect,
    selection: Option<&SelectionMask>,
) -> Histogram256 {
    let mut hist = Histogram256::default();
    let Some(roi) = PixelRect::from_clamped(
        roi.x0 as i32,
        roi.y0 as i32,
        roi.x1 as i32,
        roi.y1 as i32,
        width,
        height,
    ) else {
        return hist;
    };
    let w = width as usize;
    let has_sel = selection.is_some_and(|s| !s.is_empty());

    for y in roi.y0..roi.y1 {
        for x in roi.x0..roi.x1 {
            if has_sel && selection.is_some_and(|s| s.alpha_at(x, y) <= 1e-4) {
                continue;
            }
            let off = ((y as usize) * w + (x as usize)) * 4;
            if rgba[off + 3] == 0 {
                continue;
            }
            let rv = rgba[off];
            let gv = rgba[off + 1];
            let bv = rgba[off + 2];
            let yv = rec709_luma(rv, gv, bv);
            hist.r[rv as usize] += 1;
            hist.g[gv as usize] += 1;
            hist.b[bv as usize] += 1;
            hist.luma[yv as usize] += 1;
            hist.total_pixels += 1;
        }
    }
    hist
}

/// Compute a 256-bin histogram over `roi` of an 8-bit `SelectionMask`, populating `luma`, `r`, `g`, `b` identically.
pub fn compute_histogram_mask(mask: &SelectionMask, roi: PixelRect) -> Histogram256 {
    let mut hist = Histogram256::default();
    let Some(roi) = PixelRect::from_clamped(
        roi.x0 as i32,
        roi.y0 as i32,
        roi.x1 as i32,
        roi.y1 as i32,
        mask.width(),
        mask.height(),
    ) else {
        return hist;
    };
    let w = mask.width() as usize;
    let raw = mask.raw_mask();
    for y in roi.y0..roi.y1 {
        for x in roi.x0..roi.x1 {
            let v = raw[(y as usize) * w + (x as usize)] as usize;
            hist.luma[v] += 1;
            hist.r[v] += 1;
            hist.g[v] += 1;
            hist.b[v] += 1;
            hist.total_pixels += 1;
        }
    }
    hist
}

/// Target channel for Levels / Curves adjustments.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum ChannelTarget {
    #[default]
    Rgb,
    Red,
    Green,
    Blue,
}

fn identity_lut() -> [u8; 256] {
    let mut lut = [0u8; 256];
    for (i, slot) in lut.iter_mut().enumerate() {
        *slot = i as u8;
    }
    lut
}

/// Apply per-channel 256-entry LUTs to `roi` of an RGBA8 buffer, preserving alpha.
#[allow(clippy::too_many_arguments)]
pub fn apply_rgb_lut_rgba(
    src: &[u8],
    dst: &mut [u8],
    width: u32,
    height: u32,
    roi: PixelRect,
    lut_r: &[u8; 256],
    lut_g: &[u8; 256],
    lut_b: &[u8; 256],
) {
    let Some(roi) = PixelRect::from_clamped(
        roi.x0 as i32,
        roi.y0 as i32,
        roi.x1 as i32,
        roi.y1 as i32,
        width,
        height,
    ) else {
        return;
    };
    let w = width as usize;
    for y in roi.y0..roi.y1 {
        for x in roi.x0..roi.x1 {
            let off = ((y as usize) * w + (x as usize)) * 4;
            dst[off] = lut_r[src[off] as usize];
            dst[off + 1] = lut_g[src[off + 1] as usize];
            dst[off + 2] = lut_b[src[off + 2] as usize];
            dst[off + 3] = src[off + 3];
        }
    }
}

/// Apply a 256-entry LUT to `roi` of an 8-bit grayscale mask buffer.
pub fn apply_gray_lut_mask(
    src: &[u8],
    dst: &mut [u8],
    width: u32,
    height: u32,
    roi: PixelRect,
    lut: &[u8; 256],
) {
    let Some(roi) = PixelRect::from_clamped(
        roi.x0 as i32,
        roi.y0 as i32,
        roi.x1 as i32,
        roi.y1 as i32,
        width,
        height,
    ) else {
        return;
    };
    let w = width as usize;
    for y in roi.y0..roi.y1 {
        for x in roi.x0..roi.x1 {
            let off = (y as usize) * w + (x as usize);
            dst[off] = lut[src[off] as usize];
        }
    }
}

/// Find `(low, high)` bin indices for `clip_frac` (e.g. `0.001` = 0.1%) percentile clipping.
fn percentile_bounds(bins: &[u32; 256], total: u64, clip_frac: f64) -> (u8, u8) {
    if total == 0 {
        return (0, 255);
    }
    let clip_count = ((total as f64) * clip_frac).floor() as u64;
    let mut acc = 0u64;
    let mut low = 0u8;
    for (i, &c) in bins.iter().enumerate() {
        acc += c as u64;
        if acc > clip_count {
            low = i as u8;
            break;
        }
    }
    acc = 0;
    let mut high = 255u8;
    for (i, &c) in bins.iter().enumerate().rev() {
        acc += c as u64;
        if acc > clip_count {
            high = i as u8;
            break;
        }
    }
    if high <= low { (0, 255) } else { (low, high) }
}

fn linear_stretch_lut(low: u8, high: u8) -> [u8; 256] {
    if high <= low {
        return identity_lut();
    }
    let span = (high - low) as f32;
    let mut lut = [0u8; 256];
    for (i, slot) in lut.iter_mut().enumerate() {
        let t = ((i as f32 - low as f32) / span).clamp(0.0, 1.0);
        *slot = (t * 255.0).round() as u8;
    }
    lut
}

fn histogram_gray_raw(src: &[u8], width: u32, height: u32, roi: PixelRect) -> ([u32; 256], u64) {
    let mut bins = [0u32; 256];
    let mut total = 0u64;
    let Some(roi) = PixelRect::from_clamped(
        roi.x0 as i32,
        roi.y0 as i32,
        roi.x1 as i32,
        roi.y1 as i32,
        width,
        height,
    ) else {
        return (bins, total);
    };
    let w = width as usize;
    for y in roi.y0..roi.y1 {
        for x in roi.x0..roi.x1 {
            let v = src[(y as usize) * w + (x as usize)] as usize;
            bins[v] += 1;
            total += 1;
        }
    }
    (bins, total)
}

/// Auto Contrast: 0.1% percentile clip on Rec.709 luma histogram -> uniform linear stretch.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct AutoContrastFilter;

impl PixelFilter for AutoContrastFilter {
    fn apply_rgba(&self, src: &[u8], dst: &mut [u8], width: u32, height: u32, roi: PixelRect) {
        let hist = compute_histogram_rgba(src, width, height, roi, None);
        let (lo, hi) = percentile_bounds(&hist.luma, hist.total_pixels, 0.001);
        let lut = linear_stretch_lut(lo, hi);
        apply_rgb_lut_rgba(src, dst, width, height, roi, &lut, &lut, &lut);
    }

    fn apply_mask(&self, src: &[u8], dst: &mut [u8], width: u32, height: u32, roi: PixelRect) {
        let (bins, total) = histogram_gray_raw(src, width, height, roi);
        let (lo, hi) = percentile_bounds(&bins, total, 0.001);
        let lut = linear_stretch_lut(lo, hi);
        apply_gray_lut_mask(src, dst, width, height, roi, &lut);
    }

    fn supports_mask(&self) -> bool {
        true
    }
}

/// Auto Levels: 0.1% percentile clip independently on R, G, B channels.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct AutoLevelsFilter;

impl PixelFilter for AutoLevelsFilter {
    fn apply_rgba(&self, src: &[u8], dst: &mut [u8], width: u32, height: u32, roi: PixelRect) {
        let hist = compute_histogram_rgba(src, width, height, roi, None);
        let (lr, hr) = percentile_bounds(&hist.r, hist.total_pixels, 0.001);
        let (lg, hg) = percentile_bounds(&hist.g, hist.total_pixels, 0.001);
        let (lb, hb) = percentile_bounds(&hist.b, hist.total_pixels, 0.001);
        let lut_r = linear_stretch_lut(lr, hr);
        let lut_g = linear_stretch_lut(lg, hg);
        let lut_b = linear_stretch_lut(lb, hb);
        apply_rgb_lut_rgba(src, dst, width, height, roi, &lut_r, &lut_g, &lut_b);
    }

    fn apply_mask(&self, src: &[u8], dst: &mut [u8], width: u32, height: u32, roi: PixelRect) {
        let (bins, total) = histogram_gray_raw(src, width, height, roi);
        let (lo, hi) = percentile_bounds(&bins, total, 0.001);
        let lut = linear_stretch_lut(lo, hi);
        apply_gray_lut_mask(src, dst, width, height, roi, &lut);
    }

    fn supports_mask(&self) -> bool {
        true
    }
}

/// Auto Color: 0.1% clip per channel + gray-world midtone gamma balance.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct AutoColorFilter;

impl PixelFilter for AutoColorFilter {
    fn apply_rgba(&self, src: &[u8], dst: &mut [u8], width: u32, height: u32, roi: PixelRect) {
        let hist = compute_histogram_rgba(src, width, height, roi, None);
        if hist.total_pixels == 0 {
            let id = identity_lut();
            apply_rgb_lut_rgba(src, dst, width, height, roi, &id, &id, &id);
            return;
        }
        let (lr, hr) = percentile_bounds(&hist.r, hist.total_pixels, 0.001);
        let (lg, hg) = percentile_bounds(&hist.g, hist.total_pixels, 0.001);
        let (lb, hb) = percentile_bounds(&hist.b, hist.total_pixels, 0.001);
        let mut lut_r = linear_stretch_lut(lr, hr);
        let mut lut_g = linear_stretch_lut(lg, hg);
        let mut lut_b = linear_stretch_lut(lb, hb);

        let mean_after = |bins: &[u32; 256], lut: &[u8; 256]| -> f64 {
            let mut sum = 0.0f64;
            for (i, &c) in bins.iter().enumerate() {
                sum += (lut[i] as f64 / 255.0) * (c as f64);
            }
            (sum / hist.total_pixels as f64).clamp(0.01, 0.99)
        };

        let mr = mean_after(&hist.r, &lut_r);
        let mg = mean_after(&hist.g, &lut_g);
        let mb = mean_after(&hist.b, &lut_b);
        let target = ((mr + mg + mb) / 3.0).clamp(0.01, 0.99);

        let apply_gamma = |lut: &mut [u8; 256], mean: f64| {
            let exp = (target.ln() / mean.ln()).clamp(0.5, 2.0) as f32;
            for v in lut.iter_mut() {
                let t = (*v as f32 / 255.0).powf(exp);
                *v = (t * 255.0).round().clamp(0.0, 255.0) as u8;
            }
        };

        apply_gamma(&mut lut_r, mr);
        apply_gamma(&mut lut_g, mg);
        apply_gamma(&mut lut_b, mb);

        apply_rgb_lut_rgba(src, dst, width, height, roi, &lut_r, &lut_g, &lut_b);
    }
}

/// Brightness & Contrast adjustment (`brightness` and `contrast` in `-100.0..=100.0`).
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct BrightnessContrastFilter {
    pub brightness: f32,
    pub contrast: f32,
}

impl BrightnessContrastFilter {
    pub fn build_lut(&self) -> [u8; 256] {
        let b = self.brightness.clamp(-100.0, 100.0) * 2.55;
        let c = self.contrast.clamp(-100.0, 100.0) * 2.55;
        let factor = (259.0 * (c + 255.0)) / (255.0 * (259.0 - c));
        let mut lut = [0u8; 256];
        for (i, slot) in lut.iter_mut().enumerate() {
            let v = factor * (i as f32 + b - 128.0) + 128.0;
            *slot = v.round().clamp(0.0, 255.0) as u8;
        }
        lut
    }
}

impl PixelFilter for BrightnessContrastFilter {
    fn apply_rgba(&self, src: &[u8], dst: &mut [u8], width: u32, height: u32, roi: PixelRect) {
        let lut = self.build_lut();
        apply_rgb_lut_rgba(src, dst, width, height, roi, &lut, &lut, &lut);
    }

    fn apply_mask(&self, src: &[u8], dst: &mut [u8], width: u32, height: u32, roi: PixelRect) {
        let lut = self.build_lut();
        apply_gray_lut_mask(src, dst, width, height, roi, &lut);
    }

    fn supports_mask(&self) -> bool {
        true
    }
}

/// Hue / Saturation / Lightness adjustment (`hue_deg` in `-180..180`, `saturation` & `lightness` in `-100..100`).
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct HslFilter {
    pub hue_deg: f32,
    pub saturation: f32,
    pub lightness: f32,
}

fn rgb_to_hsl(r: f32, g: f32, b: f32) -> (f32, f32, f32) {
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let l = (max + min) * 0.5;
    let d = max - min;
    if d <= 1e-6 {
        return (0.0, 0.0, l);
    }
    let s = if l > 0.5 {
        d / (2.0 - max - min)
    } else {
        d / (max + min)
    };
    let mut h = if (max - r).abs() <= 1e-6 {
        (g - b) / d + if g < b { 6.0 } else { 0.0 }
    } else if (max - g).abs() <= 1e-6 {
        (b - r) / d + 2.0
    } else {
        (r - g) / d + 4.0
    };
    h /= 6.0;
    (h, s, l)
}

fn hue_to_rgb(p: f32, q: f32, mut t: f32) -> f32 {
    if t < 0.0 {
        t += 1.0;
    }
    if t > 1.0 {
        t -= 1.0;
    }
    if t < 1.0 / 6.0 {
        p + (q - p) * 6.0 * t
    } else if t < 0.5 {
        q
    } else if t < 2.0 / 3.0 {
        p + (q - p) * (2.0 / 3.0 - t) * 6.0
    } else {
        p
    }
}

fn hsl_to_rgb(h: f32, s: f32, l: f32) -> (f32, f32, f32) {
    if s <= 1e-6 {
        return (l, l, l);
    }
    let q = if l < 0.5 {
        l * (1.0 + s)
    } else {
        l + s - l * s
    };
    let p = 2.0 * l - q;
    (
        hue_to_rgb(p, q, h + 1.0 / 3.0),
        hue_to_rgb(p, q, h),
        hue_to_rgb(p, q, h - 1.0 / 3.0),
    )
}

impl PixelFilter for HslFilter {
    fn apply_rgba(&self, src: &[u8], dst: &mut [u8], width: u32, height: u32, roi: PixelRect) {
        let Some(roi) = PixelRect::from_clamped(
            roi.x0 as i32,
            roi.y0 as i32,
            roi.x1 as i32,
            roi.y1 as i32,
            width,
            height,
        ) else {
            return;
        };
        let w = width as usize;
        let dh = self.hue_deg / 360.0;
        let ds = (self.saturation / 100.0).clamp(-1.0, 1.0);
        let dl = (self.lightness / 100.0).clamp(-1.0, 1.0);

        for y in roi.y0..roi.y1 {
            for x in roi.x0..roi.x1 {
                let off = ((y as usize) * w + (x as usize)) * 4;
                let (h, s, l) = rgb_to_hsl(
                    src[off] as f32 / 255.0,
                    src[off + 1] as f32 / 255.0,
                    src[off + 2] as f32 / 255.0,
                );
                let nh = (h + dh).rem_euclid(1.0);
                let ns = if ds >= 0.0 {
                    if s > 1e-5 {
                        (s + (1.0 - s) * ds).clamp(0.0, 1.0)
                    } else {
                        0.0
                    }
                } else {
                    (s * (1.0 + ds)).clamp(0.0, 1.0)
                };
                let nl = if dl >= 0.0 {
                    (l + (1.0 - l) * dl).clamp(0.0, 1.0)
                } else {
                    (l * (1.0 + dl)).clamp(0.0, 1.0)
                };
                let (nr, ng, nb) = hsl_to_rgb(nh, ns, nl);
                dst[off] = (nr * 255.0).round().clamp(0.0, 255.0) as u8;
                dst[off + 1] = (ng * 255.0).round().clamp(0.0, 255.0) as u8;
                dst[off + 2] = (nb * 255.0).round().clamp(0.0, 255.0) as u8;
                dst[off + 3] = src[off + 3];
            }
        }
    }
}

/// Levels adjustment with input/output black/white points and midtone gamma.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LevelsFilter {
    pub channel: ChannelTarget,
    pub in_black: u8,
    pub gamma: f32,
    pub in_white: u8,
    pub out_black: u8,
    pub out_white: u8,
}

impl Default for LevelsFilter {
    fn default() -> Self {
        Self {
            channel: ChannelTarget::Rgb,
            in_black: 0,
            gamma: 1.0,
            in_white: 255,
            out_black: 0,
            out_white: 255,
        }
    }
}

impl LevelsFilter {
    pub fn build_lut(&self) -> [u8; 256] {
        let in_b = self.in_black as f32;
        let in_w = (self.in_white as f32).max(in_b + 1.0);
        let inv_gamma = 1.0 / self.gamma.clamp(0.1, 10.0);
        let out_b = self.out_black as f32;
        let out_w = self.out_white as f32;
        let mut lut = [0u8; 256];
        for (i, slot) in lut.iter_mut().enumerate() {
            let t = ((i as f32 - in_b) / (in_w - in_b)).clamp(0.0, 1.0);
            let g = t.powf(inv_gamma);
            *slot = (out_b + g * (out_w - out_b)).round().clamp(0.0, 255.0) as u8;
        }
        lut
    }
}

impl PixelFilter for LevelsFilter {
    fn apply_rgba(&self, src: &[u8], dst: &mut [u8], width: u32, height: u32, roi: PixelRect) {
        let lut = self.build_lut();
        let id = identity_lut();
        match self.channel {
            ChannelTarget::Rgb => {
                apply_rgb_lut_rgba(src, dst, width, height, roi, &lut, &lut, &lut)
            }
            ChannelTarget::Red => apply_rgb_lut_rgba(src, dst, width, height, roi, &lut, &id, &id),
            ChannelTarget::Green => {
                apply_rgb_lut_rgba(src, dst, width, height, roi, &id, &lut, &id)
            }
            ChannelTarget::Blue => apply_rgb_lut_rgba(src, dst, width, height, roi, &id, &id, &lut),
        }
    }

    fn apply_mask(&self, src: &[u8], dst: &mut [u8], width: u32, height: u32, roi: PixelRect) {
        let lut = self.build_lut();
        apply_gray_lut_mask(src, dst, width, height, roi, &lut);
    }

    fn supports_mask(&self) -> bool {
        true
    }
}

/// Tone Curves adjustment using Fritsch-Carlson monotone cubic Hermite interpolation.
#[derive(Debug, Clone, PartialEq)]
pub struct CurvesFilter {
    pub channel: ChannelTarget,
    pub points: Vec<(f32, f32)>,
}

impl Default for CurvesFilter {
    fn default() -> Self {
        Self {
            channel: ChannelTarget::Rgb,
            points: vec![(0.0, 0.0), (1.0, 1.0)],
        }
    }
}

impl CurvesFilter {
    /// Build a 256-entry LUT using Fritsch-Carlson monotone cubic Hermite spline interpolation.
    pub fn build_lut(&self) -> [u8; 256] {
        if self.points.is_empty() {
            return identity_lut();
        }
        let mut pts: Vec<(f32, f32)> = self
            .points
            .iter()
            .map(|&(x, y)| (x.clamp(0.0, 1.0), y.clamp(0.0, 1.0)))
            .collect();
        pts.sort_by(|a, b| a.0.total_cmp(&b.0));

        // Deduplicate coincident x-coordinates (keep last y for identical x).
        let mut clean: Vec<(f32, f32)> = Vec::with_capacity(pts.len());
        for (x, y) in pts {
            if let Some(last) = clean.last_mut()
                && (x - last.0).abs() < 1e-5
            {
                last.1 = y;
            } else {
                clean.push((x, y));
            }
        }

        if clean.len() == 1 {
            let v = (clean[0].1 * 255.0).round().clamp(0.0, 255.0) as u8;
            return [v; 256];
        }

        let n = clean.len();
        let mut h = vec![0.0f32; n - 1];
        let mut delta = vec![0.0f32; n - 1];
        for i in 0..(n - 1) {
            h[i] = clean[i + 1].0 - clean[i].0;
            delta[i] = (clean[i + 1].1 - clean[i].1) / h[i];
        }

        let mut m = vec![0.0f32; n];
        m[0] = delta[0];
        m[n - 1] = delta[n - 2];
        for i in 1..(n - 1) {
            if delta[i - 1] * delta[i] <= 0.0 {
                m[i] = 0.0;
            } else {
                m[i] = 0.5 * (delta[i - 1] + delta[i]);
            }
        }

        // Fritsch-Carlson monotonicity constraints
        for i in 0..(n - 1) {
            if delta[i].abs() < 1e-6 {
                m[i] = 0.0;
                m[i + 1] = 0.0;
            } else {
                let alpha = m[i] / delta[i];
                let beta = m[i + 1] / delta[i];
                let sq = alpha * alpha + beta * beta;
                if sq > 9.0 {
                    let tau = 3.0 / sq.sqrt();
                    m[i] = tau * alpha * delta[i];
                    m[i + 1] = tau * beta * delta[i];
                }
            }
        }

        let mut lut = [0u8; 256];
        let mut seg = 0usize;
        for (i, slot) in lut.iter_mut().enumerate() {
            let x = i as f32 / 255.0;
            let y = if x <= clean[0].0 {
                clean[0].1
            } else if x >= clean[n - 1].0 {
                clean[n - 1].1
            } else {
                while seg + 1 < n - 1 && x > clean[seg + 1].0 {
                    seg += 1;
                }
                let t = ((x - clean[seg].0) / h[seg]).clamp(0.0, 1.0);
                let t2 = t * t;
                let t3 = t2 * t;
                let h00 = 2.0 * t3 - 3.0 * t2 + 1.0;
                let h10 = t3 - 2.0 * t2 + t;
                let h01 = -2.0 * t3 + 3.0 * t2;
                let h11 = t3 - t2;
                (h00 * clean[seg].1
                    + h10 * h[seg] * m[seg]
                    + h01 * clean[seg + 1].1
                    + h11 * h[seg] * m[seg + 1])
                    .clamp(0.0, 1.0)
            };
            *slot = (y * 255.0).round().clamp(0.0, 255.0) as u8;
        }
        lut
    }
}

impl PixelFilter for CurvesFilter {
    fn apply_rgba(&self, src: &[u8], dst: &mut [u8], width: u32, height: u32, roi: PixelRect) {
        let lut = self.build_lut();
        let id = identity_lut();
        match self.channel {
            ChannelTarget::Rgb => {
                apply_rgb_lut_rgba(src, dst, width, height, roi, &lut, &lut, &lut)
            }
            ChannelTarget::Red => apply_rgb_lut_rgba(src, dst, width, height, roi, &lut, &id, &id),
            ChannelTarget::Green => {
                apply_rgb_lut_rgba(src, dst, width, height, roi, &id, &lut, &id)
            }
            ChannelTarget::Blue => apply_rgb_lut_rgba(src, dst, width, height, roi, &id, &id, &lut),
        }
    }

    fn apply_mask(&self, src: &[u8], dst: &mut [u8], width: u32, height: u32, roi: PixelRect) {
        let lut = self.build_lut();
        apply_gray_lut_mask(src, dst, width, height, roi, &lut);
    }

    fn supports_mask(&self) -> bool {
        true
    }
}

/// Invert colors (RGB invert preserving alpha; Gray8 `255 - v`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct InvertFilter;

impl PixelFilter for InvertFilter {
    fn apply_rgba(&self, src: &[u8], dst: &mut [u8], width: u32, height: u32, roi: PixelRect) {
        let mut lut = [0u8; 256];
        for (i, slot) in lut.iter_mut().enumerate() {
            *slot = 255 - i as u8;
        }
        apply_rgb_lut_rgba(src, dst, width, height, roi, &lut, &lut, &lut);
    }

    fn apply_mask(&self, src: &[u8], dst: &mut [u8], width: u32, height: u32, roi: PixelRect) {
        let mut lut = [0u8; 256];
        for (i, slot) in lut.iter_mut().enumerate() {
            *slot = 255 - i as u8;
        }
        apply_gray_lut_mask(src, dst, width, height, roi, &lut);
    }

    fn supports_mask(&self) -> bool {
        true
    }
}

/// Desaturate RGB using Rec.709 luminance, preserving alpha.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct DesaturateFilter;

impl PixelFilter for DesaturateFilter {
    fn apply_rgba(&self, src: &[u8], dst: &mut [u8], width: u32, height: u32, roi: PixelRect) {
        let Some(roi) = PixelRect::from_clamped(
            roi.x0 as i32,
            roi.y0 as i32,
            roi.x1 as i32,
            roi.y1 as i32,
            width,
            height,
        ) else {
            return;
        };
        let w = width as usize;
        for y in roi.y0..roi.y1 {
            for x in roi.x0..roi.x1 {
                let off = ((y as usize) * w + (x as usize)) * 4;
                let yv = rec709_luma(src[off], src[off + 1], src[off + 2]);
                dst[off] = yv;
                dst[off + 1] = yv;
                dst[off + 2] = yv;
                dst[off + 3] = src[off + 3];
            }
        }
    }
}
