//! Core `PixelFilter` trait, spatial filters (`GaussianBlurFilter`, `SharpenFilter`),
//! masked RGBA application, and live `FilterPreviewSession`.

use std::collections::HashMap;

use crate::engine::history::{HistoryTransaction, UndoDelta};
use crate::engine::selection::SelectionMask;
use crate::engine::surface::{PixelPatchUndo, PixelRect, extract_rgba_patch};
use rayon::prelude::*;

/// Pure pixel-level filter interface operating over a `PixelRect` ROI.
pub trait PixelFilter {
    fn apply_rgba(&self, src: &[u8], dst: &mut [u8], width: u32, height: u32, roi: PixelRect);

    fn apply_mask(&self, _src: &[u8], _dst: &mut [u8], _width: u32, _height: u32, _roi: PixelRect) {
    }

    fn supports_mask(&self) -> bool {
        false
    }
}

/// Compute 3 box blur half-radii approximating a Gaussian with standard deviation `sigma`.
fn box_radii_for_gauss(sigma: f32) -> [usize; 3] {
    if sigma <= 0.01 {
        return [0, 0, 0];
    }
    let s = sigma.min(250.0);
    let w_ideal = ((12.0 * s * s / 3.0) + 1.0).sqrt();
    let mut wl = w_ideal.floor() as i32;
    if wl % 2 == 0 {
        wl -= 1;
    }
    wl = wl.max(1);
    let wu = wl + 2;
    let m_ideal =
        (12.0 * s * s - 3.0 * (wl * wl) as f32 - 12.0 * wl as f32 - 9.0) / (-4.0 * wl as f32 - 4.0);
    let mut m = m_ideal.round().clamp(0.0, 3.0) as usize;
    if wl == 1 && m == 3 && s >= 0.4 {
        m = 2;
    }
    let mut radii = [0usize; 3];
    for (i, slot) in radii.iter_mut().enumerate() {
        let w = if i < m { wl } else { wu };
        *slot = ((w - 1) / 2).max(0) as usize;
    }
    radii
}

/// Horizontal 1D box blur pass on a 4-channel f32 buffer `(w x h)`.
fn box_blur_h_f32x4(src: &[[f32; 4]], dst: &mut [[f32; 4]], w: usize, h: usize, radius: usize) {
    if radius == 0 || w == 0 || h == 0 {
        dst.copy_from_slice(src);
        return;
    }
    let inv = 1.0 / (2 * radius + 1) as f32;
    let r = radius as isize;
    let wi = w as isize;
    let blur_row = |src_row: &[[f32; 4]], dst_row: &mut [[f32; 4]]| {
        let mut acc = [0.0f32; 4];
        for k in -r..=r {
            let sx = k.clamp(0, wi - 1) as usize;
            let p = src_row[sx];
            acc[0] += p[0];
            acc[1] += p[1];
            acc[2] += p[2];
            acc[3] += p[3];
        }
        for (x, dst_px) in dst_row.iter_mut().enumerate().take(w) {
            *dst_px = [acc[0] * inv, acc[1] * inv, acc[2] * inv, acc[3] * inv];
            let out_x = (x as isize - r).clamp(0, wi - 1) as usize;
            let in_x = (x as isize + r + 1).clamp(0, wi - 1) as usize;
            let po = src_row[out_x];
            let pi = src_row[in_x];
            acc[0] += pi[0] - po[0];
            acc[1] += pi[1] - po[1];
            acc[2] += pi[2] - po[2];
            acc[3] += pi[3] - po[3];
        }
    };
    if w * h >= 16_384 {
        dst.par_chunks_mut(w)
            .zip(src.par_chunks(w))
            .for_each(|(dst_row, src_row)| blur_row(src_row, dst_row));
    } else {
        dst.chunks_mut(w)
            .zip(src.chunks(w))
            .for_each(|(dst_row, src_row)| blur_row(src_row, dst_row));
    }
}

/// Vertical 1D box blur pass on a 4-channel f32 buffer `(w x h)`.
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

/// Horizontal 1D box blur pass on a single-channel f32 buffer `(w x h)`.
fn box_blur_h_f32(src: &[f32], dst: &mut [f32], w: usize, h: usize, radius: usize) {
    if radius == 0 || w == 0 || h == 0 {
        dst.copy_from_slice(src);
        return;
    }
    let inv = 1.0 / (2 * radius + 1) as f32;
    let r = radius as isize;
    let wi = w as isize;
    let blur_row = |src_row: &[f32], dst_row: &mut [f32]| {
        let mut acc = 0.0f32;
        for k in -r..=r {
            let sx = k.clamp(0, wi - 1) as usize;
            acc += src_row[sx];
        }
        for (x, dst_px) in dst_row.iter_mut().enumerate().take(w) {
            *dst_px = acc * inv;
            let out_x = (x as isize - r).clamp(0, wi - 1) as usize;
            let in_x = (x as isize + r + 1).clamp(0, wi - 1) as usize;
            acc += src_row[in_x] - src_row[out_x];
        }
    };
    if w * h >= 16_384 {
        dst.par_chunks_mut(w)
            .zip(src.par_chunks(w))
            .for_each(|(dst_row, src_row)| blur_row(src_row, dst_row));
    } else {
        dst.chunks_mut(w)
            .zip(src.chunks(w))
            .for_each(|(dst_row, src_row)| blur_row(src_row, dst_row));
    }
}

/// Vertical 1D box blur pass on a single-channel f32 buffer `(w x h)`.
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

/// 3-pass separable box blur approximating a Gaussian blur on RGBA8 and Gray8 masks.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GaussianBlurFilter {
    pub radius_x: f32,
    pub radius_y: f32,
}

impl PixelFilter for GaussianBlurFilter {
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
        let rx = box_radii_for_gauss(self.radius_x.max(0.0));
        let ry = box_radii_for_gauss(self.radius_y.max(0.0));
        let halo_x: usize = rx.iter().sum();
        let halo_y: usize = ry.iter().sum();
        if halo_x == 0 && halo_y == 0 {
            copy_rgba_roi(src, dst, width, roi);
            return;
        }

        let Some(ext) = PixelRect::from_clamped(
            roi.x0 as i32 - halo_x as i32,
            roi.y0 as i32 - halo_y as i32,
            roi.x1 as i32 + halo_x as i32,
            roi.y1 as i32 + halo_y as i32,
            width,
            height,
        ) else {
            return;
        };

        let ew = ext.width() as usize;
        let eh = ext.height() as usize;
        let full_w = width as usize;
        let mut buf_a = vec![[0.0f32; 4]; ew * eh];
        let mut buf_b = vec![[0.0f32; 4]; ew * eh];

        // Load premultiplied RGBA into sub-buffer
        for ly in 0..eh {
            let sy = (ext.y0 as usize) + ly;
            for lx in 0..ew {
                let sx = (ext.x0 as usize) + lx;
                let off = (sy * full_w + sx) * 4;
                let a = src[off + 3] as f32 / 255.0;
                buf_a[ly * ew + lx] = [
                    src[off] as f32 * a,
                    src[off + 1] as f32 * a,
                    src[off + 2] as f32 * a,
                    src[off + 3] as f32,
                ];
            }
        }

        for i in 0..3 {
            box_blur_h_f32x4(&buf_a, &mut buf_b, ew, eh, rx[i]);
            box_blur_v_f32x4(&buf_b, &mut buf_a, ew, eh, ry[i]);
        }

        // Write un-premultiplied RGBA back to dst inside roi
        for y in roi.y0..roi.y1 {
            let ly = (y - ext.y0) as usize;
            for x in roi.x0..roi.x1 {
                let lx = (x - ext.x0) as usize;
                let p = buf_a[ly * ew + lx];
                let off = ((y as usize) * full_w + (x as usize)) * 4;
                let a_u8 = p[3].round().clamp(0.0, 255.0) as u8;
                if a_u8 == 0 {
                    dst[off..off + 4].copy_from_slice(&[0, 0, 0, 0]);
                } else {
                    let inv_a = 255.0 / p[3].max(1e-4);
                    dst[off] = (p[0] * inv_a).round().clamp(0.0, 255.0) as u8;
                    dst[off + 1] = (p[1] * inv_a).round().clamp(0.0, 255.0) as u8;
                    dst[off + 2] = (p[2] * inv_a).round().clamp(0.0, 255.0) as u8;
                    dst[off + 3] = a_u8;
                }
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
        let rx = box_radii_for_gauss(self.radius_x.max(0.0));
        let ry = box_radii_for_gauss(self.radius_y.max(0.0));
        let halo_x: usize = rx.iter().sum();
        let halo_y: usize = ry.iter().sum();
        if halo_x == 0 && halo_y == 0 {
            copy_mask_roi(src, dst, width, roi);
            return;
        }

        let Some(ext) = PixelRect::from_clamped(
            roi.x0 as i32 - halo_x as i32,
            roi.y0 as i32 - halo_y as i32,
            roi.x1 as i32 + halo_x as i32,
            roi.y1 as i32 + halo_y as i32,
            width,
            height,
        ) else {
            return;
        };

        let ew = ext.width() as usize;
        let eh = ext.height() as usize;
        let full_w = width as usize;
        let mut buf_a = vec![0.0f32; ew * eh];
        let mut buf_b = vec![0.0f32; ew * eh];

        for ly in 0..eh {
            let sy = (ext.y0 as usize) + ly;
            for lx in 0..ew {
                let sx = (ext.x0 as usize) + lx;
                buf_a[ly * ew + lx] = src[sy * full_w + sx] as f32;
            }
        }

        for i in 0..3 {
            box_blur_h_f32(&buf_a, &mut buf_b, ew, eh, rx[i]);
            box_blur_v_f32(&buf_b, &mut buf_a, ew, eh, ry[i]);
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

/// Unsharp Mask filter built on `GaussianBlurFilter`, supporting RGBA8 and Gray8 masks.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SharpenFilter {
    pub amount: f32,
    pub radius: f32,
    pub threshold: u8,
}

impl PixelFilter for SharpenFilter {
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
        if self.amount <= 0.0 || self.radius <= 0.01 {
            copy_rgba_roi(src, dst, width, roi);
            return;
        }
        let blur = GaussianBlurFilter {
            radius_x: self.radius,
            radius_y: self.radius,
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
                        (orig + diff * self.amount).round().clamp(0.0, 255.0) as u8
                    } else {
                        src[off + c]
                    };
                }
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
        if self.amount <= 0.0 || self.radius <= 0.01 {
            copy_mask_roi(src, dst, width, roi);
            return;
        }
        let blur = GaussianBlurFilter {
            radius_x: self.radius,
            radius_y: self.radius,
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
                    (orig + diff * self.amount).round().clamp(0.0, 255.0) as u8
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

/// Apply `filter` from `snapshot_rgba` into `dst_rgba` over `roi`, respecting optional
/// `SelectionMask` feathering and `alpha_locked`.
#[allow(clippy::too_many_arguments)]
pub fn apply_filter_to_rgba_with_mask(
    filter: &dyn PixelFilter,
    snapshot_rgba: &[u8],
    dst_rgba: &mut [u8],
    width: u32,
    height: u32,
    roi: PixelRect,
    selection: Option<&SelectionMask>,
    alpha_locked: bool,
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

    filter.apply_rgba(snapshot_rgba, dst_rgba, width, height, roi);

    let has_sel = selection.is_some_and(|s| !s.is_empty());
    if !has_sel && !alpha_locked {
        return;
    }

    let w = width as usize;
    for y in roi.y0..roi.y1 {
        for x in roi.x0..roi.x1 {
            let off = ((y as usize) * w + (x as usize)) * 4;
            let sel_a = if has_sel {
                selection.map_or(1.0, |s| s.alpha_at(x, y))
            } else {
                1.0
            };

            if sel_a <= 1e-4 {
                dst_rgba[off..off + 4].copy_from_slice(&snapshot_rgba[off..off + 4]);
                continue;
            }

            if sel_a < 0.999 {
                let inv = 1.0 - sel_a;
                for c in 0..4 {
                    let s = snapshot_rgba[off + c] as f32;
                    let d = dst_rgba[off + c] as f32;
                    dst_rgba[off + c] = (s * inv + d * sel_a).round().clamp(0.0, 255.0) as u8;
                }
            }

            if alpha_locked {
                dst_rgba[off + 3] = snapshot_rgba[off + 3];
            }
        }
    }
}

/// Live non-destructive preview session for filters & adjustments across one or more layers
/// or the `SelectionMask`.
#[derive(Debug, Clone)]
pub struct FilterPreviewSession {
    doc_id: u64,
    width: u32,
    height: u32,
    roi: PixelRect,
    clip_to_selection: bool,
    layer_snapshots: HashMap<u64, (PixelRect, Vec<u8>, bool)>,
    selection_snapshot: Option<Vec<u8>>,
}

impl FilterPreviewSession {
    /// Start a preview session targeting one or more raster layers (`(layer_id, alpha_locked)`).
    pub fn begin_layers(
        doc_id: u64,
        width: u32,
        height: u32,
        roi: PixelRect,
        clip_to_selection: bool,
        targets: &[(u64, bool)],
        layer_pixels: &HashMap<u64, Vec<u8>>,
    ) -> Self {
        let mut layer_snapshots = HashMap::with_capacity(targets.len());
        for &(layer_id, alpha_locked) in targets {
            if let Some(buf) = layer_pixels.get(&layer_id) {
                layer_snapshots.insert(layer_id, (roi, buf.clone(), alpha_locked));
            }
        }
        Self {
            doc_id,
            width,
            height,
            roi,
            clip_to_selection,
            layer_snapshots,
            selection_snapshot: None,
        }
    }

    /// Start a preview session targeting the `SelectionMask` directly.
    pub fn begin_selection(
        doc_id: u64,
        width: u32,
        height: u32,
        roi: PixelRect,
        selection: &SelectionMask,
    ) -> Self {
        Self {
            doc_id,
            width,
            height,
            roi,
            clip_to_selection: false,
            layer_snapshots: HashMap::new(),
            selection_snapshot: Some(selection.raw_mask().to_vec()),
        }
    }

    pub fn doc_id(&self) -> u64 {
        self.doc_id
    }

    pub fn roi(&self) -> PixelRect {
        self.roi
    }

    pub fn is_targeting_selection(&self) -> bool {
        self.selection_snapshot.is_some()
    }

    /// Restore all captured layers and/or selection mask back to their pre-preview snapshots.
    /// Returns dirty `(layer_id, rect)` pairs for texture upload.
    pub fn restore_all(
        &self,
        layer_pixels: &mut HashMap<u64, Vec<u8>>,
        selection: Option<&mut SelectionMask>,
    ) -> Vec<(u64, PixelRect)> {
        let mut dirty = Vec::with_capacity(self.layer_snapshots.len());
        for (&layer_id, (rect, snap, _)) in &self.layer_snapshots {
            if let Some(live) = layer_pixels.get_mut(&layer_id)
                && live.len() == snap.len()
            {
                copy_rgba_roi(snap, live, self.width, *rect);
                dirty.push((layer_id, *rect));
            }
        }
        if let (Some(snap_mask), Some(sel)) = (&self.selection_snapshot, selection)
            && sel.raw_mask().len() == snap_mask.len()
        {
            sel.raw_mask_mut().copy_from_slice(snap_mask);
            sel.rebuild_cache();
        }
        dirty
    }

    /// Apply `filter` from clean snapshots onto live buffers for real-time preview.
    /// Returns dirty `(layer_id, rect)` pairs for texture upload.
    pub fn apply_preview(
        &self,
        filter: &dyn PixelFilter,
        layer_pixels: &mut HashMap<u64, Vec<u8>>,
        selection: Option<&mut SelectionMask>,
    ) -> Vec<(u64, PixelRect)> {
        if let Some(snap_mask) = &self.selection_snapshot {
            if filter.supports_mask()
                && let Some(sel) = selection
                && sel.raw_mask().len() == snap_mask.len()
            {
                sel.raw_mask_mut().copy_from_slice(snap_mask);
                filter.apply_mask(
                    snap_mask,
                    sel.raw_mask_mut(),
                    self.width,
                    self.height,
                    self.roi,
                );
                sel.rebuild_cache();
            }
            return Vec::new();
        }

        let sel_ref = if self.clip_to_selection {
            selection.as_deref()
        } else {
            None
        };

        let mut dirty = Vec::with_capacity(self.layer_snapshots.len());
        for (&layer_id, (rect, snap, alpha_locked)) in &self.layer_snapshots {
            if let Some(live) = layer_pixels.get_mut(&layer_id)
                && live.len() == snap.len()
            {
                apply_filter_to_rgba_with_mask(
                    filter,
                    snap,
                    live,
                    self.width,
                    self.height,
                    *rect,
                    sel_ref,
                    *alpha_locked,
                );
                dirty.push((layer_id, *rect));
            }
        }
        dirty
    }

    /// Diff the live buffers against the captured snapshots and build an atomic `HistoryTransaction`.
    pub fn commit_transaction(
        &self,
        label: impl Into<String>,
        layer_pixels: &HashMap<u64, Vec<u8>>,
        selection: Option<&SelectionMask>,
    ) -> HistoryTransaction {
        let mut deltas = Vec::new();
        if let Some(before_mask) = &self.selection_snapshot {
            if let Some(sel) = selection
                && before_mask.as_slice() != sel.raw_mask()
            {
                deltas.push(UndoDelta::SelectionPatch {
                    doc_id: self.doc_id,
                    before: Some(before_mask.clone()),
                    after: Some(sel.raw_mask().to_vec()),
                    width: self.width,
                    height: self.height,
                });
            }
        } else {
            let mut ids: Vec<u64> = self.layer_snapshots.keys().copied().collect();
            ids.sort_unstable();
            for layer_id in ids {
                if let (Some((rect, snap, _)), Some(live)) = (
                    self.layer_snapshots.get(&layer_id),
                    layer_pixels.get(&layer_id),
                ) {
                    let before = extract_rgba_patch(snap, self.width, *rect);
                    let after = extract_rgba_patch(live, self.width, *rect);
                    if before != after {
                        deltas.push(UndoDelta::PixelPatch(PixelPatchUndo {
                            doc_id: self.doc_id,
                            layer_id,
                            rect: *rect,
                            before,
                            after,
                        }));
                    }
                }
            }
        }

        HistoryTransaction {
            doc_id: self.doc_id,
            label: label.into(),
            deltas,
        }
    }
}
