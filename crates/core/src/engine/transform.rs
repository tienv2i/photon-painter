//! Pure, deterministic, premultiplied-alpha-safe Image, Canvas & Layer Geometry Engine.
//!
//! Zero GUI dependencies: shared across GUI dialogs/tools, Headless, CLI, and MCP automation.

use std::f32::consts::PI;

use painter_protocol::ResampleFilter;
use rayon::prelude::*;

use crate::engine::history::{HistoryTransaction, UndoDelta};
use crate::engine::selection::{ContourSegment, SelectionMask};
use crate::engine::surface::{PixelPatchUndo, PixelRect, extract_rgba_patch};

/// Lossless orthogonal rotation or mirror flip.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum QuickTransformKind {
    Rotate90Cw,
    Rotate90Ccw,
    Rotate180,
    FlipHorizontal,
    FlipVertical,
}

impl QuickTransformKind {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Rotate90Cw => "Rotate 90° CW",
            Self::Rotate90Ccw => "Rotate 90° CCW",
            Self::Rotate180 => "Rotate 180°",
            Self::FlipHorizontal => "Flip Horizontal",
            Self::FlipVertical => "Flip Vertical",
        }
    }
}

/// 100% lossless pixel-permutation rotate/flip for an RGBA8 buffer.
pub fn quick_transform_rgba(
    src: &[u8],
    w: u32,
    h: u32,
    kind: QuickTransformKind,
) -> (u32, u32, Vec<u8>) {
    if w == 0 || h == 0 || src.len() < (w as usize) * (h as usize) * 4 {
        return (0, 0, Vec::new());
    }
    let (dst_w, dst_h) = match kind {
        QuickTransformKind::Rotate90Cw | QuickTransformKind::Rotate90Ccw => (h, w),
        QuickTransformKind::Rotate180
        | QuickTransformKind::FlipHorizontal
        | QuickTransformKind::FlipVertical => (w, h),
    };
    let sw = w as usize;
    let sh = h as usize;
    let dw = dst_w as usize;
    let mut dst = vec![0u8; dw * (dst_h as usize) * 4];

    for y in 0..sh {
        for x in 0..sw {
            let (dx, dy) = match kind {
                QuickTransformKind::Rotate90Cw => (sh - 1 - y, x),
                QuickTransformKind::Rotate90Ccw => (y, sw - 1 - x),
                QuickTransformKind::Rotate180 => (sw - 1 - x, sh - 1 - y),
                QuickTransformKind::FlipHorizontal => (sw - 1 - x, y),
                QuickTransformKind::FlipVertical => (x, sh - 1 - y),
            };
            let s_off = (y * sw + x) * 4;
            let d_off = (dy * dw + dx) * 4;
            dst[d_off..d_off + 4].copy_from_slice(&src[s_off..s_off + 4]);
        }
    }
    (dst_w, dst_h, dst)
}

/// 100% lossless pixel-permutation rotate/flip for an 8-bit grayscale mask.
pub fn quick_transform_mask(
    src: &[u8],
    w: u32,
    h: u32,
    kind: QuickTransformKind,
) -> (u32, u32, Vec<u8>) {
    if w == 0 || h == 0 || src.len() < (w as usize) * (h as usize) {
        return (0, 0, Vec::new());
    }
    let (dst_w, dst_h) = match kind {
        QuickTransformKind::Rotate90Cw | QuickTransformKind::Rotate90Ccw => (h, w),
        QuickTransformKind::Rotate180
        | QuickTransformKind::FlipHorizontal
        | QuickTransformKind::FlipVertical => (w, h),
    };
    let sw = w as usize;
    let sh = h as usize;
    let dw = dst_w as usize;
    let mut dst = vec![0u8; dw * (dst_h as usize)];

    for y in 0..sh {
        for x in 0..sw {
            let (dx, dy) = match kind {
                QuickTransformKind::Rotate90Cw => (sh - 1 - y, x),
                QuickTransformKind::Rotate90Ccw => (y, sw - 1 - x),
                QuickTransformKind::Rotate180 => (sw - 1 - x, sh - 1 - y),
                QuickTransformKind::FlipHorizontal => (sw - 1 - x, y),
                QuickTransformKind::FlipVertical => (x, sh - 1 - y),
            };
            dst[dy * dw + dx] = src[y * sw + x];
        }
    }
    (dst_w, dst_h, dst)
}

#[inline]
fn sinc(x: f32) -> f32 {
    let px = PI * x;
    px.sin() / px
}

#[inline]
fn filter_radius(filter: ResampleFilter) -> f32 {
    match filter {
        ResampleFilter::Nearest => 0.5,
        ResampleFilter::Bilinear => 1.0,
        ResampleFilter::Bicubic
        | ResampleFilter::BicubicSmoother
        | ResampleFilter::BicubicSharper
        | ResampleFilter::BicubicAutomatic
        | ResampleFilter::Gaussian => 2.0,
        ResampleFilter::Lanczos => 3.0,
    }
}

#[inline]
fn filter_weight(filter: ResampleFilter, x: f32) -> f32 {
    let ax = x.abs();
    match filter {
        ResampleFilter::Nearest => {
            if ax < 0.5 {
                1.0
            } else {
                0.0
            }
        }
        ResampleFilter::Bilinear => (1.0 - ax).max(0.0),
        // Catmull-Rom cubic (a = -0.5)
        ResampleFilter::Bicubic | ResampleFilter::BicubicAutomatic => {
            if ax < 1.0 {
                (1.5 * ax - 2.5) * ax * ax + 1.0
            } else if ax < 2.0 {
                ((-0.5 * ax + 2.5) * ax - 4.0) * ax + 2.0
            } else {
                0.0
            }
        }
        // Mitchell-Netravali cubic (B = 1/3, C = 1/3): smooth enlargement without ringing
        ResampleFilter::BicubicSmoother => {
            if ax < 1.0 {
                ((7.0 / 6.0) * ax - 2.0) * ax * ax + (8.0 / 9.0)
            } else if ax < 2.0 {
                ((-7.0 / 18.0) * ax + 2.0) * ax * ax - (10.0 / 3.0) * ax + (16.0 / 9.0)
            } else {
                0.0
            }
        }
        // Keys sharp cubic (a = -0.75): crisper edges for downsampling
        ResampleFilter::BicubicSharper => {
            const A: f32 = -0.75;
            if ax < 1.0 {
                ((A + 2.0) * ax - (A + 3.0)) * ax * ax + 1.0
            } else if ax < 2.0 {
                ((A * ax - 5.0 * A) * ax + 8.0 * A) * ax - 4.0 * A
            } else {
                0.0
            }
        }
        // Gaussian with sigma = 0.55
        ResampleFilter::Gaussian => {
            if ax < 2.0 {
                let s = ax / 0.55;
                (-0.5 * s * s).exp()
            } else {
                0.0
            }
        }
        // Lanczos-3 (a = 3)
        ResampleFilter::Lanczos => {
            if ax < 1e-6 {
                1.0
            } else if ax < 3.0 {
                sinc(ax) * sinc(ax / 3.0)
            } else {
                0.0
            }
        }
    }
}

struct TapWeights {
    taps: Vec<(usize, f32)>,
}

fn build_tap_table(src_len: u32, dst_len: u32, filter: ResampleFilter) -> Vec<TapWeights> {
    let scale = dst_len as f32 / src_len as f32;
    let base_radius = filter_radius(filter);
    // Widen support by 1/scale when downscaling to prevent aliasing / moire.
    let (support, inv_scale) = if scale < 1.0 {
        (base_radius / scale, scale)
    } else {
        (base_radius, 1.0)
    };
    let max_idx = (src_len - 1) as i32;
    let mut table = Vec::with_capacity(dst_len as usize);

    for d in 0..dst_len {
        let center = (d as f32 + 0.5) / scale - 0.5;
        let start = (center - support).floor() as i32;
        let end = (center + support).ceil() as i32;

        let mut taps = Vec::with_capacity((end - start + 1).max(1) as usize);
        let mut sum = 0.0f32;
        for s in start..=end {
            let w = filter_weight(filter, (s as f32 - center) * inv_scale);
            if w.abs() > 1e-7 {
                let idx = s.clamp(0, max_idx) as usize;
                taps.push((idx, w));
                sum += w;
            }
        }
        if taps.is_empty() || sum.abs() < 1e-7 {
            let nearest = (center.round() as i32).clamp(0, max_idx) as usize;
            taps.clear();
            taps.push((nearest, 1.0));
        } else {
            let inv_sum = 1.0 / sum;
            for (_, w) in &mut taps {
                *w *= inv_sum;
            }
        }
        table.push(TapWeights { taps });
    }
    table
}

/// Premultiplied-alpha-safe 2-pass separable resampling for RGBA8 buffers.
///
/// Multiplies RGB by A before filtering and unpremultiplies cleanly when `a > 0`,
/// preventing dark halos around transparent edges.
pub fn resample_rgba(
    src: &[u8],
    src_w: u32,
    src_h: u32,
    dst_w: u32,
    dst_h: u32,
    filter: ResampleFilter,
) -> Vec<u8> {
    if dst_w == 0 || dst_h == 0 {
        return Vec::new();
    }
    let expected_src = (src_w as usize) * (src_h as usize) * 4;
    let out_len = (dst_w as usize) * (dst_h as usize) * 4;
    if src_w == 0 || src_h == 0 || src.len() < expected_src {
        return vec![0u8; out_len];
    }
    if src_w == dst_w && src_h == dst_h {
        return src[..expected_src].to_vec();
    }

    let sw = src_w as usize;
    let sh = src_h as usize;
    let dw = dst_w as usize;
    let dh = dst_h as usize;

    // Fast path for Nearest Neighbor
    if filter == ResampleFilter::Nearest {
        let mut dst = vec![0u8; out_len];
        let x_ratio = src_w as f32 / dst_w as f32;
        let y_ratio = src_h as f32 / dst_h as f32;
        for dy in 0..dh {
            let sy =
                (((dy as f32 + 0.5) * y_ratio).floor() as i32).clamp(0, src_h as i32 - 1) as usize;
            for dx in 0..dw {
                let sx = (((dx as f32 + 0.5) * x_ratio).floor() as i32).clamp(0, src_w as i32 - 1)
                    as usize;
                let s_off = (sy * sw + sx) * 4;
                let d_off = (dy * dw + dx) * 4;
                dst[d_off..d_off + 4].copy_from_slice(&src[s_off..s_off + 4]);
            }
        }
        return dst;
    }

    let x_taps = build_tap_table(src_w, dst_w, filter);
    let y_taps = build_tap_table(src_h, dst_h, filter);

    // Pass 1: Horizontal resample in premultiplied f32 [r*a, g*a, b*a, a]
    let mut temp = vec![[0.0f32; 4]; dw * sh];
    let mut row_premul = vec![[0.0f32; 4]; sw];
    for sy in 0..sh {
        let row_base = sy * sw * 4;
        for (sx, dst_px) in row_premul.iter_mut().enumerate() {
            let off = row_base + sx * 4;
            let a = src[off + 3] as f32 * (1.0 / 255.0);
            *dst_px = [
                src[off] as f32 * (1.0 / 255.0) * a,
                src[off + 1] as f32 * (1.0 / 255.0) * a,
                src[off + 2] as f32 * (1.0 / 255.0) * a,
                a,
            ];
        }
        let dst_row = sy * dw;
        for (dx, tap) in x_taps.iter().enumerate() {
            let mut acc = [0.0f32; 4];
            for &(sx, w) in &tap.taps {
                let p = row_premul[sx];
                acc[0] += p[0] * w;
                acc[1] += p[1] * w;
                acc[2] += p[2] * w;
                acc[3] += p[3] * w;
            }
            temp[dst_row + dx] = acc;
        }
    }

    // Pass 2: Vertical resample + clean unpremultiply
    let mut dst = vec![0u8; out_len];
    for (dy, tap) in y_taps.iter().enumerate() {
        let dst_row = dy * dw * 4;
        for dx in 0..dw {
            let mut acc = [0.0f32; 4];
            for &(sy, w) in &tap.taps {
                let p = temp[sy * dw + dx];
                acc[0] += p[0] * w;
                acc[1] += p[1] * w;
                acc[2] += p[2] * w;
                acc[3] += p[3] * w;
            }
            let a = acc[3].clamp(0.0, 1.0);
            let off = dst_row + dx * 4;
            if a > 1e-5 {
                let inv_a = 1.0 / a;
                dst[off] = ((acc[0] * inv_a).clamp(0.0, 1.0) * 255.0).round() as u8;
                dst[off + 1] = ((acc[1] * inv_a).clamp(0.0, 1.0) * 255.0).round() as u8;
                dst[off + 2] = ((acc[2] * inv_a).clamp(0.0, 1.0) * 255.0).round() as u8;
                dst[off + 3] = (a * 255.0).round() as u8;
            } else {
                dst[off..off + 4].copy_from_slice(&[0, 0, 0, 0]);
            }
        }
    }
    dst
}

/// 2-pass separable resampling for 8-bit grayscale selection/transparency masks.
pub fn resample_mask(
    src: &[u8],
    src_w: u32,
    src_h: u32,
    dst_w: u32,
    dst_h: u32,
    filter: ResampleFilter,
) -> Vec<u8> {
    if dst_w == 0 || dst_h == 0 {
        return Vec::new();
    }
    let expected_src = (src_w as usize) * (src_h as usize);
    let out_len = (dst_w as usize) * (dst_h as usize);
    if src_w == 0 || src_h == 0 || src.len() < expected_src {
        return vec![0u8; out_len];
    }
    if src_w == dst_w && src_h == dst_h {
        return src[..expected_src].to_vec();
    }

    let sw = src_w as usize;
    let sh = src_h as usize;
    let dw = dst_w as usize;
    let dh = dst_h as usize;

    if filter == ResampleFilter::Nearest {
        let mut dst = vec![0u8; out_len];
        let x_ratio = src_w as f32 / dst_w as f32;
        let y_ratio = src_h as f32 / dst_h as f32;
        for dy in 0..dh {
            let sy =
                (((dy as f32 + 0.5) * y_ratio).floor() as i32).clamp(0, src_h as i32 - 1) as usize;
            for dx in 0..dw {
                let sx = (((dx as f32 + 0.5) * x_ratio).floor() as i32).clamp(0, src_w as i32 - 1)
                    as usize;
                dst[dy * dw + dx] = src[sy * sw + sx];
            }
        }
        return dst;
    }

    let x_taps = build_tap_table(src_w, dst_w, filter);
    let y_taps = build_tap_table(src_h, dst_h, filter);

    let mut temp = vec![0.0f32; dw * sh];
    for sy in 0..sh {
        let src_row = &src[sy * sw..(sy + 1) * sw];
        let dst_row = sy * dw;
        for (dx, tap) in x_taps.iter().enumerate() {
            let mut acc = 0.0f32;
            for &(sx, w) in &tap.taps {
                acc += (src_row[sx] as f32 * (1.0 / 255.0)) * w;
            }
            temp[dst_row + dx] = acc;
        }
    }

    let mut dst = vec![0u8; out_len];
    for (dy, tap) in y_taps.iter().enumerate() {
        let dst_row = dy * dw;
        for dx in 0..dw {
            let mut acc = 0.0f32;
            for &(sy, w) in &tap.taps {
                acc += temp[sy * dw + dx] * w;
            }
            dst[dst_row + dx] = (acc.clamp(0.0, 1.0) * 255.0).round() as u8;
        }
    }
    dst
}

pub fn fit_dimensions(src_w: u32, src_h: u32, dst_w: u32, dst_h: u32) -> (u32, u32) {
    if src_w == 0 || src_h == 0 || dst_w == 0 || dst_h == 0 {
        return (0, 0);
    }
    let scale = (dst_w as f32 / src_w as f32).min(dst_h as f32 / src_h as f32);
    let fit_w = ((src_w as f32 * scale).round() as u32).clamp(1, dst_w);
    let fit_h = ((src_h as f32 * scale).round() as u32).clamp(1, dst_h);
    (fit_w, fit_h)
}

/// Resize an RGBA8 image either by exact resampling (`pad_rgba == None`) or by fitting
/// while preserving aspect ratio centered inside `dst_w × dst_h` (`pad_rgba == Some(fill)`).
pub fn resize_image_rgba(
    src: &[u8],
    src_w: u32,
    src_h: u32,
    dst_w: u32,
    dst_h: u32,
    filter: ResampleFilter,
    pad_rgba: Option<[u8; 4]>,
) -> Vec<u8> {
    match pad_rgba {
        None => resample_rgba(src, src_w, src_h, dst_w, dst_h, filter),
        Some(fill) => {
            if dst_w == 0 || dst_h == 0 {
                return Vec::new();
            }
            let (fit_w, fit_h) = fit_dimensions(src_w, src_h, dst_w, dst_h);
            if fit_w == 0 || fit_h == 0 {
                return fill_rgba_buffer(dst_w, dst_h, fill);
            }
            let fitted = resample_rgba(src, src_w, src_h, fit_w, fit_h, filter);
            let ox = ((dst_w - fit_w) / 2) as i32;
            let oy = ((dst_h - fit_h) / 2) as i32;
            resize_canvas_rgba(&fitted, fit_w, fit_h, dst_w, dst_h, ox, oy, fill)
        }
    }
}

/// Resize an 8-bit grayscale mask either by exact resampling (`!pad_fit`) or by fitting
/// while preserving aspect ratio centered inside `dst_w × dst_h` (`pad_fit`).
pub fn resize_image_mask(
    src: &[u8],
    src_w: u32,
    src_h: u32,
    dst_w: u32,
    dst_h: u32,
    filter: ResampleFilter,
    pad_fit: bool,
) -> Vec<u8> {
    if !pad_fit {
        return resample_mask(src, src_w, src_h, dst_w, dst_h, filter);
    }
    if dst_w == 0 || dst_h == 0 {
        return Vec::new();
    }
    let (fit_w, fit_h) = fit_dimensions(src_w, src_h, dst_w, dst_h);
    if fit_w == 0 || fit_h == 0 {
        return vec![0u8; (dst_w as usize) * (dst_h as usize)];
    }
    let fitted = resample_mask(src, src_w, src_h, fit_w, fit_h, filter);
    let ox = ((dst_w - fit_w) / 2) as i32;
    let oy = ((dst_h - fit_h) / 2) as i32;
    resize_canvas_mask(&fitted, fit_w, fit_h, dst_w, dst_h, ox, oy)
}

/// Compute integer canvas placement offset `(ox, oy)` for normalized anchor `(anchor_x, anchor_y)` in `[0.0, 1.0]`.
pub fn canvas_anchor_offset(
    src_w: u32,
    src_h: u32,
    dst_w: u32,
    dst_h: u32,
    anchor_x: f32,
    anchor_y: f32,
) -> (i32, i32) {
    let ox = ((dst_w as i32 - src_w as i32) as f32 * anchor_x.clamp(0.0, 1.0)).round() as i32;
    let oy = ((dst_h as i32 - src_h as i32) as f32 * anchor_y.clamp(0.0, 1.0)).round() as i32;
    (ox, oy)
}

fn fill_rgba_buffer(w: u32, h: u32, fill_rgba: [u8; 4]) -> Vec<u8> {
    let count = (w as usize) * (h as usize);
    let mut buf = vec![0u8; count * 4];
    if fill_rgba != [0, 0, 0, 0] {
        for px in buf.as_chunks_mut::<4>().0 {
            *px = fill_rgba;
        }
    }
    buf
}

fn downsample_thumbnail_impl(
    src: &[u8],
    src_w: u32,
    src_h: u32,
    max_edge: u32,
    mask_matte: bool,
) -> (u32, u32, Vec<u8>) {
    let max_edge = max_edge.clamp(8, 256);
    if src_w == 0 || src_h == 0 || src.len() < (src_w as usize) * (src_h as usize) * 4 {
        return (0, 0, Vec::new());
    }
    let (dst_w, dst_h) = fit_dimensions(src_w, src_h, max_edge, max_edge);
    if dst_w == 0 || dst_h == 0 {
        return (0, 0, Vec::new());
    }

    let large = u64::from(src_w) * u64::from(src_h) > 4_000_000;
    let sw = src_w as usize;
    let mut out = vec![0u8; (dst_w as usize) * (dst_h as usize) * 4];

    for dy in 0..dst_h {
        let sy0 = ((u64::from(dy) * u64::from(src_h)) / u64::from(dst_h)) as usize;
        let sy1 = (((u64::from(dy + 1) * u64::from(src_h)).div_ceil(u64::from(dst_h))) as usize)
            .max(sy0 + 1)
            .min(src_h as usize);
        let step_y = if large { ((sy1 - sy0) / 16).max(1) } else { 1 };
        for dx in 0..dst_w {
            let sx0 = ((u64::from(dx) * u64::from(src_w)) / u64::from(dst_w)) as usize;
            let sx1 = (((u64::from(dx + 1) * u64::from(src_w)).div_ceil(u64::from(dst_w)))
                as usize)
                .max(sx0 + 1)
                .min(sw);
            let step_x = if large { ((sx1 - sx0) / 16).max(1) } else { 1 };

            let mut sum_r = 0u64;
            let mut sum_g = 0u64;
            let mut sum_b = 0u64;
            let mut sum_a = 0u64;
            let mut count = 0u64;

            for sy in (sy0..sy1).step_by(step_y) {
                let row = sy * sw;
                for sx in (sx0..sx1).step_by(step_x) {
                    let off = (row + sx) * 4;
                    if mask_matte {
                        let v = (u64::from(src[off]) * u64::from(src[off + 3])) / 255;
                        sum_r += v;
                    } else {
                        let a = u64::from(src[off + 3]);
                        sum_r += u64::from(src[off]) * a;
                        sum_g += u64::from(src[off + 1]) * a;
                        sum_b += u64::from(src[off + 2]) * a;
                        sum_a += a;
                    }
                    count += 1;
                }
            }

            let dst_off = ((dy as usize) * (dst_w as usize) + (dx as usize)) * 4;
            if count == 0 {
                continue;
            }
            if mask_matte {
                let v = (sum_r / count).min(255) as u8;
                out[dst_off] = v;
                out[dst_off + 1] = v;
                out[dst_off + 2] = v;
                out[dst_off + 3] = 255;
            } else if sum_a > 0 {
                let avg_a = ((sum_a as f32) / (count as f32)).round().clamp(0.0, 255.0) as u8;
                let inv_a = 1.0 / (sum_a as f32);
                out[dst_off] = ((sum_r as f32) * inv_a).round().clamp(0.0, 255.0) as u8;
                out[dst_off + 1] = ((sum_g as f32) * inv_a).round().clamp(0.0, 255.0) as u8;
                out[dst_off + 2] = ((sum_b as f32) * inv_a).round().clamp(0.0, 255.0) as u8;
                out[dst_off + 3] = avg_a;
            }
        }
    }

    (dst_w, dst_h, out)
}

/// Premultiplied-alpha-safe aspect-preserving box downsample for sharp miniature layer thumbnails.
pub fn downsample_thumbnail_rgba(
    src: &[u8],
    src_w: u32,
    src_h: u32,
    max_edge: u32,
) -> (u32, u32, Vec<u8>) {
    downsample_thumbnail_impl(src, src_w, src_h, max_edge, false)
}

/// Converts a layer mask buffer `[gray, _, _, alpha]` into an opaque grayscale thumbnail.
pub fn mask_to_thumbnail_rgba(
    src: &[u8],
    src_w: u32,
    src_h: u32,
    max_edge: u32,
) -> (u32, u32, Vec<u8>) {
    downsample_thumbnail_impl(src, src_w, src_h, max_edge, true)
}

/// Aspect-preserving solid-color thumbnail for Fill layers.
pub fn solid_thumbnail_rgba(
    fill_rgba: [u8; 4],
    src_w: u32,
    src_h: u32,
    max_edge: u32,
) -> (u32, u32, Vec<u8>) {
    let max_edge = max_edge.clamp(8, 256);
    let (dst_w, dst_h) = fit_dimensions(src_w.max(1), src_h.max(1), max_edge, max_edge);
    (dst_w, dst_h, fill_rgba_buffer(dst_w, dst_h, fill_rgba))
}

/// Resize an RGBA8 canvas (expanding, cropping, or shifting) by placing `src` at `(offset_x, offset_y)`
/// inside a `dst_w × dst_h` surface pre-filled with `fill_rgba`.
#[allow(clippy::too_many_arguments)]
pub fn resize_canvas_rgba(
    src: &[u8],
    src_w: u32,
    src_h: u32,
    dst_w: u32,
    dst_h: u32,
    offset_x: i32,
    offset_y: i32,
    fill_rgba: [u8; 4],
) -> Vec<u8> {
    if dst_w == 0 || dst_h == 0 {
        return Vec::new();
    }
    let mut dst = fill_rgba_buffer(dst_w, dst_h, fill_rgba);
    if src_w == 0 || src_h == 0 || src.len() < (src_w as usize) * (src_h as usize) * 4 {
        return dst;
    }

    let dst_x0 = offset_x.max(0);
    let dst_y0 = offset_y.max(0);
    let dst_x1 = (offset_x + src_w as i32).min(dst_w as i32);
    let dst_y1 = (offset_y + src_h as i32).min(dst_h as i32);
    if dst_x1 <= dst_x0 || dst_y1 <= dst_y0 {
        return dst;
    }

    let copy_w = (dst_x1 - dst_x0) as usize;
    let copy_bytes = copy_w * 4;
    let src_x0 = (dst_x0 - offset_x) as usize;
    let src_y0 = (dst_y0 - offset_y) as usize;
    let sw = src_w as usize;
    let dw = dst_w as usize;

    for row in 0..(dst_y1 - dst_y0) as usize {
        let s_off = ((src_y0 + row) * sw + src_x0) * 4;
        let d_off = ((dst_y0 as usize + row) * dw + dst_x0 as usize) * 4;
        dst[d_off..d_off + copy_bytes].copy_from_slice(&src[s_off..s_off + copy_bytes]);
    }
    dst
}

/// Resize an 8-bit grayscale mask canvas by placing `src` at `(offset_x, offset_y)` inside `dst_w × dst_h`.
pub fn resize_canvas_mask(
    src: &[u8],
    src_w: u32,
    src_h: u32,
    dst_w: u32,
    dst_h: u32,
    offset_x: i32,
    offset_y: i32,
) -> Vec<u8> {
    if dst_w == 0 || dst_h == 0 {
        return Vec::new();
    }
    let mut dst = vec![0u8; (dst_w as usize) * (dst_h as usize)];
    if src_w == 0 || src_h == 0 || src.len() < (src_w as usize) * (src_h as usize) {
        return dst;
    }

    let dst_x0 = offset_x.max(0);
    let dst_y0 = offset_y.max(0);
    let dst_x1 = (offset_x + src_w as i32).min(dst_w as i32);
    let dst_y1 = (offset_y + src_h as i32).min(dst_h as i32);
    if dst_x1 <= dst_x0 || dst_y1 <= dst_y0 {
        return dst;
    }

    let copy_w = (dst_x1 - dst_x0) as usize;
    let src_x0 = (dst_x0 - offset_x) as usize;
    let src_y0 = (dst_y0 - offset_y) as usize;
    let sw = src_w as usize;
    let dw = dst_w as usize;

    for row in 0..(dst_y1 - dst_y0) as usize {
        let s_off = (src_y0 + row) * sw + src_x0;
        let d_off = (dst_y0 as usize + row) * dw + dst_x0 as usize;
        dst[d_off..d_off + copy_w].copy_from_slice(&src[s_off..s_off + copy_w]);
    }
    dst
}

fn clamp_crop_rect(src_w: u32, src_h: u32, rect: PixelRect) -> Option<PixelRect> {
    if src_w == 0 || src_h == 0 {
        return None;
    }
    let x0 = rect.x0.min(src_w - 1);
    let y0 = rect.y0.min(src_h - 1);
    let x1 = rect.x1.clamp(x0 + 1, src_w);
    let y1 = rect.y1.clamp(y0 + 1, src_h);
    Some(PixelRect { x0, y0, x1, y1 })
}

/// Crop an RGBA8 surface to `rect`, clamped safely to at least `1×1`.
pub fn crop_rgba(src: &[u8], src_w: u32, src_h: u32, rect: PixelRect) -> (u32, u32, Vec<u8>) {
    let Some(clamped) = clamp_crop_rect(src_w, src_h, rect) else {
        return (0, 0, Vec::new());
    };
    if src.len() < (src_w as usize) * (src_h as usize) * 4 {
        return (0, 0, Vec::new());
    }
    let w = clamped.width();
    let h = clamped.height();
    let out = extract_rgba_patch(src, src_w, clamped);
    (w, h, out)
}

/// Crop an 8-bit grayscale mask to `rect`, clamped safely to at least `1×1`.
pub fn crop_mask(src: &[u8], src_w: u32, src_h: u32, rect: PixelRect) -> (u32, u32, Vec<u8>) {
    let Some(clamped) = clamp_crop_rect(src_w, src_h, rect) else {
        return (0, 0, Vec::new());
    };
    if src.len() < (src_w as usize) * (src_h as usize) {
        return (0, 0, Vec::new());
    }
    let pw = clamped.width() as usize;
    let ph = clamped.height() as usize;
    let sw = src_w as usize;
    let mut out = vec![0u8; pw * ph];
    for row in 0..ph {
        let s_off = (clamped.y0 as usize + row) * sw + clamped.x0 as usize;
        let d_off = row * pw;
        out[d_off..d_off + pw].copy_from_slice(&src[s_off..s_off + pw]);
    }
    (clamped.width(), clamped.height(), out)
}

/// Compute tight bounding `PixelRect` of all pixels with `alpha > 0`.
pub fn non_transparent_bounds(rgba: &[u8], w: u32, h: u32) -> Option<PixelRect> {
    if w == 0 || h == 0 || rgba.len() < (w as usize) * (h as usize) * 4 {
        return None;
    }
    let sw = w as usize;
    let sh = h as usize;
    let mut min_x = u32::MAX;
    let mut min_y = u32::MAX;
    let mut max_x = 0u32;
    let mut max_y = 0u32;

    for y in 0..sh {
        let row_base = y * sw * 4;
        for x in 0..sw {
            if rgba[row_base + x * 4 + 3] > 0 {
                min_x = min_x.min(x as u32);
                min_y = min_y.min(y as u32);
                max_x = max_x.max(x as u32 + 1);
                max_y = max_y.max(y as u32 + 1);
            }
        }
    }
    if min_x < max_x && min_y < max_y {
        Some(PixelRect {
            x0: min_x,
            y0: min_y,
            x1: max_x,
            y1: max_y,
        })
    } else {
        None
    }
}

/// 2D affine transform around `(center_x, center_y)` for Free Transform (`Ctrl+T`) and Move (`V`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Transform2D {
    pub center_x: f32,
    pub center_y: f32,
    pub scale_x: f32,
    pub scale_y: f32,
    pub angle_rad: f32,
    pub flip_h: bool,
    pub flip_v: bool,
}

impl Transform2D {
    #[inline]
    fn signed_scale(&self) -> (f32, f32) {
        let sx = if self.flip_h {
            -self.scale_x
        } else {
            self.scale_x
        };
        let sy = if self.flip_v {
            -self.scale_y
        } else {
            self.scale_y
        };
        (sx, sy)
    }

    /// Return the 4 transformed visual bounding corners `(TL, TR, BR, BL)` in document pixel coordinates.
    /// Flipping mirrors the sampled content inside the box without permuting handle indices.
    pub fn corners(&self, base_w: f32, base_h: f32) -> [[f32; 2]; 4] {
        let hx = base_w * 0.5;
        let hy = base_h * 0.5;
        let (sin_a, cos_a) = self.angle_rad.sin_cos();
        let local = [(-hx, -hy), (hx, -hy), (hx, hy), (-hx, hy)];
        let mut out = [[0.0f32; 2]; 4];
        for (i, &(lx, ly)) in local.iter().enumerate() {
            let scaled_x = lx * self.scale_x;
            let scaled_y = ly * self.scale_y;
            out[i] = [
                self.center_x + scaled_x * cos_a - scaled_y * sin_a,
                self.center_y + scaled_x * sin_a + scaled_y * cos_a,
            ];
        }
        out
    }

    /// Map a document coordinate `(doc_x, doc_y)` back into patch-local `[0, base_w) × [0, base_h)`.
    pub fn inverse_map(
        &self,
        doc_x: f32,
        doc_y: f32,
        base_w: f32,
        base_h: f32,
    ) -> Option<(f32, f32)> {
        let (sx, sy) = self.signed_scale();
        if sx.abs() < 1e-6 || sy.abs() < 1e-6 || base_w <= 0.0 || base_h <= 0.0 {
            return None;
        }
        let dx = doc_x - self.center_x;
        let dy = doc_y - self.center_y;
        let (sin_a, cos_a) = self.angle_rad.sin_cos();
        let ux = dx * cos_a + dy * sin_a;
        let uy = -dx * sin_a + dy * cos_a;
        let px = ux / sx + base_w * 0.5;
        let py = uy / sy + base_h * 0.5;
        if px >= 0.0 && py >= 0.0 && px < base_w && py < base_h {
            Some((px, py))
        } else {
            None
        }
    }
}

#[inline]
fn sample_patch_rgba(
    patch: &[u8],
    pw: u32,
    ph: u32,
    sx: f32,
    sy: f32,
    filter: ResampleFilter,
) -> [u8; 4] {
    let w = pw as usize;
    if filter == ResampleFilter::Nearest {
        let ix = (sx.floor() as i32).clamp(0, pw as i32 - 1) as usize;
        let iy = (sy.floor() as i32).clamp(0, ph as i32 - 1) as usize;
        let off = (iy * w + ix) * 4;
        return [patch[off], patch[off + 1], patch[off + 2], patch[off + 3]];
    }

    let load_premul = |x: usize, y: usize| -> [f32; 4] {
        let off = (y * w + x) * 4;
        let a = patch[off + 3] as f32 * (1.0 / 255.0);
        [
            patch[off] as f32 * (1.0 / 255.0) * a,
            patch[off + 1] as f32 * (1.0 / 255.0) * a,
            patch[off + 2] as f32 * (1.0 / 255.0) * a,
            a,
        ]
    };

    let fx = sx - 0.5;
    let fy = sy - 0.5;
    if filter == ResampleFilter::Bilinear {
        let x0 = fx.floor() as i32;
        let y0 = fy.floor() as i32;
        let tx = fx - x0 as f32;
        let ty = fy - y0 as f32;

        let ix0 = x0.clamp(0, pw as i32 - 1) as usize;
        let ix1 = (x0 + 1).clamp(0, pw as i32 - 1) as usize;
        let iy0 = y0.clamp(0, ph as i32 - 1) as usize;
        let iy1 = (y0 + 1).clamp(0, ph as i32 - 1) as usize;

        let p00 = load_premul(ix0, iy0);
        let p10 = load_premul(ix1, iy0);
        let p01 = load_premul(ix0, iy1);
        let p11 = load_premul(ix1, iy1);

        let w00 = (1.0 - tx) * (1.0 - ty);
        let w10 = tx * (1.0 - ty);
        let w01 = (1.0 - tx) * ty;
        let w11 = tx * ty;

        let a = (p00[3] * w00 + p10[3] * w10 + p01[3] * w01 + p11[3] * w11).clamp(0.0, 1.0);
        if a <= 1e-5 {
            return [0, 0, 0, 0];
        }
        let inv_a = 1.0 / a;
        let r = (p00[0] * w00 + p10[0] * w10 + p01[0] * w01 + p11[0] * w11) * inv_a;
        let g = (p00[1] * w00 + p10[1] * w10 + p01[1] * w01 + p11[1] * w11) * inv_a;
        let b = (p00[2] * w00 + p10[2] * w10 + p01[2] * w01 + p11[2] * w11) * inv_a;
        return [
            (r.clamp(0.0, 1.0) * 255.0).round() as u8,
            (g.clamp(0.0, 1.0) * 255.0).round() as u8,
            (b.clamp(0.0, 1.0) * 255.0).round() as u8,
            (a * 255.0).round() as u8,
        ];
    }

    // General separable 2D premultiplied-alpha kernel (Bicubic / Smoother / Sharper / Gaussian / Lanczos3)
    let rad = filter_radius(filter).ceil() as i32;
    let cx = fx.floor() as i32;
    let cy = fy.floor() as i32;
    let max_x = pw as i32 - 1;
    let max_y = ph as i32 - 1;

    let mut acc = [0.0f32; 4];
    let mut w_sum = 0.0f32;
    for dy in (1 - rad)..=rad {
        let sy_i = cy + dy;
        let wy = filter_weight(filter, fy - sy_i as f32);
        if wy.abs() < 1e-7 {
            continue;
        }
        let iy = sy_i.clamp(0, max_y) as usize;
        for dx in (1 - rad)..=rad {
            let sx_i = cx + dx;
            let wx = filter_weight(filter, fx - sx_i as f32);
            let wt = wx * wy;
            if wt.abs() < 1e-7 {
                continue;
            }
            let ix = sx_i.clamp(0, max_x) as usize;
            let p = load_premul(ix, iy);
            acc[0] += p[0] * wt;
            acc[1] += p[1] * wt;
            acc[2] += p[2] * wt;
            acc[3] += p[3] * wt;
            w_sum += wt;
        }
    }
    if w_sum.abs() <= 1e-6 {
        return [0, 0, 0, 0];
    }
    let inv_w = 1.0 / w_sum;
    let a = (acc[3] * inv_w).clamp(0.0, 1.0);
    if a <= 1e-5 {
        return [0, 0, 0, 0];
    }
    let inv_a = inv_w / a;
    [
        ((acc[0] * inv_a).clamp(0.0, 1.0) * 255.0).round() as u8,
        ((acc[1] * inv_a).clamp(0.0, 1.0) * 255.0).round() as u8,
        ((acc[2] * inv_a).clamp(0.0, 1.0) * 255.0).round() as u8,
        (a * 255.0).round() as u8,
    ]
}

#[inline]
fn sample_patch_mask(
    patch: &[u8],
    pw: u32,
    ph: u32,
    sx: f32,
    sy: f32,
    filter: ResampleFilter,
) -> u8 {
    let w = pw as usize;
    if filter == ResampleFilter::Nearest {
        let ix = (sx.floor() as i32).clamp(0, pw as i32 - 1) as usize;
        let iy = (sy.floor() as i32).clamp(0, ph as i32 - 1) as usize;
        return patch[iy * w + ix];
    }
    let fx = sx - 0.5;
    let fy = sy - 0.5;
    let x0 = fx.floor() as i32;
    let y0 = fy.floor() as i32;
    let tx = fx - x0 as f32;
    let ty = fy - y0 as f32;

    let ix0 = x0.clamp(0, pw as i32 - 1) as usize;
    let ix1 = (x0 + 1).clamp(0, pw as i32 - 1) as usize;
    let iy0 = y0.clamp(0, ph as i32 - 1) as usize;
    let iy1 = (y0 + 1).clamp(0, ph as i32 - 1) as usize;

    let v00 = patch[iy0 * w + ix0] as f32;
    let v10 = patch[iy0 * w + ix1] as f32;
    let v01 = patch[iy1 * w + ix0] as f32;
    let v11 = patch[iy1 * w + ix1] as f32;

    let v = v00 * (1.0 - tx) * (1.0 - ty)
        + v10 * tx * (1.0 - ty)
        + v01 * (1.0 - tx) * ty
        + v11 * tx * ty;
    v.round().clamp(0.0, 255.0) as u8
}

#[inline]
pub(crate) fn source_over_rgba(dst: &mut [u8], src: [u8; 4]) {
    let sa_u8 = src[3];
    if sa_u8 == 0 {
        return;
    }
    let da_u8 = dst[3];
    if sa_u8 == 255 || da_u8 == 0 {
        dst[0..4].copy_from_slice(&src);
        return;
    }
    let sa = sa_u8 as f32 * (1.0 / 255.0);
    let da = da_u8 as f32 * (1.0 / 255.0);
    let inv_sa = 1.0 - sa;
    let out_a = sa + da * inv_sa;
    if out_a <= 1e-6 {
        dst[0..4].copy_from_slice(&[0, 0, 0, 0]);
        return;
    }
    let inv_out_a = 1.0 / out_a;
    for c in 0..3 {
        let sc = src[c] as f32 * (1.0 / 255.0);
        let dc = dst[c] as f32 * (1.0 / 255.0);
        let out_c = (sc * sa + dc * da * inv_sa) * inv_out_a;
        dst[c] = (out_c.clamp(0.0, 1.0) * 255.0).round() as u8;
    }
    dst[3] = (out_a.clamp(0.0, 1.0) * 255.0).round() as u8;
}

fn diff_bounds_rgba(before: &[u8], after: &[u8], w: u32, h: u32) -> Option<PixelRect> {
    let sw = w as usize;
    let sh = h as usize;
    if before.len() != sw * sh * 4 || after.len() != sw * sh * 4 {
        return None;
    }
    let mut min_x = u32::MAX;
    let mut min_y = u32::MAX;
    let mut max_x = 0u32;
    let mut max_y = 0u32;

    for y in 0..sh {
        let row_base = y * sw * 4;
        for x in 0..sw {
            let off = row_base + x * 4;
            if before[off..off + 4] != after[off..off + 4] {
                min_x = min_x.min(x as u32);
                min_y = min_y.min(y as u32);
                max_x = max_x.max(x as u32 + 1);
                max_y = max_y.max(y as u32 + 1);
            }
        }
    }
    if min_x < max_x && min_y < max_y {
        Some(PixelRect {
            x0: min_x,
            y0: min_y,
            x1: max_x,
            y1: max_y,
        })
    } else {
        None
    }
}

/// Transform interaction mode matching Patchy / Photoshop's Transform modes.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum TransformMode {
    #[default]
    Free,
    Skew,
    Distort,
    Perspective,
    Warp,
}

/// Parametric Warp presets (4x4 bicubic Bézier surface) with `bend` in `-100..=100`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum WarpPreset {
    #[default]
    Custom,
    Arc,
    Arch,
    Bulge,
    Flag,
    Wave,
}

impl WarpPreset {
    pub const ALL: [Self; 6] = [
        Self::Custom,
        Self::Arc,
        Self::Arch,
        Self::Bulge,
        Self::Flag,
        Self::Wave,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Custom => "Custom",
            Self::Arc => "Arc",
            Self::Arch => "Arch",
            Self::Bulge => "Bulge",
            Self::Flag => "Flag",
            Self::Wave => "Wave",
        }
    }
}

/// Closed-form inverse projective homography mapping document `(x, y)` into unit-square `(u, v)`
/// for any convex quad `[TL, TR, BR, BL]` (used by Skew, Distort, and Perspective transforms).
#[derive(Debug, Clone, Copy)]
struct QuadInverseHomography {
    ia: f32,
    ib: f32,
    ic: f32,
    id: f32,
    ie: f32,
    if_: f32,
    ig: f32,
    ih: f32,
    ii: f32,
}

impl QuadInverseHomography {
    fn from_quad(q: [[f32; 2]; 4]) -> Option<Self> {
        let (x0, y0) = (q[0][0], q[0][1]);
        let (x1, y1) = (q[1][0], q[1][1]);
        let (x2, y2) = (q[2][0], q[2][1]);
        let (x3, y3) = (q[3][0], q[3][1]);

        let dx1 = x1 - x2;
        let dx2 = x3 - x2;
        let dx3 = x0 - x1 + x2 - x3;
        let dy1 = y1 - y2;
        let dy2 = y3 - y2;
        let dy3 = y0 - y1 + y2 - y3;

        let det = dx1 * dy2 - dx2 * dy1;
        if det.abs() < 1e-8 {
            return None;
        }
        let g = (dx3 * dy2 - dx2 * dy3) / det;
        let h = (dx1 * dy3 - dx3 * dy1) / det;
        let a = x1 - x0 + g * x1;
        let b = x3 - x0 + h * x3;
        let c = x0;
        let d = y1 - y0 + g * y1;
        let e = y3 - y0 + h * y3;
        let f = y0;

        let ia = e - f * h;
        let ib = c * h - b;
        let ic = b * f - c * e;
        let id = f * g - d;
        let ie = a - c * g;
        let if_ = c * d - a * f;
        let ig = d * h - e * g;
        let ih = b * g - a * h;
        let ii = a * e - b * d;
        Some(Self {
            ia,
            ib,
            ic,
            id,
            ie,
            if_,
            ig,
            ih,
            ii,
        })
    }

    #[inline]
    fn map_to_uv(&self, x: f32, y: f32) -> Option<(f32, f32)> {
        let w = self.ig * x + self.ih * y + self.ii;
        if w.abs() < 1e-8 {
            return None;
        }
        let u = (self.ia * x + self.ib * y + self.ic) / w;
        let v = (self.id * x + self.ie * y + self.if_) / w;
        if (0.0..=1.0).contains(&u) && (0.0..=1.0).contains(&v) {
            Some((u, v))
        } else {
            None
        }
    }
}

/// Forward projective homography mapping unit-square `(u, v)` to convex quad `q = [TL, TR, BR, BL]`.
/// Falls back to bilinear quad interpolation if the quad is degenerate.
pub fn map_unit_uv_to_quad(q: [[f32; 2]; 4], u: f32, v: f32) -> [f32; 2] {
    let (x0, y0) = (q[0][0], q[0][1]);
    let (x1, y1) = (q[1][0], q[1][1]);
    let (x2, y2) = (q[2][0], q[2][1]);
    let (x3, y3) = (q[3][0], q[3][1]);

    let dx1 = x1 - x2;
    let dx2 = x3 - x2;
    let dx3 = x0 - x1 + x2 - x3;
    let dy1 = y1 - y2;
    let dy2 = y3 - y2;
    let dy3 = y0 - y1 + y2 - y3;

    let det = dx1 * dy2 - dx2 * dy1;
    if det.abs() >= 1e-8 {
        let g = (dx3 * dy2 - dx2 * dy3) / det;
        let h = (dx1 * dy3 - dx3 * dy1) / det;
        let a = x1 - x0 + g * x1;
        let b = x3 - x0 + h * x3;
        let c = x0;
        let d = y1 - y0 + g * y1;
        let e = y3 - y0 + h * y3;
        let f = y0;
        let w = g * u + h * v + 1.0;
        if w.abs() >= 1e-6 {
            return [(a * u + b * v + c) / w, (d * u + e * v + f) / w];
        }
    }
    // Bilinear fallback
    let top = [x0 + (x1 - x0) * u, y0 + (y1 - y0) * u];
    let bot = [x3 + (x2 - x3) * u, y3 + (y2 - y3) * u];
    [
        top[0] + (bot[0] - top[0]) * v,
        top[1] + (bot[1] - top[1]) * v,
    ]
}

#[inline]
fn bernstein3(t: f32) -> [f32; 4] {
    let it = 1.0 - t;
    [it * it * it, 3.0 * t * it * it, 3.0 * t * t * it, t * t * t]
}

/// Evaluate a 4×4 bicubic Bézier warp grid (row-major `[row * 4 + col]`) at `(u, v) ∈ [0, 1]²`.
pub fn eval_warp_grid(grid: &[[f32; 2]; 16], u: f32, v: f32) -> [f32; 2] {
    let bu = bernstein3(u);
    let bv = bernstein3(v);
    let mut x = 0.0f32;
    let mut y = 0.0f32;
    for row in 0..4 {
        let wv = bv[row];
        for col in 0..4 {
            let w = wv * bu[col];
            let p = grid[row * 4 + col];
            x += p[0] * w;
            y += p[1] * w;
        }
    }
    [x, y]
}

/// Construct a uniform 4×4 bicubic Bézier grid spanning `quad = [TL, TR, BR, BL]`.
pub fn warp_grid_from_quad(quad: [[f32; 2]; 4]) -> [[f32; 2]; 16] {
    let mut grid = [[0.0f32; 2]; 16];
    for row in 0..4 {
        let v = row as f32 / 3.0;
        let left = [
            quad[0][0] + (quad[3][0] - quad[0][0]) * v,
            quad[0][1] + (quad[3][1] - quad[0][1]) * v,
        ];
        let right = [
            quad[1][0] + (quad[2][0] - quad[1][0]) * v,
            quad[1][1] + (quad[2][1] - quad[1][1]) * v,
        ];
        for col in 0..4 {
            let u = col as f32 / 3.0;
            grid[row * 4 + col] = [
                left[0] + (right[0] - left[0]) * u,
                left[1] + (right[1] - left[1]) * u,
            ];
        }
    }
    grid
}

/// Apply a parametric [`WarpPreset`] with `bend` in `-100.0..=100.0` to a base quad.
pub fn warp_grid_for_preset(quad: [[f32; 2]; 4], preset: WarpPreset, bend: f32) -> [[f32; 2]; 16] {
    let mut grid = warp_grid_from_quad(quad);
    if preset == WarpPreset::Custom || bend.abs() < 1e-4 {
        return grid;
    }
    let b = (bend / 100.0).clamp(-1.0, 1.0);
    // Local axes of the base quad
    let vx = [quad[1][0] - quad[0][0], quad[1][1] - quad[0][1]];
    let vy = [quad[3][0] - quad[0][0], quad[3][1] - quad[0][1]];
    let len_y = (vy[0] * vy[0] + vy[1] * vy[1]).sqrt().max(1.0);
    let ny = [vy[0] / len_y, vy[1] / len_y];
    let len_x = (vx[0] * vx[0] + vx[1] * vx[1]).sqrt().max(1.0);
    let nx = [vx[0] / len_x, vx[1] / len_x];

    for row in 0..4 {
        let v = row as f32 / 3.0;
        for col in 0..4 {
            let u = col as f32 / 3.0;
            let (du, dv) = match preset {
                WarpPreset::Custom => (0.0, 0.0),
                WarpPreset::Arc => {
                    let arch = -4.0 * u * (1.0 - u) * b * 0.45 * len_y;
                    let fan = (u - 0.5) * (0.5 - v) * b * 0.35 * len_x;
                    (fan, arch)
                }
                WarpPreset::Arch => {
                    let arch = -4.0 * u * (1.0 - u) * b * 0.5 * len_y;
                    (0.0, arch)
                }
                WarpPreset::Bulge => {
                    let mid_u = 4.0 * u * (1.0 - u);
                    let dir = (v - 0.5) * 2.0; // -1 at top, +1 at bottom
                    (0.0, dir * mid_u * b * 0.45 * len_y)
                }
                WarpPreset::Flag => {
                    let s = (u * std::f32::consts::TAU).sin();
                    (0.0, -s * b * 0.32 * len_y)
                }
                WarpPreset::Wave => {
                    let s = (u * std::f32::consts::TAU).sin() * (0.6 + 0.4 * v);
                    (0.0, -s * b * 0.35 * len_y)
                }
            };
            let idx = row * 4 + col;
            grid[idx][0] += nx[0] * du + ny[0] * dv;
            grid[idx][1] += nx[1] * du + ny[1] * dv;
        }
    }
    grid
}

/// Interactive non-destructive floating transform session for Move (`V`) and Free Transform (`Ctrl+T`),
/// supporting Free Transform, Skew, Distort, Perspective (projective homography), and 4×4 Bicubic Warp.
#[derive(Debug, Clone)]
pub struct FloatingTransformSession {
    doc_id: u64,
    layer_id: u64,
    canvas_w: u32,
    canvas_h: u32,
    base_rect: PixelRect,
    floating_w: u32,
    floating_h: u32,
    original_layer_rgba: Vec<u8>,
    backdrop_layer_rgba: Vec<u8>,
    floating_rgba: Vec<u8>,
    original_selection: Option<Vec<u8>>,
    original_contours: Option<Vec<ContourSegment>>,
    floating_selection: Option<Vec<u8>>,
    /// Tracks the last rendered dirty region on `dst_layer_rgba` so incremental preview updates
    /// restore only the previous bounding box from `backdrop_layer_rgba` instead of copying the full canvas.
    last_rendered_rect: Option<PixelRect>,
    /// Optional static clipping mask (e.g. for Paste Into Selection): pasted pixels float and
    /// transform freely, while preview/commit output is clipped inside this mask.
    clip_mask: Option<Vec<u8>>,
    /// Optional exact floating-point source bounding box `[min_x, min_y, max_x, max_y]`
    /// used by geometry-only (Vector) transform sessions.
    source_bounds_f32: Option<[f32; 4]>,
    pub transform: Transform2D,
    /// Active projective quad `[TL, TR, BR, BL]` when in Skew / Distort / Perspective mode.
    pub custom_quad: Option<[[f32; 2]; 4]>,
    /// Active 4×4 bicubic Bézier control mesh when in Warp mode.
    pub warp_grid: Option<[[f32; 2]; 16]>,
    pub filter: ResampleFilter,
    /// When `true` (during interactive mouse drag in Free Transform / Warp), downgrade heavy
    /// multi-tap filters (Bicubic / Lanczos / Gaussian) to fast 4-tap `Bilinear` preview.
    pub interactive_preview: bool,
}

impl FloatingTransformSession {
    pub fn doc_id(&self) -> u64 {
        self.doc_id
    }

    pub fn layer_id(&self) -> u64 {
        self.layer_id
    }

    pub fn canvas_w(&self) -> u32 {
        self.canvas_w
    }

    pub fn canvas_h(&self) -> u32 {
        self.canvas_h
    }

    pub fn base_rect(&self) -> PixelRect {
        self.base_rect
    }

    pub fn floating_size(&self) -> (u32, u32) {
        (self.floating_w, self.floating_h)
    }

    pub fn has_selection(&self) -> bool {
        self.floating_selection.is_some()
    }

    pub fn is_clipped_to_selection(&self) -> bool {
        self.clip_mask.is_some()
    }

    /// True if the floating session has been translated, scaled, rotated, flipped, or warped
    /// away from its initial placement.
    pub fn is_modified(&self) -> bool {
        let init_cx = self.base_rect.x0 as f32 + self.floating_w as f32 * 0.5;
        let init_cy = self.base_rect.y0 as f32 + self.floating_h as f32 * 0.5;
        self.custom_quad.is_some()
            || self.warp_grid.is_some()
            || self.transform.flip_h
            || self.transform.flip_v
            || (self.transform.center_x - init_cx).abs() > 1e-3
            || (self.transform.center_y - init_cy).abs() > 1e-3
            || (self.transform.scale_x - 1.0).abs() > 1e-4
            || (self.transform.scale_y - 1.0).abs() > 1e-4
            || self.transform.angle_rad.abs() > 1e-4
    }

    /// Current axis-aligned bounding box `[min_x, min_y, max_x, max_y]` in document coordinates.
    pub fn current_bounds(&self) -> [f32; 4] {
        let corners = self.current_corners();
        let mut min_x = f32::INFINITY;
        let mut min_y = f32::INFINITY;
        let mut max_x = f32::NEG_INFINITY;
        let mut max_y = f32::NEG_INFINITY;
        for &[cx, cy] in &corners {
            min_x = min_x.min(cx);
            min_y = min_y.min(cy);
            max_x = max_x.max(cx);
            max_y = max_y.max(cy);
        }
        [min_x, min_y, max_x, max_y]
    }

    /// Begin a lightweight geometry-only floating transform session for Vector shapes/paths
    /// from their exact floating-point bounding box `[min_x, min_y, max_x, max_y]`.
    pub fn begin_bounds(
        doc_id: u64,
        layer_id: u64,
        canvas_w: u32,
        canvas_h: u32,
        bounds: [f32; 4],
    ) -> Option<Self> {
        let min_x = bounds[0];
        let min_y = bounds[1];
        let max_x = bounds[2];
        let max_y = bounds[3];
        if !min_x.is_finite() || !min_y.is_finite() || !max_x.is_finite() || !max_y.is_finite() {
            return None;
        }
        let w_f = (max_x - min_x).max(1.0);
        let h_f = (max_y - min_y).max(1.0);
        let base_rect = PixelRect {
            x0: min_x.floor().max(0.0) as u32,
            y0: min_y.floor().max(0.0) as u32,
            x1: max_x.ceil().max(min_x.floor() + 1.0) as u32,
            y1: max_y.ceil().max(min_y.floor() + 1.0) as u32,
        };
        let floating_w = w_f.ceil().max(1.0) as u32;
        let floating_h = h_f.ceil().max(1.0) as u32;
        let transform = Transform2D {
            center_x: (min_x + max_x) * 0.5,
            center_y: (min_y + max_y) * 0.5,
            scale_x: 1.0,
            scale_y: 1.0,
            angle_rad: 0.0,
            flip_h: false,
            flip_v: false,
        };
        Some(Self {
            doc_id,
            layer_id,
            canvas_w,
            canvas_h,
            base_rect,
            floating_w,
            floating_h,
            original_layer_rgba: Vec::new(),
            backdrop_layer_rgba: Vec::new(),
            floating_rgba: Vec::new(),
            original_selection: None,
            original_contours: None,
            floating_selection: None,
            last_rendered_rect: None,
            clip_mask: None,
            source_bounds_f32: Some([min_x, min_y, min_x + w_f, min_y + h_f]),
            transform,
            custom_quad: None,
            warp_grid: None,
            filter: ResampleFilter::Bilinear,
            interactive_preview: false,
        })
    }

    /// Map a document-space point from the original source bounding box through the active
    /// Free Transform (affine), Skew/Distort/Perspective (projective homography), or 4×4 Warp.
    pub fn map_doc_point(&self, pt: [f32; 2]) -> [f32; 2] {
        let [min_x, min_y, max_x, max_y] = self.source_bounds_f32.unwrap_or([
            self.base_rect.x0 as f32,
            self.base_rect.y0 as f32,
            self.base_rect.x0 as f32 + self.floating_w as f32,
            self.base_rect.y0 as f32 + self.floating_h as f32,
        ]);
        let src_w = (max_x - min_x).max(1e-4);
        let src_h = (max_y - min_y).max(1e-4);
        let mut u = (pt[0] - min_x) / src_w;
        let mut v = (pt[1] - min_y) / src_h;

        if let Some(grid) = self.warp_grid {
            if self.transform.flip_h {
                u = 1.0 - u;
            }
            if self.transform.flip_v {
                v = 1.0 - v;
            }
            return eval_warp_grid(&grid, u, v);
        }

        if let Some(q) = self.custom_quad {
            if self.transform.flip_h {
                u = 1.0 - u;
            }
            if self.transform.flip_v {
                v = 1.0 - v;
            }
            return map_unit_uv_to_quad(q, u, v);
        }

        let src_cx = (min_x + max_x) * 0.5;
        let src_cy = (min_y + max_y) * 0.5;
        let lx = pt[0] - src_cx;
        let ly = pt[1] - src_cy;
        let (sx, sy) = self.transform.signed_scale();
        let scaled_x = lx * sx;
        let scaled_y = ly * sy;
        let (sin_a, cos_a) = self.transform.angle_rad.sin_cos();
        [
            self.transform.center_x + scaled_x * cos_a - scaled_y * sin_a,
            self.transform.center_y + scaled_x * sin_a + scaled_y * cos_a,
        ]
    }

    /// Begin a floating transform session on either the active selection cutout or the layer's
    /// non-transparent content bounds. Returns `None` if there is nothing to transform.
    pub fn begin(
        doc_id: u64,
        layer_id: u64,
        canvas_w: u32,
        canvas_h: u32,
        layer_rgba: &[u8],
        selection: Option<&SelectionMask>,
    ) -> Option<Self> {
        let cw = canvas_w as usize;
        let ch = canvas_h as usize;
        if cw == 0 || ch == 0 || layer_rgba.len() != cw * ch * 4 {
            return None;
        }

        let original_layer_rgba = layer_rgba.to_vec();
        let mut backdrop_layer_rgba = layer_rgba.to_vec();

        let (base_rect, floating_rgba, original_selection, original_contours, floating_selection) =
            match selection {
                Some(sel) if !sel.is_empty() => {
                    let rect = sel.bounds()?;
                    let pw = rect.width() as usize;
                    let ph = rect.height() as usize;
                    let mut f_rgba = vec![0u8; pw * ph * 4];
                    let mut f_sel = vec![0u8; pw * ph];
                    let raw_sel = sel.raw_mask();

                    for ly in 0..ph {
                        let cy = rect.y0 as usize + ly;
                        for lx in 0..pw {
                            let cx = rect.x0 as usize + lx;
                            let sel_idx = cy * cw + cx;
                            let sel_u8 = raw_sel[sel_idx];
                            f_sel[ly * pw + lx] = sel_u8;
                            if sel_u8 == 0 {
                                continue;
                            }
                            let sel_a = sel.alpha_at(cx as u32, cy as u32);
                            let src_off = sel_idx * 4;
                            let dst_off = (ly * pw + lx) * 4;
                            let src_a = layer_rgba[src_off + 3];
                            if src_a > 0 {
                                f_rgba[dst_off] = layer_rgba[src_off];
                                f_rgba[dst_off + 1] = layer_rgba[src_off + 1];
                                f_rgba[dst_off + 2] = layer_rgba[src_off + 2];
                                f_rgba[dst_off + 3] =
                                    (src_a as f32 * sel_a).round().clamp(0.0, 255.0) as u8;
                            }
                            if sel_u8 == 255 {
                                backdrop_layer_rgba[src_off..src_off + 4]
                                    .copy_from_slice(&[0, 0, 0, 0]);
                            } else {
                                let keep = (1.0 - sel_a).clamp(0.0, 1.0);
                                backdrop_layer_rgba[src_off + 3] =
                                    (src_a as f32 * keep).round().clamp(0.0, 255.0) as u8;
                            }
                        }
                    }
                    (
                        rect,
                        f_rgba,
                        Some(raw_sel.to_vec()),
                        Some(sel.contour_edges().to_vec()),
                        Some(f_sel),
                    )
                }
                _ => {
                    let rect = non_transparent_bounds(layer_rgba, canvas_w, canvas_h)?;
                    let f_rgba = extract_rgba_patch(layer_rgba, canvas_w, rect);
                    for cy in rect.y0..rect.y1 {
                        let row_start = (cy as usize * cw + rect.x0 as usize) * 4;
                        let row_end = (cy as usize * cw + rect.x1 as usize) * 4;
                        backdrop_layer_rgba[row_start..row_end].fill(0);
                    }
                    (rect, f_rgba, None, None, None)
                }
            };

        let floating_w = base_rect.width();
        let floating_h = base_rect.height();
        let transform = Transform2D {
            center_x: base_rect.x0 as f32 + floating_w as f32 * 0.5,
            center_y: base_rect.y0 as f32 + floating_h as f32 * 0.5,
            scale_x: 1.0,
            scale_y: 1.0,
            angle_rad: 0.0,
            flip_h: false,
            flip_v: false,
        };

        Some(Self {
            doc_id,
            layer_id,
            canvas_w,
            canvas_h,
            base_rect,
            floating_w,
            floating_h,
            original_layer_rgba,
            backdrop_layer_rgba,
            floating_rgba,
            original_selection,
            original_contours,
            floating_selection,
            last_rendered_rect: Some(base_rect),
            clip_mask: None,
            source_bounds_f32: None,
            transform,
            custom_quad: None,
            warp_grid: None,
            filter: ResampleFilter::Bicubic,
            interactive_preview: false,
        })
    }

    /// Begin a non-destructive floating paste session from an arbitrary RGBA patch.
    ///
    /// Existing pixels on `layer_rgba` remain untouched underneath (`backdrop_layer_rgba`) until
    /// committed, and when `clip_mask` is provided (Paste Into Selection), the floating patch can
    /// still be dragged/scaled/rotated freely while its preview and commit are clipped by the mask.
    #[allow(clippy::too_many_arguments)]
    pub fn from_pasted_rgba(
        doc_id: u64,
        layer_id: u64,
        canvas_w: u32,
        canvas_h: u32,
        layer_rgba: &[u8],
        pasted_rgba: &[u8],
        pasted_w: u32,
        pasted_h: u32,
        origin_x: i32,
        origin_y: i32,
        clip_mask: Option<&SelectionMask>,
    ) -> Option<Self> {
        let cw = canvas_w as usize;
        let ch = canvas_h as usize;
        let pw = pasted_w as usize;
        let ph = pasted_h as usize;
        if cw == 0
            || ch == 0
            || pw == 0
            || ph == 0
            || layer_rgba.len() != cw * ch * 4
            || pasted_rgba.len() < pw * ph * 4
        {
            return None;
        }

        let original_layer_rgba = layer_rgba.to_vec();
        let backdrop_layer_rgba = layer_rgba.to_vec();
        let floating_rgba = pasted_rgba[..pw * ph * 4].to_vec();
        let base_rect = PixelRect::from_clamped(
            origin_x,
            origin_y,
            origin_x.saturating_add(pasted_w as i32),
            origin_y.saturating_add(pasted_h as i32),
            canvas_w,
            canvas_h,
        )
        .unwrap_or(PixelRect {
            x0: 0,
            y0: 0,
            x1: canvas_w.min(1),
            y1: canvas_h.min(1),
        });
        let clip_mask = clip_mask
            .filter(|m| !m.is_empty() && m.raw_mask().len() == cw * ch)
            .map(|m| m.raw_mask().to_vec());

        let transform = Transform2D {
            center_x: origin_x as f32 + pasted_w as f32 * 0.5,
            center_y: origin_y as f32 + pasted_h as f32 * 0.5,
            scale_x: 1.0,
            scale_y: 1.0,
            angle_rad: 0.0,
            flip_h: false,
            flip_v: false,
        };

        Some(Self {
            doc_id,
            layer_id,
            canvas_w,
            canvas_h,
            base_rect,
            floating_w: pasted_w,
            floating_h: pasted_h,
            original_layer_rgba,
            backdrop_layer_rgba,
            floating_rgba,
            original_selection: None,
            original_contours: None,
            floating_selection: None,
            last_rendered_rect: None,
            clip_mask,
            source_bounds_f32: None,
            transform,
            custom_quad: None,
            warp_grid: None,
            filter: ResampleFilter::Bicubic,
            interactive_preview: false,
        })
    }

    /// Current 4 outer corners `[TL, TR, BR, BL]` in document space.
    pub fn current_corners(&self) -> [[f32; 2]; 4] {
        if let Some(grid) = self.warp_grid {
            [grid[0], grid[3], grid[15], grid[12]]
        } else if let Some(q) = self.custom_quad {
            q
        } else if let Some([min_x, min_y, max_x, max_y]) = self.source_bounds_f32 {
            self.transform.corners(max_x - min_x, max_y - min_y)
        } else {
            self.transform
                .corners(self.floating_w as f32, self.floating_h as f32)
        }
    }

    /// Render the current `self.transform` (or projective `custom_quad` / bicubic `warp_grid`)
    /// live onto `dst_layer_rgba` (and optional `dst_selection`), returning the dirty `PixelRect`.
    pub fn render_preview(
        &self,
        dst_layer_rgba: &mut [u8],
        dst_selection: Option<&mut SelectionMask>,
    ) -> PixelRect {
        if dst_layer_rgba.len() != self.backdrop_layer_rgba.len() {
            return self.base_rect;
        }
        dst_layer_rgba.copy_from_slice(&self.backdrop_layer_rgba);
        let new_aabb = self.composite_floating_onto_ex(dst_layer_rgba, dst_selection, None);
        match new_aabb {
            Some(r) => self.base_rect.union(r),
            None => self.base_rect,
        }
    }

    /// Incrementally render the current transform onto `dst_layer_rgba` (and optional `dst_selection`),
    /// restoring only the previously rendered dirty rectangle from `backdrop_layer_rgba` instead of
    /// copying the entire canvas. Returns the exact changed `PixelRect` for partial GPU texture upload.
    pub fn render_preview_incremental(
        &mut self,
        dst_layer_rgba: &mut [u8],
        dst_selection: Option<&mut SelectionMask>,
    ) -> PixelRect {
        if dst_layer_rgba.len() != self.backdrop_layer_rgba.len() {
            return self.base_rect;
        }
        let prev_rect = self.last_rendered_rect;
        if let Some(prev) = prev_rect {
            let cw = self.canvas_w as usize;
            let x0 = prev.x0.min(self.canvas_w) as usize;
            let x1 = prev.x1.min(self.canvas_w) as usize;
            let y0 = prev.y0.min(self.canvas_h) as usize;
            let y1 = prev.y1.min(self.canvas_h) as usize;
            if x0 < x1 && y0 < y1 {
                let row_bytes = (x1 - x0) * 4;
                for y in y0..y1 {
                    let off = (y * cw + x0) * 4;
                    dst_layer_rgba[off..off + row_bytes]
                        .copy_from_slice(&self.backdrop_layer_rgba[off..off + row_bytes]);
                }
            }
        }
        let new_aabb = self.composite_floating_onto_ex(dst_layer_rgba, dst_selection, prev_rect);
        self.last_rendered_rect = new_aabb;
        match (prev_rect, new_aabb) {
            (Some(a), Some(b)) => a.union(b),
            (Some(a), None) => a,
            (None, Some(b)) => b,
            (None, None) => self.base_rect,
        }
    }

    /// Render only the transformed floating pixels onto a fresh transparent `(canvas_w × canvas_h)`
    /// buffer (respecting any active `clip_mask`), used when promoting a floating paste to a new layer.
    pub fn render_transformed_isolated(&self) -> Vec<u8> {
        let mut dst = vec![0u8; (self.canvas_w as usize) * (self.canvas_h as usize) * 4];
        let _ = self.composite_floating_onto_ex(&mut dst, None, None);
        dst
    }

    /// Returns `Some((dst_x0, dst_y0))` when the current transform is a pure integer pixel translation
    /// (scale 1, angle 0, no flip/quad/warp), enabling lossless O(patch) direct compositing without resampling.
    fn pure_integer_translation(&self) -> Option<(i32, i32)> {
        if self.warp_grid.is_some()
            || self.custom_quad.is_some()
            || self.transform.flip_h
            || self.transform.flip_v
            || (self.transform.scale_x - 1.0).abs() > 1e-5
            || (self.transform.scale_y - 1.0).abs() > 1e-5
            || self.transform.angle_rad.abs() > 1e-5
        {
            return None;
        }
        let fx = self.transform.center_x - self.floating_w as f32 * 0.5;
        let fy = self.transform.center_y - self.floating_h as f32 * 0.5;
        let ix = fx.round();
        let iy = fy.round();
        if (fx - ix).abs() <= 1e-4 && (fy - iy).abs() <= 1e-4 {
            Some((ix as i32, iy as i32))
        } else {
            None
        }
    }

    fn composite_floating_onto_ex(
        &self,
        dst_layer_rgba: &mut [u8],
        dst_selection: Option<&mut SelectionMask>,
        prev_rect: Option<PixelRect>,
    ) -> Option<PixelRect> {
        let cw = self.canvas_w as usize;
        let pw = self.floating_w;
        let ph = self.floating_h;
        let base_w = pw as f32;
        let base_h = ph as f32;
        let clip_mask = self.clip_mask.as_deref();

        // 0. Fast lossless path for pure integer translation (Move tool / pixel nudge):
        //    zero resampling, zero full-canvas mask zeroing, O(edges) contour shift.
        if let Some((dst_x0, dst_y0)) = self.pure_integer_translation() {
            let aabb = PixelRect::from_clamped(
                dst_x0,
                dst_y0,
                dst_x0.saturating_add(pw as i32),
                dst_y0.saturating_add(ph as i32),
                self.canvas_w,
                self.canvas_h,
            );
            if let Some(rect) = aabb {
                let f_w = pw as usize;
                for y in rect.y0..rect.y1 {
                    let ly = (y as i32 - dst_y0) as usize;
                    let dst_row = y as usize * cw;
                    let src_row = ly * f_w;
                    for x in rect.x0..rect.x1 {
                        let lx = (x as i32 - dst_x0) as usize;
                        let s_off = (src_row + lx) * 4;
                        let sa = self.floating_rgba[s_off + 3];
                        if sa == 0 {
                            continue;
                        }
                        let idx = dst_row + x as usize;
                        let mut sampled = [
                            self.floating_rgba[s_off],
                            self.floating_rgba[s_off + 1],
                            self.floating_rgba[s_off + 2],
                            sa,
                        ];
                        if let Some(cm) = clip_mask {
                            let cv = cm[idx];
                            if cv == 0 {
                                continue;
                            }
                            if cv < 255 {
                                sampled[3] = ((sa as u16 * cv as u16 + 127) / 255) as u8;
                            }
                        }
                        let d_off = idx * 4;
                        source_over_rgba(&mut dst_layer_rgba[d_off..d_off + 4], sampled);
                    }
                }
            }
            if let (Some(fmask), Some(sel)) = (&self.floating_selection, dst_selection) {
                let shift_x = dst_x0 - self.base_rect.x0 as i32;
                let shift_y = dst_y0 - self.base_rect.y0 as i32;
                let orig_contours = self
                    .original_contours
                    .as_deref()
                    .map(|c| (c, shift_x, shift_y));
                sel.set_from_shifted_patch(prev_rect, fmask, pw, ph, dst_x0, dst_y0, orig_contours);
            }
            return aabb;
        }

        let effective_filter = if self.interactive_preview && self.filter != ResampleFilter::Nearest
        {
            ResampleFilter::Bilinear
        } else {
            match self.filter {
                ResampleFilter::BicubicAutomatic => {
                    let avg_scale = (self.transform.scale_x + self.transform.scale_y) * 0.5;
                    if avg_scale > 1.05 {
                        ResampleFilter::BicubicSmoother
                    } else if avg_scale < 0.95 {
                        ResampleFilter::BicubicSharper
                    } else {
                        ResampleFilter::Bicubic
                    }
                }
                other => other,
            }
        };

        // 1. 4×4 Bicubic Bézier Warp rendering (16×16 subdivided triangle mesh)
        if let Some(grid) = self.warp_grid {
            let mut min_x = f32::INFINITY;
            let mut min_y = f32::INFINITY;
            let mut max_x = f32::NEG_INFINITY;
            let mut max_y = f32::NEG_INFINITY;
            const STEPS: usize = 16;
            let mut pts = [[0.0f32; 2]; (STEPS + 1) * (STEPS + 1)];
            for j in 0..=STEPS {
                let v = j as f32 / STEPS as f32;
                for i in 0..=STEPS {
                    let u = i as f32 / STEPS as f32;
                    let p = eval_warp_grid(&grid, u, v);
                    min_x = min_x.min(p[0]);
                    min_y = min_y.min(p[1]);
                    max_x = max_x.max(p[0]);
                    max_y = max_y.max(p[1]);
                    pts[j * (STEPS + 1) + i] = p;
                }
            }
            let mut sel_raw = dst_selection
                .as_ref()
                .map(|s| vec![0u8; s.raw_mask().len()]);
            let raster_tri = |p0: [f32; 2],
                              uv0: [f32; 2],
                              p1: [f32; 2],
                              uv1: [f32; 2],
                              p2: [f32; 2],
                              uv2: [f32; 2],
                              dst_rgba: &mut [u8],
                              dst_sel: &mut Option<Vec<u8>>| {
                let area = (p1[0] - p0[0]) * (p2[1] - p0[1]) - (p1[1] - p0[1]) * (p2[0] - p0[0]);
                if area.abs() < 1e-4 {
                    return;
                }
                let inv_area = 1.0 / area;
                let tx0 = p0[0].min(p1[0]).min(p2[0]).floor().max(0.0) as u32;
                let ty0 = p0[1].min(p1[1]).min(p2[1]).floor().max(0.0) as u32;
                let tx1 = (p0[0].max(p1[0]).max(p2[0]).ceil() as i32).clamp(0, self.canvas_w as i32)
                    as u32;
                let ty1 = (p0[1].max(p1[1]).max(p2[1]).ceil() as i32).clamp(0, self.canvas_h as i32)
                    as u32;
                for y in ty0..ty1 {
                    let py = y as f32 + 0.5;
                    let row_base = y as usize * cw;
                    for x in tx0..tx1 {
                        let px = x as f32 + 0.5;
                        let w0 =
                            ((p1[0] - px) * (p2[1] - py) - (p1[1] - py) * (p2[0] - px)) * inv_area;
                        let w1 =
                            ((p2[0] - px) * (p0[1] - py) - (p2[1] - py) * (p0[0] - px)) * inv_area;
                        let w2 = 1.0 - w0 - w1;
                        if w0 >= -1e-4 && w1 >= -1e-4 && w2 >= -1e-4 {
                            let idx = row_base + x as usize;
                            let clip_a = if let Some(cm) = clip_mask {
                                let v = cm[idx];
                                if v == 0 {
                                    continue;
                                }
                                v as f32 / 255.0
                            } else {
                                1.0
                            };
                            let mut u = (w0 * uv0[0] + w1 * uv1[0] + w2 * uv2[0]).clamp(0.0, 1.0);
                            let mut v = (w0 * uv0[1] + w1 * uv1[1] + w2 * uv2[1]).clamp(0.0, 1.0);
                            if self.transform.flip_h {
                                u = 1.0 - u;
                            }
                            if self.transform.flip_v {
                                v = 1.0 - v;
                            }
                            let sx = u * base_w;
                            let sy = v * base_h;
                            let mut sampled = sample_patch_rgba(
                                &self.floating_rgba,
                                pw,
                                ph,
                                sx,
                                sy,
                                effective_filter,
                            );
                            if clip_a < 1.0 {
                                sampled[3] = (sampled[3] as f32 * clip_a).round() as u8;
                            }
                            let off = idx * 4;
                            source_over_rgba(&mut dst_rgba[off..off + 4], sampled);
                            if let (Some(fmask), Some(sbuf)) =
                                (&self.floating_selection, dst_sel.as_mut())
                            {
                                sbuf[idx] =
                                    sample_patch_mask(fmask, pw, ph, sx, sy, effective_filter);
                            }
                        }
                    }
                }
            };
            for j in 0..STEPS {
                let v0 = j as f32 / STEPS as f32;
                let v1 = (j + 1) as f32 / STEPS as f32;
                for i in 0..STEPS {
                    let u0 = i as f32 / STEPS as f32;
                    let u1 = (i + 1) as f32 / STEPS as f32;
                    let p00 = pts[j * (STEPS + 1) + i];
                    let p10 = pts[j * (STEPS + 1) + i + 1];
                    let p01 = pts[(j + 1) * (STEPS + 1) + i];
                    let p11 = pts[(j + 1) * (STEPS + 1) + i + 1];
                    raster_tri(
                        p00,
                        [u0, v0],
                        p10,
                        [u1, v0],
                        p11,
                        [u1, v1],
                        dst_layer_rgba,
                        &mut sel_raw,
                    );
                    raster_tri(
                        p00,
                        [u0, v0],
                        p11,
                        [u1, v1],
                        p01,
                        [u0, v1],
                        dst_layer_rgba,
                        &mut sel_raw,
                    );
                }
            }
            let aabb = PixelRect::from_clamped(
                min_x.floor() as i32,
                min_y.floor() as i32,
                max_x.ceil() as i32,
                max_y.ceil() as i32,
                self.canvas_w,
                self.canvas_h,
            );
            if let (Some(sbuf), Some(sel)) = (sel_raw, dst_selection) {
                sel.raw_mask_mut().copy_from_slice(&sbuf);
                sel.rebuild_cache_in_rect(aabb);
            }
            return aabb;
        }

        // 2. Projective Homography (Skew / Distort / Perspective) or Affine Free Transform
        let corners = self.current_corners();
        let homography = self.custom_quad.and_then(QuadInverseHomography::from_quad);

        let mut min_x = f32::INFINITY;
        let mut min_y = f32::INFINITY;
        let mut max_x = f32::NEG_INFINITY;
        let mut max_y = f32::NEG_INFINITY;
        for &[cx, cy] in &corners {
            min_x = min_x.min(cx);
            min_y = min_y.min(cy);
            max_x = max_x.max(cx);
            max_y = max_y.max(cy);
        }

        let aabb = PixelRect::from_clamped(
            min_x.floor() as i32,
            min_y.floor() as i32,
            max_x.ceil() as i32,
            max_y.ceil() as i32,
            self.canvas_w,
            self.canvas_h,
        );

        let map_src = |doc_x: f32, doc_y: f32| -> Option<(f32, f32)> {
            if self.custom_quad.is_some() {
                let h = homography?;
                let (mut u, mut v) = h.map_to_uv(doc_x, doc_y)?;
                if self.transform.flip_h {
                    u = 1.0 - u;
                }
                if self.transform.flip_v {
                    v = 1.0 - v;
                }
                Some((u * base_w, v * base_h))
            } else {
                self.transform.inverse_map(doc_x, doc_y, base_w, base_h)
            }
        };

        if let Some(rect) = aabb {
            let row_bytes = cw * 4;
            let x0 = rect.x0;
            let x1 = rect.x1;
            let y0 = rect.y0;
            let y1 = rect.y1;
            let floating_rgba = &self.floating_rgba;
            let process_row = |rel_y: usize, row_dst: &mut [u8]| {
                let y = y0 + rel_y as u32;
                let doc_y = y as f32 + 0.5;
                let row_base = y as usize * cw;
                for x in x0..x1 {
                    let idx = row_base + x as usize;
                    let clip_a = if let Some(cm) = clip_mask {
                        let v = cm[idx];
                        if v == 0 {
                            continue;
                        }
                        v as f32 / 255.0
                    } else {
                        1.0
                    };
                    let doc_x = x as f32 + 0.5;
                    if let Some((sx, sy)) = map_src(doc_x, doc_y) {
                        let mut sampled =
                            sample_patch_rgba(floating_rgba, pw, ph, sx, sy, effective_filter);
                        if clip_a < 1.0 {
                            sampled[3] = (sampled[3] as f32 * clip_a).round() as u8;
                        }
                        let off = x as usize * 4;
                        source_over_rgba(&mut row_dst[off..off + 4], sampled);
                    }
                }
            };
            let dst_slice = &mut dst_layer_rgba[y0 as usize * row_bytes..y1 as usize * row_bytes];
            if (rect.width() as usize * rect.height() as usize) >= 16_384 {
                dst_slice
                    .par_chunks_mut(row_bytes)
                    .enumerate()
                    .for_each(|(rel_y, row_dst)| process_row(rel_y, row_dst));
            } else {
                dst_slice
                    .chunks_mut(row_bytes)
                    .enumerate()
                    .for_each(|(rel_y, row_dst)| process_row(rel_y, row_dst));
            }
        }

        if let (Some(fmask), Some(sel)) = (&self.floating_selection, dst_selection) {
            if let Some(prev) = prev_rect.or_else(|| sel.bounds()) {
                sel.clear_mask_rect(prev);
            } else {
                sel.raw_mask_mut().fill(0);
            }
            let raw = sel.raw_mask_mut();
            if let Some(rect) = aabb {
                for y in rect.y0..rect.y1 {
                    let doc_y = y as f32 + 0.5;
                    let row_base = y as usize * cw;
                    for x in rect.x0..rect.x1 {
                        let doc_x = x as f32 + 0.5;
                        if let Some((sx, sy)) = map_src(doc_x, doc_y) {
                            raw[row_base + x as usize] =
                                sample_patch_mask(fmask, pw, ph, sx, sy, effective_filter);
                        }
                    }
                }
            }
            sel.rebuild_cache_in_rect(aabb);
        }

        aabb
    }

    /// Restore the layer (and selection mask, if any) back to its exact pre-session state.
    pub fn restore(&self, dst_layer_rgba: &mut [u8], dst_selection: Option<&mut SelectionMask>) {
        if dst_layer_rgba.len() == self.original_layer_rgba.len() {
            dst_layer_rgba.copy_from_slice(&self.original_layer_rgba);
        }
        if let (Some(orig_sel), Some(sel)) = (&self.original_selection, dst_selection)
            && sel.raw_mask().len() == orig_sel.len()
        {
            sel.raw_mask_mut().copy_from_slice(orig_sel);
            sel.rebuild_cache();
        }
    }

    /// Build a minimal `HistoryTransaction` capturing the pixel patch (and selection patch, if changed).
    pub fn commit_transaction(
        &self,
        label: impl Into<String>,
        final_layer_rgba: &[u8],
        final_selection: Option<&SelectionMask>,
    ) -> HistoryTransaction {
        let mut deltas = Vec::new();
        if let Some(rect) = diff_bounds_rgba(
            &self.original_layer_rgba,
            final_layer_rgba,
            self.canvas_w,
            self.canvas_h,
        ) {
            let before = extract_rgba_patch(&self.original_layer_rgba, self.canvas_w, rect);
            let after = extract_rgba_patch(final_layer_rgba, self.canvas_w, rect);
            deltas.push(UndoDelta::PixelPatch(PixelPatchUndo {
                doc_id: self.doc_id,
                layer_id: self.layer_id,
                rect,
                before,
                after,
            }));
        }

        if let (Some(orig_sel), Some(sel)) = (&self.original_selection, final_selection)
            && orig_sel.as_slice() != sel.raw_mask()
        {
            deltas.push(UndoDelta::SelectionPatch {
                doc_id: self.doc_id,
                before: Some(orig_sel.clone()),
                after: Some(sel.raw_mask().to_vec()),
                width: self.canvas_w,
                height: self.canvas_h,
            });
        }

        HistoryTransaction {
            doc_id: self.doc_id,
            label: label.into(),
            deltas,
        }
    }
}

/// Apply a lossless quick rotate/flip in place to only the active layer's content bounds
/// (or active selection cutout), returning an atomic `HistoryTransaction` when pixels changed.
pub fn apply_quick_transform_to_layer(
    doc_id: u64,
    layer_id: u64,
    w: u32,
    h: u32,
    layer_rgba: &mut [u8],
    mut selection: Option<&mut SelectionMask>,
    kind: QuickTransformKind,
) -> Option<HistoryTransaction> {
    let cw = w as usize;
    let ch = h as usize;
    if cw == 0 || ch == 0 || layer_rgba.len() != cw * ch * 4 {
        return None;
    }

    let sel_ref = selection.as_deref();
    let session = FloatingTransformSession::begin(doc_id, layer_id, w, h, layer_rgba, sel_ref)?;
    let pw = session.base_rect.width();
    let ph = session.base_rect.height();

    let (tw, th, t_rgba) = quick_transform_rgba(&session.floating_rgba, pw, ph, kind);
    let t_mask = session
        .floating_selection
        .as_deref()
        .map(|m| quick_transform_mask(m, pw, ph, kind).2);

    // Center transformed patch on the original base_rect center
    let cx = session.base_rect.x0 as f32 + pw as f32 * 0.5;
    let cy = session.base_rect.y0 as f32 + ph as f32 * 0.5;
    let dst_x0 = (cx - tw as f32 * 0.5).round() as i32;
    let dst_y0 = (cy - th as f32 * 0.5).round() as i32;

    layer_rgba.copy_from_slice(&session.backdrop_layer_rgba);
    for ly in 0..th {
        let dy = dst_y0 + ly as i32;
        if dy < 0 || dy >= h as i32 {
            continue;
        }
        for lx in 0..tw {
            let dx = dst_x0 + lx as i32;
            if dx < 0 || dx >= w as i32 {
                continue;
            }
            let s_off = (ly as usize * tw as usize + lx as usize) * 4;
            let d_off = (dy as usize * cw + dx as usize) * 4;
            let src_px = [
                t_rgba[s_off],
                t_rgba[s_off + 1],
                t_rgba[s_off + 2],
                t_rgba[s_off + 3],
            ];
            source_over_rgba(&mut layer_rgba[d_off..d_off + 4], src_px);
        }
    }

    if let (Some(tm), Some(sel)) = (t_mask, selection.as_deref_mut()) {
        let raw = sel.raw_mask_mut();
        raw.fill(0);
        for ly in 0..th {
            let dy = dst_y0 + ly as i32;
            if dy < 0 || dy >= h as i32 {
                continue;
            }
            for lx in 0..tw {
                let dx = dst_x0 + lx as i32;
                if dx < 0 || dx >= w as i32 {
                    continue;
                }
                raw[dy as usize * cw + dx as usize] = tm[ly as usize * tw as usize + lx as usize];
            }
        }
        sel.rebuild_cache();
    }

    let tx = session.commit_transaction(
        format!("Layer {}", kind.label()),
        layer_rgba,
        selection.as_deref(),
    );
    if tx.is_empty() { None } else { Some(tx) }
}
