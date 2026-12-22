//! Command handlers for `Repeat Last Transform`, `Transform Each`, and `Step and Repeat` (`L2`, zero GUI).

use photon_painter_engine_core::{EngineError, Result, Session};
use serde_json::{Value, json};

use crate::doc::PainterDocumentSlot;
use crate::geom::PixelRect;
use crate::layer_ops::duplicate_layer;
use crate::tools::PainterState;
use crate::transform::{
    TransformOperation, any_layer_locked, apply_affine_to_layer_node, collect_top_selected_layer_ids,
    compute_layer_bounds,
};

fn invalid(command: &str, msg: impl Into<String>) -> EngineError {
    EngineError::InvalidParams { command: command.to_string(), message: msg.into() }
}

/// Repeats the most recent [`TransformOperation`] in-place or on duplicated copies (1 Undo step).
pub fn handle_transform_repeat(session: &mut Session, args: &Value) -> Result<Value> {
    let last_op = session
        .slot::<PainterState>()?
        .last_transform_op
        .ok_or_else(|| EngineError::Failed("no previous transform operation to repeat".to_string()))?;
    last_op.validate().map_err(|m| invalid("painter.transform.repeat", m))?;

    let duplicate = match args.get("duplicate") {
        None => last_op.with_copy,
        Some(v) => v.as_bool().ok_or_else(|| invalid("painter.transform.repeat", "`duplicate` must be a boolean"))?,
    };

    let (doc_id, rev, doc_bounds, applied_ids) = {
        let slot = session.slot_mut::<PainterDocumentSlot>()?;
        let fonts_loaded = slot.fonts.system_loaded;
        let doc = slot.active_doc_mut().ok_or_else(|| EngineError::Failed("no active document".to_string()))?;
        let doc_size = doc.size;
        let doc_bounds = PixelRect::from_size(doc_size);
        let dpi = doc.dpi;

        let target_ids = collect_top_selected_layer_ids(doc);
        if target_ids.is_empty() {
            return Err(EngineError::Failed("no active layer to transform".to_string()));
        }

        // Pre-validate every target before creating any duplicates so errors leave zero side effects.
        let mut valid_targets: Vec<(u64, [f64; 4])> = Vec::with_capacity(target_ids.len());
        for &id in &target_ids {
            let layer = doc.layer(id).ok_or_else(|| EngineError::Failed(format!("layer {id} not found")))?;
            if any_layer_locked(layer) {
                return Err(EngineError::Failed(format!("layer `{}` is locked", layer.name)));
            }
            let bounds = compute_layer_bounds(layer)
                .ok_or_else(|| EngineError::Failed(format!("layer `{}` is empty", layer.name)))?;
            valid_targets.push((id, bounds));
        }

        let mut applied_ids = Vec::with_capacity(valid_targets.len());
        if duplicate {
            for (src_id, src_bounds) in &valid_targets {
                let new_id = duplicate_layer(doc, *src_id).map_err(EngineError::Failed)?;
                let pivot = last_op.anchor.point_in_bounds(*src_bounds);
                let params = last_op.to_params(pivot);
                if let Some(layer) = doc.layer_mut(new_id) {
                    apply_affine_to_layer_node(layer, &params, *src_bounds, doc_size, dpi, fonts_loaded);
                }
                applied_ids.push(new_id);
            }
            doc.active_layer_id = applied_ids.first().copied();
            doc.move_layer_selection = if applied_ids.len() > 1 { applied_ids.clone() } else { Vec::new() };
        } else {
            for (id, src_bounds) in &valid_targets {
                let pivot = last_op.anchor.point_in_bounds(*src_bounds);
                let params = last_op.to_params(pivot);
                if let Some(layer) = doc.layer_mut(*id) {
                    apply_affine_to_layer_node(layer, &params, *src_bounds, doc_size, dpi, fonts_loaded);
                }
                applied_ids.push(*id);
            }
        }

        doc.touch();
        (doc.id, doc.revision, doc_bounds, applied_ids)
    };

    let ws = session.slot_mut::<PainterState>()?;
    ws.record_dirty(doc_id, rev, Some(doc_bounds));
    ws.last_transform_op = Some(TransformOperation { with_copy: duplicate, ..last_op });

    Ok(json!({
        "layer_ids": applied_ids,
        "count": applied_ids.len(),
        "duplicate": duplicate,
        "tx": last_op.tx,
        "ty": last_op.ty,
        "scale_x": last_op.scale_x,
        "scale_y": last_op.scale_y,
        "rotation_deg": last_op.rotation_deg,
    }))
}
