//! Interactive live-corner drag session & undoable commit handlers (`L2`, zero GUI).
//!
//! Strictly gated to `PainterTool::PathSelect` so corner handles only appear and interact there.

use photon_painter_engine_core::{CommandInvocation, EngineError, Result, Session};
use serde_json::{Value, json};

use crate::doc::{LayerKind, PainterDocumentSlot};
use crate::geom::PixelRect;
use crate::live_corners::{
    apply_corner_radius_to_spec, corner_radius_from_drag, live_shape_corner_handles, supports_live_corners,
};
use crate::path_edit_handlers::{num_arg, union_opt_rects, vector_data_dirty_rect};
use crate::shapes::ShapeKind;
use crate::tools::{ActiveLiveCornerSession, PainterState, PainterTool};

fn invalid(command: &str, msg: impl Into<String>) -> EngineError {
    EngineError::InvalidParams { command: command.to_string(), message: msg.into() }
}

fn require_path_select(session: &Session) -> Result<()> {
    let tool = session.slot::<PainterState>()?.active_tool;
    if tool != PainterTool::PathSelect {
        return Err(EngineError::Failed("live corner rounding is only available in the Path Select tool".to_string()));
    }
    Ok(())
}

/// Begins an interactive live-corner drag on the active unlocked live-shape layer (`PathSelect` only).
pub fn handle_shape_corner_drag_begin(session: &mut Session, args: &Value) -> Result<Value> {
    require_path_select(session)?;
    let _ = handle_shape_corner_drag_cancel(session, &json!({}));
    session.prepare_history_baseline();

    let corner_idx =
        args.get("corner_idx")
            .and_then(Value::as_u64)
            .ok_or_else(|| invalid("painter.shape.cornerDragBegin", "missing integer `corner_idx`"))? as u8;
    let zoom = num_arg(args, "zoom").unwrap_or(1.0).max(0.05);
    let single_corner = args.get("single_corner").and_then(Value::as_bool).unwrap_or(false);

    let (doc_id, layer_id, pre_data, handle, start_pixel_revision, start_dirty) = {
        let docs = session.slot::<PainterDocumentSlot>()?;
        let doc = docs.active_doc().ok_or_else(|| EngineError::Failed("no active document".to_string()))?;
        let lid = doc.active_layer_id.ok_or_else(|| EngineError::Failed("no active layer".to_string()))?;
        let layer = doc.layer(lid).ok_or_else(|| EngineError::Failed("active layer not found".to_string()))?;
        if layer.locked {
            return Err(EngineError::Failed(format!("layer `{}` is locked", layer.name)));
        }
        let LayerKind::Vector(ref data) = layer.kind else {
            return Err(EngineError::Failed("active layer is not a Vector layer".to_string()));
        };
        let Some(live) = data.live_shape.as_ref().filter(|l| supports_live_corners(l.kind)) else {
            return Err(EngineError::Failed("active vector layer is not a roundable live shape".to_string()));
        };
        let handles = live_shape_corner_handles(live, zoom);
        let handle = handles
            .into_iter()
            .find(|h| h.corner_idx == corner_idx)
            .ok_or_else(|| invalid("painter.shape.cornerDragBegin", format!("corner_idx {corner_idx} not found")))?;
        (doc.id, lid, data.clone(), handle, doc.pixel_revision, doc.dirty)
    };

    let last_radius = handle.radius;
    session.slot_mut::<PainterState>()?.active_live_corner = Some(ActiveLiveCornerSession {
        doc_id,
        layer_id,
        handle,
        single_corner,
        pre_data,
        last_radius,
        start_pixel_revision,
        start_dirty,
    });
    Ok(json!({
        "hit": true,
        "layer_id": layer_id,
        "corner_idx": handle.corner_idx,
        "radius": handle.radius,
        "max_radius": handle.max_radius,
        "single_corner": single_corner,
    }))
}

/// Updates the active live-corner drag preview (hot-path: skips full `rebuild_cache` when `preview == true`).
pub fn handle_shape_corner_drag_step(session: &mut Session, args: &Value) -> Result<Value> {
    let x = num_arg(args, "x").ok_or_else(|| invalid("painter.shape.cornerDragStep", "missing `x`"))?;
    let y = num_arg(args, "y").ok_or_else(|| invalid("painter.shape.cornerDragStep", "missing `y`"))?;
    if !x.is_finite() || !y.is_finite() {
        return Err(invalid("painter.shape.cornerDragStep", "`x` and `y` must be finite"));
    }
    let snap = args.get("snap").and_then(Value::as_bool).unwrap_or(false);
    let preview = args.get("preview").and_then(Value::as_bool).unwrap_or(true);

    let (doc_id, layer_id, corner_idx, single_corner, radius, max_radius, pre_data) = {
        let ws = session.slot_mut::<PainterState>()?;
        let sess = ws
            .active_live_corner
            .as_mut()
            .ok_or_else(|| EngineError::Failed("no active live corner drag".to_string()))?;
        if let Some(sc) = args.get("single_corner").and_then(Value::as_bool) {
            sess.single_corner = sc;
        }
        let radius = corner_radius_from_drag(&sess.handle, [x, y], snap);
        sess.last_radius = radius;
        (
            sess.doc_id,
            sess.layer_id,
            sess.handle.corner_idx,
            sess.single_corner,
            radius,
            sess.handle.max_radius,
            sess.pre_data.clone(),
        )
    };

    let docs = session.slot_mut::<PainterDocumentSlot>()?;
    let doc = docs
        .active_doc_mut()
        .filter(|d| d.id == doc_id)
        .ok_or_else(|| EngineError::Failed("live corner drag document closed".to_string()))?;
    let bounds = PixelRect::from_size(doc.size);
    let layer = doc.layer_mut(layer_id).ok_or_else(|| EngineError::Failed("layer missing".to_string()))?;
    let LayerKind::Vector(ref mut data) = layer.kind else {
        return Err(EngineError::Failed("target layer is not a Vector layer".to_string()));
    };
    *data = pre_data;
    if let Some(live) = data.live_shape.as_mut() {
        apply_corner_radius_to_spec(live, corner_idx, radius, single_corner);
        let sub = live.to_subpath();
        if data.path.subpaths.is_empty() {
            data.path.subpaths.push(sub);
        } else {
            data.path.subpaths[0] = sub;
        }
    }
    if !preview {
        data.rebuild_cache(bounds);
    }

    Ok(json!({
        "layer_id": layer_id,
        "corner_idx": corner_idx,
        "radius": radius,
        "max_radius": max_radius,
        "single_corner": single_corner,
        "preview": preview,
    }))
}

/// Finishes the active live-corner drag and commits 1 atomic Undo step via `painter.shape.commitCornerEdit`.
pub fn handle_shape_corner_drag_end(session: &mut Session, args: &Value) -> Result<Value> {
    let mut sess = session
        .slot_mut::<PainterState>()?
        .active_live_corner
        .take()
        .ok_or_else(|| EngineError::Failed("no active live corner drag to commit".to_string()))?;

    if let Some(sc) = args.get("single_corner").and_then(Value::as_bool) {
        sess.single_corner = sc;
    }
    let snap = args.get("snap").and_then(Value::as_bool).unwrap_or(false);
    let radius = if let (Some(x), Some(y)) = (num_arg(args, "x"), num_arg(args, "y"))
        && x.is_finite()
        && y.is_finite()
    {
        corner_radius_from_drag(&sess.handle, [x, y], snap)
    } else {
        sess.last_radius
    };

    // Restore pre-drag state before invoking the undoable commit command so Undo restores cleanly.
    if let Ok(docs) = session.slot_mut::<PainterDocumentSlot>()
        && let Some(doc) = docs.active_doc_mut().filter(|d| d.id == sess.doc_id)
        && let Some(layer) = doc.layer_mut(sess.layer_id)
    {
        layer.kind = LayerKind::Vector(sess.pre_data);
    }

    if (radius - sess.handle.radius).abs() < 1e-4 {
        return Ok(json!({
            "committed": false,
            "layer_id": sess.layer_id,
            "corner_idx": sess.handle.corner_idx,
            "radius": radius,
        }));
    }

    let out = session.execute(CommandInvocation::new(
        "painter.shape.commitCornerEdit",
        json!({
            "layer_id": sess.layer_id,
            "corner_idx": sess.handle.corner_idx,
            "radius": radius,
            "single_corner": sess.single_corner,
        }),
    ))?;
    Ok(out.data)
}

/// Applies a live-corner radius update to a vector layer with full raster cache rebuild (1 Undo step).
pub fn handle_shape_commit_corner_edit(session: &mut Session, args: &Value) -> Result<Value> {
    let corner_idx = args.get("corner_idx").and_then(Value::as_u64).unwrap_or(0) as u8;
    let radius = num_arg(args, "radius")
        .filter(|r| r.is_finite() && *r >= 0.0)
        .ok_or_else(|| invalid("painter.shape.commitCornerEdit", "missing non-negative finite `radius`"))?;
    let single_corner = args.get("single_corner").and_then(Value::as_bool).unwrap_or(false);

    let (doc_id, rev, dirty, lid, final_radius, final_inner_radius, final_radii, final_vertex_radii, live_kind) = {
        let docs = session.slot_mut::<PainterDocumentSlot>()?;
        let doc = docs.active_doc_mut().ok_or_else(|| EngineError::Failed("no active document".to_string()))?;
        let lid = args
            .get("layer_id")
            .and_then(Value::as_u64)
            .or(doc.active_layer_id)
            .ok_or_else(|| EngineError::Failed("no active layer".to_string()))?;
        let doc_size = doc.size;
        let bounds = PixelRect::from_size(doc_size);
        let layer = doc.layer_mut(lid).ok_or_else(|| EngineError::Failed("layer not found".to_string()))?;
        if layer.locked {
            return Err(EngineError::Failed(format!("layer `{}` is locked", layer.name)));
        }
        let LayerKind::Vector(ref mut data) = layer.kind else {
            return Err(EngineError::Failed("target layer is not a Vector layer".to_string()));
        };
        let old_dirty = vector_data_dirty_rect(data, doc_size);
        let Some(live) = data.live_shape.as_mut() else {
            return Err(EngineError::Failed("target layer is not a live shape".to_string()));
        };
        apply_corner_radius_to_spec(live, corner_idx, radius, single_corner);
        let live_kind = live.kind;
        let final_radius = live.corner_radius;
        let final_inner_radius = live.inner_corner_radius;
        let final_radii = live.corner_radii;
        let final_vertex_radii = live.vertex_radii.clone();
        let sub = live.to_subpath();
        if data.path.subpaths.is_empty() {
            data.path.subpaths.push(sub);
        } else {
            data.path.subpaths[0] = sub;
        }
        data.rebuild_cache(bounds);
        let new_dirty = vector_data_dirty_rect(data, doc_size);
        let dirty = union_opt_rects(old_dirty, new_dirty);
        let dirty = if doc.rebuild_ancestor_blends(lid) { Some(bounds) } else { dirty };
        doc.touch();
        (doc.id, doc.revision, dirty, lid, final_radius, final_inner_radius, final_radii, final_vertex_radii, live_kind)
    };

    let ws = session.slot_mut::<PainterState>()?;
    ws.record_dirty(doc_id, rev, dirty);
    if matches!(live_kind, ShapeKind::Rectangle | ShapeKind::RoundedRect) {
        ws.shape_corner_radius = final_radius as f32;
        if let Some(r4) = final_radii {
            ws.shape_corner_radii = r4.map(|v| v as f32);
            ws.shape_corners_linked = !single_corner;
        } else {
            ws.shape_corner_radii = [final_radius as f32; 4];
            ws.shape_corners_linked = true;
        }
    } else if matches!(live_kind, ShapeKind::Polygon | ShapeKind::Star | ShapeKind::Triangle) {
        ws.shape_polygon_corner_radius = final_radius as f32;
        if live_kind == ShapeKind::Star {
            ws.shape_star_inner_corner_radius = final_inner_radius as f32;
        }
    }

    Ok(json!({
        "committed": true,
        "layer_id": lid,
        "corner_idx": corner_idx,
        "radius": final_radius,
        "corner_radii": final_radii,
        "vertex_radii": final_vertex_radii,
        "single_corner": single_corner,
    }))
}

/// Cancels an active live-corner drag and restores the pristine pre-drag shape without adding an Undo step.
pub fn handle_shape_corner_drag_cancel(session: &mut Session, _args: &Value) -> Result<Value> {
    let ws = session.slot_mut::<PainterState>()?;
    let Some(sess) = ws.active_live_corner.take() else {
        return Ok(json!({ "cancelled": false }));
    };
    ws.last_dirty_doc_id = 0;
    ws.last_dirty_revision = 0;
    ws.last_dirty_rect = None;
    if let Ok(docs) = session.slot_mut::<PainterDocumentSlot>()
        && let Some(doc) = docs.active_doc_mut().filter(|d| d.id == sess.doc_id)
        && let Some(layer) = doc.layer_mut(sess.layer_id)
    {
        layer.kind = LayerKind::Vector(sess.pre_data);
        doc.rebuild_ancestor_blends(sess.layer_id);
        doc.pixel_revision = sess.start_pixel_revision;
        doc.dirty = sess.start_dirty;
        doc.touch_selection();
        return Ok(json!({ "cancelled": true }));
    }
    Ok(json!({ "cancelled": false }))
}

#[cfg(test)]
mod tests {
    use photon_painter_engine_core::registry::Install;
    use photon_painter_engine_core::{CommandInvocation, Session};
    use serde_json::json;

    use crate::doc::{LayerKind, PainterDocumentSlot};

    fn test_session() -> Result<Session, Box<dyn std::error::Error>> {
        let mut install = Install::new();
        photon_painter_engine_ui::register(&mut install);
        crate::register(&mut install);
        let mut s = Session::from_install(install);
        s.execute(CommandInvocation::new("painter.doc.new", json!({ "width": 300, "height": 300 })))?;
        s.execute(CommandInvocation::new(
            "painter.shape.create",
            json!({ "kind": "rectangle", "x0": 50.0, "y0": 50.0, "x1": 250.0, "y1": 250.0 }),
        ))?;
        Ok(s)
    }

    #[test]
    fn live_corners_only_hit_and_drag_in_path_select_with_undo_and_cancel() -> Result<(), Box<dyn std::error::Error>> {
        let mut s = test_session()?;

        // Outside PathSelect (e.g. Shape or DirectSelect): hitTest with include_live_corners must NOT return live_corner,
        // and cornerDragBegin must fail.
        s.execute(CommandInvocation::new("painter.tool.select", json!({ "tool": "direct_select" })))?;
        let hit_ds = s.execute(CommandInvocation::new(
            "painter.path.hitTest",
            json!({ "x": 60.0, "y": 60.0, "tolerance": 16.0, "include_live_corners": true, "zoom": 1.0 }),
        ))?;
        assert_ne!(hit_ds.data["kind"], json!("live_corner"));
        assert!(
            s.execute(CommandInvocation::new("painter.shape.cornerDragBegin", json!({ "corner_idx": 0 }))).is_err()
        );

        // In PathSelect: Priority 0 hits live_corner TL (0).
        s.execute(CommandInvocation::new("painter.tool.select", json!({ "tool": "path_select" })))?;
        let hit_ps = s.execute(CommandInvocation::new(
            "painter.path.hitTest",
            json!({ "x": 60.0, "y": 60.0, "tolerance": 16.0, "include_live_corners": true, "zoom": 1.0 }),
        ))?;
        assert_eq!(hit_ps.data["kind"], json!("live_corner"));
        assert_eq!(hit_ps.data["corner_idx"], json!(0));

        // Drag TL corner inward to (80, 80) -> radius = 30 px (linked all 4 corners).
        s.execute(CommandInvocation::new("painter.shape.cornerDragBegin", json!({ "corner_idx": 0, "zoom": 1.0 })))?;
        let step = s.execute(CommandInvocation::new(
            "painter.shape.cornerDragStep",
            json!({ "x": 80.0, "y": 80.0, "preview": true }),
        ))?;
        assert!((step.data["radius"].as_f64().unwrap_or(0.0) - 30.0).abs() < 1e-3);
        let end = s.execute(CommandInvocation::new("painter.shape.cornerDragEnd", json!({ "x": 80.0, "y": 80.0 })))?;
        assert_eq!(end.data["committed"], json!(true));
        assert!((end.data["radius"].as_f64().unwrap_or(0.0) - 30.0).abs() < 1e-3);

        // Single Undo restores corner_radius back to 0.
        s.execute(CommandInvocation::new("engine.history.undo", json!({})))?;
        let r_after_undo = {
            let doc = s.slot::<PainterDocumentSlot>()?.active_doc().ok_or("doc")?;
            let lid = doc.active_layer_id.ok_or("lid")?;
            match &doc.layer(lid).ok_or("layer")?.kind {
                LayerKind::Vector(d) => d.live_shape.as_ref().map_or(-1.0, |l| l.corner_radius),
                _ => -1.0,
            }
        };
        assert!(r_after_undo.abs() < 1e-6);

        // Cancel restores pristine state with no side effects.
        s.execute(CommandInvocation::new(
            "painter.shape.cornerDragBegin",
            json!({ "corner_idx": 0, "single_corner": true, "zoom": 1.0 }),
        ))?;
        s.execute(CommandInvocation::new(
            "painter.shape.cornerDragStep",
            json!({ "x": 90.0, "y": 90.0, "preview": true }),
        ))?;
        let cancel = s.execute(CommandInvocation::new("painter.shape.cornerDragCancel", json!({})))?;
        assert_eq!(cancel.data["cancelled"], json!(true));
        let r_after_cancel = {
            let doc = s.slot::<PainterDocumentSlot>()?.active_doc().ok_or("doc")?;
            let lid = doc.active_layer_id.ok_or("lid")?;
            match &doc.layer(lid).ok_or("layer")?.kind {
                LayerKind::Vector(d) => d.live_shape.as_ref().map_or(-1.0, |l| l.corner_radius),
                _ => -1.0,
            }
        };
        assert!(r_after_cancel.abs() < 1e-6);
        Ok(())
    }
}
