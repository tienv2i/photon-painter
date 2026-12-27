//! Live corner-rounding geometry & handle projection for parametric shapes (`L2`, zero GUI).
//!
//! Corner handles are projected and interactive **only** in `PainterTool::PathSelect`.

use std::f64::consts::{FRAC_PI_2, PI, SQRT_2};

use crate::shapes::{LiveShapeSpec, ShapeKind, VectorKnot, VectorSubpath, polygon_vertices};
use crate::vector::PathOp;

/// Minimum screen-space shape extent (`min(w, h) * zoom`) required to display corner handles.
pub const MIN_SHAPE_SCREEN_EXTENT_PX: f64 = 28.0;
/// Minimum visual inset from a corner vertex along its inward bisector in screen pixels.
pub const MIN_HANDLE_INSET_PX: f64 = 16.0;
/// Snap increment when holding `Shift` while dragging a corner handle.
pub const CORNER_SNAP_STEP_PX: f64 = 5.0;

/// Projected interactive live-corner handle in document pixel space.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LiveCornerHandle {
    pub corner_idx: u8,
    pub vertex: [f64; 2],
    pub handle_pos: [f64; 2],
    /// Unit inward angle bisector pointing from `vertex` into the shape interior.
    pub bisector_dir: [f64; 2],
    pub radius: f64,
    pub max_radius: f64,
    /// `sin(half_interior_angle)`: converts bisector distance `d` to fillet radius `r = d * sin_half_angle`.
    pub sin_half_angle: f64,
}

/// Returns `true` when `kind` supports live parametric corner rounding.
#[must_use]
pub const fn supports_live_corners(kind: ShapeKind) -> bool {
    matches!(
        kind,
        ShapeKind::Rectangle | ShapeKind::RoundedRect | ShapeKind::Triangle | ShapeKind::Polygon | ShapeKind::Star
    )
}

/// Returns the ordered polygon vertices for `Triangle`, `Polygon`, or `Star` shapes.
#[must_use]
pub fn live_polygon_vertices(spec: &LiveShapeSpec) -> Vec<(f64, f64)> {
    let min_x = spec.bounds[0].min(spec.bounds[2]);
    let min_y = spec.bounds[1].min(spec.bounds[3]);
    let w = (spec.bounds[2] - spec.bounds[0]).abs().max(1.0);
    let h = (spec.bounds[3] - spec.bounds[1]).abs().max(1.0);
    match spec.kind {
        ShapeKind::Triangle => vec![(min_x + w * 0.5, min_y), (min_x + w, min_y + h), (min_x, min_y + h)],
        ShapeKind::Polygon => polygon_vertices(min_x, min_y, w, h, spec.sides.clamp(3, 64), 1.0),
        ShapeKind::Star => {
            polygon_vertices(min_x, min_y, w, h, spec.sides.clamp(3, 64), spec.star_inner_ratio.clamp(0.1, 0.95))
        }
        _ => Vec::new(),
    }
}

/// Computes the exact geometric maximum corner radius for `spec` without self-intersection.
#[must_use]
pub fn max_corner_radius(spec: &LiveShapeSpec) -> f64 {
    let w = (spec.bounds[2] - spec.bounds[0]).abs().max(1.0);
    let h = (spec.bounds[3] - spec.bounds[1]).abs().max(1.0);
    match spec.kind {
        ShapeKind::Rectangle | ShapeKind::RoundedRect => 0.5 * w.min(h),
        ShapeKind::Triangle | ShapeKind::Polygon | ShapeKind::Star => {
            let pts = live_polygon_vertices(spec);
            max_polygon_corner_radius(&pts)
        }
        ShapeKind::Ellipse | ShapeKind::Line | ShapeKind::Grid => 0.0,
    }
}

fn vertex_corner_geometry(prev: (f64, f64), curr: (f64, f64), next: (f64, f64)) -> Option<([f64; 2], f64, f64, f64)> {
    let v1x = prev.0 - curr.0;
    let v1y = prev.1 - curr.1;
    let v2x = next.0 - curr.0;
    let v2y = next.1 - curr.1;
    let len1 = v1x.hypot(v1y);
    let len2 = v2x.hypot(v2y);
    if len1 < 1e-6 || len2 < 1e-6 {
        return None;
    }
    let u1 = [v1x / len1, v1y / len1];
    let u2 = [v2x / len2, v2y / len2];
    let dot = (u1[0] * u2[0] + u1[1] * u2[1]).clamp(-1.0, 1.0);
    let theta = dot.acos();
    let half = 0.5 * theta;
    let sin_half = half.sin();
    let tan_half = half.tan();
    if sin_half < 1e-4 || !tan_half.is_finite() {
        return None;
    }
    let bx = u1[0] + u2[0];
    let by = u1[1] + u2[1];
    let blen = bx.hypot(by);
    if blen < 1e-6 {
        return None;
    }
    let max_t = 0.5 * len1.min(len2) * 0.999;
    let max_r = (max_t * tan_half).max(0.0);
    Some(([bx / blen, by / blen], sin_half, half, max_r))
}

fn max_polygon_corner_radius(pts: &[(f64, f64)]) -> f64 {
    let n = pts.len();
    if n < 3 {
        return 0.0;
    }
    let mut best = f64::INFINITY;
    for i in 0..n {
        let prev = pts[(i + n - 1) % n];
        let curr = pts[i];
        let next = pts[(i + 1) % n];
        if let Some((_, _, _, max_r)) = vertex_corner_geometry(prev, curr, next) {
            best = best.min(max_r);
        }
    }
    if best.is_finite() { best.max(0.0) } else { 0.0 }
}

/// Builds a closed polygon subpath with uniform circular-arc cubic Bézier corner fillets.
#[must_use]
pub fn build_rounded_polygon(pts: &[(f64, f64)], radius: f64, op: PathOp) -> VectorSubpath {
    let n = pts.len();
    if n < 3 || radius <= 0.5 || !radius.is_finite() {
        return VectorSubpath::polygon(pts, op);
    }
    let radii = vec![radius; n];
    build_rounded_polygon_radii(pts, &radii, op)
}

/// Builds a closed polygon subpath with independent per-vertex circular-arc Bézier corner fillets.
///
/// Adjacent fillets sharing an edge are proportionally clamped when `t_a + t_b > edge_len` so
/// corners never overlap or invert.
#[must_use]
pub fn build_rounded_polygon_radii(pts: &[(f64, f64)], radii: &[f64], op: PathOp) -> VectorSubpath {
    let n = pts.len();
    if n < 3 || radii.iter().all(|&r| !r.is_finite() || r <= 0.5) {
        return VectorSubpath::polygon(pts, op);
    }
    // Precompute desired tangent length t_i = r_i / tan(half_i) per vertex.
    let mut halfs = vec![0.0; n];
    let mut tangents = vec![0.0; n];
    let mut eff_radii = vec![0.0; n];
    for i in 0..n {
        let prev = pts[(i + n - 1) % n];
        let curr = pts[i];
        let next = pts[(i + 1) % n];
        let raw_r = radii.get(i).copied().unwrap_or(0.0);
        if !raw_r.is_finite() || raw_r <= 0.5 {
            continue;
        }
        if let Some((_, _, half, _)) = vertex_corner_geometry(prev, curr, next) {
            let tan_half = half.tan();
            if tan_half > 1e-4 && tan_half.is_finite() {
                halfs[i] = half;
                eff_radii[i] = raw_r.max(0.0);
                tangents[i] = eff_radii[i] / tan_half;
            }
        }
    }
    // Clamp adjacent fillets sharing edge (i, j) so tangent lengths never overlap.
    for i in 0..n {
        let j = (i + 1) % n;
        let edge_len = (pts[j].0 - pts[i].0).hypot(pts[j].1 - pts[i].1) * 0.999;
        let sum_t = tangents[i] + tangents[j];
        if sum_t > edge_len && sum_t > 1e-6 {
            let k = edge_len / sum_t;
            tangents[i] *= k;
            tangents[j] *= k;
            eff_radii[i] = tangents[i] * halfs[i].tan();
            eff_radii[j] = tangents[j] * halfs[j].tan();
        }
    }

    let mut knots = Vec::with_capacity(n * 2);
    for i in 0..n {
        let prev = pts[(i + n - 1) % n];
        let curr = pts[i];
        let next = pts[(i + 1) % n];
        let r = eff_radii[i];
        let t = tangents[i];
        if r <= 0.5 || t <= 0.5 {
            knots.push(VectorKnot::corner(curr.0, curr.1));
            continue;
        }
        let v1x = prev.0 - curr.0;
        let v1y = prev.1 - curr.1;
        let len1 = v1x.hypot(v1y);
        let u1 = [v1x / len1, v1y / len1];

        let v2x = next.0 - curr.0;
        let v2y = next.1 - curr.1;
        let len2 = v2x.hypot(v2y);
        let u2 = [v2x / len2, v2y / len2];

        let p_in = [curr.0 + u1[0] * t, curr.1 + u1[1] * t];
        let p_out = [curr.0 + u2[0] * t, curr.1 + u2[1] * t];

        // Exact circular-arc cubic Bézier handle length: k = (4/3) * tan(sweep / 4) * r.
        let sweep = (PI - 2.0 * halfs[i]).max(0.0);
        let k = (4.0 / 3.0) * (sweep * 0.25).tan() * r;
        let ctrl_in = [p_in[0] - u1[0] * k, p_in[1] - u1[1] * k];
        let ctrl_out = [p_out[0] - u2[0] * k, p_out[1] - u2[1] * k];

        knots.push(VectorKnot {
            anchor: p_in,
            in_ctrl: p_in,
            out_ctrl: ctrl_in,
            smooth: false,
            symmetric: false,
            width_scale: 1.0,
        });
        knots.push(VectorKnot {
            anchor: p_out,
            in_ctrl: ctrl_out,
            out_ctrl: p_out,
            smooth: false,
            symmetric: false,
            width_scale: 1.0,
        });
    }
    VectorSubpath { knots, closed: true, op }
}

/// Projects interactive live-corner handles for `spec` at canvas `zoom`.
///
/// Returns an empty `Vec` for non-roundable shapes or when the shape is too small on screen.
#[must_use]
pub fn live_shape_corner_handles(spec: &LiveShapeSpec, zoom: f64) -> Vec<LiveCornerHandle> {
    if !supports_live_corners(spec.kind) {
        return Vec::new();
    }
    let min_x = spec.bounds[0].min(spec.bounds[2]);
    let min_y = spec.bounds[1].min(spec.bounds[3]);
    let max_x = spec.bounds[0].max(spec.bounds[2]);
    let max_y = spec.bounds[1].max(spec.bounds[3]);
    let w = max_x - min_x;
    let h = max_y - min_y;
    let z = zoom.max(0.05);
    if w.min(h) * z < MIN_SHAPE_SCREEN_EXTENT_PX {
        return Vec::new();
    }

    let min_inset_doc = MIN_HANDLE_INSET_PX / z;
    match spec.kind {
        ShapeKind::Rectangle | ShapeKind::RoundedRect => {
            let max_r = 0.5 * w.min(h);
            let radii = spec.corner_radii.unwrap_or(if spec.kind == ShapeKind::RoundedRect {
                [spec.corner_radius; 4]
            } else {
                [0.0; 4]
            });
            let sin45 = (FRAC_PI_2 * 0.5).sin();
            let inv_s2 = 1.0 / SQRT_2;
            let corners: [([f64; 2], [f64; 2]); 4] = [
                ([min_x, min_y], [inv_s2, inv_s2]),
                ([max_x, min_y], [-inv_s2, inv_s2]),
                ([max_x, max_y], [-inv_s2, -inv_s2]),
                ([min_x, max_y], [inv_s2, -inv_s2]),
            ];
            let max_dist = (max_r * SQRT_2).max(min_inset_doc.min(0.45 * w.min(h)));
            corners
                .into_iter()
                .enumerate()
                .map(|(idx, (vertex, dir))| {
                    let r = radii[idx].clamp(0.0, max_r);
                    let dist = (r * SQRT_2).max(min_inset_doc).min(max_dist);
                    LiveCornerHandle {
                        corner_idx: idx as u8,
                        vertex,
                        handle_pos: [vertex[0] + dir[0] * dist, vertex[1] + dir[1] * dist],
                        bisector_dir: dir,
                        radius: r,
                        max_radius: max_r,
                        sin_half_angle: sin45,
                    }
                })
                .collect()
        }
        ShapeKind::Triangle | ShapeKind::Polygon | ShapeKind::Star => {
            let pts = live_polygon_vertices(spec);
            let n = pts.len();
            if n < 3 {
                return Vec::new();
            }
            let max_r = max_polygon_corner_radius(&pts);
            let show_all = n <= 16;
            let indices: Vec<usize> = if show_all {
                (0..n).collect()
            } else if spec.kind == ShapeKind::Star {
                vec![0, 1]
            } else {
                vec![0]
            };
            let mut out = Vec::with_capacity(indices.len());
            for vi in indices {
                let prev = pts[(vi + n - 1) % n];
                let curr = pts[vi];
                let next = pts[(vi + 1) % n];
                if let Some((dir, sin_half, _, v_max_r)) = vertex_corner_geometry(prev, curr, next) {
                    let eff_max = v_max_r.max(max_r);
                    let default_r = if spec.kind == ShapeKind::Star && vi % 2 == 1 {
                        spec.inner_corner_radius
                    } else {
                        spec.corner_radius
                    };
                    let r = spec
                        .vertex_radii
                        .as_ref()
                        .and_then(|vr| vr.get(vi).copied())
                        .unwrap_or(default_r)
                        .clamp(0.0, eff_max);
                    let max_dist = (eff_max / sin_half).max(min_inset_doc.min(0.45 * w.min(h)));
                    let dist = (r / sin_half).max(min_inset_doc).min(max_dist);
                    out.push(LiveCornerHandle {
                        corner_idx: vi as u8,
                        vertex: [curr.0, curr.1],
                        handle_pos: [curr.0 + dir[0] * dist, curr.1 + dir[1] * dist],
                        bisector_dir: dir,
                        radius: r,
                        max_radius: eff_max,
                        sin_half_angle: sin_half,
                    });
                }
            }
            out
        }
        ShapeKind::Ellipse | ShapeKind::Line | ShapeKind::Grid => Vec::new(),
    }
}

/// Projects a pointer position in document space onto `handle`'s inward bisector to compute corner radius.
#[must_use]
pub fn corner_radius_from_drag(handle: &LiveCornerHandle, doc_pos: [f64; 2], snap: bool) -> f64 {
    let dx = doc_pos[0] - handle.vertex[0];
    let dy = doc_pos[1] - handle.vertex[1];
    let proj = (dx * handle.bisector_dir[0] + dy * handle.bisector_dir[1]).max(0.0);
    let mut r = (proj * handle.sin_half_angle).clamp(0.0, handle.max_radius);
    if snap {
        r = ((r / CORNER_SNAP_STEP_PX).round() * CORNER_SNAP_STEP_PX).clamp(0.0, handle.max_radius);
    }
    if r < 0.5 { 0.0 } else { r }
}

/// Applies `radius` to `spec` (either all corners linked or a single corner/vertex).
pub fn apply_corner_radius_to_spec(spec: &mut LiveShapeSpec, corner_idx: u8, radius: f64, single_corner: bool) {
    match spec.kind {
        ShapeKind::Rectangle | ShapeKind::RoundedRect => {
            let max_r = max_corner_radius(spec);
            let clamped = radius.clamp(0.0, max_r);
            if single_corner {
                let mut radii = spec.corner_radii.unwrap_or(if spec.kind == ShapeKind::RoundedRect {
                    [spec.corner_radius; 4]
                } else {
                    [0.0; 4]
                });
                let idx = (corner_idx as usize).min(3);
                radii[idx] = clamped;
                spec.corner_radii = Some(radii);
                spec.corner_radius = radii[0];
            } else {
                spec.corner_radius = clamped;
                spec.corner_radii = Some([clamped; 4]);
            }
        }
        ShapeKind::Star => {
            let pts = live_polygon_vertices(spec);
            let n = pts.len();
            if n < 3 {
                return;
            }
            let idx = (corner_idx as usize).min(n - 1);
            let prev = pts[(idx + n - 1) % n];
            let curr = pts[idx];
            let next = pts[(idx + 1) % n];
            let v_max =
                vertex_corner_geometry(prev, curr, next).map_or(0.0, |(_, _, _, m)| m).max(max_corner_radius(spec));
            let clamped = radius.clamp(0.0, v_max);
            if single_corner {
                let mut vr = spec.vertex_radii.clone().unwrap_or_else(|| {
                    (0..n).map(|i| if i % 2 == 0 { spec.corner_radius } else { spec.inner_corner_radius }).collect()
                });
                vr.resize(n, 0.0);
                vr[idx] = clamped;
                spec.vertex_radii = Some(vr);
            } else {
                let is_inner = idx % 2 == 1;
                if is_inner {
                    spec.inner_corner_radius = clamped;
                } else {
                    spec.corner_radius = clamped;
                }
                if let Some(vr) = spec.vertex_radii.as_mut() {
                    vr.resize(n, 0.0);
                    for (i, slot) in vr.iter_mut().enumerate() {
                        if (i % 2 == 1) == is_inner {
                            *slot = clamped;
                        }
                    }
                }
            }
            spec.corner_radii = None;
        }
        ShapeKind::Triangle | ShapeKind::Polygon => {
            let pts = live_polygon_vertices(spec);
            let n = pts.len();
            if n < 3 {
                return;
            }
            if single_corner {
                let idx = (corner_idx as usize).min(n - 1);
                let prev = pts[(idx + n - 1) % n];
                let curr = pts[idx];
                let next = pts[(idx + 1) % n];
                let v_max = vertex_corner_geometry(prev, curr, next).map_or(0.0, |(_, _, _, m)| m);
                let mut vr = spec.vertex_radii.clone().unwrap_or_else(|| vec![spec.corner_radius; n]);
                vr.resize(n, spec.corner_radius);
                vr[idx] = radius.clamp(0.0, v_max);
                spec.corner_radius = vr[0];
                spec.vertex_radii = Some(vr);
            } else {
                let clamped = radius.clamp(0.0, max_corner_radius(spec));
                spec.corner_radius = clamped;
                spec.vertex_radii = None;
            }
            spec.corner_radii = None;
        }
        ShapeKind::Ellipse | ShapeKind::Line | ShapeKind::Grid => {}
    }
}

/// Updates or clears a [`LiveShapeSpec`] after a matrix transform so live corner handles always
/// stay aligned with the transformed vector path (never snapping the shape back to old bounds).
///
/// - Axis-aligned translation/scale/flip keeps `live_shape` (scaling & clamping radii, swapping
///   rectangle corner radii on horizontal/vertical flips).
/// - Rotation, skew, or perspective clears `live_shape = None` while keeping crisp Bézier knots.
pub fn transform_live_shape_with_matrix(
    live_opt: &mut Option<Box<LiveShapeSpec>>,
    matrix: crate::transform::TransformMatrix,
) {
    let Some(live) = live_opt.as_mut() else {
        return;
    };
    let crate::transform::TransformMatrix::Affine(aff) = matrix else {
        *live_opt = None;
        return;
    };
    let [a, b, c, d, tx, ty] = aff.as_coeffs();
    // Pure axis-aligned transform (allowing negative scale = Flip H / Flip V).
    if b.abs() > 1e-4 || c.abs() > 1e-4 {
        *live_opt = None;
        return;
    }
    let flip_h = a < 0.0;
    let flip_v = d < 0.0;
    let p0 = [a * live.bounds[0] + tx, d * live.bounds[1] + ty];
    let p1 = [a * live.bounds[2] + tx, d * live.bounds[3] + ty];
    live.bounds = [p0[0].min(p1[0]), p0[1].min(p1[1]), p0[0].max(p1[0]), p0[1].max(p1[1])];
    let s_avg = (a.abs() * d.abs()).sqrt();
    live.corner_radius *= s_avg;
    live.inner_corner_radius *= s_avg;
    if let Some(radii) = live.corner_radii.as_mut() {
        for r in radii.iter_mut() {
            *r *= s_avg;
        }
        if flip_h {
            radii.swap(0, 1);
            radii.swap(2, 3);
        }
        if flip_v {
            radii.swap(0, 3);
            radii.swap(1, 2);
        }
    }
    if let Some(vr) = live.vertex_radii.as_mut() {
        for r in vr.iter_mut() {
            *r *= s_avg;
        }
        if flip_h || flip_v {
            // Reversing polygon vertex winding is complex for arbitrary N; keep crisp path only.
            *live_opt = None;
            return;
        }
    }
    if matches!(live.kind, ShapeKind::Triangle | ShapeKind::Polygon | ShapeKind::Star) && (flip_h || flip_v) {
        *live_opt = None;
        return;
    }
    let max_r = max_corner_radius(live);
    live.corner_radius = live.corner_radius.clamp(0.0, max_r);
    live.inner_corner_radius = live.inner_corner_radius.clamp(0.0, max_r);
    if let Some(radii) = live.corner_radii.as_mut() {
        for r in radii.iter_mut() {
            *r = r.clamp(0.0, max_r);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rect_spec(w: f64, h: f64, r: f64) -> LiveShapeSpec {
        LiveShapeSpec {
            kind: ShapeKind::Rectangle,
            bounds: [10.0, 20.0, 10.0 + w, 20.0 + h],
            corner_radius: r,
            inner_corner_radius: 0.0,
            corner_radii: if r > 0.0 { Some([r; 4]) } else { None },
            vertex_radii: None,
            sides: 5,
            star_inner_ratio: 0.45,
            op: PathOp::Combine,
        }
    }

    #[test]
    fn handles_and_drag_projection_roundtrip_on_rect_and_hide_when_tiny() {
        let spec = rect_spec(200.0, 120.0, 24.0);
        let handles = live_shape_corner_handles(&spec, 1.0);
        assert_eq!(handles.len(), 4);
        assert!((handles[0].max_radius - 60.0).abs() < 1e-6);

        // Dragging right onto the projected handle recovers radius ~24 px.
        let r = corner_radius_from_drag(&handles[0], handles[0].handle_pos, false);
        assert!((r - 24.0).abs() < 1e-6);

        // Snap rounds to nearest 5 px.
        let r_snap = corner_radius_from_drag(&handles[0], handles[0].handle_pos, true);
        assert!((r_snap - 25.0).abs() < 1e-6);

        // Tiny screen-space shape hides handles automatically.
        let tiny = live_shape_corner_handles(&rect_spec(20.0, 20.0, 0.0), 1.0);
        assert!(tiny.is_empty());
    }

    #[test]
    fn rounded_polygon_clamps_safely_for_triangle_polygon_and_star() {
        for kind in [ShapeKind::Triangle, ShapeKind::Polygon, ShapeKind::Star] {
            let mut spec = LiveShapeSpec {
                kind,
                bounds: [0.0, 0.0, 120.0, 120.0],
                corner_radius: 0.0,
                inner_corner_radius: 0.0,
                corner_radii: None,
                vertex_radii: None,
                sides: 6,
                star_inner_ratio: 0.45,
                op: PathOp::Combine,
            };
            let max_r = max_corner_radius(&spec);
            assert!(max_r > 2.0, "{kind:?} should have positive max_corner_radius");

            // Oversized radius clamps cleanly inside bounds with finite knots.
            apply_corner_radius_to_spec(&mut spec, 0, 999.0, false);
            let sub = spec.to_subpath();
            assert!(sub.closed);
            assert!(sub.knots.len() >= 6);
            for k in &sub.knots {
                for pt in [k.anchor, k.in_ctrl, k.out_ctrl] {
                    assert!(pt[0].is_finite() && pt[1].is_finite());
                    assert!(pt[0] >= -1.0 && pt[0] <= 121.0);
                    assert!(pt[1] >= -1.0 && pt[1] <= 121.0);
                }
            }
        }
    }

    #[test]
    fn polygon_and_triangle_support_single_vertex_rounding_and_edge_clamping() {
        let mut tri = LiveShapeSpec {
            kind: ShapeKind::Triangle,
            bounds: [0.0, 0.0, 120.0, 100.0],
            corner_radius: 0.0,
            inner_corner_radius: 0.0,
            corner_radii: None,
            vertex_radii: None,
            sides: 3,
            star_inner_ratio: 0.45,
            op: PathOp::Combine,
        };
        let handles = live_shape_corner_handles(&tri, 1.0);
        assert_eq!(handles.len(), 3);
        apply_corner_radius_to_spec(&mut tri, 0, 20.0, true);
        let vr = tri.vertex_radii.as_ref();
        assert_eq!(vr.map(|v| v.len()), Some(3));
        assert!(vr.is_some_and(|v| (v[0] - 20.0).abs() < 1e-6 && v[1].abs() < 1e-6 && v[2].abs() < 1e-6));
        let sub = tri.to_subpath();
        // 1 rounded apex (2 knots) + 2 sharp vertices (1 knot each) = 4 knots.
        assert_eq!(sub.knots.len(), 4);

        // Switching back to linked clears vertex_radii cleanly.
        apply_corner_radius_to_spec(&mut tri, 0, 10.0, false);
        assert!(tri.vertex_radii.is_none());
        assert!((tri.corner_radius - 10.0).abs() < 1e-6);

        // Hex polygon projects all 6 handles.
        let hex = LiveShapeSpec {
            kind: ShapeKind::Polygon,
            bounds: [0.0, 0.0, 140.0, 140.0],
            corner_radius: 0.0,
            inner_corner_radius: 0.0,
            corner_radii: None,
            vertex_radii: None,
            sides: 6,
            star_inner_ratio: 0.45,
            op: PathOp::Combine,
        };
        assert_eq!(live_shape_corner_handles(&hex, 1.0).len(), 6);
    }

    #[test]
    fn transform_live_shape_scales_clamps_flips_and_clears_on_rotate() {
        let mut live = Some(Box::new(LiveShapeSpec {
            kind: ShapeKind::Rectangle,
            bounds: [0.0, 0.0, 100.0, 100.0],
            corner_radius: 20.0,
            inner_corner_radius: 0.0,
            corner_radii: Some([20.0, 0.0, 10.0, 5.0]),
            vertex_radii: None,
            sides: 4,
            star_inner_ratio: 0.45,
            op: PathOp::Combine,
        }));
        // Horizontal flip swaps TL<->TR and BL<->BR while preserving live_shape.
        transform_live_shape_with_matrix(
            &mut live,
            crate::transform::TransformMatrix::Affine(kurbo::Affine::new([-1.0, 0.0, 0.0, 1.0, 100.0, 0.0])),
        );
        assert_eq!(live.as_ref().and_then(|l| l.corner_radii), Some([0.0, 20.0, 5.0, 10.0]));

        // Squash vertically to height 10 -> max_r = 5.0, radii clamp cleanly.
        transform_live_shape_with_matrix(
            &mut live,
            crate::transform::TransformMatrix::Affine(kurbo::Affine::new([1.0, 0.0, 0.0, 0.1, 0.0, 0.0])),
        );
        assert!(live.as_ref().and_then(|l| l.corner_radii).is_some_and(|r| r.iter().all(|&v| v <= 5.0 + 1e-6)));

        // Rotation clears live_shape so stale handles never teleport the shape back.
        transform_live_shape_with_matrix(
            &mut live,
            crate::transform::TransformMatrix::Affine(kurbo::Affine::new([0.0, -1.0, 1.0, 0.0, 0.0, 0.0])),
        );
        assert!(live.is_none());
    }

    #[test]
    fn star_separates_outer_and_inner_round_anchor_sets() {
        let mut star = LiveShapeSpec {
            kind: ShapeKind::Star,
            bounds: [0.0, 0.0, 200.0, 200.0],
            corner_radius: 0.0,
            inner_corner_radius: 0.0,
            corner_radii: None,
            vertex_radii: None,
            sides: 5,
            star_inner_ratio: 0.45,
            op: PathOp::Combine,
        };
        // Drag outer tip (idx 0): rounds outer tips only, keeps inner valleys sharp (0).
        apply_corner_radius_to_spec(&mut star, 0, 14.0, false);
        assert!((star.corner_radius - 14.0).abs() < 1e-6);
        assert!(star.inner_corner_radius.abs() < 1e-6);

        // Drag inner valley (idx 1): rounds inner valleys only, keeps outer tips at 14.
        apply_corner_radius_to_spec(&mut star, 1, 8.0, false);
        assert!((star.corner_radius - 14.0).abs() < 1e-6);
        assert!((star.inner_corner_radius - 8.0).abs() < 1e-6);

        // Handles project distinct radii for even (outer) vs odd (inner) vertices.
        let handles = live_shape_corner_handles(&star, 1.0);
        assert_eq!(handles.len(), 10);
        assert!((handles[0].radius - 14.0).abs() < 1e-6);
        assert!((handles[1].radius - 8.0).abs() < 1e-6);

        // High point-count star (>8 points -> >16 vertices) exposes 2 representative handles [0, 1].
        star.sides = 12;
        let big_handles = live_shape_corner_handles(&star, 1.0);
        assert_eq!(big_handles.len(), 2);
        assert_eq!(big_handles[0].corner_idx, 0);
        assert_eq!(big_handles[1].corner_idx, 1);
    }
}
