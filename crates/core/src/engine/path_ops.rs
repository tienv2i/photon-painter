//! Tier 1 Pure-Rust Vector Path Operations (`0%` GUI / `egui` dependencies).
//!
//! Provides Photoshop/Krita-style **Paths** operations:
//! - Selection-to-Path conversion (`selection_to_vector_paths`) via contour loop extraction,
//!   Ramer–Douglas–Peucker simplification, and Catmull–Rom cubic Bézier fitting.
//! - Non-destructive path editing (`simplify_vector_path`, `reverse_vector_path`,
//!   `set_vector_path_closed`, `subdivide_vector_path`, `set_vector_path_nodes_smooth`).
//! - Z-order rearrangement (`PathOrderOp`, `reorder_vector_items`) preserving multi-selection
//!   relative order.
//! - Path-to-Raster operations (`fill_vector_paths_onto_rgba`, `stroke_vector_paths_onto_rgba`)
//!   producing atomic [`PixelPatchUndo`] records.
//! - Boolean path operations (`BooleanPathOp`, `boolean_vector_paths`) and rasterized glyph
//!   outline tracing (`rasterized_text_to_vector_paths`).

use painter_protocol::BlendMode;

use crate::engine::brush::{BrushStrokeParams, stroke_polyline_with_brush};
use crate::engine::pattern::{EditFillParams, PatternTile, apply_edit_fill_rgba};
use crate::engine::selection::SelectionMask;
use crate::engine::stroke_selection::extract_contour_loops;
use crate::engine::surface::{PixelPatchUndo, PixelRect, apply_rgba_patch, extract_rgba_patch};
use crate::engine::vector::{
    BezierNode, RasterizedTextBitmap, VectorFillRule, VectorLineCap, VectorLineJoin,
    VectorShapeItem, VectorStrokeAlign, flatten_bezier_path,
    rasterize_vector_items_to_selection_mask, render_vector_layer_rgba, split_segment_at_midpoint,
    split_segment_at_t,
};

/// Z-order arrangement operation for [`VectorShapeItem`]s on a vector layer.
///
/// Vector items render bottom-to-top (`index 0` is back/bottom, `index len - 1` is front/top).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PathOrderOp {
    BringToFront,
    BringForward,
    SendBackward,
    SendToBack,
}

/// Boolean set operation for combining closed vector paths via [`boolean_vector_paths`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum BooleanPathOp {
    Union,
    Subtract,
    Intersect,
    Exclude,
}

/// Distance from point `p` to line segment `a..b`.
#[inline]
fn point_to_segment_dist(p: [f32; 2], a: [f32; 2], b: [f32; 2]) -> f32 {
    let vx = b[0] - a[0];
    let vy = b[1] - a[1];
    let len_sq = vx * vx + vy * vy;
    if len_sq <= 1e-10 {
        return (p[0] - a[0]).hypot(p[1] - a[1]);
    }
    let t = (((p[0] - a[0]) * vx + (p[1] - a[1]) * vy) / len_sq).clamp(0.0, 1.0);
    let cx = a[0] + vx * t;
    let cy = a[1] + vy * t;
    (p[0] - cx).hypot(p[1] - cy)
}

/// Remove consecutive near-duplicate points from a polyline (and trailing closing duplicate if `closed`).
fn dedup_polyline(raw_pts: &[[f32; 2]], closed: bool) -> Vec<[f32; 2]> {
    let mut pts: Vec<[f32; 2]> = Vec::with_capacity(raw_pts.len());
    for &p in raw_pts {
        if !p[0].is_finite() || !p[1].is_finite() {
            continue;
        }
        if let Some(&prev) = pts.last()
            && (p[0] - prev[0]).hypot(p[1] - prev[1]) <= 1e-4
        {
            continue;
        }
        pts.push(p);
    }
    if closed
        && pts.len() >= 2
        && let (Some(&first), Some(&last)) = (pts.first(), pts.last())
        && (last[0] - first[0]).hypot(last[1] - first[1]) <= 1e-4
    {
        pts.pop();
    }
    pts
}

/// Iterative Ramer–Douglas–Peucker simplification for an open polyline.
fn rdp_open(raw_pts: &[[f32; 2]], eps: f32) -> Vec<[f32; 2]> {
    let pts = dedup_polyline(raw_pts, false);
    if pts.len() <= 2 {
        return pts;
    }
    let mut keep = vec![false; pts.len()];
    keep[0] = true;
    keep[pts.len() - 1] = true;

    let mut stack = vec![(0usize, pts.len() - 1)];
    while let Some((start, end)) = stack.pop() {
        if end <= start + 1 {
            continue;
        }
        let a = pts[start];
        let b = pts[end];
        let mut max_dist = -1.0_f32;
        let mut max_idx = start;
        for (idx, &p) in pts.iter().enumerate().take(end).skip(start + 1) {
            let d = point_to_segment_dist(p, a, b);
            if d > max_dist {
                max_dist = d;
                max_idx = idx;
            }
        }
        if max_dist > eps && max_idx > start && max_idx < end {
            keep[max_idx] = true;
            stack.push((start, max_idx));
            stack.push((max_idx, end));
        }
    }

    pts.iter()
        .zip(keep)
        .filter_map(|(&p, k)| k.then_some(p))
        .collect()
}

/// Ramer–Douglas–Peucker simplification for a closed polygon ring.
///
/// Splits the ring at two antipodal extreme vertices before running open RDP on both halves,
/// then prunes any remaining collinear seam vertices while keeping at least 3 vertices.
fn rdp_closed(raw_pts: &[[f32; 2]], eps: f32) -> Vec<[f32; 2]> {
    let pts = dedup_polyline(raw_pts, true);
    let n = pts.len();
    if n <= 3 {
        return pts;
    }

    let p0 = pts[0];
    let idx_a = pts
        .iter()
        .enumerate()
        .max_by(|(_, a), (_, b)| {
            let da = (a[0] - p0[0]).hypot(a[1] - p0[1]);
            let db = (b[0] - p0[0]).hypot(b[1] - p0[1]);
            da.total_cmp(&db)
        })
        .map_or(0, |(i, _)| i);

    let pa = pts[idx_a];
    let idx_b = pts
        .iter()
        .enumerate()
        .max_by(|(_, a), (_, b)| {
            let da = (a[0] - pa[0]).hypot(a[1] - pa[1]);
            let db = (b[0] - pa[0]).hypot(b[1] - pa[1]);
            da.total_cmp(&db)
        })
        .map_or(0, |(i, _)| i);

    if idx_a == idx_b {
        return Vec::new();
    }

    let collect_arc = |from: usize, to: usize| -> Vec<[f32; 2]> {
        let mut arc = Vec::new();
        let mut cur = from;
        loop {
            arc.push(pts[cur]);
            if cur == to {
                break;
            }
            cur = (cur + 1) % n;
        }
        arc
    };

    let s1 = rdp_open(&collect_arc(idx_a, idx_b), eps);
    let s2 = rdp_open(&collect_arc(idx_b, idx_a), eps);

    let mut ring = Vec::with_capacity(s1.len() + s2.len());
    if s1.len() > 1 {
        ring.extend_from_slice(&s1[..s1.len() - 1]);
    }
    if s2.len() > 1 {
        ring.extend_from_slice(&s2[..s2.len() - 1]);
    }

    // Prune collinear vertices across the split seams while maintaining at least a triangle.
    while ring.len() > 3 {
        let m = ring.len();
        let mut worst_idx = None;
        let mut worst_dist = eps;
        for i in 0..m {
            let prev = ring[(i + m - 1) % m];
            let next = ring[(i + 1) % m];
            let d = point_to_segment_dist(ring[i], prev, next);
            if d <= worst_dist {
                worst_dist = d;
                worst_idx = Some(i);
            }
        }
        if let Some(rm) = worst_idx {
            ring.remove(rm);
        } else {
            break;
        }
    }

    ring
}

/// Build smooth Catmull–Rom cubic Bézier nodes (1/6 of neighbor chord) from anchor positions.
fn build_catmull_rom_nodes(positions: &[[f32; 2]], closed: bool) -> Vec<BezierNode> {
    let n = positions.len();
    if n == 0 {
        return Vec::new();
    }
    if n == 1 {
        return vec![BezierNode::corner(positions[0])];
    }
    positions
        .iter()
        .enumerate()
        .map(|(i, &pos)| {
            let prev_idx = if i == 0 {
                if closed { n - 1 } else { 0 }
            } else {
                i - 1
            };
            let next_idx = if i + 1 >= n {
                if closed { 0 } else { n - 1 }
            } else {
                i + 1
            };
            let tx = (positions[next_idx][0] - positions[prev_idx][0]) / 6.0;
            let ty = (positions[next_idx][1] - positions[prev_idx][1]) / 6.0;
            BezierNode {
                pos,
                handle_in: [pos[0] - tx, pos[1] - ty],
                handle_out: [pos[0] + tx, pos[1] + ty],
                smooth: true,
            }
        })
        .collect()
}

/// Extract contour loops from `mask`, transform each vertex via `map_pt`, simplify with
/// [`rdp_closed`], and fit smooth Catmull–Rom cubic Bézier nodes.
fn contours_to_closed_nodes<F>(mask: &SelectionMask, tol: f32, map_pt: F) -> Vec<Vec<BezierNode>>
where
    F: Fn([f32; 2]) -> [f32; 2],
{
    extract_contour_loops(mask.contour_edges())
        .into_iter()
        .filter_map(|poly| {
            let pts: Vec<[f32; 2]> = poly.into_iter().map(|(x, y)| map_pt([x, y])).collect();
            let simplified = rdp_closed(&pts, tol);
            (simplified.len() >= 3).then(|| build_catmull_rom_nodes(&simplified, true))
        })
        .collect()
}

/// Convert the contour loops of a [`SelectionMask`] into closed cubic Bézier [`VectorShapeItem`]s.
///
/// Extracts closed loops via [`extract_contour_loops`], simplifies each loop with
/// Ramer–Douglas–Peucker (`tolerance_px.clamp(0.5, 20.0)`), and fits smooth Catmull–Rom handles.
pub fn selection_to_vector_paths<F: FnMut() -> u64>(
    selection: &SelectionMask,
    tolerance_px: f32,
    stroke_rgb: [u8; 3],
    fill_rgb: Option<[u8; 3]>,
    mut alloc_id: F,
) -> Vec<VectorShapeItem> {
    if selection.is_empty() {
        return Vec::new();
    }
    let tol = if tolerance_px.is_finite() {
        tolerance_px.clamp(0.5, 20.0)
    } else {
        0.5
    };
    let node_loops = contours_to_closed_nodes(selection, tol, |pt| pt);
    let mut items = Vec::with_capacity(node_loops.len());
    for nodes in node_loops {
        let id = alloc_id();
        items.push(VectorShapeItem {
            id,
            name: format!("Path {id}"),
            shape_kind: None,
            visible: true,
            locked: false,
            opacity_pct: 100,
            blend_mode: BlendMode::Normal,
            closed: true,
            nodes,
            fill: fill_rgb.map(|c| [c[0], c[1], c[2], 255]),
            stroke: Some([stroke_rgb[0], stroke_rgb[1], stroke_rgb[2], 255]),
            stroke_width: 2.0,
            fill_rule: VectorFillRule::NonZero,
            fill_gradient: None,
            stroke_dash: Vec::new(),
            stroke_cap: VectorLineCap::Round,
            stroke_join: VectorLineJoin::Round,
            stroke_align: VectorStrokeAlign::Center,
            angle_rad: 0.0,
            live_shape: None,
            text: None,
            blend: None,
        });
    }
    items
}

/// Flatten, simplify via Ramer–Douglas–Peucker (`tolerance_px.clamp(0.5, 25.0)`), and refit
/// smooth Catmull–Rom cubic handles on `item`.
///
/// Skips text items and paths with `< 2` nodes. Returns `true` if `item.nodes` changed.
pub fn simplify_vector_path(item: &mut VectorShapeItem, tolerance_px: f32) -> bool {
    if item.is_text() || item.nodes.len() < 2 {
        return false;
    }
    let tol = if tolerance_px.is_finite() {
        tolerance_px.clamp(0.5, 25.0)
    } else {
        0.5
    };
    let flattened = flatten_bezier_path(item, 12);
    let simplified = if item.closed {
        rdp_closed(&flattened, tol)
    } else {
        rdp_open(&flattened, tol)
    };
    let min_nodes = if item.closed { 3 } else { 2 };
    if simplified.len() < min_nodes {
        return false;
    }
    let new_nodes = build_catmull_rom_nodes(&simplified, item.closed);
    if new_nodes == item.nodes {
        return false;
    }
    item.nodes = new_nodes;
    item.shape_kind = None;
    true
}

/// Reverse the node direction of `item` and swap `handle_in` / `handle_out` on every node.
///
/// Skips text items and paths with `< 2` nodes. Returns `true` if modified.
pub fn reverse_vector_path(item: &mut VectorShapeItem) -> bool {
    if item.is_text() || item.nodes.len() < 2 {
        return false;
    }
    for node in &mut item.nodes {
        std::mem::swap(&mut node.handle_in, &mut node.handle_out);
    }
    item.nodes.reverse();
    item.shape_kind = None;
    true
}

/// Set `item.closed = closed` if `!item.is_text()`, `item.nodes.len() >= 2`, and value changed.
pub fn set_vector_path_closed(item: &mut VectorShapeItem, closed: bool) -> bool {
    if item.is_text() || item.nodes.len() < 2 || item.closed == closed {
        return false;
    }
    item.closed = closed;
    if !closed {
        item.shape_kind = None;
    }
    true
}

/// Subdivide every segment of `item` at `t = 0.5` using exact de Casteljau midpoint splitting.
///
/// Skips text items and paths with `< 2` nodes. Returns `true` if modified.
pub fn subdivide_vector_path(item: &mut VectorShapeItem) -> bool {
    let n = item.nodes.len();
    if item.is_text() || n < 2 {
        return false;
    }
    let seg_count = if item.closed { n } else { n - 1 };
    for seg_idx in (0..seg_count).rev() {
        split_segment_at_midpoint(item, seg_idx);
    }
    item.shape_kind = None;
    true
}

/// Convert all nodes of `item` to either smooth Catmull–Rom tangent handles (`smooth = true`)
/// or sharp corner nodes with collapsed handles (`smooth = false`).
///
/// Skips text items and paths with `< 2` nodes. Returns `true` if any node changed.
pub fn set_vector_path_nodes_smooth(item: &mut VectorShapeItem, smooth: bool) -> bool {
    if item.is_text() || item.nodes.len() < 2 {
        return false;
    }
    let new_nodes = if smooth {
        let positions: Vec<[f32; 2]> = item.nodes.iter().map(|n| n.pos).collect();
        build_catmull_rom_nodes(&positions, item.closed)
    } else {
        item.nodes
            .iter()
            .map(|n| BezierNode::corner(n.pos))
            .collect()
    };
    if new_nodes == item.nodes {
        return false;
    }
    item.nodes = new_nodes;
    item.shape_kind = None;
    true
}

/// Reorder `items` according to `op` for items whose `id` is in `selected_ids`.
///
/// Preserves the relative order of multi-selected items (and of unselected items).
/// Vector items draw bottom-to-top (`index 0` is back/bottom, `index len - 1` is front/top).
/// Returns `true` if the slice order changed.
pub fn reorder_vector_items(
    items: &mut [VectorShapeItem],
    selected_ids: &[u64],
    op: PathOrderOp,
) -> bool {
    if items.len() < 2 || selected_ids.is_empty() {
        return false;
    }
    let mut is_selected: Vec<bool> = items
        .iter()
        .map(|it| selected_ids.contains(&it.id))
        .collect();
    if !is_selected.iter().any(|&s| s) || is_selected.iter().all(|&s| s) {
        return false;
    }

    match op {
        PathOrderOp::BringToFront => {
            if is_selected.iter().skip_while(|&&s| !s).all(|&s| s) {
                return false;
            }
            items.sort_by_key(|it| selected_ids.contains(&it.id));
            true
        }
        PathOrderOp::SendToBack => {
            if is_selected.iter().skip_while(|&&s| s).all(|&s| !s) {
                return false;
            }
            items.sort_by_key(|it| !selected_ids.contains(&it.id));
            true
        }
        PathOrderOp::BringForward => {
            let mut changed = false;
            for i in (0..items.len() - 1).rev() {
                if is_selected[i] && !is_selected[i + 1] {
                    items.swap(i, i + 1);
                    is_selected.swap(i, i + 1);
                    changed = true;
                }
            }
            changed
        }
        PathOrderOp::SendBackward => {
            let mut changed = false;
            for i in 1..items.len() {
                if is_selected[i] && !is_selected[i - 1] {
                    items.swap(i, i - 1);
                    is_selected.swap(i, i - 1);
                    changed = true;
                }
            }
            changed
        }
    }
}

/// Fill the interior coverage of `items` onto `dst_rgba` using [`EditFillParams`].
///
/// Rasterizes `items` to a temporary [`SelectionMask`] via
/// [`rasterize_vector_items_to_selection_mask`] and applies [`apply_edit_fill_rgba`].
#[allow(clippy::too_many_arguments)]
pub fn fill_vector_paths_onto_rgba(
    doc_id: u64,
    layer_id: u64,
    dst_rgba: &mut [u8],
    width: u32,
    height: u32,
    items: &[VectorShapeItem],
    fill_params: &EditFillParams,
    pattern: Option<&PatternTile>,
    alpha_locked: bool,
) -> Option<PixelPatchUndo> {
    if width == 0 || height == 0 || items.is_empty() {
        return None;
    }
    let expected = (width as usize)
        .checked_mul(height as usize)?
        .checked_mul(4)?;
    if dst_rgba.len() != expected {
        return None;
    }

    // Closed paths without an explicit vector `fill` (e.g. Pen paths) still fill their interior.
    let needs_fill_norm = items
        .iter()
        .any(|it| it.visible && it.opacity_pct > 0 && it.closed && it.fill.is_none());
    let mask = if needs_fill_norm {
        let normalized: Vec<VectorShapeItem> = items
            .iter()
            .map(|it| {
                if it.visible && it.opacity_pct > 0 && it.closed && it.fill.is_none() {
                    let mut c = it.clone();
                    c.fill = Some([255, 255, 255, 255]);
                    c.stroke = None;
                    c
                } else {
                    it.clone()
                }
            })
            .collect();
        rasterize_vector_items_to_selection_mask(&normalized, width, height)
    } else {
        rasterize_vector_items_to_selection_mask(items, width, height)
    };

    if mask.is_empty() {
        return None;
    }

    let mut params = *fill_params;
    params.preserve_transparency = params.preserve_transparency || alpha_locked;
    apply_edit_fill_rgba(
        doc_id,
        layer_id,
        dst_rgba,
        width,
        height,
        Some(&mask),
        pattern,
        params,
    )
}

/// Stroke each vector item in `items` onto `dst_rgba` using [`stroke_polyline_with_brush`],
/// accumulating a single atomic [`PixelPatchUndo`] across all items.
/// Adaptive cubic Bézier flattening via de Casteljau subdivision until chord deviation
/// `<= flatness_px` (capped at recursion depth 8 so huge curves never explode).
fn flatten_cubic_adaptive(
    p0: [f32; 2],
    p1: [f32; 2],
    p2: [f32; 2],
    p3: [f32; 2],
    flatness_sq: f32,
    depth: u8,
    out: &mut Vec<[f32; 2]>,
) {
    // Check max squared distance of control points p1, p2 from line segment p0..p3
    let dx = p3[0] - p0[0];
    let dy = p3[1] - p0[1];
    let len_sq = dx * dx + dy * dy;
    let flat = if len_sq <= 1e-6 {
        let d1 = (p1[0] - p0[0]).powi(2) + (p1[1] - p0[1]).powi(2);
        let d2 = (p2[0] - p0[0]).powi(2) + (p2[1] - p0[1]).powi(2);
        d1.max(d2) <= flatness_sq
    } else {
        let c1 = (p1[0] - p0[0]) * dy - (p1[1] - p0[1]) * dx;
        let c2 = (p2[0] - p0[0]) * dy - (p2[1] - p0[1]) * dx;
        (c1 * c1).max(c2 * c2) <= flatness_sq * len_sq
    };
    if flat || depth >= 8 {
        out.push(p3);
        return;
    }
    let m01 = [(p0[0] + p1[0]) * 0.5, (p0[1] + p1[1]) * 0.5];
    let m12 = [(p1[0] + p2[0]) * 0.5, (p1[1] + p2[1]) * 0.5];
    let m23 = [(p2[0] + p3[0]) * 0.5, (p2[1] + p3[1]) * 0.5];
    let m012 = [(m01[0] + m12[0]) * 0.5, (m01[1] + m12[1]) * 0.5];
    let m123 = [(m12[0] + m23[0]) * 0.5, (m12[1] + m23[1]) * 0.5];
    let mid = [(m012[0] + m123[0]) * 0.5, (m012[1] + m123[1]) * 0.5];
    flatten_cubic_adaptive(p0, m01, m012, mid, flatness_sq, depth + 1, out);
    flatten_cubic_adaptive(mid, m123, m23, p3, flatness_sq, depth + 1, out);
}

fn flatten_bezier_path_adaptive(item: &VectorShapeItem, flatness_px: f32) -> Vec<[f32; 2]> {
    let n = item.nodes.len();
    if n == 0 {
        return Vec::new();
    }
    let mut out = vec![item.nodes[0].pos];
    if n == 1 {
        return out;
    }
    let flatness_sq = flatness_px.max(0.05).powi(2);
    let seg_count = if item.closed { n } else { n - 1 };
    for i in 0..seg_count {
        let a = &item.nodes[i];
        let b = &item.nodes[(i + 1) % n];
        flatten_cubic_adaptive(
            a.pos,
            a.handle_out,
            b.handle_in,
            b.pos,
            flatness_sq,
            0,
            &mut out,
        );
    }
    out
}

#[allow(clippy::too_many_arguments)]
pub fn stroke_vector_paths_onto_rgba(
    doc_id: u64,
    layer_id: u64,
    dst_rgba: &mut [u8],
    width: u32,
    height: u32,
    items: &[VectorShapeItem],
    brush_params: &BrushStrokeParams,
    selection_clip: Option<&SelectionMask>,
) -> Option<PixelPatchUndo> {
    if width == 0 || height == 0 || items.is_empty() {
        return None;
    }
    let expected = (width as usize)
        .checked_mul(height as usize)?
        .checked_mul(4)?;
    if dst_rgba.len() != expected {
        return None;
    }

    let mut undos: Vec<PixelPatchUndo> = Vec::new();
    let mut total_rect: Option<PixelRect> = None;

    for item in items {
        let raw_pts = flatten_bezier_path_adaptive(item, 0.5);
        if raw_pts.is_empty() {
            continue;
        }
        let mut poly: Vec<(f32, f32)> = raw_pts.into_iter().map(|[x, y]| (x, y)).collect();
        if item.closed
            && poly.len() >= 2
            && let (Some(&first), Some(&last)) = (poly.first(), poly.last())
            && (last.0 - first.0).hypot(last.1 - first.1) > 1e-4
        {
            poly.push(first);
        }
        if let Some(undo) = stroke_polyline_with_brush(
            doc_id,
            layer_id,
            width,
            height,
            dst_rgba,
            selection_clip,
            brush_params.clone(),
            &poly,
        ) {
            total_rect = PixelRect::union_opt(total_rect, Some(undo.rect));
            undos.push(undo);
        }
    }

    if undos.is_empty() {
        return None;
    }
    if undos.len() == 1 {
        return undos.pop();
    }

    let rect = total_rect?;
    let after = extract_rgba_patch(dst_rgba, width, rect);
    let mut before = after.clone();
    let rw = rect.width();
    for undo in undos.iter().rev() {
        let local_rect = PixelRect {
            x0: undo.rect.x0 - rect.x0,
            y0: undo.rect.y0 - rect.y0,
            x1: undo.rect.x1 - rect.x0,
            y1: undo.rect.y1 - rect.y0,
        };
        apply_rgba_patch(&mut before, rw, local_rect, &undo.before);
    }
    if before == after {
        return None;
    }

    Some(PixelPatchUndo {
        doc_id,
        layer_id,
        rect,
        before,
        after,
    })
}

/// Combine two or more closed non-text [`VectorShapeItem`]s with a boolean set operation
/// (`Union`, `Subtract`, `Intersect`, or `Exclude`) over a supersampled local raster grid,
/// tracing the resulting contour loops back into smooth cubic Bézier [`VectorShapeItem`]s.
///
/// Output paths inherit styling (`fill`, `stroke`, `stroke_width`, `opacity_pct`, `blend_mode`,
/// `visible`) from the first closed item. Returns an empty `Vec` if fewer than 2 closed paths
/// are supplied or the resulting region is empty.
pub fn boolean_vector_paths(
    items: &[VectorShapeItem],
    op: BooleanPathOp,
    next_id: &mut u64,
    canvas_w: u32,
    canvas_h: u32,
) -> Vec<VectorShapeItem> {
    let closed_items: Vec<&VectorShapeItem> = items
        .iter()
        .filter(|item| item.closed && !item.is_text() && item.nodes.len() >= 3)
        .collect();
    if closed_items.len() < 2 {
        return Vec::new();
    }

    let mut min_x = f32::INFINITY;
    let mut min_y = f32::INFINITY;
    let mut max_x = f32::NEG_INFINITY;
    let mut max_y = f32::NEG_INFINITY;
    for item in &closed_items {
        if let Some([ix0, iy0, ix1, iy1]) = item.bounds() {
            min_x = min_x.min(ix0);
            min_y = min_y.min(iy0);
            max_x = max_x.max(ix1);
            max_y = max_y.max(iy1);
        }
    }
    if !min_x.is_finite() || !min_y.is_finite() || !max_x.is_finite() || !max_y.is_finite() {
        return Vec::new();
    }

    let mut bx0 = min_x.floor() - 4.0;
    let mut by0 = min_y.floor() - 4.0;
    let mut bx1 = max_x.ceil() + 4.0;
    let mut by1 = max_y.ceil() + 4.0;
    if canvas_w > 0 && canvas_h > 0 {
        let cw = canvas_w as f32;
        let ch = canvas_h as f32;
        bx0 = bx0.clamp(0.0, cw);
        bx1 = bx1.clamp(0.0, cw);
        by0 = by0.clamp(0.0, ch);
        by1 = by1.clamp(0.0, ch);
    }

    let bw = bx1 - bx0;
    let bh = by1 - by0;
    if bw <= 0.0 || bh <= 0.0 {
        return Vec::new();
    }

    let scale = if (bw * 2.0) <= 1536.0 && (bh * 2.0) <= 1536.0 {
        2.0
    } else {
        1.0
    };
    let grid_w = (bw * scale).ceil().max(1.0) as u32;
    let grid_h = (bh * scale).ceil().max(1.0) as u32;

    let rasterize_local = |item: &VectorShapeItem| -> SelectionMask {
        let mut cloned = item.clone();
        cloned.visible = true;
        cloned.opacity_pct = 100;
        cloned.blend_mode = BlendMode::Normal;
        cloned.fill = Some([255, 255, 255, 255]);
        cloned.stroke = None;
        cloned.stroke_width = 0.0;
        for node in &mut cloned.nodes {
            node.pos = [(node.pos[0] - bx0) * scale, (node.pos[1] - by0) * scale];
            node.handle_in = [
                (node.handle_in[0] - bx0) * scale,
                (node.handle_in[1] - by0) * scale,
            ];
            node.handle_out = [
                (node.handle_out[0] - bx0) * scale,
                (node.handle_out[1] - by0) * scale,
            ];
        }
        rasterize_vector_items_to_selection_mask(&[cloned], grid_w, grid_h)
    };

    let mut acc = rasterize_local(closed_items[0]).raw_mask().to_vec();
    for &item in &closed_items[1..] {
        let b_mask = rasterize_local(item);
        let b = b_mask.raw_mask();
        match op {
            BooleanPathOp::Union => {
                for (a, &bv) in acc.iter_mut().zip(b.iter()) {
                    *a = (*a).max(bv);
                }
            }
            BooleanPathOp::Subtract => {
                for (a, &bv) in acc.iter_mut().zip(b.iter()) {
                    if bv >= 128 {
                        *a = 0;
                    }
                }
            }
            BooleanPathOp::Intersect => {
                for (a, &bv) in acc.iter_mut().zip(b.iter()) {
                    *a = (*a).min(bv);
                }
            }
            BooleanPathOp::Exclude => {
                for (a, &bv) in acc.iter_mut().zip(b.iter()) {
                    *a = if (*a >= 128) ^ (bv >= 128) { 255 } else { 0 };
                }
            }
        }
    }

    let mut combined = SelectionMask::new_empty(grid_w, grid_h);
    combined.raw_mask_mut().copy_from_slice(&acc);
    combined.rebuild_cache();
    if combined.is_empty() {
        return Vec::new();
    }

    let template = closed_items[0];
    let node_loops = contours_to_closed_nodes(&combined, 0.8, |pt| {
        [pt[0] / scale + bx0, pt[1] / scale + by0]
    });
    let mut result = Vec::with_capacity(node_loops.len());
    for nodes in node_loops {
        let id = *next_id;
        *next_id += 1;
        result.push(VectorShapeItem {
            id,
            name: format!("Path {id}"),
            shape_kind: None,
            visible: template.visible,
            locked: false,
            opacity_pct: template.opacity_pct,
            blend_mode: template.blend_mode,
            closed: true,
            nodes,
            fill: template.fill,
            stroke: template.stroke,
            stroke_width: template.stroke_width,
            fill_rule: template.fill_rule,
            fill_gradient: template.fill_gradient,
            stroke_dash: template.stroke_dash.clone(),
            stroke_cap: template.stroke_cap,
            stroke_join: template.stroke_join,
            stroke_align: template.stroke_align,
            angle_rad: 0.0,
            live_shape: None,
            text: None,
            blend: None,
        });
    }
    result
}

/// Trace the alpha silhouette (`alpha >= 128`) of a [`RasterizedTextBitmap`] into closed cubic
/// Bézier [`VectorShapeItem`]s ("Convert Text to Paths").
///
/// Pads the raster mask with a 1px zero border so contours touching bitmap edges close cleanly,
/// simplifies with Ramer–Douglas–Peucker (`0.75px`), and fits Catmull–Rom handles.
pub fn rasterized_text_to_vector_paths(
    item: &VectorShapeItem,
    bitmap: &RasterizedTextBitmap,
    next_id: &mut u64,
) -> Vec<VectorShapeItem> {
    if bitmap.width == 0 || bitmap.height == 0 {
        return Vec::new();
    }
    let w = bitmap.width as usize;
    let h = bitmap.height as usize;
    let Some(expected_len) = w.checked_mul(h).and_then(|n| n.checked_mul(4)) else {
        return Vec::new();
    };
    if bitmap.rgba.len() < expected_len {
        return Vec::new();
    }

    let mw = bitmap.width + 2;
    let mh = bitmap.height + 2;
    let mut mask = SelectionMask::new_empty(mw, mh);
    {
        let raw = mask.raw_mask_mut();
        let mwu = mw as usize;
        for y in 0..h {
            let src_row = y * w;
            let dst_row = (y + 1) * mwu + 1;
            for x in 0..w {
                if bitmap.rgba[(src_row + x) * 4 + 3] >= 128 {
                    raw[dst_row + x] = 255;
                }
            }
        }
    }
    mask.rebuild_cache();
    if mask.is_empty() {
        return Vec::new();
    }

    let ox = bitmap.origin_x as f32;
    let oy = bitmap.origin_y as f32;
    let node_loops =
        contours_to_closed_nodes(&mask, 0.75, |pt| [ox + pt[0] - 1.0, oy + pt[1] - 1.0]);
    let mut result = Vec::with_capacity(node_loops.len());
    for nodes in node_loops {
        let id = *next_id;
        *next_id += 1;
        result.push(VectorShapeItem {
            id,
            name: format!("Path {id}"),
            shape_kind: None,
            visible: item.visible,
            locked: false,
            opacity_pct: item.opacity_pct,
            blend_mode: item.blend_mode,
            closed: true,
            nodes,
            fill: item.fill,
            stroke: None,
            stroke_width: 0.0,
            fill_rule: VectorFillRule::NonZero,
            fill_gradient: None,
            stroke_dash: Vec::new(),
            stroke_cap: VectorLineCap::Round,
            stroke_join: VectorLineJoin::Round,
            stroke_align: VectorStrokeAlign::Center,
            angle_rad: 0.0,
            live_shape: None,
            text: None,
            blend: None,
        });
    }
    result
}

/// Expand (Outline) the stroke of a vector shape into closed filled vector contour path(s).
/// Converts the shape's stroke color into the new path's fill and clears its stroke.
pub fn expand_vector_stroke(
    item: &VectorShapeItem,
    next_id: &mut u64,
    doc_w: u32,
    doc_h: u32,
) -> Vec<VectorShapeItem> {
    let Some(stroke_rgba) = item.stroke else {
        return Vec::new();
    };
    if item.stroke_width <= 0.0 || doc_w == 0 || doc_h == 0 {
        return Vec::new();
    }
    let mut stroke_only = item.clone();
    stroke_only.fill = None;
    let rgba = render_vector_layer_rgba(&[stroke_only], doc_w, doc_h);
    let mut mask = SelectionMask::new_empty(doc_w, doc_h);
    for (dst, px) in mask.raw_mask_mut().iter_mut().zip(rgba.as_chunks::<4>().0) {
        *dst = px[3];
    }
    mask.rebuild_cache();
    if mask.is_empty() {
        return Vec::new();
    }
    let node_loops = contours_to_closed_nodes(&mask, 1.0, |pt| pt);
    let mut out = Vec::with_capacity(node_loops.len());
    for nodes in node_loops {
        let id = *next_id;
        *next_id += 1;
        out.push(VectorShapeItem {
            id,
            name: format!("{} Outline {id}", item.display_name()),
            shape_kind: None,
            visible: item.visible,
            locked: false,
            opacity_pct: item.opacity_pct,
            blend_mode: item.blend_mode,
            closed: true,
            nodes,
            fill: Some(stroke_rgba),
            fill_rule: VectorFillRule::EvenOdd,
            fill_gradient: None,
            stroke: None,
            stroke_width: 0.0,
            stroke_dash: Vec::new(),
            stroke_cap: VectorLineCap::Round,
            stroke_join: VectorLineJoin::Round,
            stroke_align: VectorStrokeAlign::Center,
            angle_rad: 0.0,
            live_shape: None,
            text: None,
            blend: None,
        });
    }
    out
}

/// Offset a closed vector shape outward (`offset_px > 0`) or inward (`offset_px < 0`) by tracing
/// the expanded/contracted fill mask back into clean closed Bézier contour(s).
pub fn offset_vector_path(
    item: &VectorShapeItem,
    next_id: &mut u64,
    offset_px: i32,
    doc_w: u32,
    doc_h: u32,
) -> Vec<VectorShapeItem> {
    if offset_px == 0 || doc_w == 0 || doc_h == 0 {
        return Vec::new();
    }
    let mut fill_only = item.clone();
    if fill_only.closed {
        if fill_only.fill.is_none() {
            fill_only.fill = Some([255, 255, 255, 255]);
        }
        fill_only.stroke = None;
        fill_only.stroke_width = 0.0;
    }
    let mut mask =
        rasterize_vector_items_to_selection_mask(std::slice::from_ref(&fill_only), doc_w, doc_h);
    if mask.is_empty() {
        return Vec::new();
    }
    let radius = offset_px.unsigned_abs();
    if offset_px > 0 {
        mask.expand(radius);
    } else {
        mask.contract(radius);
    }
    if mask.is_empty() {
        return Vec::new();
    }
    let node_loops = contours_to_closed_nodes(&mask, 1.0, |pt| pt);
    let mut out = Vec::with_capacity(node_loops.len());
    for nodes in node_loops {
        let id = *next_id;
        *next_id += 1;
        out.push(VectorShapeItem {
            id,
            name: format!("{} Offset {id}", item.display_name()),
            shape_kind: None,
            visible: item.visible,
            locked: false,
            opacity_pct: item.opacity_pct,
            blend_mode: item.blend_mode,
            closed: true,
            nodes,
            fill: item.fill,
            fill_rule: item.fill_rule,
            fill_gradient: item.fill_gradient,
            stroke: item.stroke,
            stroke_width: item.stroke_width,
            stroke_dash: item.stroke_dash.clone(),
            stroke_cap: item.stroke_cap,
            stroke_join: item.stroke_join,
            stroke_align: item.stroke_align,
            angle_rad: 0.0,
            live_shape: None,
            text: None,
            blend: None,
        });
    }
    out
}

/// Join two open vector paths by connecting their closest endpoints into one continuous path.
/// Automatically reverses `b` (or `a`) so the closest endpoints meet cleanly.
pub fn join_vector_paths(
    a: &VectorShapeItem,
    b: &VectorShapeItem,
    new_id: u64,
) -> Option<VectorShapeItem> {
    if a.closed || b.closed || a.nodes.is_empty() || b.nodes.is_empty() {
        return None;
    }
    let d_sq = |p: [f32; 2], q: [f32; 2]| (p[0] - q[0]).powi(2) + (p[1] - q[1]).powi(2);
    let a0 = a.nodes.first()?.pos;
    let a1 = a.nodes.last()?.pos;
    let b0 = b.nodes.first()?.pos;
    let b1 = b.nodes.last()?.pos;

    let candidates = [
        (d_sq(a1, b0), false, false),
        (d_sq(a1, b1), false, true),
        (d_sq(a0, b0), true, false),
        (d_sq(a0, b1), true, true),
    ];
    let (_, rev_a, rev_b) = candidates
        .into_iter()
        .min_by(|x, y| x.0.total_cmp(&y.0))
        .unwrap();

    let mut a_copy = a.clone();
    let mut b_copy = b.clone();
    if rev_a {
        reverse_vector_path(&mut a_copy);
    }
    if rev_b {
        reverse_vector_path(&mut b_copy);
    }
    let mut nodes = a_copy.nodes;
    // Merge coincident junction node if within 1px
    if let (Some(last), Some(first)) = (nodes.last_mut(), b_copy.nodes.first())
        && d_sq(last.pos, first.pos) <= 1.0
    {
        last.handle_out = first.handle_out;
        nodes.extend(b_copy.nodes.into_iter().skip(1));
    } else {
        nodes.extend(b_copy.nodes);
    }

    Some(VectorShapeItem {
        id: new_id,
        name: format!("Joined Path {new_id}"),
        shape_kind: None,
        visible: a.visible,
        locked: false,
        opacity_pct: a.opacity_pct,
        blend_mode: a.blend_mode,
        closed: false,
        nodes,
        fill: a.fill,
        fill_rule: a.fill_rule,
        fill_gradient: a.fill_gradient,
        stroke: a.stroke.or(b.stroke),
        stroke_width: a.stroke_width.max(b.stroke_width),
        stroke_dash: a.stroke_dash.clone(),
        stroke_cap: a.stroke_cap,
        stroke_join: a.stroke_join,
        stroke_align: a.stroke_align,
        angle_rad: 0.0,
        live_shape: None,
        text: None,
        blend: None,
    })
}

/// Tangent mode for a single Bézier anchor node.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum VectorNodeKind {
    /// Sharp corner: both tangent handles collapsed onto the anchor position (`smooth = false`).
    Corner,
    /// Broken corner / Cusp: two independent tangent handles that can bend at any angle (`smooth = false`).
    Cusp,
    /// Smooth curve: collinear mirrored tangent handles (`smooth = true`).
    Smooth,
}

/// Convert anchor node `idx` to [`VectorNodeKind`] (`Corner`, `Cusp`, or `Smooth`).
pub fn set_vector_node_kind(item: &mut VectorShapeItem, idx: usize, kind: VectorNodeKind) -> bool {
    let n = item.nodes.len();
    if idx >= n {
        return false;
    }
    item.live_shape = None;
    let cur = item.nodes[idx].pos;
    let hin_dist =
        (item.nodes[idx].handle_in[0] - cur[0]).hypot(item.nodes[idx].handle_in[1] - cur[1]);
    let hout_dist =
        (item.nodes[idx].handle_out[0] - cur[0]).hypot(item.nodes[idx].handle_out[1] - cur[1]);

    let synthesize_handles = |item: &mut VectorShapeItem| {
        if n < 2 {
            return;
        }
        let prev_idx = if idx == 0 {
            if item.closed { n - 1 } else { 0 }
        } else {
            idx - 1
        };
        let next_idx = if idx + 1 >= n {
            if item.closed { 0 } else { n - 1 }
        } else {
            idx + 1
        };
        let prev = item.nodes[prev_idx].pos;
        let next = item.nodes[next_idx].pos;
        let tx = (next[0] - prev[0]) * 0.2;
        let ty = (next[1] - prev[1]) * 0.2;
        item.nodes[idx].handle_in = [cur[0] - tx, cur[1] - ty];
        item.nodes[idx].handle_out = [cur[0] + tx, cur[1] + ty];
    };

    match kind {
        VectorNodeKind::Corner => {
            item.nodes[idx].smooth = false;
            item.nodes[idx].handle_in = cur;
            item.nodes[idx].handle_out = cur;
        }
        VectorNodeKind::Cusp => {
            item.nodes[idx].smooth = false;
            if hin_dist < 1.0 && hout_dist < 1.0 {
                synthesize_handles(item);
            }
        }
        VectorNodeKind::Smooth => {
            item.nodes[idx].smooth = true;
            if hin_dist < 1.0 && hout_dist < 1.0 {
                synthesize_handles(item);
            } else if hout_dist >= hin_dist {
                let hout = item.nodes[idx].handle_out;
                item.nodes[idx].handle_in = [2.0 * cur[0] - hout[0], 2.0 * cur[1] - hout[1]];
            } else {
                let hin = item.nodes[idx].handle_in;
                item.nodes[idx].handle_out = [2.0 * cur[0] - hin[0], 2.0 * cur[1] - hin[1]];
            }
        }
    }
    true
}

/// Cut (split) a vector path at `node_idx`:
/// - For a closed path: opens the loop at `node_idx` (duplicating the split anchor at both ends).
/// - For an open path with `0 < node_idx < len - 1`: splits into two separate open paths.
pub fn cut_vector_path_at_node(
    item: &VectorShapeItem,
    node_idx: usize,
    next_id: &mut u64,
) -> Vec<VectorShapeItem> {
    let n = item.nodes.len();
    if n < 2 || node_idx >= n {
        return Vec::new();
    }
    if item.closed {
        let mut nodes = Vec::with_capacity(n + 1);
        for i in 0..=n {
            let mut nd = item.nodes[(node_idx + i) % n].clone();
            if i == 0 {
                nd.handle_in = nd.pos;
                nd.smooth = false;
            }
            if i == n {
                nd.handle_out = nd.pos;
                nd.smooth = false;
            }
            nodes.push(nd);
        }
        let id = *next_id;
        *next_id += 1;
        let mut out = item.clone();
        out.id = id;
        out.closed = false;
        out.live_shape = None;
        out.nodes = nodes;
        return vec![out];
    }
    if node_idx == 0 || node_idx >= n - 1 {
        return Vec::new();
    }
    let mut left_nodes = item.nodes[..=node_idx].to_vec();
    if let Some(last) = left_nodes.last_mut() {
        last.handle_out = last.pos;
        last.smooth = false;
    }
    let mut right_nodes = item.nodes[node_idx..].to_vec();
    if let Some(first) = right_nodes.first_mut() {
        first.handle_in = first.pos;
        first.smooth = false;
    }
    let id1 = *next_id;
    *next_id += 1;
    let id2 = *next_id;
    *next_id += 1;
    let mut left = item.clone();
    left.id = id1;
    left.live_shape = None;
    left.nodes = left_nodes;
    let mut right = item.clone();
    right.id = id2;
    right.live_shape = None;
    right.nodes = right_nodes;
    vec![left, right]
}

/// Slice a vector path directly on segment `seg_idx` at parameter `t ∈ (0.01, 0.99)`:
/// inserts an exact de Casteljau split node at `t` and immediately cuts the path into two
/// coincident disconnected endpoints (opening a closed path or splitting an open path in two).
pub fn slice_vector_path_at_segment(
    item: &VectorShapeItem,
    seg_idx: usize,
    t: f32,
    next_id: &mut u64,
) -> Vec<VectorShapeItem> {
    let mut tmp = item.clone();
    if !split_segment_at_t(&mut tmp, seg_idx, t) {
        return Vec::new();
    }
    cut_vector_path_at_node(&tmp, seg_idx + 1, next_id)
}

/// Break / delete the segment connecting `seg_idx -> (seg_idx + 1) % n` while keeping both
/// endpoint anchors intact:
/// - Closed path: opens the loop at that gap (rotates nodes so `next_idx` is first and `seg_idx` is last).
/// - Open path: splits into up to two open paths (`[..=seg_idx]` and `[next_idx..]`, dropping any `< 2`-node stub).
pub fn break_vector_segment(
    item: &VectorShapeItem,
    seg_idx: usize,
    next_id: &mut u64,
) -> Option<Vec<VectorShapeItem>> {
    let n = item.nodes.len();
    let seg_count = if item.closed { n } else { n.saturating_sub(1) };
    if n < 2 || seg_idx >= seg_count {
        return None;
    }
    if item.closed {
        let next_idx = (seg_idx + 1) % n;
        let mut nodes = Vec::with_capacity(n);
        for i in 0..n {
            let mut nd = item.nodes[(next_idx + i) % n].clone();
            if i == 0 {
                nd.handle_in = nd.pos;
            }
            if i + 1 == n {
                nd.handle_out = nd.pos;
            }
            nodes.push(nd);
        }
        let mut out = item.clone();
        out.closed = false;
        out.live_shape = None;
        out.nodes = nodes;
        return Some(vec![out]);
    }

    let mut out = Vec::new();
    if seg_idx >= 1 {
        let mut left_nodes = item.nodes[..=seg_idx].to_vec();
        if let Some(last) = left_nodes.last_mut() {
            last.handle_out = last.pos;
        }
        let mut left = item.clone();
        left.id = *next_id;
        *next_id += 1;
        left.closed = false;
        left.live_shape = None;
        left.nodes = left_nodes;
        out.push(left);
    }
    let next_idx = seg_idx + 1;
    if n - next_idx >= 2 {
        let mut right_nodes = item.nodes[next_idx..].to_vec();
        if let Some(first) = right_nodes.first_mut() {
            first.handle_in = first.pos;
        }
        let mut right = item.clone();
        right.id = *next_id;
        *next_id += 1;
        right.closed = false;
        right.live_shape = None;
        right.nodes = right_nodes;
        out.push(right);
    }
    Some(out)
}

/// Extract / detach a single cubic segment `(seg_idx -> next_idx)` as a standalone 2-node open path.
pub fn detach_vector_segment(
    item: &VectorShapeItem,
    seg_idx: usize,
    new_id: u64,
) -> Option<VectorShapeItem> {
    let n = item.nodes.len();
    let seg_count = if item.closed { n } else { n.saturating_sub(1) };
    if n < 2 || seg_idx >= seg_count {
        return None;
    }
    let next_idx = (seg_idx + 1) % n;
    let mut a = item.nodes[seg_idx].clone();
    a.handle_in = a.pos;
    let mut b = item.nodes[next_idx].clone();
    b.handle_out = b.pos;

    let mut seg = item.clone();
    seg.id = new_id;
    seg.name = format!("{} Segment", item.display_name());
    seg.closed = false;
    seg.live_shape = None;
    seg.shape_kind = None;
    seg.fill = None;
    seg.fill_gradient = None;
    if seg.stroke.is_none() {
        seg.stroke = item.fill.or(Some([255, 255, 255, 255]));
        if seg.stroke_width <= 0.0 {
            seg.stroke_width = 2.0;
        }
    }
    seg.nodes = vec![a, b];
    Some(seg)
}

/// Convert segment `seg_idx -> next_idx` into a straight line by collapsing its inner handles.
pub fn convert_segment_to_line(item: &mut VectorShapeItem, seg_idx: usize) -> bool {
    let n = item.nodes.len();
    let seg_count = if item.closed { n } else { n.saturating_sub(1) };
    if n < 2 || seg_idx >= seg_count {
        return false;
    }
    let next_idx = (seg_idx + 1) % n;
    let p0 = item.nodes[seg_idx].pos;
    let p3 = item.nodes[next_idx].pos;
    if item.nodes[seg_idx].handle_out == p0 && item.nodes[next_idx].handle_in == p3 {
        return false;
    }
    item.nodes[seg_idx].handle_out = p0;
    item.nodes[next_idx].handle_in = p3;
    item.nodes[seg_idx].smooth = false;
    item.nodes[next_idx].smooth = false;
    item.live_shape = None;
    true
}

/// Convert straight segment `seg_idx -> next_idx` into an editable cubic curve with 1/3 & 2/3 handles.
pub fn convert_segment_to_curve(item: &mut VectorShapeItem, seg_idx: usize) -> bool {
    let n = item.nodes.len();
    let seg_count = if item.closed { n } else { n.saturating_sub(1) };
    if n < 2 || seg_idx >= seg_count {
        return false;
    }
    let next_idx = (seg_idx + 1) % n;
    let p0 = item.nodes[seg_idx].pos;
    let p3 = item.nodes[next_idx].pos;
    item.nodes[seg_idx].handle_out = [p0[0] + (p3[0] - p0[0]) / 3.0, p0[1] + (p3[1] - p0[1]) / 3.0];
    item.nodes[next_idx].handle_in = [
        p0[0] + (p3[0] - p0[0]) * (2.0 / 3.0),
        p0[1] + (p3[1] - p0[1]) * (2.0 / 3.0),
    ];
    item.live_shape = None;
    true
}

/// Connect two endpoint nodes `(item_a, node_a)` and `(item_b, node_b)` with a new segment:
/// - Same open path's first & last nodes → closes the path.
/// - Two distinct open paths' endpoints → merges them into a single open path.
pub fn join_endpoints_with_segment(
    items: &mut Vec<VectorShapeItem>,
    a: (u64, usize),
    b: (u64, usize),
) -> bool {
    if a == b {
        return false;
    }
    if a.0 == b.0 {
        let Some(item) = items.iter_mut().find(|it| it.id == a.0 && it.is_editable()) else {
            return false;
        };
        if item.closed || item.nodes.len() < 2 {
            return false;
        }
        let last = item.nodes.len() - 1;
        if (a.1 == 0 && b.1 == last) || (b.1 == 0 && a.1 == last) {
            item.closed = true;
            item.live_shape = None;
            return true;
        }
        return false;
    }

    let Some(idx_a) = items.iter().position(|it| it.id == a.0 && it.is_editable()) else {
        return false;
    };
    let Some(idx_b) = items.iter().position(|it| it.id == b.0 && it.is_editable()) else {
        return false;
    };
    if items[idx_a].closed
        || items[idx_b].closed
        || items[idx_a].nodes.is_empty()
        || items[idx_b].nodes.is_empty()
    {
        return false;
    }
    let last_a = items[idx_a].nodes.len() - 1;
    let last_b = items[idx_b].nodes.len() - 1;
    if (a.1 != 0 && a.1 != last_a) || (b.1 != 0 && b.1 != last_b) {
        return false;
    }

    // Orient path A so endpoint `a.1` is at the end, and path B so endpoint `b.1` is at the start.
    if a.1 == 0 && last_a > 0 {
        reverse_vector_path(&mut items[idx_a]);
    }
    let mut b_item = items.remove(idx_b);
    let target_idx_a = if idx_b < idx_a { idx_a - 1 } else { idx_a };
    if b.1 == last_b && last_b > 0 {
        reverse_vector_path(&mut b_item);
    }
    let target = &mut items[target_idx_a];
    target.live_shape = None;
    target.nodes.extend(b_item.nodes);
    true
}

#[cfg(test)]
mod tests {
    use painter_protocol::{
        BlendMode, BrushSmoothingMode, BrushStyleConfig, BrushTipShape, SelectionOp,
    };

    use super::*;
    use crate::engine::pattern::EditFillContent;

    fn test_brush(color: [u8; 3], size: f32) -> BrushStrokeParams {
        BrushStrokeParams {
            color,
            bg_color: [255, 255, 255],
            tip_shape: BrushTipShape::Round,
            size,
            hardness: 1.0,
            opacity: 1.0,
            flow: 1.0,
            spacing: 0.1,
            roundness: 1.0,
            angle_deg: 0.0,
            smoothing_mode: BrushSmoothingMode::Off,
            smoothing_amount: 0.0,
            blend_mode: BlendMode::Normal,
            alpha_locked: false,
            eraser_mode: false,
            style: BrushStyleConfig::default(),
            custom_tip: None,
            art_ribbon: None,
        }
    }

    #[test]
    fn selection_to_vector_paths_extracts_simplified_closed_loop() {
        let mut sel = SelectionMask::new_empty(64, 64);
        sel.apply_rect(
            PixelRect {
                x0: 10,
                y0: 12,
                x1: 42,
                y1: 36,
            },
            SelectionOp::Replace,
        );
        let mut next_id = 100u64;
        let paths = selection_to_vector_paths(&sel, 1.0, [255, 0, 0], Some([0, 255, 0]), || {
            let id = next_id;
            next_id += 1;
            id
        });
        assert_eq!(paths.len(), 1);
        let p = &paths[0];
        assert_eq!(p.id, 100);
        assert!(p.closed);
        assert_eq!(p.nodes.len(), 4);
        assert_eq!(p.fill, Some([0, 255, 0, 255]));
        assert_eq!(p.stroke, Some([255, 0, 0, 255]));
        assert!(p.nodes.iter().all(|n| n.smooth));
    }

    #[test]
    fn simplify_vector_path_reduces_dense_polyline() {
        let mut nodes = Vec::new();
        for i in 0..=20 {
            let x = i as f32 * 5.0;
            let y = 10.0 + if i % 2 == 0 { 0.1 } else { -0.1 };
            nodes.push(BezierNode::corner([x, y]));
        }
        let mut item = VectorShapeItem {
            id: 1,
            name: "Dense".to_owned(),
            shape_kind: None,
            visible: true,
            locked: false,
            opacity_pct: 100,
            blend_mode: BlendMode::Normal,
            closed: false,
            nodes,
            fill: None,
            stroke: Some([0, 0, 0, 255]),
            stroke_width: 2.0,
            fill_rule: VectorFillRule::NonZero,
            fill_gradient: None,
            stroke_dash: Vec::new(),
            stroke_cap: VectorLineCap::Round,
            stroke_join: VectorLineJoin::Round,
            stroke_align: VectorStrokeAlign::Center,
            angle_rad: 0.0,
            live_shape: None,
            text: None,
            blend: None,
        };
        assert!(simplify_vector_path(&mut item, 1.0));
        assert_eq!(item.nodes.len(), 2);
        assert!((item.nodes[0].pos[0] - 0.0).abs() < 1e-4);
        assert!((item.nodes[1].pos[0] - 100.0).abs() < 1e-4);
    }

    #[test]
    fn reverse_vector_path_swaps_handles_and_order() {
        let mut item = VectorShapeItem {
            id: 2,
            name: "Curve".to_owned(),
            shape_kind: None,
            visible: true,
            locked: false,
            opacity_pct: 100,
            blend_mode: BlendMode::Normal,
            closed: false,
            nodes: vec![
                BezierNode {
                    pos: [0.0, 0.0],
                    handle_in: [-5.0, 0.0],
                    handle_out: [10.0, 5.0],
                    smooth: true,
                },
                BezierNode {
                    pos: [30.0, 0.0],
                    handle_in: [20.0, -5.0],
                    handle_out: [35.0, 0.0],
                    smooth: true,
                },
            ],
            fill: None,
            stroke: Some([0, 0, 0, 255]),
            stroke_width: 2.0,
            fill_rule: VectorFillRule::NonZero,
            fill_gradient: None,
            stroke_dash: Vec::new(),
            stroke_cap: VectorLineCap::Round,
            stroke_join: VectorLineJoin::Round,
            stroke_align: VectorStrokeAlign::Center,
            angle_rad: 0.0,
            live_shape: None,
            text: None,
            blend: None,
        };
        let orig_pts = flatten_bezier_path(&item, 16);
        assert!(reverse_vector_path(&mut item));
        assert_eq!(item.nodes[0].pos, [30.0, 0.0]);
        assert_eq!(item.nodes[0].handle_out, [20.0, -5.0]);
        assert_eq!(item.nodes[0].handle_in, [35.0, 0.0]);
        assert_eq!(item.nodes[1].pos, [0.0, 0.0]);
        assert_eq!(item.nodes[1].handle_in, [10.0, 5.0]);
        let rev_pts = flatten_bezier_path(&item, 16);
        assert_eq!(orig_pts.len(), rev_pts.len());
        for (a, b) in orig_pts.iter().zip(rev_pts.iter().rev()) {
            assert!((a[0] - b[0]).abs() < 1e-3 && (a[1] - b[1]).abs() < 1e-3);
        }
    }

    #[test]
    fn subdivide_vector_path_doubles_segments_preserving_curve() {
        let mut rect =
            VectorShapeItem::from_rect(3, 0.0, 0.0, 20.0, 10.0, 0.0, None, Some([0; 4]), 2.0);
        assert!(subdivide_vector_path(&mut rect));
        assert_eq!(rect.nodes.len(), 8);
        assert_eq!(rect.nodes[1].pos, [10.0, 0.0]);
        assert_eq!(rect.nodes[3].pos, [20.0, 5.0]);
        assert_eq!(rect.nodes[5].pos, [10.0, 10.0]);
        assert_eq!(rect.nodes[7].pos, [0.0, 5.0]);

        let mut line = VectorShapeItem::from_line(4, [0.0, 0.0], [10.0, 0.0], [0; 4], 1.0);
        assert!(subdivide_vector_path(&mut line));
        assert_eq!(line.nodes.len(), 3);
        assert_eq!(line.nodes[1].pos, [5.0, 0.0]);
    }

    #[test]
    fn set_vector_path_nodes_smooth_toggles_handles() {
        let mut rect =
            VectorShapeItem::from_rect(5, 0.0, 0.0, 12.0, 12.0, 0.0, None, Some([0; 4]), 1.0);
        assert!(set_vector_path_nodes_smooth(&mut rect, true));
        assert!(rect.nodes.iter().all(|n| n.smooth));
        // Node 0 at (0,0) has prev (0,12) and next (12,0): chord = (12, -12), / 6 = (2, -2)
        assert_eq!(rect.nodes[0].handle_in, [-2.0, 2.0]);
        assert_eq!(rect.nodes[0].handle_out, [2.0, -2.0]);
        // Calling again with same state is a no-op
        assert!(!set_vector_path_nodes_smooth(&mut rect, true));

        assert!(set_vector_path_nodes_smooth(&mut rect, false));
        assert!(
            rect.nodes
                .iter()
                .all(|n| !n.smooth && n.handle_in == n.pos && n.handle_out == n.pos)
        );
    }

    #[test]
    fn reorder_vector_items_preserves_relative_order() {
        let make = |id: u64| VectorShapeItem::from_line(id, [0.0, 0.0], [5.0, 5.0], [0; 4], 1.0);
        let ids = |v: &[VectorShapeItem]| v.iter().map(|i| i.id).collect::<Vec<_>>();

        let mut items = vec![make(1), make(2), make(3), make(4), make(5)];
        assert!(reorder_vector_items(
            &mut items,
            &[2, 4],
            PathOrderOp::BringForward
        ));
        assert_eq!(ids(&items), vec![1, 3, 2, 5, 4]);

        assert!(reorder_vector_items(
            &mut items,
            &[2, 4],
            PathOrderOp::SendToBack
        ));
        assert_eq!(ids(&items), vec![2, 4, 1, 3, 5]);
        assert!(!reorder_vector_items(
            &mut items,
            &[2, 4],
            PathOrderOp::SendToBack
        ));

        assert!(reorder_vector_items(
            &mut items,
            &[2, 4],
            PathOrderOp::BringToFront
        ));
        assert_eq!(ids(&items), vec![1, 3, 5, 2, 4]);

        assert!(reorder_vector_items(
            &mut items,
            &[2, 4],
            PathOrderOp::SendBackward
        ));
        assert_eq!(ids(&items), vec![1, 3, 2, 4, 5]);
    }

    #[test]
    fn fill_vector_paths_onto_rgba_fills_interior_and_returns_undo() {
        let (w, h) = (32u32, 32u32);
        let mut rgba = vec![0u8; (w * h * 4) as usize];
        let rect = VectorShapeItem::from_rect(10, 8.0, 8.0, 24.0, 24.0, 0.0, None, None, 0.0);
        let fill_params = EditFillParams {
            content: EditFillContent::Color([20, 140, 220]),
            fg_color: [0, 0, 0],
            bg_color: [255, 255, 255],
            blend_mode: BlendMode::Normal,
            opacity: 1.0,
            preserve_transparency: false,
            pattern_scale_pct: 100.0,
            pattern_offset_x: 0,
            pattern_offset_y: 0,
        };

        let undo =
            fill_vector_paths_onto_rgba(1, 2, &mut rgba, w, h, &[rect], &fill_params, None, false)
                .expect("fill undo");
        let center_off = (16 * w as usize + 16) * 4;
        assert_eq!(&rgba[center_off..center_off + 4], &[20, 140, 220, 255]);
        let corner_off = (2 * w as usize + 2) * 4;
        assert_eq!(&rgba[corner_off..corner_off + 4], &[0, 0, 0, 0]);

        apply_rgba_patch(&mut rgba, w, undo.rect, &undo.before);
        assert!(rgba.iter().all(|&b| b == 0));
    }

    #[test]
    fn stroke_vector_paths_onto_rgba_accumulates_single_undo() {
        let (w, h) = (48u32, 48u32);
        let mut rgba = vec![0u8; (w * h * 4) as usize];
        let l1 = VectorShapeItem::from_line(1, [4.0, 8.0], [40.0, 8.0], [0; 4], 2.0);
        let l2 = VectorShapeItem::from_line(2, [4.0, 36.0], [40.0, 36.0], [0; 4], 2.0);
        let l3 = VectorShapeItem::from_line(3, [20.0, 4.0], [20.0, 40.0], [0; 4], 2.0);
        let brush = test_brush([240, 40, 40], 4.0);

        let undo =
            stroke_vector_paths_onto_rgba(1, 3, &mut rgba, w, h, &[l1, l2, l3], &brush, None)
                .expect("stroke undo");
        let p1 = (8 * w as usize + 20) * 4;
        let p2 = (36 * w as usize + 20) * 4;
        let p3 = (22 * w as usize + 20) * 4;
        assert_eq!(&rgba[p1..p1 + 4], &[240, 40, 40, 255]);
        assert_eq!(&rgba[p2..p2 + 4], &[240, 40, 40, 255]);
        assert_eq!(&rgba[p3..p3 + 4], &[240, 40, 40, 255]);
        assert!(undo.rect.y0 <= 8 && undo.rect.y1 >= 37);

        apply_rgba_patch(&mut rgba, w, undo.rect, &undo.before);
        assert!(rgba.iter().all(|&b| b == 0));
    }

    #[test]
    fn boolean_vector_paths_union_subtract_intersect_exclude() {
        use crate::engine::vector::point_in_vector_item_fill;

        let mut sq1 = VectorShapeItem::from_rect(
            1,
            10.0,
            10.0,
            40.0,
            40.0,
            0.0,
            Some([200, 60, 40, 255]),
            Some([0, 0, 0, 255]),
            1.5,
        );
        sq1.opacity_pct = 80;
        sq1.blend_mode = BlendMode::Multiply;
        let sq2 = VectorShapeItem::from_rect(
            2,
            25.0,
            10.0,
            55.0,
            40.0,
            0.0,
            Some([40, 120, 220, 255]),
            None,
            0.0,
        );
        let items = [sq1, sq2];

        let covers = |res: &[VectorShapeItem], pt: [f32; 2]| -> bool {
            res.iter().any(|p| point_in_vector_item_fill(p, pt))
        };

        let mut next_id = 50u64;

        let union = boolean_vector_paths(&items, BooleanPathOp::Union, &mut next_id, 100, 100);
        assert_eq!(union.len(), 1);
        assert_eq!(union[0].id, 50);
        assert_eq!(union[0].fill, Some([200, 60, 40, 255]));
        assert_eq!(union[0].stroke, Some([0, 0, 0, 255]));
        assert_eq!(union[0].stroke_width, 1.5);
        assert_eq!(union[0].opacity_pct, 80);
        assert_eq!(union[0].blend_mode, BlendMode::Multiply);
        assert!(union[0].visible);
        assert!(covers(&union, [20.0, 25.0]));
        assert!(covers(&union, [45.0, 25.0]));

        let subtract =
            boolean_vector_paths(&items, BooleanPathOp::Subtract, &mut next_id, 100, 100);
        assert_eq!(subtract.len(), 1);
        assert!(covers(&subtract, [15.0, 25.0]));
        assert!(!covers(&subtract, [30.0, 25.0]));

        let intersect =
            boolean_vector_paths(&items, BooleanPathOp::Intersect, &mut next_id, 100, 100);
        assert_eq!(intersect.len(), 1);
        assert!(covers(&intersect, [30.0, 25.0]));
        assert!(!covers(&intersect, [15.0, 25.0]));
        assert!(!covers(&intersect, [45.0, 25.0]));

        let exclude = boolean_vector_paths(&items, BooleanPathOp::Exclude, &mut next_id, 100, 100);
        assert_eq!(exclude.len(), 2);
        assert!(covers(&exclude, [15.0, 25.0]));
        assert!(covers(&exclude, [45.0, 25.0]));
        assert!(!covers(&exclude, [30.0, 25.0]));

        // Fewer than 2 closed paths returns empty
        assert!(
            boolean_vector_paths(&items[..1], BooleanPathOp::Union, &mut next_id, 100, 100)
                .is_empty()
        );
    }

    #[test]
    fn rasterized_text_to_vector_paths_converts_glyph_bitmap() {
        use crate::engine::vector::{VectorTextAlign, VectorTextData, point_in_vector_item_fill};

        let mut text_item = VectorShapeItem::from_text(
            7,
            VectorTextData {
                content: "L".to_owned(),
                font_key: "noto_sans".to_owned(),
                font_size: 24.0,
                bold: false,
                italic: false,
                align: VectorTextAlign::Left,
                box_width: None,
                line_height: 1.25,
                anchor: [100.0, 50.0],
                rotation_rad: 0.0,
                layout_size: [20.0, 20.0],
            },
            [30, 60, 210, 255],
            Some([255, 255, 255, 255]),
            2.0,
        );
        text_item.opacity_pct = 75;
        text_item.blend_mode = BlendMode::Screen;

        // Synthetic 20x20 L-shaped glyph touching bitmap edges (verifies 1px zero border).
        let (bw, bh) = (20u32, 20u32);
        let mut rgba = vec![0u8; (bw * bh * 4) as usize];
        for y in 0..bh {
            for x in 0..bw {
                if x < 6 || y >= 14 {
                    let off = ((y * bw + x) * 4) as usize;
                    rgba[off..off + 4].copy_from_slice(&[30, 60, 210, 255]);
                }
            }
        }
        let bitmap = RasterizedTextBitmap {
            width: bw,
            height: bh,
            origin_x: 100,
            origin_y: 50,
            rgba,
        };

        let mut next_id = 200u64;
        let paths = rasterized_text_to_vector_paths(&text_item, &bitmap, &mut next_id);
        assert!(!paths.is_empty());
        assert_eq!(next_id, 200 + paths.len() as u64);

        let p = &paths[0];
        assert!(p.closed);
        assert!(!p.is_text());
        assert!(p.text.is_none());
        assert_eq!(p.fill, Some([30, 60, 210, 255]));
        assert_eq!(p.stroke, None);
        assert_eq!(p.stroke_width, 0.0);
        assert_eq!(p.opacity_pct, 75);
        assert_eq!(p.blend_mode, BlendMode::Screen);
        assert_eq!(p.visible, text_item.visible);
        assert!(p.nodes.len() >= 3);
        for node in &p.nodes {
            assert!(
                node.pos[0] >= 100.0 && node.pos[0] <= 120.0,
                "x out of bounds: {}",
                node.pos[0]
            );
            assert!(
                node.pos[1] >= 50.0 && node.pos[1] <= 70.0,
                "y out of bounds: {}",
                node.pos[1]
            );
        }
        assert!(point_in_vector_item_fill(p, [103.0, 60.0]));
        assert!(point_in_vector_item_fill(p, [115.0, 67.0]));
        assert!(!point_in_vector_item_fill(p, [115.0, 55.0]));

        let empty_bmp = RasterizedTextBitmap {
            width: 0,
            height: 0,
            origin_x: 0,
            origin_y: 0,
            rgba: Vec::new(),
        };
        assert!(rasterized_text_to_vector_paths(&text_item, &empty_bmp, &mut next_id).is_empty());
    }

    #[test]
    fn expand_stroke_and_offset_path_produce_closed_vector_contours() {
        let rect = VectorShapeItem::from_rect(
            1,
            16.0,
            16.0,
            48.0,
            48.0,
            0.0,
            Some([20, 120, 220, 255]),
            Some([240, 40, 40, 255]),
            6.0,
        );
        let mut next_id = 100;
        let expanded = expand_vector_stroke(&rect, &mut next_id, 64, 64);
        assert!(!expanded.is_empty());
        assert!(
            expanded
                .iter()
                .all(|p| p.closed && p.stroke.is_none() && p.fill == rect.stroke)
        );

        let offset_out = offset_vector_path(&rect, &mut next_id, 6, 64, 64);
        assert!(!offset_out.is_empty());
        assert!(crate::engine::point_in_vector_item_fill(
            &offset_out[0],
            [12.0, 32.0]
        ));

        let offset_in = offset_vector_path(&rect, &mut next_id, -6, 64, 64);
        assert!(!offset_in.is_empty());
        assert!(!crate::engine::point_in_vector_item_fill(
            &offset_in[0],
            [18.0, 32.0]
        ));
        assert!(crate::engine::point_in_vector_item_fill(
            &offset_in[0],
            [32.0, 32.0]
        ));
    }

    #[test]
    fn join_and_cut_vector_paths_round_trip() {
        let a = VectorShapeItem::from_line(1, [0.0, 0.0], [10.0, 0.0], [255, 0, 0, 255], 2.0);
        let b = VectorShapeItem::from_line(2, [20.0, 0.0], [10.0, 0.0], [255, 0, 0, 255], 2.0);
        let joined = join_vector_paths(&a, &b, 3).expect("joined");
        assert!(!joined.closed);
        assert_eq!(joined.nodes.len(), 3);
        assert_eq!(joined.nodes[2].pos, [20.0, 0.0]);

        let mut next_id = 10;
        let parts = cut_vector_path_at_node(&joined, 1, &mut next_id);
        assert_eq!(parts.len(), 2);
        assert_eq!(parts[0].nodes.len(), 2);
        assert_eq!(parts[1].nodes.len(), 2);
    }

    #[test]
    fn slice_segment_and_node_kinds_work_for_closed_and_open_paths() {
        let rect = VectorShapeItem::from_rect(
            1,
            10.0,
            10.0,
            50.0,
            50.0,
            0.0,
            Some([200, 50, 50, 255]),
            Some([0, 0, 0, 255]),
            2.0,
        );
        let mut next_id = 100;
        // Slicing a closed rect at segment 0 midpoint opens it into 1 open path with 2 coincident endpoints
        let sliced_closed = slice_vector_path_at_segment(&rect, 0, 0.5, &mut next_id);
        assert_eq!(sliced_closed.len(), 1);
        let opened = &sliced_closed[0];
        assert!(!opened.closed);
        assert_eq!(opened.fill, rect.fill);
        assert_eq!(opened.stroke, rect.stroke);
        assert_eq!(opened.nodes.len(), rect.nodes.len() + 2);
        assert_eq!(
            opened.nodes.first().unwrap().pos,
            opened.nodes.last().unwrap().pos
        );
        assert!(!opened.nodes.first().unwrap().smooth);
        assert!(!opened.nodes.last().unwrap().smooth);

        // Slicing the resulting open path on another segment splits into 2 independent paths
        let sliced_open = slice_vector_path_at_segment(opened, 2, 0.5, &mut next_id);
        assert_eq!(sliced_open.len(), 2);
        assert_eq!(
            sliced_open[0].nodes.last().unwrap().pos,
            sliced_open[1].nodes.first().unwrap().pos
        );

        // Node kinds: Smooth -> Cusp (keeps handles, unlocks symmetry) -> Corner (collapses handles)
        let mut path = rect.clone();
        assert!(set_vector_node_kind(&mut path, 0, VectorNodeKind::Smooth));
        assert!(path.nodes[0].smooth);
        let h_in = path.nodes[0].handle_in;
        let h_out = path.nodes[0].handle_out;
        assert_ne!(h_in, path.nodes[0].pos);

        assert!(set_vector_node_kind(&mut path, 0, VectorNodeKind::Cusp));
        assert!(!path.nodes[0].smooth);
        assert_eq!(path.nodes[0].handle_in, h_in);
        assert_eq!(path.nodes[0].handle_out, h_out);

        assert!(set_vector_node_kind(&mut path, 0, VectorNodeKind::Corner));
        assert!(!path.nodes[0].smooth);
        assert_eq!(path.nodes[0].handle_in, path.nodes[0].pos);
        assert_eq!(path.nodes[0].handle_out, path.nodes[0].pos);
    }
}
