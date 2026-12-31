//! Selection-outline drag session (`painter.select.outlineMove*`, `L2`, zero GUI).
//!
//! Translates only the marching-ants [`SelectionMask`] outline without moving layer pixels.

use photon_painter_engine_core::{EngineError, Result, Session};
use serde_json::{Value, json};

use crate::doc::PainterDocumentSlot;
use crate::geom::PixelRect;
use crate::selection::SelectionMask;
use crate::sidebar_ops::{DEFAULT_SNAP_THRESHOLD_PX, snap_bbox_delta_to_guides};
use crate::tools::PainterState;

/// Live selection-outline drag session (without moving pixels).
#[derive(Clone, Debug, PartialEq)]
pub struct ActiveSelectionMove {
    pub doc_id: u64,
    pub start_selection: SelectionMask,
    pub start_bbox: Option<PixelRect>,
    pub start_revision: u64,
    pub start_dirty: bool,
    pub total_dx: f64,
    pub total_dy: f64,
    pub last_ix: i32,
    pub last_iy: i32,
    /// When `true`, `outlineMoveStep` only records the delta and `outlineMoveEnd` applies
    /// `SelectionMask::translated` once, keeping GPU marching ants offset-only during drags.
    pub deferred: bool,
}

fn invalid(cmd: &str, msg: impl Into<String>) -> EngineError {
    EngineError::InvalidParams { command: cmd.to_string(), message: msg.into() }
}

fn no_doc() -> EngineError {
    EngineError::Failed("no active document".to_string())
}

pub fn handle_select_outline_move_begin(session: &mut Session, args: &Value) -> Result<Value> {
    let preview = args.get("preview").and_then(Value::as_bool).unwrap_or(false);
    let _ = handle_select_outline_move_cancel(session, &json!({}));
    session.prepare_history_baseline();
    let mv = {
        let slot = session.slot::<PainterDocumentSlot>()?;
        let doc = slot.active_doc().ok_or_else(no_doc)?;
        let sel = doc
            .selection
            .as_ref()
            .filter(|s| !s.is_empty())
            .ok_or_else(|| EngineError::Failed("no active selection".to_string()))?;
        ActiveSelectionMove {
            doc_id: doc.id,
            start_selection: sel.clone(),
            start_bbox: sel.bounds(),
            start_revision: doc.revision,
            start_dirty: doc.dirty,
            total_dx: 0.0,
            total_dy: 0.0,
            last_ix: 0,
            last_iy: 0,
            deferred: false,
        }
    };
    let ws = session.slot_mut::<PainterState>()?;
    // Quick Mask renders its own rubylith overlay, so keep the CPU path live there.
    let deferred = preview && !ws.quick_mask;
    ws.active_selection_move = Some(ActiveSelectionMove { deferred, ..mv });
    Ok(json!({ "started": true, "deferred": deferred }))
}

pub fn handle_select_outline_move_step(session: &mut Session, args: &Value) -> Result<Value> {
    let dx = args.get("dx").and_then(Value::as_f64).unwrap_or(0.0);
    let dy = args.get("dy").and_then(Value::as_f64).unwrap_or(0.0);
    let absolute = args.get("absolute").and_then(Value::as_bool).unwrap_or(false);
    let (snap_active, mut mv) = {
        let ws = session.slot_mut::<PainterState>()?;
        let snap_active = ws.snap_enabled && ws.show_guides;
        let mv = ws
            .active_selection_move
            .take()
            .ok_or_else(|| invalid("painter.select.outlineMoveStep", "no active selection outline drag"))?;
        (snap_active, mv)
    };
    if absolute {
        mv.total_dx = dx;
        mv.total_dy = dy;
    } else {
        mv.total_dx += dx;
        mv.total_dy += dy;
    }
    let mut eff_dx = mv.total_dx;
    let mut eff_dy = mv.total_dy;
    let res = {
        let slot = session.slot_mut::<PainterDocumentSlot>()?;
        let doc = slot
            .active_doc_mut()
            .filter(|d| d.id == mv.doc_id)
            .ok_or_else(|| EngineError::Failed("selection move document closed".to_string()))?;
        if snap_active
            && !doc.guides.is_empty()
            && let Some(bbox) = mv.start_bbox
        {
            (eff_dx, eff_dy) = snap_bbox_delta_to_guides(bbox, eff_dx, eff_dy, &doc.guides, DEFAULT_SNAP_THRESHOLD_PX);
        }
        let ix = eff_dx.round() as i32;
        let iy = eff_dy.round() as i32;
        if ix != mv.last_ix || iy != mv.last_iy {
            if !mv.deferred {
                let next = mv.start_selection.translated(ix, iy, doc.size);
                doc.selection = (!next.is_empty()).then_some(next);
                doc.touch_selection();
            }
            mv.last_ix = ix;
            mv.last_iy = iy;
        }
        Ok(())
    };
    let ix = mv.last_ix;
    let iy = mv.last_iy;
    session.slot_mut::<PainterState>()?.active_selection_move = Some(mv);
    res?;
    Ok(json!({ "dx": ix, "dy": iy }))
}

pub fn handle_select_outline_move_end(session: &mut Session, _args: &Value) -> Result<Value> {
    let mv = session
        .slot_mut::<PainterState>()?
        .active_selection_move
        .take()
        .ok_or_else(|| EngineError::Failed("no active selection outline drag".to_string()))?;
    if mv.deferred && (mv.last_ix != 0 || mv.last_iy != 0) {
        let slot = session.slot_mut::<PainterDocumentSlot>()?;
        let doc = slot
            .active_doc_mut()
            .filter(|d| d.id == mv.doc_id)
            .ok_or_else(|| EngineError::Failed("selection move document closed".to_string()))?;
        let next = mv.start_selection.translated(mv.last_ix, mv.last_iy, doc.size);
        doc.selection = (!next.is_empty()).then_some(next);
        doc.touch_selection();
    }
    Ok(json!({ "dx": mv.last_ix, "dy": mv.last_iy }))
}

pub fn handle_select_outline_move_cancel(session: &mut Session, _args: &Value) -> Result<Value> {
    let ws = session.slot_mut::<PainterState>()?;
    let Some(mv) = ws.active_selection_move.take() else {
        return Ok(json!({ "cancelled": false }));
    };
    ws.last_dirty_doc_id = 0;
    ws.last_dirty_revision = 0;
    ws.last_dirty_rect = None;
    if let Ok(slot) = session.slot_mut::<PainterDocumentSlot>()
        && let Some(doc) = slot.active_doc_mut().filter(|d| d.id == mv.doc_id)
    {
        doc.selection = (!mv.start_selection.is_empty()).then_some(mv.start_selection);
        doc.revision = mv.start_revision;
        doc.dirty = mv.start_dirty;
        return Ok(json!({ "cancelled": true }));
    }
    Ok(json!({ "cancelled": false }))
}

pub fn handle_select_translate(session: &mut Session, args: &Value) -> Result<Value> {
    let dx = args.get("dx").and_then(Value::as_f64).unwrap_or(0.0).round() as i32;
    let dy = args.get("dy").and_then(Value::as_f64).unwrap_or(0.0).round() as i32;
    let slot = session.slot_mut::<PainterDocumentSlot>()?;
    let doc = slot.active_doc_mut().ok_or_else(no_doc)?;
    let Some(sel) = doc.selection.as_ref().filter(|s| !s.is_empty()) else {
        return Err(EngineError::Failed("no active selection".to_string()));
    };
    let next = sel.translated(dx, dy, doc.size);
    doc.selection = (!next.is_empty()).then_some(next);
    doc.touch_selection();
    Ok(json!({ "dx": dx, "dy": dy, "active": doc.selection.is_some() }))
}
