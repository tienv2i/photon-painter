//! Pure cubic Bézier / Catmull-Rom curvature math shared by Pen, Curvature and Path tools (`L2`, zero GUI).
//!
//! Every routine here is deterministic, allocation-light and GUI-free so the same math drives
//! headless `Session` tests, GPU rubber-band previews and de Casteljau anchor insertion.

use std::f64::consts::PI;

use serde::{Deserialize, Serialize};

use crate::shapes::{VectorKnot, VectorSubpath};

/// Curve interpolation paradigm used by `PainterTool::CurvaturePen`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CurveMode {
    /// Centripetal Catmull-Rom ($\alpha = 0.5$): points lie directly on the curve with zero loop/overshoot.
    #[default]
    Centripetal,
    /// Clamped (open) / Periodic (closed) uniform cubic B-Spline: $C^2$-smooth inside the control polygon.
    BSpline,
}

impl CurveMode {
    pub const ALL: &'static [Self] = &[Self::Centripetal, Self::BSpline];

    pub const fn id(self) -> &'static str {
        match self {
            Self::Centripetal => "centripetal",
            Self::BSpline => "b_spline",
        }
    }

    pub fn from_id(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "centripetal" | "catmull_rom" | "catmull-rom" | "curvature" => Some(Self::Centripetal),
            "b_spline" | "bspline" | "b-spline" => Some(Self::BSpline),
            _ => None,
        }
    }
}

/// A document-space point (`[x, y]`).
pub type CurvePoint = [f64; 2];

/// Nearest point hit on a single cubic segment of a subpath.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SegmentHit {
    /// Segment index (`knots[i] -> knots[i + 1]`).
    pub segment: usize,
    /// Curve parameter in `0.0..=1.0`.
    pub t: f64,
    /// Nearest point in document space.
    pub point: CurvePoint,
    /// Euclidean distance to the query point.
    pub distance: f64,
}

/// Number of cubic segments in a subpath (`closed` contours wrap the last knot).
pub const fn segment_count(sub: &VectorSubpath) -> usize {
    let n = sub.knots.len();
    if n < 2 {
        0
    } else if sub.closed {
        n
    } else {
        n - 1
    }
}

fn lerp(a: CurvePoint, b: CurvePoint, t: f64) -> CurvePoint {
    [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]
}

/// Evaluates a cubic Bézier at parameter `t`.
pub fn cubic_point(p0: CurvePoint, p1: CurvePoint, p2: CurvePoint, p3: CurvePoint, t: f64) -> CurvePoint {
    let t = t.clamp(0.0, 1.0);
    let u = 1.0 - t;
    let w0 = u * u * u;
    let w1 = 3.0 * u * u * t;
    let w2 = 3.0 * u * t * t;
    let w3 = t * t * t;
    [p0[0] * w0 + p1[0] * w1 + p2[0] * w2 + p3[0] * w3, p0[1] * w0 + p1[1] * w1 + p2[1] * w2 + p3[1] * w3]
}

/// Splits a cubic Bézier at `t` with de Casteljau, returning the two shape-identical halves.
pub fn split_cubic(
    p0: CurvePoint,
    p1: CurvePoint,
    p2: CurvePoint,
    p3: CurvePoint,
    t: f64,
) -> ([CurvePoint; 4], [CurvePoint; 4]) {
    let t = t.clamp(0.0, 1.0);
    let p01 = lerp(p0, p1, t);
    let p12 = lerp(p1, p2, t);
    let p23 = lerp(p2, p3, t);
    let p012 = lerp(p01, p12, t);
    let p123 = lerp(p12, p23, t);
    let mid = lerp(p012, p123, t);
    ([p0, p01, p012, mid], [mid, p123, p23, p3])
}

fn segment_controls(sub: &VectorSubpath, segment: usize) -> Option<[CurvePoint; 4]> {
    let n = sub.knots.len();
    let segs = segment_count(sub);
    if segment >= segs {
        return None;
    }
    let start = sub.knots.get(segment)?;
    let end = sub.knots.get((segment + 1) % n)?;
    Some([start.anchor, start.out_ctrl, end.in_ctrl, end.anchor])
}

/// Samples and refines the nearest point on one cubic segment.
pub fn nearest_on_cubic(ctrl: [CurvePoint; 4], p: CurvePoint) -> (f64, CurvePoint, f64) {
    const SAMPLES: usize = 24;
    let mut best_t = 0.0;
    let mut best_d = f64::INFINITY;
    for i in 0..=SAMPLES {
        let t = i as f64 / SAMPLES as f64;
        let q = cubic_point(ctrl[0], ctrl[1], ctrl[2], ctrl[3], t);
        let d = (q[0] - p[0]).hypot(q[1] - p[1]);
        if d < best_d {
            best_d = d;
            best_t = t;
        }
    }
    // Golden-section style ternary refinement inside the best sample bracket.
    let step = 1.0 / SAMPLES as f64;
    let mut lo = (best_t - step).max(0.0);
    let mut hi = (best_t + step).min(1.0);
    for _ in 0..12 {
        let m1 = lo + (hi - lo) / 3.0;
        let m2 = hi - (hi - lo) / 3.0;
        let d1 = cubic_point(ctrl[0], ctrl[1], ctrl[2], ctrl[3], m1);
        let d2 = cubic_point(ctrl[0], ctrl[1], ctrl[2], ctrl[3], m2);
        let dist1 = (d1[0] - p[0]).hypot(d1[1] - p[1]);
        let dist2 = (d2[0] - p[0]).hypot(d2[1] - p[1]);
        if dist1 < dist2 {
            hi = m2;
        } else {
            lo = m1;
        }
    }
    let t = (lo + hi) * 0.5;
    let q = cubic_point(ctrl[0], ctrl[1], ctrl[2], ctrl[3], t);
    (t, q, (q[0] - p[0]).hypot(q[1] - p[1]))
}

/// Finds the nearest segment/parameter on `sub` to document point `p`.
pub fn nearest_on_subpath(sub: &VectorSubpath, p: CurvePoint) -> Option<SegmentHit> {
    let mut best: Option<SegmentHit> = None;
    for segment in 0..segment_count(sub) {
        let ctrl = segment_controls(sub, segment)?;
        let (t, point, distance) = nearest_on_cubic(ctrl, p);
        if best.is_none_or(|b| distance < b.distance) {
            best = Some(SegmentHit { segment, t, point, distance });
        }
    }
    best
}

/// Inserts a shape-preserving anchor at `t` on `segment` via de Casteljau split.
///
/// Returns the index of the newly inserted knot, or `None` when the segment is out of range.
pub fn insert_anchor(sub: &mut VectorSubpath, segment: usize, t: f64) -> Option<usize> {
    let ctrl = segment_controls(sub, segment)?;
    let (left, right) = split_cubic(ctrl[0], ctrl[1], ctrl[2], ctrl[3], t);
    let n = sub.knots.len();
    let end_idx = (segment + 1) % n;
    let start_smooth = sub.knots.get(segment)?.smooth;
    let end_smooth = sub.knots.get(end_idx)?.smooth;
    let insert_idx = segment + 1;

    if let Some(start) = sub.knots.get_mut(segment) {
        start.out_ctrl = left[1];
    }
    if let Some(end) = sub.knots.get_mut(end_idx) {
        end.in_ctrl = right[2];
    }
    let start_w = sub.knots.get(segment).map_or(1.0, |k| k.width_scale);
    let end_w = sub.knots.get(end_idx).map_or(1.0, |k| k.width_scale);
    let knot = VectorKnot {
        anchor: left[3],
        in_ctrl: left[2],
        out_ctrl: right[1],
        smooth: start_smooth || end_smooth,
        symmetric: false,
        width_scale: start_w + (end_w - start_w) * (t.clamp(0.0, 1.0) as f32),
    };
    sub.knots.insert(insert_idx, knot);
    Some(insert_idx)
}

/// Applies a pointer displacement at curve parameter `t` to the two interior control points.
///
/// With anchors `P0`/`P3` fixed, each interior control moves by `delta / (2·B(t))`, so the cubic at
/// `t` moves by exactly `delta` (`B1(t) = 3(1-t)²t`, `B2(t) = 3(1-t)t²` are the control weights).
/// `t` is clamped to `0.05..=0.95` so the weights never vanish and handles stay finite.
pub fn bend_segment(ctrl: [CurvePoint; 4], t: f64, delta: CurvePoint) -> [CurvePoint; 4] {
    let t = t.clamp(0.05, 0.95);
    let u = 1.0 - t;
    let w1 = 3.0 * u * u * t;
    let w2 = 3.0 * u * t * t;
    let mut out = ctrl;
    out[1] = [ctrl[1][0] + delta[0] / (2.0 * w1), ctrl[1][1] + delta[1] / (2.0 * w1)];
    out[2] = [ctrl[2][0] + delta[0] / (2.0 * w2), ctrl[2][1] + delta[1] / (2.0 * w2)];
    out
}

/// Bends one segment of `sub` in place. Returns `false` when `segment` is out of range.
pub fn bend_subpath_segment(sub: &mut VectorSubpath, segment: usize, t: f64, delta: CurvePoint) -> bool {
    let Some(ctrl) = segment_controls(sub, segment) else {
        return false;
    };
    let bent = bend_segment(ctrl, t, delta);
    let n = sub.knots.len();
    let end_idx = (segment + 1) % n;
    let Some(start) = sub.knots.get_mut(segment) else {
        return false;
    };
    start.out_ctrl = bent[1];
    if let Some(end) = sub.knots.get_mut(end_idx) {
        end.in_ctrl = bent[2];
    }
    true
}

/// Snaps `target` to the nearest multiple of `step_deg` around `origin`, preserving distance.
pub fn snap_angle_from(origin: CurvePoint, target: CurvePoint, step_deg: f64) -> CurvePoint {
    let dx = target[0] - origin[0];
    let dy = target[1] - origin[1];
    let len = dx.hypot(dy);
    if len <= 1e-9 || step_deg <= 0.0 {
        return target;
    }
    let step = step_deg.to_radians();
    let snapped = (dy.atan2(dx) / step).round() * step;
    [origin[0] + len * snapped.cos(), origin[1] + len * snapped.sin()]
}

/// Snaps `target` to the nearest multiple of `step_deg` around the previous anchor, preserving distance.
pub fn snap_point_to_angle(origin: CurvePoint, target: CurvePoint, step_deg: f64) -> CurvePoint {
    snap_angle_from(origin, target, step_deg)
}

const COINCIDENT_EPS: f64 = 1e-6;

/// Centripetal chord interval $\|b - a\|^{0.5}$ (returns `0.0` for coincident points).
fn centripetal_dt(a: CurvePoint, b: CurvePoint) -> f64 {
    let dist = (b[0] - a[0]).hypot(b[1] - a[1]);
    if dist < COINCIDENT_EPS { 0.0 } else { dist.sqrt() }
}

/// Exact centripetal Catmull-Rom ($\alpha = 0.5$) derivative $P'(t_i)$ at `curr` given neighbours.
fn centripetal_derivative(prev: CurvePoint, curr: CurvePoint, next: CurvePoint) -> (CurvePoint, f64, f64) {
    let d0 = centripetal_dt(prev, curr);
    let d1 = centripetal_dt(curr, next);
    if d0 <= 0.0 && d1 <= 0.0 {
        return ([0.0, 0.0], 0.0, 0.0);
    }
    if d0 <= 0.0 {
        return ([(next[0] - curr[0]) / d1, (next[1] - curr[1]) / d1], 0.0, d1);
    }
    if d1 <= 0.0 {
        return ([(curr[0] - prev[0]) / d0, (curr[1] - prev[1]) / d0], d0, 0.0);
    }
    let inv_sum = 1.0 / (d0 + d1);
    let w_prev = d1 * inv_sum / d0;
    let w_next = d0 * inv_sum / d1;
    let dx = w_prev * (curr[0] - prev[0]) + w_next * (next[0] - curr[0]);
    let dy = w_prev * (curr[1] - prev[1]) + w_next * (next[1] - curr[1]);
    ([dx, dy], d0, d1)
}

/// Converts `anchors` into cubic Bézier knots using **Centripetal Catmull-Rom** ($\alpha = 0.5$).
///
/// Unlike uniform Catmull-Rom, centripetal parameterization eliminates loops and overshoot
/// when consecutive segments have widely different lengths, and guards coincident points
/// against division by zero.
pub fn compute_curvature_knots(anchors: &[CurvePoint], closed: bool) -> Vec<VectorKnot> {
    let n = anchors.len();
    if n == 0 {
        return Vec::new();
    }
    if n == 1 {
        return vec![VectorKnot::corner(anchors[0][0], anchors[0][1])];
    }
    let mut knots = Vec::with_capacity(n);
    for (i, &anchor) in anchors.iter().enumerate() {
        let (deriv, d_prev, d_next) = if closed {
            centripetal_derivative(anchors[(i + n - 1) % n], anchor, anchors[(i + 1) % n])
        } else if i == 0 {
            let d1 = centripetal_dt(anchor, anchors[1]);
            if d1 <= 0.0 {
                ([0.0, 0.0], 0.0, 0.0)
            } else {
                ([(anchors[1][0] - anchor[0]) / d1, (anchors[1][1] - anchor[1]) / d1], d1, d1)
            }
        } else if i == n - 1 {
            let d0 = centripetal_dt(anchors[n - 2], anchor);
            if d0 <= 0.0 {
                ([0.0, 0.0], 0.0, 0.0)
            } else {
                ([(anchor[0] - anchors[n - 2][0]) / d0, (anchor[1] - anchors[n - 2][1]) / d0], d0, d0)
            }
        } else {
            centripetal_derivative(anchors[i - 1], anchor, anchors[i + 1])
        };
        let in_scale = d_prev / 3.0;
        let out_scale = d_next / 3.0;
        knots.push(VectorKnot {
            anchor,
            in_ctrl: [anchor[0] - deriv[0] * in_scale, anchor[1] - deriv[1] * in_scale],
            out_ctrl: [anchor[0] + deriv[0] * out_scale, anchor[1] + deriv[1] * out_scale],
            smooth: true,
            symmetric: (d_prev - d_next).abs() <= 1e-6,
            width_scale: 1.0,
        });
    }
    knots
}

fn lerp_pt(a: CurvePoint, b: CurvePoint, t: f64) -> CurvePoint {
    [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]
}

fn boehm_insert_knot(knots: &mut Vec<f64>, ctrl: &mut Vec<CurvePoint>, u: f64) {
    const P: usize = 3;
    let Some(k) = (P..knots.len().saturating_sub(P + 1)).rfind(|&i| knots[i] <= u) else {
        return;
    };
    let mut next_ctrl = Vec::with_capacity(ctrl.len() + 1);
    for i in 0..=ctrl.len() {
        if i <= k - P {
            next_ctrl.push(ctrl[i]);
        } else if i <= k {
            let denom = knots[i + P] - knots[i];
            let alpha = if denom.abs() < 1e-12 { 0.0 } else { (u - knots[i]) / denom };
            next_ctrl.push(lerp_pt(ctrl[i - 1], ctrl[i], alpha));
        } else {
            next_ctrl.push(ctrl[i - 1]);
        }
    }
    knots.insert(k + 1, u);
    *ctrl = next_ctrl;
}

/// Converts a control polygon into exact piecewise cubic Bézier knots representing a
/// **Clamped Uniform Cubic B-Spline** (open) or **Periodic Uniform Cubic B-Spline** (closed).
///
/// The resulting curve is $C^2$-continuous at every interior junction and stays strictly
/// within the convex hull of `anchors` (zero overshoot).
pub fn compute_bspline_knots(anchors: &[CurvePoint], closed: bool) -> Vec<VectorKnot> {
    let n = anchors.len();
    if n == 0 {
        return Vec::new();
    }
    if n == 1 {
        return vec![VectorKnot::corner(anchors[0][0], anchors[0][1])];
    }
    if n == 2 {
        return vec![
            VectorKnot::corner(anchors[0][0], anchors[0][1]),
            VectorKnot::corner(anchors[1][0], anchors[1][1]),
        ];
    }
    if closed {
        let mut out = Vec::with_capacity(n);
        for i in 0..n {
            let prev = anchors[(i + n - 1) % n];
            let curr = anchors[i];
            let next = anchors[(i + 1) % n];
            let in_ctrl = lerp_pt(prev, curr, 2.0 / 3.0);
            let out_ctrl = lerp_pt(curr, next, 1.0 / 3.0);
            let anchor = lerp_pt(in_ctrl, out_ctrl, 0.5);
            out.push(VectorKnot { anchor, in_ctrl, out_ctrl, smooth: true, symmetric: false, width_scale: 1.0 });
        }
        return out;
    }
    if n == 3 {
        // Exact degree elevation of quadratic Bézier (C0, C1, C2) to cubic Bézier.
        let b1 = lerp_pt(anchors[0], anchors[1], 2.0 / 3.0);
        let b2 = lerp_pt(anchors[2], anchors[1], 2.0 / 3.0);
        return vec![
            VectorKnot {
                anchor: anchors[0],
                in_ctrl: anchors[0],
                out_ctrl: b1,
                smooth: true,
                symmetric: false,
                width_scale: 1.0,
            },
            VectorKnot {
                anchor: anchors[2],
                in_ctrl: b2,
                out_ctrl: anchors[2],
                smooth: true,
                symmetric: false,
                width_scale: 1.0,
            },
        ];
    }
    let spans = n - 3;
    let mut kv = Vec::with_capacity(n + 4);
    kv.extend([0.0; 4]);
    for u in 1..spans {
        kv.push(u as f64);
    }
    kv.extend([spans as f64; 4]);
    let mut ctrl = anchors.to_vec();
    for u in 1..spans {
        boehm_insert_knot(&mut kv, &mut ctrl, u as f64);
        boehm_insert_knot(&mut kv, &mut ctrl, u as f64);
    }
    let mut out = Vec::with_capacity(spans + 1);
    for i in 0..=spans {
        let anchor = ctrl[i * 3];
        let in_ctrl = if i == 0 { anchor } else { ctrl[i * 3 - 1] };
        let out_ctrl = if i == spans { anchor } else { ctrl[i * 3 + 1] };
        out.push(VectorKnot { anchor, in_ctrl, out_ctrl, smooth: true, symmetric: false, width_scale: 1.0 });
    }
    out
}

/// Dispatches curve conversion for `CurvaturePen` according to `mode`.
pub fn compute_curve_knots(anchors: &[CurvePoint], closed: bool, mode: CurveMode) -> Vec<VectorKnot> {
    match mode {
        CurveMode::Centripetal => compute_curvature_knots(anchors, closed),
        CurveMode::BSpline => compute_bspline_knots(anchors, closed),
    }
}

/// Converts degrees to radians (`PI` helper keeps callers free of magic constants).
pub fn deg_to_rad(deg: f64) -> f64 {
    deg * PI / 180.0
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vector::PathOp;

    fn approx(a: f64, b: f64) -> bool {
        (a - b).abs() < 1e-6
    }

    #[test]
    fn split_cubic_midpoint_matches_curve_evaluation() {
        let p0 = [0.0, 0.0];
        let p1 = [10.0, 40.0];
        let p2 = [70.0, 40.0];
        let p3 = [80.0, 0.0];
        let (left, right) = split_cubic(p0, p1, p2, p3, 0.5);
        let expected = cubic_point(p0, p1, p2, p3, 0.5);
        assert!(approx(left[3][0], expected[0]), "left end x");
        assert!(approx(left[3][1], expected[1]), "left end y");
        assert!(approx(right[0][0], expected[0]), "right start x");
        assert!(approx(right[0][1], expected[1]), "right start y");
    }

    #[test]
    fn insert_anchor_preserves_endpoints_and_split_point() {
        let mut sub = VectorSubpath {
            knots: vec![VectorKnot::corner(0.0, 0.0), VectorKnot::corner(100.0, 0.0)],
            closed: false,
            op: PathOp::Combine,
        };
        let mut split_idx = None;
        if let Some(idx) = insert_anchor(&mut sub, 0, 0.5) {
            split_idx = Some(idx);
        }
        assert_eq!(split_idx, Some(1));
        assert_eq!(sub.knots.len(), 3);
        assert!(approx(sub.knots[1].anchor[0], 50.0));
        assert!(approx(sub.knots[0].anchor[0], 0.0));
        assert!(approx(sub.knots[2].anchor[0], 100.0));
    }

    #[test]
    fn nearest_on_subpath_finds_midpoint_of_line() {
        let sub = VectorSubpath {
            knots: vec![VectorKnot::corner(0.0, 0.0), VectorKnot::corner(100.0, 0.0)],
            closed: false,
            op: PathOp::Combine,
        };
        let hit = nearest_on_subpath(&sub, [50.0, 8.0]);
        assert!(hit.is_some(), "expected a nearest segment hit");
        if let Some(hit) = hit {
            assert_eq!(hit.segment, 0);
            assert!((hit.t - 0.5).abs() < 0.05, "t = {}", hit.t);
            assert!((hit.distance - 8.0).abs() < 1e-3);
        }
    }

    #[test]
    fn angle_snap_locks_to_45_degrees() {
        let snapped = snap_angle_from([0.0, 0.0], [10.0, 1.0], 45.0);
        assert!(approx(snapped[1], 0.0), "snapped y = {}", snapped[1]);
        assert!(snapped[0] > 9.0);
    }

    #[test]
    fn curvature_knots_are_smooth_and_preserve_anchors() {
        let anchors = [[0.0, 0.0], [50.0, 40.0], [100.0, 0.0]];
        let knots = compute_curvature_knots(&anchors, false);
        assert_eq!(knots.len(), 3);
        for (k, a) in knots.iter().zip(anchors) {
            assert_eq!(k.anchor, a);
            assert!(k.smooth);
        }
        assert!(knots[1].in_ctrl[1] > 0.0);
        assert!(knots[1].out_ctrl[1] > 0.0);
    }

    #[test]
    fn deg_to_rad_matches_pi_over_four() {
        assert!(approx(deg_to_rad(45.0), PI / 4.0));
    }

    #[test]
    fn bend_segment_moves_curve_at_t_by_exact_delta_and_keeps_endpoints() {
        let ctrl = [[0.0, 0.0], [30.0, 0.0], [70.0, 0.0], [100.0, 0.0]];
        let delta = [7.25, -12.5];
        for t in [0.1, 0.25, 0.5, 0.75, 0.9] {
            let before = cubic_point(ctrl[0], ctrl[1], ctrl[2], ctrl[3], t);
            let bent = bend_segment(ctrl, t, delta);
            let after = cubic_point(bent[0], bent[1], bent[2], bent[3], t);
            assert!((after[0] - before[0] - delta[0]).abs() < 1e-4, "dx at t={t}: {}", after[0] - before[0]);
            assert!((after[1] - before[1] - delta[1]).abs() < 1e-4, "dy at t={t}: {}", after[1] - before[1]);
            assert_eq!(bent[0], ctrl[0]);
            assert_eq!(bent[3], ctrl[3]);
        }
    }

    #[test]
    fn bend_segment_clamps_t_to_keep_handles_finite() {
        let ctrl = [[0.0, 0.0], [10.0, 10.0], [20.0, 10.0], [30.0, 0.0]];
        let bent = bend_segment(ctrl, 0.0, [5.0, 5.0]);
        assert!(bent[1][0].is_finite() && bent[1][1].is_finite());
        assert!(bent[2][0].is_finite() && bent[2][1].is_finite());
    }

    #[test]
    fn bend_subpath_segment_mutates_only_interior_controls() {
        let mut sub = VectorSubpath {
            knots: vec![VectorKnot::corner(0.0, 0.0), VectorKnot::corner(100.0, 0.0)],
            closed: false,
            op: PathOp::Combine,
        };
        assert!(bend_subpath_segment(&mut sub, 0, 0.5, [0.0, 20.0]));
        assert_eq!(sub.knots[0].anchor, [0.0, 0.0]);
        assert_eq!(sub.knots[1].anchor, [100.0, 0.0]);
        assert!((sub.knots[0].out_ctrl[1] - 26.666_666_666_666_664).abs() < 1e-6);
        assert!((sub.knots[1].in_ctrl[1] - 26.666_666_666_666_664).abs() < 1e-6);
        assert!(!bend_subpath_segment(&mut sub, 5, 0.5, [0.0, 20.0]));
    }

    #[test]
    fn centripetal_catmull_rom_avoids_overshoot_and_handles_coincident_points() {
        // Extreme 200px vs 1px spacing: uniform Catmull-Rom would overshoot >30px; centripetal stays bounded.
        let anchors = [[0.0, 0.0], [200.0, 0.0], [201.0, 0.0], [201.0, 200.0]];
        let knots = compute_curvature_knots(&anchors, false);
        assert_eq!(knots.len(), 4);
        let mid = cubic_point(knots[1].anchor, knots[1].out_ctrl, knots[2].in_ctrl, knots[2].anchor, 0.5);
        assert!(mid[0] >= 199.5 && mid[0] <= 202.0, "centripetal short segment x overshot: {}", mid[0]);
        assert!(mid[1].abs() <= 2.0, "centripetal short segment y overshot: {}", mid[1]);

        // Coincident points must stay finite (no NaN/Inf).
        let dup = [[10.0, 10.0], [10.0, 10.0], [50.0, 40.0], [50.0, 40.0]];
        let dup_knots = compute_curvature_knots(&dup, false);
        for k in &dup_knots {
            for p in [k.anchor, k.in_ctrl, k.out_ctrl] {
                assert!(p[0].is_finite() && p[1].is_finite());
            }
        }
    }

    #[test]
    fn bspline_open_and_closed_stay_in_convex_hull_and_preserve_c2_continuity() {
        let ctrl = [[0.0, 0.0], [20.0, 100.0], [80.0, 100.0], [100.0, 0.0], [140.0, 80.0], [180.0, 10.0]];
        let open = compute_bspline_knots(&ctrl, false);
        // 6 control points => 3 cubic spans => 4 knots; clamped endpoints match C0 and C5.
        assert_eq!(open.len(), 4);
        assert_eq!(open[0].anchor, ctrl[0]);
        assert_eq!(open[3].anchor, ctrl[5]);
        // Every sampled point stays inside the bounding box of control points (convex hull property).
        for w in open.windows(2) {
            for step in 0..=8 {
                let pt = cubic_point(w[0].anchor, w[0].out_ctrl, w[1].in_ctrl, w[1].anchor, step as f64 / 8.0);
                assert!((-1e-6..=180.0 + 1e-6).contains(&pt[0]), "x out of hull: {}", pt[0]);
                assert!((-1e-6..=100.0 + 1e-6).contains(&pt[1]), "y out of hull: {}", pt[1]);
            }
        }
        // C2 check at interior junctions: B2_prev - 2*J + B1_next == 0 (for equal parametric span lengths).
        // More generally, second derivative left == second derivative right:
        // 6*(B1_L - 2*B2_L + J) == 6*(J - 2*B1_R + B2_R).
        for i in 1..open.len() - 1 {
            let b1_l = open[i - 1].out_ctrl;
            let b2_l = open[i].in_ctrl;
            let j = open[i].anchor;
            let b1_r = open[i].out_ctrl;
            let b2_r = open[i + 1].in_ctrl;
            for axis in 0..2 {
                let d2_l = b1_l[axis] - 2.0 * b2_l[axis] + j[axis];
                let d2_r = j[axis] - 2.0 * b1_r[axis] + b2_r[axis];
                assert!((d2_l - d2_r).abs() < 1e-6, "C2 mismatch at knot {i} axis {axis}: {d2_l} vs {d2_r}");
            }
        }

        // Closed periodic B-spline on a square stays strictly inside [0..100]^2.
        let square = [[0.0, 0.0], [100.0, 0.0], [100.0, 100.0], [0.0, 100.0]];
        let closed = compute_bspline_knots(&square, true);
        assert_eq!(closed.len(), 4);
        for i in 0..closed.len() {
            let a = &closed[i];
            let b = &closed[(i + 1) % closed.len()];
            let mid = cubic_point(a.anchor, a.out_ctrl, b.in_ctrl, b.anchor, 0.5);
            assert!(mid[0] > 0.0 && mid[0] < 100.0 && mid[1] > 0.0 && mid[1] < 100.0);
        }
    }
}
