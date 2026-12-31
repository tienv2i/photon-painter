//! Shape, Pen, Vector Path, Type tool & Layer Rasterize command handlers (`L2`, zero GUI).

use photon_painter_engine_core::{CommandInvocation, EngineError, Result, Session};
use photon_painter_engine_ui::{
    ButtonVariant, DialogButton, DialogButtonSlot, DialogChoice, DialogFieldKind, DialogFieldSpec, Rgba8,
};
use serde_json::{Value, json};

use crate::curve_math::{
    CurveMode, compute_bspline_knots, compute_curvature_knots, nearest_on_subpath, snap_angle_from,
};
use crate::doc::{LayerKind, LayerNode, PainterDocumentSlot};
use crate::geom::PixelRect;
use crate::paint_handlers::parse_rgba;
use crate::path_edit_handlers::vector_data_dirty_rect;
use crate::selection::SelectionMask;
use crate::shapes::{
    DEFAULT_FLATTEN_TOL, LiveShapeSpec, ShapeBuildSpec, ShapeKind, ShapeStroke, VectorKnot, VectorLayerData,
    VectorPath, VectorSubpath, build_shape_subpath,
};
use crate::sidebar_ops::{DEFAULT_SNAP_THRESHOLD_PX, snap_point_to_guides};
use crate::stroke_style::{ArrowheadKind, StrokeAlign, StrokeCap, StrokeDash, StrokeJoin};
use crate::text::{TextAlign, TextLayerData};
use crate::tools::{ActivePenSession, PainterState, PenResumeTarget};
use crate::vector::{FillRule, PathOp};

fn invalid(command: &str, msg: impl Into<String>) -> EngineError {
    EngineError::InvalidParams { command: command.to_string(), message: msg.into() }
}

fn num_arg(args: &Value, key: &str) -> Option<f64> {
    args.get(key).and_then(|v| v.as_f64().or_else(|| v.as_str().and_then(|s| s.trim().parse::<f64>().ok())))
}

fn parse_opt_f64_in_range(cmd: &str, args: &Value, key: &str, min: f64, max: f64) -> Result<Option<f64>> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(v) => {
            let n = v.as_f64().ok_or_else(|| invalid(cmd, format!("`{key}` must be a number")))?;
            if !n.is_finite() || n < min || n > max {
                return Err(invalid(cmd, format!("`{key}` must be in {min}..={max}, got {n}")));
            }
            Ok(Some(n))
        }
    }
}

fn parse_opt_u32_in_range(cmd: &str, args: &Value, key: &str, min: u32, max: u32) -> Result<Option<u32>> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(v) => {
            let n = v
                .as_u64()
                .or_else(|| {
                    v.as_f64()
                        .filter(|f| f.is_finite() && f.fract() == 0.0 && *f >= 0.0 && *f <= f64::from(u32::MAX))
                        .map(|f| f as u64)
                })
                .ok_or_else(|| invalid(cmd, format!("`{key}` must be an integer in {min}..={max}")))?;
            if n < u64::from(min) || n > u64::from(max) {
                return Err(invalid(cmd, format!("`{key}` must be in {min}..={max}, got {n}")));
            }
            Ok(Some(n as u32))
        }
    }
}

fn parse_opt_corner_radii(cmd: &str, args: &Value) -> Result<Option<[f64; 4]>> {
    match args.get("corner_radii") {
        None | Some(Value::Null) => Ok(None),
        Some(v) => {
            let arr = v
                .as_array()
                .filter(|a| a.len() == 4)
                .ok_or_else(|| invalid(cmd, "`corner_radii` must be an array of 4 numbers"))?;
            let mut out = [0.0; 4];
            for (i, elem) in arr.iter().enumerate() {
                let n = elem.as_f64().ok_or_else(|| invalid(cmd, "`corner_radii` elements must be numbers"))?;
                if !n.is_finite() || !(0.0..=16_384.0).contains(&n) {
                    return Err(invalid(cmd, format!("`corner_radii[{i}]` must be in 0..=16384, got {n}")));
                }
                out[i] = n;
            }
            Ok(Some(out))
        }
    }
}

fn parse_opt_star_ratio(cmd: &str, args: &Value) -> Result<Option<f64>> {
    let a = parse_opt_f64_in_range(cmd, args, "star_ratio", 0.1, 0.95)?;
    let b = parse_opt_f64_in_range(cmd, args, "star_inner_ratio", 0.1, 0.95)?;
    if let (Some(va), Some(vb)) = (a, b)
        && (va - vb).abs() > 1e-6
    {
        return Err(invalid(cmd, format!("conflicting `star_ratio` ({va}) and `star_inner_ratio` ({vb})")));
    }
    Ok(a.or(b))
}

fn parse_opt_enum<T>(cmd: &str, args: &Value, key: &str, parse: fn(&str) -> Option<T>) -> Result<Option<T>> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(v) => {
            let raw = v.as_str().ok_or_else(|| invalid(cmd, format!("`{key}` must be a string")))?;
            parse(raw).map(Some).ok_or_else(|| invalid(cmd, format!("unknown {key} `{raw}`")))
        }
    }
}

#[derive(Default)]
struct ValidatedShapeArgs {
    kind: Option<ShapeKind>,
    corners_linked: Option<bool>,
    corner_radius: Option<f64>,
    inner_corner_radius: Option<f64>,
    corner_radii: Option<[f64; 4]>,
    corner_individual: [Option<f64>; 4],
    sides: Option<u32>,
    star_ratio: Option<f64>,
    fill_enabled: Option<bool>,
    stroke_enabled: Option<bool>,
    stroke_width: Option<f64>,
    stroke_cap: Option<StrokeCap>,
    stroke_join: Option<StrokeJoin>,
    stroke_align: Option<StrokeAlign>,
    stroke_dash: Option<StrokeDash>,
    arrowhead: Option<ArrowheadKind>,
    path_op: Option<PathOp>,
    add_to_active: Option<bool>,
}

impl ValidatedShapeArgs {
    fn parse(cmd: &str, args: &Value) -> Result<Self> {
        Ok(Self {
            kind: parse_opt_enum(cmd, args, "kind", ShapeKind::from_id)?,
            corners_linked: args.get("corners_linked").and_then(Value::as_bool),
            corner_radius: parse_opt_f64_in_range(cmd, args, "corner_radius", 0.0, 16_384.0)?,
            inner_corner_radius: parse_opt_f64_in_range(cmd, args, "inner_corner_radius", 0.0, 16_384.0)?,
            corner_radii: parse_opt_corner_radii(cmd, args)?,
            corner_individual: [
                parse_opt_f64_in_range(cmd, args, "corner_tl", 0.0, 16_384.0)?,
                parse_opt_f64_in_range(cmd, args, "corner_tr", 0.0, 16_384.0)?,
                parse_opt_f64_in_range(cmd, args, "corner_br", 0.0, 16_384.0)?,
                parse_opt_f64_in_range(cmd, args, "corner_bl", 0.0, 16_384.0)?,
            ],
            sides: parse_opt_u32_in_range(cmd, args, "sides", 3, 64)?,
            star_ratio: parse_opt_star_ratio(cmd, args)?,
            fill_enabled: args.get("fill_enabled").and_then(Value::as_bool),
            stroke_enabled: args.get("stroke_enabled").and_then(Value::as_bool),
            stroke_width: parse_opt_f64_in_range(cmd, args, "stroke_width", 0.0, 100.0)?,
            stroke_cap: parse_opt_enum(cmd, args, "stroke_cap", StrokeCap::from_id)?,
            stroke_join: parse_opt_enum(cmd, args, "stroke_join", StrokeJoin::from_id)?,
            stroke_align: parse_opt_enum(cmd, args, "stroke_align", StrokeAlign::from_id)?,
            stroke_dash: parse_opt_enum(cmd, args, "stroke_dash", StrokeDash::from_id)?,
            arrowhead: parse_opt_enum(cmd, args, "arrowhead", ArrowheadKind::from_id)?,
            path_op: parse_opt_enum(cmd, args, "path_op", PathOp::from_key)?,
            add_to_active: args.get("add_to_active").and_then(Value::as_bool),
        })
    }

    fn apply_to_state(&self, ws: &mut PainterState) {
        if let Some(kind) = self.kind {
            ws.shape_kind = kind;
        }
        if let Some(linked) = self.corners_linked {
            ws.shape_corners_linked = linked;
            if linked {
                let r = ws.shape_corner_radius;
                ws.shape_corner_radii = [r; 4];
            }
        }
        if let Some(r) = self.corner_radius {
            let clamped = r as f32;
            if matches!(ws.shape_kind, ShapeKind::Polygon | ShapeKind::Star | ShapeKind::Triangle) {
                ws.shape_polygon_corner_radius = clamped;
            } else {
                ws.shape_corner_radius = clamped;
                ws.shape_corner_radii = [clamped; 4];
            }
        }
        if let Some(ir) = self.inner_corner_radius {
            ws.shape_star_inner_corner_radius = ir as f32;
        }
        if let Some(arr) = self.corner_radii {
            ws.shape_corner_radii = arr.map(|x| x as f32);
            ws.shape_corner_radius = ws.shape_corner_radii[0];
            ws.shape_corners_linked = false;
        }
        for (i, val) in self.corner_individual.into_iter().enumerate() {
            if let Some(v) = val {
                ws.shape_corner_radii[i] = v as f32;
                ws.shape_corners_linked = false;
            }
        }
        if let Some(s) = self.sides {
            ws.shape_sides = s;
        }
        if let Some(sr) = self.star_ratio {
            ws.shape_star_inner_ratio = sr as f32;
        }
        if let Some(fe) = self.fill_enabled {
            ws.shape_fill_enabled = fe;
        }
        if let Some(se) = self.stroke_enabled {
            ws.shape_stroke_enabled = se;
        }
        if let Some(sw) = self.stroke_width {
            ws.shape_stroke_width = sw as f32;
            if self.stroke_enabled.is_none() {
                ws.shape_stroke_enabled = sw > 0.0;
            }
        }
        if let Some(cap) = self.stroke_cap {
            ws.shape_stroke_cap = cap;
        }
        if let Some(join) = self.stroke_join {
            ws.shape_stroke_join = join;
        }
        if let Some(align) = self.stroke_align {
            ws.shape_stroke_align = align;
        }
        if let Some(dash) = self.stroke_dash {
            ws.shape_stroke_dash = dash;
        }
        if let Some(arrow) = self.arrowhead {
            ws.shape_arrowhead = arrow;
        }
        if let Some(op) = self.path_op {
            ws.shape_path_op = op;
        }
        if let Some(add) = self.add_to_active {
            ws.shape_add_to_active = add;
        }
    }
}

pub fn handle_shape_set(session: &mut Session, args: &Value) -> Result<Value> {
    let parsed = ValidatedShapeArgs::parse("painter.shape.set", args)?;
    let ws = session.slot_mut::<PainterState>()?;
    parsed.apply_to_state(ws);
    let ws = session.slot::<PainterState>()?;
    let effective_corner_radius = match ws.shape_kind {
        ShapeKind::Polygon | ShapeKind::Star | ShapeKind::Triangle => ws.shape_polygon_corner_radius,
        _ => ws.shape_corner_radius,
    };
    Ok(json!({
        "kind": ws.shape_kind.id(),
        "corner_radius": effective_corner_radius,
        "inner_corner_radius": ws.shape_star_inner_corner_radius,
        "corner_radii": ws.shape_corner_radii,
        "corners_linked": ws.shape_corners_linked,
        "sides": ws.shape_sides,
        "star_ratio": ws.shape_star_inner_ratio,
        "star_inner_ratio": ws.shape_star_inner_ratio,
        "fill_enabled": ws.shape_fill_enabled,
        "stroke_enabled": ws.shape_stroke_enabled,
        "stroke_width": ws.shape_stroke_width,
        "stroke_cap": ws.shape_stroke_cap.id(),
        "stroke_join": ws.shape_stroke_join.id(),
        "stroke_align": ws.shape_stroke_align.id(),
        "stroke_dash": ws.shape_stroke_dash.id(),
        "arrowhead": ws.shape_arrowhead.id(),
        "path_op": ws.shape_path_op.key(),
        "add_to_active": ws.shape_add_to_active,
    }))
}

fn apply_live_shape_geom_args(
    live: &mut LiveShapeSpec,
    parsed: &ValidatedShapeArgs,
    ws_radii: [f64; 4],
    ws_linked: bool,
    new_kind: Option<ShapeKind>,
) -> bool {
    let mut geom_changed = false;
    if let Some(kind) = new_kind
        && parsed.kind.is_some()
        && kind != live.kind
        && kind != ShapeKind::Grid
    {
        live.kind = kind;
        geom_changed = true;
    }
    if let Some(c) = parsed.corner_radius {
        live.corner_radius = c;
        if matches!(live.kind, ShapeKind::Rectangle | ShapeKind::RoundedRect) {
            live.corner_radii = Some([c; 4]);
        } else if live.kind == ShapeKind::Star {
            if let Some(vr) = live.vertex_radii.as_mut() {
                for (i, slot) in vr.iter_mut().enumerate() {
                    if i % 2 == 0 {
                        *slot = c;
                    }
                }
            }
        } else {
            live.vertex_radii = None;
        }
        geom_changed = true;
    }
    if let Some(ir) = parsed.inner_corner_radius {
        live.inner_corner_radius = ir;
        if let Some(vr) = live.vertex_radii.as_mut() {
            for (i, slot) in vr.iter_mut().enumerate() {
                if i % 2 == 1 {
                    *slot = ir;
                }
            }
        }
        geom_changed = true;
    }
    if matches!(live.kind, ShapeKind::Rectangle | ShapeKind::RoundedRect)
        && (parsed.corner_radii.is_some()
            || parsed.corner_individual.iter().any(Option::is_some)
            || parsed.corners_linked.is_some())
    {
        live.corner_radii = if ws_linked { Some([live.corner_radius; 4]) } else { Some(ws_radii) };
        geom_changed = true;
    }
    if let Some(s) = parsed.sides {
        live.sides = s;
        live.vertex_radii = None;
        geom_changed = true;
    }
    if let Some(sr) = parsed.star_ratio {
        live.star_inner_ratio = sr;
        geom_changed = true;
    }
    geom_changed
}

#[allow(clippy::too_many_arguments)]
fn apply_shape_style_to_vector_data(
    data: &mut VectorLayerData,
    parsed: &ValidatedShapeArgs,
    fg_color: photon_painter_engine_ui::Rgba8,
    bg_color: photon_painter_engine_ui::Rgba8,
    ws_stroke: ShapeStroke,
    ws_radii: [f64; 4],
    ws_linked: bool,
    new_kind: Option<ShapeKind>,
) -> bool {
    let mut touched = false;
    if let Some(ref mut live) = data.live_shape
        && apply_live_shape_geom_args(live, parsed, ws_radii, ws_linked, new_kind)
    {
        let regenerated = live.to_subpath();
        if data.path.subpaths.is_empty() {
            data.path.subpaths.push(regenerated);
        } else {
            data.path.subpaths[0] = regenerated;
        }
        touched = true;
    }
    if let Some(fe) = parsed.fill_enabled {
        data.fill_color = if fe { Some(data.fill_color.unwrap_or(fg_color)) } else { None };
        touched = true;
    }
    if parsed.stroke_enabled.is_some()
        || parsed.stroke_width.is_some()
        || parsed.stroke_cap.is_some()
        || parsed.stroke_join.is_some()
        || parsed.stroke_align.is_some()
        || parsed.stroke_dash.is_some()
        || parsed.arrowhead.is_some()
    {
        let mut st = data.stroke.unwrap_or(ShapeStroke { color: bg_color, ..ws_stroke });
        if let Some(se) = parsed.stroke_enabled {
            st.enabled = se;
        }
        if let Some(sw) = parsed.stroke_width {
            st.width = sw as f32;
            if parsed.stroke_enabled.is_none() {
                st.enabled = sw > 0.0;
            }
        }
        if let Some(raw) = parsed.stroke_cap {
            st.cap = raw;
        }
        if let Some(raw) = parsed.stroke_join {
            st.join = raw;
        }
        if let Some(raw) = parsed.stroke_align {
            st.align = raw;
        }
        if let Some(raw) = parsed.stroke_dash {
            st.dash = raw;
        }
        if let Some(raw) = parsed.arrowhead {
            st.arrowhead = raw;
        }
        data.stroke = Some(st);
        touched = true;
    }
    touched
}

/// Live-updates the active vector layer's parametric `LiveShapeSpec` and/or stroke & fill styling (undoable).
pub fn handle_shape_update_live(session: &mut Session, args: &Value) -> Result<Value> {
    let parsed = ValidatedShapeArgs::parse("painter.shape.updateLive", args)?;
    {
        let slot = session.slot::<PainterDocumentSlot>()?;
        let doc = slot.active_doc().ok_or_else(|| EngineError::Failed("no active document".to_string()))?;
        if doc.selected_vector_layer_ids().is_empty() {
            if let Some(layer) = doc.active_layer() {
                if layer.locked {
                    return Err(EngineError::Failed(format!("layer `{}` is locked", layer.name)));
                }
                return Err(EngineError::Failed("active layer is not a Vector layer".to_string()));
            }
            return Err(EngineError::Failed("no active layer".to_string()));
        }
    }
    {
        let ws = session.slot_mut::<PainterState>()?;
        parsed.apply_to_state(ws);
    }
    let (fg_color, bg_color, ws_stroke, ws_radii, ws_linked) = {
        let ws = session.slot::<PainterState>()?;
        (
            ws.fg_color,
            ws.bg_color,
            ShapeStroke {
                enabled: ws.shape_stroke_enabled,
                width: ws.shape_stroke_width.max(1.0),
                color: ws.bg_color,
                cap: ws.shape_stroke_cap,
                join: ws.shape_stroke_join,
                align: ws.shape_stroke_align,
                dash: ws.shape_stroke_dash,
                arrowhead: ws.shape_arrowhead,
            },
            ws.shape_corner_radii.map(f64::from),
            ws.shape_corners_linked,
        )
    };
    let (doc_id, rev, dirty, updated_ids, has_live) = {
        let slot = session.slot_mut::<PainterDocumentSlot>()?;
        let doc = slot.active_doc_mut().ok_or_else(|| EngineError::Failed("no active document".to_string()))?;
        let doc_size = doc.size;
        let bounds = PixelRect::from_size(doc_size);
        let target_ids = doc.selected_vector_layer_ids();
        let mut dirty: Option<PixelRect> = None;
        let mut updated_ids: Vec<u64> = Vec::with_capacity(target_ids.len());
        let mut has_live = false;
        for lid in target_ids {
            if let Some(layer) = doc.layer_mut(lid)
                && !layer.locked
                && let LayerKind::Vector(ref mut data) = layer.kind
            {
                let old_dirty = vector_data_dirty_rect(data, doc_size);
                let _ = apply_shape_style_to_vector_data(
                    data, &parsed, fg_color, bg_color, ws_stroke, ws_radii, ws_linked, None,
                );
                data.rebuild_cache(bounds);
                let new_dirty = vector_data_dirty_rect(data, doc_size);
                let layer_dirty = match (old_dirty, new_dirty) {
                    (Some(a), Some(b)) => Some(a.union(&b)),
                    (a, b) => a.or(b),
                };
                has_live |= data.live_shape.is_some();
                let layer_dirty = if doc.rebuild_ancestor_blends(lid) { Some(bounds) } else { layer_dirty };
                dirty = match (dirty, layer_dirty) {
                    (Some(a), Some(b)) => Some(a.union(&b)),
                    (a, b) => a.or(b),
                };
                updated_ids.push(lid);
            }
        }
        doc.touch();
        (doc.id, doc.revision, dirty, updated_ids, has_live)
    };
    session.slot_mut::<PainterState>()?.record_dirty(doc_id, rev, dirty);
    Ok(json!({
        "layer_id": updated_ids.first().copied(),
        "layer_ids": updated_ids,
        "live_shape": has_live,
    }))
}

/// Converts a live parametric shape layer into a free editable Bézier path (undoable).
pub fn handle_shape_convert_to_path(session: &mut Session, _args: &Value) -> Result<Value> {
    let (layer_id, converted) = {
        let slot = session.slot_mut::<PainterDocumentSlot>()?;
        let doc = slot.active_doc_mut().ok_or_else(|| EngineError::Failed("no active document".to_string()))?;
        let lid = doc.active_layer_id.ok_or_else(|| EngineError::Failed("no active layer".to_string()))?;
        let layer = doc.layer_mut(lid).ok_or_else(|| EngineError::Failed("active layer not found".to_string()))?;
        if layer.locked {
            return Err(EngineError::Failed(format!("layer `{}` is locked", layer.name)));
        }
        let LayerKind::Vector(ref mut data) = layer.kind else {
            return Err(EngineError::Failed("active layer is not a Vector layer".to_string()));
        };
        let was_live = data.live_shape.take().is_some();
        if was_live {
            doc.touch();
        }
        (lid, was_live)
    };
    Ok(json!({ "layer_id": layer_id, "converted": converted }))
}

/// Swaps Fill and Stroke colors/enabled state on tool defaults and on the active Vector layer if unlocked.
pub fn handle_shape_swap_fill_stroke(session: &mut Session, _args: &Value) -> Result<Value> {
    let (fill_enabled, stroke_enabled, ws_stroke) = {
        let ws = session.slot_mut::<PainterState>()?;
        std::mem::swap(&mut ws.fg_color, &mut ws.bg_color);
        std::mem::swap(&mut ws.shape_fill_enabled, &mut ws.shape_stroke_enabled);
        let st = ShapeStroke {
            enabled: ws.shape_stroke_enabled,
            width: ws.shape_stroke_width.max(1.0),
            color: ws.bg_color,
            cap: ws.shape_stroke_cap,
            join: ws.shape_stroke_join,
            align: ws.shape_stroke_align,
            dash: ws.shape_stroke_dash,
            arrowhead: ws.shape_arrowhead,
        };
        (ws.shape_fill_enabled, ws.shape_stroke_enabled, st)
    };
    let updated = {
        let slot = session.slot_mut::<PainterDocumentSlot>()?;
        if let Some(doc) = slot.active_doc_mut() {
            let doc_size = doc.size;
            let bounds = PixelRect::from_size(doc_size);
            let target_ids = doc.selected_vector_layer_ids();
            let mut dirty: Option<PixelRect> = None;
            let mut updated_ids: Vec<u64> = Vec::new();
            for lid in target_ids {
                if let Some(layer) = doc.layer_mut(lid)
                    && !layer.locked
                    && let LayerKind::Vector(ref mut data) = layer.kind
                {
                    let old_dirty = vector_data_dirty_rect(data, doc_size);
                    let old_fill = data.fill_color;
                    let old_stroke = data.stroke;
                    let new_fill = old_stroke.filter(|s| s.enabled).map(|s| s.color);
                    let mut new_stroke = old_stroke.unwrap_or(ws_stroke);
                    if let Some(fc) = old_fill {
                        new_stroke.enabled = true;
                        new_stroke.color = fc;
                        if new_stroke.width <= 0.0 {
                            new_stroke.width = ws_stroke.width.max(2.0);
                        }
                    } else {
                        new_stroke.enabled = false;
                    }
                    data.fill_color = new_fill;
                    data.stroke = Some(new_stroke);
                    data.rebuild_cache(bounds);
                    let new_dirty = vector_data_dirty_rect(data, doc_size);
                    let layer_dirty = match (old_dirty, new_dirty) {
                        (Some(a), Some(b)) => Some(a.union(&b)),
                        (a, b) => a.or(b),
                    };
                    let layer_dirty = if doc.rebuild_ancestor_blends(lid) { Some(bounds) } else { layer_dirty };
                    dirty = match (dirty, layer_dirty) {
                        (Some(a), Some(b)) => Some(a.union(&b)),
                        (a, b) => a.or(b),
                    };
                    updated_ids.push(lid);
                }
            }
            if !updated_ids.is_empty() {
                doc.touch();
                Some((doc.id, doc.revision, dirty, updated_ids))
            } else {
                None
            }
        } else {
            None
        }
    };
    let (updated_layer, layer_ids) = if let Some((doc_id, rev, dirty, ids)) = updated {
        session.slot_mut::<PainterState>()?.record_dirty(doc_id, rev, dirty);
        (true, ids)
    } else {
        (false, Vec::new())
    };
    Ok(json!({
        "fill_enabled": fill_enabled,
        "stroke_enabled": stroke_enabled,
        "updated_layer": updated_layer,
        "layer_ids": layer_ids,
    }))
}

pub fn handle_shape_create(session: &mut Session, args: &Value) -> Result<Value> {
    let mut x0 =
        args.get("x0").and_then(Value::as_f64).ok_or_else(|| invalid("painter.shape.create", "missing `x0`"))?;
    let mut y0 =
        args.get("y0").and_then(Value::as_f64).ok_or_else(|| invalid("painter.shape.create", "missing `y0`"))?;
    let mut x1 =
        args.get("x1").and_then(Value::as_f64).ok_or_else(|| invalid("painter.shape.create", "missing `x1`"))?;
    let mut y1 =
        args.get("y1").and_then(Value::as_f64).ok_or_else(|| invalid("painter.shape.create", "missing `y1`"))?;
    if !x0.is_finite() || !y0.is_finite() || !x1.is_finite() || !y1.is_finite() {
        return Err(invalid("painter.shape.create", "`x0`, `y0`, `x1`, `y1` must be finite numbers"));
    }

    let parsed = ValidatedShapeArgs::parse("painter.shape.create", args)?;
    let parsed_grid_style =
        parse_opt_enum("painter.shape.create", args, "grid_style", crate::tools::GridDrawStyle::from_id)?;
    let parsed_cols = parse_opt_u32_in_range("painter.shape.create", args, "cols", 1, 128)?;
    let parsed_rows = parse_opt_u32_in_range("painter.shape.create", args, "rows", 1, 128)?;

    let (
        kind,
        corner_radius,
        inner_corner_radius,
        corner_radii,
        sides,
        op,
        fill_color,
        stroke,
        add_to_active,
        grid_cols,
        grid_rows,
        grid_style,
        star_ratio,
    ) = {
        let ws = session.slot::<PainterState>()?;
        if ws.snap_enabled
            && ws.show_guides
            && let Ok(slot) = session.slot::<PainterDocumentSlot>()
            && let Some(doc) = slot.active_doc()
            && !doc.guides.is_empty()
        {
            (x0, y0) = snap_point_to_guides(x0, y0, &doc.guides, DEFAULT_SNAP_THRESHOLD_PX);
            (x1, y1) = snap_point_to_guides(x1, y1, &doc.guides, DEFAULT_SNAP_THRESHOLD_PX);
        }
        let kind = parsed.kind.unwrap_or(ws.shape_kind);
        let corner_radius = parsed.corner_radius.unwrap_or_else(|| match kind {
            ShapeKind::RoundedRect => f64::from(ws.shape_corner_radius),
            ShapeKind::Polygon | ShapeKind::Star | ShapeKind::Triangle => f64::from(ws.shape_polygon_corner_radius),
            _ => 0.0,
        });
        let inner_corner_radius = parsed.inner_corner_radius.unwrap_or_else(|| {
            if kind == ShapeKind::Star { f64::from(ws.shape_star_inner_corner_radius) } else { 0.0 }
        });
        let corner_radii = if let Some(arr) = parsed.corner_radii {
            Some(arr)
        } else if !ws.shape_corners_linked && matches!(kind, ShapeKind::Rectangle | ShapeKind::RoundedRect) {
            Some(ws.shape_corner_radii.map(f64::from))
        } else if kind == ShapeKind::RoundedRect || (kind == ShapeKind::Rectangle && corner_radius > 0.0) {
            Some([corner_radius; 4])
        } else {
            None
        };
        let sides = parsed.sides.unwrap_or(ws.shape_sides);
        let op = parsed.path_op.unwrap_or(ws.shape_path_op);
        let grid_style = parsed_grid_style.unwrap_or(ws.grid_style);
        let grid_cols = parsed_cols.map_or(ws.grid_cols, |v| v as u16);
        let grid_rows = parsed_rows.map_or(ws.grid_rows, |v| v as u16);
        let fill_color = if parsed.fill_enabled.unwrap_or(ws.shape_fill_enabled)
            && kind != ShapeKind::Line
            && !(kind == ShapeKind::Grid && grid_style == crate::tools::GridDrawStyle::Lines)
        {
            Some(args.get("fill_color").and_then(parse_rgba).unwrap_or(ws.fg_color))
        } else {
            None
        };
        let stroke_width = parsed.stroke_width.unwrap_or(f64::from(ws.shape_stroke_width));
        let explicit_stroke_hint =
            parsed.stroke_width.is_some_and(|w| w > 0.0) || (args.get("stroke_color").is_some() && stroke_width > 0.0);
        let stroke_enabled = kind == ShapeKind::Line
            || (kind == ShapeKind::Grid && grid_style == crate::tools::GridDrawStyle::Lines)
            || parsed.stroke_enabled.unwrap_or(ws.shape_stroke_enabled || explicit_stroke_hint);
        let stroke = stroke_enabled.then(|| ShapeStroke {
            enabled: true,
            width: stroke_width.max(1.0) as f32,
            color: args.get("stroke_color").and_then(parse_rgba).unwrap_or(ws.bg_color),
            cap: parsed.stroke_cap.unwrap_or(ws.shape_stroke_cap),
            join: parsed.stroke_join.unwrap_or(ws.shape_stroke_join),
            align: parsed.stroke_align.unwrap_or(ws.shape_stroke_align),
            dash: parsed.stroke_dash.unwrap_or(ws.shape_stroke_dash),
            arrowhead: if kind == ShapeKind::Line {
                parsed.arrowhead.unwrap_or(ws.shape_arrowhead)
            } else {
                ArrowheadKind::None
            },
        });
        let add_to_active = parsed.add_to_active.unwrap_or(ws.shape_add_to_active);
        let star_ratio = parsed.star_ratio.unwrap_or_else(|| f64::from(ws.shape_star_inner_ratio));
        (
            kind,
            corner_radius,
            inner_corner_radius,
            corner_radii,
            sides,
            op,
            fill_color,
            stroke,
            add_to_active,
            grid_cols,
            grid_rows,
            grid_style,
            star_ratio,
        )
    };
    if kind == ShapeKind::Grid {
        return create_vector_grid_layer(
            session,
            [x0, y0, x1, y1],
            grid_cols,
            grid_rows,
            grid_style == crate::tools::GridDrawStyle::Cells,
            op,
            fill_color,
            stroke,
            add_to_active,
        );
    }

    let live_spec = LiveShapeSpec {
        kind,
        bounds: [x0, y0, x1, y1],
        corner_radius,
        inner_corner_radius,
        corner_radii,
        vertex_radii: None,
        sides,
        star_inner_ratio: star_ratio,
        op,
    };
    let sub = build_shape_subpath(ShapeBuildSpec {
        kind,
        x0,
        y0,
        x1,
        y1,
        corner_radius,
        inner_corner_radius,
        corner_radii,
        vertex_radii: None,
        sides,
        star_ratio,
        op,
    });
    let label = format!("{} Shape", kind.label());
    let (layer_id, subpath_count) =
        upsert_vector_subpath(session, sub, fill_color, stroke, Some(live_spec), &label, add_to_active)?;
    Ok(json!({
        "layer_id": layer_id,
        "kind": kind.id(),
        "op": op.key(),
        "subpaths": subpath_count,
        "live_shape": !add_to_active,
        "floated": false,
    }))
}

#[allow(clippy::too_many_arguments)]
fn create_vector_grid_layer(
    session: &mut Session,
    rect: [f64; 4],
    cols: u16,
    rows: u16,
    cells_mode: bool,
    op: PathOp,
    fill_color: Option<photon_painter_engine_ui::Rgba8>,
    stroke: Option<ShapeStroke>,
    add_to_active: bool,
) -> Result<Value> {
    let subs = crate::shapes::build_grid_subpaths(rect[0], rect[1], rect[2], rect[3], cols, rows, cells_mode, op);
    let sub_count = subs.len();
    let label = format!("Grid {cols}×{rows}");
    let (doc_id, rev, layer_id, total_subs) = {
        let slot = session.slot_mut::<PainterDocumentSlot>()?;
        let doc = slot.active_doc_mut().ok_or_else(|| EngineError::Failed("no active document".to_string()))?;
        let bounds = PixelRect::from_size(doc.size);
        if add_to_active
            && let Some(active_id) = doc.active_layer_id
            && let Some(layer) = doc.layer_mut(active_id)
            && !layer.locked
            && let LayerKind::Vector(vec_data) = &mut layer.kind
        {
            vec_data.live_shape = None;
            vec_data.path.subpaths.extend(subs);
            vec_data.rebuild_cache(bounds);
            let total = vec_data.path.subpaths.len();
            doc.touch();
            (doc.id, doc.revision, active_id, total)
        } else {
            let target = doc.vector_insert_target().map_err(EngineError::Failed)?;
            let id = doc.alloc_layer_id();
            let path = VectorPath { subpaths: subs, fill_rule: FillRule::NonZero, inverted: false };
            let data = VectorLayerData::new(path, fill_color, stroke, bounds);
            let node = LayerNode::new(id, label, LayerKind::Vector(data));
            let child_id = doc.insert_vector_object(target, node).map_err(EngineError::Failed)?;
            doc.touch();
            (doc.id, doc.revision, child_id, sub_count)
        }
    };
    session.slot_mut::<PainterState>()?.record_dirty(doc_id, rev, None);
    Ok(json!({
        "layer_id": layer_id,
        "kind": "grid",
        "cols": cols,
        "rows": rows,
        "subpaths": total_subs,
        "live_shape": false,
        "floated": false,
    }))
}

/// Creates a Vector Grid layer over explicit bounds or the active selection / full canvas.
pub fn handle_shape_create_grid(session: &mut Session, args: &Value) -> Result<Value> {
    let (def_x0, def_y0, def_x1, def_y1) = {
        let slot = session.slot::<PainterDocumentSlot>()?;
        let doc = slot.active_doc().ok_or_else(|| EngineError::Failed("no active document".to_string()))?;
        if let Some(b) = doc.selection.as_ref().and_then(crate::selection::SelectionMask::bounds) {
            (f64::from(b.x0), f64::from(b.y0), f64::from(b.x1), f64::from(b.y1))
        } else {
            (0.0, 0.0, f64::from(doc.size.width), f64::from(doc.size.height))
        }
    };
    let mut forwarded = args.clone();
    if let Some(obj) = forwarded.as_object_mut() {
        obj.entry("x0".to_string()).or_insert_with(|| json!(def_x0));
        obj.entry("y0".to_string()).or_insert_with(|| json!(def_y0));
        obj.entry("x1".to_string()).or_insert_with(|| json!(def_x1));
        obj.entry("y1".to_string()).or_insert_with(|| json!(def_y1));
        obj.insert("kind".to_string(), json!("grid"));
    }
    handle_shape_create(session, &forwarded)
}

fn subpath_dirty_rect(sub: &VectorSubpath, stroke: Option<ShapeStroke>, bounds: PixelRect) -> Option<PixelRect> {
    let mut min_x = f64::INFINITY;
    let mut min_y = f64::INFINITY;
    let mut max_x = f64::NEG_INFINITY;
    let mut max_y = f64::NEG_INFINITY;
    for knot in &sub.knots {
        for pt in [knot.anchor, knot.in_ctrl, knot.out_ctrl] {
            min_x = min_x.min(pt[0]);
            min_y = min_y.min(pt[1]);
            max_x = max_x.max(pt[0]);
            max_y = max_y.max(pt[1]);
        }
    }
    if !min_x.is_finite() {
        return None;
    }
    let pad = match stroke {
        Some(s) if s.enabled => s.width.max(0.0).ceil() as i32 + 4,
        _ => 4,
    };
    let rect = PixelRect::new(
        (min_x.floor() as i32).saturating_sub(pad),
        (min_y.floor() as i32).saturating_sub(pad),
        (max_x.ceil() as i32).saturating_add(pad),
        (max_y.ceil() as i32).saturating_add(pad),
    )
    .intersect(&bounds);
    (!rect.is_empty()).then_some(rect)
}

#[allow(clippy::too_many_arguments)]
fn upsert_vector_subpath(
    session: &mut Session,
    sub: VectorSubpath,
    fill_color: Option<photon_painter_engine_ui::Rgba8>,
    stroke: Option<ShapeStroke>,
    live_shape: Option<LiveShapeSpec>,
    layer_name: &str,
    add_to_active: bool,
) -> Result<(u64, usize)> {
    let (doc_id, rev, dirty, layer_id, count) = {
        let slot = session.slot_mut::<PainterDocumentSlot>()?;
        let doc = slot.active_doc_mut().ok_or_else(|| EngineError::Failed("no active document".to_string()))?;
        let bounds = PixelRect::from_size(doc.size);
        if add_to_active
            && let Some(active_id) = doc.active_layer_id
            && let Some(layer) = doc.layer_mut(active_id)
            && !layer.locked
            && let LayerKind::Vector(ref mut vec_data) = layer.kind
        {
            vec_data.live_shape = None;
            let dirty = subpath_dirty_rect(&sub, vec_data.stroke, bounds);
            vec_data.path.subpaths.push(sub);
            vec_data.rebuild_cache(bounds);
            let count = vec_data.path.subpaths.len();
            doc.touch();
            (doc.id, doc.revision, dirty, active_id, count)
        } else {
            let dirty = subpath_dirty_rect(&sub, stroke, bounds);
            let target = doc.vector_insert_target().map_err(EngineError::Failed)?;
            let id = doc.alloc_layer_id();
            let path = VectorPath { subpaths: vec![sub], fill_rule: FillRule::NonZero, inverted: false };
            let data = VectorLayerData::new_live(path, fill_color, stroke, live_shape, bounds);
            let node = LayerNode::new(id, format!("{layer_name} {id}"), LayerKind::Vector(data));
            let child_id = doc.insert_vector_object(target, node).map_err(EngineError::Failed)?;
            doc.touch();
            (doc.id, doc.revision, dirty, child_id, 1)
        }
    };
    session.slot_mut::<PainterState>()?.record_dirty(doc_id, rev, dirty);
    Ok((layer_id, count))
}

fn parse_point2(val: &Value) -> Option<[f64; 2]> {
    let arr = val.as_array()?;
    Some([arr.first()?.as_f64()?, arr.get(1)?.as_f64()?])
}

fn knot_from_args(x: f64, y: f64, args: &Value) -> VectorKnot {
    let in_ctrl = args.get("in_ctrl").and_then(parse_point2).unwrap_or([x, y]);
    let out_ctrl = args.get("out_ctrl").and_then(parse_point2).unwrap_or([x, y]);
    let smooth = args.get("smooth").and_then(Value::as_bool).unwrap_or(false);
    VectorKnot { anchor: [x, y], in_ctrl, out_ctrl, smooth, symmetric: false, width_scale: 1.0 }
}

pub fn handle_pen_begin(session: &mut Session, args: &Value) -> Result<Value> {
    let doc_id = {
        let slot = session.slot::<PainterDocumentSlot>()?;
        slot.active_doc().ok_or_else(|| EngineError::Failed("no active document".to_string()))?.id
    };
    let mut knots = Vec::new();
    if let (Some(x), Some(y)) = (args.get("x").and_then(Value::as_f64), args.get("y").and_then(Value::as_f64)) {
        knots.push(knot_from_args(x, y, args));
    }
    let count = knots.len();
    session.slot_mut::<PainterState>()?.active_pen = Some(ActivePenSession { doc_id, knots, resume: None });
    Ok(json!({ "points": count }))
}

pub fn handle_pen_add_point(session: &mut Session, args: &Value) -> Result<Value> {
    let mut x = args.get("x").and_then(Value::as_f64).ok_or_else(|| invalid("painter.pen.addPoint", "missing `x`"))?;
    let mut y = args.get("y").and_then(Value::as_f64).ok_or_else(|| invalid("painter.pen.addPoint", "missing `y`"))?;
    let snap_deg = args.get("snap_deg").and_then(Value::as_f64).filter(|v| *v > 0.0);
    let (doc_id, guides) = {
        let slot = session.slot::<PainterDocumentSlot>()?;
        let doc = slot.active_doc().ok_or_else(|| EngineError::Failed("no active document".to_string()))?;
        (doc.id, doc.guides.clone())
    };
    let ws = session.slot_mut::<PainterState>()?;
    if ws.snap_enabled && ws.show_guides && !guides.is_empty() {
        (x, y) = snap_point_to_guides(x, y, &guides, DEFAULT_SNAP_THRESHOLD_PX);
    }
    let pen = ws.active_pen.get_or_insert_with(|| ActivePenSession { doc_id, knots: Vec::new(), resume: None });
    if pen.doc_id != doc_id {
        *pen = ActivePenSession { doc_id, knots: Vec::new(), resume: None };
    }
    if let (Some(step), Some(prev)) = (snap_deg, pen.knots.last()) {
        [x, y] = snap_angle_from(prev.anchor, [x, y], step);
    }
    let knot = knot_from_args(x, y, args);
    pen.knots.push(knot);
    Ok(json!({ "points": pen.knots.len() }))
}

pub fn handle_pen_drag_handle(session: &mut Session, args: &Value) -> Result<Value> {
    let mut x =
        args.get("x").and_then(Value::as_f64).ok_or_else(|| invalid("painter.pen.dragHandle", "missing `x`"))?;
    let mut y =
        args.get("y").and_then(Value::as_f64).ok_or_else(|| invalid("painter.pen.dragHandle", "missing `y`"))?;
    let break_smooth = args.get("break_smooth").and_then(Value::as_bool).unwrap_or(false);
    let collapse = args.get("collapse").and_then(Value::as_bool).unwrap_or(false);
    let move_anchor = args.get("move_anchor").and_then(Value::as_bool).unwrap_or(false);
    let snap_deg = args.get("snap_deg").and_then(Value::as_f64).filter(|v| *v > 0.0);
    let doc_id = {
        let slot = session.slot::<PainterDocumentSlot>()?;
        slot.active_doc().ok_or_else(|| EngineError::Failed("no active document".to_string()))?.id
    };
    let ws = session.slot_mut::<PainterState>()?;
    let pen = ws
        .active_pen
        .as_mut()
        .filter(|p| p.doc_id == doc_id && !p.knots.is_empty())
        .ok_or_else(|| EngineError::Failed("no active pen path".to_string()))?;
    let last = pen.knots.last_mut().ok_or_else(|| EngineError::Failed("no active pen path".to_string()))?;
    if collapse {
        last.in_ctrl = last.anchor;
        last.out_ctrl = last.anchor;
        last.smooth = false;
    } else if move_anchor {
        let dx = x - last.anchor[0];
        let dy = y - last.anchor[1];
        last.translate(dx, dy);
    } else {
        if let Some(step) = snap_deg {
            [x, y] = snap_angle_from(last.anchor, [x, y], step);
        }
        last.out_ctrl = [x, y];
        if break_smooth {
            last.smooth = false;
        } else {
            last.in_ctrl = [2.0 * last.anchor[0] - x, 2.0 * last.anchor[1] - y];
            last.smooth = true;
        }
    }
    let anchor = last.anchor;
    let in_ctrl = last.in_ctrl;
    let out_ctrl = last.out_ctrl;
    let smooth = last.smooth;
    let count = pen.knots.len();
    Ok(json!({
        "points": count,
        "anchor": anchor,
        "in_ctrl": in_ctrl,
        "out_ctrl": out_ctrl,
        "smooth": smooth,
    }))
}

pub fn handle_pen_pop_point(session: &mut Session, _args: &Value) -> Result<Value> {
    let doc_id = {
        let slot = session.slot::<PainterDocumentSlot>()?;
        slot.active_doc().ok_or_else(|| EngineError::Failed("no active document".to_string()))?.id
    };
    let ws = session.slot_mut::<PainterState>()?;
    let Some(pen) = ws.active_pen.as_mut().filter(|p| p.doc_id == doc_id) else {
        return Ok(json!({ "points": 0, "removed": false }));
    };
    let removed = pen.knots.pop().is_some();
    let remaining = pen.knots.len();
    if remaining == 0 {
        ws.active_pen = None;
    }
    Ok(json!({ "points": remaining, "removed": removed }))
}

pub fn handle_pen_set_options(session: &mut Session, args: &Value) -> Result<Value> {
    let next_mode = match args.get("curve_mode") {
        Some(v) => {
            let raw = v.as_str().ok_or_else(|| invalid("painter.pen.setOptions", "`curve_mode` must be a string"))?;
            Some(
                CurveMode::from_id(raw)
                    .ok_or_else(|| invalid("painter.pen.setOptions", format!("unknown curve_mode `{raw}`")))?,
            )
        }
        None => None,
    };
    let ws = session.slot_mut::<PainterState>()?;
    if let Some(rubber) = args.get("rubber_band").and_then(Value::as_bool) {
        ws.pen_rubber_band = rubber;
    }
    if let Some(mode) = next_mode {
        ws.curvature_mode = mode;
    }
    Ok(json!({ "rubber_band": ws.pen_rubber_band, "curve_mode": ws.curvature_mode.id() }))
}

pub fn handle_pen_set_curve_mode(session: &mut Session, args: &Value) -> Result<Value> {
    let raw = args
        .get("mode")
        .and_then(Value::as_str)
        .ok_or_else(|| invalid("painter.pen.setCurveMode", "missing string `mode`"))?;
    let mode = CurveMode::from_id(raw)
        .ok_or_else(|| invalid("painter.pen.setCurveMode", format!("unknown curve mode `{raw}`")))?;
    let ws = session.slot_mut::<PainterState>()?;
    ws.curvature_mode = mode;
    Ok(json!({ "mode": mode.id() }))
}

/// Toggles the live Pen anchor between smooth and corner (Curvature tool double-click).
pub fn handle_pen_toggle_smooth(session: &mut Session, args: &Value) -> Result<Value> {
    let doc_id = {
        let slot = session.slot::<PainterDocumentSlot>()?;
        slot.active_doc().ok_or_else(|| EngineError::Failed("no active document".to_string()))?.id
    };
    let ws = session.slot_mut::<PainterState>()?;
    let pen = ws
        .active_pen
        .as_mut()
        .filter(|p| p.doc_id == doc_id && !p.knots.is_empty())
        .ok_or_else(|| EngineError::Failed("no active pen path".to_string()))?;
    let idx = args.get("knot_idx").and_then(Value::as_u64).map(|v| v as usize).unwrap_or(pen.knots.len() - 1);
    if idx >= pen.knots.len() {
        return Err(invalid("painter.pen.toggleSmooth", "knot index out of range"));
    }
    let make_smooth = !pen.knots[idx].smooth;
    if make_smooth {
        let anchors: Vec<[f64; 2]> = pen.knots.iter().map(|k| k.anchor).collect();
        if let Some(smooth) = compute_curvature_knots(&anchors, false).get(idx) {
            pen.knots[idx].in_ctrl = smooth.in_ctrl;
            pen.knots[idx].out_ctrl = smooth.out_ctrl;
        }
    } else {
        pen.knots[idx].in_ctrl = pen.knots[idx].anchor;
        pen.knots[idx].out_ctrl = pen.knots[idx].anchor;
    }
    pen.knots[idx].smooth = make_smooth;
    Ok(json!({ "knot_idx": idx, "smooth": make_smooth }))
}

/// Continues an existing open vector subpath from its nearest endpoint.
pub fn handle_pen_resume_endpoint(session: &mut Session, args: &Value) -> Result<Value> {
    let x = num_arg(args, "x").ok_or_else(|| invalid("painter.pen.resumeEndpoint", "missing `x`"))?;
    let y = num_arg(args, "y").ok_or_else(|| invalid("painter.pen.resumeEndpoint", "missing `y`"))?;
    let tol = num_arg(args, "tolerance").unwrap_or(10.0).max(1.0);
    let docs = session.slot::<PainterDocumentSlot>()?;
    let doc = docs.active_doc().ok_or_else(|| EngineError::Failed("no active document".to_string()))?;
    let doc_id = doc.id;
    let layer_id = doc.active_layer_id.ok_or_else(|| EngineError::Failed("no active layer".to_string()))?;
    let layer = doc.layer(layer_id).ok_or_else(|| EngineError::Failed("active layer not found".to_string()))?;
    let LayerKind::Vector(data) = &layer.kind else {
        return Ok(json!({ "resumed": false }));
    };
    let mut best: Option<(f64, usize, bool)> = None;
    for (si, sub) in data.path.subpaths.iter().enumerate() {
        if sub.closed || sub.knots.is_empty() {
            continue;
        }
        for (ki, end) in [sub.knots.first(), sub.knots.last()].into_iter().flatten().enumerate() {
            let reverse = ki == 1;
            let d = (x - end.anchor[0]).hypot(y - end.anchor[1]);
            if d <= tol && best.is_none_or(|(bd, _, _)| d < bd) {
                best = Some((d, si, reverse));
            }
        }
    }
    let Some((_, si, reverse)) = best else {
        return Ok(json!({ "resumed": false }));
    };
    let mut knots = data.path.subpaths[si].knots.clone();
    if reverse {
        knots.reverse();
        for knot in &mut knots {
            std::mem::swap(&mut knot.in_ctrl, &mut knot.out_ctrl);
        }
    }
    let count = knots.len();
    session.slot_mut::<PainterState>()?.active_pen =
        Some(ActivePenSession { doc_id, knots, resume: Some(PenResumeTarget { layer_id, subpath_idx: si }) });
    Ok(json!({ "resumed": true, "points": count, "layer_id": layer_id, "subpath_idx": si }))
}

/// Inserts a shape-preserving anchor on a segment of the active vector layer's path.
pub fn handle_path_insert_anchor(session: &mut Session, args: &Value) -> Result<Value> {
    let docs = session.slot::<PainterDocumentSlot>()?;
    let doc = docs.active_doc().ok_or_else(|| EngineError::Failed("no active document".to_string()))?;
    let doc_id = doc.id;
    let layer_id = doc.active_layer_id.ok_or_else(|| EngineError::Failed("no active layer".to_string()))?;
    let layer = doc.layer(layer_id).ok_or_else(|| EngineError::Failed("active layer not found".to_string()))?;
    let LayerKind::Vector(data) = &layer.kind else {
        return Err(EngineError::Failed("active layer is not a vector layer".to_string()));
    };
    let si = args.get("subpath_idx").and_then(Value::as_u64).map(|v| v as usize).unwrap_or(0);
    let Some(sub) = data.path.subpaths.get(si) else {
        return Err(invalid("painter.path.insertAnchorOnSegment", "subpath index out of range"));
    };
    let hit = if let Some(t) = num_arg(args, "t") {
        let segment = args.get("segment_idx").and_then(Value::as_u64).map(|v| v as usize).unwrap_or(0);
        Some((segment, t))
    } else {
        let x = num_arg(args, "x").ok_or_else(|| invalid("painter.path.insertAnchorOnSegment", "missing `x`"))?;
        let y = num_arg(args, "y").ok_or_else(|| invalid("painter.path.insertAnchorOnSegment", "missing `y`"))?;
        let tol = num_arg(args, "tolerance").unwrap_or(10.0).max(1.0);
        nearest_on_subpath(sub, [x, y]).filter(|h| h.distance <= tol).map(|h| (h.segment, h.t))
    };
    let Some((segment, t)) = hit else {
        return Err(invalid("painter.path.insertAnchorOnSegment", "no segment available"));
    };

    let (rev, dirty, inserted) = {
        let slot = session.slot_mut::<PainterDocumentSlot>()?;
        let doc = slot.active_doc_mut().ok_or_else(|| EngineError::Failed("no active document".to_string()))?;
        let size = doc.size;
        let layer = doc.layer_mut(layer_id).ok_or_else(|| EngineError::Failed("active layer not found".to_string()))?;
        let LayerKind::Vector(ref mut data) = layer.kind else {
            return Err(EngineError::Failed("active layer is not a vector layer".to_string()));
        };
        let inserted = crate::curve_math::insert_anchor(&mut data.path.subpaths[si], segment, t)
            .ok_or_else(|| invalid("painter.path.insertAnchorOnSegment", "segment index out of range"))?;
        let dirty = vector_data_dirty_rect(data, size);
        data.rebuild_cache(PixelRect::from_size(size));
        doc.touch();
        (doc.revision, dirty, inserted)
    };
    session.slot_mut::<PainterState>()?.record_dirty(doc_id, rev, dirty);
    Ok(json!({ "subpath_idx": si, "segment_idx": segment, "knot_idx": inserted, "t": t }))
}

pub fn handle_pen_close(session: &mut Session, args: &Value) -> Result<Value> {
    let explicit_pts: Option<Vec<[f64; 2]>> =
        args.get("points").and_then(Value::as_array).map(|arr| arr.iter().filter_map(parse_point2).collect());
    // Open paths are the default; only an explicit close gesture passes `closed: true`.
    let closed = args.get("closed").and_then(Value::as_bool).unwrap_or(false);
    let curve = args.get("curve").and_then(Value::as_bool).unwrap_or(false);
    let explicit_curve_mode = match args.get("curve_mode") {
        Some(v) => {
            let raw = v.as_str().ok_or_else(|| invalid("painter.pen.close", "`curve_mode` must be a string"))?;
            Some(
                CurveMode::from_id(raw)
                    .ok_or_else(|| invalid("painter.pen.close", format!("unknown curve_mode `{raw}`")))?,
            )
        }
        None => None,
    };
    let curve_mode = explicit_curve_mode
        .unwrap_or_else(|| session.slot::<PainterState>().map_or(CurveMode::Centripetal, |ws| ws.curvature_mode));
    let (mut knots, resume) = if let Some(pts) = explicit_pts {
        if pts.len() < 2 {
            return Err(invalid("painter.pen.close", "pen path needs at least 2 anchor points"));
        }
        session.slot_mut::<PainterState>()?.active_pen = None;
        (pts.into_iter().map(|[x, y]| VectorKnot::corner(x, y)).collect(), None)
    } else {
        let ws = session.slot_mut::<PainterState>()?;
        let Some(pen) = ws.active_pen.as_ref() else {
            return Err(EngineError::Failed("no active pen path".to_string()));
        };
        if pen.knots.len() < 2 {
            return Err(invalid("painter.pen.close", "pen path needs at least 2 anchor points"));
        }
        let taken = ws.active_pen.take().ok_or_else(|| EngineError::Failed("no active pen path".to_string()))?;
        (taken.knots, taken.resume)
    };
    if curve && knots.len() >= 2 {
        let anchors: Vec<[f64; 2]> = knots.iter().map(|k| k.anchor).collect();
        match curve_mode {
            CurveMode::Centripetal => {
                let smoothed = compute_curvature_knots(&anchors, closed);
                for (knot, smooth) in knots.iter_mut().zip(smoothed) {
                    if knot.smooth {
                        knot.in_ctrl = smooth.in_ctrl;
                        knot.out_ctrl = smooth.out_ctrl;
                    } else {
                        // Double-clicked corners stay sharp; only auto-smooth anchors get Catmull-Rom handles.
                        knot.in_ctrl = knot.anchor;
                        knot.out_ctrl = knot.anchor;
                    }
                }
            }
            CurveMode::BSpline => {
                knots = compute_bspline_knots(&anchors, closed);
            }
        }
    }
    let (path_op, fill, stroke, add_to_active) = {
        let ws = session.slot::<PainterState>()?;
        let fill = if closed && ws.shape_fill_enabled { Some(ws.fg_color) } else { None };
        let stroke = (!closed || ws.shape_stroke_enabled).then(|| ShapeStroke {
            enabled: true,
            width: ws.shape_stroke_width.max(1.5),
            color: if closed { ws.bg_color } else { ws.fg_color },
            cap: ws.shape_stroke_cap,
            join: ws.shape_stroke_join,
            align: ws.shape_stroke_align,
            dash: ws.shape_stroke_dash,
            arrowhead: if closed { ArrowheadKind::None } else { ws.shape_arrowhead },
        });
        (ws.shape_path_op, fill, stroke, ws.shape_add_to_active)
    };
    let sub = VectorSubpath { knots, closed, op: path_op };

    if let Some(target) = resume {
        let slot = session.slot_mut::<PainterDocumentSlot>()?;
        if let Some(doc) = slot.active_doc_mut() {
            let size = doc.size;
            let bounds = PixelRect::from_size(size);
            let applied: Option<Option<PixelRect>> = 'resume: {
                let Some(layer) = doc.layer_mut(target.layer_id) else {
                    break 'resume None;
                };
                if layer.locked {
                    break 'resume None;
                }
                let LayerKind::Vector(ref mut data) = layer.kind else {
                    break 'resume None;
                };
                let Some(old) = data.path.subpaths.get_mut(target.subpath_idx) else {
                    break 'resume None;
                };
                old.knots = sub.knots.clone();
                old.closed = sub.closed;
                old.op = sub.op;
                data.rebuild_cache(bounds);
                Some(vector_data_dirty_rect(data, size))
            };
            if let Some(dirty) = applied {
                doc.touch();
                let (doc_id, rev) = (doc.id, doc.revision);
                session.slot_mut::<PainterState>()?.record_dirty(doc_id, rev, dirty);
                return Ok(json!({ "layer_id": target.layer_id, "closed": closed, "resumed": true }));
            }
        }
    }
    let (layer_id, _) = upsert_vector_subpath(session, sub, fill, stroke, None, "Pen Path", add_to_active)?;
    Ok(json!({ "layer_id": layer_id, "closed": closed, "resumed": false, "floated": false }))
}

pub fn handle_pen_cancel(session: &mut Session, _args: &Value) -> Result<Value> {
    let had = session.slot_mut::<PainterState>()?.active_pen.take().is_some();
    Ok(json!({ "cancelled": had }))
}

/// Commits the live Pen path as an open contour (`Enter` / Options Bar `Finish Open Path`).
pub fn handle_pen_finish_open(session: &mut Session, args: &Value) -> Result<Value> {
    let mut merged = args.clone();
    if let Value::Object(map) = &mut merged {
        map.insert("closed".to_string(), Value::Bool(false));
    }
    handle_pen_close(session, &merged)
}

pub fn handle_path_to_selection(session: &mut Session, _args: &Value) -> Result<Value> {
    let slot = session.slot_mut::<PainterDocumentSlot>()?;
    let doc = slot.active_doc_mut().ok_or_else(|| EngineError::Failed("no active document".to_string()))?;
    let active_id = doc.active_layer_id.ok_or_else(|| EngineError::Failed("no active layer".to_string()))?;
    let size = doc.size;
    let layer = doc.layer(active_id).ok_or_else(|| EngineError::Failed("active layer not found".to_string()))?;
    let LayerKind::Vector(vec_data) = &layer.kind else {
        return Err(EngineError::Failed(format!("layer `{}` is not a Vector layer", layer.name)));
    };
    let bounds = PixelRect::from_size(size);
    let rast = vec_data.path.compile_fill_rasterizer(DEFAULT_FLATTEN_TOL);
    let cov = rast.render(bounds);
    let mask = SelectionMask::from_coverage(&cov, size);
    doc.selection = (!mask.is_empty()).then_some(mask);
    doc.touch_selection();
    Ok(json!({ "layer_id": active_id, "selected": true }))
}

/// Converts the active raster `SelectionMask` contour into a new Vector Shape layer.
pub fn handle_select_to_shape(session: &mut Session, args: &Value) -> Result<Value> {
    let custom_name = args.get("name").and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty());
    let fg_color = session.slot::<PainterState>().map_or(Rgba8::rgba(0, 0, 0, 255), |ws| ws.fg_color);
    let (doc_id, rev, layer_id, subpaths_count) = {
        let slot = session.slot_mut::<PainterDocumentSlot>()?;
        let doc = slot.active_doc_mut().ok_or_else(|| EngineError::Failed("no active document".to_string()))?;
        let Some(mask) = doc.selection.as_ref().filter(|m| !m.is_empty()) else {
            return Err(EngineError::Failed("no active selection".to_string()));
        };
        let loops = crate::selection_stroke_fill::stroke::extract_contour_loops(mask, doc.size);
        let mut subpaths = Vec::with_capacity(loops.len());
        for pts in loops {
            let simplified = simplify_closed_contour(&pts);
            if simplified.len() >= 3 {
                subpaths.push(VectorSubpath::polygon(&simplified, PathOp::Combine));
            }
        }
        if subpaths.is_empty() {
            return Err(EngineError::Failed("selection contour is empty".to_string()));
        }
        let sub_count = subpaths.len();
        let bounds = PixelRect::from_size(doc.size);
        let target = doc.vector_insert_target().map_err(EngineError::Failed)?;
        let id = doc.alloc_layer_id();
        let label = custom_name.map_or_else(|| format!("Selection Shape {id}"), str::to_string);
        let path = VectorPath { subpaths, fill_rule: FillRule::EvenOdd, inverted: false };
        let data = VectorLayerData::new(path, Some(fg_color), None, bounds);
        let node = LayerNode::new(id, label, LayerKind::Vector(data));
        let child_id = doc.insert_vector_object(target, node).map_err(EngineError::Failed)?;
        doc.touch();
        (doc.id, doc.revision, child_id, sub_count)
    };
    session.slot_mut::<PainterState>()?.record_dirty(doc_id, rev, None);
    Ok(json!({ "layer_id": layer_id, "subpaths": subpaths_count }))
}

fn simplify_closed_contour(pts: &[crate::paint::StrokePoint]) -> Vec<(f64, f64)> {
    let mut ring: Vec<(f64, f64)> = pts.iter().map(|p| (p.x, p.y)).collect();
    if ring.len() >= 2 && ring.first() == ring.last() {
        ring.pop();
    }
    if ring.len() < 3 {
        return ring;
    }
    let mut out = Vec::with_capacity(ring.len());
    let n = ring.len();
    for i in 0..n {
        let prev = ring[(i + n - 1) % n];
        let curr = ring[i];
        let next = ring[(i + 1) % n];
        let cross = (curr.0 - prev.0) * (next.1 - curr.1) - (curr.1 - prev.1) * (next.0 - curr.0);
        if cross.abs() > 1e-6 {
            out.push(curr);
        }
    }
    out
}

fn recolor_text_layers(session: &mut Session, layer_ids: &[u64], color: Rgba8) -> Result<usize> {
    let slot = session.slot_mut::<PainterDocumentSlot>()?;
    let system_loaded = slot.fonts.system_loaded;
    let Some(doc) = slot.active_doc_mut() else {
        return Err(EngineError::Failed("no active document".to_string()));
    };
    let bounds = PixelRect::from_size(doc.size);
    let dpi = doc.dpi;
    let mut touched = 0_usize;
    for id in layer_ids {
        if let Some(layer) = doc.layer_mut(*id)
            && let LayerKind::Text(data) = &mut layer.kind
        {
            data.color = color;
            data.rebuild_cache(bounds, dpi, system_loaded);
            touched += 1;
        }
    }
    if touched > 0 {
        doc.touch();
    }
    Ok(touched)
}

/// Recolours named Text layers and rasterizes them again, as one undoable step.
pub fn handle_text_recolor(session: &mut Session, args: &Value) -> Result<Value> {
    let color =
        args.get("color").and_then(parse_rgba).ok_or_else(|| invalid("painter.text.recolor", "missing `color`"))?;
    let layer_ids: Vec<u64> = args
        .get("layer")
        .and_then(Value::as_u64)
        .into_iter()
        .chain(args.get("layers").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_u64))
        .collect();
    if layer_ids.is_empty() {
        return Err(invalid("painter.text.recolor", "missing `layer` or `layers`"));
    }
    let recolored = recolor_text_layers(session, &layer_ids, color)?;
    Ok(json!({ "recolored": recolored, "color": [color.r, color.g, color.b, color.a] }))
}

pub fn handle_text_set_style(session: &mut Session, args: &Value) -> Result<Value> {
    let family = args.get("family").and_then(Value::as_str).map(|s| s.trim().to_string());
    let size_pt = num_arg(args, "size_pt").map(|v| (v as f32).clamp(6.0, 400.0));
    let line_height = num_arg(args, "line_height")
        .or_else(|| num_arg(args, "line_height_mul"))
        .or_else(|| num_arg(args, "leading"))
        .map(|v| (v as f32).clamp(0.5, 4.0));
    let tracking = num_arg(args, "tracking").map(|v| (v as f32).clamp(-50.0, 200.0));
    let align = args
        .get("align")
        .and_then(Value::as_str)
        .map(|s| TextAlign::from_id(s).ok_or_else(|| invalid("painter.text.setStyle", format!("unknown align `{s}`"))))
        .transpose()?;
    let parse_opt_bool = |key: &str| -> Result<Option<bool>> {
        args.get(key)
            .map(|v| v.as_bool().ok_or_else(|| invalid("painter.text.setStyle", format!("`{key}` must be a boolean"))))
            .transpose()
    };
    let bold = parse_opt_bool("bold")?;
    let italic = parse_opt_bool("italic")?;
    let underline = parse_opt_bool("underline")?;
    let strikethrough = parse_opt_bool("strikethrough")?;
    let color = args.get("color").and_then(parse_rgba);
    let range = crate::inline_text_handlers::parse_char_range(args, "painter.text.setStyle")?;
    let layer_ids: Vec<u64> = args
        .get("layer")
        .and_then(Value::as_u64)
        .into_iter()
        .chain(args.get("layers").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_u64))
        .collect();

    if let Some((r0, r1)) = range
        && r0 < r1
    {
        if session.slot::<PainterState>()?.active_inline_text.is_some() {
            return crate::inline_text_handlers::handle_inline_text_update(session, args);
        }
        let patch = crate::text_spans::TextSpanStyle {
            family: family.clone().filter(|s| !s.is_empty()),
            size_pt,
            color,
            tracking,
            bold,
            italic,
            underline,
            strikethrough,
        };
        if !patch.is_empty() {
            let (doc_id, doc_rev, dirty) = {
                let docs = session.slot_mut::<PainterDocumentSlot>()?;
                if let Some(ref fam) = patch.family
                    && !fam.eq_ignore_ascii_case("Noto Sans")
                {
                    let _ = docs.fonts.begin_system_fonts_load_async();
                }
                let system_loaded = docs.fonts.system_loaded;
                let doc = docs.active_doc_mut().ok_or_else(|| EngineError::Failed("no active document".to_string()))?;
                let target_id = layer_ids.first().copied().or(doc.active_layer_id);
                let bounds = PixelRect::from_size(doc.size);
                let dpi = doc.dpi;
                let mut dirty: Option<PixelRect> = None;
                if let Some(lid) = target_id
                    && let Some(layer) = doc.layer_mut(lid)
                    && !layer.locked
                    && let LayerKind::Text(ref mut td) = layer.kind
                {
                    let old_rect = td.cache.content_bounds();
                    let char_len = td.body.chars().count();
                    let base = crate::text_spans::ResolvedCharStyle::from_layer(td);
                    crate::text_spans::apply_style_to_range(&mut td.spans, char_len, (r0, r1), &patch, Some(&base));
                    td.rebuild_cache(bounds, dpi, system_loaded);
                    let new_rect = td.cache.content_bounds();
                    dirty = match (old_rect, new_rect) {
                        (Some(a), Some(b)) => Some(a.union(&b).intersect(&bounds)),
                        (Some(a), None) => Some(a.intersect(&bounds)),
                        (None, Some(b)) => Some(b.intersect(&bounds)),
                        (None, None) => None,
                    };
                }
                doc.touch();
                (doc.id, doc.revision, dirty)
            };
            if let Ok(ws) = session.slot_mut::<PainterState>() {
                ws.record_dirty(doc_id, doc_rev, dirty);
            }
        }
        let ws = session.slot::<PainterState>()?;
        let active_family = session.slot::<PainterDocumentSlot>()?.fonts.active_family.clone();
        return Ok(json!({
            "family": active_family,
            "size_pt": ws.type_size_pt,
            "line_height": ws.type_line_height,
            "tracking": ws.type_tracking,
            "align": ws.type_align.id(),
            "range": [r0, r1],
        }));
    }

    if let Some(sz) = size_pt {
        session.slot_mut::<PainterState>()?.type_size_pt = sz;
    }
    if let Some(lh) = line_height {
        session.slot_mut::<PainterState>()?.type_line_height = lh;
    }
    if let Some(tr) = tracking {
        session.slot_mut::<PainterState>()?.type_tracking = tr;
    }
    if let Some(al) = align {
        session.slot_mut::<PainterState>()?.type_align = al;
    }
    if let Some(b) = bold {
        session.slot_mut::<PainterState>()?.type_bold = b;
    }
    if let Some(i) = italic {
        session.slot_mut::<PainterState>()?.type_italic = i;
    }
    if let Some(u) = underline {
        session.slot_mut::<PainterState>()?.type_underline = u;
    }
    if let Some(s) = strikethrough {
        session.slot_mut::<PainterState>()?.type_strikethrough = s;
    }
    if let Some(fam) = family {
        let docs = session.slot_mut::<PainterDocumentSlot>()?;
        if !fam.eq_ignore_ascii_case("Noto Sans") {
            let _ = docs.fonts.begin_system_fonts_load_async();
        }
        docs.fonts.active_family = fam;
    }
    if let Some(recolor) = color
        && !layer_ids.is_empty()
    {
        recolor_text_layers(session, &layer_ids, recolor)?;
    }
    crate::inline_text_handlers::sync_active_inline_text_from_ws(session)?;
    let ws = session.slot::<PainterState>()?;
    let active_family = session.slot::<PainterDocumentSlot>()?.fonts.active_family.clone();
    Ok(json!({
        "family": active_family,
        "size_pt": ws.type_size_pt,
        "line_height": ws.type_line_height,
        "tracking": ws.type_tracking,
        "align": ws.type_align.id(),
    }))
}

pub fn handle_text_create(session: &mut Session, args: &Value) -> Result<Value> {
    let body = args
        .get("body")
        .or_else(|| args.get("text"))
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| invalid("painter.text.create", "missing non-empty `body` string"))?
        .to_string();

    let ws = session.slot::<PainterState>()?.clone();
    let default_family = {
        let docs = session.slot_mut::<PainterDocumentSlot>()?;
        docs.fonts.ensure_system_fonts_loaded();
        docs.fonts.active_family.clone()
    };
    let family = args
        .get("family")
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
        .map_or(default_family, str::to_string);
    let size_pt = num_arg(args, "size_pt").map_or(ws.type_size_pt, |v| (v as f32).clamp(6.0, 400.0));
    let align = args.get("align").and_then(Value::as_str).and_then(TextAlign::from_id).unwrap_or(ws.type_align);
    let color = args.get("color").and_then(parse_rgba).unwrap_or(ws.fg_color);
    let line_height_mul = num_arg(args, "line_height")
        .or_else(|| num_arg(args, "line_height_mul"))
        .or_else(|| num_arg(args, "leading"))
        .map_or(ws.type_line_height, |v| (v as f32).clamp(0.5, 4.0));
    let tracking = num_arg(args, "tracking").map_or(ws.type_tracking, |v| (v as f32).clamp(-50.0, 200.0));

    let slot = session.slot_mut::<PainterDocumentSlot>()?;
    let system_loaded = slot.fonts.system_loaded;
    slot.fonts.active_family = family.clone();
    let doc = slot.active_doc_mut().ok_or_else(|| EngineError::Failed("no active document".to_string()))?;
    let x = num_arg(args, "x").unwrap_or_else(|| f64::from(doc.size.width) * 0.15);
    let y = num_arg(args, "y").unwrap_or_else(|| f64::from(doc.size.height) * 0.25);

    let mut data = TextLayerData {
        body: body.clone(),
        family: family.clone(),
        size_pt,
        color,
        origin: [x, y],
        align,
        line_height_mul,
        tracking,
        bold: args.get("bold").and_then(Value::as_bool).unwrap_or(ws.type_bold),
        italic: args.get("italic").and_then(Value::as_bool).unwrap_or(ws.type_italic),
        underline: args.get("underline").and_then(Value::as_bool).unwrap_or(ws.type_underline),
        strikethrough: args.get("strikethrough").and_then(Value::as_bool).unwrap_or(ws.type_strikethrough),
        spans: Vec::new(),
        cache: crate::surface::TiledSurface::empty(),
    };
    let bounds = PixelRect::from_size(doc.size);
    data.rebuild_cache(bounds, doc.dpi, system_loaded);

    let target = doc.vector_insert_target().map_err(EngineError::Failed)?;
    let id = doc.alloc_layer_id();
    let snippet: String = body.lines().next().unwrap_or("Text").chars().take(18).collect();
    let child_id = doc
        .insert_vector_object(target, LayerNode::new(id, snippet, LayerKind::Text(data)))
        .map_err(EngineError::Failed)?;
    doc.touch();
    Ok(json!({ "layer_id": child_id, "family": family, "size_pt": size_pt, "x": x, "y": y }))
}

pub fn handle_dialog_type(session: &mut Session, args: &Value) -> Result<Value> {
    let (cx, cy, families, active_family) = {
        let slot = session.slot_mut::<PainterDocumentSlot>()?;
        slot.fonts.ensure_system_fonts_loaded();
        let doc = slot.active_doc().ok_or_else(|| EngineError::Failed("no active document".to_string()))?;
        let mut fams = vec!["Noto Sans".to_string()];
        for f in &slot.fonts.families {
            if !f.eq_ignore_ascii_case("Noto Sans") && fams.len() < 40 {
                fams.push(f.clone());
            }
        }
        (f64::from(doc.size.width) * 0.2, f64::from(doc.size.height) * 0.3, fams, slot.fonts.active_family.clone())
    };
    let x = args.get("x").and_then(Value::as_f64).unwrap_or(cx).round();
    let y = args.get("y").and_then(Value::as_f64).unwrap_or(cy).round();
    let ws = session.slot::<PainterState>()?.clone();
    let selected_fam = if families.contains(&active_family) { active_family } else { "Noto Sans".to_string() };

    let fields = vec![
        DialogFieldSpec {
            key: "body".to_string(),
            label: "Text Content".to_string(),
            label_key: Some("painter.type.body".to_string()),
            kind: DialogFieldKind::Text,
            disabled: false,
            ..Default::default()
        },
        DialogFieldSpec {
            key: "family".to_string(),
            label: "Font Family".to_string(),
            label_key: Some("painter.type.family".to_string()),
            kind: DialogFieldKind::Select { options: families },
            disabled: false,
            ..Default::default()
        },
        DialogFieldSpec {
            key: "size_pt".to_string(),
            label: "Size (pt)".to_string(),
            label_key: Some("painter.type.size".to_string()),
            kind: DialogFieldKind::Number { min: 6.0, max: 200.0, step: 1.0 },
            disabled: false,
            ..Default::default()
        },
        DialogFieldSpec {
            key: "align".to_string(),
            label: "Alignment".to_string(),
            label_key: Some("painter.type.align".to_string()),
            kind: DialogFieldKind::LocalizedSelect {
                options: vec![
                    DialogChoice { value: "Left".to_string(), label: "painter.type.align.left".to_string() },
                    DialogChoice { value: "Center".to_string(), label: "painter.type.align.center".to_string() },
                    DialogChoice { value: "Right".to_string(), label: "painter.type.align.right".to_string() },
                ],
            },
            disabled: false,
            ..Default::default()
        },
        DialogFieldSpec {
            key: "x".to_string(),
            label: "Origin X".to_string(),
            label_key: Some("painter.type.x".to_string()),
            kind: DialogFieldKind::Number { min: 0.0, max: 32_768.0, step: 1.0 },
            disabled: false,
            ..Default::default()
        },
        DialogFieldSpec {
            key: "y".to_string(),
            label: "Origin Y".to_string(),
            label_key: Some("painter.type.y".to_string()),
            kind: DialogFieldKind::Number { min: 0.0, max: 32_768.0, step: 1.0 },
            disabled: false,
            ..Default::default()
        },
    ];
    let buttons = vec![
        DialogButton {
            id: "cancel".to_string(),
            label: "Cancel".to_string(),
            label_key: Some("ui.button.cancel".to_string()),
            command_id: "ui.dialog.cancel".to_string(),
            params: json!({}),
            use_dialog_fields: false,
            close_on_success: true,
            variant: ButtonVariant::Secondary,
            slot: DialogButtonSlot::Right,
        },
        DialogButton {
            id: "confirm".to_string(),
            label: "OK".to_string(),
            label_key: Some("ui.button.ok".to_string()),
            command_id: "painter.text.create".to_string(),
            params: json!({}),
            use_dialog_fields: true,
            close_on_success: true,
            variant: ButtonVariant::Primary,
            slot: DialogButtonSlot::Right,
        },
    ];
    let res = session.execute(CommandInvocation::new(
        "ui.dialog.open",
        json!({
            "kind": "painter.type",
            "title": "Add Text Layer",
            "title_key": "painter.type.dialog_title",
            "confirm_command": "painter.text.create",
            "fields": {
                "body": "PhotonCZ",
                "family": selected_fam,
                "size_pt": ws.type_size_pt,
                "align": ws.type_align.label(),
                "x": x,
                "y": y,
            },
            "field_specs": fields,
            "buttons": buttons,
        }),
    ))?;
    Ok(res.data)
}

pub fn handle_layer_rasterize(session: &mut Session, args: &Value) -> Result<Value> {
    let slot = session.slot_mut::<PainterDocumentSlot>()?;
    let doc = slot.active_doc_mut().ok_or_else(|| EngineError::Failed("no active document".to_string()))?;
    let id = args
        .get("id")
        .and_then(Value::as_u64)
        .or(doc.active_layer_id)
        .ok_or_else(|| EngineError::Failed("no active layer".to_string()))?;
    let layer = doc.layer_mut(id).ok_or_else(|| EngineError::Failed("layer not found".to_string()))?;
    if layer.locked {
        return Err(EngineError::Failed(format!("layer `{}` is locked", layer.name)));
    }
    let rasterized = match &layer.kind {
        LayerKind::Vector(v) => v.cache.clone(),
        LayerKind::Blend(b) => b.cache.clone(),
        LayerKind::Text(t) => t.cache.clone(),
        LayerKind::GradientFill(g) => g.cache.clone(),
        other => {
            return Err(EngineError::Failed(format!(
                "layer `{}` ({}) is already raster or group",
                layer.name,
                other.kind_name()
            )));
        }
    };
    layer.kind = LayerKind::Raster(rasterized);
    doc.touch();
    Ok(json!({ "layer_id": id, "kind": "Raster" }))
}

/// Converts the active (or specified) `Text` layer into an editable cubic Bézier `Vector` layer (undoable).
pub fn handle_text_to_path(session: &mut Session, args: &Value) -> Result<Value> {
    let explicit_id = args.get("layer").or_else(|| args.get("layer_id")).and_then(Value::as_u64);
    let (doc_id, rev, dirty, lid, subpath_count, knot_count) = {
        let slot = session.slot_mut::<PainterDocumentSlot>()?;
        let system_loaded = slot.fonts.system_loaded;
        let doc = slot.active_doc_mut().ok_or_else(|| EngineError::Failed("no active document".to_string()))?;
        let lid =
            explicit_id.or(doc.active_layer_id).ok_or_else(|| EngineError::Failed("no active layer".to_string()))?;
        let bounds = PixelRect::from_size(doc.size);
        let dpi = doc.dpi;
        let layer = doc.layer_mut(lid).ok_or_else(|| EngineError::Failed(format!("layer {lid} not found")))?;
        if layer.locked {
            return Err(EngineError::Failed(format!("layer `{}` is locked", layer.name)));
        }
        let LayerKind::Text(ref text_data) = layer.kind else {
            return Err(EngineError::Failed(format!("layer `{}` is not a text layer", layer.name)));
        };
        let path = crate::text::text_to_vector_path(text_data, dpi, system_loaded);
        if path.subpaths.is_empty() {
            return Err(EngineError::Failed("text layer has no convertible glyph outlines".to_string()));
        }
        let subpath_count = path.subpaths.len();
        let knot_count: usize = path.subpaths.iter().map(|s| s.knots.len()).sum();
        let vec_data = VectorLayerData::new(path, Some(text_data.color), None, bounds);
        let dirty = vec_data.tight_bounds(bounds);
        layer.kind = LayerKind::Vector(vec_data);
        doc.touch();
        (doc.id, doc.revision, dirty, lid, subpath_count, knot_count)
    };
    session.slot_mut::<PainterState>()?.record_dirty(doc_id, rev, dirty);
    Ok(json!({
        "layer_id": lid,
        "kind": "Vector",
        "subpath_count": subpath_count,
        "knot_count": knot_count,
    }))
}
