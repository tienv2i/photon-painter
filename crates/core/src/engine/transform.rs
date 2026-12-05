//! Pure, deterministic, premultiplied-alpha-safe Image, Canvas & Layer Geometry Engine.
//!
//! Zero GUI dependencies: shared across GUI dialogs/tools, Headless, CLI, and MCP automation.

use std::f32::consts::PI;

use painter_protocol::ResampleFilter;

use crate::engine::history::{HistoryTransaction, UndoDelta};
use crate::engine::selection::SelectionMask;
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
        ResampleFilter::Bicubic => 2.0,
        ResampleFilter::Gaussian => 2.0,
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
        ResampleFilter::Bicubic => {
            if ax < 1.0 {
                (1.5 * ax - 2.5) * ax * ax + 1.0
            } else if ax < 2.0 {
                ((-0.5 * ax + 2.5) * ax - 4.0) * ax + 2.0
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

fn fit_dimensions(src_w: u32, src_h: u32, dst_w: u32, dst_h: u32) -> (u32, u32) {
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

    /// Return the 4 transformed corners `(TL, TR, BR, BL)` in document pixel coordinates.
    pub fn corners(&self, base_w: f32, base_h: f32) -> [[f32; 2]; 4] {
        let hx = base_w * 0.5;
        let hy = base_h * 0.5;
        let (sx, sy) = self.signed_scale();
        let (sin_a, cos_a) = self.angle_rad.sin_cos();
        let local = [(-hx, -hy), (hx, -hy), (hx, hy), (-hx, hy)];
        let mut out = [[0.0f32; 2]; 4];
        for (i, &(lx, ly)) in local.iter().enumerate() {
            let scaled_x = lx * sx;
            let scaled_y = ly * sy;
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
fn sample_patch_rgba(patch: &[u8], pw: u32, ph: u32, sx: f32, sy: f32, nearest: bool) -> [u8; 4] {
    let w = pw as usize;
    let h = ph as usize;
    if nearest {
        let ix = (sx.floor() as i32).clamp(0, pw as i32 - 1) as usize;
        let iy = (sy.floor() as i32).clamp(0, ph as i32 - 1) as usize;
        let off = (iy * w + ix) * 4;
        return [patch[off], patch[off + 1], patch[off + 2], patch[off + 3]];
    }

    // Premultiplied-alpha-safe bilinear interpolation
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
    let _ = h;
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
    [
        (r.clamp(0.0, 1.0) * 255.0).round() as u8,
        (g.clamp(0.0, 1.0) * 255.0).round() as u8,
        (b.clamp(0.0, 1.0) * 255.0).round() as u8,
        (a * 255.0).round() as u8,
    ]
}

#[inline]
fn sample_patch_mask(patch: &[u8], pw: u32, ph: u32, sx: f32, sy: f32, nearest: bool) -> u8 {
    let w = pw as usize;
    if nearest {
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
fn source_over_rgba(dst: &mut [u8], src: [u8; 4]) {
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

/// Interactive non-destructive floating transform session for Move (`V`) and Free Transform (`Ctrl+T`).
#[derive(Debug, Clone)]
pub struct FloatingTransformSession {
    doc_id: u64,
    layer_id: u64,
    canvas_w: u32,
    canvas_h: u32,
    base_rect: PixelRect,
    original_layer_rgba: Vec<u8>,
    backdrop_layer_rgba: Vec<u8>,
    floating_rgba: Vec<u8>,
    original_selection: Option<Vec<u8>>,
    floating_selection: Option<Vec<u8>>,
    pub transform: Transform2D,
    pub filter: ResampleFilter,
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

    pub fn has_selection(&self) -> bool {
        self.floating_selection.is_some()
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

        let (base_rect, floating_rgba, original_selection, floating_selection) = match selection {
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
                (rect, f_rgba, Some(raw_sel.to_vec()), Some(f_sel))
            }
            _ => {
                let rect = non_transparent_bounds(layer_rgba, canvas_w, canvas_h)?;
                let f_rgba = extract_rgba_patch(layer_rgba, canvas_w, rect);
                for cy in rect.y0..rect.y1 {
                    let row_start = (cy as usize * cw + rect.x0 as usize) * 4;
                    let row_end = (cy as usize * cw + rect.x1 as usize) * 4;
                    backdrop_layer_rgba[row_start..row_end].fill(0);
                }
                (rect, f_rgba, None, None)
            }
        };

        let transform = Transform2D {
            center_x: base_rect.x0 as f32 + base_rect.width() as f32 * 0.5,
            center_y: base_rect.y0 as f32 + base_rect.height() as f32 * 0.5,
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
            original_layer_rgba,
            backdrop_layer_rgba,
            floating_rgba,
            original_selection,
            floating_selection,
            transform,
            filter: ResampleFilter::Bilinear,
        })
    }

    /// Render the current `self.transform` live onto `dst_layer_rgba` (and optional `dst_selection`),
    /// returning the dirty `PixelRect` affected on the canvas.
    pub fn render_preview(
        &self,
        dst_layer_rgba: &mut [u8],
        dst_selection: Option<&mut SelectionMask>,
    ) -> PixelRect {
        let cw = self.canvas_w as usize;
        if dst_layer_rgba.len() != self.backdrop_layer_rgba.len() {
            return self.base_rect;
        }
        dst_layer_rgba.copy_from_slice(&self.backdrop_layer_rgba);

        let pw = self.base_rect.width();
        let ph = self.base_rect.height();
        let base_w = pw as f32;
        let base_h = ph as f32;
        let corners = self.transform.corners(base_w, base_h);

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
        let nearest = self.filter == ResampleFilter::Nearest;

        if let Some(rect) = aabb {
            for y in rect.y0..rect.y1 {
                let doc_y = y as f32 + 0.5;
                let row_base = y as usize * cw;
                for x in rect.x0..rect.x1 {
                    let doc_x = x as f32 + 0.5;
                    if let Some((sx, sy)) = self.transform.inverse_map(doc_x, doc_y, base_w, base_h)
                    {
                        let sampled =
                            sample_patch_rgba(&self.floating_rgba, pw, ph, sx, sy, nearest);
                        let off = (row_base + x as usize) * 4;
                        source_over_rgba(&mut dst_layer_rgba[off..off + 4], sampled);
                    }
                }
            }
        }

        if let (Some(fmask), Some(sel)) = (&self.floating_selection, dst_selection) {
            let raw = sel.raw_mask_mut();
            raw.fill(0);
            if let Some(rect) = aabb {
                for y in rect.y0..rect.y1 {
                    let doc_y = y as f32 + 0.5;
                    let row_base = y as usize * cw;
                    for x in rect.x0..rect.x1 {
                        let doc_x = x as f32 + 0.5;
                        if let Some((sx, sy)) =
                            self.transform.inverse_map(doc_x, doc_y, base_w, base_h)
                        {
                            raw[row_base + x as usize] =
                                sample_patch_mask(fmask, pw, ph, sx, sy, nearest);
                        }
                    }
                }
            }
            sel.rebuild_cache();
        }

        match aabb {
            Some(r) => self.base_rect.union(r),
            None => self.base_rect,
        }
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
