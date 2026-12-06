//! Additional Color/Tonal Adjustment Filters implementing `PixelFilter`:
//! `ColorBalanceFilter`, `ThresholdFilter`, `PosterizeFilter`, and `GradientMapFilter`.

use crate::engine::adjust::{apply_gray_lut_mask, apply_rgb_lut_rgba};
use crate::engine::filter::PixelFilter;
use crate::engine::surface::PixelRect;

#[inline]
fn rec709_luma(r: u8, g: u8, b: u8) -> u8 {
    (0.2126 * r as f32 + 0.7152 * g as f32 + 0.0722 * b as f32)
        .round()
        .clamp(0.0, 255.0) as u8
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

/// Smooth GIMP-style tonal transfer weights `(shadows, midtones, highlights)` for `v in [0, 1]`.
#[inline]
fn tonal_weights(v: f32) -> (f32, f32, f32) {
    const A: f32 = 0.25;
    const B: f32 = 0.333;
    const SCALE: f32 = 0.7;

    let low = ((v - B) / -A + 0.5).clamp(0.0, 1.0) * SCALE;
    let mid =
        ((v - B) / A + 0.5).clamp(0.0, 1.0) * ((v + B - 1.0) / -A + 0.5).clamp(0.0, 1.0) * SCALE;
    let high = ((v + B - 1.0) / A + 0.5).clamp(0.0, 1.0) * SCALE;
    (low, mid, high)
}

/// Color Balance adjustment across Shadows, Midtones, and Highlights (`-100.0..=100.0` per axis).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ColorBalanceFilter {
    pub shadows: [f32; 3], // Cyan-Red, Magenta-Green, Yellow-Blue in -100.0..=100.0
    pub midtones: [f32; 3], // -100.0..=100.0
    pub highlights: [f32; 3], // -100.0..=100.0
    pub preserve_luminosity: bool,
}

impl Default for ColorBalanceFilter {
    fn default() -> Self {
        Self {
            shadows: [0.0; 3],
            midtones: [0.0; 3],
            highlights: [0.0; 3],
            preserve_luminosity: true,
        }
    }
}

impl ColorBalanceFilter {
    fn is_identity(&self) -> bool {
        self.shadows.iter().all(|&v| v.abs() <= 1e-6)
            && self.midtones.iter().all(|&v| v.abs() <= 1e-6)
            && self.highlights.iter().all(|&v| v.abs() <= 1e-6)
    }
}

impl PixelFilter for ColorBalanceFilter {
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
        if self.is_identity() {
            for y in roi.y0..roi.y1 {
                for x in roi.x0..roi.x1 {
                    let off = ((y as usize) * w + (x as usize)) * 4;
                    dst[off..off + 4].copy_from_slice(&src[off..off + 4]);
                }
            }
            return;
        }

        let s_adj = [
            self.shadows[0].clamp(-100.0, 100.0) / 100.0,
            self.shadows[1].clamp(-100.0, 100.0) / 100.0,
            self.shadows[2].clamp(-100.0, 100.0) / 100.0,
        ];
        let m_adj = [
            self.midtones[0].clamp(-100.0, 100.0) / 100.0,
            self.midtones[1].clamp(-100.0, 100.0) / 100.0,
            self.midtones[2].clamp(-100.0, 100.0) / 100.0,
        ];
        let h_adj = [
            self.highlights[0].clamp(-100.0, 100.0) / 100.0,
            self.highlights[1].clamp(-100.0, 100.0) / 100.0,
            self.highlights[2].clamp(-100.0, 100.0) / 100.0,
        ];

        for y in roi.y0..roi.y1 {
            for x in roi.x0..roi.x1 {
                let off = ((y as usize) * w + (x as usize)) * 4;
                let a = src[off + 3];
                if a == 0 {
                    dst[off..off + 4].copy_from_slice(&src[off..off + 4]);
                    continue;
                }

                let r = src[off] as f32 / 255.0;
                let g = src[off + 1] as f32 / 255.0;
                let b = src[off + 2] as f32 / 255.0;

                let (wr_l, wr_m, wr_h) = tonal_weights(r);
                let (wg_l, wg_m, wg_h) = tonal_weights(g);
                let (wb_l, wb_m, wb_h) = tonal_weights(b);

                let mut nr =
                    (r + s_adj[0] * wr_l + m_adj[0] * wr_m + h_adj[0] * wr_h).clamp(0.0, 1.0);
                let mut ng =
                    (g + s_adj[1] * wg_l + m_adj[1] * wg_m + h_adj[1] * wg_h).clamp(0.0, 1.0);
                let mut nb =
                    (b + s_adj[2] * wb_l + m_adj[2] * wb_m + h_adj[2] * wb_h).clamp(0.0, 1.0);

                if self.preserve_luminosity {
                    let (_, _, l_orig) = rgb_to_hsl(r, g, b);
                    let (h_new, s_new, _) = rgb_to_hsl(nr, ng, nb);
                    (nr, ng, nb) = hsl_to_rgb(h_new, s_new, l_orig);
                }

                dst[off] = (nr * 255.0).round().clamp(0.0, 255.0) as u8;
                dst[off + 1] = (ng * 255.0).round().clamp(0.0, 255.0) as u8;
                dst[off + 2] = (nb * 255.0).round().clamp(0.0, 255.0) as u8;
                dst[off + 3] = a;
            }
        }
    }
}

/// Binary Threshold adjustment based on Rec.709 luma (RGBA) or raw value (Gray8 mask).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ThresholdFilter {
    pub level: u8,
}

impl Default for ThresholdFilter {
    fn default() -> Self {
        Self { level: 128 }
    }
}

impl PixelFilter for ThresholdFilter {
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
                let luma = rec709_luma(src[off], src[off + 1], src[off + 2]);
                let v = if luma >= self.level { 255 } else { 0 };
                dst[off] = v;
                dst[off + 1] = v;
                dst[off + 2] = v;
                dst[off + 3] = src[off + 3];
            }
        }
    }

    fn apply_mask(&self, src: &[u8], dst: &mut [u8], width: u32, height: u32, roi: PixelRect) {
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
                dst[off] = if src[off] >= self.level { 255 } else { 0 };
            }
        }
    }

    fn supports_mask(&self) -> bool {
        true
    }
}

/// Posterize adjustment quantizing each channel into `levels` (`2..=64`) evenly spaced steps.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PosterizeFilter {
    pub levels: u8,
}

impl Default for PosterizeFilter {
    fn default() -> Self {
        Self { levels: 4 }
    }
}

impl PosterizeFilter {
    /// Build a 256-entry quantization LUT for the configured `levels` (clamped to `2..=64`).
    pub fn build_lut(&self) -> [u8; 256] {
        let levels = self.levels.clamp(2, 64);
        let steps = (levels - 1) as f32;
        let mut lut = [0u8; 256];
        for (c, slot) in lut.iter_mut().enumerate() {
            *slot = ((c as f32 / 255.0 * steps).round() / steps * 255.0)
                .round()
                .clamp(0.0, 255.0) as u8;
        }
        lut
    }
}

impl PixelFilter for PosterizeFilter {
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

/// Gradient Map adjustment mapping Rec.709 luminance through an interpolated RGBA stop ramp.
#[derive(Debug, Clone, PartialEq)]
pub struct GradientMapFilter {
    pub stops: Vec<(f32, [u8; 4])>,
    pub reverse: bool,
}

impl Default for GradientMapFilter {
    fn default() -> Self {
        Self {
            stops: vec![
                (0.0, [20, 20, 40, 255]),
                (0.5, [190, 60, 80, 255]),
                (1.0, [250, 230, 160, 255]),
            ],
            reverse: false,
        }
    }
}

impl GradientMapFilter {
    /// Classic black-to-white grayscale gradient map.
    pub fn preset_black_white() -> Self {
        Self {
            stops: vec![(0.0, [0, 0, 0, 255]), (1.0, [255, 255, 255, 255])],
            reverse: false,
        }
    }

    /// Warm sepia tone gradient map.
    pub fn preset_sepia() -> Self {
        Self {
            stops: vec![
                (0.0, [28, 18, 12, 255]),
                (0.5, [145, 102, 62, 255]),
                (1.0, [248, 232, 200, 255]),
            ],
            reverse: false,
        }
    }

    /// Warm duotone sunset gradient map.
    pub fn preset_duotone_sunset() -> Self {
        Self::default()
    }

    /// Deep-navy to electric-cyan gradient map.
    pub fn preset_cyber_teal() -> Self {
        Self {
            stops: vec![
                (0.0, [8, 16, 32, 255]),
                (0.5, [0, 145, 165, 255]),
                (1.0, [180, 255, 245, 255]),
            ],
            reverse: false,
        }
    }

    fn sample_sorted(sorted: &[(f32, [u8; 4])], t: f32) -> [u8; 4] {
        if sorted.is_empty() {
            let v = (t.clamp(0.0, 1.0) * 255.0).round() as u8;
            return [v, v, v, 255];
        }
        if sorted.len() == 1 || t <= sorted[0].0 {
            return sorted[0].1;
        }
        let last = sorted.len() - 1;
        if t >= sorted[last].0 {
            return sorted[last].1;
        }

        for pair in sorted.windows(2) {
            let (p0, c0) = pair[0];
            let (p1, c1) = pair[1];
            if t <= p1 {
                let span = p1 - p0;
                if span <= 1e-6 {
                    return c1;
                }
                let frac = ((t - p0) / span).clamp(0.0, 1.0);
                return [
                    lerp_u8(c0[0], c1[0], frac),
                    lerp_u8(c0[1], c1[1], frac),
                    lerp_u8(c0[2], c1[2], frac),
                    lerp_u8(c0[3], c1[3], frac),
                ];
            }
        }
        sorted[last].1
    }

    /// Build a 256-entry RGBA LUT indexed by Rec.709 luma `0..=255`.
    pub fn build_lut(&self) -> [[u8; 4]; 256] {
        let mut sorted: Vec<(f32, [u8; 4])> = self
            .stops
            .iter()
            .map(|&(pos, rgba)| (pos.clamp(0.0, 1.0), rgba))
            .collect();
        sorted.sort_by(|a, b| a.0.total_cmp(&b.0));

        let mut lut = [[0u8; 4]; 256];
        for (i, slot) in lut.iter_mut().enumerate() {
            let mut t = i as f32 / 255.0;
            if self.reverse {
                t = 1.0 - t;
            }
            *slot = Self::sample_sorted(&sorted, t);
        }
        lut
    }
}

#[inline]
fn lerp_u8(a: u8, b: u8, t: f32) -> u8 {
    (a as f32 + (b as f32 - a as f32) * t)
        .round()
        .clamp(0.0, 255.0) as u8
}

impl PixelFilter for GradientMapFilter {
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

        let lut = self.build_lut();
        let w = width as usize;
        for y in roi.y0..roi.y1 {
            for x in roi.x0..roi.x1 {
                let off = ((y as usize) * w + (x as usize)) * 4;
                let yv = rec709_luma(src[off], src[off + 1], src[off + 2]);
                let mapped = lut[yv as usize];
                dst[off] = mapped[0];
                dst[off + 1] = mapped[1];
                dst[off + 2] = mapped[2];
                dst[off + 3] = ((src[off + 3] as u16 * mapped[3] as u16 + 127) / 255) as u8;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn color_balance_identity_tonal_shift_and_preserve_luminosity() {
        let full = PixelRect {
            x0: 0,
            y0: 0,
            x1: 3,
            y1: 1,
        };
        // Transparent pixel with non-zero RGB, neutral mid-gray, and bright pixel
        let src = [
            42, 84, 126, 0, // a == 0 must be skipped
            128, 128, 128, 255, // midtone gray
            220, 220, 220, 200, // highlight gray
        ];
        let mut dst = vec![0u8; src.len()];

        // Default filter is identity
        let id = ColorBalanceFilter::default();
        assert!(!id.supports_mask());
        id.apply_rgba(&src, &mut dst, 3, 1, full);
        assert_eq!(dst, src);

        // Positive midtones red shift with preserve_luminosity = true
        let red_preserve = ColorBalanceFilter {
            midtones: [60.0, 0.0, 0.0],
            preserve_luminosity: true,
            ..Default::default()
        };
        red_preserve.apply_rgba(&src, &mut dst, 3, 1, full);
        // Transparent pixel preserved unmodified
        assert_eq!(&dst[0..4], &[42, 84, 126, 0]);
        // Mid-gray shifts toward red while lowering G/B to preserve HSL lightness
        assert!(dst[4] > 128);
        assert_eq!(dst[5], dst[6]);
        assert!(dst[5] < 128);
        assert_eq!(dst[7], 255);
        let (_, _, l_before) = rgb_to_hsl(128.0 / 255.0, 128.0 / 255.0, 128.0 / 255.0);
        let (_, _, l_after) = rgb_to_hsl(
            dst[4] as f32 / 255.0,
            dst[5] as f32 / 255.0,
            dst[6] as f32 / 255.0,
        );
        assert!((l_before - l_after).abs() < 0.02);

        // Without luminosity preservation, G and B stay at 128
        let red_raw = ColorBalanceFilter {
            midtones: [60.0, 0.0, 0.0],
            preserve_luminosity: false,
            ..Default::default()
        };
        red_raw.apply_rgba(&src, &mut dst, 3, 1, full);
        assert!(dst[4] > 128);
        assert_eq!(dst[5], 128);
        assert_eq!(dst[6], 128);
    }

    #[test]
    fn threshold_rgba_mask_and_edge_cases() {
        let full = PixelRect {
            x0: 0,
            y0: 0,
            x1: 3,
            y1: 1,
        };
        // Luma values: (0,0,0)->0, (128,128,128)->128, (254,254,254)->254
        let src = [0, 0, 0, 100, 128, 128, 128, 200, 254, 254, 254, 255];
        let mut dst = vec![0u8; src.len()];

        let f = ThresholdFilter::default();
        assert_eq!(f.level, 128);
        assert!(f.supports_mask());
        f.apply_rgba(&src, &mut dst, 3, 1, full);
        assert_eq!(&dst[0..4], &[0, 0, 0, 100]);
        assert_eq!(&dst[4..8], &[255, 255, 255, 200]);
        assert_eq!(&dst[8..12], &[255, 255, 255, 255]);

        // Mask path
        let src_mask = [0u8, 127, 128, 255];
        let mut dst_mask = [0u8; 4];
        f.apply_mask(
            &src_mask,
            &mut dst_mask,
            4,
            1,
            PixelRect {
                x0: 0,
                y0: 0,
                x1: 4,
                y1: 1,
            },
        );
        assert_eq!(dst_mask, [0, 0, 255, 255]);

        // Edge cases: level = 0 and level = 255
        ThresholdFilter { level: 0 }.apply_mask(
            &src_mask,
            &mut dst_mask,
            4,
            1,
            PixelRect {
                x0: 0,
                y0: 0,
                x1: 4,
                y1: 1,
            },
        );
        assert_eq!(dst_mask, [255, 255, 255, 255]);

        ThresholdFilter { level: 255 }.apply_mask(
            &src_mask,
            &mut dst_mask,
            4,
            1,
            PixelRect {
                x0: 0,
                y0: 0,
                x1: 4,
                y1: 1,
            },
        );
        assert_eq!(dst_mask, [0, 0, 0, 255]);
    }

    #[test]
    fn posterize_levels_clamping_rgba_and_mask() {
        let f = PosterizeFilter::default();
        assert_eq!(f.levels, 4);
        assert!(f.supports_mask());

        // 4 levels => {0, 85, 170, 255}
        let lut = f.build_lut();
        assert_eq!(lut[0], 0);
        assert_eq!(lut[85], 85);
        assert_eq!(lut[170], 170);
        assert_eq!(lut[255], 255);
        for &v in &lut {
            assert!(matches!(v, 0 | 85 | 170 | 255));
        }

        // Clamping levels < 2 to 2 => {0, 255}
        let min_clamped = PosterizeFilter { levels: 0 }.build_lut();
        assert_eq!(min_clamped, PosterizeFilter { levels: 2 }.build_lut());
        assert_eq!(min_clamped[127], 0);
        assert_eq!(min_clamped[128], 255);

        // Clamping levels > 64 to 64
        let max_clamped = PosterizeFilter { levels: 200 }.build_lut();
        assert_eq!(max_clamped, PosterizeFilter { levels: 64 }.build_lut());

        let src = [40, 120, 220, 177];
        let mut dst = [0u8; 4];
        let roi = PixelRect {
            x0: 0,
            y0: 0,
            x1: 1,
            y1: 1,
        };
        f.apply_rgba(&src, &mut dst, 1, 1, roi);
        assert_eq!(dst, [0, 85, 255, 177]);

        let src_mask = [0u8, 60, 150, 255];
        let mut dst_mask = [0u8; 4];
        f.apply_mask(
            &src_mask,
            &mut dst_mask,
            4,
            1,
            PixelRect {
                x0: 0,
                y0: 0,
                x1: 4,
                y1: 1,
            },
        );
        assert_eq!(dst_mask, [0, 85, 170, 255]);
    }

    #[test]
    fn gradient_map_presets_reverse_stops_and_empty() {
        let roi = PixelRect {
            x0: 0,
            y0: 0,
            x1: 3,
            y1: 1,
        };
        let src = [0, 0, 0, 255, 128, 128, 128, 128, 255, 255, 255, 200];
        let mut dst = vec![0u8; src.len()];

        // Default / sunset endpoints and reverse
        let sunset = GradientMapFilter::preset_duotone_sunset();
        assert!(!sunset.supports_mask());
        assert_eq!(sunset, GradientMapFilter::default());
        sunset.apply_rgba(&src, &mut dst, 3, 1, roi);
        assert_eq!(&dst[0..4], &[20, 20, 40, 255]);
        assert_eq!(&dst[8..12], &[250, 230, 160, 200]);

        let reversed = GradientMapFilter {
            reverse: true,
            ..sunset
        };
        reversed.apply_rgba(&src, &mut dst, 3, 1, roi);
        assert_eq!(&dst[0..4], &[250, 230, 160, 255]);
        assert_eq!(&dst[8..12], &[20, 20, 40, 200]);

        // Other presets produce distinct valid ramps
        let bw = GradientMapFilter::preset_black_white();
        bw.apply_rgba(&src, &mut dst, 3, 1, roi);
        assert_eq!(&dst[0..4], &[0, 0, 0, 255]);
        assert_eq!(&dst[4..8], &[128, 128, 128, 128]);
        assert_eq!(&dst[8..12], &[255, 255, 255, 200]);

        let sepia = GradientMapFilter::preset_sepia();
        sepia.apply_rgba(&src, &mut dst, 3, 1, roi);
        assert_eq!(&dst[0..4], &[28, 18, 12, 255]);

        let cyber = GradientMapFilter::preset_cyber_teal();
        cyber.apply_rgba(&src, &mut dst, 3, 1, roi);
        assert_eq!(&dst[8..12], &[180, 255, 245, 200]);

        // Unsorted stops & stop alpha scaling
        let custom = GradientMapFilter {
            stops: vec![(1.0, [200, 100, 50, 128]), (0.0, [10, 20, 30, 255])],
            reverse: false,
        };
        custom.apply_rgba(&src, &mut dst, 3, 1, roi);
        assert_eq!(&dst[0..4], &[10, 20, 30, 255]);
        assert_eq!(&dst[8..11], &[200, 100, 50]);
        assert_eq!(dst[11], 100); // 200 * (128 / 255) ~= 100

        // Empty stops fallback (black-to-white)
        let empty = GradientMapFilter {
            stops: Vec::new(),
            reverse: false,
        };
        empty.apply_rgba(&src, &mut dst, 3, 1, roi);
        assert_eq!(&dst[0..4], &[0, 0, 0, 255]);
        assert_eq!(&dst[8..12], &[255, 255, 255, 200]);
    }

    #[test]
    fn roi_clamping_preserves_outside_pixels_and_handles_out_of_bounds() {
        let (w, h) = (4u32, 4u32);
        let mut src = vec![0u8; (w * h * 4) as usize];
        let mut src_mask = vec![0u8; (w * h) as usize];
        for i in 0..(w * h) as usize {
            src[i * 4..i * 4 + 4].copy_from_slice(&[80, 140, 200, 255]);
            src_mask[i] = 140;
        }

        let sub_roi = PixelRect {
            x0: 1,
            y0: 1,
            x1: 10, // intentionally exceeds width; clamped to 4
            y1: 3,
        };
        let oob_roi = PixelRect {
            x0: 10,
            y0: 10,
            x1: 20,
            y1: 20,
        };

        let filters: Vec<Box<dyn PixelFilter>> = vec![
            Box::new(ColorBalanceFilter {
                midtones: [50.0, -30.0, 20.0],
                ..Default::default()
            }),
            Box::new(ThresholdFilter { level: 128 }),
            Box::new(PosterizeFilter { levels: 3 }),
            Box::new(GradientMapFilter::preset_cyber_teal()),
        ];

        for filter in &filters {
            let mut dst = src.clone();
            filter.apply_rgba(&src, &mut dst, w, h, sub_roi);
            for y in 0..h {
                for x in 0..w {
                    let off = ((y * w + x) * 4) as usize;
                    let inside = x >= 1 && x < w && (1..3).contains(&y);
                    if inside {
                        assert_ne!(&dst[off..off + 4], &src[off..off + 4]);
                    } else {
                        assert_eq!(&dst[off..off + 4], &src[off..off + 4]);
                    }
                }
            }

            // Out-of-bounds ROI is a clean no-op
            let mut dst_oob = src.clone();
            filter.apply_rgba(&src, &mut dst_oob, w, h, oob_roi);
            assert_eq!(dst_oob, src);

            if filter.supports_mask() {
                let mut dst_mask = src_mask.clone();
                filter.apply_mask(&src_mask, &mut dst_mask, w, h, sub_roi);
                for y in 0..h {
                    for x in 0..w {
                        let off = (y * w + x) as usize;
                        let inside = x >= 1 && x < w && (1..3).contains(&y);
                        if inside {
                            assert_ne!(dst_mask[off], src_mask[off]);
                        } else {
                            assert_eq!(dst_mask[off], src_mask[off]);
                        }
                    }
                }

                let mut dst_mask_oob = src_mask.clone();
                filter.apply_mask(&src_mask, &mut dst_mask_oob, w, h, oob_roi);
                assert_eq!(dst_mask_oob, src_mask);
            }
        }
    }
}
