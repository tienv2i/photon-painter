//! Additional spatial, edge-preserving, sharpening, and noise filters implementing `PixelFilter`.

use crate::engine::filter::{GaussianBlurFilter, PixelFilter};
use crate::engine::surface::PixelRect;
use rayon::prelude::*;

#[inline]
fn sanitize_f32(val: f32, min: f32, max: f32, fallback: f32) -> f32 {
    if val.is_finite() {
        val.clamp(min, max)
    } else {
        fallback
    }
}

fn validate_rgba_roi(
    src: &[u8],
    dst: &mut [u8],
    width: u32,
    height: u32,
    roi: PixelRect,
) -> Option<PixelRect> {
    let expected = (width as usize)
        .checked_mul(height as usize)?
        .checked_mul(4)?;
    if src.len() < expected || dst.len() < expected {
        return None;
    }
    PixelRect::from_clamped(
        roi.x0 as i32,
        roi.y0 as i32,
        roi.x1 as i32,
        roi.y1 as i32,
        width,
        height,
    )
}

fn validate_mask_roi(
    src: &[u8],
    dst: &mut [u8],
    width: u32,
    height: u32,
    roi: PixelRect,
) -> Option<PixelRect> {
    let expected = (width as usize).checked_mul(height as usize)?;
    if src.len() < expected || dst.len() < expected {
        return None;
    }
    PixelRect::from_clamped(
        roi.x0 as i32,
        roi.y0 as i32,
        roi.x1 as i32,
        roi.y1 as i32,
        width,
        height,
    )
}

fn copy_rgba_roi(src: &[u8], dst: &mut [u8], width: u32, roi: PixelRect) {
    let w = width as usize;
    let row_bytes = (roi.width() as usize) * 4;
    for y in roi.y0..roi.y1 {
        let off = ((y as usize) * w + (roi.x0 as usize)) * 4;
        dst[off..off + row_bytes].copy_from_slice(&src[off..off + row_bytes]);
    }
}

fn copy_mask_roi(src: &[u8], dst: &mut [u8], width: u32, roi: PixelRect) {
    let w = width as usize;
    let row_bytes = roi.width() as usize;
    for y in roi.y0..roi.y1 {
        let off = (y as usize) * w + (roi.x0 as usize);
        dst[off..off + row_bytes].copy_from_slice(&src[off..off + row_bytes]);
    }
}

fn load_premul_rgba_rect(src: &[u8], full_w: usize, rect: PixelRect) -> Vec<[f32; 4]> {
    let ew = rect.width() as usize;
    let eh = rect.height() as usize;
    let mut buf = vec![[0.0f32; 4]; ew * eh];
    for ly in 0..eh {
        let sy = (rect.y0 as usize) + ly;
        for lx in 0..ew {
            let sx = (rect.x0 as usize) + lx;
            let off = (sy * full_w + sx) * 4;
            let a = src[off + 3] as f32 / 255.0;
            buf[ly * ew + lx] = [
                src[off] as f32 * a,
                src[off + 1] as f32 * a,
                src[off + 2] as f32 * a,
                src[off + 3] as f32,
            ];
        }
    }
    buf
}

fn load_mask_rect(src: &[u8], full_w: usize, rect: PixelRect) -> Vec<f32> {
    let ew = rect.width() as usize;
    let eh = rect.height() as usize;
    let mut buf = vec![0.0f32; ew * eh];
    for ly in 0..eh {
        let sy = (rect.y0 as usize) + ly;
        for lx in 0..ew {
            let sx = (rect.x0 as usize) + lx;
            buf[ly * ew + lx] = src[sy * full_w + sx] as f32;
        }
    }
    buf
}

#[inline]
fn unpremul_to_rgba(p: [f32; 4], out: &mut [u8]) {
    let a_u8 = p[3].round().clamp(0.0, 255.0) as u8;
    if a_u8 == 0 {
        out[..4].copy_from_slice(&[0, 0, 0, 0]);
    } else {
        let inv_a = 255.0 / p[3].max(1e-4);
        out[0] = (p[0] * inv_a).round().clamp(0.0, 255.0) as u8;
        out[1] = (p[1] * inv_a).round().clamp(0.0, 255.0) as u8;
        out[2] = (p[2] * inv_a).round().clamp(0.0, 255.0) as u8;
        out[3] = a_u8;
    }
}

/// Horizontal 1D O(1) sliding-window box blur pass on a 4-channel f32 buffer `(w x h)`.
fn box_blur_h_f32x4(src: &[[f32; 4]], dst: &mut [[f32; 4]], w: usize, h: usize, radius: usize) {
    if radius == 0 || w == 0 || h == 0 {
        dst.copy_from_slice(src);
        return;
    }
    let inv = 1.0 / (2 * radius + 1) as f32;
    let r = radius as isize;
    let wi = w as isize;
    for y in 0..h {
        let row = y * w;
        let mut acc = [0.0f32; 4];
        for k in -r..=r {
            let sx = k.clamp(0, wi - 1) as usize;
            let p = src[row + sx];
            acc[0] += p[0];
            acc[1] += p[1];
            acc[2] += p[2];
            acc[3] += p[3];
        }
        for x in 0..w {
            dst[row + x] = [acc[0] * inv, acc[1] * inv, acc[2] * inv, acc[3] * inv];
            let out_x = (x as isize - r).clamp(0, wi - 1) as usize;
            let in_x = (x as isize + r + 1).clamp(0, wi - 1) as usize;
            let po = src[row + out_x];
            let pi = src[row + in_x];
            acc[0] += pi[0] - po[0];
            acc[1] += pi[1] - po[1];
            acc[2] += pi[2] - po[2];
            acc[3] += pi[3] - po[3];
        }
    }
}

/// Vertical 1D O(1) sliding-window box blur pass on a 4-channel f32 buffer `(w x h)`.
fn box_blur_v_f32x4(src: &[[f32; 4]], dst: &mut [[f32; 4]], w: usize, h: usize, radius: usize) {
    if radius == 0 || w == 0 || h == 0 {
        dst.copy_from_slice(src);
        return;
    }
    let inv = 1.0 / (2 * radius + 1) as f32;
    let r = radius as isize;
    let hi = h as isize;
    for x in 0..w {
        let mut acc = [0.0f32; 4];
        for k in -r..=r {
            let sy = k.clamp(0, hi - 1) as usize;
            let p = src[sy * w + x];
            acc[0] += p[0];
            acc[1] += p[1];
            acc[2] += p[2];
            acc[3] += p[3];
        }
        for y in 0..h {
            dst[y * w + x] = [acc[0] * inv, acc[1] * inv, acc[2] * inv, acc[3] * inv];
            let out_y = (y as isize - r).clamp(0, hi - 1) as usize;
            let in_y = (y as isize + r + 1).clamp(0, hi - 1) as usize;
            let po = src[out_y * w + x];
            let pi = src[in_y * w + x];
            acc[0] += pi[0] - po[0];
            acc[1] += pi[1] - po[1];
            acc[2] += pi[2] - po[2];
            acc[3] += pi[3] - po[3];
        }
    }
}

/// Horizontal 1D O(1) sliding-window box blur pass on a single-channel f32 buffer `(w x h)`.
fn box_blur_h_f32(src: &[f32], dst: &mut [f32], w: usize, h: usize, radius: usize) {
    if radius == 0 || w == 0 || h == 0 {
        dst.copy_from_slice(src);
        return;
    }
    let inv = 1.0 / (2 * radius + 1) as f32;
    let r = radius as isize;
    let wi = w as isize;
    for y in 0..h {
        let row = y * w;
        let mut acc = 0.0f32;
        for k in -r..=r {
            let sx = k.clamp(0, wi - 1) as usize;
            acc += src[row + sx];
        }
        for x in 0..w {
            dst[row + x] = acc * inv;
            let out_x = (x as isize - r).clamp(0, wi - 1) as usize;
            let in_x = (x as isize + r + 1).clamp(0, wi - 1) as usize;
            acc += src[row + in_x] - src[row + out_x];
        }
    }
}

/// Vertical 1D O(1) sliding-window box blur pass on a single-channel f32 buffer `(w x h)`.
fn box_blur_v_f32(src: &[f32], dst: &mut [f32], w: usize, h: usize, radius: usize) {
    if radius == 0 || w == 0 || h == 0 {
        dst.copy_from_slice(src);
        return;
    }
    let inv = 1.0 / (2 * radius + 1) as f32;
    let r = radius as isize;
    let hi = h as isize;
    for x in 0..w {
        let mut acc = 0.0f32;
        for k in -r..=r {
            let sy = k.clamp(0, hi - 1) as usize;
            acc += src[sy * w + x];
        }
        for y in 0..h {
            dst[y * w + x] = acc * inv;
            let out_y = (y as isize - r).clamp(0, hi - 1) as usize;
            let in_y = (y as isize + r + 1).clamp(0, hi - 1) as usize;
            acc += src[in_y * w + x] - src[out_y * w + x];
        }
    }
}

/// Separable multi-iteration O(1)-per-pixel Box Blur on RGBA8 and Gray8 masks.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BoxBlurFilter {
    pub radius_x: f32,
    pub radius_y: f32,
    pub iterations: u8,
}

impl Default for BoxBlurFilter {
    fn default() -> Self {
        Self {
            radius_x: 3.0,
            radius_y: 3.0,
            iterations: 1,
        }
    }
}

impl BoxBlurFilter {
    fn clamped_params(&self) -> (usize, usize, usize) {
        let rx = sanitize_f32(self.radius_x, 0.0, 100.0, 0.0).round() as usize;
        let ry = sanitize_f32(self.radius_y, 0.0, 100.0, 0.0).round() as usize;
        let iters = self.iterations.clamp(1, 5) as usize;
        (rx, ry, iters)
    }
}

impl PixelFilter for BoxBlurFilter {
    fn apply_rgba(&self, src: &[u8], dst: &mut [u8], width: u32, height: u32, roi: PixelRect) {
        let Some(roi) = validate_rgba_roi(src, dst, width, height, roi) else {
            return;
        };
        let (rx, ry, iters) = self.clamped_params();
        if rx == 0 && ry == 0 {
            copy_rgba_roi(src, dst, width, roi);
            return;
        }
        let halo_x = (rx * iters) as i32;
        let halo_y = (ry * iters) as i32;
        let Some(ext) = PixelRect::from_clamped(
            roi.x0 as i32 - halo_x,
            roi.y0 as i32 - halo_y,
            roi.x1 as i32 + halo_x,
            roi.y1 as i32 + halo_y,
            width,
            height,
        ) else {
            return;
        };

        let ew = ext.width() as usize;
        let eh = ext.height() as usize;
        let full_w = width as usize;
        let mut buf_a = load_premul_rgba_rect(src, full_w, ext);
        let mut buf_b = vec![[0.0f32; 4]; ew * eh];

        for _ in 0..iters {
            box_blur_h_f32x4(&buf_a, &mut buf_b, ew, eh, rx);
            box_blur_v_f32x4(&buf_b, &mut buf_a, ew, eh, ry);
        }

        for y in roi.y0..roi.y1 {
            let ly = (y - ext.y0) as usize;
            for x in roi.x0..roi.x1 {
                let lx = (x - ext.x0) as usize;
                let off = ((y as usize) * full_w + (x as usize)) * 4;
                unpremul_to_rgba(buf_a[ly * ew + lx], &mut dst[off..off + 4]);
            }
        }
    }

    fn apply_mask(&self, src: &[u8], dst: &mut [u8], width: u32, height: u32, roi: PixelRect) {
        let Some(roi) = validate_mask_roi(src, dst, width, height, roi) else {
            return;
        };
        let (rx, ry, iters) = self.clamped_params();
        if rx == 0 && ry == 0 {
            copy_mask_roi(src, dst, width, roi);
            return;
        }
        let halo_x = (rx * iters) as i32;
        let halo_y = (ry * iters) as i32;
        let Some(ext) = PixelRect::from_clamped(
            roi.x0 as i32 - halo_x,
            roi.y0 as i32 - halo_y,
            roi.x1 as i32 + halo_x,
            roi.y1 as i32 + halo_y,
            width,
            height,
        ) else {
            return;
        };

        let ew = ext.width() as usize;
        let eh = ext.height() as usize;
        let full_w = width as usize;
        let mut buf_a = load_mask_rect(src, full_w, ext);
        let mut buf_b = vec![0.0f32; ew * eh];

        for _ in 0..iters {
            box_blur_h_f32(&buf_a, &mut buf_b, ew, eh, rx);
            box_blur_v_f32(&buf_b, &mut buf_a, ew, eh, ry);
        }

        for y in roi.y0..roi.y1 {
            let ly = (y - ext.y0) as usize;
            for x in roi.x0..roi.x1 {
                let lx = (x - ext.x0) as usize;
                let off = (y as usize) * full_w + (x as usize);
                dst[off] = buf_a[ly * ew + lx].round().clamp(0.0, 255.0) as u8;
            }
        }
    }

    fn supports_mask(&self) -> bool {
        true
    }
}

/// Directional linear Motion Blur sampling along `[-d/2, +d/2]` with bilinear interpolation.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MotionBlurFilter {
    pub angle_deg: f32,
    pub distance: f32,
}

impl Default for MotionBlurFilter {
    fn default() -> Self {
        Self {
            angle_deg: 0.0,
            distance: 12.0,
        }
    }
}

impl MotionBlurFilter {
    fn sample_offsets(&self) -> (f32, Vec<(f32, f32)>) {
        let dist = sanitize_f32(self.distance, 0.0, 200.0, 0.0);
        if dist <= 1e-4 {
            return (0.0, Vec::new());
        }
        let rad = sanitize_f32(self.angle_deg, -360_000.0, 360_000.0, 0.0).to_radians();
        let (sin_a, cos_a) = rad.sin_cos();
        let steps = (dist.ceil() as usize).max(1);
        let mut offsets = Vec::with_capacity(steps + 1);
        for i in 0..=steps {
            let t = (i as f32 / steps as f32) - 0.5;
            let s = t * dist;
            offsets.push((s * cos_a, s * sin_a));
        }
        (dist, offsets)
    }
}

#[inline]
fn bilinear_weights(
    sx: f32,
    sy: f32,
    ext: PixelRect,
    ew: usize,
    eh: usize,
) -> (usize, usize, usize, usize, [f32; 4]) {
    let lx = (sx - ext.x0 as f32).clamp(0.0, (ew - 1) as f32);
    let ly = (sy - ext.y0 as f32).clamp(0.0, (eh - 1) as f32);
    let x0 = (lx.floor() as usize).min(ew - 1);
    let y0 = (ly.floor() as usize).min(eh - 1);
    let x1 = (x0 + 1).min(ew - 1);
    let y1 = (y0 + 1).min(eh - 1);
    let fx = lx - x0 as f32;
    let fy = ly - y0 as f32;
    let weights = [
        (1.0 - fx) * (1.0 - fy),
        fx * (1.0 - fy),
        (1.0 - fx) * fy,
        fx * fy,
    ];
    (x0, x1, y0, y1, weights)
}

impl PixelFilter for MotionBlurFilter {
    fn apply_rgba(&self, src: &[u8], dst: &mut [u8], width: u32, height: u32, roi: PixelRect) {
        let Some(roi) = validate_rgba_roi(src, dst, width, height, roi) else {
            return;
        };
        let (dist, offsets) = self.sample_offsets();
        if offsets.is_empty() {
            copy_rgba_roi(src, dst, width, roi);
            return;
        }
        let pad = (dist * 0.5).ceil() as i32 + 1;
        let Some(ext) = PixelRect::from_clamped(
            roi.x0 as i32 - pad,
            roi.y0 as i32 - pad,
            roi.x1 as i32 + pad,
            roi.y1 as i32 + pad,
            width,
            height,
        ) else {
            return;
        };

        let ew = ext.width() as usize;
        let eh = ext.height() as usize;
        let full_w = width as usize;
        let premul = load_premul_rgba_rect(src, full_w, ext);
        let inv_n = 1.0 / (offsets.len() as f32);
        let row_bytes = full_w * 4;
        let dst_slice = &mut dst[roi.y0 as usize * row_bytes..roi.y1 as usize * row_bytes];
        let process_row = |rel_y: usize, row_dst: &mut [u8]| {
            let y = roi.y0 + rel_y as u32;
            let yf = y as f32;
            for x in roi.x0..roi.x1 {
                let xf = x as f32;
                let mut acc = [0.0f32; 4];
                for &(ox, oy) in &offsets {
                    let (x0, x1, y0, y1, w) = bilinear_weights(xf + ox, yf + oy, ext, ew, eh);
                    let p00 = premul[y0 * ew + x0];
                    let p10 = premul[y0 * ew + x1];
                    let p01 = premul[y1 * ew + x0];
                    let p11 = premul[y1 * ew + x1];
                    for c in 0..4 {
                        acc[c] += p00[c] * w[0] + p10[c] * w[1] + p01[c] * w[2] + p11[c] * w[3];
                    }
                }
                let avg = [
                    acc[0] * inv_n,
                    acc[1] * inv_n,
                    acc[2] * inv_n,
                    acc[3] * inv_n,
                ];
                let off = (x as usize) * 4;
                unpremul_to_rgba(avg, &mut row_dst[off..off + 4]);
            }
        };
        if (roi.width() as usize * roi.height() as usize) >= 16_384 {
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

    fn apply_mask(&self, src: &[u8], dst: &mut [u8], width: u32, height: u32, roi: PixelRect) {
        let Some(roi) = validate_mask_roi(src, dst, width, height, roi) else {
            return;
        };
        let (dist, offsets) = self.sample_offsets();
        if offsets.is_empty() {
            copy_mask_roi(src, dst, width, roi);
            return;
        }
        let pad = (dist * 0.5).ceil() as i32 + 1;
        let Some(ext) = PixelRect::from_clamped(
            roi.x0 as i32 - pad,
            roi.y0 as i32 - pad,
            roi.x1 as i32 + pad,
            roi.y1 as i32 + pad,
            width,
            height,
        ) else {
            return;
        };

        let ew = ext.width() as usize;
        let eh = ext.height() as usize;
        let full_w = width as usize;
        let mask = load_mask_rect(src, full_w, ext);
        let inv_n = 1.0 / (offsets.len() as f32);

        for y in roi.y0..roi.y1 {
            let yf = y as f32;
            for x in roi.x0..roi.x1 {
                let xf = x as f32;
                let mut acc = 0.0f32;
                for &(ox, oy) in &offsets {
                    let (x0, x1, y0, y1, w) = bilinear_weights(xf + ox, yf + oy, ext, ew, eh);
                    acc += mask[y0 * ew + x0] * w[0]
                        + mask[y0 * ew + x1] * w[1]
                        + mask[y1 * ew + x0] * w[2]
                        + mask[y1 * ew + x1] * w[3];
                }
                let off = (y as usize) * full_w + (x as usize);
                dst[off] = (acc * inv_n).round().clamp(0.0, 255.0) as u8;
            }
        }
    }

    fn supports_mask(&self) -> bool {
        true
    }
}

/// Edge-preserving Surface Blur (range-weighted bilateral neighborhood filter).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SurfaceBlurFilter {
    pub radius: u32,
    pub threshold: u8,
}

impl Default for SurfaceBlurFilter {
    fn default() -> Self {
        Self {
            radius: 4,
            threshold: 20,
        }
    }
}

impl PixelFilter for SurfaceBlurFilter {
    fn apply_rgba(&self, src: &[u8], dst: &mut [u8], width: u32, height: u32, roi: PixelRect) {
        let Some(roi) = validate_rgba_roi(src, dst, width, height, roi) else {
            return;
        };
        let r = self.radius.min(25) as i32;
        if r == 0 {
            copy_rgba_roi(src, dst, width, roi);
            return;
        }
        let inv_thresh = 1.0 / (self.threshold.max(1) as f32);
        let w = width as usize;
        let max_x = width as i32 - 1;
        let max_y = height as i32 - 1;

        let row_bytes = w * 4;
        let dst_slice = &mut dst[roi.y0 as usize * row_bytes..roi.y1 as usize * row_bytes];
        let process_row = |rel_y: usize, row_dst: &mut [u8]| {
            let y = roi.y0 + rel_y as u32;
            let yi = y as i32;
            let ny_start = (yi - r).max(0);
            let ny_end = (yi + r).min(max_y);
            for x in roi.x0..roi.x1 {
                let c_off = ((y as usize) * w + (x as usize)) * 4;
                let dst_off = (x as usize) * 4;
                if src[c_off + 3] == 0 {
                    row_dst[dst_off..dst_off + 4].copy_from_slice(&src[c_off..c_off + 4]);
                    continue;
                }
                let center = [
                    src[c_off] as f32,
                    src[c_off + 1] as f32,
                    src[c_off + 2] as f32,
                ];
                let xi = x as i32;
                let nx_start = (xi - r).max(0);
                let nx_end = (xi + r).min(max_x);
                let mut sum = [0.0f32; 3];
                let mut w_sum = [0.0f32; 3];

                for ny in ny_start..=ny_end {
                    let row = (ny as usize) * w;
                    for nx in nx_start..=nx_end {
                        let n_off = (row + (nx as usize)) * 4;
                        let na = src[n_off + 3];
                        if na == 0 {
                            continue;
                        }
                        let alpha_w = na as f32 / 255.0;
                        for c in 0..3 {
                            let nv = src[n_off + c] as f32;
                            let weight =
                                (1.0 - (nv - center[c]).abs() * inv_thresh).max(0.0) * alpha_w;
                            sum[c] += nv * weight;
                            w_sum[c] += weight;
                        }
                    }
                }

                for c in 0..3 {
                    row_dst[dst_off + c] = if w_sum[c] > 0.0 {
                        (sum[c] / w_sum[c]).round().clamp(0.0, 255.0) as u8
                    } else {
                        src[c_off + c]
                    };
                }
                row_dst[dst_off + 3] = src[c_off + 3];
            }
        };
        if (roi.width() as usize * roi.height() as usize) >= 4_096 {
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

    fn apply_mask(&self, src: &[u8], dst: &mut [u8], width: u32, height: u32, roi: PixelRect) {
        let Some(roi) = validate_mask_roi(src, dst, width, height, roi) else {
            return;
        };
        let r = self.radius.min(25) as i32;
        if r == 0 {
            copy_mask_roi(src, dst, width, roi);
            return;
        }
        let inv_thresh = 1.0 / (self.threshold.max(1) as f32);
        let w = width as usize;
        let max_x = width as i32 - 1;
        let max_y = height as i32 - 1;

        for y in roi.y0..roi.y1 {
            let yi = y as i32;
            let ny_start = (yi - r).max(0);
            let ny_end = (yi + r).min(max_y);
            for x in roi.x0..roi.x1 {
                let c_off = (y as usize) * w + (x as usize);
                let center = src[c_off] as f32;
                let xi = x as i32;
                let nx_start = (xi - r).max(0);
                let nx_end = (xi + r).min(max_x);
                let mut sum = 0.0f32;
                let mut w_sum = 0.0f32;

                for ny in ny_start..=ny_end {
                    let row = (ny as usize) * w;
                    for nx in nx_start..=nx_end {
                        let nv = src[row + (nx as usize)] as f32;
                        let weight = (1.0 - (nv - center).abs() * inv_thresh).max(0.0);
                        sum += nv * weight;
                        w_sum += weight;
                    }
                }

                dst[c_off] = if w_sum > 0.0 {
                    (sum / w_sum).round().clamp(0.0, 255.0) as u8
                } else {
                    src[c_off]
                };
            }
        }
    }

    fn supports_mask(&self) -> bool {
        true
    }
}

/// Unsharp Mask sharpening filter built on `GaussianBlurFilter`, supporting RGBA8 and Gray8 masks.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct UnsharpMaskFilter {
    pub amount: f32,
    pub radius: f32,
    pub threshold: u8,
}

impl Default for UnsharpMaskFilter {
    fn default() -> Self {
        Self {
            amount: 1.2,
            radius: 1.5,
            threshold: 0,
        }
    }
}

impl PixelFilter for UnsharpMaskFilter {
    fn apply_rgba(&self, src: &[u8], dst: &mut [u8], width: u32, height: u32, roi: PixelRect) {
        let Some(roi) = validate_rgba_roi(src, dst, width, height, roi) else {
            return;
        };
        let amount = sanitize_f32(self.amount, 0.0, 5.0, 0.0);
        if amount <= 0.0 {
            copy_rgba_roi(src, dst, width, roi);
            return;
        }
        let radius = sanitize_f32(self.radius, 0.1, 50.0, 0.1);
        let blur = GaussianBlurFilter {
            radius_x: radius,
            radius_y: radius,
        };
        blur.apply_rgba(src, dst, width, height, roi);

        let w = width as usize;
        let thresh = self.threshold as f32;
        for y in roi.y0..roi.y1 {
            for x in roi.x0..roi.x1 {
                let off = ((y as usize) * w + (x as usize)) * 4;
                for c in 0..3 {
                    let orig = src[off + c] as f32;
                    let blurred = dst[off + c] as f32;
                    let diff = orig - blurred;
                    dst[off + c] = if diff.abs() >= thresh {
                        (orig + amount * diff).round().clamp(0.0, 255.0) as u8
                    } else {
                        src[off + c]
                    };
                }
                dst[off + 3] = src[off + 3];
            }
        }
    }

    fn apply_mask(&self, src: &[u8], dst: &mut [u8], width: u32, height: u32, roi: PixelRect) {
        let Some(roi) = validate_mask_roi(src, dst, width, height, roi) else {
            return;
        };
        let amount = sanitize_f32(self.amount, 0.0, 5.0, 0.0);
        if amount <= 0.0 {
            copy_mask_roi(src, dst, width, roi);
            return;
        }
        let radius = sanitize_f32(self.radius, 0.1, 50.0, 0.1);
        let blur = GaussianBlurFilter {
            radius_x: radius,
            radius_y: radius,
        };
        blur.apply_mask(src, dst, width, height, roi);

        let w = width as usize;
        let thresh = self.threshold as f32;
        for y in roi.y0..roi.y1 {
            for x in roi.x0..roi.x1 {
                let off = (y as usize) * w + (x as usize);
                let orig = src[off] as f32;
                let blurred = dst[off] as f32;
                let diff = orig - blurred;
                dst[off] = if diff.abs() >= thresh {
                    (orig + amount * diff).round().clamp(0.0, 255.0) as u8
                } else {
                    src[off]
                };
            }
        }
    }

    fn supports_mask(&self) -> bool {
        true
    }
}

/// High-Pass detail extraction filter centered around mid-gray (`128.0 + orig - blur`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HighPassFilter {
    pub radius: f32,
}

impl Default for HighPassFilter {
    fn default() -> Self {
        Self { radius: 3.0 }
    }
}

impl PixelFilter for HighPassFilter {
    fn apply_rgba(&self, src: &[u8], dst: &mut [u8], width: u32, height: u32, roi: PixelRect) {
        let Some(roi) = validate_rgba_roi(src, dst, width, height, roi) else {
            return;
        };
        let radius = sanitize_f32(self.radius, 0.1, 100.0, 0.1);
        let blur = GaussianBlurFilter {
            radius_x: radius,
            radius_y: radius,
        };
        blur.apply_rgba(src, dst, width, height, roi);

        let w = width as usize;
        for y in roi.y0..roi.y1 {
            for x in roi.x0..roi.x1 {
                let off = ((y as usize) * w + (x as usize)) * 4;
                for c in 0..3 {
                    let orig = src[off + c] as f32;
                    let blurred = dst[off + c] as f32;
                    dst[off + c] = (128.0 + (orig - blurred)).round().clamp(0.0, 255.0) as u8;
                }
                dst[off + 3] = src[off + 3];
            }
        }
    }

    fn apply_mask(&self, src: &[u8], dst: &mut [u8], width: u32, height: u32, roi: PixelRect) {
        let Some(roi) = validate_mask_roi(src, dst, width, height, roi) else {
            return;
        };
        let radius = sanitize_f32(self.radius, 0.1, 100.0, 0.1);
        let blur = GaussianBlurFilter {
            radius_x: radius,
            radius_y: radius,
        };
        blur.apply_mask(src, dst, width, height, roi);

        let w = width as usize;
        for y in roi.y0..roi.y1 {
            for x in roi.x0..roi.x1 {
                let off = (y as usize) * w + (x as usize);
                let orig = src[off] as f32;
                let blurred = dst[off] as f32;
                dst[off] = (128.0 + (orig - blurred)).round().clamp(0.0, 255.0) as u8;
            }
        }
    }

    fn supports_mask(&self) -> bool {
        true
    }
}

#[inline]
fn splitmix64(mut x: u64) -> u64 {
    x = x.wrapping_add(0x9e37_79b9_7f4a_7c15);
    x = (x ^ (x >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    x ^ (x >> 31)
}

#[inline]
fn hash_uniform_01(x: u32, y: u32, seed: u32, channel: u32, sample: u32) -> f32 {
    let mut h = splitmix64(seed as u64);
    h = splitmix64(h ^ (((x as u64) << 32) | (y as u64)));
    h = splitmix64(h ^ (((channel as u64) << 32) | (sample as u64)));
    ((h >> 40) as f32) * (1.0 / 16_777_216.0)
}

#[inline]
fn gaussian_like_noise(x: u32, y: u32, seed: u32, channel: u32, scale: f32) -> f32 {
    let u0 = hash_uniform_01(x, y, seed, channel, 0);
    let u1 = hash_uniform_01(x, y, seed, channel, 1);
    let u2 = hash_uniform_01(x, y, seed, channel, 2);
    (u0 + u1 + u2 - 1.5) * scale
}

/// Deterministic per-pixel Gaussian-like noise generator over RGBA8 pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AddNoiseFilter {
    pub amount: f32,
    pub monochromatic: bool,
    pub seed: u32,
}

impl Default for AddNoiseFilter {
    fn default() -> Self {
        Self {
            amount: 15.0,
            monochromatic: false,
            seed: 1337,
        }
    }
}

impl PixelFilter for AddNoiseFilter {
    fn apply_rgba(&self, src: &[u8], dst: &mut [u8], width: u32, height: u32, roi: PixelRect) {
        let Some(roi) = validate_rgba_roi(src, dst, width, height, roi) else {
            return;
        };
        let amount = sanitize_f32(self.amount, 0.0, 100.0, 0.0);
        if amount <= 0.0 {
            copy_rgba_roi(src, dst, width, roi);
            return;
        }
        let scale = amount * 2.55;
        let w = width as usize;

        for y in roi.y0..roi.y1 {
            for x in roi.x0..roi.x1 {
                let off = ((y as usize) * w + (x as usize)) * 4;
                let a = src[off + 3];
                if a == 0 {
                    dst[off..off + 4].copy_from_slice(&src[off..off + 4]);
                    continue;
                }
                if self.monochromatic {
                    let delta = gaussian_like_noise(x, y, self.seed, 0, scale);
                    for c in 0..3 {
                        dst[off + c] =
                            (src[off + c] as f32 + delta).round().clamp(0.0, 255.0) as u8;
                    }
                } else {
                    for c in 0..3 {
                        let delta = gaussian_like_noise(x, y, self.seed, c as u32, scale);
                        dst[off + c] =
                            (src[off + c] as f32 + delta).round().clamp(0.0, 255.0) as u8;
                    }
                }
                dst[off + 3] = a;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_solid_rgba(width: u32, height: u32, rgba: [u8; 4]) -> Vec<u8> {
        let mut buf = Vec::with_capacity((width * height * 4) as usize);
        for _ in 0..(width * height) {
            buf.extend_from_slice(&rgba);
        }
        buf
    }

    fn full_roi(width: u32, height: u32) -> PixelRect {
        PixelRect {
            x0: 0,
            y0: 0,
            x1: width,
            y1: height,
        }
    }

    #[test]
    fn box_blur_averages_neighborhood_preserves_roi_and_identity() {
        let (w, h) = (9u32, 9u32);
        let mut src = make_solid_rgba(w, h, [0, 0, 0, 255]);
        let center_off = ((4 * w + 4) * 4) as usize;
        src[center_off..center_off + 4].copy_from_slice(&[255, 255, 255, 255]);

        // Identity when radius = 0
        let id_filter = BoxBlurFilter {
            radius_x: 0.0,
            radius_y: 0.0,
            iterations: 3,
        };
        let mut id_dst = vec![99u8; src.len()];
        id_filter.apply_rgba(&src, &mut id_dst, w, h, full_roi(w, h));
        assert_eq!(id_dst, src);

        // Expected averaging over 3x3 box (radius=1) and ROI isolation
        let blur = BoxBlurFilter {
            radius_x: 1.0,
            radius_y: 1.0,
            iterations: 1,
        };
        assert!(blur.supports_mask());
        let sentinel = [17u8, 34, 51, 255];
        let mut dst = make_solid_rgba(w, h, sentinel);
        let roi = PixelRect {
            x0: 3,
            y0: 3,
            x1: 6,
            y1: 6,
        };
        blur.apply_rgba(&src, &mut dst, w, h, roi);

        // 255 / 9 = 28.33 -> 28
        for y in 3..6 {
            for x in 3..6 {
                let off = ((y * w + x) * 4) as usize;
                assert_eq!(&dst[off..off + 4], &[28, 28, 28, 255]);
            }
        }
        // Outside ROI untouched
        let out_off = 0usize;
        assert_eq!(&dst[out_off..out_off + 4], &sentinel);

        // ROI edge padding test: solid white inside and outside ROI should not darken ROI border
        let white = make_solid_rgba(w, h, [200, 150, 100, 255]);
        let mut white_dst = vec![0u8; white.len()];
        let multi = BoxBlurFilter {
            radius_x: 2.0,
            radius_y: 2.0,
            iterations: 2,
        };
        multi.apply_rgba(&white, &mut white_dst, w, h, roi);
        for y in 3..6 {
            for x in 3..6 {
                let off = ((y * w + x) * 4) as usize;
                assert_eq!(&white_dst[off..off + 4], &[200, 150, 100, 255]);
            }
        }
    }

    #[test]
    fn motion_blur_directional_smear_identity_and_roi() {
        let (w, h) = (11u32, 11u32);
        let mut src = make_solid_rgba(w, h, [0, 0, 0, 255]);
        // Vertical white line at x = 5
        for y in 0..h {
            let off = ((y * w + 5) * 4) as usize;
            src[off..off + 4].copy_from_slice(&[255, 255, 255, 255]);
        }

        // Identity when distance = 0
        let id = MotionBlurFilter {
            angle_deg: 45.0,
            distance: 0.0,
        };
        let mut id_dst = vec![0u8; src.len()];
        id.apply_rgba(&src, &mut id_dst, w, h, full_roi(w, h));
        assert_eq!(id_dst, src);

        // Horizontal motion blur smears x=5 horizontally, leaves vertical-line-free rows dark
        let horiz = MotionBlurFilter {
            angle_deg: 0.0,
            distance: 4.0,
        };
        assert!(horiz.supports_mask());
        let sentinel = [42u8, 42, 42, 255];
        let mut dst = make_solid_rgba(w, h, sentinel);
        let roi = PixelRect {
            x0: 2,
            y0: 2,
            x1: 9,
            y1: 9,
        };
        horiz.apply_rgba(&src, &mut dst, w, h, roi);

        let center = ((5 * w + 5) * 4) as usize;
        let side = ((5 * w + 4) * 4) as usize;
        // 5 samples [-2, -1, 0, 1, 2]: one hits x=5 => 255/5 = 51
        assert_eq!(dst[center], 51);
        assert_eq!(dst[side], 51);
        assert_eq!(dst[center + 3], 255);

        // Outside ROI untouched
        let out_off = ((w + 5) * 4) as usize;
        assert_eq!(&dst[out_off..out_off + 4], &sentinel);
    }

    #[test]
    fn surface_blur_preserves_edges_smooths_flat_and_isolates_roi() {
        let (w, h) = (10u32, 10u32);
        let mut src = make_solid_rgba(w, h, [20, 20, 20, 255]);
        // Sharp step edge at x >= 5 with high contrast (220 vs 20)
        for y in 0..h {
            for x in 5..w {
                let off = ((y * w + x) * 4) as usize;
                src[off..off + 4].copy_from_slice(&[220, 220, 220, 255]);
            }
        }
        // Small speckle inside left region within threshold
        let sp_off = ((4 * w + 3) * 4) as usize;
        src[sp_off..sp_off + 4].copy_from_slice(&[30, 30, 30, 255]);

        // Identity when radius = 0
        let id = SurfaceBlurFilter {
            radius: 0,
            threshold: 20,
        };
        let mut id_dst = vec![0u8; src.len()];
        id.apply_rgba(&src, &mut id_dst, w, h, full_roi(w, h));
        assert_eq!(id_dst, src);

        let filter = SurfaceBlurFilter {
            radius: 2,
            threshold: 25,
        };
        assert!(filter.supports_mask());
        let sentinel = [99u8, 88, 77, 255];
        let mut dst = make_solid_rgba(w, h, sentinel);
        let roi = PixelRect {
            x0: 2,
            y0: 2,
            x1: 8,
            y1: 8,
        };
        filter.apply_rgba(&src, &mut dst, w, h, roi);

        // Edge at x=4 and x=5 remains crisp (diff=200 > threshold=25)
        let left_edge = ((2 * w + 4) * 4) as usize;
        let right_edge = ((2 * w + 5) * 4) as usize;
        assert_eq!(dst[left_edge], 20);
        assert_eq!(dst[right_edge], 220);
        // Small speckle (30 vs 20, diff=10 < 25) gets pulled down toward 20
        assert!(dst[sp_off] < 30 && dst[sp_off] >= 20);
        // Outside ROI untouched
        let out_off = 0usize;
        assert_eq!(&dst[out_off..out_off + 4], &sentinel);
    }

    #[test]
    fn unsharp_mask_boosts_edges_identity_on_zero_amount_and_isolates_roi() {
        let (w, h) = (9u32, 9u32);
        let mut src = make_solid_rgba(w, h, [100, 100, 100, 200]);
        let c_off = ((4 * w + 4) * 4) as usize;
        src[c_off..c_off + 4].copy_from_slice(&[160, 160, 160, 200]);

        // Identity when amount = 0
        let id = UnsharpMaskFilter {
            amount: 0.0,
            radius: 2.0,
            threshold: 0,
        };
        let mut id_dst = vec![0u8; src.len()];
        id.apply_rgba(&src, &mut id_dst, w, h, full_roi(w, h));
        assert_eq!(id_dst, src);

        let sharp = UnsharpMaskFilter {
            amount: 1.5,
            radius: 1.5,
            threshold: 0,
        };
        assert!(sharp.supports_mask());
        let sentinel = [12u8, 34, 56, 255];
        let mut dst = make_solid_rgba(w, h, sentinel);
        let roi = PixelRect {
            x0: 2,
            y0: 2,
            x1: 7,
            y1: 7,
        };
        sharp.apply_rgba(&src, &mut dst, w, h, roi);

        // Bright center pixel should be sharpened above 160 while preserving alpha=200
        assert!(dst[c_off] > 160);
        assert_eq!(dst[c_off + 3], 200);
        // Outside ROI untouched
        let out_off = 0usize;
        assert_eq!(&dst[out_off..out_off + 4], &sentinel);
    }

    #[test]
    fn high_pass_outputs_mid_gray_on_flat_and_zero_radius_and_isolates_roi() {
        let (w, h) = (9u32, 9u32);
        let mut src = make_solid_rgba(w, h, [100, 120, 140, 180]);
        let c_off = ((4 * w + 4) * 4) as usize;
        src[c_off..c_off + 4].copy_from_slice(&[200, 200, 200, 180]);

        // Radius 0 (clamped to 0.1) yields zero blur difference => neutral 128 across ROI
        let zero_r = HighPassFilter { radius: 0.0 };
        let mut zero_dst = vec![0u8; src.len()];
        zero_r.apply_rgba(&src, &mut zero_dst, w, h, full_roi(w, h));
        assert_eq!(zero_dst[c_off], 128);
        assert_eq!(zero_dst[c_off + 3], 180);

        let hp = HighPassFilter { radius: 2.0 };
        assert!(hp.supports_mask());
        let sentinel = [5u8, 6, 7, 255];
        let mut dst = make_solid_rgba(w, h, sentinel);
        let roi = PixelRect {
            x0: 2,
            y0: 2,
            x1: 7,
            y1: 7,
        };
        hp.apply_rgba(&src, &mut dst, w, h, roi);

        // Bright spike is > 128, flat corner inside ROI is ~128, alpha preserved
        assert!(dst[c_off] > 150);
        assert_eq!(dst[c_off + 3], 180);
        let flat_in_roi = ((2 * w + 2) * 4) as usize;
        assert!((dst[flat_in_roi] as i32 - 128).abs() <= 4);
        // Outside ROI untouched
        let out_off = 0usize;
        assert_eq!(&dst[out_off..out_off + 4], &sentinel);
    }

    #[test]
    fn add_noise_is_deterministic_skips_transparent_and_respects_identity_and_roi() {
        let (w, h) = (8u32, 8u32);
        let mut src = make_solid_rgba(w, h, [128, 128, 128, 255]);
        // Make pixel (3, 3) transparent with non-zero RGB to verify it is skipped cleanly
        let trans_off = ((3 * w + 3) * 4) as usize;
        src[trans_off..trans_off + 4].copy_from_slice(&[50, 60, 70, 0]);

        // Identity when amount = 0
        let id = AddNoiseFilter {
            amount: 0.0,
            monochromatic: false,
            seed: 42,
        };
        let mut id_dst = vec![0u8; src.len()];
        id.apply_rgba(&src, &mut id_dst, w, h, full_roi(w, h));
        assert_eq!(id_dst, src);

        // Monochromatic noise modifies RGB identically per pixel, skips a==0, isolates ROI
        let mono = AddNoiseFilter {
            amount: 25.0,
            monochromatic: true,
            seed: 1337,
        };
        assert!(!mono.supports_mask());
        let sentinel = [11u8, 22, 33, 255];
        let mut dst_a = make_solid_rgba(w, h, sentinel);
        let mut dst_b = make_solid_rgba(w, h, sentinel);
        let roi = PixelRect {
            x0: 2,
            y0: 2,
            x1: 6,
            y1: 6,
        };
        mono.apply_rgba(&src, &mut dst_a, w, h, roi);
        mono.apply_rgba(&src, &mut dst_b, w, h, roi);
        assert_eq!(dst_a, dst_b);

        // Transparent pixel untouched
        assert_eq!(&dst_a[trans_off..trans_off + 4], &[50, 60, 70, 0]);
        // Outside ROI untouched
        let out_off = 0usize;
        assert_eq!(&dst_a[out_off..out_off + 4], &sentinel);

        let mut any_changed = false;
        for y in 2..6 {
            for x in 2..6 {
                if x == 3 && y == 3 {
                    continue;
                }
                let off = ((y * w + x) * 4) as usize;
                assert_eq!(dst_a[off], dst_a[off + 1]);
                assert_eq!(dst_a[off + 1], dst_a[off + 2]);
                assert_eq!(dst_a[off + 3], 255);
                if dst_a[off] != 128 {
                    any_changed = true;
                }
            }
        }
        assert!(any_changed);
    }
}
