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
            polygon_vertices(min_x, min_y, w, h, spec.sides.clamp(3, 64), spec.star_inner_ratio.clamp(0.15, 0.9))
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

/// Builds a closed polygon subpath with smooth circular-arc cubic Bézier corner fillets.
#[must_use]
pub fn build_rounded_polygon(pts: &[(f64, f64)], radius: f64, op: PathOp) -> VectorSubpath {
    let n = pts.len();
    if n < 3 || radius <= 0.5 || !radius.is_finite() {
        return VectorSubpath::polygon(pts, op);
    }
    let mut knots = Vec::with_capacity(n * 2);
    for i in 0..n {
        let prev = pts[(i + n - 1) % n];
        let curr = pts[i];
        let next = pts[(i + 1) % n];
        let Some((_, _, half, max_r)) = vertex_corner_geometry(prev, curr, next) else {
            knots.push(VectorKnot::corner(curr.0, curr.1));
            continue;
        };
        let r = radius.clamp(0.0, max_r);
        if r <= 0.5 {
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

        let t = r / half.tan();
        let p_in = [curr.0 + u1[0] * t, curr.1 + u1[1] * t];
        let p_out = [curr.0 + u2[0] * t, curr.1 + u2[1] * t];

        // Exact circular-arc cubic Bézier handle length: k = (4/3) * tan(sweep / 4) * r.
        let sweep = (PI - 2.0 * half).max(0.0);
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
            let r = spec.corner_radius.clamp(0.0, max_r);
            // Show all 3 handles on Triangle; show the top apex handle (0) on Polygon/Star to keep canvas uncluttered.
            let indices: Vec<usize> = if spec.kind == ShapeKind::Triangle { vec![0, 1, 2] } else { vec![0] };
            let mut out = Vec::with_capacity(indices.len());
            for (h_idx, vi) in indices.into_iter().enumerate() {
                let prev = pts[(vi + n - 1) % n];
                let curr = pts[vi];
                let next = pts[(vi + 1) % n];
                if let Some((dir, sin_half, _, v_max_r)) = vertex_corner_geometry(prev, curr, next) {
                    let eff_max = max_r.min(v_max_r);
                    let max_dist = (eff_max / sin_half).max(min_inset_doc.min(0.45 * w.min(h)));
                    let dist = (r / sin_half).max(min_inset_doc).min(max_dist);
                    out.push(LiveCornerHandle {
                        corner_idx: h_idx as u8,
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

/// Applies `radius` to `spec` (either all corners linked or a single corner on `Rectangle`/`RoundedRect`).
pub fn apply_corner_radius_to_spec(spec: &mut LiveShapeSpec, corner_idx: u8, radius: f64, single_corner: bool) {
    let max_r = max_corner_radius(spec);
    let clamped = radius.clamp(0.0, max_r);
    match spec.kind {
        ShapeKind::Rectangle | ShapeKind::RoundedRect => {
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
        ShapeKind::Triangle | ShapeKind::Polygon | ShapeKind::Star => {
            spec.corner_radius = clamped;
            spec.corner_radii = None;
        }
        ShapeKind::Ellipse | ShapeKind::Line | ShapeKind::Grid => {}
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
            corner_radii: if r > 0.0 { Some([r; 4]) } else { None },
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
                corner_radii: None,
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
}
