//! Shared canvas-session transaction boundaries for desktop, CLI, and MCP (`L2`, zero GUI).
//!
//! Enforces mutual exclusion across interactive sessions (`Transform`, `InlineText`, `Pen`,
//! `Crop`, `SelectionFloat`, `LayerMove`, `SelectionOutline`, `PathEdit`, `LiveCorner`,
//! `PathBend`, `MultiNodeEdit`, and active strokes) on tool switches, document switches,
//! session starts, and Undo/Redo.

use photon_painter_engine_core::registry::CommandSpec;
use photon_painter_engine_core::{Result, Session};
use serde_json::json;

use crate::PainterState;
use crate::float_selection::{commit_active_float, handle_select_float_cancel, handle_select_outline_move_cancel};
use crate::inline_text_handlers::handle_inline_text_commit;
use crate::live_corner_handlers::handle_shape_corner_drag_cancel;
use crate::paint_handlers::handle_stroke_cancel;
use crate::path_edit_handlers::handle_path_move_node_cancel;
use crate::path_multi_ops::{handle_path_bend_cancel, handle_path_move_nodes_cancel};
use crate::selection_handlers::{handle_layer_move_cancel, handle_layer_move_end};
use crate::tools::PainterTool;
use crate::transform_handlers::{handle_transform_cancel, handle_transform_commit};
use crate::vector_handlers::handle_pen_cancel;

fn cancel_transient_edit_sessions(session: &mut Session) -> Result<()> {
    let (has_stroke, has_sel_move, has_path_edit, has_corner, has_bend, has_multi) = {
        let ws = session.slot::<PainterState>()?;
        (
            ws.active_stroke.is_some() || ws.active_mask_stroke.is_some() || ws.active_layer_mask_stroke.is_some(),
            ws.active_selection_move.is_some(),
            ws.active_path_edit.is_some(),
            ws.active_live_corner.is_some(),
            ws.active_path_bend.is_some(),
            ws.active_multi_node_edit.is_some(),
        )
    };
    if has_stroke {
        let _ = handle_stroke_cancel(session, &json!({}));
    }
    if has_sel_move {
        let _ = handle_select_outline_move_cancel(session, &json!({}));
    }
    if has_path_edit {
        let _ = handle_path_move_node_cancel(session, &json!({}));
    }
    if has_corner {
        let _ = handle_shape_corner_drag_cancel(session, &json!({}));
    }
    if has_bend {
        let _ = handle_path_bend_cancel(session, &json!({}));
    }
    if has_multi {
        let _ = handle_path_move_nodes_cancel(session, &json!({}));
    }
    Ok(())
}

/// Cleans up any active canvas session before switching to `next_tool`.
///
/// Auto-commits completed interactive sessions (`Transform`, `InlineText`, `SelectionFloat`)
/// and cleanly cancels/clears unfinished drafts (`Pen`, `Crop`, path/node drags, strokes)
/// so two tools never leave overlapping sessions active on the canvas.
pub(crate) fn cleanup_sessions_on_tool_switch(session: &mut Session, next_tool: PainterTool) -> Result<()> {
    let (prev_tool, has_transform, has_inline_text, has_pen, has_move) = {
        let ws = session.slot::<PainterState>()?;
        (
            ws.active_tool,
            ws.active_transform.is_some(),
            ws.active_inline_text.is_some(),
            ws.active_pen.is_some(),
            ws.active_move.is_some(),
        )
    };

    if has_transform {
        handle_transform_commit(session, &json!({}))?;
    }
    if has_inline_text && next_tool != PainterTool::Type {
        let _ = handle_inline_text_commit(session, &json!({}));
    }
    if has_pen && !matches!(next_tool, PainterTool::Pen | PainterTool::CurvaturePen) {
        let _ = handle_pen_cancel(session, &json!({}));
    }
    if next_tool != PainterTool::Crop {
        let ws = session.slot_mut::<PainterState>()?;
        ws.crop_rect = None;
        ws.crop_rect_doc_id = None;
    }
    if prev_tool != next_tool
        && !matches!(
            next_tool,
            PainterTool::Move
                | PainterTool::Hand
                | PainterTool::Zoom
                | PainterTool::RotateView
                | PainterTool::Eyedropper
        )
    {
        commit_active_float(session)?;
    }
    if has_move {
        let _ = handle_layer_move_cancel(session, &json!({}));
    }
    cancel_transient_edit_sessions(session)?;
    Ok(())
}

pub(crate) fn finish_previous_move(session: &mut Session, command: &CommandSpec) -> Result<()> {
    let id = command.id;
    let is_doc_switch = matches!(
        id,
        "painter.doc.close"
            | "painter.doc.closeOthers"
            | "painter.doc.closeRight"
            | "painter.doc.closeSaved"
            | "painter.doc.closeAll"
            | "painter.doc.open"
            | "painter.doc.new"
            | "painter.doc.newFromClipboard"
            | "painter.newDocDialog.confirm"
            | "painter.doc.select"
            | "painter.doc.openSplash"
    );

    // Enforce mutual exclusion when switching documents, starting Transform, or running Undo/Redo.
    if is_doc_switch {
        let (has_transform, has_inline_text, has_pen) = {
            let ws = session.slot::<PainterState>()?;
            (ws.active_transform.is_some(), ws.active_inline_text.is_some(), ws.active_pen.is_some())
        };
        if has_transform {
            let _ = handle_transform_commit(session, &json!({}));
        }
        if has_inline_text {
            let _ = handle_inline_text_commit(session, &json!({}));
        }
        if has_pen {
            let _ = handle_pen_cancel(session, &json!({}));
        }
        {
            let ws = session.slot_mut::<PainterState>()?;
            ws.crop_rect = None;
            ws.crop_rect_doc_id = None;
        }
        cancel_transient_edit_sessions(session)?;
    } else if id == "painter.transform.begin" {
        let (has_inline_text, has_pen) = {
            let ws = session.slot::<PainterState>()?;
            (ws.active_inline_text.is_some(), ws.active_pen.is_some())
        };
        if has_inline_text {
            let _ = handle_inline_text_commit(session, &json!({}));
        }
        if has_pen {
            let _ = handle_pen_cancel(session, &json!({}));
        }
        {
            let ws = session.slot_mut::<PainterState>()?;
            ws.crop_rect = None;
            ws.crop_rect_doc_id = None;
        }
        cancel_transient_edit_sessions(session)?;
    } else if matches!(id, "engine.history.undo" | "engine.history.redo")
        && session.slot::<PainterState>()?.active_transform.is_some()
    {
        let _ = handle_transform_cancel(session, &json!({}));
    }

    let ws = session.slot::<PainterState>()?;
    if ws.active_float.is_none() && ws.active_move.is_none() {
        return Ok(());
    }
    // Live vector style edits keep a floating vector object alive so toolbar tweaks apply in place;
    // `painter.select.delete` handles deleting the floating piece itself without erasing the layer below;
    // `painter.edit.copy` / `painter.edit.cut` operate directly on the floating piece.
    if ws.active_move.is_none()
        && matches!(
            id,
            "painter.shape.set"
                | "painter.shape.updateLive"
                | "painter.shape.swapFillStroke"
                | "painter.shape.recolor"
                | "painter.shape.setGradient"
                | "painter.select.delete"
                | "painter.edit.copy"
                | "painter.edit.cut"
        )
    {
        return Ok(());
    }
    let changes_document = command.undoable
        || is_doc_switch
        || matches!(
            id,
            "painter.stroke.begin"
                | "painter.retouch.begin"
                | "painter.transform.begin"
                | "painter.layer.moveBegin"
                | "painter.select.outlineMoveBegin"
                | "painter.select.float"
                | "painter.pen.begin"
                | "painter.pen.addPoint"
                | "painter.text.inline.begin"
                | "painter.path.moveNodeBegin"
                | "painter.doc.export"
                | "engine.history.undo"
                | "engine.history.redo"
        );
    if !changes_document {
        return Ok(());
    }

    if let Some(mv) = ws.active_move.as_ref()
        && id != "painter.layer.moveEnd"
        && id != "painter.layer.moveCancel"
    {
        if id == "engine.history.undo" || id == "engine.history.redo" || (mv.last_ix == 0 && mv.last_iy == 0) {
            handle_layer_move_cancel(session, &json!({}))?;
        } else {
            handle_layer_move_end(session, &json!({}))?;
        }
    }
    match id {
        "engine.history.redo" => {
            handle_select_float_cancel(session, &json!({}))?;
        }
        "painter.select.drop" | "painter.select.float" | "painter.transform.begin" => {}
        _ => commit_active_float(session)?,
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use photon_painter_engine_core::{CommandInvocation, Install, Result, Session};
    use serde_json::json;

    use crate::tools::{PainterState, PainterTool};

    fn setup_session() -> Result<Session> {
        let mut install = Install::default();
        photon_painter_engine_ui::register(&mut install);
        crate::register(&mut install);
        let mut s = Session::from_install(install);
        s.execute(CommandInvocation::new("painter.doc.new", json!({ "width": 120, "height": 120 })))?;
        s.execute(CommandInvocation::new("painter.layer.add", json!({ "name": "Paint" })))?;
        s.execute(CommandInvocation::new(
            "painter.select.rect",
            json!({ "x": 10, "y": 10, "width": 40, "height": 40 }),
        ))?;
        s.execute(CommandInvocation::new("painter.edit.fill", json!({ "color": "#ff0000" })))?;
        s.execute(CommandInvocation::new("painter.select.deselect", json!({})))?;
        Ok(s)
    }

    #[test]
    fn tool_switch_auto_commits_transform_and_clears_crop_and_pen_sessions() -> Result<()> {
        let mut s = setup_session()?;

        // 1. Active Transform -> switching to Brush auto-commits Transform cleanly.
        s.execute(CommandInvocation::new("painter.transform.begin", json!({ "mode": "free_transform" })))?;
        s.execute(CommandInvocation::new("painter.transform.update", json!({ "tx": 20.0, "ty": 10.0 })))?;
        assert!(s.slot::<PainterState>()?.active_transform.is_some());
        s.execute(CommandInvocation::new("painter.tool.select", json!({ "tool": "brush" })))?;
        assert!(s.slot::<PainterState>()?.active_transform.is_none());
        assert_eq!(s.slot::<PainterState>()?.active_tool, PainterTool::Brush);

        // 2. Active Crop rect -> switching to Move clears engine crop_rect.
        s.execute(CommandInvocation::new("painter.tool.select", json!({ "tool": "crop" })))?;
        s.execute(CommandInvocation::new("painter.crop.set", json!({ "rect": [5, 5, 80, 80] })))?;
        assert!(s.slot::<PainterState>()?.crop_rect.is_some());
        s.execute(CommandInvocation::new("painter.tool.select", json!({ "tool": "move" })))?;
        assert!(s.slot::<PainterState>()?.crop_rect.is_none());

        // 3. Active Pen path -> switching to Marquee cancels active_pen cleanly.
        s.execute(CommandInvocation::new("painter.tool.select", json!({ "tool": "pen" })))?;
        s.execute(CommandInvocation::new("painter.pen.addPoint", json!({ "x": 10.0, "y": 10.0 })))?;
        s.execute(CommandInvocation::new("painter.pen.addPoint", json!({ "x": 50.0, "y": 50.0 })))?;
        assert!(s.slot::<PainterState>()?.active_pen.is_some());
        s.execute(CommandInvocation::new("painter.tool.select", json!({ "tool": "marquee_rect" })))?;
        assert!(s.slot::<PainterState>()?.active_pen.is_none());
        Ok(())
    }

    #[test]
    fn doc_switch_and_undo_clean_up_active_transform() -> Result<()> {
        let mut s = setup_session()?;
        s.execute(CommandInvocation::new("painter.transform.begin", json!({ "mode": "free_transform" })))?;
        s.execute(CommandInvocation::new("painter.transform.update", json!({ "tx": 15.0 })))?;
        assert!(s.slot::<PainterState>()?.active_transform.is_some());
        // Undo cancels active transform cleanly instead of leaving a dangling preview.
        s.execute(CommandInvocation::new("engine.history.undo", json!({})))?;
        assert!(s.slot::<PainterState>()?.active_transform.is_none());

        // Starting another transform and opening/selecting a second doc commits it cleanly.
        s.execute(CommandInvocation::new("painter.transform.begin", json!({ "mode": "free_transform" })))?;
        s.execute(CommandInvocation::new("painter.transform.update", json!({ "tx": 12.0 })))?;
        let d2 = s.execute(CommandInvocation::new("painter.doc.new", json!({ "width": 64, "height": 64 })))?;
        let d2_id = d2.data["id"].as_u64().or_else(|| d2.data["doc_id"].as_u64()).unwrap_or(2);
        s.execute(CommandInvocation::new("painter.doc.select", json!({ "id": d2_id })))?;
        assert!(s.slot::<PainterState>()?.active_transform.is_none());
        Ok(())
    }

    #[test]
    fn doc_new_and_new_from_clipboard_commit_active_float_and_transform() -> Result<()> {
        let mut s = setup_session()?;
        s.execute(CommandInvocation::new(
            "painter.select.rect",
            json!({ "x": 10, "y": 10, "width": 20, "height": 20 }),
        ))?;
        s.execute(CommandInvocation::new("painter.select.float", json!({ "dx": 5, "dy": 5 })))?;
        assert!(s.slot::<PainterState>()?.active_float.is_some());

        // Creating a blank new doc must drop/clear active_float from the previous doc.
        s.execute(CommandInvocation::new("painter.doc.new", json!({ "width": 48, "height": 48 })))?;
        assert!(s.slot::<PainterState>()?.active_float.is_none());

        // Prepare clipboard and float again, then create doc from clipboard.
        let rgba = vec![255u8; 4 * 4 * 4];
        s.execute(CommandInvocation::new("painter.clipboard.set", json!({ "width": 4, "height": 4, "rgba": rgba })))?;
        s.execute(CommandInvocation::new("painter.transform.begin", json!({ "mode": "free_transform" })))?;
        assert!(s.slot::<PainterState>()?.active_transform.is_some());
        s.execute(CommandInvocation::new("painter.doc.newFromClipboard", json!({})))?;
        assert!(s.slot::<PainterState>()?.active_transform.is_none());
        Ok(())
    }

    #[test]
    fn floating_shape_survives_transform_navigation_copy_and_commits_on_deselect() -> Result<()> {
        let mut s = setup_session()?;
        // Paint solid blue background across the whole active raster layer.
        {
            let slot = s.slot_mut::<crate::doc::PainterDocumentSlot>()?;
            let doc = slot
                .active_doc_mut()
                .ok_or_else(|| photon_painter_engine_core::EngineError::Failed("no doc".into()))?;
            let lid = doc
                .active_layer_id
                .ok_or_else(|| photon_painter_engine_core::EngineError::Failed("no layer".into()))?;
            if let Some(layer) = doc.layer_mut(lid) {
                layer.kind = crate::doc::LayerKind::Raster(crate::surface::TiledSurface::solid_rect(
                    crate::geom::PixelRect::new(0, 0, 120, 120),
                    photon_painter_engine_ui::Rgba8::rgb(0, 0, 255),
                ));
            }
        }

        // Draw a red rectangle shape onto the raster layer -> creates an inserted FloatingSelection.
        s.execute(CommandInvocation::new(
            "painter.shape.create",
            json!({
                "kind": "rectangle",
                "x0": 10.0,
                "y0": 10.0,
                "x1": 30.0,
                "y1": 30.0,
                "fill_enabled": true,
                "fill_color": [255, 0, 0, 255],
                "stroke_enabled": false,
                "target_mode": "auto",
            }),
        ))?;
        assert!(s.slot::<PainterState>()?.active_float.as_ref().is_some_and(|f| f.is_inserted_piece()));

        // Transform the floating shape by translating +40px right: must NOT punch a hole in blue bg
        // and must remain floating after transform.commit!
        s.execute(CommandInvocation::new("painter.transform.begin", json!({ "mode": "free_transform" })))?;
        s.execute(CommandInvocation::new("painter.transform.update", json!({ "tx": 40.0, "ty": 0.0 })))?;
        s.execute(CommandInvocation::new("painter.transform.commit", json!({})))?;
        assert!(s.slot::<PainterState>()?.active_float.is_some(), "transform.commit must keep active_float alive");

        {
            let docs = s.slot::<crate::doc::PainterDocumentSlot>()?;
            let doc =
                docs.active_doc().ok_or_else(|| photon_painter_engine_core::EngineError::Failed("no doc".into()))?;
            let crate::doc::LayerKind::Raster(surf) = &doc
                .active_layer()
                .ok_or_else(|| photon_painter_engine_core::EngineError::Failed("no layer".into()))?
                .kind
            else {
                return Err(photon_painter_engine_core::EngineError::Failed("expected raster".into()));
            };
            // Original shape spot (20, 20) must still be untouched blue, NOT punched transparent!
            assert_eq!(surf.read_pixel(20, 20), [0, 0, 255, 255]);
            // Transformed shape spot (60, 20) must be red.
            assert_eq!(surf.read_pixel(60, 20), [255, 0, 0, 255]);
        }

        // Cancel a subsequent transform -> active_float must be restored intact.
        s.execute(CommandInvocation::new("painter.transform.begin", json!({ "mode": "free_transform" })))?;
        s.execute(CommandInvocation::new("painter.transform.update", json!({ "tx": 0.0, "ty": 30.0 })))?;
        s.execute(CommandInvocation::new("painter.transform.cancel", json!({})))?;
        assert!(s.slot::<PainterState>()?.active_float.is_some(), "transform.cancel must restore active_float");

        // Switching to navigation / sampling tools must keep active_float alive.
        for tool in ["hand", "zoom", "rotate_view", "eyedropper", "move"] {
            s.execute(CommandInvocation::new("painter.tool.select", json!({ "tool": tool })))?;
            assert!(
                s.slot::<PainterState>()?.active_float.is_some(),
                "switching to `{tool}` must not flatten active_float"
            );
        }

        // Copy reads directly from the floating piece without flattening it.
        let copy_res = s.execute(CommandInvocation::new("painter.edit.copy", json!({})))?;
        assert!(copy_res.data["width"].as_u64().unwrap_or(0) >= 18);
        assert!(s.slot::<PainterState>()?.active_float.is_some());

        // Deselect finally commits/flattens the floating piece into the raster layer.
        s.execute(CommandInvocation::new("painter.select.deselect", json!({})))?;
        assert!(s.slot::<PainterState>()?.active_float.is_none());
        Ok(())
    }

    #[test]
    fn edit_cut_on_floating_shape_removes_piece_without_punching_layer_below() -> Result<()> {
        let mut s = setup_session()?;
        {
            let slot = s.slot_mut::<crate::doc::PainterDocumentSlot>()?;
            let doc = slot
                .active_doc_mut()
                .ok_or_else(|| photon_painter_engine_core::EngineError::Failed("no doc".into()))?;
            let lid = doc
                .active_layer_id
                .ok_or_else(|| photon_painter_engine_core::EngineError::Failed("no layer".into()))?;
            if let Some(layer) = doc.layer_mut(lid) {
                layer.kind = crate::doc::LayerKind::Raster(crate::surface::TiledSurface::solid_rect(
                    crate::geom::PixelRect::new(0, 0, 120, 120),
                    photon_painter_engine_ui::Rgba8::rgb(0, 255, 0),
                ));
            }
        }

        s.execute(CommandInvocation::new(
            "painter.shape.create",
            json!({
                "kind": "rectangle",
                "x0": 15.0,
                "y0": 15.0,
                "x1": 35.0,
                "y1": 35.0,
                "fill_enabled": true,
                "fill_color": [255, 0, 0, 255],
                "stroke_enabled": false,
                "target_mode": "auto",
            }),
        ))?;
        assert!(s.slot::<PainterState>()?.active_float.is_some());

        s.execute(CommandInvocation::new("painter.edit.cut", json!({})))?;
        assert!(s.slot::<PainterState>()?.active_float.is_none());
        assert!(s.slot::<PainterState>()?.clipboard.is_some());

        let docs = s.slot::<crate::doc::PainterDocumentSlot>()?;
        let doc = docs.active_doc().ok_or_else(|| photon_painter_engine_core::EngineError::Failed("no doc".into()))?;
        let crate::doc::LayerKind::Raster(surf) =
            &doc.active_layer().ok_or_else(|| photon_painter_engine_core::EngineError::Failed("no layer".into()))?.kind
        else {
            return Err(photon_painter_engine_core::EngineError::Failed("expected raster".into()));
        };
        assert_eq!(surf.read_pixel(25, 25), [0, 255, 0, 255], "cut on floating shape must restore green layer below");
        Ok(())
    }
}
