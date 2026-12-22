//! Command handlers for `Repeat Last Transform`, `Transform Each`, and `Step and Repeat` (`L2`, zero GUI).

use photon_painter_engine_core::{CommandInvocation, EngineError, Result, Session};
use photon_painter_engine_ui::{DialogChoice, DialogFieldKind, DialogFieldSpec};
use serde_json::{Value, json};

use crate::doc::PainterDocumentSlot;
use crate::geom::PixelRect;
use crate::layer_ops::duplicate_layer;
use crate::tools::PainterState;
use crate::transform::{
    TransformAnchor, TransformOperation, TransformResample, any_layer_locked, apply_affine_to_layer_node,
    collect_top_selected_layer_ids, compute_layer_bounds,
};

fn invalid(command: &str, msg: impl Into<String>) -> EngineError {
    EngineError::InvalidParams { command: command.to_string(), message: msg.into() }
}

fn parse_finite_f64(args: &Value, key: &str, default: f64, command: &str) -> Result<f64> {
    let Some(val) = args.get(key) else {
        return Ok(default);
    };
    let n = val
        .as_f64()
        .or_else(|| val.as_str().and_then(|s| s.trim().parse::<f64>().ok()))
        .ok_or_else(|| invalid(command, format!("`{key}` must be a number")))?;
    if !n.is_finite() {
        return Err(invalid(command, format!("`{key}` must be finite")));
    }
    Ok(n)
}

fn parse_bool_arg(args: &Value, key: &str, default: bool, command: &str) -> Result<bool> {
    let Some(val) = args.get(key) else {
        return Ok(default);
    };
    val.as_bool().ok_or_else(|| invalid(command, format!("`{key}` must be a boolean")))
}

pub(crate) fn parse_transform_operation(args: &Value, command: &str) -> Result<(TransformOperation, bool)> {
    let tx = parse_finite_f64(args, "tx", 0.0, command)?;
    let ty = parse_finite_f64(args, "ty", 0.0, command)?;
    let scale_x_pct = parse_finite_f64(args, "scale_x", 100.0, command)?;
    let scale_y_pct = parse_finite_f64(args, "scale_y", 100.0, command)?;
    let rotation_deg = parse_finite_f64(args, "rotation_deg", 0.0, command)?;
    let skew_x_deg = parse_finite_f64(args, "skew_x_deg", 0.0, command)?;
    let skew_y_deg = parse_finite_f64(args, "skew_y_deg", 0.0, command)?;
    let flip_h = parse_bool_arg(args, "flip_h", false, command)?;
    let flip_v = parse_bool_arg(args, "flip_v", false, command)?;
    let duplicate = parse_bool_arg(args, "duplicate", false, command)?;
    let anchor = match args.get("anchor") {
        None => TransformAnchor::Center,
        Some(v) => {
            let raw = v.as_str().ok_or_else(|| invalid(command, "`anchor` must be a string"))?;
            TransformAnchor::from_id(raw).ok_or_else(|| invalid(command, format!("unknown anchor `{raw}`")))?
        }
    };
    let resample = match args.get("resample") {
        None => TransformResample::Bilinear,
        Some(v) => {
            let raw = v.as_str().ok_or_else(|| invalid(command, "`resample` must be a string"))?;
            TransformResample::from_id(raw).ok_or_else(|| invalid(command, format!("unknown resample `{raw}`")))?
        }
    };
    let op = TransformOperation {
        tx,
        ty,
        scale_x: scale_x_pct / 100.0,
        scale_y: scale_y_pct / 100.0,
        rotation_deg,
        skew_x_deg,
        skew_y_deg,
        flip_h,
        flip_v,
        anchor,
        resample,
        with_copy: duplicate,
    };
    op.validate().map_err(|m| invalid(command, m))?;
    Ok((op, duplicate))
}

pub(crate) fn anchor_dialog_grid() -> Box<[DialogChoice; 9]> {
    let mut iter = TransformAnchor::ALL
        .iter()
        .map(|a| DialogChoice { value: a.id().to_string(), label: format!("painter.transform.anchor.{}", a.id()) });
    Box::new(std::array::from_fn(|_| {
        iter.next().unwrap_or_else(|| DialogChoice {
            value: "center".to_string(),
            label: "painter.transform.anchor.center".to_string(),
        })
    }))
}

fn apply_op_per_object(session: &mut Session, op: TransformOperation, duplicate: bool) -> Result<Value> {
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
                let pivot = op.anchor.point_in_bounds(*src_bounds);
                let params = op.to_params(pivot);
                if let Some(layer) = doc.layer_mut(new_id) {
                    apply_affine_to_layer_node(layer, &params, *src_bounds, doc_size, dpi, fonts_loaded);
                }
                applied_ids.push(new_id);
            }
            doc.active_layer_id = applied_ids.first().copied();
            doc.move_layer_selection = if applied_ids.len() > 1 { applied_ids.clone() } else { Vec::new() };
        } else {
            for (id, src_bounds) in &valid_targets {
                let pivot = op.anchor.point_in_bounds(*src_bounds);
                let params = op.to_params(pivot);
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
    if !op.is_identity() {
        ws.last_transform_op = Some(TransformOperation { with_copy: duplicate, ..op });
    }

    Ok(json!({
        "layer_ids": applied_ids,
        "count": applied_ids.len(),
        "duplicate": duplicate,
        "tx": op.tx,
        "ty": op.ty,
        "scale_x": op.scale_x,
        "scale_y": op.scale_y,
        "rotation_deg": op.rotation_deg,
    }))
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
    apply_op_per_object(session, last_op, duplicate)
}

/// Applies the same affine operation independently to each selected layer around its own pivot (1 Undo step).
pub fn handle_transform_each(session: &mut Session, args: &Value) -> Result<Value> {
    let (op, duplicate) = parse_transform_operation(args, "painter.transform.each")?;
    apply_op_per_object(session, op, duplicate)
}

/// Opens the shared `Transform Each` dialog (`ui.dialog.open`).
pub fn handle_dialog_transform_each(session: &mut Session, _args: &Value) -> Result<Value> {
    let num = |key: &str, label: &str, lkey: &str, min: f64, max: f64, step: f64| DialogFieldSpec {
        key: key.to_string(),
        label: label.to_string(),
        label_key: Some(lkey.to_string()),
        kind: DialogFieldKind::Number { min, max, step },
        disabled: false,
    };
    let field_specs = vec![
        num("tx", "Move X (px)", "painter.dialog.transform.tx", -2000.0, 2000.0, 1.0),
        num("ty", "Move Y (px)", "painter.dialog.transform.ty", -2000.0, 2000.0, 1.0),
        num("scale_x", "Scale X (%)", "painter.dialog.transform.scale_x", 1.0, 1000.0, 5.0),
        num("scale_y", "Scale Y (%)", "painter.dialog.transform.scale_y", 1.0, 1000.0, 5.0),
        num("rotation_deg", "Rotation (°)", "painter.dialog.transform.rotation", -360.0, 360.0, 5.0),
        num("skew_x_deg", "Skew X (°)", "painter.dialog.transform.skew_x", -85.0, 85.0, 1.0),
        num("skew_y_deg", "Skew Y (°)", "painter.dialog.transform.skew_y", -85.0, 85.0, 1.0),
        DialogFieldSpec {
            key: "anchor".to_string(),
            label: "Anchor".to_string(),
            label_key: Some("painter.dialog.transform.anchor".to_string()),
            kind: DialogFieldKind::AnchorGrid { options: anchor_dialog_grid() },
            disabled: false,
        },
        DialogFieldSpec {
            key: "flip_h".to_string(),
            label: "Flip Horizontal".to_string(),
            label_key: Some("painter.dialog.transform.flip_h".to_string()),
            kind: DialogFieldKind::Toggle,
            disabled: false,
        },
        DialogFieldSpec {
            key: "flip_v".to_string(),
            label: "Flip Vertical".to_string(),
            label_key: Some("painter.dialog.transform.flip_v".to_string()),
            kind: DialogFieldKind::Toggle,
            disabled: false,
        },
        DialogFieldSpec {
            key: "duplicate".to_string(),
            label: "Transform Copy".to_string(),
            label_key: Some("painter.dialog.transform.duplicate".to_string()),
            kind: DialogFieldKind::Toggle,
            disabled: false,
        },
    ];
    let open_args = json!({
        "kind": "painter.transform.each",
        "title": "Transform Each",
        "title_key": "painter.menu.edit.transform_each",
        "confirm_command": "painter.transform.each",
        "fields": {
            "tx": 0.0,
            "ty": 0.0,
            "scale_x": 100.0,
            "scale_y": 100.0,
            "rotation_deg": 0.0,
            "skew_x_deg": 0.0,
            "skew_y_deg": 0.0,
            "anchor": "center",
            "flip_h": false,
            "flip_v": false,
            "duplicate": false,
        },
        "field_specs": field_specs,
    });
    session.execute(CommandInvocation::new("ui.dialog.open", open_args)).map(|o| o.data)
}
