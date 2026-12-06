//! Tier 1 Retouch Healing & Pattern Stamp Engines (`0%` GUI / `egui` dependencies).
//!
//! - [`PatternStampSession`]: Stamped seamless pattern painting with `scale_pct`, `aligned` tiling,
//!   radial `hardness` falloff, `opacity * flow` coverage accumulation, `selection`, and `alpha_lock`.
//! - [`SpotHealingSession`]: Two-phase spot healing brush — accumulates a soft stroke mask during
//!   pointer drag (without mutating `dst`), then performs local harmonic diffusion inpainting with
//!   offset-sampled high-frequency texture transfer upon release.

use std::collections::VecDeque;

use painter_protocol::BlendMode;

use crate::engine::blend::composite_stroke_pixel;
use crate::engine::history::{HistoryTransaction, UndoDelta};
use crate::engine::pattern::PatternTile;
use crate::engine::selection::SelectionMask;
use crate::engine::surface::{PixelPatchUndo, PixelRect, extract_rgba_patch};

/// Smooth radial brush dab falloff in `[0.0, 1.0]` for `dist` in pixels.
#[inline]
fn round_falloff(dist: f32, radius: f32, hardness: f32) -> f32 {
    if dist >= radius {
        return 0.0;
    }
    let norm = (dist / radius.max(0.5)).clamp(0.0, 1.0);
    let h = hardness.clamp(0.0, 0.999);
    if norm <= h {
        1.0
    } else {
        let t = ((norm - h) / (1.0 - h)).clamp(0.0, 1.0);
        1.0 - (t * t * (3.0 - 2.0 * t))
    }
}

#[inline]
fn dab_bounds(cx: f32, cy: f32, radius: f32, w: u32, h: u32) -> Option<PixelRect> {
    let x0 = ((cx - radius).floor() as i32).clamp(0, w as i32) as u32;
    let y0 = ((cy - radius).floor() as i32).clamp(0, h as i32) as u32;
    let x1 = ((cx + radius).ceil() as i32).clamp(0, w as i32) as u32;
    let y1 = ((cy + radius).ceil() as i32).clamp(0, h as i32) as u32;
    let r = PixelRect { x0, y0, x1, y1 };
    if r.is_empty() { None } else { Some(r) }
}

/// Walk a brush segment `(from -> to)` with spacing carry, invoking `on_dab(x, y)` for each dab.
fn walk_segment(
    from: (f32, f32),
    to: (f32, f32),
    size: f32,
    spacing: f32,
    last_pos: &mut Option<(f32, f32)>,
    carry: &mut f32,
    mut on_dab: impl FnMut(f32, f32),
) {
    let continuous = last_pos.is_some_and(|(lx, ly)| (from.0 - lx).hypot(from.1 - ly) <= 1.0);
    if !continuous {
        *carry = 0.0;
        on_dab(from.0, from.1);
    }

    let dx = to.0 - from.0;
    let dy = to.1 - from.1;
    let dist = dx.hypot(dy);
    if dist >= 0.25 {
        let step = (size.max(1.0) * spacing.clamp(0.05, 2.0)).max(1.0);
        let mut traveled = step - *carry;
        while traveled <= dist {
            let t = (traveled / dist).clamp(0.0, 1.0);
            on_dab(from.0 + dx * t, from.1 + dy * t);
            traveled += step;
        }
        *carry = (dist - (traveled - step)).max(0.0);
    }
    *last_pos = Some(to);
}

// ---------------------------------------------------------------------------
// 1. Pattern Stamp Brush Session
// ---------------------------------------------------------------------------

/// Configuration parameters for [`PatternStampSession`].
#[derive(Debug, Clone)]
pub struct PatternStampParams {
    pub size: f32,
    pub hardness: f32,
    pub opacity: f32,
    pub flow: f32,
    pub spacing: f32,
    pub aligned: bool,
    pub scale_pct: f32, // 10.0..=500.0, default 100.0
    pub alpha_lock: bool,
}

impl Default for PatternStampParams {
    fn default() -> Self {
        Self {
            size: 24.0,
            hardness: 0.8,
            opacity: 1.0,
            flow: 1.0,
            spacing: 0.25,
            aligned: true,
            scale_pct: 100.0,
            alpha_lock: false,
        }
    }
}

/// Interactive Pattern Stamp stroke session that tiles a [`PatternTile`] onto an RGBA8 surface.
pub struct PatternStampSession {
    layer_id: u64,
    width: u32,
    height: u32,
    params: PatternStampParams,
    tile: PatternTile,
    offset: (i32, i32),
    before_snapshot: Vec<u8>,
    coverage_acc: Vec<f32>,
    dirty: Option<PixelRect>,
    stroke_origin: Option<(f32, f32)>,
    last_pos: Option<(f32, f32)>,
    carry: f32,
}

impl PatternStampSession {
    /// Start a new Pattern Stamp stroke from `initial_rgba`.
    pub fn begin(
        layer_id: u64,
        width: u32,
        height: u32,
        params: PatternStampParams,
        tile: PatternTile,
        offset: (i32, i32),
        initial_rgba: &[u8],
    ) -> Self {
        let pixel_count = (width as usize).saturating_mul(height as usize);
        Self {
            layer_id,
            width,
            height,
            params,
            tile,
            offset,
            before_snapshot: initial_rgba.to_vec(),
            coverage_acc: vec![0.0; pixel_count],
            dirty: None,
            stroke_origin: None,
            last_pos: None,
            carry: 0.0,
        }
    }

    /// Stamp a brush segment `(from -> to)` onto `dst`, returning the modified [`PixelRect`].
    pub fn stamp_segment(
        &mut self,
        from: (f32, f32),
        to: (f32, f32),
        dst: &mut [u8],
        selection: Option<&SelectionMask>,
    ) -> Option<PixelRect> {
        let expected_len = (self.width as usize).saturating_mul(self.height as usize) * 4;
        if self.width == 0
            || self.height == 0
            || dst.len() != expected_len
            || self.before_snapshot.len() != expected_len
            || self.tile.width == 0
            || self.tile.height == 0
            || self.tile.rgba.len() != (self.tile.width as usize * self.tile.height as usize * 4)
        {
            return None;
        }
        if self.stroke_origin.is_none() {
            self.stroke_origin = Some(from);
        }

        let size = self.params.size.max(1.0);
        let spacing = self.params.spacing;
        let mut last_pos = self.last_pos;
        let mut carry = self.carry;
        let mut segment_dirty: Option<PixelRect> = None;

        walk_segment(
            from,
            to,
            size,
            spacing,
            &mut last_pos,
            &mut carry,
            |cx, cy| {
                if let Some(r) = self.stamp_dab(cx, cy, dst, selection) {
                    segment_dirty = PixelRect::union_opt(segment_dirty, Some(r));
                }
            },
        );

        self.last_pos = last_pos;
        self.carry = carry;
        segment_dirty
    }

    fn stamp_dab(
        &mut self,
        cx: f32,
        cy: f32,
        dst: &mut [u8],
        selection: Option<&SelectionMask>,
    ) -> Option<PixelRect> {
        let radius = (self.params.size * 0.5).max(0.5);
        let rect = dab_bounds(cx, cy, radius, self.width, self.height)?;
        let opacity = self.params.opacity.clamp(0.0, 1.0);
        let flow = self.params.flow.clamp(0.0, 1.0);
        if opacity <= 1e-4 || flow <= 1e-4 {
            return None;
        }

        let scale = (self.params.scale_pct / 100.0).clamp(0.1, 5.0);
        let (origin_x, origin_y) = if self.params.aligned {
            (self.offset.0 as f32, self.offset.1 as f32)
        } else {
            let (sx, sy) = self.stroke_origin.unwrap_or((cx, cy));
            (sx + self.offset.0 as f32, sy + self.offset.1 as f32)
        };

        let w = self.width as usize;
        let mut mod_x0 = self.width;
        let mut mod_y0 = self.height;
        let mut mod_x1 = 0u32;
        let mut mod_y1 = 0u32;

        for y in rect.y0..rect.y1 {
            let dy = (y as f32 + 0.5) - cy;
            let ty = (y as f32 - origin_y) / scale;
            for x in rect.x0..rect.x1 {
                let dx = (x as f32 + 0.5) - cx;
                let falloff = round_falloff(dx.hypot(dy), radius, self.params.hardness);
                if falloff <= 0.0 {
                    continue;
                }
                let sel_a = selection.map_or(1.0, |m| m.alpha_at(x, y));
                if sel_a <= 1e-4 {
                    continue;
                }

                let idx = y as usize * w + x as usize;
                let prev_cov = self.coverage_acc[idx];
                let next_cov = (prev_cov + (falloff * flow) * (1.0 - prev_cov)).clamp(0.0, 1.0);
                if (next_cov - prev_cov).abs() < 1e-5 {
                    continue;
                }
                self.coverage_acc[idx] = next_cov;

                let tx = (x as f32 - origin_x) / scale;
                let pat = self.tile.sample_tiled_bilinear(tx, ty);
                let pat_a = pat[3] as f32 / 255.0;
                let eff_a = (next_cov * opacity * sel_a * pat_a).clamp(0.0, 1.0);
                if eff_a <= 1e-4 {
                    continue;
                }

                let d_off = idx * 4;
                let snap = [
                    self.before_snapshot[d_off],
                    self.before_snapshot[d_off + 1],
                    self.before_snapshot[d_off + 2],
                    self.before_snapshot[d_off + 3],
                ];
                let out = composite_stroke_pixel(
                    snap,
                    [pat[0], pat[1], pat[2]],
                    eff_a,
                    BlendMode::Normal,
                    self.params.alpha_lock,
                    false,
                );
                if dst[d_off..d_off + 4] != out {
                    dst[d_off..d_off + 4].copy_from_slice(&out);
                    mod_x0 = mod_x0.min(x);
                    mod_y0 = mod_y0.min(y);
                    mod_x1 = mod_x1.max(x + 1);
                    mod_y1 = mod_y1.max(y + 1);
                }
            }
        }

        if mod_x0 < mod_x1 && mod_y0 < mod_y1 {
            let modified = PixelRect {
                x0: mod_x0,
                y0: mod_y0,
                x1: mod_x1,
                y1: mod_y1,
            };
            self.dirty = PixelRect::union_opt(self.dirty, Some(modified));
            Some(modified)
        } else {
            None
        }
    }

    /// Finish the stroke and diff `dst` against `before_snapshot` to produce a `HistoryTransaction`.
    pub fn finish(self, dst: &[u8]) -> Option<HistoryTransaction> {
        let rect = self.dirty?;
        if dst.len() != self.before_snapshot.len() {
            return None;
        }
        let before = extract_rgba_patch(&self.before_snapshot, self.width, rect);
        let after = extract_rgba_patch(dst, self.width, rect);
        if before == after {
            return None;
        }
        Some(HistoryTransaction {
            doc_id: 0,
            label: "Pattern Stamp".to_owned(),
            deltas: vec![UndoDelta::PixelPatch(PixelPatchUndo {
                doc_id: 0,
                layer_id: self.layer_id,
                rect,
                before,
                after,
            })],
        })
    }
}

// ---------------------------------------------------------------------------
// 2. Spot Healing Brush Session
// ---------------------------------------------------------------------------

/// Configuration parameters for [`SpotHealingSession`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SpotHealingParams {
    pub size: f32,
    pub hardness: f32,
    pub opacity: f32,
    pub alpha_lock: bool,
}

impl Default for SpotHealingParams {
    fn default() -> Self {
        Self {
            size: 24.0,
            hardness: 0.75,
            opacity: 1.0,
            alpha_lock: false,
        }
    }
}

/// Interactive Spot Healing session: accumulates a non-destructive stroke mask while dragging,
/// then performs local harmonic diffusion + high-frequency texture transfer in [`finish_and_heal`].
pub struct SpotHealingSession {
    layer_id: u64,
    width: u32,
    height: u32,
    params: SpotHealingParams,
    before_snapshot: Vec<u8>,
    mask: Vec<f32>,
    mask_bounds: Option<PixelRect>,
    last_pos: Option<(f32, f32)>,
    carry: f32,
}

impl SpotHealingSession {
    /// Start a new Spot Healing stroke from `initial_rgba`.
    pub fn begin(
        layer_id: u64,
        width: u32,
        height: u32,
        params: SpotHealingParams,
        initial_rgba: &[u8],
    ) -> Self {
        let pixel_count = (width as usize).saturating_mul(height as usize);
        Self {
            layer_id,
            width,
            height,
            params,
            before_snapshot: initial_rgba.to_vec(),
            mask: vec![0.0; pixel_count],
            mask_bounds: None,
            last_pos: None,
            carry: 0.0,
        }
    }

    /// Accumulate a soft float mask (`0.0..=1.0`) along `(from -> to)` without mutating canvas pixels.
    pub fn paint_mask_segment(&mut self, from: (f32, f32), to: (f32, f32)) -> Option<PixelRect> {
        if self.width == 0 || self.height == 0 {
            return None;
        }
        let expected_mask = (self.width as usize).saturating_mul(self.height as usize);
        if self.mask.len() != expected_mask {
            return None;
        }

        let size = self.params.size.max(1.0);
        let mut last_pos = self.last_pos;
        let mut carry = self.carry;
        let mut segment_dirty: Option<PixelRect> = None;

        walk_segment(from, to, size, 0.15, &mut last_pos, &mut carry, |cx, cy| {
            if let Some(r) = self.paint_mask_dab(cx, cy) {
                segment_dirty = PixelRect::union_opt(segment_dirty, Some(r));
            }
        });

        self.last_pos = last_pos;
        self.carry = carry;
        segment_dirty
    }

    fn paint_mask_dab(&mut self, cx: f32, cy: f32) -> Option<PixelRect> {
        let radius = (self.params.size * 0.5).max(0.5);
        let rect = dab_bounds(cx, cy, radius, self.width, self.height)?;
        let w = self.width as usize;

        for y in rect.y0..rect.y1 {
            let dy = (y as f32 + 0.5) - cy;
            for x in rect.x0..rect.x1 {
                let dx = (x as f32 + 0.5) - cx;
                let falloff = round_falloff(dx.hypot(dy), radius, self.params.hardness);
                if falloff <= 0.0 {
                    continue;
                }
                let idx = y as usize * w + x as usize;
                if falloff > self.mask[idx] {
                    self.mask[idx] = falloff;
                }
            }
        }

        self.mask_bounds = PixelRect::union_opt(self.mask_bounds, Some(rect));
        Some(rect)
    }

    /// Bounding rectangle of the accumulated healing stroke mask, if non-empty.
    pub fn mask_bounds(&self) -> Option<PixelRect> {
        self.mask_bounds
    }

    /// Read-only view of the accumulated float mask (`0.0..=1.0`) for live overlay rendering.
    pub fn mask(&self) -> &[f32] {
        &self.mask
    }

    /// Perform fast local harmonic diffusion inpainting + offset-sampled texture transfer inside
    /// the masked region and blend onto `dst`.
    pub fn finish_and_heal(
        self,
        dst: &mut [u8],
        selection: Option<&SelectionMask>,
    ) -> (Option<PixelRect>, Option<HistoryTransaction>) {
        let Some(mask_rect) = self.mask_bounds else {
            return (None, None);
        };
        let expected_len = (self.width as usize).saturating_mul(self.height as usize) * 4;
        if self.width == 0
            || self.height == 0
            || dst.len() != expected_len
            || self.before_snapshot.len() != expected_len
        {
            return (None, None);
        }
        let opacity = self.params.opacity.clamp(0.0, 1.0);
        if opacity <= 1e-4 {
            return (None, None);
        }

        let pad = (self.params.size * 0.6).ceil().max(8.0) as i32;
        let Some(work) = PixelRect::from_clamped(
            mask_rect.x0 as i32 - pad,
            mask_rect.y0 as i32 - pad,
            mask_rect.x1 as i32 + pad,
            mask_rect.y1 as i32 + pad,
            self.width,
            self.height,
        ) else {
            return (None, None);
        };

        let ww = work.width() as usize;
        let wh = work.height() as usize;
        let total = ww * wh;

        // Premultiplied RGBA floats ([r*a, g*a, b*a, a]) where r,g,b are 0..=255 and a is 0..=1.
        let mut smooth_buf = vec![[0.0f32; 4]; total];
        let mut known = vec![false; total];
        let mut is_hole = vec![false; total];
        let mut hole_coords = Vec::new();
        let mut any_known = false;

        for ly in 0..wh {
            let py = work.y0 + ly as u32;
            for lx in 0..ww {
                let px = work.x0 + lx as u32;
                let w_idx = ly * ww + lx;
                let p_idx = py as usize * self.width as usize + px as usize;
                if self.mask[p_idx] > 0.01 {
                    is_hole[w_idx] = true;
                    hole_coords.push((lx, ly));
                } else {
                    let off = p_idx * 4;
                    let a = self.before_snapshot[off + 3] as f32 / 255.0;
                    smooth_buf[w_idx] = [
                        self.before_snapshot[off] as f32 * a,
                        self.before_snapshot[off + 1] as f32 * a,
                        self.before_snapshot[off + 2] as f32 * a,
                        a,
                    ];
                    known[w_idx] = true;
                    any_known = true;
                }
            }
        }

        if hole_coords.is_empty() || !any_known {
            return (None, None);
        }

        const NEIGHBORS_8: [(i32, i32, f32); 8] = [
            (-1, 0, 1.0),
            (1, 0, 1.0),
            (0, -1, 1.0),
            (0, 1, 1.0),
            (-1, -1, 0.7),
            (-1, 1, 0.7),
            (1, -1, 0.7),
            (1, 1, 0.7),
        ];

        // 1. Seed initial onion-peel frontier and nearest clean ring pixels.
        let mut filled = known.clone();
        let mut in_frontier = vec![false; total];
        let mut frontier: Vec<(usize, usize)> = Vec::new();
        let mut nearest_ring = vec![(0i32, 0i32); total];
        let mut best_d2 = vec![i32::MAX; total];
        let mut in_ring = vec![false; total];
        let mut ring_queue: VecDeque<(usize, usize)> = VecDeque::new();

        for &(lx, ly) in &hole_coords {
            let idx = ly * ww + lx;
            let mut touches_known = false;
            for &(dy, dx, _) in &NEIGHBORS_8 {
                let ny = ly as i32 + dy;
                let nx = lx as i32 + dx;
                if ny >= 0 && ny < wh as i32 && nx >= 0 && nx < ww as i32 {
                    let nux = nx as usize;
                    let nuy = ny as usize;
                    let nidx = nuy * ww + nux;
                    if known[nidx] {
                        touches_known = true;
                        if !in_ring[nidx] {
                            in_ring[nidx] = true;
                            best_d2[nidx] = 0;
                            nearest_ring[nidx] = (nx, ny);
                            ring_queue.push_back((nux, nuy));
                        }
                    }
                }
            }
            if touches_known {
                in_frontier[idx] = true;
                frontier.push((lx, ly));
            }
        }

        // 2. O(hole_area) layer-by-layer onion-peel initialization.
        let mut next_frontier: Vec<(usize, usize)> = Vec::new();
        let mut wave_vals: Vec<(usize, [f32; 4])> = Vec::new();
        while !frontier.is_empty() {
            wave_vals.clear();
            next_frontier.clear();

            for &(lx, ly) in &frontier {
                let idx = ly * ww + lx;
                let mut sum = [0.0f32; 4];
                let mut wsum = 0.0f32;
                for &(dy, dx, wt) in &NEIGHBORS_8 {
                    let ny = ly as i32 + dy;
                    let nx = lx as i32 + dx;
                    if ny >= 0 && ny < wh as i32 && nx >= 0 && nx < ww as i32 {
                        let nidx = ny as usize * ww + nx as usize;
                        if filled[nidx] {
                            for c in 0..4 {
                                sum[c] += smooth_buf[nidx][c] * wt;
                            }
                            wsum += wt;
                        }
                    }
                }
                if wsum > 0.0 {
                    wave_vals.push((
                        idx,
                        [sum[0] / wsum, sum[1] / wsum, sum[2] / wsum, sum[3] / wsum],
                    ));
                }
            }

            for &(idx, val) in &wave_vals {
                smooth_buf[idx] = val;
                filled[idx] = true;
            }

            for &(lx, ly) in &frontier {
                for &(dy, dx, _) in &NEIGHBORS_8 {
                    let ny = ly as i32 + dy;
                    let nx = lx as i32 + dx;
                    if ny >= 0 && ny < wh as i32 && nx >= 0 && nx < ww as i32 {
                        let nux = nx as usize;
                        let nuy = ny as usize;
                        let nidx = nuy * ww + nux;
                        if is_hole[nidx] && !filled[nidx] && !in_frontier[nidx] {
                            in_frontier[nidx] = true;
                            next_frontier.push((nux, nuy));
                        }
                    }
                }
            }

            std::mem::swap(&mut frontier, &mut next_frontier);
        }

        // 3. Multi-pass isotropic harmonic Gauss-Seidel relaxation over hole pixels only.
        const LAPLACIAN_8: [(i32, i32, f32); 8] = [
            (-1, 0, 1.0),
            (1, 0, 1.0),
            (0, -1, 1.0),
            (0, 1, 1.0),
            (-1, -1, 0.25),
            (-1, 1, 0.25),
            (1, -1, 0.25),
            (1, 1, 0.25),
        ];
        let relax_iters = (mask_rect.width().max(mask_rect.height()) / 2).clamp(24, 64);
        for _ in 0..relax_iters {
            for &(lx, ly) in &hole_coords {
                let idx = ly * ww + lx;
                let mut sum = [0.0f32; 4];
                let mut wsum = 0.0f32;
                for &(dy, dx, wt) in &LAPLACIAN_8 {
                    let ny = ly as i32 + dy;
                    let nx = lx as i32 + dx;
                    if ny >= 0 && ny < wh as i32 && nx >= 0 && nx < ww as i32 {
                        let nidx = ny as usize * ww + nx as usize;
                        for c in 0..4 {
                            sum[c] += smooth_buf[nidx][c] * wt;
                        }
                        wsum += wt;
                    }
                }
                if wsum > 0.0 {
                    for c in 0..4 {
                        smooth_buf[idx][c] = sum[c] / wsum;
                    }
                }
            }
        }

        // 4. Nearest clean ring pixel propagation for offset-sampled texture transfer.
        while let Some((lx, ly)) = ring_queue.pop_front() {
            let (rx, ry) = nearest_ring[ly * ww + lx];
            for &(dy, dx, _) in &NEIGHBORS_8 {
                let ny = ly as i32 + dy;
                let nx = lx as i32 + dx;
                if ny >= 0 && ny < wh as i32 && nx >= 0 && nx < ww as i32 {
                    let nux = nx as usize;
                    let nuy = ny as usize;
                    let nidx = nuy * ww + nux;
                    if is_hole[nidx] {
                        let d2 = (nx - rx) * (nx - rx) + (ny - ry) * (ny - ry);
                        if d2 < best_d2[nidx] {
                            best_d2[nidx] = d2;
                            nearest_ring[nidx] = (rx, ry);
                            ring_queue.push_back((nux, nuy));
                        }
                    }
                }
            }
        }

        // 5. Reconstruct healed pixels with subtle high-frequency texture transfer and blend onto dst.
        const TEXTURE_STRENGTH: f32 = 0.7;
        let mut hf_cache = vec![None; total];
        let mut mod_x0 = self.width;
        let mut mod_y0 = self.height;
        let mut mod_x1 = 0u32;
        let mut mod_y1 = 0u32;

        for &(lx, ly) in &hole_coords {
            let px = work.x0 + lx as u32;
            let py = work.y0 + ly as u32;
            let sel_a = selection.map_or(1.0, |m| m.alpha_at(px, py));
            if sel_a <= 1e-4 {
                continue;
            }
            let p_idx = py as usize * self.width as usize + px as usize;
            let eff_w = (self.mask[p_idx] * opacity * sel_a).clamp(0.0, 1.0);
            if eff_w <= 1e-4 {
                continue;
            }

            let w_idx = ly * ww + lx;
            let pm = smooth_buf[w_idx];
            let healed_a = pm[3].clamp(0.0, 1.0);
            let (base_r, base_g, base_b) = if healed_a > 1e-4 {
                (pm[0] / healed_a, pm[1] / healed_a, pm[2] / healed_a)
            } else {
                (0.0, 0.0, 0.0)
            };

            let hf = if best_d2[w_idx] < i32::MAX && healed_a > 1e-4 {
                let (rx, ry) = nearest_ring[w_idx];
                let sx = rx - (lx as i32 - rx);
                let sy = ry - (ly as i32 - ry);
                let (tx, ty) = if sx >= 0
                    && sx < ww as i32
                    && sy >= 0
                    && sy < wh as i32
                    && known[sy as usize * ww + sx as usize]
                {
                    (sx as usize, sy as usize)
                } else {
                    (rx as usize, ry as usize)
                };
                compute_high_freq_at(
                    tx,
                    ty,
                    ww,
                    wh,
                    work,
                    self.width,
                    &self.before_snapshot,
                    &known,
                    &mut hf_cache,
                )
            } else {
                [0.0; 3]
            };

            let hr = (base_r + hf[0] * TEXTURE_STRENGTH).clamp(0.0, 255.0);
            let hg = (base_g + hf[1] * TEXTURE_STRENGTH).clamp(0.0, 255.0);
            let hb = (base_b + hf[2] * TEXTURE_STRENGTH).clamp(0.0, 255.0);

            let off = p_idx * 4;
            let orig = [
                self.before_snapshot[off],
                self.before_snapshot[off + 1],
                self.before_snapshot[off + 2],
                self.before_snapshot[off + 3],
            ];

            let out = if self.params.alpha_lock {
                if orig[3] == 0 {
                    orig
                } else {
                    [
                        (orig[0] as f32 + (hr - orig[0] as f32) * eff_w)
                            .round()
                            .clamp(0.0, 255.0) as u8,
                        (orig[1] as f32 + (hg - orig[1] as f32) * eff_w)
                            .round()
                            .clamp(0.0, 255.0) as u8,
                        (orig[2] as f32 + (hb - orig[2] as f32) * eff_w)
                            .round()
                            .clamp(0.0, 255.0) as u8,
                        orig[3],
                    ]
                }
            } else {
                let oa = orig[3] as f32 / 255.0;
                let out_a = (oa + (healed_a - oa) * eff_w).clamp(0.0, 1.0);
                if out_a <= 1e-4 {
                    [0, 0, 0, 0]
                } else {
                    let out_r = (orig[0] as f32 * oa
                        + (hr * healed_a - orig[0] as f32 * oa) * eff_w)
                        / out_a;
                    let out_g = (orig[1] as f32 * oa
                        + (hg * healed_a - orig[1] as f32 * oa) * eff_w)
                        / out_a;
                    let out_b = (orig[2] as f32 * oa
                        + (hb * healed_a - orig[2] as f32 * oa) * eff_w)
                        / out_a;
                    [
                        out_r.round().clamp(0.0, 255.0) as u8,
                        out_g.round().clamp(0.0, 255.0) as u8,
                        out_b.round().clamp(0.0, 255.0) as u8,
                        (out_a * 255.0).round().clamp(0.0, 255.0) as u8,
                    ]
                }
            };

            if dst[off..off + 4] != out {
                dst[off..off + 4].copy_from_slice(&out);
                mod_x0 = mod_x0.min(px);
                mod_y0 = mod_y0.min(py);
                mod_x1 = mod_x1.max(px + 1);
                mod_y1 = mod_y1.max(py + 1);
            }
        }

        if mod_x0 >= mod_x1 || mod_y0 >= mod_y1 {
            return (None, None);
        }
        let dirty_rect = PixelRect {
            x0: mod_x0,
            y0: mod_y0,
            x1: mod_x1,
            y1: mod_y1,
        };
        let before = extract_rgba_patch(&self.before_snapshot, self.width, dirty_rect);
        let after = extract_rgba_patch(dst, self.width, dirty_rect);
        if before == after {
            return (None, None);
        }
        let tx = HistoryTransaction {
            doc_id: 0,
            label: "Spot Healing".to_owned(),
            deltas: vec![UndoDelta::PixelPatch(PixelPatchUndo {
                doc_id: 0,
                layer_id: self.layer_id,
                rect: dirty_rect,
                before,
                after,
            })],
        };
        (Some(dirty_rect), Some(tx))
    }
}

#[allow(clippy::too_many_arguments)]
fn compute_high_freq_at(
    lx: usize,
    ly: usize,
    ww: usize,
    wh: usize,
    work: PixelRect,
    width: u32,
    rgba: &[u8],
    known: &[bool],
    cache: &mut [Option<[f32; 3]>],
) -> [f32; 3] {
    let idx = ly * ww + lx;
    if let Some(cached) = cache[idx] {
        return cached;
    }
    if !known[idx] {
        return [0.0; 3];
    }

    let px = work.x0 + lx as u32;
    let py = work.y0 + ly as u32;
    let off = (py as usize * width as usize + px as usize) * 4;
    let orig_a = rgba[off + 3] as f32 / 255.0;
    if orig_a <= 1e-4 {
        cache[idx] = Some([0.0; 3]);
        return [0.0; 3];
    }

    let mut sum_rgb = [0.0f32; 3];
    let mut sum_a = 0.0f32;
    for ky in -2i32..=2 {
        let ny = ly as i32 + ky;
        if ny < 0 || ny >= wh as i32 {
            continue;
        }
        let npy = work.y0 + ny as u32;
        for kx in -2i32..=2 {
            let nx = lx as i32 + kx;
            if nx < 0 || nx >= ww as i32 {
                continue;
            }
            let nidx = ny as usize * ww + nx as usize;
            if !known[nidx] {
                continue;
            }
            let npx = work.x0 + nx as u32;
            let noff = (npy as usize * width as usize + npx as usize) * 4;
            let na = rgba[noff + 3] as f32 / 255.0;
            if na <= 1e-4 {
                continue;
            }
            sum_rgb[0] += rgba[noff] as f32 * na;
            sum_rgb[1] += rgba[noff + 1] as f32 * na;
            sum_rgb[2] += rgba[noff + 2] as f32 * na;
            sum_a += na;
        }
    }

    let hf = if sum_a > 1e-4 {
        [
            rgba[off] as f32 - sum_rgb[0] / sum_a,
            rgba[off + 1] as f32 - sum_rgb[1] / sum_a,
            rgba[off + 2] as f32 - sum_rgb[2] / sum_a,
        ]
    } else {
        [0.0; 3]
    };
    cache[idx] = Some(hf);
    hf
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::surface::apply_rgba_patch;
    use painter_protocol::SelectionOp;

    fn solid_tile(rgba: [u8; 4]) -> PatternTile {
        let mut buf = Vec::with_capacity(16 * 16 * 4);
        for _ in 0..16 * 16 {
            buf.extend_from_slice(&rgba);
        }
        PatternTile {
            id: "test_solid".to_owned(),
            name: "Solid".to_owned(),
            width: 16,
            height: 16,
            rgba: buf,
            builtin: false,
        }
    }

    fn checker_tile(a: [u8; 4], b: [u8; 4]) -> PatternTile {
        let mut buf = vec![0u8; 4 * 4 * 4];
        for y in 0..4u32 {
            for x in 0..4u32 {
                let c = if (x + y) % 2 == 0 { a } else { b };
                let off = (y * 4 + x) as usize * 4;
                buf[off..off + 4].copy_from_slice(&c);
            }
        }
        PatternTile {
            id: "test_checker".to_owned(),
            name: "Checker".to_owned(),
            width: 4,
            height: 4,
            rgba: buf,
            builtin: false,
        }
    }

    #[test]
    fn pattern_stamp_stamps_onto_transparent_canvas_and_returns_history() {
        let (w, h) = (32u32, 32u32);
        let mut dst = vec![0u8; (w * h * 4) as usize];
        let tile = solid_tile([40, 180, 220, 255]);
        let params = PatternStampParams {
            size: 12.0,
            hardness: 1.0,
            opacity: 1.0,
            flow: 1.0,
            spacing: 0.25,
            aligned: true,
            scale_pct: 100.0,
            alpha_lock: false,
        };

        let mut sess = PatternStampSession::begin(7, w, h, params, tile, (0, 0), &dst);
        let dirty = sess.stamp_segment((10.0, 16.0), (22.0, 16.0), &mut dst, None);
        assert!(dirty.is_some());

        let center_off = (16 * w as usize + 16) * 4;
        assert_eq!(&dst[center_off..center_off + 4], &[40, 180, 220, 255]);
        assert_eq!(&dst[0..4], &[0, 0, 0, 0]);

        let tx = sess.finish(&dst).expect("history transaction expected");
        assert_eq!(tx.label, "Pattern Stamp");
        assert_eq!(tx.deltas.len(), 1);
        let UndoDelta::PixelPatch(patch) = &tx.deltas[0] else {
            panic!("expected PixelPatch delta");
        };
        assert_eq!(patch.layer_id, 7);
        assert_ne!(patch.before, patch.after);

        apply_rgba_patch(&mut dst, w, patch.rect, &patch.before);
        assert!(dst.iter().all(|&b| b == 0));
    }

    #[test]
    fn pattern_stamp_respects_selection_and_alpha_lock() {
        let (w, h) = (32u32, 32u32);
        let tile = solid_tile([255, 100, 50, 255]);

        // 1) Selection clipping: only [16..32, 16..32) selected
        let mut dst_sel = vec![0u8; (w * h * 4) as usize];
        let mut sel = SelectionMask::new_empty(w, h);
        sel.apply_rect(
            PixelRect {
                x0: 16,
                y0: 16,
                x1: 32,
                y1: 32,
            },
            SelectionOp::Replace,
        );
        let params_sel = PatternStampParams {
            size: 16.0,
            hardness: 1.0,
            opacity: 1.0,
            flow: 1.0,
            spacing: 0.25,
            aligned: true,
            scale_pct: 100.0,
            alpha_lock: false,
        };
        let mut sess_sel =
            PatternStampSession::begin(1, w, h, params_sel, tile.clone(), (0, 0), &dst_sel);
        let dirty_sel = sess_sel
            .stamp_segment((8.0, 20.0), (24.0, 20.0), &mut dst_sel, Some(&sel))
            .expect("selection stroke should paint inside selection");
        assert!(dirty_sel.x0 >= 16);
        assert!(dirty_sel.y0 >= 16);

        let outside_off = (20 * w as usize + 12) * 4;
        assert_eq!(&dst_sel[outside_off..outside_off + 4], &[0, 0, 0, 0]);
        let inside_off = (20 * w as usize + 20) * 4;
        assert_eq!(&dst_sel[inside_off..inside_off + 4], &[255, 100, 50, 255]);

        // 2) Alpha lock: left half transparent, right half opaque white
        let mut dst_lock = vec![0u8; (w * h * 4) as usize];
        for y in 0..h {
            for x in 16..w {
                let off = (y * w + x) as usize * 4;
                dst_lock[off..off + 4].copy_from_slice(&[255, 255, 255, 255]);
            }
        }
        let params_lock = PatternStampParams {
            size: 16.0,
            hardness: 1.0,
            opacity: 1.0,
            flow: 1.0,
            spacing: 0.25,
            aligned: true,
            scale_pct: 100.0,
            alpha_lock: true,
        };
        let mut sess_lock =
            PatternStampSession::begin(2, w, h, params_lock, tile, (0, 0), &dst_lock);
        let dirty_lock = sess_lock
            .stamp_segment((10.0, 16.0), (22.0, 16.0), &mut dst_lock, None)
            .expect("alpha lock stroke should modify opaque half");
        assert!(dirty_lock.x0 >= 16);

        let left_off = (16 * w as usize + 12) * 4;
        assert_eq!(&dst_lock[left_off..left_off + 4], &[0, 0, 0, 0]);
        let right_off = (16 * w as usize + 20) * 4;
        assert_eq!(&dst_lock[right_off..right_off + 4], &[255, 100, 50, 255]);
    }

    #[test]
    fn pattern_stamp_scale_and_opacity_flow() {
        let (w, h) = (32u32, 32u32);
        let mut dst = vec![0u8; (w * h * 4) as usize];
        let tile = checker_tile([200, 200, 200, 255], [200, 200, 200, 255]);
        let params = PatternStampParams {
            size: 10.0,
            hardness: 1.0,
            opacity: 0.5,
            flow: 0.5,
            spacing: 0.25,
            aligned: false,
            scale_pct: 200.0,
            alpha_lock: false,
        };

        let mut sess = PatternStampSession::begin(3, w, h, params, tile, (0, 0), &dst);
        sess.stamp_segment((16.0, 16.0), (16.0, 16.0), &mut dst, None);
        let off = (16 * w as usize + 16) * 4;
        let alpha = dst[off + 3];
        // Single dab with opacity 0.5 * flow 0.5 => ~64 alpha (0.25 * 255).
        assert!((alpha as i32 - 64).abs() <= 2, "unexpected alpha {alpha}");
        assert!(sess.finish(&dst).is_some());
    }

    #[test]
    fn spot_healing_removes_red_blemish_on_uniform_gray_and_returns_history() {
        let (w, h) = (64u32, 64u32);
        let mut dst = vec![0u8; (w * h * 4) as usize];
        for y in 0..h {
            for x in 0..w {
                let off = (y * w + x) as usize * 4;
                let dist = (x as f32 - 32.0).hypot(y as f32 - 32.0);
                if dist <= 3.5 {
                    dst[off..off + 4].copy_from_slice(&[255, 0, 0, 255]);
                } else {
                    dst[off..off + 4].copy_from_slice(&[128, 128, 128, 255]);
                }
            }
        }

        let params = SpotHealingParams {
            size: 14.0,
            hardness: 1.0,
            opacity: 1.0,
            alpha_lock: false,
        };
        let mut sess = SpotHealingSession::begin(9, w, h, params, &dst);
        let mask_dirty = sess.paint_mask_segment((32.0, 32.0), (32.0, 32.0));
        assert!(mask_dirty.is_some());
        assert!(sess.mask_bounds().is_some());

        // Painting mask must NOT modify `dst` yet.
        let center_off = (32 * w as usize + 32) * 4;
        assert_eq!(&dst[center_off..center_off + 4], &[255, 0, 0, 255]);

        let (dirty_opt, tx_opt) = sess.finish_and_heal(&mut dst, None);
        let dirty = dirty_opt.expect("dirty rect expected");
        let tx = tx_opt.expect("history transaction expected");
        assert_eq!(tx.label, "Spot Healing");
        assert_eq!(tx.deltas.len(), 1);
        let UndoDelta::PixelPatch(patch) = &tx.deltas[0] else {
            panic!("expected PixelPatch delta");
        };
        assert_eq!(patch.layer_id, 9);
        assert_eq!(patch.rect, dirty);

        // Red blemish should now be healed back to uniform gray [128, 128, 128, 255].
        for y in 29..=35 {
            for x in 29..=35 {
                let off = (y * w as usize + x as usize) * 4;
                assert!(
                    (dst[off] as i32 - 128).abs() <= 2
                        && (dst[off + 1] as i32 - 128).abs() <= 2
                        && (dst[off + 2] as i32 - 128).abs() <= 2
                        && dst[off + 3] == 255,
                    "pixel ({x}, {y}) not healed to gray: {:?}",
                    &dst[off..off + 4]
                );
            }
        }
    }

    #[test]
    fn spot_healing_respects_selection_and_alpha_lock() {
        let (w, h) = (48u32, 48u32);
        let mut dst = vec![0u8; (w * h * 4) as usize];
        for y in 0..h {
            for x in 0..w {
                let off = (y * w + x) as usize * 4;
                if x < 24 {
                    dst[off..off + 4].copy_from_slice(&[0, 0, 0, 0]);
                } else if (x as i32 - 26).abs() <= 2 && (y as i32 - 24).abs() <= 2 {
                    dst[off..off + 4].copy_from_slice(&[240, 20, 20, 255]);
                } else {
                    dst[off..off + 4].copy_from_slice(&[140, 140, 140, 255]);
                }
            }
        }

        let mut sel = SelectionMask::new_empty(w, h);
        sel.apply_rect(
            PixelRect {
                x0: 20,
                y0: 16,
                x1: 40,
                y1: 32,
            },
            SelectionOp::Replace,
        );

        let params = SpotHealingParams {
            size: 16.0,
            hardness: 1.0,
            opacity: 1.0,
            alpha_lock: true,
        };
        let mut sess = SpotHealingSession::begin(5, w, h, params, &dst);
        sess.paint_mask_segment((24.0, 24.0), (27.0, 24.0));
        let (dirty, tx) = sess.finish_and_heal(&mut dst, Some(&sel));
        assert!(dirty.is_some());
        assert!(tx.is_some());

        // Transparent half remains untouched under alpha_lock.
        let trans_off = (24 * w as usize + 22) * 4;
        assert_eq!(&dst[trans_off..trans_off + 4], &[0, 0, 0, 0]);
        // Blemish inside opaque + selected region should be healed toward gray.
        let blemish_off = (24 * w as usize + 26) * 4;
        assert!(dst[blemish_off] < 180 && dst[blemish_off + 1] > 100);
        assert_eq!(dst[blemish_off + 3], 255);
    }

    #[test]
    fn spot_healing_transfers_subtle_texture_on_patterned_background() {
        let (w, h) = (64u32, 64u32);
        let mut dst = vec![0u8; (w * h * 4) as usize];
        for y in 0..h {
            for x in 0..w {
                let off = (y * w + x) as usize * 4;
                let dist = (x as f32 - 32.0).hypot(y as f32 - 32.0);
                if dist <= 3.0 {
                    dst[off..off + 4].copy_from_slice(&[255, 0, 0, 255]);
                } else {
                    let grain = if (x + y) % 2 == 0 { 138 } else { 118 };
                    dst[off..off + 4].copy_from_slice(&[grain, grain, grain, 255]);
                }
            }
        }

        let params = SpotHealingParams {
            size: 12.0,
            hardness: 1.0,
            opacity: 1.0,
            alpha_lock: false,
        };
        let mut sess = SpotHealingSession::begin(11, w, h, params, &dst);
        sess.paint_mask_segment((32.0, 32.0), (32.0, 32.0));
        let (dirty, tx) = sess.finish_and_heal(&mut dst, None);
        assert!(dirty.is_some());
        assert!(tx.is_some());

        let mut min_luma = 255u8;
        let mut max_luma = 0u8;
        for y in 30..=34 {
            for x in 30..=34 {
                let off = (y * w as usize + x as usize) * 4;
                // Red channel should no longer be bright red.
                assert!((dst[off] as i32 - dst[off + 1] as i32).abs() <= 8);
                min_luma = min_luma.min(dst[off]);
                max_luma = max_luma.max(dst[off]);
            }
        }
        // Subtle texture transfer preserves local contrast instead of a completely flat fill.
        assert!(
            max_luma > min_luma + 3,
            "expected preserved micro-texture, got min={min_luma} max={max_luma}"
        );
    }
}
