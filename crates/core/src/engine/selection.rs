//! Reusable 8-bit Grayscale `SelectionMask` (`KisSelection` / Patchy `SelectionMask` model).
//!
//! - `0` = unselected, `255` = fully selected, `1..254` = feathered / anti-aliased edge.
//! - Supports Replace / Add / Subtract / Intersect (`SelectionOp`), Rect, Ellipse, Polygon (Lasso),
//!   Magic Wand flood-fill, Select All, Deselect, Invert, and cached Marching Ants contour segments.

use std::collections::VecDeque;
use std::f32::consts::FRAC_1_SQRT_2;

use painter_protocol::SelectionOp;

use crate::engine::filter::{GaussianBlurFilter, PixelFilter};
use crate::engine::surface::PixelRect;

/// Integer edge segment in document pixel coordinates `(x0, y0) -> (x1, y1)` for Marching Ants.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ContourSegment {
    pub x0: i32,
    pub y0: i32,
    pub x1: i32,
    pub y1: i32,
}

#[derive(Debug, Clone)]
pub struct SelectionMask {
    width: u32,
    height: u32,
    mask: Vec<u8>,
    bounds: Option<PixelRect>,
    contour_edges: Vec<ContourSegment>,
}

impl SelectionMask {
    pub fn new_empty(width: u32, height: u32) -> Self {
        Self {
            width,
            height,
            mask: vec![0u8; (width as usize) * (height as usize)],
            bounds: None,
            contour_edges: Vec::new(),
        }
    }

    pub fn width(&self) -> u32 {
        self.width
    }

    pub fn height(&self) -> u32 {
        self.height
    }

    pub fn is_empty(&self) -> bool {
        self.bounds.is_none()
    }

    pub fn bounds(&self) -> Option<PixelRect> {
        self.bounds
    }

    pub fn contour_edges(&self) -> &[ContourSegment] {
        &self.contour_edges
    }

    pub fn raw_mask(&self) -> &[u8] {
        &self.mask
    }

    pub fn raw_mask_mut(&mut self) -> &mut [u8] {
        &mut self.mask
    }

    /// Selection alpha in `[0.0, 1.0]` at `(x, y)`. Returns `1.0` when no selection is active.
    #[inline]
    pub fn alpha_at(&self, x: u32, y: u32) -> f32 {
        if self.bounds.is_none() {
            return 1.0;
        }
        if x >= self.width || y >= self.height {
            return 0.0;
        }
        self.mask[(y as usize) * (self.width as usize) + (x as usize)] as f32 / 255.0
    }

    pub fn select_all(&mut self) {
        self.mask.fill(255);
        self.rebuild_cache();
    }

    pub fn deselect(&mut self) {
        self.mask.fill(0);
        self.bounds = None;
        self.contour_edges.clear();
    }

    pub fn invert(&mut self) {
        for v in &mut self.mask {
            *v = 255 - *v;
        }
        self.rebuild_cache();
    }

    /// Translate the selection mask by `(dx, dy)` pixels (out-of-bounds pixels become 0).
    pub fn translate(&mut self, dx: i32, dy: i32) {
        if (dx == 0 && dy == 0) || self.bounds.is_none() {
            return;
        }
        let w = self.width as i32;
        let h = self.height as i32;
        let mut next = vec![0u8; self.mask.len()];
        for y in 0..h {
            let sy = y - dy;
            if sy < 0 || sy >= h {
                continue;
            }
            for x in 0..w {
                let sx = x - dx;
                if sx < 0 || sx >= w {
                    continue;
                }
                next[(y as usize) * (self.width as usize) + (x as usize)] =
                    self.mask[(sy as usize) * (self.width as usize) + (sx as usize)];
            }
        }
        self.mask = next;
        self.rebuild_cache();
    }

    /// Combine a full-canvas incoming mask into `self` using `op`, then refresh bounds & contour.
    pub fn combine_mask(&mut self, incoming: &[u8], op: SelectionOp) {
        if incoming.len() != self.mask.len() {
            return;
        }
        let had_selection = self.bounds.is_some();
        match op {
            SelectionOp::Replace => {
                self.mask.copy_from_slice(incoming);
            }
            SelectionOp::Add => {
                for (dst, &src) in self.mask.iter_mut().zip(incoming.iter()) {
                    *dst = (*dst).max(src);
                }
            }
            SelectionOp::Subtract => {
                for (dst, &src) in self.mask.iter_mut().zip(incoming.iter()) {
                    *dst = dst.saturating_sub(src);
                }
            }
            SelectionOp::Intersect => {
                if !had_selection {
                    self.mask.copy_from_slice(incoming);
                } else {
                    for (dst, &src) in self.mask.iter_mut().zip(incoming.iter()) {
                        *dst = (*dst).min(src);
                    }
                }
            }
        }
        self.rebuild_cache();
    }

    /// Apply a rectangular marquee selection.
    pub fn apply_rect(&mut self, rect: PixelRect, op: SelectionOp) {
        let mut incoming = vec![0u8; self.mask.len()];
        let x0 = rect.x0.min(self.width);
        let x1 = rect.x1.min(self.width);
        let y0 = rect.y0.min(self.height);
        let y1 = rect.y1.min(self.height);
        for y in y0..y1 {
            let row_start = (y as usize) * (self.width as usize);
            incoming[row_start + x0 as usize..row_start + x1 as usize].fill(255);
        }
        self.combine_mask(&incoming, op);
    }

    /// Apply an elliptical marquee selection inscribed in `rect`.
    /// When `anti_alias` is true, computes smooth sub-pixel coverage (`0..=255`) around the boundary.
    pub fn apply_ellipse(&mut self, rect: PixelRect, anti_alias: bool, op: SelectionOp) {
        let mut incoming = vec![0u8; self.mask.len()];
        if rect.x1 <= rect.x0 || rect.y1 <= rect.y0 {
            self.combine_mask(&incoming, op);
            return;
        }
        let cx = (rect.x0 as f32 + rect.x1 as f32) * 0.5;
        let cy = (rect.y0 as f32 + rect.y1 as f32) * 0.5;
        let rx = (rect.x1 - rect.x0) as f32 * 0.5;
        let ry = (rect.y1 - rect.y0) as f32 * 0.5;

        let x0 = rect.x0.min(self.width);
        let x1 = rect.x1.min(self.width);
        let y0 = rect.y0.min(self.height);
        let y1 = rect.y1.min(self.height);
        let w = self.width as usize;

        for y in y0..y1 {
            let py = y as f32 + 0.5;
            let ny = (py - cy) / ry;
            let ny2 = ny * ny;
            let row_start = (y as usize) * w;
            for x in x0..x1 {
                let px = x as f32 + 0.5;
                let nx = (px - cx) / rx;
                let r2 = nx * nx + ny2;
                if !anti_alias {
                    if r2 <= 1.0 {
                        incoming[row_start + x as usize] = 255;
                    }
                } else {
                    let gx = nx / rx;
                    let gy = ny / ry;
                    let grad_len = (gx * gx + gy * gy).sqrt();
                    let cov = if grad_len < 1e-6 {
                        if r2 <= 1.0 { 1.0 } else { 0.0 }
                    } else {
                        let sd = 0.5 * (r2 - 1.0) / grad_len;
                        (0.5 - sd).clamp(0.0, 1.0)
                    };
                    if cov > 0.0 {
                        incoming[row_start + x as usize] =
                            (cov * 255.0).round().clamp(0.0, 255.0) as u8;
                    }
                }
            }
        }
        self.combine_mask(&incoming, op);
    }

    /// Apply a freehand polygon (Lasso) selection using scanline even-odd fill.
    pub fn apply_polygon(&mut self, points: &[(f32, f32)], op: SelectionOp) {
        if points.len() < 3 || self.width == 0 || self.height == 0 {
            return;
        }
        let valid_pts: Vec<(f32, f32)> = points
            .iter()
            .copied()
            .filter(|(x, y)| x.is_finite() && y.is_finite())
            .collect();
        if valid_pts.len() < 3 {
            return;
        }
        let points = valid_pts.as_slice();
        let mut incoming = vec![0u8; self.mask.len()];
        let mut min_y = f32::INFINITY;
        let mut max_y = f32::NEG_INFINITY;
        for &(_, y) in points {
            min_y = min_y.min(y);
            max_y = max_y.max(y);
        }
        let y0 = (min_y.floor() as i32).clamp(0, self.height as i32) as u32;
        let y1 = (max_y.ceil() as i32).clamp(0, self.height as i32) as u32;
        let n = points.len();
        let mut xs: Vec<f32> = Vec::with_capacity(16);

        for y in y0..y1 {
            let py = y as f32 + 0.5;
            xs.clear();
            for i in 0..n {
                let (x_a, y_a) = points[i];
                let (x_b, y_b) = points[(i + 1) % n];
                if (y_a <= py && y_b > py) || (y_b <= py && y_a > py) {
                    let t = (py - y_a) / (y_b - y_a);
                    xs.push(x_a + t * (x_b - x_a));
                }
            }
            xs.sort_by(|a, b| a.total_cmp(b));
            let row_start = (y as usize) * (self.width as usize);
            for &[x0, x1] in xs.as_chunks::<2>().0 {
                let sx0 = (x0.floor() as i32).clamp(0, self.width as i32) as u32;
                let sx1 = (x1.ceil() as i32).clamp(0, self.width as i32) as u32;
                if sx1 > sx0 {
                    incoming[row_start + sx0 as usize..row_start + sx1 as usize].fill(255);
                }
            }
        }
        self.combine_mask(&incoming, op);
    }

    /// Apply a Freehand or Polygonal Lasso selection with optional 4×4 sub-pixel anti-aliasing.
    pub fn apply_polygon_ex(&mut self, points: &[(f32, f32)], anti_alias: bool, op: SelectionOp) {
        if !anti_alias {
            self.apply_polygon(points, op);
            return;
        }
        if points.len() < 3 || self.width == 0 || self.height == 0 {
            return;
        }
        let valid_pts: Vec<(f32, f32)> = points
            .iter()
            .copied()
            .filter(|(x, y)| x.is_finite() && y.is_finite())
            .collect();
        if valid_pts.len() < 3 {
            return;
        }
        let points = valid_pts.as_slice();
        let w = self.width as usize;
        let sub_w_max = (self.width as i32).saturating_mul(4);
        let mut incoming = vec![0u8; self.mask.len()];
        let mut min_y = f32::INFINITY;
        let mut max_y = f32::NEG_INFINITY;
        for &(_, y) in points {
            min_y = min_y.min(y);
            max_y = max_y.max(y);
        }
        let y0 = (min_y.floor() as i32).clamp(0, self.height as i32) as u32;
        let y1 = (max_y.ceil() as i32).clamp(0, self.height as i32) as u32;
        let n = points.len();
        let mut xs: Vec<f32> = Vec::with_capacity(16);
        let mut row_hits: Vec<u8> = vec![0u8; w];

        for y in y0..y1 {
            row_hits.fill(0);
            for sy in 0..4u32 {
                let py = y as f32 + (sy as f32 + 0.5) * 0.25;
                xs.clear();
                for i in 0..n {
                    let (x_a, y_a) = points[i];
                    let (x_b, y_b) = points[(i + 1) % n];
                    if (y_a <= py && y_b > py) || (y_b <= py && y_a > py) {
                        let t = (py - y_a) / (y_b - y_a);
                        xs.push(x_a + t * (x_b - x_a));
                    }
                }
                xs.sort_by(|a, b| a.total_cmp(b));
                for &[x0, x1] in xs.as_chunks::<2>().0 {
                    let sx0 = ((x0 * 4.0 - 0.5).ceil() as i32).clamp(0, sub_w_max) as usize;
                    let sx1 = ((x1 * 4.0 - 0.5).ceil() as i32).clamp(0, sub_w_max) as usize;
                    if sx1 <= sx0 {
                        continue;
                    }
                    let p0 = sx0 / 4;
                    let p1 = (sx1 - 1) / 4;
                    if p0 == p1 {
                        row_hits[p0] = row_hits[p0].saturating_add((sx1 - sx0) as u8);
                    } else {
                        row_hits[p0] = row_hits[p0].saturating_add((4 - (sx0 % 4)) as u8);
                        for slot in &mut row_hits[(p0 + 1)..p1] {
                            *slot = slot.saturating_add(4);
                        }
                        row_hits[p1] = row_hits[p1].saturating_add(((sx1 - 1) % 4 + 1) as u8);
                    }
                }
            }
            let row_start = (y as usize) * w;
            for (x, &hits) in row_hits.iter().enumerate() {
                if hits > 0 {
                    let clamped = hits.min(16) as u16;
                    incoming[row_start + x] = ((clamped * 255 + 8) / 16) as u8;
                }
            }
        }
        self.combine_mask(&incoming, op);
    }

    /// Apply a contiguous Magic Wand flood-fill selection on an RGBA8 surface.
    pub fn apply_magic_wand(
        &mut self,
        rgba8: &[u8],
        seed_x: u32,
        seed_y: u32,
        tolerance: u8,
        op: SelectionOp,
    ) {
        self.apply_magic_wand_ex(rgba8, seed_x, seed_y, tolerance, true, false, op);
    }

    /// Extended Magic Wand selection supporting contiguous flood-fill or global color-range select
    /// (`contiguous == false`) and optional 1px boundary anti-aliasing.
    #[allow(clippy::too_many_arguments)]
    pub fn apply_magic_wand_ex(
        &mut self,
        rgba: &[u8],
        start_x: u32,
        start_y: u32,
        tolerance: u8,
        contiguous: bool,
        anti_alias: bool,
        op: SelectionOp,
    ) {
        let w = self.width as usize;
        let h = self.height as usize;
        if start_x >= self.width || start_y >= self.height || rgba.len() != w * h * 4 {
            return;
        }
        let seed_idx = (start_y as usize) * w + (start_x as usize);
        let seed_px = [
            rgba[seed_idx * 4],
            rgba[seed_idx * 4 + 1],
            rgba[seed_idx * 4 + 2],
            rgba[seed_idx * 4 + 3],
        ];
        let tol = tolerance as i32;
        let matches_seed = |off: usize| -> bool {
            (rgba[off] as i32 - seed_px[0] as i32).abs() <= tol
                && (rgba[off + 1] as i32 - seed_px[1] as i32).abs() <= tol
                && (rgba[off + 2] as i32 - seed_px[2] as i32).abs() <= tol
                && (rgba[off + 3] as i32 - seed_px[3] as i32).abs() <= tol
        };

        let mut incoming = vec![0u8; w * h];
        if contiguous {
            let mut queue = VecDeque::with_capacity(1024);
            incoming[seed_idx] = 255;
            queue.push_back((start_x as usize, start_y as usize));

            while let Some((x, y)) = queue.pop_front() {
                let neighbors = [
                    (x.wrapping_sub(1), y, x > 0),
                    (x + 1, y, x + 1 < w),
                    (x, y.wrapping_sub(1), y > 0),
                    (x, y + 1, y + 1 < h),
                ];
                for (nx, ny, valid) in neighbors {
                    if !valid {
                        continue;
                    }
                    let nidx = ny * w + nx;
                    if incoming[nidx] != 0 {
                        continue;
                    }
                    if matches_seed(nidx * 4) {
                        incoming[nidx] = 255;
                        queue.push_back((nx, ny));
                    }
                }
            }
        } else {
            for (idx, dst) in incoming.iter_mut().enumerate() {
                if matches_seed(idx * 4) {
                    *dst = 255;
                }
            }
        }

        if anti_alias {
            let hard = incoming.clone();
            for y in 0..h {
                for x in 0..w {
                    let idx = y * w + x;
                    let c = hard[idx];
                    // Only soften 1px transition boundary pixels (preserve deep interior & exterior).
                    let has_diff_neighbor = (x > 0 && hard[idx - 1] != c)
                        || (x + 1 < w && hard[idx + 1] != c)
                        || (y > 0 && hard[idx - w] != c)
                        || (y + 1 < h && hard[idx + w] != c);
                    if !has_diff_neighbor {
                        continue;
                    }
                    // 3×3 weighted kernel [1,2,1; 2,12,2; 1,2,1] / 24 preserves >=128 contours
                    // (even on 1px features) while producing smooth anti-aliased edges.
                    let mut sum = (c as u32) * 12;
                    let mut wsum = 12u32;
                    let sample = |sx: isize, sy: isize| -> Option<u32> {
                        if sx >= 0 && sy >= 0 && (sx as usize) < w && (sy as usize) < h {
                            Some(hard[(sy as usize) * w + (sx as usize)] as u32)
                        } else {
                            None
                        }
                    };
                    let ix = x as isize;
                    let iy = y as isize;
                    for (dx, dy, weight) in [
                        (-1, 0, 2u32),
                        (1, 0, 2),
                        (0, -1, 2),
                        (0, 1, 2),
                        (-1, -1, 1),
                        (1, -1, 1),
                        (-1, 1, 1),
                        (1, 1, 1),
                    ] {
                        if let Some(v) = sample(ix + dx, iy + dy) {
                            sum += v * weight;
                            wsum += weight;
                        }
                    }
                    incoming[idx] = ((sum + wsum / 2) / wsum).min(255) as u8;
                }
            }
        }

        self.combine_mask(&incoming, op);
    }

    /// Build a selection directly from each pixel's alpha channel (`Ctrl+Click` on Layer thumbnail).
    pub fn apply_layer_alpha(&mut self, rgba: &[u8], op: SelectionOp) {
        if rgba.len() != self.mask.len() * 4 {
            return;
        }
        let incoming: Vec<u8> = rgba.as_chunks::<4>().0.iter().map(|px| px[3]).collect();
        self.combine_mask(&incoming, op);
    }

    /// Feather the active selection mask with a Gaussian blur of `radius` pixels.
    pub fn feather(&mut self, radius: f32) {
        if self.is_empty() || !radius.is_finite() || radius <= 0.05 {
            return;
        }
        let full = PixelRect {
            x0: 0,
            y0: 0,
            x1: self.width,
            y1: self.height,
        };
        let src = self.mask.clone();
        let blur = GaussianBlurFilter {
            radius_x: radius,
            radius_y: radius,
        };
        blur.apply_mask(&src, &mut self.mask, self.width, self.height, full);
        self.rebuild_cache();
    }

    /// Expand (dilate) the active selection mask outward by `radius_px` (clamped `1..=256`).
    pub fn expand(&mut self, radius_px: u32) {
        if self.is_empty() || radius_px == 0 {
            return;
        }
        let r = radius_px.clamp(1, 256);
        self.mask = morph_mask_buf(&self.mask, self.width, self.height, r, true);
        self.rebuild_cache();
    }

    /// Contract (erode) the active selection mask inward by `radius_px` (clamped `1..=256`).
    /// Pixels outside the canvas are treated as `0`.
    pub fn contract(&mut self, radius_px: u32) {
        if self.is_empty() || radius_px == 0 {
            return;
        }
        let r = radius_px.clamp(1, 256);
        self.mask = morph_mask_buf(&self.mask, self.width, self.height, r, false);
        self.rebuild_cache();
    }

    /// Replace the active selection with a hollow border of thickness `width_px`.
    pub fn border(&mut self, width_px: u32) {
        if self.is_empty() || width_px == 0 {
            return;
        }
        let w = width_px.clamp(1, 512);
        let r_exp = w.div_ceil(2).clamp(1, 256);
        let r_con = (w / 2).min(256);
        let expanded = morph_mask_buf(&self.mask, self.width, self.height, r_exp, true);
        let contracted = if r_con == 0 {
            self.mask.clone()
        } else {
            morph_mask_buf(&self.mask, self.width, self.height, r_con, false)
        };
        for ((dst, &e), &c) in self
            .mask
            .iter_mut()
            .zip(expanded.iter())
            .zip(contracted.iter())
        {
            *dst = e.saturating_sub(c);
        }
        self.rebuild_cache();
    }

    /// Smooth jagged selection corners via Gaussian blur followed by a steep S-curve centered at 128.
    pub fn smooth(&mut self, radius_px: u32) {
        if self.is_empty() || radius_px == 0 {
            return;
        }
        let r = radius_px.clamp(1, 256) as f32;
        let full = PixelRect {
            x0: 0,
            y0: 0,
            x1: self.width,
            y1: self.height,
        };
        let src = self.mask.clone();
        let blur = GaussianBlurFilter {
            radius_x: r,
            radius_y: r,
        };
        blur.apply_mask(&src, &mut self.mask, self.width, self.height, full);
        for v in &mut self.mask {
            *v = ((*v as i32 - 128) * 3 + 128).clamp(0, 255) as u8;
        }
        self.rebuild_cache();
    }

    /// Zero out only `rect` in the selection mask (clamped to canvas bounds).
    pub fn clear_mask_rect(&mut self, rect: PixelRect) {
        let x0 = rect.x0.min(self.width) as usize;
        let x1 = rect.x1.min(self.width) as usize;
        let y0 = rect.y0.min(self.height) as usize;
        let y1 = rect.y1.min(self.height) as usize;
        if x0 >= x1 || y0 >= y1 {
            return;
        }
        let w = self.width as usize;
        for y in y0..y1 {
            let row = y * w;
            self.mask[row + x0..row + x1].fill(0);
        }
    }

    /// Replace the selection mask with `patch` (`pw × ph`) placed at `(dst_x0, dst_y0)`,
    /// clearing only `prev_rect` (or the previous cached bounds) instead of zeroing the entire canvas.
    /// When the shifted patch stays completely within canvas bounds and `orig_contours` is provided,
    /// contour segments are shifted directly in `O(edges)` without rescanning pixels.
    #[allow(clippy::too_many_arguments)]
    pub fn set_from_shifted_patch(
        &mut self,
        prev_rect: Option<PixelRect>,
        patch: &[u8],
        pw: u32,
        ph: u32,
        dst_x0: i32,
        dst_y0: i32,
        orig_contours: Option<(&[ContourSegment], i32, i32)>,
    ) {
        if let Some(prev) = prev_rect.or(self.bounds) {
            self.clear_mask_rect(prev);
        } else {
            self.mask.fill(0);
        }

        let clipped = PixelRect::from_clamped(
            dst_x0,
            dst_y0,
            dst_x0.saturating_add(pw as i32),
            dst_y0.saturating_add(ph as i32),
            self.width,
            self.height,
        );
        let Some(rect) = clipped else {
            self.bounds = None;
            self.contour_edges.clear();
            return;
        };

        let w = self.width as usize;
        let f_w = pw as usize;
        let copy_w = rect.width() as usize;
        let src_x0 = (rect.x0 as i32 - dst_x0) as usize;
        for y in rect.y0..rect.y1 {
            let ly = (y as i32 - dst_y0) as usize;
            let src_start = ly * f_w + src_x0;
            let dst_start = y as usize * w + rect.x0 as usize;
            self.mask[dst_start..dst_start + copy_w]
                .copy_from_slice(&patch[src_start..src_start + copy_w]);
        }

        let fully_inside = dst_x0 >= 0
            && dst_y0 >= 0
            && dst_x0 + pw as i32 <= self.width as i32
            && dst_y0 + ph as i32 <= self.height as i32;
        if fully_inside && let Some((edges, shift_x, shift_y)) = orig_contours {
            self.bounds = Some(rect);
            self.contour_edges.clear();
            self.contour_edges.reserve(edges.len());
            for seg in edges {
                self.contour_edges.push(ContourSegment {
                    x0: seg.x0 + shift_x,
                    y0: seg.y0 + shift_y,
                    x1: seg.x1 + shift_x,
                    y1: seg.y1 + shift_y,
                });
            }
        } else {
            self.rebuild_cache_in_rect(Some(rect));
        }
    }

    /// Recompute tight `bounds` and Marching Ants `contour_edges` (merged horizontal/vertical runs).
    pub fn rebuild_cache(&mut self) {
        let full = if self.width > 0 && self.height > 0 {
            Some(PixelRect {
                x0: 0,
                y0: 0,
                x1: self.width,
                y1: self.height,
            })
        } else {
            None
        };
        self.rebuild_cache_in_rect(full);
    }

    /// Recompute tight `bounds` and Marching Ants `contour_edges`, scanning only within `search_rect`
    /// (caller guarantees all non-zero mask pixels lie inside `search_rect`).
    pub fn rebuild_cache_in_rect(&mut self, search_rect: Option<PixelRect>) {
        let Some(sr) = search_rect else {
            self.bounds = None;
            self.contour_edges.clear();
            return;
        };
        let sx0 = sr.x0.min(self.width) as usize;
        let sx1 = sr.x1.min(self.width) as usize;
        let sy0 = sr.y0.min(self.height) as usize;
        let sy1 = sr.y1.min(self.height) as usize;
        if sx0 >= sx1 || sy0 >= sy1 {
            self.bounds = None;
            self.contour_edges.clear();
            return;
        }

        let w = self.width as usize;
        let mut min_x = u32::MAX;
        let mut min_y = u32::MAX;
        let mut max_x = 0u32;
        let mut max_y = 0u32;

        for y in sy0..sy1 {
            let row = &self.mask[y * w + sx0..y * w + sx1];
            for (dx, &v) in row.iter().enumerate() {
                if v > 0 {
                    let x = (sx0 + dx) as u32;
                    min_x = min_x.min(x);
                    min_y = min_y.min(y as u32);
                    max_x = max_x.max(x + 1);
                    max_y = max_y.max(y as u32 + 1);
                }
            }
        }

        if min_x >= max_x || min_y >= max_y {
            self.bounds = None;
            self.contour_edges.clear();
            return;
        }

        let b = PixelRect {
            x0: min_x,
            y0: min_y,
            x1: max_x,
            y1: max_y,
        };
        self.bounds = Some(b);
        self.contour_edges.clear();

        let is_in = |x: i32, y: i32| -> bool {
            if x < 0 || y < 0 || x >= self.width as i32 || y >= self.height as i32 {
                return false;
            }
            self.mask[(y as usize) * w + (x as usize)] >= 128
        };

        // Horizontal contour runs (top & bottom edges of selected pixels)
        for y in (b.y0 as i32)..=(b.y1 as i32) {
            let mut run_start: Option<i32> = None;
            for x in (b.x0 as i32)..(b.x1 as i32) {
                let edge = is_in(x, y) != is_in(x, y - 1);
                if edge && run_start.is_none() {
                    run_start = Some(x);
                } else if !edge && let Some(sx) = run_start.take() {
                    self.contour_edges.push(ContourSegment {
                        x0: sx,
                        y0: y,
                        x1: x,
                        y1: y,
                    });
                }
            }
            if let Some(sx) = run_start {
                self.contour_edges.push(ContourSegment {
                    x0: sx,
                    y0: y,
                    x1: b.x1 as i32,
                    y1: y,
                });
            }
        }

        // Vertical contour runs (left & right edges of selected pixels)
        for x in (b.x0 as i32)..=(b.x1 as i32) {
            let mut run_start: Option<i32> = None;
            for y in (b.y0 as i32)..(b.y1 as i32) {
                let edge = is_in(x, y) != is_in(x - 1, y);
                if edge && run_start.is_none() {
                    run_start = Some(y);
                } else if !edge && let Some(sy) = run_start.take() {
                    self.contour_edges.push(ContourSegment {
                        x0: x,
                        y0: sy,
                        x1: x,
                        y1: y,
                    });
                }
            }
            if let Some(sy) = run_start {
                self.contour_edges.push(ContourSegment {
                    x0: x,
                    y0: sy,
                    x1: x,
                    y1: b.y1 as i32,
                });
            }
        }
    }
}

/// Clear pixels on an RGBA8 surface respecting optional `SelectionMask` and `alpha_locked`.
/// Returns `Some(dirty_rect)` when at least one pixel changed.
pub fn clear_surface_pixels(
    rgba8: &mut [u8],
    width: u32,
    height: u32,
    selection: Option<&SelectionMask>,
    alpha_locked: bool,
) -> Option<PixelRect> {
    if alpha_locked {
        return None;
    }
    let bounds = match selection {
        Some(sel) if !sel.is_empty() => sel.bounds()?,
        _ => PixelRect {
            x0: 0,
            y0: 0,
            x1: width,
            y1: height,
        },
    };
    let w = width as usize;
    let mut changed = false;
    for y in bounds.y0..bounds.y1 {
        for x in bounds.x0..bounds.x1 {
            let sel_a = selection.map_or(1.0, |s| s.alpha_at(x, y));
            if sel_a <= 0.001 {
                continue;
            }
            let idx = ((y as usize) * w + (x as usize)) * 4;
            if rgba8[idx + 3] == 0 {
                continue;
            }
            if sel_a >= 0.999 {
                rgba8[idx..idx + 4].copy_from_slice(&[0, 0, 0, 0]);
            } else {
                let keep = 1.0 - sel_a;
                rgba8[idx + 3] = (rgba8[idx + 3] as f32 * keep).round().clamp(0.0, 255.0) as u8;
            }
            changed = true;
        }
    }
    if changed { Some(bounds) } else { None }
}

/// 1D monotonic-deque sliding max (`dilate = true`) or min (`dilate = false`).
/// Out-of-bounds samples are treated as `0`.
fn sliding_1d_morph(
    line: &[u8],
    out: &mut [u8],
    rad: usize,
    dilate: bool,
    deque: &mut VecDeque<(usize, u8)>,
) {
    let n = line.len();
    if n == 0 || rad == 0 {
        out.copy_from_slice(line);
        return;
    }
    if !dilate && n <= 2 * rad {
        out.fill(0);
        return;
    }
    deque.clear();
    let push = |dq: &mut VecDeque<(usize, u8)>, idx: usize, val: u8| {
        if dilate {
            while dq.back().is_some_and(|&(_, v)| v <= val) {
                dq.pop_back();
            }
        } else {
            while dq.back().is_some_and(|&(_, v)| v >= val) {
                dq.pop_back();
            }
        }
        dq.push_back((idx, val));
    };

    for (j, &v) in line.iter().enumerate().take(rad.min(n)) {
        push(deque, j, v);
    }
    for (i, slot) in out.iter_mut().enumerate().take(n) {
        let right = i + rad;
        if right < n {
            push(deque, right, line[right]);
        }
        while deque.front().is_some_and(|&(idx, _)| idx + rad < i) {
            deque.pop_front();
        }
        if !dilate && (i < rad || right >= n) {
            *slot = 0;
        } else {
            *slot = deque.front().map_or(0, |&(_, v)| v);
        }
    }
}

/// Morphological dilation (`dilate = true`) or erosion (`dilate = false`) on an 8-bit mask.
/// Uses an exact Euclidean disk for `radius_px <= 16` and an O(W*H) 4-pass separable octagon
/// approximation for larger radii (`17..=256`). Out-of-bounds pixels are treated as `0`.
fn morph_mask_buf(src: &[u8], width: u32, height: u32, radius_px: u32, dilate: bool) -> Vec<u8> {
    let w = width as usize;
    let h = height as usize;
    if radius_px == 0 || w == 0 || h == 0 || src.len() != w * h {
        return src.to_vec();
    }
    let r = radius_px.clamp(1, 256) as usize;

    if r <= 16 {
        let mut dst = vec![0u8; w * h];
        let r_i = r as isize;
        let r2 = (r * r) as f32;
        let spans: Vec<(isize, isize)> = (-r_i..=r_i)
            .map(|dy| {
                let dx = (r2 - (dy * dy) as f32).max(0.0).sqrt().floor() as isize;
                (dy, dx)
            })
            .collect();
        let wi = w as isize;
        let hi = h as isize;

        for y in 0..h {
            let yi = y as isize;
            for x in 0..w {
                let xi = x as isize;
                if dilate {
                    let mut acc = 0u8;
                    for &(dy, dx_max) in &spans {
                        let ny = yi + dy;
                        if ny < 0 || ny >= hi {
                            continue;
                        }
                        let row = (ny as usize) * w;
                        let x0 = (xi - dx_max).max(0) as usize;
                        let x1 = (xi + dx_max).min(wi - 1) as usize;
                        for &v in &src[row + x0..=row + x1] {
                            if v > acc {
                                acc = v;
                                if acc == 255 {
                                    break;
                                }
                            }
                        }
                        if acc == 255 {
                            break;
                        }
                    }
                    dst[y * w + x] = acc;
                } else if x < r || x + r >= w || y < r || y + r >= h {
                    dst[y * w + x] = 0;
                } else {
                    let mut acc = 255u8;
                    for &(dy, dx_max) in &spans {
                        let row = ((yi + dy) as usize) * w;
                        let x0 = (xi - dx_max) as usize;
                        let x1 = (xi + dx_max) as usize;
                        for &v in &src[row + x0..=row + x1] {
                            if v < acc {
                                acc = v;
                                if acc == 0 {
                                    break;
                                }
                            }
                        }
                        if acc == 0 {
                            break;
                        }
                    }
                    dst[y * w + x] = acc;
                }
            }
        }
        return dst;
    }

    // Separable octagon: square half-size `a` + diagonal half-steps `b` where a + 2b = r
    let b = ((r as f32) * (1.0 - FRAC_1_SQRT_2)).round() as usize;
    let a = r.saturating_sub(2 * b).max(1);

    let max_dim = w.max(h);
    let mut line_in = vec![0u8; max_dim];
    let mut line_out = vec![0u8; max_dim];
    let mut deque = VecDeque::with_capacity(max_dim);

    // Pass 1: horizontal (radius a)
    let mut buf_a = vec![0u8; w * h];
    for y in 0..h {
        let row = y * w;
        sliding_1d_morph(
            &src[row..row + w],
            &mut buf_a[row..row + w],
            a,
            dilate,
            &mut deque,
        );
    }

    // Pass 2: vertical (radius a)
    let mut buf_b = vec![0u8; w * h];
    for x in 0..w {
        for y in 0..h {
            line_in[y] = buf_a[y * w + x];
        }
        sliding_1d_morph(&line_in[..h], &mut line_out[..h], a, dilate, &mut deque);
        for y in 0..h {
            buf_b[y * w + x] = line_out[y];
        }
    }

    if b == 0 {
        return buf_b;
    }

    // Pass 3: main diagonal (+1, +1) (radius b)
    for start_x in 0..w {
        let len = (w - start_x).min(h);
        for k in 0..len {
            line_in[k] = buf_b[k * w + (start_x + k)];
        }
        sliding_1d_morph(&line_in[..len], &mut line_out[..len], b, dilate, &mut deque);
        for k in 0..len {
            buf_a[k * w + (start_x + k)] = line_out[k];
        }
    }
    for start_y in 1..h {
        let len = w.min(h - start_y);
        for k in 0..len {
            line_in[k] = buf_b[(start_y + k) * w + k];
        }
        sliding_1d_morph(&line_in[..len], &mut line_out[..len], b, dilate, &mut deque);
        for k in 0..len {
            buf_a[(start_y + k) * w + k] = line_out[k];
        }
    }

    // Pass 4: anti-diagonal (+1, -1) (radius b)
    for start_y in 0..h {
        let len = w.min(start_y + 1);
        for k in 0..len {
            line_in[k] = buf_a[(start_y - k) * w + k];
        }
        sliding_1d_morph(&line_in[..len], &mut line_out[..len], b, dilate, &mut deque);
        for k in 0..len {
            buf_b[(start_y - k) * w + k] = line_out[k];
        }
    }
    for start_x in 1..w {
        let len = (w - start_x).min(h);
        for k in 0..len {
            line_in[k] = buf_a[(h - 1 - k) * w + (start_x + k)];
        }
        sliding_1d_morph(&line_in[..len], &mut line_out[..len], b, dilate, &mut deque);
        for k in 0..len {
            buf_b[(h - 1 - k) * w + (start_x + k)] = line_out[k];
        }
    }

    buf_b
}
