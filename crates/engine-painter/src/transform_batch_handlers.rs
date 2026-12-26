//! Command handlers for `Repeat Last Transform`, `Transform Each`, and `Step and Repeat` (`L2`, zero GUI).

use photon_painter_engine_core::{CommandInvocation, EngineError, Result, Session};
use photon_painter_engine_ui::{DialogChoice, DialogFieldKind, DialogFieldSpec};
use serde_json::{Value, json};

use crate::doc::PainterDocumentSlot;
use crate::geom::PixelRect;
use crate::layer_ops::{duplicate_layer, group_layers};
use crate::tools::PainterState;
use crate::transform::{
    StepRepeatPivotMode, TransformAnchor, TransformOperation, TransformResample, any_layer_locked,
    apply_affine_to_layer_node, collect_top_selected_layer_ids, compute_layer_bounds,
};

const MAX_STEP_REPEAT_COPIES: u32 = 200;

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
        ..Default::default()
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
            ..Default::default()
        },
        DialogFieldSpec {
            key: "flip_h".to_string(),
            label: "Flip Horizontal".to_string(),
            label_key: Some("painter.dialog.transform.flip_h".to_string()),
            kind: DialogFieldKind::Toggle,
            disabled: false,
            ..Default::default()
        },
        DialogFieldSpec {
            key: "flip_v".to_string(),
            label: "Flip Vertical".to_string(),
            label_key: Some("painter.dialog.transform.flip_v".to_string()),
            kind: DialogFieldKind::Toggle,
            disabled: false,
            ..Default::default()
        },
        DialogFieldSpec {
            key: "duplicate".to_string(),
            label: "Transform Copy".to_string(),
            label_key: Some("painter.dialog.transform.duplicate".to_string()),
            kind: DialogFieldKind::Toggle,
            disabled: false,
            ..Default::default()
        },
    ];
    let open_args = json!({
        "kind": "painter.transform.each",
        "title": "Transform Each",
        "title_key": "painter.dialog.transform.each_title",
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

fn parse_copies_arg(args: &Value, command: &str) -> Result<u32> {
    let Some(val) = args.get("copies") else {
        return Ok(5);
    };
    let raw = val
        .as_u64()
        .or_else(|| val.as_f64().filter(|n| n.is_finite() && *n >= 0.0).map(|n| n.round() as u64))
        .or_else(|| val.as_str().and_then(|s| s.trim().parse::<u64>().ok()))
        .ok_or_else(|| invalid(command, "`copies` must be a positive integer"))?;
    if raw < 1 || raw > u64::from(MAX_STEP_REPEAT_COPIES) {
        return Err(invalid(command, format!("`copies` must be between 1 and {MAX_STEP_REPEAT_COPIES}")));
    }
    Ok(raw as u32)
}

/// Generates a progressive series of `1..=200` transformed copies directly from the source layer(s) (1 Undo step).
pub fn handle_transform_step_repeat(session: &mut Session, args: &Value) -> Result<Value> {
    const CMD: &str = "painter.transform.stepRepeat";
    let copies = parse_copies_arg(args, CMD)?;
    let (op, _) = parse_transform_operation(args, CMD)?;
    let pivot_mode = match args.get("pivot_mode") {
        None => StepRepeatPivotMode::ObjectAnchor,
        Some(v) => {
            let raw = v.as_str().ok_or_else(|| invalid(CMD, "`pivot_mode` must be a string"))?;
            StepRepeatPivotMode::from_id(raw).ok_or_else(|| invalid(CMD, format!("unknown pivot_mode `{raw}`")))?
        }
    };
    let pivot_x = parse_finite_f64(args, "pivot_x", 0.0, CMD)?;
    let pivot_y = parse_finite_f64(args, "pivot_y", 0.0, CMD)?;
    let group_result = parse_bool_arg(args, "group_result", copies > 1, CMD)?;

    // Pre-validate every progressive step so out-of-range scales/translations fail before mutating the document.
    let mut step_ops = Vec::with_capacity(copies as usize);
    for step in 1..=copies {
        step_ops.push(op.step_n(step).map_err(|m| invalid(CMD, format!("step {step}: {m}")))?);
    }

    let (doc_id, rev, doc_bounds, created_ids, group_id) = {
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

        let mut valid_targets: Vec<(u64, [f64; 4])> = Vec::with_capacity(target_ids.len());
        let mut combined_bounds: Option<[f64; 4]> = None;
        for &id in &target_ids {
            let layer = doc.layer(id).ok_or_else(|| EngineError::Failed(format!("layer {id} not found")))?;
            if any_layer_locked(layer) {
                return Err(EngineError::Failed(format!("layer `{}` is locked", layer.name)));
            }
            let bounds = compute_layer_bounds(layer)
                .ok_or_else(|| EngineError::Failed(format!("layer `{}` is empty", layer.name)))?;
            combined_bounds = Some(match combined_bounds {
                Some([x0, y0, x1, y1]) => [x0.min(bounds[0]), y0.min(bounds[1]), x1.max(bounds[2]), y1.max(bounds[3])],
                None => bounds,
            });
            valid_targets.push((id, bounds));
        }

        let selection_pivot = combined_bounds
            .map(|b| op.anchor.point_in_bounds(b))
            .unwrap_or([f64::from(doc_size.width) * 0.5, f64::from(doc_size.height) * 0.5]);

        let mut created_ids = Vec::with_capacity(valid_targets.len() * (copies as usize));
        for step_op in &step_ops {
            for (src_id, src_bounds) in &valid_targets {
                // Always duplicate directly from pristine source to avoid cumulative raster resampling blur.
                let new_id = duplicate_layer(doc, *src_id).map_err(EngineError::Failed)?;
                let pivot = match pivot_mode {
                    StepRepeatPivotMode::ObjectAnchor => op.anchor.point_in_bounds(*src_bounds),
                    StepRepeatPivotMode::SelectionCenter => selection_pivot,
                    StepRepeatPivotMode::Custom => [pivot_x, pivot_y],
                };
                let params = step_op.to_params(pivot);
                if let Some(layer) = doc.layer_mut(new_id) {
                    apply_affine_to_layer_node(layer, &params, *src_bounds, doc_size, dpi, fonts_loaded);
                }
                created_ids.push(new_id);
            }
        }

        let group_id = if group_result && created_ids.len() > 1 {
            let gid =
                group_layers(doc, &created_ids, Some("Step & Repeat".to_string())).map_err(EngineError::Failed)?;
            doc.move_layer_selection.clear();
            Some(gid)
        } else {
            doc.active_layer_id = created_ids.first().copied();
            doc.move_layer_selection = if created_ids.len() > 1 { created_ids.clone() } else { Vec::new() };
            None
        };

        doc.touch();
        (doc.id, doc.revision, doc_bounds, created_ids, group_id)
    };

    let ws = session.slot_mut::<PainterState>()?;
    ws.record_dirty(doc_id, rev, Some(doc_bounds));
    if !op.is_identity() {
        ws.last_transform_op = Some(TransformOperation { with_copy: true, ..op });
    }

    Ok(json!({
        "copies": copies,
        "created_ids": created_ids,
        "group_id": group_id,
        "pivot_mode": pivot_mode.as_str(),
    }))
}

/// Opens the shared `Step and Repeat` dialog (`ui.dialog.open`).
pub fn handle_dialog_step_repeat(session: &mut Session, _args: &Value) -> Result<Value> {
    let (cx, cy) = session
        .slot::<PainterDocumentSlot>()
        .ok()
        .and_then(|s| s.active_doc())
        .map_or((256.0, 256.0), |d| (f64::from(d.size.width) * 0.5, f64::from(d.size.height) * 0.5));
    let num = |key: &str, label: &str, lkey: &str, min: f64, max: f64, step: f64| DialogFieldSpec {
        key: key.to_string(),
        label: label.to_string(),
        label_key: Some(lkey.to_string()),
        kind: DialogFieldKind::Number { min, max, step },
        disabled: false,
        ..Default::default()
    };
    let opt = |val: &str, key: &str| DialogChoice { value: val.to_string(), label: key.to_string() };
    let field_specs = vec![
        num("copies", "Copies", "painter.dialog.transform.copies", 1.0, f64::from(MAX_STEP_REPEAT_COPIES), 1.0),
        num("tx", "Offset X (px)", "painter.dialog.transform.tx", -2000.0, 2000.0, 5.0),
        num("ty", "Offset Y (px)", "painter.dialog.transform.ty", -2000.0, 2000.0, 5.0),
        num("scale_x", "Scale X (%)", "painter.dialog.transform.scale_x", 1.0, 1000.0, 5.0),
        num("scale_y", "Scale Y (%)", "painter.dialog.transform.scale_y", 1.0, 1000.0, 5.0),
        num("rotation_deg", "Rotation (°)", "painter.dialog.transform.rotation", -360.0, 360.0, 5.0),
        DialogFieldSpec {
            key: "pivot_mode".to_string(),
            label: "Pivot Mode".to_string(),
            label_key: Some("painter.dialog.transform.pivot_mode".to_string()),
            kind: DialogFieldKind::LocalizedSelect {
                options: vec![
                    opt("object_anchor", "painter.dialog.transform.pivot_object"),
                    opt("selection_center", "painter.dialog.transform.pivot_selection"),
                    opt("custom", "painter.dialog.transform.pivot_custom"),
                ],
            },
            disabled: false,
            ..Default::default()
        },
        num("pivot_x", "Pivot X (px)", "painter.dialog.transform.pivot_x", -8192.0, 8192.0, 10.0),
        num("pivot_y", "Pivot Y (px)", "painter.dialog.transform.pivot_y", -8192.0, 8192.0, 10.0),
        DialogFieldSpec {
            key: "anchor".to_string(),
            label: "Anchor".to_string(),
            label_key: Some("painter.dialog.transform.anchor".to_string()),
            kind: DialogFieldKind::AnchorGrid { options: anchor_dialog_grid() },
            disabled: false,
            ..Default::default()
        },
        DialogFieldSpec {
            key: "group_result".to_string(),
            label: "Group Copies".to_string(),
            label_key: Some("painter.dialog.transform.group_result".to_string()),
            kind: DialogFieldKind::Toggle,
            disabled: false,
            ..Default::default()
        },
    ];
    let open_args = json!({
        "kind": "painter.transform.stepRepeat",
        "title": "Step and Repeat",
        "title_key": "painter.dialog.transform.step_repeat_title",
        "confirm_command": "painter.transform.stepRepeat",
        "fields": {
            "copies": 5.0,
            "tx": 24.0,
            "ty": 0.0,
            "scale_x": 100.0,
            "scale_y": 100.0,
            "rotation_deg": 0.0,
            "pivot_mode": "object_anchor",
            "pivot_x": cx.round(),
            "pivot_y": cy.round(),
            "anchor": "center",
            "group_result": true,
        },
        "field_specs": field_specs,
    });
    session.execute(CommandInvocation::new("ui.dialog.open", open_args)).map(|o| o.data)
}
