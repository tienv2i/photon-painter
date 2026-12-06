//! Tier 1 Smart Selection Algorithms (`0%` GUI / `egui` dependencies):
//! - **Quick Selection**: brush-seeded bounded BFS flood-fill with local gradient edge barrier.
//! - **Magnetic Lasso**: Sobel 3×3 edge-magnitude map with anchor snapping and bounded
//!   Dijkstra livewire path tracing.

use std::cmp::Ordering;
use std::collections::{BinaryHeap, VecDeque};
use std::f32::consts::SQRT_2;

use crate::engine::selection::SelectionMask;
use crate::engine::surface::PixelRect;

// ---------------------------------------------------------------------------
// 1. Quick Selection Brush
// ---------------------------------------------------------------------------

/// Parameters controlling a single Quick Selection brush dab.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct QuickSelectParams {
    /// Brush radius in canvas pixels (default `18.0`).
    pub radius: f32,
    /// Color tolerance in `1.0..=100.0` (default `24.0`).
    pub tolerance: f32,
    /// Edge-stopping gradient barrier sensitivity in `0.0..=1.0` (default `0.5`).
    pub edge_sensitivity: f32,
    /// `false` = add matched region to selection, `true` = subtract from selection.
    pub subtract: bool,
}

impl Default for QuickSelectParams {
    fn default() -> Self {
        Self {
            radius: 18.0,
            tolerance: 24.0,
            edge_sensitivity: 0.5,
            subtract: false,
        }
    }
}

#[inline]
fn sample_rgba_f32(rgba: &[u8], width: u32, x: u32, y: u32) -> [f32; 4] {
    let off = ((y as usize) * (width as usize) + (x as usize)) * 4;
    [
        rgba[off] as f32,
        rgba[off + 1] as f32,
        rgba[off + 2] as f32,
        rgba[off + 3] as f32,
    ]
}

/// Perceptually balanced RGBA distance scaled to `0.0..=255.0`.
#[inline]
fn color_distance_f32(a: [f32; 4], b: [f32; 4]) -> f32 {
    let dr = a[0] - b[0];
    let dg = a[1] - b[1];
    let db = a[2] - b[2];
    let da = (a[3] - b[3]).abs();
    ((dr * dr + dg * dg + db * db) / 3.0).sqrt().max(da)
}

struct DabState<'a> {
    width: usize,
    bx0: u32,
    by0: u32,
    lw: usize,
    target_val: u8,
    visited: Vec<bool>,
    mask_buf: &'a mut [u8],
    queue: VecDeque<(u32, u32)>,
    min_x: u32,
    min_y: u32,
    max_x: u32,
    max_y: u32,
    changed: bool,
}

impl DabState<'_> {
    #[inline]
    fn is_visited(&self, px: u32, py: u32) -> bool {
        let lidx = (py - self.by0) as usize * self.lw + (px - self.bx0) as usize;
        self.visited[lidx]
    }

    #[inline]
    fn accept(&mut self, px: u32, py: u32) {
        let lidx = (py - self.by0) as usize * self.lw + (px - self.bx0) as usize;
        if self.visited[lidx] {
            return;
        }
        self.visited[lidx] = true;
        self.queue.push_back((px, py));

        let gidx = (py as usize) * self.width + (px as usize);
        if self.mask_buf[gidx] != self.target_val {
            self.mask_buf[gidx] = self.target_val;
            self.min_x = self.min_x.min(px);
            self.min_y = self.min_y.min(py);
            self.max_x = self.max_x.max(px + 1);
            self.max_y = self.max_y.max(py + 1);
            self.changed = true;
        }
    }
}

/// Apply one Quick Selection brush dab centered at `(cx, cy)` onto `mask`.
///
/// Samples the mean RGBA inside the brush disk `(cx, cy, params.radius)` as the seed
/// color, then runs a bounded local BFS flood-fill up to `max(radius * 4.5, 96.0)` pixels
/// so interactive strokes remain fast on 4K surfaces.
///
/// Returns `Some(dirty_rect)` when at least one pixel in `mask` changed.
pub fn apply_quick_select_dab(
    rgba: &[u8],
    width: u32,
    height: u32,
    cx: f32,
    cy: f32,
    params: QuickSelectParams,
    mask: &mut SelectionMask,
) -> Option<PixelRect> {
    if width == 0 || height == 0 || !cx.is_finite() || !cy.is_finite() {
        return None;
    }
    let expected_len = (width as usize)
        .checked_mul(height as usize)?
        .checked_mul(4)?;
    if rgba.len() != expected_len || mask.width() != width || mask.height() != height {
        return None;
    }

    let radius = if params.radius.is_finite() {
        params.radius.max(0.5)
    } else {
        18.0
    };
    let tolerance = if params.tolerance.is_finite() {
        params.tolerance.clamp(1.0, 100.0)
    } else {
        24.0
    };
    let edge_sensitivity = if params.edge_sensitivity.is_finite() {
        params.edge_sensitivity.clamp(0.0, 1.0)
    } else {
        0.5
    };

    let rx0 = ((cx - radius).floor() as i32).clamp(0, width as i32) as u32;
    let rx1 = ((cx + radius).ceil() as i32).clamp(0, width as i32) as u32;
    let ry0 = ((cy - radius).floor() as i32).clamp(0, height as i32) as u32;
    let ry1 = ((cy + radius).ceil() as i32).clamp(0, height as i32) as u32;
    if rx0 >= rx1 || ry0 >= ry1 {
        return None;
    }

    let r2 = radius * radius;
    let mut disk_pixels: Vec<(u32, u32)> = Vec::new();
    let mut sum = [0.0f64; 4];

    for y in ry0..ry1 {
        let dy = (y as f32 + 0.5) - cy;
        let dy2 = dy * dy;
        for x in rx0..rx1 {
            let dx = (x as f32 + 0.5) - cx;
            if dx * dx + dy2 <= r2 {
                let px = sample_rgba_f32(rgba, width, x, y);
                sum[0] += px[0] as f64;
                sum[1] += px[1] as f64;
                sum[2] += px[2] as f64;
                sum[3] += px[3] as f64;
                disk_pixels.push((x, y));
            }
        }
    }

    if disk_pixels.is_empty() {
        let fx = (cx.floor() as i32).clamp(rx0 as i32, (rx1 - 1) as i32) as u32;
        let fy = (cy.floor() as i32).clamp(ry0 as i32, (ry1 - 1) as i32) as u32;
        let px = sample_rgba_f32(rgba, width, fx, fy);
        sum = [px[0] as f64, px[1] as f64, px[2] as f64, px[3] as f64];
        disk_pixels.push((fx, fy));
    }

    let count = disk_pixels.len() as f64;
    let seed_mean = [
        (sum[0] / count) as f32,
        (sum[1] / count) as f32,
        (sum[2] / count) as f32,
        (sum[3] / count) as f32,
    ];

    let seed_limit = tolerance * 2.55;
    let parent_limit = tolerance * 3.0;
    let edge_limit = (1.0 - edge_sensitivity * 0.7) * tolerance * 3.2 + 12.0;

    let search_radius = (radius * 4.5).max(96.0);
    let search_r2 = search_radius * search_radius;
    let bx0 = ((cx - search_radius).floor() as i32).clamp(0, width as i32) as u32;
    let bx1 = ((cx + search_radius).ceil() as i32).clamp(0, width as i32) as u32;
    let by0 = ((cy - search_radius).floor() as i32).clamp(0, height as i32) as u32;
    let by1 = ((cy + search_radius).ceil() as i32).clamp(0, height as i32) as u32;
    if bx0 >= bx1 || by0 >= by1 {
        return None;
    }

    let lw = (bx1 - bx0) as usize;
    let lh = (by1 - by0) as usize;
    let prev_bounds = mask.bounds();
    let target_val: u8 = if params.subtract { 0 } else { 255 };

    let mut state = DabState {
        width: width as usize,
        bx0,
        by0,
        lw,
        target_val,
        visited: vec![false; lw * lh],
        mask_buf: mask.raw_mask_mut(),
        queue: VecDeque::with_capacity(disk_pixels.len().max(256)),
        min_x: u32::MAX,
        min_y: u32::MAX,
        max_x: 0,
        max_y: 0,
        changed: false,
    };

    for &(px, py) in &disk_pixels {
        if color_distance_f32(sample_rgba_f32(rgba, width, px, py), seed_mean) <= seed_limit {
            state.accept(px, py);
        }
    }

    // If the brush straddled contrasting halves so no pixel matched the blended mean,
    // fall back to seeding the disk pixel closest to the mean color.
    if state.queue.is_empty()
        && let Some(&(best_x, best_y)) = disk_pixels.iter().min_by(|&&(ax, ay), &&(bx, by)| {
            let da = color_distance_f32(sample_rgba_f32(rgba, width, ax, ay), seed_mean);
            let db = color_distance_f32(sample_rgba_f32(rgba, width, bx, by), seed_mean);
            da.total_cmp(&db)
        })
    {
        state.accept(best_x, best_y);
    }

    while let Some((x, y)) = state.queue.pop_front() {
        let parent_px = sample_rgba_f32(rgba, width, x, y);
        let neighbors = [
            (x.wrapping_sub(1), y, x > bx0),
            (x + 1, y, x + 1 < bx1),
            (x, y.wrapping_sub(1), y > by0),
            (x, y + 1, y + 1 < by1),
        ];
        for (nx, ny, valid) in neighbors {
            if !valid || state.is_visited(nx, ny) {
                continue;
            }
            let dx = (nx as f32 + 0.5) - cx;
            let dy = (ny as f32 + 0.5) - cy;
            if dx * dx + dy * dy > search_r2 {
                continue;
            }
            let nbr_px = sample_rgba_f32(rgba, width, nx, ny);
            if color_distance_f32(nbr_px, seed_mean) > seed_limit {
                continue;
            }
            let grad = color_distance_f32(parent_px, nbr_px);
            if grad <= parent_limit && grad <= edge_limit {
                state.accept(nx, ny);
            }
        }
    }

    if !state.changed {
        return None;
    }

    let dirty_rect = PixelRect {
        x0: state.min_x,
        y0: state.min_y,
        x1: state.max_x,
        y1: state.max_y,
    };
    mask.rebuild_cache_in_rect(PixelRect::union_opt(prev_bounds, Some(dirty_rect)));
    Some(dirty_rect)
}

// ---------------------------------------------------------------------------
// 2. Magnetic Lasso (Sobel Edge Map + Snap + Livewire Dijkstra)
// ---------------------------------------------------------------------------

/// Precomputed normalized Sobel 3×3 gradient magnitude map (`0.0..=1.0`) for Magnetic Lasso.
#[derive(Debug, Clone)]
pub struct SobelEdgeMap {
    width: u32,
    height: u32,
    magnitude: Vec<f32>,
}

#[inline]
fn sample_px_luma(rgba: &[u8], width: u32, height: u32, x: i32, y: i32) -> [f32; 5] {
    let cx = x.clamp(0, width as i32 - 1) as usize;
    let cy = y.clamp(0, height as i32 - 1) as usize;
    let off = (cy * (width as usize) + cx) * 4;
    let r = rgba[off] as f32 / 255.0;
    let g = rgba[off + 1] as f32 / 255.0;
    let b = rgba[off + 2] as f32 / 255.0;
    let a = rgba[off + 3] as f32 / 255.0;
    let luma = 0.2126 * r + 0.7152 * g + 0.0722 * b;
    [r, g, b, a, luma]
}

#[derive(Copy, Clone, PartialEq)]
struct LivewireNode {
    cost: f32,
    idx: u32,
}

impl Eq for LivewireNode {}

impl Ord for LivewireNode {
    fn cmp(&self, other: &Self) -> Ordering {
        // Min-heap ordering by reversing `total_cmp`.
        other.cost.total_cmp(&self.cost)
    }
}

impl PartialOrd for LivewireNode {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

#[inline]
fn point_to_segment_dist(p: (f32, f32), a: (f32, f32), b: (f32, f32)) -> f32 {
    let vx = b.0 - a.0;
    let vy = b.1 - a.1;
    let len_sq = vx * vx + vy * vy;
    if len_sq <= 1e-10 {
        return (p.0 - a.0).hypot(p.1 - a.1);
    }
    let t = (((p.0 - a.0) * vx + (p.1 - a.1) * vy) / len_sq).clamp(0.0, 1.0);
    let cx = a.0 + vx * t;
    let cy = a.1 + vy * t;
    (p.0 - cx).hypot(p.1 - cy)
}

/// Iterative Ramer–Douglas–Peucker polyline simplification keeping endpoints fixed.
fn rdp_simplify(points: &[(f32, f32)], eps: f32) -> Vec<(f32, f32)> {
    if points.len() <= 2 {
        return points.to_vec();
    }
    let mut keep = vec![false; points.len()];
    keep[0] = true;
    keep[points.len() - 1] = true;

    let mut stack = Vec::with_capacity(32);
    stack.push((0usize, points.len() - 1));

    while let Some((first, last)) = stack.pop() {
        if last <= first + 1 {
            continue;
        }
        let a = points[first];
        let b = points[last];
        let mut best_idx = None;
        let mut best_dist = eps;
        for (idx, &p) in points.iter().enumerate().take(last).skip(first + 1) {
            let d = point_to_segment_dist(p, a, b);
            if d > best_dist {
                best_dist = d;
                best_idx = Some(idx);
            }
        }
        if let Some(split) = best_idx {
            keep[split] = true;
            stack.push((first, split));
            stack.push((split, last));
        }
    }

    points
        .iter()
        .zip(keep.iter())
        .filter_map(|(&pt, &k)| k.then_some(pt))
        .collect()
}

impl SobelEdgeMap {
    /// Compute a Sobel 3×3 gradient magnitude map combining Rec.709 luma gradient and
    /// maximum RGBA channel gradient, normalized to `0.0..=1.0`.
    pub fn from_rgba(rgba: &[u8], width: u32, height: u32) -> Self {
        let len = (width as usize).saturating_mul(height as usize);
        let mut magnitude = vec![0.0f32; len];
        if width == 0 || height == 0 || rgba.len() != len.saturating_mul(4) {
            return Self {
                width,
                height,
                magnitude,
            };
        }

        let w_i = width as i32;
        let h_i = height as i32;
        let w_u = width as usize;

        for y in 0..h_i {
            let row_off = (y as usize) * w_u;
            for x in 0..w_i {
                let p00 = sample_px_luma(rgba, width, height, x - 1, y - 1);
                let p10 = sample_px_luma(rgba, width, height, x, y - 1);
                let p20 = sample_px_luma(rgba, width, height, x + 1, y - 1);
                let p01 = sample_px_luma(rgba, width, height, x - 1, y);
                let p21 = sample_px_luma(rgba, width, height, x + 1, y);
                let p02 = sample_px_luma(rgba, width, height, x - 1, y + 1);
                let p12 = sample_px_luma(rgba, width, height, x, y + 1);
                let p22 = sample_px_luma(rgba, width, height, x + 1, y + 1);

                let mut luma_mag = 0.0f32;
                let mut max_chan_mag = 0.0f32;
                for c in 0..5 {
                    let gx = -p00[c] + p20[c] - 2.0 * p01[c] + 2.0 * p21[c] - p02[c] + p22[c];
                    let gy = -p00[c] - 2.0 * p10[c] - p20[c] + p02[c] + 2.0 * p12[c] + p22[c];
                    let g = (gx * gx + gy * gy).sqrt() * 0.25;
                    if c == 4 {
                        luma_mag = g;
                    } else {
                        max_chan_mag = max_chan_mag.max(g);
                    }
                }

                magnitude[row_off + x as usize] =
                    (0.4 * luma_mag + 0.6 * max_chan_mag).clamp(0.0, 1.0);
            }
        }

        Self {
            width,
            height,
            magnitude,
        }
    }

    pub fn width(&self) -> u32 {
        self.width
    }

    pub fn height(&self) -> u32 {
        self.height
    }

    pub fn magnitude(&self) -> &[f32] {
        &self.magnitude
    }

    #[inline]
    pub fn magnitude_at(&self, x: u32, y: u32) -> f32 {
        if x >= self.width || y >= self.height {
            return 0.0;
        }
        self.magnitude[(y as usize) * (self.width as usize) + (x as usize)]
    }

    /// Snap `(x, y)` to the strongest nearby edge pixel within `search_radius` (clamped `1..=32`)
    /// maximizing `magnitude - 0.15 * (dist / search_radius)`.
    ///
    /// Returns `(x, y)` unchanged when the maximum local edge magnitude is below
    /// `contrast_threshold`.
    pub fn snap_point(
        &self,
        x: f32,
        y: f32,
        search_radius: i32,
        contrast_threshold: f32,
    ) -> (f32, f32) {
        if self.width == 0 || self.height == 0 || !x.is_finite() || !y.is_finite() {
            return (x, y);
        }

        let r = search_radius.clamp(1, 32);
        let r_f = r as f32;
        let thresh = if contrast_threshold.is_finite() {
            contrast_threshold.clamp(0.0, 1.0)
        } else {
            0.1
        };

        let cx = x.floor() as i32;
        let cy = y.floor() as i32;
        let x0 = (cx - r).max(0);
        let x1 = (cx + r).min(self.width as i32 - 1);
        let y0 = (cy - r).max(0);
        let y1 = (cy + r).min(self.height as i32 - 1);
        if x0 > x1 || y0 > y1 {
            return (x, y);
        }

        let mut max_mag = 0.0f32;
        let mut best_score = f32::NEG_INFINITY;
        let mut best_px = cx.clamp(x0, x1);
        let mut best_py = cy.clamp(y0, y1);
        let w_u = self.width as usize;

        for py in y0..=y1 {
            let dy = (py as f32 + 0.5) - y;
            let row_off = (py as usize) * w_u;
            for px in x0..=x1 {
                let dx = (px as f32 + 0.5) - x;
                let dist = dx.hypot(dy);
                if dist > r_f + 0.5 {
                    continue;
                }
                let mag = self.magnitude[row_off + px as usize];
                max_mag = max_mag.max(mag);
                let score = mag - 0.15 * (dist / r_f);
                if score > best_score {
                    best_score = score;
                    best_px = px;
                    best_py = py;
                }
            }
        }

        if max_mag < thresh {
            (x, y)
        } else {
            (best_px as f32 + 0.5, best_py as f32 + 0.5)
        }
    }

    /// Trace an edge-hugging polyline from `start` to `end` via bounded Dijkstra livewire
    /// inside the bounding box of `start..end` padded by `corridor_width`.
    ///
    /// Caps the search grid at `256×256` (downsampling larger spans up to `16×`, or falling
    /// back to a straight line if even larger) and returns a simplified polyline.
    pub fn trace_segment(
        &self,
        start: (f32, f32),
        end: (f32, f32),
        corridor_width: i32,
    ) -> Vec<(f32, f32)> {
        if self.width == 0
            || self.height == 0
            || !start.0.is_finite()
            || !start.1.is_finite()
            || !end.0.is_finite()
            || !end.1.is_finite()
        {
            return vec![start, end];
        }
        if (start.0 - end.0).hypot(start.1 - end.1) <= 1e-4 {
            return vec![start];
        }

        let w_i = self.width as i32;
        let h_i = self.height as i32;
        let sx = (start.0.floor() as i32).clamp(0, w_i - 1);
        let sy = (start.1.floor() as i32).clamp(0, h_i - 1);
        let ex = (end.0.floor() as i32).clamp(0, w_i - 1);
        let ey = (end.1.floor() as i32).clamp(0, h_i - 1);
        if sx == ex && sy == ey {
            return vec![start, end];
        }

        let pad = corridor_width.clamp(2, 128);
        let x0 = sx.min(ex).saturating_sub(pad).clamp(0, w_i - 1) as u32;
        let y0 = sy.min(ey).saturating_sub(pad).clamp(0, h_i - 1) as u32;
        let x1 = (sx.max(ex).saturating_add(pad) + 1).clamp(0, w_i) as u32;
        let y1 = (sy.max(ey).saturating_add(pad) + 1).clamp(0, h_i) as u32;

        let box_w = x1.saturating_sub(x0);
        let box_h = y1.saturating_sub(y0);
        if box_w == 0 || box_h == 0 {
            return vec![start, end];
        }

        const MAX_GRID_DIM: u32 = 256;
        let step = box_w.max(box_h).div_ceil(MAX_GRID_DIM).max(1);
        if step > 16 {
            return vec![start, end];
        }

        let gw = box_w.div_ceil(step) as usize;
        let gh = box_h.div_ceil(step) as usize;
        let grid_len = gw * gh;

        let gsx = (((sx as u32) - x0) / step).min(gw as u32 - 1) as usize;
        let gsy = (((sy as u32) - y0) / step).min(gh as u32 - 1) as usize;
        let gex = (((ex as u32) - x0) / step).min(gw as u32 - 1) as usize;
        let gey = (((ey as u32) - y0) / step).min(gh as u32 - 1) as usize;

        if gsx == gex && gsy == gey {
            return vec![start, end];
        }

        // Pre-sample grid cell edge magnitudes (max within each step×step block).
        let mut cell_mag = vec![0.0f32; grid_len];
        let w_u = self.width as usize;
        if step == 1 {
            for gy in 0..gh {
                let src_row = (y0 as usize + gy) * w_u + x0 as usize;
                let dst_row = gy * gw;
                cell_mag[dst_row..dst_row + gw]
                    .copy_from_slice(&self.magnitude[src_row..src_row + gw]);
            }
        } else {
            for gy in 0..gh {
                let py0 = y0 + (gy as u32) * step;
                let py1 = (py0 + step).min(y1);
                for gx in 0..gw {
                    let px0 = x0 + (gx as u32) * step;
                    let px1 = (px0 + step).min(x1);
                    let mut best = 0.0f32;
                    for py in py0..py1 {
                        let row = (py as usize) * w_u;
                        for px in px0..px1 {
                            best = best.max(self.magnitude[row + px as usize]);
                        }
                    }
                    cell_mag[gy * gw + gx] = best;
                }
            }
        }

        let start_idx = gsy * gw + gsx;
        let goal_idx = gey * gw + gex;

        let mut dist_map = vec![f32::INFINITY; grid_len];
        let mut parent = vec![u32::MAX; grid_len];
        let mut heap = BinaryHeap::with_capacity(gw.max(gh) * 4);

        dist_map[start_idx] = 0.0;
        heap.push(LivewireNode {
            cost: 0.0,
            idx: start_idx as u32,
        });

        const DIRS: [(i32, i32, f32); 8] = [
            (-1, 0, 1.0),
            (1, 0, 1.0),
            (0, -1, 1.0),
            (0, 1, 1.0),
            (-1, -1, SQRT_2),
            (1, -1, SQRT_2),
            (-1, 1, SQRT_2),
            (1, 1, SQRT_2),
        ];

        while let Some(LivewireNode { cost, idx }) = heap.pop() {
            let idx_u = idx as usize;
            if idx_u == goal_idx {
                break;
            }
            if cost > dist_map[idx_u] {
                continue;
            }
            let cx = (idx_u % gw) as i32;
            let cy = (idx_u / gw) as i32;

            for &(dx, dy, step_dist) in &DIRS {
                let nx = cx + dx;
                let ny = cy + dy;
                if nx < 0 || ny < 0 || nx >= gw as i32 || ny >= gh as i32 {
                    continue;
                }
                let nidx = (ny as usize) * gw + (nx as usize);
                let edge_mag = cell_mag[nidx];
                let step_cost = step_dist * (1.0 / (0.08 + edge_mag * 12.0));
                let next_cost = cost + step_cost;
                if next_cost < dist_map[nidx] {
                    dist_map[nidx] = next_cost;
                    parent[nidx] = idx;
                    heap.push(LivewireNode {
                        cost: next_cost,
                        idx: nidx as u32,
                    });
                }
            }
        }

        if parent[goal_idx] == u32::MAX {
            return vec![start, end];
        }

        let mut rev_indices = Vec::with_capacity(gw + gh);
        let mut cur = goal_idx;
        rev_indices.push(cur);
        while cur != start_idx {
            let p = parent[cur];
            if p == u32::MAX {
                return vec![start, end];
            }
            cur = p as usize;
            rev_indices.push(cur);
        }
        rev_indices.reverse();

        let half_step = step as f32 * 0.5;
        let mut raw_pts: Vec<(f32, f32)> = Vec::with_capacity(rev_indices.len());
        for (i, &gidx) in rev_indices.iter().enumerate() {
            if i == 0 {
                raw_pts.push(start);
            } else if i + 1 == rev_indices.len() {
                raw_pts.push(end);
            } else {
                let gx = (gidx % gw) as u32;
                let gy = (gidx / gw) as u32;
                let px = (x0 + gx * step) as f32 + half_step;
                let py = (y0 + gy * step) as f32 + half_step;
                raw_pts.push((px, py));
            }
        }

        rdp_simplify(&raw_pts, 0.75)
    }
}

// ---------------------------------------------------------------------------
// 3. Color Range Selection & Mask Transform
// ---------------------------------------------------------------------------

/// Parameters for Color Range selection mask generation.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ColorRangeParams {
    /// Target RGB color to match.
    pub target_rgb: [u8; 3],
    /// Tolerance/falloff fuzziness in `0..=200` (default `40`).
    pub fuzziness: u8,
    /// When `true`, invert the resulting selection mask (`255 - val`).
    pub invert: bool,
    /// When `true`, attenuate selection weight by Euclidean distance from `sample_center`.
    pub localized: bool,
    /// Sample origin `[x, y]` in canvas pixel coordinates for localized falloff.
    pub sample_center: [f32; 2],
    /// Maximum radius in canvas pixels when `localized` is enabled (default `200.0`).
    pub range_radius: f32,
}

impl Default for ColorRangeParams {
    fn default() -> Self {
        Self {
            target_rgb: [0, 0, 0],
            fuzziness: 40,
            invert: false,
            localized: false,
            sample_center: [0.0, 0.0],
            range_radius: 200.0,
        }
    }
}

/// Build a soft [`SelectionMask`] matching `params.target_rgb` across an RGBA8 buffer.
pub fn build_color_range_mask(
    rgba: &[u8],
    width: u32,
    height: u32,
    params: &ColorRangeParams,
) -> SelectionMask {
    let mut mask = SelectionMask::new_empty(width, height);
    if width == 0 || height == 0 {
        return mask;
    }
    let Some(expected_len) = (width as usize)
        .checked_mul(height as usize)
        .and_then(|n| n.checked_mul(4))
    else {
        return mask;
    };
    if rgba.len() != expected_len {
        return mask;
    }

    let tr = params.target_rgb[0] as f32;
    let tg = params.target_rgb[1] as f32;
    let tb = params.target_rgb[2] as f32;
    let fuzz = params.fuzziness as f32;
    let inner = fuzz * 0.5;
    let outer = fuzz * 1.5;
    let localized = params.localized && params.range_radius > 0.0;
    let inv_radius = if localized {
        1.0 / params.range_radius
    } else {
        0.0
    };

    let w = width as usize;
    let raw = mask.raw_mask_mut();
    for y in 0..height {
        let row_px = (y as usize) * w;
        let dy = y as f32 - params.sample_center[1];
        for x in 0..width {
            let idx = row_px + x as usize;
            let off = idx * 4;
            let mut byte = if rgba[off + 3] == 0 {
                0u8
            } else {
                let dr = rgba[off] as f32 - tr;
                let dg = rgba[off + 1] as f32 - tg;
                let db = rgba[off + 2] as f32 - tb;
                let d = ((dr * dr + dg * dg + db * db) / 3.0).sqrt();
                let mut val = if params.fuzziness == 0 {
                    if d <= 0.5 { 255.0 } else { 0.0 }
                } else if d <= inner {
                    255.0
                } else if d >= outer {
                    0.0
                } else {
                    255.0 * (1.0 - (d - inner) / (outer - inner))
                };
                if localized && val > 0.0 {
                    let dist = (x as f32 - params.sample_center[0]).hypot(dy);
                    val *= (1.0 - dist * inv_radius).clamp(0.0, 1.0);
                }
                val.round().clamp(0.0, 255.0) as u8
            };
            if params.invert {
                byte = 255 - byte;
            }
            raw[idx] = byte;
        }
    }

    mask.rebuild_cache();
    mask
}

#[inline]
fn sample_patch_mask(
    src: &[u8],
    canvas_w: usize,
    rect: PixelRect,
    sx: f32,
    sy: f32,
    filter: painter_protocol::ResampleFilter,
) -> u8 {
    let pw = rect.width() as i32;
    let ph = rect.height() as i32;
    if filter == painter_protocol::ResampleFilter::Nearest {
        let ix = (sx.floor() as i32).clamp(0, pw - 1) as usize + rect.x0 as usize;
        let iy = (sy.floor() as i32).clamp(0, ph - 1) as usize + rect.y0 as usize;
        return src[iy * canvas_w + ix];
    }

    let fx = sx - 0.5;
    let fy = sy - 0.5;
    let x0 = fx.floor() as i32;
    let y0 = fy.floor() as i32;
    let tx = fx - x0 as f32;
    let ty = fy - y0 as f32;

    let ix0 = x0.clamp(0, pw - 1) as usize + rect.x0 as usize;
    let ix1 = (x0 + 1).clamp(0, pw - 1) as usize + rect.x0 as usize;
    let iy0 = y0.clamp(0, ph - 1) as usize + rect.y0 as usize;
    let iy1 = (y0 + 1).clamp(0, ph - 1) as usize + rect.y0 as usize;

    let v00 = src[iy0 * canvas_w + ix0] as f32;
    let v10 = src[iy0 * canvas_w + ix1] as f32;
    let v01 = src[iy1 * canvas_w + ix0] as f32;
    let v11 = src[iy1 * canvas_w + ix1] as f32;

    let v = v00 * (1.0 - tx) * (1.0 - ty)
        + v10 * tx * (1.0 - ty)
        + v01 * (1.0 - tx) * ty
        + v11 * tx * ty;
    v.round().clamp(0.0, 255.0) as u8
}

/// Apply a [`crate::engine::transform::Transform2D`] to a [`SelectionMask`]'s active bounds patch
/// and return a new [`SelectionMask`] of the same canvas dimensions with rebuilt cache.
pub fn transform_selection_mask(
    mask: &SelectionMask,
    xform: &crate::engine::transform::Transform2D,
    filter: painter_protocol::ResampleFilter,
) -> SelectionMask {
    let w = mask.width();
    let h = mask.height();
    if mask.is_empty() || w == 0 || h == 0 {
        return SelectionMask::new_empty(w, h);
    }
    let Some(rect) = mask.bounds() else {
        return SelectionMask::new_empty(w, h);
    };
    let pw = rect.width();
    let ph = rect.height();
    if pw == 0 || ph == 0 {
        return SelectionMask::new_empty(w, h);
    }

    let corners = xform.corners(pw as f32, ph as f32);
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
        w,
        h,
    );
    let mut out = SelectionMask::new_empty(w, h);
    let Some(dst_rect) = aabb else {
        return out;
    };

    let src_raw = mask.raw_mask();
    let dst_raw = out.raw_mask_mut();
    let cw = w as usize;
    let base_w = pw as f32;
    let base_h = ph as f32;

    for y in dst_rect.y0..dst_rect.y1 {
        let doc_y = y as f32 + 0.5;
        let row_base = (y as usize) * cw;
        for x in dst_rect.x0..dst_rect.x1 {
            let doc_x = x as f32 + 0.5;
            if let Some((sx, sy)) = xform.inverse_map(doc_x, doc_y, base_w, base_h) {
                dst_raw[row_base + x as usize] =
                    sample_patch_mask(src_raw, cw, rect, sx, sy, filter);
            }
        }
    }

    out.rebuild_cache_in_rect(Some(dst_rect));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_rgba(width: u32, height: u32, fill: [u8; 4]) -> Vec<u8> {
        let mut buf = vec![0u8; (width as usize) * (height as usize) * 4];
        for px in buf.as_chunks_mut::<4>().0 {
            px.copy_from_slice(&fill);
        }
        buf
    }

    fn fill_rect_rgba(
        buf: &mut [u8],
        width: u32,
        x0: u32,
        y0: u32,
        x1: u32,
        y1: u32,
        color: [u8; 4],
    ) {
        let w = width as usize;
        for y in y0..y1 {
            for x in x0..x1 {
                let off = ((y as usize) * w + (x as usize)) * 4;
                buf[off..off + 4].copy_from_slice(&color);
            }
        }
    }

    #[test]
    fn quick_select_add_fills_red_square_and_stops_at_blue_boundary() {
        let (w, h) = (64, 64);
        let mut rgba = make_rgba(w, h, [0, 0, 255, 255]); // Blue background
        fill_rect_rgba(&mut rgba, w, 16, 16, 48, 48, [255, 0, 0, 255]); // Red square

        let mut mask = SelectionMask::new_empty(w, h);
        let dirty = apply_quick_select_dab(
            &rgba,
            w,
            h,
            32.0,
            32.0,
            QuickSelectParams {
                radius: 6.0,
                tolerance: 24.0,
                edge_sensitivity: 0.5,
                subtract: false,
            },
            &mut mask,
        );

        assert_eq!(
            dirty,
            Some(PixelRect {
                x0: 16,
                y0: 16,
                x1: 48,
                y1: 48,
            })
        );
        assert_eq!(mask.bounds(), dirty);
        assert_eq!(mask.alpha_at(32, 32), 1.0);
        assert_eq!(mask.alpha_at(16, 16), 1.0);
        assert_eq!(mask.alpha_at(47, 47), 1.0);
        assert_eq!(mask.alpha_at(15, 32), 0.0);
        assert_eq!(mask.alpha_at(48, 32), 0.0);
    }

    #[test]
    fn quick_select_subtract_removes_region_cleanly() {
        let (w, h) = (64, 64);
        let mut rgba = make_rgba(w, h, [220, 220, 220, 255]);
        fill_rect_rgba(&mut rgba, w, 20, 20, 44, 44, [30, 180, 60, 255]);

        let mut mask = SelectionMask::new_empty(w, h);
        mask.select_all();

        let dirty = apply_quick_select_dab(
            &rgba,
            w,
            h,
            32.0,
            32.0,
            QuickSelectParams {
                radius: 5.0,
                tolerance: 24.0,
                edge_sensitivity: 0.5,
                subtract: true,
            },
            &mut mask,
        );

        assert_eq!(
            dirty,
            Some(PixelRect {
                x0: 20,
                y0: 20,
                x1: 44,
                y1: 44,
            })
        );
        assert_eq!(mask.alpha_at(32, 32), 0.0);
        assert_eq!(mask.alpha_at(20, 20), 0.0);
        assert_eq!(mask.alpha_at(43, 43), 0.0);
        assert_eq!(mask.alpha_at(19, 32), 1.0);
        assert_eq!(mask.alpha_at(44, 32), 1.0);
    }

    #[test]
    fn sobel_snap_point_snaps_offset_point_onto_vertical_edge() {
        let (w, h) = (64, 64);
        let mut rgba = make_rgba(w, h, [0, 0, 0, 255]);
        fill_rect_rgba(&mut rgba, w, 32, 0, 64, 64, [255, 255, 255, 255]);

        let edge_map = SobelEdgeMap::from_rgba(&rgba, w, h);

        // Slightly offset to the right of the vertical edge at x = 32.
        let (sx, sy) = edge_map.snap_point(36.0, 24.5, 10, 0.2);
        assert!(
            (sx - 32.0).abs() <= 1.0,
            "expected snapped x near edge 32, got {sx}"
        );
        assert!(
            (sy - 24.5).abs() <= 1.0,
            "expected snapped y near 24.5, got {sy}"
        );

        // Far inside flat black region should return unchanged.
        let flat = edge_map.snap_point(8.0, 24.5, 6, 0.2);
        assert_eq!(flat, (8.0, 24.5));
    }

    #[test]
    fn sobel_trace_segment_hugs_l_shaped_edge_over_flat_shortcut() {
        let (w, h) = (64, 64);
        let mut rgba = make_rgba(w, h, [20, 20, 20, 255]);
        // High-contrast white square from (16, 16) to (48, 48).
        fill_rect_rgba(&mut rgba, w, 16, 16, 48, 48, [245, 245, 245, 255]);

        let edge_map = SobelEdgeMap::from_rgba(&rgba, w, h);

        // Trace from top-left corner (16.5, 16.5) to bottom-right corner (47.5, 47.5).
        // Cutting diagonally across the interior passes through flat white pixels, whereas
        // hugging the boundary (top edge then right edge, or left edge then bottom edge)
        // stays on high-magnitude Sobel pixels.
        let poly = edge_map.trace_segment((16.5, 16.5), (47.5, 47.5), 40);
        assert!(
            poly.len() >= 3,
            "expected traced path to bend along square boundary rather than straight diagonal, got {poly:?}"
        );
        assert_eq!(poly.first().copied(), Some((16.5, 16.5)));
        assert_eq!(poly.last().copied(), Some((47.5, 47.5)));

        // Every intermediate vertex should lie near the square's perimeter (x or y near 16 or 47),
        // not cut through the flat center (32, 32).
        let center_dist = poly
            .iter()
            .map(|&(px, py)| (px - 32.0).hypot(py - 32.0))
            .fold(f32::INFINITY, f32::min);
        assert!(
            center_dist > 10.0,
            "expected path to avoid flat interior center (32, 32), min dist = {center_dist}, poly = {poly:?}"
        );
    }

    #[test]
    fn color_range_mask_exact_match_and_transparent_skip() {
        let (w, h) = (8, 8);
        let mut rgba = make_rgba(w, h, [10, 20, 30, 255]);
        fill_rect_rgba(&mut rgba, w, 2, 2, 6, 6, [200, 100, 50, 255]);
        // Transparent pixel with matching RGB should remain unselected.
        fill_rect_rgba(&mut rgba, w, 3, 3, 4, 4, [200, 100, 50, 0]);

        let params = ColorRangeParams {
            target_rgb: [200, 100, 50],
            fuzziness: 0,
            invert: false,
            localized: false,
            sample_center: [0.0, 0.0],
            range_radius: 200.0,
        };
        let mask = build_color_range_mask(&rgba, w, h, &params);
        assert_eq!(
            mask.bounds(),
            Some(PixelRect {
                x0: 2,
                y0: 2,
                x1: 6,
                y1: 6
            })
        );
        assert_eq!(mask.alpha_at(2, 2), 1.0);
        assert_eq!(mask.alpha_at(3, 3), 0.0);
        assert_eq!(mask.alpha_at(0, 0), 0.0);
    }

    #[test]
    fn color_range_mask_fuzziness_falloff() {
        let (w, h) = (3, 1);
        // Distances from [100, 100, 100]:
        // x=0: [110, 110, 110] -> d = 10 (<= inner=20 -> 255)
        // x=1: [140, 140, 140] -> d = 40 (midpoint of [20, 60] -> ~128)
        // x=2: [170, 170, 170] -> d = 70 (>= outer=60 -> 0)
        let rgba = vec![
            110, 110, 110, 255, //
            140, 140, 140, 255, //
            170, 170, 170, 255, //
        ];
        let params = ColorRangeParams {
            target_rgb: [100, 100, 100],
            fuzziness: 40,
            ..ColorRangeParams::default()
        };
        let mask = build_color_range_mask(&rgba, w, h, &params);
        assert_eq!(mask.raw_mask()[0], 255);
        assert!((mask.raw_mask()[1] as i32 - 128).abs() <= 1);
        assert_eq!(mask.raw_mask()[2], 0);
    }

    #[test]
    fn color_range_mask_localized_radius_and_invert() {
        let (w, h) = (10, 1);
        let rgba = make_rgba(w, h, [50, 120, 200, 255]);
        let params = ColorRangeParams {
            target_rgb: [50, 120, 200],
            fuzziness: 0,
            invert: false,
            localized: true,
            sample_center: [0.0, 0.0],
            range_radius: 4.0,
        };
        let mask = build_color_range_mask(&rgba, w, h, &params);
        assert_eq!(mask.raw_mask()[0], 255);
        assert_eq!(mask.raw_mask()[2], 128);
        assert_eq!(mask.raw_mask()[4], 0);
        assert_eq!(mask.raw_mask()[9], 0);

        let inv_params = ColorRangeParams {
            invert: true,
            ..params
        };
        let inv_mask = build_color_range_mask(&rgba, w, h, &inv_params);
        assert_eq!(inv_mask.raw_mask()[0], 0);
        assert_eq!(inv_mask.raw_mask()[2], 127);
        assert_eq!(inv_mask.raw_mask()[4], 255);
        assert_eq!(inv_mask.raw_mask()[9], 255);
    }

    #[test]
    fn transform_selection_mask_translation_and_scale() {
        let (w, h) = (64, 64);
        let mut mask = SelectionMask::new_empty(w, h);
        mask.apply_rect(
            PixelRect {
                x0: 16,
                y0: 16,
                x1: 32,
                y1: 32,
            },
            painter_protocol::SelectionOp::Replace,
        );

        let xform = crate::engine::transform::Transform2D {
            center_x: 36.0,
            center_y: 32.0,
            scale_x: 2.0,
            scale_y: 1.5,
            angle_rad: 0.0,
            flip_h: false,
            flip_v: false,
        };
        let transformed =
            transform_selection_mask(&mask, &xform, painter_protocol::ResampleFilter::Bilinear);
        assert_eq!(
            transformed.bounds(),
            Some(PixelRect {
                x0: 20,
                y0: 20,
                x1: 52,
                y1: 44,
            })
        );
        assert_eq!(transformed.alpha_at(36, 32), 1.0);
        assert_eq!(transformed.alpha_at(19, 32), 0.0);
        assert_eq!(transformed.alpha_at(52, 32), 0.0);

        // Empty input stays empty.
        let empty = SelectionMask::new_empty(w, h);
        let empty_out =
            transform_selection_mask(&empty, &xform, painter_protocol::ResampleFilter::Nearest);
        assert!(empty_out.is_empty());
        assert_eq!((empty_out.width(), empty_out.height()), (w, h));
    }
}
