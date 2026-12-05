//! Tier 1 Gradient Engine (Linear, Bilinear, Radial, Square, Conical, Spiral) with 4×4 Bayer
//! dithering, blend modes, alpha lock, and Quick Mask rendering (0% GUI dependencies).

use std::f64::consts::TAU;

use painter_protocol::{GradientKind, GradientParams, GradientRepeat, GradientStop};

use crate::engine::blend::composite_stroke_pixel;
use crate::engine::selection::SelectionMask;
use crate::engine::surface::{PixelPatchUndo, PixelRect, extract_rgba_patch};

/// Normalized 4×4 Bayer ordered dithering threshold matrix in `[0.0, 1.0)`.
const BAYER_4X4: [[f32; 4]; 4] = [
    [0.0 / 16.0, 8.0 / 16.0, 2.0 / 16.0, 10.0 / 16.0],
    [12.0 / 16.0, 4.0 / 16.0, 14.0 / 16.0, 6.0 / 16.0],
    [3.0 / 16.0, 11.0 / 16.0, 1.0 / 16.0, 9.0 / 16.0],
    [15.0 / 16.0, 7.0 / 16.0, 13.0 / 16.0, 5.0 / 16.0],
];

/// Sample a gradient color/alpha ramp at parameter `t`, applying `repeat` and `reverse` and
/// linearly interpolating across sorted `stops`. Returns `[r, g, b, a]` in `0.0..=1.0`.
pub fn sample_gradient_ramp(
    stops: &[GradientStop],
    t: f64,
    repeat: GradientRepeat,
    reverse: bool,
) -> [f32; 4] {
    if stops.is_empty() {
        return [0.0, 0.0, 0.0, 0.0];
    }

    let t = if t.is_finite() { t } else { 0.0 };
    let mut u = match repeat {
        GradientRepeat::None => t.clamp(0.0, 1.0),
        GradientRepeat::Forwards => t.rem_euclid(1.0),
        GradientRepeat::Alternating => {
            let m = t.rem_euclid(2.0);
            if m <= 1.0 { m } else { 2.0 - m }
        }
    };
    if reverse {
        u = 1.0 - u;
    }

    if stops.len() == 1 {
        let s = stops[0];
        return [
            s.color[0] as f32 / 255.0,
            s.color[1] as f32 / 255.0,
            s.color[2] as f32 / 255.0,
            s.alpha.clamp(0.0, 1.0) as f32,
        ];
    }

    // Fast path when stops are already sorted by `pos` (avoids per-pixel allocation).
    let already_sorted = stops.windows(2).all(|w| w[0].pos <= w[1].pos);
    if already_sorted {
        return sample_sorted_stops(stops, u);
    }

    let mut sorted = stops.to_vec();
    sorted.sort_by(|a, b| a.pos.total_cmp(&b.pos));
    sample_sorted_stops(&sorted, u)
}

#[inline]
fn sample_sorted_stops(stops: &[GradientStop], u: f64) -> [f32; 4] {
    let first = stops[0];
    if u <= first.pos {
        return [
            first.color[0] as f32 / 255.0,
            first.color[1] as f32 / 255.0,
            first.color[2] as f32 / 255.0,
            first.alpha.clamp(0.0, 1.0) as f32,
        ];
    }
    let last = stops[stops.len() - 1];
    if u >= last.pos {
        return [
            last.color[0] as f32 / 255.0,
            last.color[1] as f32 / 255.0,
            last.color[2] as f32 / 255.0,
            last.alpha.clamp(0.0, 1.0) as f32,
        ];
    }

    for pair in stops.windows(2) {
        let a = pair[0];
        let b = pair[1];
        if u <= b.pos {
            let span = b.pos - a.pos;
            let frac = if span.abs() <= 1e-12 {
                0.0
            } else {
                ((u - a.pos) / span).clamp(0.0, 1.0)
            };
            let inv = 1.0 - frac;
            let r = (a.color[0] as f64 * inv + b.color[0] as f64 * frac) / 255.0;
            let g = (a.color[1] as f64 * inv + b.color[1] as f64 * frac) / 255.0;
            let bl = (a.color[2] as f64 * inv + b.color[2] as f64 * frac) / 255.0;
            let al =
                (a.alpha.clamp(0.0, 1.0) * inv + b.alpha.clamp(0.0, 1.0) * frac).clamp(0.0, 1.0);
            return [r as f32, g as f32, bl as f32, al as f32];
        }
    }

    [
        last.color[0] as f32 / 255.0,
        last.color[1] as f32 / 255.0,
        last.color[2] as f32 / 255.0,
        last.alpha.clamp(0.0, 1.0) as f32,
    ]
}

/// Evaluate raw gradient parameter `t` at document coordinate `(x, y)` for the given geometry.
#[inline]
pub fn eval_gradient_t(x: f64, y: f64, start: [f64; 2], end: [f64; 2], kind: GradientKind) -> f64 {
    let vx = end[0] - start[0];
    let vy = end[1] - start[1];
    let len_sq = vx * vx + vy * vy;
    if len_sq <= 1e-12 {
        return 0.0;
    }

    let dx = x - start[0];
    let dy = y - start[1];

    match kind {
        GradientKind::Linear => (dx * vx + dy * vy) / len_sq,
        GradientKind::Bilinear => ((dx * vx + dy * vy) / len_sq).abs(),
        GradientKind::Radial => dx.hypot(dy) / len_sq.sqrt(),
        GradientKind::Square => {
            let len = len_sq.sqrt();
            let ux = vx / len;
            let uy = vy / len;
            let along = (dx * ux + dy * uy).abs();
            let perp = (-dx * uy + dy * ux).abs();
            along.max(perp) / len
        }
        GradientKind::Conical => {
            let base_angle = vy.atan2(vx);
            let p_angle = dy.atan2(dx);
            (p_angle - base_angle).rem_euclid(TAU) / TAU
        }
        GradientKind::Spiral => {
            let len = len_sq.sqrt();
            let base_angle = vy.atan2(vx);
            let p_angle = dy.atan2(dx);
            let angle = (p_angle - base_angle).rem_euclid(TAU);
            let dist = dx.hypot(dy);
            (angle / TAU + dist / len).rem_euclid(1.0)
        }
    }
}

/// Render a gradient onto `dst_rgba` within the active selection ROI (or full canvas), with
/// optional 4×4 Bayer dithering, blend mode, opacity, selection clipping, and alpha lock.
#[allow(clippy::too_many_arguments)]
pub fn render_gradient_rgba(
    doc_id: u64,
    layer_id: u64,
    dst_rgba: &mut [u8],
    w: u32,
    h: u32,
    selection: Option<&SelectionMask>,
    alpha_locked: bool,
    params: &GradientParams,
) -> Option<PixelPatchUndo> {
    if w == 0 || h == 0 || params.stops.is_empty() {
        return None;
    }
    let expected = (w as usize).checked_mul(h as usize)?.checked_mul(4)?;
    if dst_rgba.len() != expected {
        return None;
    }
    let opacity = params.opacity.clamp(0.0, 1.0);
    if opacity <= 1e-5 {
        return None;
    }

    let sel_active = selection.filter(|s| !s.is_empty());
    let roi = match sel_active.and_then(SelectionMask::bounds) {
        Some(sb) => {
            PixelRect::from_clamped(sb.x0 as i32, sb.y0 as i32, sb.x1 as i32, sb.y1 as i32, w, h)?
        }
        None => PixelRect {
            x0: 0,
            y0: 0,
            x1: w,
            y1: h,
        },
    };

    let mut sorted_stops = params.stops.clone();
    sorted_stops.sort_by(|a, b| a.pos.total_cmp(&b.pos));

    let before = extract_rgba_patch(dst_rgba, w, roi);
    let wu = w as usize;
    let mut changed = false;

    for y in roi.y0..roi.y1 {
        let row = (y as usize) * wu;
        let py = y as f64 + 0.5;
        let bayer_row = &BAYER_4X4[(y & 3) as usize];
        for x in roi.x0..roi.x1 {
            let sel_a = sel_active.map_or(1.0, |s| s.alpha_at(x, y));
            if sel_a <= 1e-5 {
                continue;
            }
            let t = eval_gradient_t(x as f64 + 0.5, py, params.start, params.end, params.kind);
            let [mut r, mut g, mut b, ga] =
                sample_gradient_ramp(&sorted_stops, t, params.repeat, params.reverse);
            let eff_a = (ga * opacity * sel_a).clamp(0.0, 1.0);
            if eff_a <= 1e-5 {
                continue;
            }
            if params.dither {
                let d = (bayer_row[(x & 3) as usize] - 0.5) / 255.0;
                r = (r + d).clamp(0.0, 1.0);
                g = (g + d).clamp(0.0, 1.0);
                b = (b + d).clamp(0.0, 1.0);
            }
            let fg = [
                (r * 255.0).round().clamp(0.0, 255.0) as u8,
                (g * 255.0).round().clamp(0.0, 255.0) as u8,
                (b * 255.0).round().clamp(0.0, 255.0) as u8,
            ];
            let off = (row + (x as usize)) * 4;
            let dst_px = [
                dst_rgba[off],
                dst_rgba[off + 1],
                dst_rgba[off + 2],
                dst_rgba[off + 3],
            ];
            let out =
                composite_stroke_pixel(dst_px, fg, eff_a, params.blend_mode, alpha_locked, false);
            if out != dst_px {
                dst_rgba[off..off + 4].copy_from_slice(&out);
                changed = true;
            }
        }
    }

    if !changed {
        return None;
    }

    let after = extract_rgba_patch(dst_rgba, w, roi);
    Some(PixelPatchUndo {
        doc_id,
        layer_id,
        rect: roi,
        before,
        after,
    })
}

/// Render a gradient's luminance/alpha directly onto a [`SelectionMask`] (for Quick Mask `Q`)
/// and rebuild its bounds and Marching Ants contour cache.
pub fn render_gradient_mask(mask: &mut SelectionMask, params: &GradientParams) {
    let w = mask.width();
    let h = mask.height();
    if w == 0 || h == 0 || params.stops.is_empty() {
        return;
    }
    let opacity = params.opacity.clamp(0.0, 1.0);
    if opacity <= 1e-5 {
        return;
    }

    let mut sorted_stops = params.stops.clone();
    sorted_stops.sort_by(|a, b| a.pos.total_cmp(&b.pos));

    let wu = w as usize;
    let raw = mask.raw_mask_mut();
    for y in 0..h {
        let row = (y as usize) * wu;
        let py = y as f64 + 0.5;
        let bayer_row = &BAYER_4X4[(y & 3) as usize];
        for x in 0..w {
            let t = eval_gradient_t(x as f64 + 0.5, py, params.start, params.end, params.kind);
            let [r, g, b, ga] =
                sample_gradient_ramp(&sorted_stops, t, params.repeat, params.reverse);
            let src_a = (ga * opacity).clamp(0.0, 1.0);
            if src_a <= 1e-5 {
                continue;
            }
            let lum = 0.2126 * r + 0.7152 * g + 0.0722 * b;
            let idx = row + (x as usize);
            let dst_v = raw[idx] as f32 / 255.0;
            let mut mixed = lum * src_a + dst_v * (1.0 - src_a);
            if params.dither {
                let d = (bayer_row[(x & 3) as usize] - 0.5) / 255.0;
                mixed = (mixed + d).clamp(0.0, 1.0);
            }
            raw[idx] = (mixed * 255.0).round().clamp(0.0, 255.0) as u8;
        }
    }

    mask.rebuild_cache();
}
