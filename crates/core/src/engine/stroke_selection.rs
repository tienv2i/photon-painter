//! Tier 1 Pure-Rust Stroke Selection Engine (`0%` GUI / `egui` dependencies).
//!
//! Renders Photoshop/Krita-style **Edit -> Stroke (Selection)...**:
//! - Optional **Fill** under the stroke (`Foreground`, `Background`, `Color`, `Pattern`).
//! - **Line** mode via exact 2D Euclidean Signed Distance Field (Felzenszwalb–Huttenlocher 2-pass
//!   1D parabola lower-envelope EDT, `O(W*H)` on the padded selection bounding box) with
//!   `Inside` / `Center` / `Outside` placement and optional 1px anti-aliasing.
//! - **CurrentBrush** mode extracting closed contour polyline loops from
//!   `SelectionMask::contour_edges()` (handling multiple islands and holes) and stroking each loop
//!   with `BrushStrokeSession` (`stroke_polyline_with_brush`).
//! - Non-destructive [`StrokeSelectionPreviewSession`] with dirty-rect restore and atomic
//!   [`HistoryTransaction`] commit.

use std::collections::HashMap;

use painter_protocol::{BlendMode, BrushSmoothingMode, BrushStyleConfig, BrushTipShape};

use crate::engine::blend::composite_stroke_pixel;
use crate::engine::brush::{BrushStrokeParams, stroke_polyline_with_brush};
use crate::engine::history::{HistoryTransaction, UndoDelta};
use crate::engine::pattern::{EditFillContent, EditFillParams, PatternTile, apply_edit_fill_rgba};
use crate::engine::selection::{ContourSegment, SelectionMask};
use crate::engine::surface::{PixelPatchUndo, PixelRect, extract_rgba_patch};

const EDT_INF: f32 = 1e20;

/// How the selection outline is drawn.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum StrokeDrawMode {
    None,
    #[default]
    Line,
    CurrentBrush,
}

/// Stroke placement relative to the selection boundary.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum StrokePosition {
    Inside,
    #[default]
    Center,
    Outside,
}

/// Color source used when stroking in [`StrokeDrawMode::Line`] (or fallback brush mode).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum StrokeColorSource {
    #[default]
    Foreground,
    Background,
    Color([u8; 3]),
}

/// Optional fill rendered beneath the selection stroke.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum StrokeFillMode {
    #[default]
    None,
    Foreground,
    Background,
    Color([u8; 3]),
    Pattern,
}

/// Parameters for Stroke Selection (and optional Fill under Stroke).
#[derive(Debug, Clone)]
pub struct StrokeSelectionParams {
    pub stroke_enabled: bool,
    pub draw_mode: StrokeDrawMode,
    pub position: StrokePosition,
    pub line_width: f32,
    pub color_source: StrokeColorSource,
    pub fg_color: [u8; 3],
    pub bg_color: [u8; 3],
    pub anti_alias: bool,
    pub opacity: f32,
    pub blend_mode: BlendMode,
    pub fill_enabled: bool,
    pub fill_mode: StrokeFillMode,
    pub fill_opacity: f32,
    pub fill_blend_mode: BlendMode,
    pub alpha_locked: bool,
}

impl Default for StrokeSelectionParams {
    fn default() -> Self {
        Self {
            stroke_enabled: true,
            draw_mode: StrokeDrawMode::Line,
            position: StrokePosition::Center,
            line_width: 2.0,
            color_source: StrokeColorSource::Foreground,
            fg_color: [0, 0, 0],
            bg_color: [255, 255, 255],
            anti_alias: true,
            opacity: 1.0,
            blend_mode: BlendMode::Normal,
            fill_enabled: false,
            fill_mode: StrokeFillMode::None,
            fill_opacity: 1.0,
            fill_blend_mode: BlendMode::Normal,
            alpha_locked: false,
        }
    }
}

impl StrokeSelectionParams {
    /// Resolve the effective RGB color for the stroke.
    #[inline]
    pub const fn resolved_stroke_color(&self) -> [u8; 3] {
        match self.color_source {
            StrokeColorSource::Foreground => self.fg_color,
            StrokeColorSource::Background => self.bg_color,
            StrokeColorSource::Color(rgb) => rgb,
        }
    }

    #[inline]
    fn clamped_line_width(&self) -> f32 {
        if self.line_width.is_finite() {
            self.line_width.clamp(1.0, 200.0)
        } else {
            1.0
        }
    }
}

/// Apply Stroke Selection (Fill first, then Stroke on top) onto `dst_rgba`,
/// returning a lightweight [`PixelPatchUndo`] if any pixels changed.
#[allow(clippy::too_many_arguments)]
pub fn apply_stroke_selection_rgba(
    doc_id: u64,
    layer_id: u64,
    dst_rgba: &mut [u8],
    width: u32,
    height: u32,
    selection: &SelectionMask,
    params: &StrokeSelectionParams,
    pattern: Option<&PatternTile>,
    brush_params: Option<&BrushStrokeParams>,
) -> Option<PixelPatchUndo> {
    if !valid_surface_and_selection(dst_rgba, width, height, selection) {
        return None;
    }
    let work_rect = estimate_work_rect(width, height, selection, params, brush_params)?;
    let before = extract_rgba_patch(dst_rgba, width, work_rect);

    let dirty = render_stroke_selection_into_rgba(
        doc_id,
        layer_id,
        dst_rgba,
        width,
        height,
        selection,
        params,
        pattern,
        brush_params,
    )?;

    let after = extract_rgba_patch(dst_rgba, width, dirty);
    let tight_before = if dirty == work_rect {
        before
    } else {
        extract_subpatch(&before, work_rect, dirty)
    };
    if tight_before == after {
        return None;
    }
    Some(PixelPatchUndo {
        doc_id,
        layer_id,
        rect: dirty,
        before: tight_before,
        after,
    })
}

/// Chain unordered boundary segments from [`SelectionMask::contour_edges`] into closed polyline loops.
/// Handles multiple disconnected islands and interior holes.
pub fn extract_contour_loops(edges: &[ContourSegment]) -> Vec<Vec<(f32, f32)>> {
    if edges.is_empty() {
        return Vec::new();
    }
    let mut adj: HashMap<(i32, i32), Vec<usize>> = HashMap::with_capacity(edges.len() * 2);
    for (idx, seg) in edges.iter().enumerate() {
        if seg.x0 == seg.x1 && seg.y0 == seg.y1 {
            continue;
        }
        adj.entry((seg.x0, seg.y0)).or_default().push(idx);
        adj.entry((seg.x1, seg.y1)).or_default().push(idx);
    }

    let mut used = vec![false; edges.len()];
    let mut loops = Vec::new();

    for start_idx in 0..edges.len() {
        if used[start_idx] {
            continue;
        }
        let s0 = edges[start_idx];
        if s0.x0 == s0.x1 && s0.y0 == s0.y1 {
            used[start_idx] = true;
            continue;
        }
        used[start_idx] = true;
        let start_pt = (s0.x0, s0.y0);
        let mut cur_pt = (s0.x1, s0.y1);
        let mut prev_horiz = s0.y0 == s0.y1;
        let mut pts = Vec::with_capacity(16);
        pts.push((start_pt.0 as f32, start_pt.1 as f32));
        pts.push((cur_pt.0 as f32, cur_pt.1 as f32));

        while cur_pt != start_pt {
            let Some(candidates) = adj.get(&cur_pt) else {
                break;
            };
            // Prefer perpendicular turns (horizontal <-> vertical) if a degree-4 junction occurs.
            let next_idx = candidates
                .iter()
                .copied()
                .find(|&idx| !used[idx] && (edges[idx].y0 == edges[idx].y1) != prev_horiz)
                .or_else(|| candidates.iter().copied().find(|&idx| !used[idx]));
            let Some(next_idx) = next_idx else {
                break;
            };
            used[next_idx] = true;
            let ns = edges[next_idx];
            prev_horiz = ns.y0 == ns.y1;
            let next_pt = if (ns.x0, ns.y0) == cur_pt {
                (ns.x1, ns.y1)
            } else {
                (ns.x0, ns.y0)
            };
            pts.push((next_pt.0 as f32, next_pt.1 as f32));
            cur_pt = next_pt;
        }

        if pts.len() >= 3 {
            loops.push(pts);
        }
    }

    loops
}

/// Non-destructive live preview session for Stroke Selection.
#[derive(Debug, Clone)]
pub struct StrokeSelectionPreviewSession {
    doc_id: u64,
    layer_id: u64,
    width: u32,
    height: u32,
    original_rgba: Vec<u8>,
    last_dirty: Option<PixelRect>,
}

impl StrokeSelectionPreviewSession {
    /// Capture a clean layer snapshot to drive real-time non-destructive Stroke Selection previews.
    pub fn begin(
        doc_id: u64,
        layer_id: u64,
        width: u32,
        height: u32,
        layer_rgba: &[u8],
    ) -> Option<Self> {
        let expected_len = (width as usize)
            .checked_mul(height as usize)?
            .checked_mul(4)?;
        if width == 0 || height == 0 || layer_rgba.len() != expected_len {
            return None;
        }
        Some(Self {
            doc_id,
            layer_id,
            width,
            height,
            original_rgba: layer_rgba.to_vec(),
            last_dirty: None,
        })
    }

    pub const fn doc_id(&self) -> u64 {
        self.doc_id
    }

    pub const fn layer_id(&self) -> u64 {
        self.layer_id
    }

    pub const fn width(&self) -> u32 {
        self.width
    }

    pub const fn height(&self) -> u32 {
        self.height
    }

    pub const fn last_dirty(&self) -> Option<PixelRect> {
        self.last_dirty
    }

    /// Restore `last_dirty` from `original_rgba`, render Fill + Stroke into `dst_rgba`,
    /// update `last_dirty`, and return the union dirty [`PixelRect`] for texture upload.
    pub fn apply_preview(
        &mut self,
        dst_rgba: &mut [u8],
        selection: &SelectionMask,
        params: &StrokeSelectionParams,
        pattern: Option<&PatternTile>,
        brush_params: Option<&BrushStrokeParams>,
    ) -> Option<PixelRect> {
        if dst_rgba.len() != self.original_rgba.len() {
            return None;
        }
        let restored = self.restore(dst_rgba);
        if selection.width() != self.width || selection.height() != self.height {
            return restored;
        }
        let new_dirty = render_stroke_selection_into_rgba(
            self.doc_id,
            self.layer_id,
            dst_rgba,
            self.width,
            self.height,
            selection,
            params,
            pattern,
            brush_params,
        );
        self.last_dirty = new_dirty;
        PixelRect::union_opt(restored, new_dirty)
    }

    /// Restore the previously modified region of `dst_rgba` back to `original_rgba`.
    pub fn restore(&mut self, dst_rgba: &mut [u8]) -> Option<PixelRect> {
        if dst_rgba.len() != self.original_rgba.len() {
            return None;
        }
        let rect = self.last_dirty.take()?;
        copy_rgba_rect(&self.original_rgba, dst_rgba, self.width, rect);
        Some(rect)
    }

    /// Produce a single atomic [`HistoryTransaction`] diffing `original_rgba` and `final_rgba`.
    pub fn commit(
        &self,
        label: impl Into<String>,
        final_rgba: &[u8],
    ) -> Option<HistoryTransaction> {
        if final_rgba.len() != self.original_rgba.len() {
            return None;
        }
        let rect = tight_diff_rect(&self.original_rgba, final_rgba, self.width, self.height)?;
        let before = extract_rgba_patch(&self.original_rgba, self.width, rect);
        let after = extract_rgba_patch(final_rgba, self.width, rect);
        Some(HistoryTransaction {
            doc_id: self.doc_id,
            label: label.into(),
            deltas: vec![UndoDelta::PixelPatch(PixelPatchUndo {
                doc_id: self.doc_id,
                layer_id: self.layer_id,
                rect,
                before,
                after,
            })],
        })
    }
}

fn valid_surface_and_selection(
    dst_rgba: &[u8],
    width: u32,
    height: u32,
    selection: &SelectionMask,
) -> bool {
    if width == 0 || height == 0 || selection.is_empty() {
        return false;
    }
    if selection.width() != width || selection.height() != height {
        return false;
    }
    let Some(expected) = (width as usize)
        .checked_mul(height as usize)
        .and_then(|n| n.checked_mul(4))
    else {
        return false;
    };
    dst_rgba.len() == expected
}

fn estimate_work_rect(
    width: u32,
    height: u32,
    selection: &SelectionMask,
    params: &StrokeSelectionParams,
    brush_params: Option<&BrushStrokeParams>,
) -> Option<PixelRect> {
    let bounds = selection.bounds()?;
    let pad = if params.stroke_enabled {
        match params.draw_mode {
            StrokeDrawMode::None => 0,
            StrokeDrawMode::Line => params.clamped_line_width().ceil() as i32 + 2,
            StrokeDrawMode::CurrentBrush => {
                let brush_sz =
                    brush_params.map_or_else(|| params.clamped_line_width(), |b| b.size.max(1.0));
                let scatter_extra = brush_params
                    .filter(|b| b.style.scattering_enabled)
                    .map_or(0.0, |b| {
                        brush_sz * (b.style.scatter_pct as f32 / 100.0) * 1.2
                    });
                (brush_sz * 0.5 + scatter_extra).ceil() as i32 + 8
            }
        }
    } else {
        0
    };
    PixelRect::from_clamped(
        bounds.x0 as i32 - pad,
        bounds.y0 as i32 - pad,
        bounds.x1 as i32 + pad,
        bounds.y1 as i32 + pad,
        width,
        height,
    )
}

fn extract_subpatch(patch: &[u8], outer: PixelRect, inner: PixelRect) -> Vec<u8> {
    let ow = outer.width() as usize;
    let iw = inner.width() as usize;
    let ih = inner.height() as usize;
    let mut out = vec![0u8; iw * ih * 4];
    let dx = (inner.x0 - outer.x0) as usize;
    let dy = (inner.y0 - outer.y0) as usize;
    let row_bytes = iw * 4;
    for row in 0..ih {
        let src_off = ((dy + row) * ow + dx) * 4;
        let dst_off = row * row_bytes;
        out[dst_off..dst_off + row_bytes].copy_from_slice(&patch[src_off..src_off + row_bytes]);
    }
    out
}

fn copy_rgba_rect(src: &[u8], dst: &mut [u8], width: u32, rect: PixelRect) {
    let w = width as usize;
    let row_bytes = (rect.width() as usize) * 4;
    for y in rect.y0..rect.y1 {
        let off = ((y as usize) * w + (rect.x0 as usize)) * 4;
        dst[off..off + row_bytes].copy_from_slice(&src[off..off + row_bytes]);
    }
}

fn tight_diff_rect(a: &[u8], b: &[u8], width: u32, height: u32) -> Option<PixelRect> {
    let w = width as usize;
    let a_px = a.as_chunks::<4>().0;
    let b_px = b.as_chunks::<4>().0;
    let mut min_x = u32::MAX;
    let mut min_y = u32::MAX;
    let mut max_x = 0u32;
    let mut max_y = 0u32;

    for y in 0..height {
        let row_start = (y as usize) * w;
        for x in 0..width {
            let idx = row_start + x as usize;
            if a_px[idx] != b_px[idx] {
                min_x = min_x.min(x);
                min_y = min_y.min(y);
                max_x = max_x.max(x + 1);
                max_y = max_y.max(y + 1);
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

#[allow(clippy::too_many_arguments)]
fn render_stroke_selection_into_rgba(
    doc_id: u64,
    layer_id: u64,
    dst_rgba: &mut [u8],
    width: u32,
    height: u32,
    selection: &SelectionMask,
    params: &StrokeSelectionParams,
    pattern: Option<&PatternTile>,
    brush_params: Option<&BrushStrokeParams>,
) -> Option<PixelRect> {
    if !valid_surface_and_selection(dst_rgba, width, height, selection) {
        return None;
    }

    let mut total_dirty: Option<PixelRect> = None;

    // 1. Fill first (if enabled)
    if params.fill_enabled
        && let Some(content) = fill_mode_to_content(params.fill_mode)
    {
        let fill_opacity = params.fill_opacity.clamp(0.0, 1.0);
        if fill_opacity > 1e-4
            && let Some(fill_undo) = apply_edit_fill_rgba(
                doc_id,
                layer_id,
                dst_rgba,
                width,
                height,
                Some(selection),
                pattern,
                EditFillParams {
                    content,
                    fg_color: params.fg_color,
                    bg_color: params.bg_color,
                    blend_mode: params.fill_blend_mode,
                    opacity: fill_opacity,
                    preserve_transparency: params.alpha_locked,
                    pattern_scale_pct: 100.0,
                    pattern_offset_x: 0,
                    pattern_offset_y: 0,
                },
            )
        {
            total_dirty = PixelRect::union_opt(total_dirty, Some(fill_undo.rect));
        }
    }

    // 2. Stroke on top (if enabled)
    if params.stroke_enabled && params.opacity.clamp(0.0, 1.0) > 1e-4 {
        let stroke_dirty = match params.draw_mode {
            StrokeDrawMode::None => None,
            StrokeDrawMode::Line => {
                render_line_stroke_sdf(dst_rgba, width, height, selection, params)
            }
            StrokeDrawMode::CurrentBrush => render_brush_stroke_contours(
                doc_id,
                layer_id,
                dst_rgba,
                width,
                height,
                selection,
                params,
                brush_params,
            ),
        };
        total_dirty = PixelRect::union_opt(total_dirty, stroke_dirty);
    }

    total_dirty
}

const fn fill_mode_to_content(mode: StrokeFillMode) -> Option<EditFillContent> {
    match mode {
        StrokeFillMode::None => None,
        StrokeFillMode::Foreground => Some(EditFillContent::Foreground),
        StrokeFillMode::Background => Some(EditFillContent::Background),
        StrokeFillMode::Color(rgb) => Some(EditFillContent::Color(rgb)),
        StrokeFillMode::Pattern => Some(EditFillContent::Pattern),
    }
}

/// Felzenszwalb–Huttenlocher 2-pass exact 1D parabola lower-envelope EDT workspace.
struct EdtScratch {
    v: Vec<usize>,
    z: Vec<f32>,
    col_in: Vec<f32>,
    col_out: Vec<f32>,
    col_dst: Vec<f32>,
}

impl EdtScratch {
    fn new(max_dim: usize) -> Self {
        Self {
            v: vec![0; max_dim],
            z: vec![0.0; max_dim + 1],
            col_in: vec![0.0; max_dim],
            col_out: vec![0.0; max_dim],
            col_dst: vec![0.0; max_dim],
        }
    }

    /// 1D squared Euclidean distance transform: `d[q] = min_p (f[p] + (q - p)^2)`.
    fn edt_1d(&mut self, f: &[f32], d: &mut [f32]) {
        let n = f.len();
        if n == 0 {
            return;
        }
        let mut k = 0usize;
        let mut any_finite = f[0] < EDT_INF * 0.5;
        self.v[0] = 0;
        self.z[0] = f32::NEG_INFINITY;
        self.z[1] = f32::INFINITY;

        for (q, &fq_val) in f.iter().enumerate().skip(1) {
            if fq_val >= EDT_INF * 0.5 {
                continue;
            }
            if !any_finite {
                self.v[0] = q;
                self.z[0] = f32::NEG_INFINITY;
                self.z[1] = f32::INFINITY;
                any_finite = true;
                continue;
            }
            loop {
                let r = self.v[k];
                let s = (fq_val - f[r]) / (2.0 * (q - r) as f32) + 0.5 * (q + r) as f32;
                if s <= self.z[k] {
                    if k == 0 {
                        break;
                    }
                    k -= 1;
                } else {
                    k += 1;
                    self.v[k] = q;
                    self.z[k] = s;
                    self.z[k + 1] = f32::INFINITY;
                    break;
                }
            }
        }

        if !any_finite {
            d.fill(EDT_INF);
            return;
        }

        let mut k_scan = 0usize;
        for (q, dq) in d.iter_mut().enumerate() {
            let qf = q as f32;
            while self.z[k_scan + 1] < qf {
                k_scan += 1;
            }
            let r = self.v[k_scan];
            let diff = qf - r as f32;
            *dq = diff * diff + f[r];
        }
    }
}

/// Compute 2D exact squared Euclidean distance transforms `sq_dist_out` (distance to outside
/// pixels) and `sq_dist_in` (distance to inside pixels) over `(gw × gh)` grid.
fn compute_dual_edt_2d(is_inside: &[bool], gw: usize, gh: usize) -> (Vec<f32>, Vec<f32>) {
    let total = gw * gh;
    let mut temp_out = vec![EDT_INF; total];
    let mut temp_in = vec![EDT_INF; total];
    let mut sq_out = vec![EDT_INF; total];
    let mut sq_in = vec![EDT_INF; total];

    let mut scratch = EdtScratch::new(gw.max(gh));

    // Pass 1: vertical 1D EDT along each column
    for x in 0..gw {
        for y in 0..gh {
            let inside = is_inside[y * gw + x];
            scratch.col_out[y] = if inside { EDT_INF } else { 0.0 };
            scratch.col_in[y] = if inside { 0.0 } else { EDT_INF };
        }
        // Split borrows via `col_dst` so zero per-column allocations occur.
        let mut col_dst = std::mem::take(&mut scratch.col_dst);
        let col_out = std::mem::take(&mut scratch.col_out);
        scratch.edt_1d(&col_out[..gh], &mut col_dst[..gh]);
        for y in 0..gh {
            temp_out[y * gw + x] = col_dst[y];
        }
        scratch.col_out = col_out;

        let col_in = std::mem::take(&mut scratch.col_in);
        scratch.edt_1d(&col_in[..gh], &mut col_dst[..gh]);
        for y in 0..gh {
            temp_in[y * gw + x] = col_dst[y];
        }
        scratch.col_in = col_in;
        scratch.col_dst = col_dst;
    }

    // Pass 2: horizontal 1D EDT along each row
    for y in 0..gh {
        let row = y * gw;
        scratch.edt_1d(&temp_out[row..row + gw], &mut sq_out[row..row + gw]);
        scratch.edt_1d(&temp_in[row..row + gw], &mut sq_in[row..row + gw]);
    }

    (sq_out, sq_in)
}

fn render_line_stroke_sdf(
    dst_rgba: &mut [u8],
    width: u32,
    height: u32,
    selection: &SelectionMask,
    params: &StrokeSelectionParams,
) -> Option<PixelRect> {
    let bounds = selection.bounds()?;
    let line_w = params.clamped_line_width();
    let pad = line_w.ceil() as i32 + 2;
    let work = PixelRect::from_clamped(
        bounds.x0 as i32 - pad,
        bounds.y0 as i32 - pad,
        bounds.x1 as i32 + pad,
        bounds.y1 as i32 + pad,
        width,
        height,
    )?;

    // Extend the EDT domain by 1 virtual pixel on each side so selections touching canvas edges
    // still see out-of-canvas pixels as outside (`mask < 128`).
    let gx0 = work.x0 as i32 - 1;
    let gy0 = work.y0 as i32 - 1;
    let gw = work.width() as usize + 2;
    let gh = work.height() as usize + 2;

    let mask = selection.raw_mask();
    let doc_w = width as usize;
    let doc_wi = width as i32;
    let doc_hi = height as i32;
    let mut is_inside = vec![false; gw * gh];

    for gy in 0..gh {
        let py = gy0 + gy as i32;
        if py < 0 || py >= doc_hi {
            continue;
        }
        let doc_row = (py as usize) * doc_w;
        let grid_row = gy * gw;
        for gx in 0..gw {
            let px = gx0 + gx as i32;
            if px >= 0 && px < doc_wi {
                is_inside[grid_row + gx] = mask[doc_row + px as usize] >= 128;
            }
        }
    }

    let (sq_out, sq_in) = compute_dual_edt_2d(&is_inside, gw, gh);

    let (band_min, band_max) = match params.position {
        StrokePosition::Inside => (-line_w, 0.0),
        StrokePosition::Center => (-line_w * 0.5, line_w * 0.5),
        StrokePosition::Outside => (0.0, line_w),
    };

    let stroke_rgb = params.resolved_stroke_color();
    let opacity = params.opacity.clamp(0.0, 1.0);

    let mut mod_x0 = u32::MAX;
    let mut mod_y0 = u32::MAX;
    let mut mod_x1 = 0u32;
    let mut mod_y1 = 0u32;

    for py in work.y0..work.y1 {
        let gy = (py as i32 - gy0) as usize;
        let grid_row = gy * gw;
        let doc_row = (py as usize) * doc_w;
        for px in work.x0..work.x1 {
            let gx = (px as i32 - gx0) as usize;
            let gidx = grid_row + gx;

            // Half-pixel shift puts the zero-isosurface on pixel boundaries:
            // first inside pixel has sd = -0.5, first outside pixel has sd = +0.5.
            let sd = if is_inside[gidx] {
                let sq = sq_out[gidx];
                if sq >= EDT_INF * 0.5 {
                    -EDT_INF
                } else {
                    -(sq.sqrt() - 0.5)
                }
            } else {
                let sq = sq_in[gidx];
                if sq >= EDT_INF * 0.5 {
                    EDT_INF
                } else {
                    sq.sqrt() - 0.5
                }
            };

            let band_sd = (band_min - sd).max(sd - band_max);
            let cov = if params.anti_alias {
                (0.5 - band_sd).clamp(0.0, 1.0)
            } else if band_sd <= 0.0 {
                1.0
            } else {
                0.0
            };

            let eff_a = cov * opacity;
            if eff_a <= 1e-4 {
                continue;
            }

            let off = (doc_row + px as usize) * 4;
            let d = [
                dst_rgba[off],
                dst_rgba[off + 1],
                dst_rgba[off + 2],
                dst_rgba[off + 3],
            ];
            let out = composite_stroke_pixel(
                d,
                stroke_rgb,
                eff_a,
                params.blend_mode,
                params.alpha_locked,
                false,
            );
            if out != d {
                dst_rgba[off..off + 4].copy_from_slice(&out);
                mod_x0 = mod_x0.min(px);
                mod_y0 = mod_y0.min(py);
                mod_x1 = mod_x1.max(px + 1);
                mod_y1 = mod_y1.max(py + 1);
            }
        }
    }

    if mod_x0 < mod_x1 && mod_y0 < mod_y1 {
        Some(PixelRect {
            x0: mod_x0,
            y0: mod_y0,
            x1: mod_x1,
            y1: mod_y1,
        })
    } else {
        None
    }
}

#[allow(clippy::too_many_arguments)]
fn render_brush_stroke_contours(
    doc_id: u64,
    layer_id: u64,
    dst_rgba: &mut [u8],
    width: u32,
    height: u32,
    selection: &SelectionMask,
    params: &StrokeSelectionParams,
    brush_params: Option<&BrushStrokeParams>,
) -> Option<PixelRect> {
    let loops = extract_contour_loops(selection.contour_edges());
    if loops.is_empty() {
        return None;
    }

    let mut eff_brush = if let Some(bp) = brush_params {
        let mut cloned = bp.clone();
        cloned.opacity = (cloned.opacity * params.opacity.clamp(0.0, 1.0)).clamp(0.0, 1.0);
        cloned.alpha_locked = cloned.alpha_locked || params.alpha_locked;
        cloned
    } else {
        BrushStrokeParams {
            color: params.resolved_stroke_color(),
            bg_color: params.bg_color,
            tip_shape: BrushTipShape::Round,
            size: params.clamped_line_width(),
            hardness: if params.anti_alias { 0.88 } else { 1.0 },
            opacity: params.opacity.clamp(0.0, 1.0),
            flow: 1.0,
            spacing: 0.12,
            roundness: 1.0,
            angle_deg: 0.0,
            smoothing_mode: BrushSmoothingMode::Off,
            smoothing_amount: 0.0,
            blend_mode: params.blend_mode,
            alpha_locked: params.alpha_locked,
            eraser_mode: false,
            style: BrushStyleConfig::default(),
            custom_tip: None,
            art_ribbon: None,
        }
    };

    if eff_brush.opacity <= 1e-4 {
        return None;
    }
    eff_brush.size = eff_brush.size.max(1.0);

    let clip_mask = match params.position {
        StrokePosition::Inside => Some(selection),
        StrokePosition::Center | StrokePosition::Outside => None,
    };

    let mut total_dirty: Option<PixelRect> = None;
    for poly in &loops {
        if let Some(undo) = stroke_polyline_with_brush(
            doc_id,
            layer_id,
            width,
            height,
            dst_rgba,
            clip_mask,
            eff_brush.clone(),
            poly,
        ) {
            total_dirty = PixelRect::union_opt(total_dirty, Some(undo.rect));
        }
    }
    total_dirty
}

#[cfg(test)]
mod tests {
    use painter_protocol::SelectionOp;

    use super::*;
    use crate::engine::pattern::builtin_patterns;
    use crate::engine::surface::apply_rgba_patch;

    fn px(buf: &[u8], w: u32, x: u32, y: u32) -> [u8; 4] {
        let off = ((y as usize) * (w as usize) + (x as usize)) * 4;
        [buf[off], buf[off + 1], buf[off + 2], buf[off + 3]]
    }

    fn base_line_params(
        position: StrokePosition,
        line_width: f32,
        anti_alias: bool,
    ) -> StrokeSelectionParams {
        StrokeSelectionParams {
            stroke_enabled: true,
            draw_mode: StrokeDrawMode::Line,
            position,
            line_width,
            color_source: StrokeColorSource::Color([255, 0, 0]),
            fg_color: [255, 0, 0],
            bg_color: [0, 0, 255],
            anti_alias,
            opacity: 1.0,
            blend_mode: BlendMode::Normal,
            fill_enabled: false,
            fill_mode: StrokeFillMode::None,
            fill_opacity: 1.0,
            fill_blend_mode: BlendMode::Normal,
            alpha_locked: false,
        }
    }

    #[test]
    fn line_mode_inside_center_outside_and_anti_alias() {
        let (w, h) = (32u32, 32u32);
        let mut sel = SelectionMask::new_empty(w, h);
        sel.apply_rect(
            PixelRect {
                x0: 10,
                y0: 10,
                x1: 20,
                y1: 20,
            },
            SelectionOp::Replace,
        );

        // 1. Inside, width = 2, hard step
        let mut inside_buf = vec![0u8; (w * h * 4) as usize];
        let u_in = apply_stroke_selection_rgba(
            1,
            1,
            &mut inside_buf,
            w,
            h,
            &sel,
            &base_line_params(StrokePosition::Inside, 2.0, false),
            None,
            None,
        );
        assert!(u_in.is_some());
        assert_eq!(px(&inside_buf, w, 10, 15), [255, 0, 0, 255]);
        assert_eq!(px(&inside_buf, w, 11, 15), [255, 0, 0, 255]);
        assert_eq!(px(&inside_buf, w, 12, 15), [0, 0, 0, 0]);
        assert_eq!(px(&inside_buf, w, 9, 15), [0, 0, 0, 0]);

        // 2. Outside, width = 2, hard step
        let mut outside_buf = vec![0u8; (w * h * 4) as usize];
        let u_out = apply_stroke_selection_rgba(
            1,
            1,
            &mut outside_buf,
            w,
            h,
            &sel,
            &base_line_params(StrokePosition::Outside, 2.0, false),
            None,
            None,
        );
        assert!(u_out.is_some());
        assert_eq!(px(&outside_buf, w, 9, 15), [255, 0, 0, 255]);
        assert_eq!(px(&outside_buf, w, 8, 15), [255, 0, 0, 255]);
        assert_eq!(px(&outside_buf, w, 7, 15), [0, 0, 0, 0]);
        assert_eq!(px(&outside_buf, w, 10, 15), [0, 0, 0, 0]);

        // 3. Center, width = 2, hard step -> straddles boundary [9, 10]
        let mut center_buf = vec![0u8; (w * h * 4) as usize];
        let u_ctr = apply_stroke_selection_rgba(
            1,
            1,
            &mut center_buf,
            w,
            h,
            &sel,
            &base_line_params(StrokePosition::Center, 2.0, false),
            None,
            None,
        );
        assert!(u_ctr.is_some());
        assert_eq!(px(&center_buf, w, 9, 15), [255, 0, 0, 255]);
        assert_eq!(px(&center_buf, w, 10, 15), [255, 0, 0, 255]);
        assert_eq!(px(&center_buf, w, 8, 15), [0, 0, 0, 0]);
        assert_eq!(px(&center_buf, w, 11, 15), [0, 0, 0, 0]);

        // 4. Center, width = 1, AA -> 50% coverage on both sides of boundary edge
        let mut aa1_buf = vec![0u8; (w * h * 4) as usize];
        apply_stroke_selection_rgba(
            1,
            1,
            &mut aa1_buf,
            w,
            h,
            &sel,
            &base_line_params(StrokePosition::Center, 1.0, true),
            None,
            None,
        );
        assert!((126..=129).contains(&px(&aa1_buf, w, 9, 15)[3]));
        assert!((126..=129).contains(&px(&aa1_buf, w, 10, 15)[3]));
        assert_eq!(px(&aa1_buf, w, 8, 15)[3], 0);
        assert_eq!(px(&aa1_buf, w, 11, 15)[3], 0);

        // 5. Ellipse AA produces smooth partial alpha pixels along curved perimeter
        let mut ellipse = SelectionMask::new_empty(w, h);
        ellipse.apply_ellipse(
            PixelRect {
                x0: 6,
                y0: 6,
                x1: 26,
                y1: 26,
            },
            true,
            SelectionOp::Replace,
        );
        let mut ell_buf = vec![0u8; (w * h * 4) as usize];
        apply_stroke_selection_rgba(
            1,
            1,
            &mut ell_buf,
            w,
            h,
            &ellipse,
            &base_line_params(StrokePosition::Center, 3.0, true),
            None,
            None,
        );
        let partial_count = ell_buf
            .as_chunks::<4>()
            .0
            .iter()
            .filter(|p| p[3] > 0 && p[3] < 255)
            .count();
        let solid_count = ell_buf
            .as_chunks::<4>()
            .0
            .iter()
            .filter(|p| p[3] == 255)
            .count();
        assert!(partial_count > 0, "expected AA partial-alpha edge pixels");
        assert!(solid_count > 0, "expected opaque stroke interior pixels");

        // 6. Select All + Inside stroke respects virtual canvas boundary
        let mut all_sel = SelectionMask::new_empty(w, h);
        all_sel.select_all();
        let mut all_buf = vec![0u8; (w * h * 4) as usize];
        apply_stroke_selection_rgba(
            1,
            1,
            &mut all_buf,
            w,
            h,
            &all_sel,
            &base_line_params(StrokePosition::Inside, 2.0, false),
            None,
            None,
        );
        assert_eq!(px(&all_buf, w, 0, 15), [255, 0, 0, 255]);
        assert_eq!(px(&all_buf, w, 1, 15), [255, 0, 0, 255]);
        assert_eq!(px(&all_buf, w, 5, 5), [0, 0, 0, 0]);
    }

    #[test]
    fn fill_plus_stroke_draws_stroke_on_top_and_produces_one_atomic_undo() {
        let (w, h) = (32u32, 32u32);
        let original = vec![0u8; (w * h * 4) as usize];
        let mut buf = original.clone();

        let mut sel = SelectionMask::new_empty(w, h);
        sel.apply_rect(
            PixelRect {
                x0: 8,
                y0: 8,
                x1: 24,
                y1: 24,
            },
            SelectionOp::Replace,
        );

        let mut params = base_line_params(StrokePosition::Inside, 2.0, false);
        params.fill_enabled = true;
        params.fill_mode = StrokeFillMode::Color([0, 0, 255]);
        params.fill_opacity = 1.0;

        let mut sess = StrokeSelectionPreviewSession::begin(7, 42, w, h, &buf).expect("session");
        let dirty = sess.apply_preview(&mut buf, &sel, &params, None, None);
        assert!(dirty.is_some());

        // Interior filled blue; inside-border stroked red ON TOP of blue fill
        assert_eq!(px(&buf, w, 16, 16), [0, 0, 255, 255]);
        assert_eq!(px(&buf, w, 8, 16), [255, 0, 0, 255]);
        assert_eq!(px(&buf, w, 9, 16), [255, 0, 0, 255]);
        assert_eq!(px(&buf, w, 10, 16), [0, 0, 255, 255]);
        assert_eq!(px(&buf, w, 4, 4), [0, 0, 0, 0]);

        let tx = sess.commit("Stroke Selection", &buf).expect("commit tx");
        assert_eq!(tx.doc_id, 7);
        assert_eq!(tx.deltas.len(), 1);
        let UndoDelta::PixelPatch(patch) = &tx.deltas[0] else {
            panic!("expected PixelPatch delta");
        };
        assert_eq!(patch.layer_id, 42);

        // Undo / Redo round-trip
        let mut roundtrip = buf.clone();
        apply_rgba_patch(&mut roundtrip, w, patch.rect, &patch.before);
        assert_eq!(roundtrip, original);
        apply_rgba_patch(&mut roundtrip, w, patch.rect, &patch.after);
        assert_eq!(roundtrip, buf);

        // Also verify Pattern Fill + Stroke
        let pat = builtin_patterns()
            .into_iter()
            .next()
            .expect("builtin pattern");
        let mut pat_params = params;
        pat_params.fill_mode = StrokeFillMode::Pattern;
        let dirty_pat = sess.apply_preview(&mut buf, &sel, &pat_params, Some(&pat), None);
        assert!(dirty_pat.is_some());
        assert_eq!(px(&buf, w, 8, 16), [255, 0, 0, 255]);
        assert_eq!(px(&buf, w, 16, 16)[3], 255);
    }

    #[test]
    fn current_brush_mode_extracts_loops_with_islands_and_holes_and_stamps() {
        let (w, h) = (48u32, 48u32);
        let mut sel = SelectionMask::new_empty(w, h);
        // Island A with a hole
        sel.apply_rect(
            PixelRect {
                x0: 4,
                y0: 4,
                x1: 16,
                y1: 16,
            },
            SelectionOp::Replace,
        );
        sel.apply_rect(
            PixelRect {
                x0: 8,
                y0: 8,
                x1: 12,
                y1: 12,
            },
            SelectionOp::Subtract,
        );
        // Disconnected Island B
        sel.apply_rect(
            PixelRect {
                x0: 26,
                y0: 26,
                x1: 40,
                y1: 40,
            },
            SelectionOp::Add,
        );

        let loops = extract_contour_loops(sel.contour_edges());
        assert_eq!(loops.len(), 3, "expected 2 outer islands + 1 inner hole");
        for lp in &loops {
            assert!(lp.len() >= 5);
            assert_eq!(lp.first(), lp.last());
        }

        let brush = BrushStrokeParams {
            color: [0, 220, 80],
            bg_color: [0, 0, 0],
            tip_shape: BrushTipShape::Round,
            size: 4.0,
            hardness: 1.0,
            opacity: 1.0,
            flow: 1.0,
            spacing: 0.15,
            roundness: 1.0,
            angle_deg: 0.0,
            smoothing_mode: BrushSmoothingMode::Stabilizer,
            smoothing_amount: 0.7,
            blend_mode: BlendMode::Normal,
            alpha_locked: false,
            eraser_mode: false,
            style: BrushStyleConfig::default(),
            custom_tip: None,
            art_ribbon: None,
        };

        let mut buf = vec![0u8; (w * h * 4) as usize];
        let mut params = StrokeSelectionParams {
            draw_mode: StrokeDrawMode::CurrentBrush,
            position: StrokePosition::Center,
            ..StrokeSelectionParams::default()
        };

        let undo =
            apply_stroke_selection_rgba(1, 1, &mut buf, w, h, &sel, &params, None, Some(&brush));
        assert!(undo.is_some());
        // Outer A edge, Hole A edge, and Island B edge are all painted
        assert!(px(&buf, w, 10, 4)[3] > 0 && px(&buf, w, 10, 4)[1] > 180);
        assert!(px(&buf, w, 10, 8)[3] > 0 && px(&buf, w, 10, 8)[1] > 180);
        assert!(px(&buf, w, 32, 26)[3] > 0 && px(&buf, w, 32, 26)[1] > 180);
        // Deep interior of Island B stays untouched
        assert_eq!(px(&buf, w, 33, 33)[3], 0);

        // Inside position clips brush dabs strictly inside the selection mask
        let mut rect_sel = SelectionMask::new_empty(w, h);
        rect_sel.apply_rect(
            PixelRect {
                x0: 12,
                y0: 12,
                x1: 32,
                y1: 32,
            },
            SelectionOp::Replace,
        );
        let mut inside_buf = vec![0u8; (w * h * 4) as usize];
        params.position = StrokePosition::Inside;
        apply_stroke_selection_rgba(
            1,
            1,
            &mut inside_buf,
            w,
            h,
            &rect_sel,
            &params,
            None,
            Some(&brush),
        );
        assert_eq!(px(&inside_buf, w, 10, 22)[3], 0);
        assert!(px(&inside_buf, w, 12, 22)[3] > 0);
    }

    #[test]
    fn preview_restore_reverts_dst_byte_for_byte_and_alpha_lock_works() {
        let (w, h) = (32u32, 32u32);
        let mut original = vec![0u8; (w * h * 4) as usize];
        for y in 0..h {
            for x in 0..w {
                let off = ((y * w + x) as usize) * 4;
                if (10..22).contains(&x) && (10..22).contains(&y) {
                    original[off..off + 4].copy_from_slice(&[
                        (x * 7) as u8,
                        (y * 9) as u8,
                        120,
                        255,
                    ]);
                } else {
                    original[off..off + 4].copy_from_slice(&[10, 20, 30, 0]);
                }
            }
        }
        let mut buf = original.clone();
        let mut sel = SelectionMask::new_empty(w, h);
        sel.apply_rect(
            PixelRect {
                x0: 8,
                y0: 8,
                x1: 24,
                y1: 24,
            },
            SelectionOp::Replace,
        );

        let mut sess = StrokeSelectionPreviewSession::begin(1, 2, w, h, &buf).expect("session");
        let wide = base_line_params(StrokePosition::Center, 8.0, true);
        let dirty_wide = sess
            .apply_preview(&mut buf, &sel, &wide, None, None)
            .expect("wide");
        assert_ne!(buf, original);

        // Shrinking stroke returns union dirty rect covering the previously wide stroke too
        let narrow = base_line_params(StrokePosition::Center, 2.0, false);
        let dirty_narrow = sess
            .apply_preview(&mut buf, &sel, &narrow, None, None)
            .expect("narrow");
        assert!(dirty_narrow.x0 <= dirty_wide.x0 && dirty_narrow.x1 >= dirty_wide.x1);
        assert!(dirty_narrow.y0 <= dirty_wide.y0 && dirty_narrow.y1 >= dirty_wide.y1);

        // Restore reverts dst_rgba byte-for-byte
        let restored = sess.restore(&mut buf);
        assert!(restored.is_some());
        assert_eq!(buf, original);
        assert!(sess.commit("Noop", &buf).is_none());

        // Alpha lock preserves transparent pixels (alpha == 0)
        // Selection edge is at x=8; opaque region starts at x=10 (2.5 px inside),
        // so a 6 px centered stroke (half-width 3.0 px) covers both (8, 8) and (10, 10).
        let mut locked_params = base_line_params(StrokePosition::Center, 6.0, false);
        locked_params.alpha_locked = true;
        sess.apply_preview(&mut buf, &sel, &locked_params, None, None);
        // (8, 8) was transparent -> stays transparent
        assert_eq!(px(&buf, w, 8, 8)[3], 0);
        // (10, 10) was opaque -> turns red while keeping alpha 255
        assert_eq!(px(&buf, w, 10, 10), [255, 0, 0, 255]);
    }
}
