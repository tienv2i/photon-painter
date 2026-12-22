//! Serializable [`TransformOperation`] history & multi-layer affine application (`L2`, zero GUI).
//!
//! Powers `Repeat Last Transform`, `Transform Each`, and `Step and Repeat` across Raster,
//! Vector (preserving Bézier paths & live shapes when axis-aligned), Text, Layer Mask, and Group layers.

use std::collections::HashSet;

use serde::{Deserialize, Serialize};

use crate::doc::{LayerKind, LayerNode, PainterDocument};
use crate::geom::{Affine, PixelRect, PixelSize};
use crate::mask::LayerMask;
use crate::selection::SelectionMask;
use crate::transform::math::{
    TransformAnchor, TransformMatrix, TransformMode, TransformParams, TransformResample, apply_affine,
};
use crate::transform::{
    compute_surface_bounds, compute_text_bounds, compute_vector_bounds, transform_selection_mask_matrix,
    transform_surface_matrix, transform_text_data,
};

const MAX_ABS_TRANSLATE: f64 = 65_536.0;
const MIN_SCALE: f64 = 0.01;
const MAX_SCALE: f64 = 100.0;
const MAX_ABS_SKEW_DEG: f64 = 85.0;

/// Pivot selection mode for `Step and Repeat`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StepRepeatPivotMode {
    /// Each selected object transforms around its own 3×3 anchor point.
    #[default]
    ObjectAnchor,
    /// All selected objects transform around the anchor point of their combined bounding box.
    SelectionCenter,
    /// All selected objects transform around an explicit document-space point `(pivot_x, pivot_y)`.
    Custom,
}

impl StepRepeatPivotMode {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::ObjectAnchor => "object_anchor",
            Self::SelectionCenter => "selection_center",
            Self::Custom => "custom",
        }
    }

    pub fn from_id(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "object_anchor" | "object" | "anchor" => Some(Self::ObjectAnchor),
            "selection_center" | "selection" | "combined" => Some(Self::SelectionCenter),
            "custom" | "point" => Some(Self::Custom),
            _ => None,
        }
    }
}

/// Serializable affine transform record stored as workspace transform history.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct TransformOperation {
    pub tx: f64,
    pub ty: f64,
    pub scale_x: f64,
    pub scale_y: f64,
    pub rotation_deg: f64,
    pub skew_x_deg: f64,
    pub skew_y_deg: f64,
    pub flip_h: bool,
    pub flip_v: bool,
    pub anchor: TransformAnchor,
    pub resample: TransformResample,
    #[serde(default)]
    pub with_copy: bool,
}

impl Default for TransformOperation {
    fn default() -> Self {
        Self::identity()
    }
}

impl TransformOperation {
    #[must_use]
    pub const fn identity() -> Self {
        Self {
            tx: 0.0,
            ty: 0.0,
            scale_x: 1.0,
            scale_y: 1.0,
            rotation_deg: 0.0,
            skew_x_deg: 0.0,
            skew_y_deg: 0.0,
            flip_h: false,
            flip_v: false,
            anchor: TransformAnchor::Center,
            resample: TransformResample::Bilinear,
            with_copy: false,
        }
    }

    #[must_use]
    pub const fn from_translation(tx: f64, ty: f64, with_copy: bool) -> Self {
        Self { tx, ty, with_copy, ..Self::identity() }
    }

    #[must_use]
    pub const fn from_transform_params(params: &TransformParams, with_copy: bool) -> Self {
        Self {
            tx: params.tx,
            ty: params.ty,
            scale_x: params.scale_x,
            scale_y: params.scale_y,
            rotation_deg: params.rotation_deg,
            skew_x_deg: params.skew_x_deg,
            skew_y_deg: params.skew_y_deg,
            flip_h: params.flip_h,
            flip_v: params.flip_v,
            anchor: params.anchor,
            resample: params.resample,
            with_copy,
        }
    }

    #[must_use]
    pub fn is_identity(&self) -> bool {
        self.tx.abs() < 1e-6
            && self.ty.abs() < 1e-6
            && (self.scale_x - 1.0).abs() < 1e-6
            && (self.scale_y - 1.0).abs() < 1e-6
            && self.rotation_deg.abs() < 1e-6
            && self.skew_x_deg.abs() < 1e-6
            && self.skew_y_deg.abs() < 1e-6
            && !self.flip_h
            && !self.flip_v
    }

    /// Validates all numeric fields are finite and within safe bounds.
    pub fn validate(&self) -> Result<(), String> {
        let vals = [self.tx, self.ty, self.scale_x, self.scale_y, self.rotation_deg, self.skew_x_deg, self.skew_y_deg];
        if vals.iter().any(|v| !v.is_finite()) {
            return Err("transform parameters must be finite numbers".to_string());
        }
        if self.tx.abs() > MAX_ABS_TRANSLATE || self.ty.abs() > MAX_ABS_TRANSLATE {
            return Err(format!("translation exceeds safe bounds ({MAX_ABS_TRANSLATE} px)"));
        }
        if !(MIN_SCALE..=MAX_SCALE).contains(&self.scale_x) || !(MIN_SCALE..=MAX_SCALE).contains(&self.scale_y) {
            return Err(format!("scale must be between {MIN_SCALE} and {MAX_SCALE}"));
        }
        if self.skew_x_deg.abs() > MAX_ABS_SKEW_DEG || self.skew_y_deg.abs() > MAX_ABS_SKEW_DEG {
            return Err(format!("skew must be between -{MAX_ABS_SKEW_DEG} and {MAX_ABS_SKEW_DEG} deg"));
        }
        Ok(())
    }

    /// Converts this operation into concrete [`TransformParams`] around `pivot`.
    #[must_use]
    pub fn to_params(&self, pivot: [f64; 2]) -> TransformParams {
        TransformParams {
            tx: self.tx,
            ty: self.ty,
            scale_x: self.scale_x.clamp(MIN_SCALE, MAX_SCALE),
            scale_y: self.scale_y.clamp(MIN_SCALE, MAX_SCALE),
            rotation_deg: self.rotation_deg,
            skew_x_deg: self.skew_x_deg.clamp(-MAX_ABS_SKEW_DEG, MAX_ABS_SKEW_DEG),
            skew_y_deg: self.skew_y_deg.clamp(-MAX_ABS_SKEW_DEG, MAX_ABS_SKEW_DEG),
            flip_h: self.flip_h,
            flip_v: self.flip_v,
            pivot,
            resample: self.resample,
            mode: TransformMode::FreeTransform,
            anchor: self.anchor,
            link_scale: false,
            corner_offsets: [[0.0; 2]; 4],
            warp_mesh: None,
        }
    }

    /// Evaluates the cumulative `step`-th (`1..=N`) progressive transform directly from the source
    /// so raster copies never suffer cumulative resampling blur.
    pub fn step_n(&self, step: u32) -> Result<Self, String> {
        let n = f64::from(step);
        let sx = self.scale_x.powi(step as i32);
        let sy = self.scale_y.powi(step as i32);
        let out = Self {
            tx: self.tx * n,
            ty: self.ty * n,
            scale_x: sx,
            scale_y: sy,
            rotation_deg: self.rotation_deg * n,
            skew_x_deg: self.skew_x_deg * n,
            skew_y_deg: self.skew_y_deg * n,
            flip_h: self.flip_h && (step % 2 == 1),
            flip_v: self.flip_v && (step % 2 == 1),
            anchor: self.anchor,
            resample: self.resample,
            with_copy: true,
        };
        out.validate()?;
        Ok(out)
    }
}

/// Computes the tight document-space bounds `[x0, y0, x1, y1]` of a layer (recursing into Groups).
#[must_use]
pub fn compute_layer_bounds(layer: &LayerNode) -> Option<[f64; 4]> {
    match &layer.kind {
        LayerKind::Raster(surf) => compute_surface_bounds(surf),
        LayerKind::Vector(vec_data) => compute_vector_bounds(vec_data),
        LayerKind::Text(text_data) => Some(compute_text_bounds(text_data)),
        LayerKind::Group { children, .. } => {
            let mut acc: Option<[f64; 4]> = None;
            for child in children {
                if let Some(cb) = compute_layer_bounds(child) {
                    acc = Some(match acc {
                        Some([x0, y0, x1, y1]) => [x0.min(cb[0]), y0.min(cb[1]), x1.max(cb[2]), y1.max(cb[3])],
                        None => cb,
                    });
                }
            }
            acc
        }
        _ => None,
    }
}

/// Returns `true` if `layer` or any descendant inside a Group is locked.
#[must_use]
pub fn any_layer_locked(layer: &LayerNode) -> bool {
    if layer.locked {
        return true;
    }
    if let LayerKind::Group { children, .. } = &layer.kind {
        return children.iter().any(any_layer_locked);
    }
    false
}

/// Collects top-most selected layer IDs without double-counting descendants of a selected Group.
#[must_use]
pub fn collect_top_selected_layer_ids(doc: &PainterDocument) -> Vec<u64> {
    let raw: Vec<u64> = {
        let sel = doc.move_layer_ids();
        if sel.is_empty() { doc.active_layer_id.into_iter().collect() } else { sel.to_vec() }
    };
    let selected_set: HashSet<u64> = raw.iter().copied().collect();
    let mut out = Vec::with_capacity(raw.len());
    for id in raw {
        if !has_selected_ancestor(&doc.layers, id, &selected_set, false) && !out.contains(&id) {
            out.push(id);
        }
    }
    out
}

fn has_selected_ancestor(nodes: &[LayerNode], target_id: u64, selected: &HashSet<u64>, ancestor_sel: bool) -> bool {
    for node in nodes {
        if node.id == target_id {
            return ancestor_sel;
        }
        if let LayerKind::Group { children, .. } = &node.kind {
            let next_anc = ancestor_sel || selected.contains(&node.id);
            if has_selected_ancestor(children, target_id, selected, next_anc) {
                return true;
            }
        }
    }
    false
}

/// Computes an unclipped destination clip rect for an affine transform (preserving out-of-canvas pixels).
fn affine_clip_rect(src_bounds: [f64; 4], affine: Affine, fallback: PixelRect) -> PixelRect {
    let corners = [
        [src_bounds[0], src_bounds[1]],
        [src_bounds[2], src_bounds[1]],
        [src_bounds[2], src_bounds[3]],
        [src_bounds[0], src_bounds[3]],
    ];
    let mut min_x = f64::INFINITY;
    let mut min_y = f64::INFINITY;
    let mut max_x = f64::NEG_INFINITY;
    let mut max_y = f64::NEG_INFINITY;
    for pt in corners {
        let [wx, wy] = apply_affine(affine, pt);
        min_x = min_x.min(wx);
        min_y = min_y.min(wy);
        max_x = max_x.max(wx);
        max_y = max_y.max(wy);
    }
    if !min_x.is_finite() || !min_y.is_finite() || !max_x.is_finite() || !max_y.is_finite() {
        return fallback;
    }
    const LIMIT: i32 = 32_768;
    let pad = 32.0;
    PixelRect::new(
        (min_x - pad).floor().clamp(f64::from(-LIMIT), f64::from(LIMIT)) as i32,
        (min_y - pad).floor().clamp(f64::from(-LIMIT), f64::from(LIMIT)) as i32,
        (max_x + pad).ceil().clamp(f64::from(-LIMIT), f64::from(LIMIT)) as i32,
        (max_y + pad).ceil().clamp(f64::from(-LIMIT), f64::from(LIMIT)) as i32,
    )
    .union(&fallback)
}

/// Transforms a linked [`LayerMask`] using the same affine matrix as its owning layer.
#[must_use]
pub fn transform_layer_mask(
    mask: &LayerMask,
    src_bounds: [f64; 4],
    affine: Affine,
    doc_size: PixelSize,
    resample: TransformResample,
) -> LayerMask {
    if mask.tiles.is_empty() {
        return mask.clone();
    }
    let tmp_sel =
        SelectionMask { tiles: mask.tiles.clone(), bounds: mask.content_bounds(), contour: std::sync::OnceLock::new() };
    let next_sel =
        transform_selection_mask_matrix(&tmp_sel, src_bounds, TransformMatrix::Affine(affine), doc_size, resample);
    LayerMask {
        tiles: next_sel.tiles,
        default_value: mask.default_value,
        enabled: mask.enabled,
        inverted: mask.inverted,
        density: mask.density,
        linked: mask.linked,
    }
}

/// Applies an affine [`TransformParams`] in-place to `layer` (and recursively to Group children & linked masks).
///
/// Preserves vector paths losslessly; keeps `live_shape` when the transform is axis-aligned
/// (translation and/or positive scaling without rotation, skew, or flip) and clears `live_shape`
/// otherwise while keeping the full transformed `VectorPath`.
pub fn apply_affine_to_layer_node(
    layer: &mut LayerNode,
    params: &TransformParams,
    src_bounds: [f64; 4],
    doc_size: PixelSize,
    dpi: u16,
    system_fonts_loaded: bool,
) {
    if params.is_identity() {
        return;
    }
    let doc_bounds = PixelRect::from_size(doc_size);
    let affine = params.to_affine();
    let matrix = TransformMatrix::Affine(affine);

    match &mut layer.kind {
        LayerKind::Raster(surf) => {
            if let Some(own_bounds) = compute_surface_bounds(surf) {
                let clip = affine_clip_rect(own_bounds, affine, doc_bounds);
                *surf = transform_surface_matrix(surf, own_bounds, matrix, clip, params.resample);
            }
        }
        LayerKind::Vector(vec_data) => {
            for sub in &mut vec_data.path.subpaths {
                for knot in &mut sub.knots {
                    knot.anchor = apply_affine(affine, knot.anchor);
                    knot.in_ctrl = apply_affine(affine, knot.in_ctrl);
                    knot.out_ctrl = apply_affine(affine, knot.out_ctrl);
                }
            }
            let axis_aligned = params.rotation_deg.abs() < 1e-4
                && params.skew_x_deg.abs() < 1e-4
                && params.skew_y_deg.abs() < 1e-4
                && !params.flip_h
                && !params.flip_v;
            if let Some(live) = vec_data.live_shape.as_mut() {
                if axis_aligned {
                    let p0 = apply_affine(affine, [live.bounds[0], live.bounds[1]]);
                    let p1 = apply_affine(affine, [live.bounds[2], live.bounds[3]]);
                    live.bounds = [p0[0].min(p1[0]), p0[1].min(p1[1]), p0[0].max(p1[0]), p0[1].max(p1[1])];
                    let s_avg = (params.scale_x * params.scale_y).abs().sqrt();
                    live.corner_radius *= s_avg;
                    if let Some(radii) = live.corner_radii.as_mut() {
                        for r in radii.iter_mut() {
                            *r *= s_avg;
                        }
                    }
                } else {
                    vec_data.live_shape = None;
                }
            }
            vec_data.rebuild_cache(doc_bounds);
        }
        LayerKind::Text(text_data) => {
            let own_bounds = compute_text_bounds(text_data);
            *text_data = transform_text_data(text_data, params, own_bounds, doc_bounds, dpi, system_fonts_loaded);
        }
        LayerKind::Group { children, .. } => {
            for child in children.iter_mut() {
                apply_affine_to_layer_node(child, params, src_bounds, doc_size, dpi, system_fonts_loaded);
            }
        }
        _ => {}
    }

    if let Some(mask) = layer.mask.as_mut()
        && mask.linked
    {
        *mask = transform_layer_mask(mask, src_bounds, affine, doc_size, params.resample);
    }
}
