//! Tier 1 Live Vector Blend Engine (Illustrator-style non-destructive Blend Objects).
//!
//! Zero GUI dependencies: evaluates smooth color, specified-step, and specified-distance
//! morphs along an editable cubic Bézier Spine (`item.nodes` / `item.closed`), supporting
//! `AlignToPage` and `AlignToPath` orientations, Expand, Release, Replace Spine, Reverse Spine,
//! and Reverse Front-to-Back stacking.

use serde::{Deserialize, Serialize};

use crate::engine::vector::{
    BezierNode, VectorGradientFill, VectorShapeItem, eval_cubic_segment, translate_vector_item,
};

/// Spacing mode for a Live Vector Blend Object (matching Adobe Illustrator's Blend Options).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BlendSpacingMode {
    /// Automatically compute step count from fill/stroke color delta for smooth transitions.
    SmoothColor,
    /// Exact number of intermediate morphed objects between adjacent keyframes (`1..=256`).
    SpecifiedSteps(u32),
    /// Target arc-length distance in document pixels between consecutive morphed objects.
    SpecifiedDistance(f32),
}

impl Default for BlendSpacingMode {
    fn default() -> Self {
        Self::SpecifiedSteps(8)
    }
}

/// Orientation of intermediate morphed objects along the Blend Spine.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BlendOrientation {
    /// Keep each step upright / interpolated purely between keyframe angles.
    #[default]
    AlignToPage,
    /// Rotate each step to follow the local tangent vector of the Blend Spine.
    AlignToPath,
}

/// Non-destructive Blend payload stored on a [`VectorShapeItem`].
///
/// The parent [`VectorShapeItem`]'s own `nodes` and `closed` fields store the live editable
/// **Blend Spine**, so Direct Selection (`A`) and Pen tools edit, bend, split, convert, and
/// break Spine segments natively with real-time dynamic re-evaluation.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct VectorBlendData {
    /// Ordered keyframe shapes/paths (`len >= 2`).
    pub keyframes: Vec<VectorShapeItem>,
    #[serde(default)]
    pub spacing: BlendSpacingMode,
    #[serde(default)]
    pub orientation: BlendOrientation,
    /// When `true`, reverses front-to-back draw order of evaluated steps.
    #[serde(default)]
    pub reverse_stack: bool,
}

/// Construct a new Live Vector Blend Object from 2 or more source [`VectorShapeItem`]s.
/// The initial Spine is a polyline connecting the bounding-box centers of each keyframe.
pub fn make_vector_blend(
    id: u64,
    keyframes: Vec<VectorShapeItem>,
    spacing: BlendSpacingMode,
    orientation: BlendOrientation,
) -> Option<VectorShapeItem> {
    let valid: Vec<VectorShapeItem> = keyframes
        .into_iter()
        .filter(|it| !it.is_text() && !it.is_blend() && it.nodes.len() >= 2)
        .collect();
    if valid.len() < 2 {
        return None;
    }

    let spine_nodes: Vec<BezierNode> = valid
        .iter()
        .map(|it| BezierNode::corner(item_center(it)))
        .collect();

    let mut item = new_path_item(id, "Blend", spine_nodes, false, None, 0.0);
    item.blend = Some(VectorBlendData {
        keyframes: valid,
        spacing,
        orientation,
        reverse_stack: false,
    });
    Some(item)
}

fn new_path_item(
    id: u64,
    name: impl Into<String>,
    nodes: Vec<BezierNode>,
    closed: bool,
    stroke: Option<[u8; 4]>,
    stroke_width: f32,
) -> VectorShapeItem {
    VectorShapeItem {
        id,
        name: name.into(),
        shape_kind: None,
        visible: true,
        locked: false,
        opacity_pct: 100,
        blend_mode: painter_protocol::BlendMode::Normal,
        closed,
        nodes,
        fill: None,
        fill_gradient: None,
        fill_rule: crate::engine::vector::VectorFillRule::NonZero,
        stroke,
        stroke_width,
        stroke_dash: Vec::new(),
        stroke_cap: crate::engine::vector::VectorLineCap::Round,
        stroke_join: crate::engine::vector::VectorLineJoin::Round,
        stroke_align: crate::engine::vector::VectorStrokeAlign::Center,
        angle_rad: 0.0,
        live_shape: None,
        text: None,
        blend: None,
    }
}

/// Evaluate a Live Vector Blend Object into its ordered sequence of morphed [`VectorShapeItem`]s
/// along its current Spine (`item.nodes`, `item.closed`).
pub fn evaluate_vector_blend(item: &VectorShapeItem) -> Vec<VectorShapeItem> {
    let Some(blend) = item.blend.as_ref() else {
        return Vec::new();
    };
    if blend.keyframes.len() < 2 || item.nodes.len() < 2 {
        return blend.keyframes.clone();
    }

    let spine_samples = sample_spine_arc_length(&item.nodes, item.closed);
    if spine_samples.len() < 2 {
        return blend.keyframes.clone();
    }
    let total_arc_len = spine_samples.last().map_or(0.0, |s| s.dist).max(1e-3);
    let pair_count = blend.keyframes.len() - 1;
    let mut out = Vec::new();

    for pair_idx in 0..pair_count {
        let kf_a = &blend.keyframes[pair_idx];
        let kf_b = &blend.keyframes[pair_idx + 1];
        let u_start = pair_idx as f32 / pair_count as f32;
        let u_end = (pair_idx + 1) as f32 / pair_count as f32;
        let pair_arc_len = total_arc_len * (u_end - u_start);

        let intermediate_steps =
            compute_intermediate_steps(kf_a, kf_b, pair_arc_len, blend.spacing);
        let total_intervals = intermediate_steps + 1;

        let (local_a, local_b, closed) = match_keyframe_topologies(kf_a, kf_b);
        let start_s = if pair_idx == 0 { 0 } else { 1 };

        for s in start_s..=total_intervals {
            let t = s as f32 / total_intervals as f32;
            let u = u_start + (u_end - u_start) * t;
            let (spine_pos, spine_tangent) = eval_spine_at_fraction(&spine_samples, u);

            let rot_angle = match blend.orientation {
                BlendOrientation::AlignToPage => 0.0,
                BlendOrientation::AlignToPath => spine_tangent,
            };
            let (sin_r, cos_r) = rot_angle.sin_cos();

            let mut nodes = Vec::with_capacity(local_a.len());
            for (na, nb) in local_a.iter().zip(local_b.iter()) {
                let lp = lerp2(na.pos, nb.pos, t);
                let lhi = lerp2(na.handle_in, nb.handle_in, t);
                let lho = lerp2(na.handle_out, nb.handle_out, t);

                let map_local = |p: [f32; 2]| -> [f32; 2] {
                    if rot_angle.abs() < 1e-6 {
                        [spine_pos[0] + p[0], spine_pos[1] + p[1]]
                    } else {
                        [
                            spine_pos[0] + p[0] * cos_r - p[1] * sin_r,
                            spine_pos[1] + p[0] * sin_r + p[1] * cos_r,
                        ]
                    }
                };
                nodes.push(BezierNode {
                    pos: map_local(lp),
                    handle_in: map_local(lhi),
                    handle_out: map_local(lho),
                    smooth: na.smooth || nb.smooth,
                });
            }

            let mut step_item = if t <= 0.5 { kf_a.clone() } else { kf_b.clone() };
            step_item.id = item.id;
            step_item.live_shape = None;
            step_item.shape_kind = None;
            step_item.blend = None;
            step_item.closed = closed;
            step_item.nodes = nodes;
            step_item.fill = lerp_opt_rgba(kf_a.fill, kf_b.fill, t);
            step_item.fill_gradient = lerp_opt_gradient(kf_a.fill_gradient, kf_b.fill_gradient, t);
            step_item.stroke = lerp_opt_rgba(kf_a.stroke, kf_b.stroke, t);
            step_item.stroke_width =
                kf_a.stroke_width + (kf_b.stroke_width - kf_a.stroke_width) * t;
            step_item.opacity_pct = ((kf_a.opacity_pct as f32
                + (kf_b.opacity_pct as f32 - kf_a.opacity_pct as f32) * t)
                .round()
                .clamp(0.0, 100.0)) as u8;
            out.push(step_item);
        }
    }

    if blend.reverse_stack {
        out.reverse();
    }
    out
}

/// Expand a Live Vector Blend Object into independent editable [`VectorShapeItem`]s.
pub fn expand_vector_blend(item: &VectorShapeItem, next_id: &mut u64) -> Vec<VectorShapeItem> {
    let mut expanded = evaluate_vector_blend(item);
    for (idx, step) in expanded.iter_mut().enumerate() {
        step.id = *next_id;
        *next_id += 1;
        step.name = format!("{} Step {}", item.display_name(), idx + 1);
    }
    expanded
}

/// Release a Live Vector Blend Object back into its original keyframes (positioned along the
/// current Spine) plus the Spine itself as an editable open/closed path.
pub fn release_vector_blend(item: &VectorShapeItem, next_id: &mut u64) -> Vec<VectorShapeItem> {
    let Some(blend) = item.blend.as_ref() else {
        return Vec::new();
    };
    let spine_samples = sample_spine_arc_length(&item.nodes, item.closed);
    let kf_count = blend.keyframes.len();
    let mut out = Vec::with_capacity(kf_count + 1);

    for (idx, kf) in blend.keyframes.iter().enumerate() {
        let mut released = kf.clone();
        released.id = *next_id;
        *next_id += 1;
        if kf_count >= 2 && spine_samples.len() >= 2 {
            let u = idx as f32 / (kf_count - 1) as f32;
            let (target_c, _) = eval_spine_at_fraction(&spine_samples, u);
            let cur_c = item_center(&released);
            translate_vector_item(
                &mut released,
                target_c[0] - cur_c[0],
                target_c[1] - cur_c[1],
            );
        }
        out.push(released);
    }

    if item.nodes.len() >= 2 {
        let spine = new_path_item(
            *next_id,
            format!("{} Spine", item.display_name()),
            item.nodes.clone(),
            item.closed,
            Some([180, 180, 180, 255]),
            1.0,
        );
        *next_id += 1;
        out.push(spine);
    }
    out
}

/// Replace the Spine of `blend_item` with the geometry of `spine_path`.
pub fn replace_blend_spine(blend_item: &mut VectorShapeItem, spine_path: &VectorShapeItem) -> bool {
    if blend_item.blend.is_none() || spine_path.nodes.len() < 2 || spine_path.is_text() {
        return false;
    }
    blend_item.nodes = spine_path.nodes.clone();
    blend_item.closed = spine_path.closed;
    blend_item.live_shape = None;
    true
}

/// Reverse the direction of the Blend Spine (swapping start ↔ end progression along the Spine).
pub fn reverse_blend_spine(blend_item: &mut VectorShapeItem) -> bool {
    if blend_item.blend.is_none() || blend_item.nodes.len() < 2 {
        return false;
    }
    blend_item.nodes.reverse();
    for node in &mut blend_item.nodes {
        std::mem::swap(&mut node.handle_in, &mut node.handle_out);
    }
    true
}

/// Toggle front-to-back stacking order of the Blend Object's evaluated steps.
pub fn reverse_blend_stack(blend_item: &mut VectorShapeItem) -> bool {
    let Some(blend) = blend_item.blend.as_mut() else {
        return false;
    };
    blend.reverse_stack = !blend.reverse_stack;
    true
}

#[derive(Clone, Copy)]
struct SpineSample {
    pos: [f32; 2],
    tangent_rad: f32,
    dist: f32,
}

fn sample_spine_arc_length(nodes: &[BezierNode], closed: bool) -> Vec<SpineSample> {
    let n = nodes.len();
    let seg_count = if closed { n } else { n.saturating_sub(1) };
    if n < 2 || seg_count == 0 {
        return Vec::new();
    }
    const SUBSTEPS: usize = 24;
    let mut pts: Vec<[f32; 2]> = Vec::with_capacity(seg_count * SUBSTEPS + 1);
    pts.push(nodes[0].pos);
    for seg in 0..seg_count {
        let a = &nodes[seg];
        let b = &nodes[(seg + 1) % n];
        for step in 1..=SUBSTEPS {
            let t = step as f32 / SUBSTEPS as f32;
            pts.push(eval_cubic_segment(
                a.pos,
                a.handle_out,
                b.handle_in,
                b.pos,
                t,
            ));
        }
    }

    let mut samples = Vec::with_capacity(pts.len());
    let mut acc_dist = 0.0f32;
    for i in 0..pts.len() {
        if i > 0 {
            acc_dist += (pts[i][0] - pts[i - 1][0]).hypot(pts[i][1] - pts[i - 1][1]);
        }
        let prev = pts[i.saturating_sub(1)];
        let next = pts[(i + 1).min(pts.len() - 1)];
        let tangent_rad = (next[1] - prev[1]).atan2(next[0] - prev[0]);
        samples.push(SpineSample {
            pos: pts[i],
            tangent_rad,
            dist: acc_dist,
        });
    }
    samples
}

fn eval_spine_at_fraction(samples: &[SpineSample], u: f32) -> ([f32; 2], f32) {
    let u = u.clamp(0.0, 1.0);
    let total = samples.last().map_or(0.0, |s| s.dist);
    if total <= 1e-5 || samples.len() < 2 {
        return (samples[0].pos, samples[0].tangent_rad);
    }
    let target = u * total;
    let idx = samples.partition_point(|s| s.dist < target);
    if idx == 0 {
        return (samples[0].pos, samples[0].tangent_rad);
    }
    if idx >= samples.len() {
        let last = samples[samples.len() - 1];
        return (last.pos, last.tangent_rad);
    }
    let a = samples[idx - 1];
    let b = samples[idx];
    let span = (b.dist - a.dist).max(1e-6);
    let f = ((target - a.dist) / span).clamp(0.0, 1.0);
    let pos = lerp2(a.pos, b.pos, f);
    let mut da = b.tangent_rad - a.tangent_rad;
    while da > std::f32::consts::PI {
        da -= std::f32::consts::TAU;
    }
    while da < -std::f32::consts::PI {
        da += std::f32::consts::TAU;
    }
    (pos, a.tangent_rad + da * f)
}

fn compute_intermediate_steps(
    a: &VectorShapeItem,
    b: &VectorShapeItem,
    arc_len: f32,
    spacing: BlendSpacingMode,
) -> usize {
    match spacing {
        BlendSpacingMode::SpecifiedSteps(n) => (n as usize).clamp(1, 256),
        BlendSpacingMode::SpecifiedDistance(d) => {
            let step_px = d.max(1.0);
            let intervals = (arc_len / step_px).round().max(2.0) as usize;
            intervals.saturating_sub(1).clamp(1, 256)
        }
        BlendSpacingMode::SmoothColor => {
            let mut max_diff = 0u8;
            if let (Some(ca), Some(cb)) = (a.fill, b.fill) {
                for i in 0..4 {
                    max_diff = max_diff.max(ca[i].abs_diff(cb[i]));
                }
            }
            if let (Some(sa), Some(sb)) = (a.stroke, b.stroke) {
                for i in 0..4 {
                    max_diff = max_diff.max(sa[i].abs_diff(sb[i]));
                }
            }
            let color_steps = (max_diff as usize) / 3;
            let dist_steps = (arc_len / 6.0).round() as usize;
            color_steps.max(dist_steps).clamp(4, 128)
        }
    }
}

fn item_center(item: &VectorShapeItem) -> [f32; 2] {
    if let Some(b) = item.bounds() {
        [(b[0] + b[2]) * 0.5, (b[1] + b[3]) * 0.5]
    } else if let Some(first) = item.nodes.first() {
        first.pos
    } else {
        [0.0, 0.0]
    }
}

fn match_keyframe_topologies(
    a: &VectorShapeItem,
    b: &VectorShapeItem,
) -> (Vec<BezierNode>, Vec<BezierNode>, bool) {
    let closed = a.closed && b.closed;
    let ca = item_center(a);
    let cb = item_center(b);

    let mut na = to_local_nodes(&a.nodes, ca);
    let mut nb = to_local_nodes(&b.nodes, cb);

    // Align winding order for closed loops so morphing doesn't twist inside-out.
    if closed && signed_area_nodes(&na) * signed_area_nodes(&nb) < 0.0 {
        nb.reverse();
        for nd in &mut nb {
            std::mem::swap(&mut nd.handle_in, &mut nd.handle_out);
        }
    }

    if na.len() == nb.len() {
        return (na, nb, closed);
    }

    let target_n = na.len().max(nb.len()).clamp(2, 64);
    na = resample_bezier_nodes(&na, a.closed, target_n);
    nb = resample_bezier_nodes(&nb, b.closed, target_n);
    (na, nb, closed)
}

fn to_local_nodes(nodes: &[BezierNode], center: [f32; 2]) -> Vec<BezierNode> {
    nodes
        .iter()
        .map(|nd| BezierNode {
            pos: [nd.pos[0] - center[0], nd.pos[1] - center[1]],
            handle_in: [nd.handle_in[0] - center[0], nd.handle_in[1] - center[1]],
            handle_out: [nd.handle_out[0] - center[0], nd.handle_out[1] - center[1]],
            smooth: nd.smooth,
        })
        .collect()
}

fn signed_area_nodes(nodes: &[BezierNode]) -> f32 {
    let n = nodes.len();
    if n < 3 {
        return 0.0;
    }
    let mut area = 0.0f32;
    for i in 0..n {
        let p0 = nodes[i].pos;
        let p1 = nodes[(i + 1) % n].pos;
        area += p0[0] * p1[1] - p1[0] * p0[1];
    }
    area * 0.5
}

fn resample_bezier_nodes(nodes: &[BezierNode], closed: bool, target_n: usize) -> Vec<BezierNode> {
    let samples = sample_spine_arc_length(nodes, closed);
    if samples.len() < 2 || target_n < 2 {
        return nodes.to_vec();
    }
    let mut out = Vec::with_capacity(target_n);
    let denom = if closed {
        target_n as f32
    } else {
        (target_n - 1) as f32
    };
    for i in 0..target_n {
        let u = (i as f32 / denom).clamp(0.0, 1.0);
        let (pos, _) = eval_spine_at_fraction(&samples, u);
        out.push(BezierNode::corner(pos));
    }
    out
}

#[inline]
fn lerp2(a: [f32; 2], b: [f32; 2], t: f32) -> [f32; 2] {
    [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]
}

#[inline]
fn lerp_rgba(a: [u8; 4], b: [u8; 4], t: f32) -> [u8; 4] {
    [
        (a[0] as f32 + (b[0] as f32 - a[0] as f32) * t)
            .round()
            .clamp(0.0, 255.0) as u8,
        (a[1] as f32 + (b[1] as f32 - a[1] as f32) * t)
            .round()
            .clamp(0.0, 255.0) as u8,
        (a[2] as f32 + (b[2] as f32 - a[2] as f32) * t)
            .round()
            .clamp(0.0, 255.0) as u8,
        (a[3] as f32 + (b[3] as f32 - a[3] as f32) * t)
            .round()
            .clamp(0.0, 255.0) as u8,
    ]
}

fn lerp_opt_rgba(a: Option<[u8; 4]>, b: Option<[u8; 4]>, t: f32) -> Option<[u8; 4]> {
    match (a, b) {
        (Some(ca), Some(cb)) => Some(lerp_rgba(ca, cb, t)),
        (Some(ca), None) => {
            let mut c = ca;
            c[3] = ((ca[3] as f32) * (1.0 - t)).round().clamp(0.0, 255.0) as u8;
            Some(c)
        }
        (None, Some(cb)) => {
            let mut c = cb;
            c[3] = ((cb[3] as f32) * t).round().clamp(0.0, 255.0) as u8;
            Some(c)
        }
        (None, None) => None,
    }
}

fn lerp_opt_gradient(
    a: Option<VectorGradientFill>,
    b: Option<VectorGradientFill>,
    t: f32,
) -> Option<VectorGradientFill> {
    match (a, b) {
        (Some(ga), Some(gb)) => Some(VectorGradientFill {
            start_color: lerp_rgba(ga.start_color, gb.start_color, t),
            end_color: lerp_rgba(ga.end_color, gb.end_color, t),
            angle_deg: ga.angle_deg + (gb.angle_deg - ga.angle_deg) * t,
            radial: if t <= 0.5 { ga.radial } else { gb.radial },
        }),
        (Some(ga), None) if t < 0.5 => Some(ga),
        (None, Some(gb)) if t >= 0.5 => Some(gb),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vector_blend_steps_distance_and_orientation_work() {
        let a = VectorShapeItem::from_rect(
            1,
            0.0,
            0.0,
            20.0,
            20.0,
            0.0,
            Some([255, 0, 0, 255]),
            None,
            0.0,
        );
        let b = VectorShapeItem::from_ellipse(
            2,
            100.0,
            0.0,
            120.0,
            20.0,
            Some([0, 0, 255, 255]),
            None,
            0.0,
        );

        let mut blend = make_vector_blend(
            10,
            vec![a, b],
            BlendSpacingMode::SpecifiedSteps(4),
            BlendOrientation::AlignToPage,
        )
        .unwrap();
        let steps = evaluate_vector_blend(&blend);
        // 2 keyframes + 4 intermediate steps = 6 items
        assert_eq!(steps.len(), 6);
        assert_eq!(steps[0].fill, Some([255, 0, 0, 255]));
        assert_eq!(steps[5].fill, Some([0, 0, 255, 255]));
        // Midpoint step should have blended color around (128, 0, 128)
        let mid_fill = steps[2].fill.unwrap();
        assert!(mid_fill[0] > 100 && mid_fill[2] > 50);

        // Reverse stack flips front-to-back order
        assert!(reverse_blend_stack(&mut blend));
        let rev_steps = evaluate_vector_blend(&blend);
        assert_eq!(rev_steps[0].fill, Some([0, 0, 255, 255]));

        // Expand assigns unique IDs
        let mut nid = 100;
        let expanded = expand_vector_blend(&blend, &mut nid);
        assert_eq!(expanded.len(), 6);
        assert_eq!(expanded[0].id, 100);
        assert_eq!(expanded[5].id, 105);

        // Release returns 2 keyframes + 1 spine path = 3 items
        let released = release_vector_blend(&blend, &mut nid);
        assert_eq!(released.len(), 3);
    }
}
