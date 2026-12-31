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
use crate::doc::{LayerKind, PainterDocumentSlot};
use crate::inline_text_handlers::{handle_inline_text_cancel, handle_inline_text_commit};
use crate::live_corner_handlers::handle_shape_corner_drag_cancel;
use crate::paint_handlers::handle_stroke_cancel;
use crate::path_edit_handlers::handle_path_move_node_cancel;
use crate::path_multi_ops::{
    handle_path_bend_cancel, handle_path_move_nodes_cancel, handle_path_transform_nodes_cancel,
};
use crate::selection_handlers::{handle_layer_move_cancel, handle_layer_move_end};
use crate::selection_outline_move::handle_select_outline_move_cancel;
use crate::tools::PainterTool;
use crate::transform_handlers::{handle_transform_cancel, handle_transform_commit};
use crate::vector_handlers::handle_pen_cancel;

fn cancel_transient_edit_sessions(session: &mut Session) -> Result<()> {
    let (has_stroke, has_sel_move, has_path_edit, has_corner, has_bend, has_multi, has_multi_tx) = {
        let ws = session.slot::<PainterState>()?;
        (
            ws.active_selection_brush.is_some()
                || ws.active_stroke.is_some()
                || ws.active_mask_stroke.is_some()
                || ws.active_layer_mask_stroke.is_some(),
            ws.active_selection_move.is_some(),
            ws.active_path_edit.is_some(),
            ws.active_live_corner.is_some(),
            ws.active_path_bend.is_some(),
            ws.active_multi_node_edit.is_some(),
            ws.active_multi_node_transform.is_some(),
        )
    };
    if session.slot::<crate::retouch::RetouchState>()?.active.is_some() {
        crate::retouch_handlers::handle_retouch_cancel(session, &json!({}))?;
    }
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
    if has_multi_tx {
        let _ = handle_path_transform_nodes_cancel(session, &json!({}));
    }
    Ok(())
}

/// Cleans up any active canvas session before switching to `next_tool`.
///
/// Auto-commits completed interactive sessions (`Transform`, `InlineText`, `SelectionFloat`)
/// and cleanly cancels/clears unfinished drafts (`Pen`, `Crop`, path/node drags, strokes)
/// so two tools never leave overlapping sessions active on the canvas.
pub(crate) fn cleanup_sessions_on_tool_switch(session: &mut Session, next_tool: PainterTool) -> Result<()> {
    let (_prev_tool, has_transform, has_inline_text, has_pen, has_move) = {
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
    } else if matches!(
        id,
        "engine.history.undo"
            | "engine.history.redo"
            | "painter.history.jump"
            | "painter.stroke.begin"
            | "painter.retouch.begin"
    ) {
        cancel_transient_edit_sessions(session)?;
        let (has_transform, has_inline_text, has_pen, is_history_nav) = {
            let ws = session.slot::<PainterState>()?;
            (
                ws.active_transform.is_some(),
                ws.active_inline_text.is_some(),
                ws.active_pen.is_some(),
                matches!(id, "engine.history.undo" | "engine.history.redo" | "painter.history.jump"),
            )
        };
        if has_transform {
            handle_transform_cancel(session, &json!({}))?;
        }
        if is_history_nav {
            if has_inline_text {
                let _ = handle_inline_text_cancel(session, &json!({}));
            }
            if has_pen {
                let _ = handle_pen_cancel(session, &json!({}));
            }
            if let Ok(ws) = session.slot_mut::<PainterState>() {
                ws.active_transform_batch_preview = None;
                ws.color_picker_preview = None;
            }
        }
    }

    let ws = session.slot::<PainterState>()?;
    if ws.active_move.is_none() {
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
                | "painter.pen.begin"
                | "painter.pen.addPoint"
                | "painter.text.inline.begin"
                | "painter.path.moveNodeBegin"
                | "painter.doc.export"
                | "engine.history.undo"
                | "engine.history.redo"
                | "painter.history.jump"
        );
    if !changes_document {
        return Ok(());
    }

    if let Some(mv) = ws.active_move.as_ref()
        && id != "painter.layer.moveEnd"
        && id != "painter.layer.moveCancel"
    {
        if matches!(id, "engine.history.undo" | "engine.history.redo" | "painter.history.jump")
            || (mv.last_ix == 0 && mv.last_iy == 0)
        {
            handle_layer_move_cancel(session, &json!({}))?;
        } else {
            handle_layer_move_end(session, &json!({}))?;
        }
    }
    Ok(())
}

fn collect_valid_nodes_rec(layers: &[crate::doc::LayerNode], out: &mut Vec<(u64, usize, usize)>) {
    for layer in layers {
        match &layer.kind {
            LayerKind::Vector(v) => {
                for (si, sub) in v.path.subpaths.iter().enumerate() {
                    out.push((layer.id, si, sub.knots.len()));
                }
            }
            LayerKind::Blend(b) => {
                if let Some(spine) = b.spec.spine.as_ref() {
                    for (si, sub) in spine.subpaths.iter().enumerate() {
                        out.push((layer.id, si, sub.knots.len()));
                    }
                }
            }
            LayerKind::Group { children, .. } => collect_valid_nodes_rec(children, out),
            _ => {}
        }
    }
}

/// Sanitizes non-undoable [`PainterState`] references immediately after `Session::undo()` or
/// `Session::redo()` restores document snapshots, preventing stale dirty rects and dangling
/// path/node/crop references.
pub(crate) fn sanitize_after_history(session: &mut Session) {
    let valid_doc_ids: Vec<u64> = session
        .slot::<PainterDocumentSlot>()
        .ok()
        .map(|s| s.documents.iter().map(|d| d.id).collect())
        .unwrap_or_default();
    let valid_nodes: Vec<(u64, usize, usize)> = session
        .slot::<PainterDocumentSlot>()
        .ok()
        .and_then(|s| s.active_doc())
        .map(|doc| {
            let mut out = Vec::new();
            collect_valid_nodes_rec(&doc.layers, &mut out);
            out
        })
        .unwrap_or_default();

    let Ok(ws) = session.slot_mut::<PainterState>() else {
        return;
    };
    ws.last_dirty_doc_id = 0;
    ws.last_dirty_revision = 0;
    ws.last_dirty_rect = None;
    ws.hovered_path_segment = None;
    ws.color_picker_preview = None;
    ws.active_transform_batch_preview = None;
    if ws.crop_rect_doc_id.is_some_and(|id| !valid_doc_ids.contains(&id)) {
        ws.crop_rect = None;
        ws.crop_rect_doc_id = None;
    }
    let node_valid = |n: &crate::tools::SelectedPathNode| {
        valid_nodes.iter().any(|&(lid, si, len)| lid == n.layer_id && si == n.subpath_idx && n.knot_idx < len)
    };
    ws.selected_path_nodes.retain(node_valid);
    if ws.selected_path_node.as_ref().is_some_and(|n| !node_valid(n)) {
        ws.selected_path_node = ws.selected_path_nodes.first().copied();
    }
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
    fn doc_new_from_clipboard_clears_active_transform() -> Result<()> {
        let mut s = setup_session()?;
        let rgba = vec![255u8; 4 * 4 * 4];
        s.execute(CommandInvocation::new("painter.clipboard.set", json!({ "width": 4, "height": 4, "rgba": rgba })))?;
        s.execute(CommandInvocation::new("painter.transform.begin", json!({ "mode": "free_transform" })))?;
        assert!(s.slot::<PainterState>()?.active_transform.is_some());
        s.execute(CommandInvocation::new("painter.doc.newFromClipboard", json!({})))?;
        assert!(s.slot::<PainterState>()?.active_transform.is_none());
        Ok(())
    }

    #[test]
    fn undo_redo_and_history_jump_sanitize_state_and_keep_revisions_unique() -> Result<()> {
        let mut s = setup_session()?;
        let shape_out = s.execute(CommandInvocation::new(
            "painter.shape.create",
            json!({ "kind": "rectangle", "x0": 10.0, "y0": 10.0, "x1": 60.0, "y1": 60.0 }),
        ))?;
        let shape_id = shape_out.data["layer_id"].as_u64().unwrap_or(0);
        s.execute(CommandInvocation::new(
            "painter.path.selectNode",
            json!({ "layer_id": shape_id, "subpath_idx": 0, "knot_idx": 0 }),
        ))?;
        assert!(s.slot::<PainterState>()?.selected_path_node.is_some());

        // Branch A edit
        s.execute(CommandInvocation::new("painter.transform.each", json!({ "rotation_deg": 90.0 })))?;
        let rev_a = s.slot::<crate::doc::PainterDocumentSlot>()?.active_doc().map_or(0, |d| d.revision);
        assert!(s.slot::<PainterState>()?.last_dirty_rect.is_some());

        // Undo clears stale dirty rect and restores previous revision
        s.execute(CommandInvocation::new("engine.history.undo", json!({})))?;
        assert!(s.slot::<PainterState>()?.last_dirty_rect.is_none());

        // Branch B edit MUST get a brand-new monotonic revision != rev_a (zero GPU/cache collision)
        s.execute(CommandInvocation::new("painter.transform.each", json!({ "flip_h": true })))?;
        let rev_b = s.slot::<crate::doc::PainterDocumentSlot>()?.active_doc().map_or(0, |d| d.revision);
        assert_ne!(rev_a, rev_b, "Undo -> new edit must never collide with undone doc.revision");

        // Undo past shape creation prunes dangling selected_path_nodes
        s.execute(CommandInvocation::new("engine.history.undo", json!({})))?;
        s.execute(CommandInvocation::new("engine.history.undo", json!({})))?;
        assert!(s.slot::<PainterState>()?.selected_path_node.is_none());
        assert!(s.slot::<PainterState>()?.selected_path_nodes.is_empty());

        // History jump while Transform & Pen are active cancels them cleanly before jumping
        s.execute(CommandInvocation::new("painter.transform.begin", json!({ "mode": "free_transform" })))?;
        assert!(s.slot::<PainterState>()?.active_transform.is_some());
        s.execute(CommandInvocation::new("painter.history.jump", json!({ "index": 1 })))?;
        assert!(s.slot::<PainterState>()?.active_transform.is_none());
        assert!(s.slot::<PainterState>()?.last_dirty_rect.is_none());

        // Empty inline text commit does not push a bogus history entry
        let hist_before = s.history_entries().len();
        s.execute(CommandInvocation::new("painter.text.inline.begin", json!({ "x": 20.0, "y": 20.0 })))?;
        s.execute(CommandInvocation::new("painter.text.inline.commit", json!({ "body": "   " })))?;
        assert_eq!(s.history_entries().len(), hist_before);
        Ok(())
    }
}
