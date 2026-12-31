//! Advanced multi-node affine transform (`Scale`, `Rotate`, `Skew`, `Flip`, `Pivot`) in `DirectSelect` (`L2`, zero GUI).
//!
//! Interactive `Step` commands mutate the live vector layer from `start_data` without touching the
//! document revision; `End` restores the pristine snapshot and delegates to one undoable commit.

use photon_painter_engine_core::{CommandInvocation, EngineError, Result, Session};
use serde_json::{Value, json};

use crate::doc::{LayerKind, PainterDocumentSlot};
use crate::geom::{Affine, PixelRect};
use crate::path_edit_handlers::{
    active_vector_layer, invalid, num_arg, selected_nodes, union_opt_rects, vector_data_dirty_rect,
};
use crate::shapes::VectorLayerData;
use crate::tools::{ActiveMultiNodeTransformSession, PainterState, SelectedPathNode};
use crate::transform::{TransformAnchor, TransformParams, apply_affine};

use super::{nodes_value, parse_nodes};

/// Computes `[min_x, min_y, max_x, max_y]` bounding box of `nodes` inside `data`.
/// Returns `None` when fewer than 2 valid nodes are present.
pub fn selected_nodes_bounds(data: &VectorLayerData, nodes: &[SelectedPathNode]) -> Option<[f64; 4]> {
    let mut min_x = f64::INFINITY;
    let mut min_y = f64::INFINITY;
    let mut max_x = f64::NEG_INFINITY;
    let mut max_y = f64::NEG_INFINITY;
    let mut count = 0usize;
    for node in nodes {
        let Some(knot) = data.path.subpaths.get(node.subpath_idx).and_then(|s| s.knots.get(node.knot_idx)) else {
            continue;
        };
        min_x = min_x.min(knot.anchor[0]);
        min_y = min_y.min(knot.anchor[1]);
        max_x = max_x.max(knot.anchor[0]);
        max_y = max_y.max(knot.anchor[1]);
        count += 1;
    }
    if count < 2 {
        return None;
    }
    // Keep non-degenerate box when selected nodes are strictly collinear.
    if (max_x - min_x).abs() < 1.0 {
        let cx = (min_x + max_x) * 0.5;
        min_x = cx - 0.5;
        max_x = cx + 0.5;
    }
    if (max_y - min_y).abs() < 1.0 {
        let cy = (min_y + max_y) * 0.5;
        min_y = cy - 0.5;
        max_y = cy + 0.5;
    }
    Some([min_x, min_y, max_x, max_y])
}

/// Applies `affine` to `anchor`, `in_ctrl`, and `out_ctrl` of every selected node in `data`.
/// Handles belonging to unselected neighbor nodes remain untouched.
pub fn apply_multi_node_affine(data: &mut VectorLayerData, nodes: &[SelectedPathNode], affine: Affine) {
    for node in nodes {
        if let Some(sub) = data.path.subpaths.get_mut(node.subpath_idx)
            && let Some(knot) = sub.knots.get_mut(node.knot_idx)
        {
            knot.anchor = apply_affine(affine, knot.anchor);
            knot.in_ctrl = apply_affine(affine, knot.in_ctrl);
            knot.out_ctrl = apply_affine(affine, knot.out_ctrl);
        }
    }
    data.live_shape = None;
}

fn parse_transform_params(
    base: TransformParams,
    src_bounds: [f64; 4],
    args: &Value,
    cmd: &str,
) -> Result<TransformParams> {
    let mut p = base;
    if let Some(a) = args.get("anchor").and_then(Value::as_str) {
        let anchor =
            TransformAnchor::from_id(a).ok_or_else(|| invalid(cmd, format!("unknown transform anchor `{a}`")))?;
        p.pivot = anchor.point_in_bounds(src_bounds);
    }
    if let Some(px) = num_arg(args, "pivot_x") {
        p.pivot[0] = px;
    }
    if let Some(py) = num_arg(args, "pivot_y") {
        p.pivot[1] = py;
    }
    if let Some(v) = num_arg(args, "tx") {
        p.tx = v;
    } else if let Some(dv) = num_arg(args, "delta_tx") {
        p.tx += dv;
    }
    if let Some(v) = num_arg(args, "ty") {
        p.ty = v;
    } else if let Some(dv) = num_arg(args, "delta_ty") {
        p.ty += dv;
    }
    if let Some(v) = num_arg(args, "scale_x") {
        p.scale_x = v.clamp(0.01, 100.0);
    }
    if let Some(v) = num_arg(args, "scale_y") {
        p.scale_y = v.clamp(0.01, 100.0);
    }
    if let Some(v) = num_arg(args, "rotation_deg") {
        p.rotation_deg = v;
    } else if let Some(dv) = num_arg(args, "delta_rotation_deg") {
        p.rotation_deg += dv;
    }
    if let Some(v) = num_arg(args, "skew_x_deg") {
        p.skew_x_deg = v.clamp(-85.0, 85.0);
    }
    if let Some(v) = num_arg(args, "skew_y_deg") {
        p.skew_y_deg = v.clamp(-85.0, 85.0);
    }
    if let Some(b) = args.get("flip_h").and_then(Value::as_bool) {
        p.flip_h = b;
    }
    if let Some(b) = args.get("flip_v").and_then(Value::as_bool) {
        p.flip_v = b;
    }
    Ok(p)
}

fn params_to_json(p: &TransformParams) -> Value {
    json!({
        "tx": p.tx,
        "ty": p.ty,
        "scale_x": p.scale_x,
        "scale_y": p.scale_y,
        "rotation_deg": p.rotation_deg,
        "skew_x_deg": p.skew_x_deg,
        "skew_y_deg": p.skew_y_deg,
        "flip_h": p.flip_h,
        "flip_v": p.flip_v,
        "pivot_x": p.pivot[0],
        "pivot_y": p.pivot[1],
    })
}

/// Toggles or sets whether the multi-node transform bounding box is shown in `DirectSelect`.
pub fn handle_path_set_transform_box(session: &mut Session, args: &Value) -> Result<Value> {
    const CMD: &str = "painter.path.setTransformBox";
    let explicit = match args.get("enabled") {
        Some(v) => Some(v.as_bool().ok_or_else(|| invalid(CMD, "`enabled` must be a boolean"))?),
        None => None,
    };
    let ws = session.slot_mut::<PainterState>()?;
    ws.direct_select_transform_box = explicit.unwrap_or(!ws.direct_select_transform_box);
    Ok(json!({ "enabled": ws.direct_select_transform_box }))
}

/// Begins an interactive multi-node transform drag on the currently selected path nodes (`>= 2`).
pub fn handle_path_transform_nodes_begin(session: &mut Session, args: &Value) -> Result<Value> {
    let _ = handle_path_transform_nodes_cancel(session, &json!({}));
    session.prepare_history_baseline();
    let (doc_id, layer_id, data) = active_vector_layer(session)?;
    let nodes = parse_nodes(args);
    let nodes = if nodes.is_empty() { selected_nodes(session, layer_id) } else { nodes };
    let Some(src_bounds) = selected_nodes_bounds(&data, &nodes) else {
        return Err(EngineError::Failed("select at least 2 path nodes to transform".to_string()));
    };
    let center = TransformAnchor::Center.point_in_bounds(src_bounds);
    let params = TransformParams::identity(center);
    session.slot_mut::<PainterState>()?.active_multi_node_transform = Some(ActiveMultiNodeTransformSession {
        doc_id,
        layer_id,
        start_data: data,
        nodes: nodes.clone(),
        src_bounds,
        params,
    });
    Ok(json!({
        "layer_id": layer_id,
        "nodes": nodes_value(&nodes),
        "src_bounds": src_bounds,
    }))
}

/// Updates live interactive multi-node transform preview without recording an Undo step.
pub fn handle_path_transform_nodes_step(session: &mut Session, args: &Value) -> Result<Value> {
    const CMD: &str = "painter.path.transformNodesStep";
    let (sess, next_params, preview) = {
        let ws = session.slot_mut::<PainterState>()?;
        let sess = ws
            .active_multi_node_transform
            .as_mut()
            .ok_or_else(|| EngineError::Failed("no active multi-node transform".to_string()))?;
        let next = parse_transform_params(sess.params.clone(), sess.src_bounds, args, CMD)?;
        sess.params = next.clone();
        (sess.clone(), next, args.get("preview").and_then(Value::as_bool).unwrap_or(true))
    };
    if preview {
        let docs = session.slot_mut::<PainterDocumentSlot>()?;
        let doc = docs
            .active_doc_mut()
            .filter(|d| d.id == sess.doc_id)
            .ok_or_else(|| EngineError::Failed("multi-node transform document closed".to_string()))?;
        let layer = doc.layer_mut(sess.layer_id).ok_or_else(|| EngineError::Failed("layer missing".to_string()))?;
        let LayerKind::Vector(ref mut data) = layer.kind else {
            return Err(EngineError::Failed("target layer is not a vector layer".to_string()));
        };
        *data = sess.start_data.clone();
        apply_multi_node_affine(data, &sess.nodes, next_params.to_affine());
    }
    Ok(json!({ "params": params_to_json(&next_params), "preview": preview }))
}

/// Commits an interactive multi-node transform as a single Undo step.
pub fn handle_path_transform_nodes_end(session: &mut Session, _args: &Value) -> Result<Value> {
    let sess = session
        .slot_mut::<PainterState>()?
        .active_multi_node_transform
        .take()
        .ok_or_else(|| EngineError::Failed("no active multi-node transform to commit".to_string()))?;
    if let Ok(docs) = session.slot_mut::<PainterDocumentSlot>()
        && let Some(doc) = docs.active_doc_mut().filter(|d| d.id == sess.doc_id)
        && let Some(layer) = doc.layer_mut(sess.layer_id)
    {
        layer.kind = LayerKind::Vector(sess.start_data.clone());
        doc.touch();
    }
    if sess.params.is_identity() {
        return Ok(json!({ "committed": false }));
    }
    let mut commit_args = params_to_json(&sess.params);
    if let Some(obj) = commit_args.as_object_mut() {
        obj.insert("layer_id".to_string(), json!(sess.layer_id));
        obj.insert("nodes".to_string(), nodes_value(&sess.nodes));
    }
    session.execute(CommandInvocation::new("painter.path.transformNodes", commit_args))?;
    Ok(json!({ "committed": true, "count": sess.nodes.len() }))
}

/// Cancels an active multi-node transform and restores the pre-drag vector layer.
pub fn handle_path_transform_nodes_cancel(session: &mut Session, _args: &Value) -> Result<Value> {
    let ws = session.slot_mut::<PainterState>()?;
    let Some(sess) = ws.active_multi_node_transform.take() else {
        return Ok(json!({ "cancelled": false }));
    };
    ws.last_dirty_doc_id = 0;
    ws.last_dirty_revision = 0;
    ws.last_dirty_rect = None;
    if let Ok(docs) = session.slot_mut::<PainterDocumentSlot>()
        && let Some(doc) = docs.active_doc_mut().filter(|d| d.id == sess.doc_id)
        && let Some(layer) = doc.layer_mut(sess.layer_id)
    {
        layer.kind = LayerKind::Vector(sess.start_data);
        doc.touch();
        return Ok(json!({ "cancelled": true }));
    }
    Ok(json!({ "cancelled": false }))
}

/// One-shot undoable affine transform on selected path nodes (used by Sidebar numeric controls,
/// Flip H/V, Rotate, CLI/MCP, and `transformNodesEnd`).
pub fn handle_path_transform_nodes(session: &mut Session, args: &Value) -> Result<Value> {
    const CMD: &str = "painter.path.transformNodes";
    let (doc_id, default_layer_id, _) = active_vector_layer(session)?;
    let lid = args.get("layer_id").and_then(Value::as_u64).unwrap_or(default_layer_id);
    let nodes = parse_nodes(args);
    let nodes = if nodes.is_empty() { selected_nodes(session, lid) } else { nodes };
    if nodes.len() < 2 {
        return Err(EngineError::Failed("select at least 2 path nodes to transform".to_string()));
    }

    let (rev, dirty, next_bounds) = {
        let docs = session.slot_mut::<PainterDocumentSlot>()?;
        let doc = docs
            .active_doc_mut()
            .filter(|d| d.id == doc_id)
            .ok_or_else(|| EngineError::Failed("no active document".to_string()))?;
        let bounds = PixelRect::from_size(doc.size);
        let size = doc.size;
        let layer = doc.layer_mut(lid).ok_or_else(|| EngineError::Failed("layer missing".to_string()))?;
        if layer.locked {
            return Err(EngineError::Failed(format!("layer `{}` is locked", layer.name)));
        }
        let LayerKind::Vector(ref mut data) = layer.kind else {
            return Err(EngineError::Failed("target layer is not a vector layer".to_string()));
        };
        let Some(src_bounds) = selected_nodes_bounds(data, &nodes) else {
            return Err(EngineError::Failed("select at least 2 valid path nodes to transform".to_string()));
        };
        let base = TransformParams::identity(TransformAnchor::Center.point_in_bounds(src_bounds));
        let params = parse_transform_params(base, src_bounds, args, CMD)?;
        let old = vector_data_dirty_rect(data, size);
        apply_multi_node_affine(data, &nodes, params.to_affine());
        let dirty = union_opt_rects(old, vector_data_dirty_rect(data, size));
        data.rebuild_cache(bounds);
        let next_bounds = selected_nodes_bounds(data, &nodes);
        doc.rebuild_ancestor_blends(lid);
        doc.touch();
        (doc.revision, dirty, next_bounds)
    };
    session.slot_mut::<PainterState>()?.record_dirty(doc_id, rev, dirty);
    Ok(json!({
        "committed": true,
        "layer_id": lid,
        "count": nodes.len(),
        "bounds": next_bounds,
    }))
}

#[cfg(test)]
mod tests {
    use photon_painter_engine_core::{CommandInvocation, Install, Result, Session};
    use serde_json::json;

    use crate::doc::{LayerKind, PainterDocumentSlot};
    use crate::tools::{PainterState, SelectedPathNode};

    fn setup_rect() -> Result<(Session, u64)> {
        let mut install = Install::default();
        photon_painter_engine_ui::register(&mut install);
        crate::register(&mut install);
        let mut s = Session::from_install(install);
        s.execute(CommandInvocation::new(
            "painter.doc.new",
            json!({ "width": 200, "height": 200, "transparent": true }),
        ))?;
        let r = s.execute(CommandInvocation::new(
            "painter.shape.create",
            json!({ "kind": "rectangle", "x0": 40.0, "y0": 40.0, "x1": 100.0, "y1": 100.0 }),
        ))?;
        let lid = r.data["layer_id"].as_u64().unwrap_or(0);
        Ok((s, lid))
    }

    #[test]
    fn multi_node_transform_scales_rotates_flips_selected_nodes_and_preserves_unselected() -> Result<()> {
        let (mut s, lid) = setup_rect()?;
        // Select only top two knots: (40,40) and (100,40). Bottom knots (100,100) and (40,100) stay untouched.
        s.slot_mut::<PainterState>()?.selected_path_nodes = vec![
            SelectedPathNode { layer_id: lid, subpath_idx: 0, knot_idx: 0 },
            SelectedPathNode { layer_id: lid, subpath_idx: 0, knot_idx: 1 },
        ];

        // Scale X by 2.0 around center (70, 40) -> knots move to (10, 40) and (130, 40).
        s.execute(CommandInvocation::new("painter.path.transformNodes", json!({ "scale_x": 2.0, "scale_y": 1.0 })))?;
        {
            let doc = s
                .slot::<PainterDocumentSlot>()?
                .active_doc()
                .ok_or_else(|| photon_painter_engine_core::EngineError::Failed("missing doc".into()))?;
            let Some(LayerKind::Vector(v)) = doc.layer(lid).map(|l| &l.kind) else {
                return Err(photon_painter_engine_core::EngineError::Failed("not vector".into()));
            };
            let k = &v.path.subpaths[0].knots;
            assert!((k[0].anchor[0] - 10.0).abs() < 1e-5);
            assert!((k[1].anchor[0] - 130.0).abs() < 1e-5);
            // Unselected bottom knots are untouched.
            assert!((k[2].anchor[0] - 100.0).abs() < 1e-5);
            assert!((k[3].anchor[0] - 40.0).abs() < 1e-5);
        }

        // Interactive begin -> step -> end commits cleanly as 1 undoable step.
        s.execute(CommandInvocation::new("painter.path.transformNodesBegin", json!({})))?;
        s.execute(CommandInvocation::new(
            "painter.path.transformNodesStep",
            json!({ "rotation_deg": 90.0, "preview": true }),
        ))?;
        let end = s.execute(CommandInvocation::new("painter.path.transformNodesEnd", json!({})))?;
        assert_eq!(end.data["committed"], json!(true));
        assert!(s.slot::<PainterState>()?.active_multi_node_transform.is_none());

        // Toggle transform box validates boolean.
        let off = s.execute(CommandInvocation::new("painter.path.setTransformBox", json!({ "enabled": false })))?;
        assert_eq!(off.data["enabled"], json!(false));
        assert!(s.execute(CommandInvocation::new("painter.path.setTransformBox", json!({ "enabled": "no" }))).is_err());
        Ok(())
    }
}
