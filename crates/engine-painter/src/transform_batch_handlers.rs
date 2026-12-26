//! Command handlers for `Repeat Last Transform`, `Transform Each`, and `Step and Repeat` (`L2`, zero GUI).

use photon_painter_engine_core::{CommandInvocation, EngineError, Result, Session};
use photon_painter_engine_ui::{
    ButtonVariant, DialogButton, DialogButtonSlot, DialogChoice, DialogFieldGroupKind, DialogFieldGroupSpec,
    DialogFieldKind, DialogFieldSpec, NumericFieldStyle, UiState,
};
use serde_json::{Value, json};

use crate::doc::{LayerKind, LayerNode, PainterDocumentSlot};
use crate::geom::PixelRect;
use crate::layer_ops::{duplicate_layer, group_layers, insert_layer_above_active};
use crate::layer_ops_handlers::extract_raster_selection_to_new_layer;
use crate::surface::TiledSurface;
use crate::tools::{PainterState, TransformBatchPreviewSession};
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

fn capture_batch_preview_session(session: &mut Session, kind: &str) {
    let snap = session.slot::<PainterDocumentSlot>().ok().and_then(|slot| {
        let doc = slot.active_doc()?;
        Some(TransformBatchPreviewSession {
            doc_id: doc.id,
            kind: kind.to_string(),
            layers: doc.layers.clone(),
            active_layer_id: doc.active_layer_id,
            move_layer_selection: doc.move_layer_selection.clone(),
            selection: doc.selection.clone(),
        })
    });
    if let Ok(ws) = session.slot_mut::<PainterState>() {
        ws.active_transform_batch_preview = snap;
    }
}

fn restore_batch_preview_session(session: &mut Session, keep_snapshot: bool) -> bool {
    let snap = match session.slot_mut::<PainterState>() {
        Ok(ws) => {
            if keep_snapshot {
                ws.active_transform_batch_preview.clone()
            } else {
                ws.active_transform_batch_preview.take()
            }
        }
        Err(_) => None,
    };
    let Some(snap) = snap else {
        return false;
    };
    let dirty_info = session.slot_mut::<PainterDocumentSlot>().ok().and_then(|slot| {
        let doc = slot.active_doc_mut().filter(|d| d.id == snap.doc_id)?;
        doc.layers = snap.layers;
        doc.active_layer_id = snap.active_layer_id;
        doc.move_layer_selection = snap.move_layer_selection;
        doc.selection = snap.selection;
        doc.touch();
        Some((doc.id, doc.revision, PixelRect::from_size(doc.size)))
    });
    if let Some((doc_id, rev, bounds)) = dirty_info
        && let Ok(ws) = session.slot_mut::<PainterState>()
    {
        ws.record_dirty(doc_id, rev, Some(bounds));
        return true;
    }
    false
}

fn sync_step_repeat_pivot_fields(session: &mut Session, mode: StepRepeatPivotMode) {
    let Ok(ui) = session.slot_mut::<UiState>() else {
        return;
    };
    let is_custom = mode == StepRepeatPivotMode::Custom;
    let mut changed = false;
    for dlg in &mut ui.dialogs {
        if dlg.kind != "painter.transform.stepRepeat" {
            continue;
        }
        for spec in &mut dlg.field_specs {
            let next = match spec.key.as_str() {
                "pivot_x" | "pivot_y" => !is_custom,
                "anchor" => is_custom,
                _ => continue,
            };
            if spec.disabled != next {
                spec.disabled = next;
                changed = true;
            }
        }
    }
    if changed {
        ui.bump_revision();
    }
}

fn apply_op_per_object(
    session: &mut Session,
    op: TransformOperation,
    duplicate: bool,
    record_history: bool,
) -> Result<Value> {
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

        let raster_sel_active = target_ids.len() == 1
            && doc.selection.as_ref().is_some_and(|s| !s.is_empty())
            && doc.layer(target_ids[0]).is_some_and(|l| matches!(l.kind, LayerKind::Raster(_)));

        let mut applied_ids = Vec::with_capacity(target_ids.len());
        if raster_sel_active {
            let (new_id, _) = extract_raster_selection_to_new_layer(doc, !duplicate)?;
            let src_bounds = doc
                .layer(new_id)
                .and_then(compute_layer_bounds)
                .ok_or_else(|| EngineError::Failed("selected area is empty".to_string()))?;
            let pivot = op.anchor.point_in_bounds(src_bounds);
            let params = op.to_params(pivot);
            if let Some(layer) = doc.layer_mut(new_id) {
                apply_affine_to_layer_node(layer, &params, src_bounds, doc_size, dpi, fonts_loaded);
            }
            applied_ids.push(new_id);
        } else {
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
        }

        doc.touch();
        (doc.id, doc.revision, doc_bounds, applied_ids)
    };

    let ws = session.slot_mut::<PainterState>()?;
    ws.record_dirty(doc_id, rev, Some(doc_bounds));
    if record_history && !op.is_identity() {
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
///
/// When `duplicate` is omitted (Smart Repeat), inherits `last_op.with_copy` so `Ctrl+Shift+T`
/// seamlessly repeats both in-place transforms and `Apply to Duplicate` operations.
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
    apply_op_per_object(session, last_op, duplicate, true)
}

/// Applies the same affine operation independently to each selected layer around its own pivot (1 Undo step).
pub fn handle_transform_each(session: &mut Session, args: &Value) -> Result<Value> {
    let (op, duplicate) = parse_transform_operation(args, "painter.transform.each")?;
    let keep_preview = parse_bool_arg(args, "keep_preview_session", false, "painter.transform.each")?;
    let _ = restore_batch_preview_session(session, false);
    let out = apply_op_per_object(session, op, duplicate, true)?;
    if keep_preview && duplicate {
        // Re-baseline preview session to the committed duplicate state without mutating `doc`,
        // so `Session::execute` captures 1 clean Undo snapshot before `cmd_dialog_press_button`
        // re-triggers `painter.transform.batchPreview`.
        capture_batch_preview_session(session, "painter.transform.each");
    }
    Ok(out)
}

fn num_field(
    key: &str,
    label: &str,
    lkey: &str,
    range: [f64; 3],
    unit: Option<&str>,
    style: NumericFieldStyle,
) -> DialogFieldSpec {
    DialogFieldSpec {
        key: key.to_string(),
        label: label.to_string(),
        label_key: Some(lkey.to_string()),
        kind: DialogFieldKind::Number { min: range[0], max: range[1], step: range[2] },
        disabled: false,
        unit: unit.map(str::to_string),
        numeric_style: style,
    }
}

fn generic_group(id: &str, label: &str, label_key: &str, fields: &[&str]) -> DialogFieldGroupSpec {
    DialogFieldGroupSpec {
        id: id.to_string(),
        label: label.to_string(),
        label_key: Some(label_key.to_string()),
        kind: DialogFieldGroupKind::Generic,
        fields: fields.iter().map(|s| (*s).to_string()).collect(),
    }
}

/// Opens the shared `Transform Each` dialog (`ui.dialog.open`) with `WidgetCard` groups,
/// live preview, Reset, and CorelDRAW-style `Apply to Duplicate`.
pub fn handle_dialog_transform_each(session: &mut Session, _args: &Value) -> Result<Value> {
    let _ = restore_batch_preview_session(session, false);
    capture_batch_preview_session(session, "painter.transform.each");

    let field_specs = vec![
        num_field(
            "tx",
            "Move X",
            "painter.dialog.transform.tx",
            [-2000.0, 2000.0, 1.0],
            Some("px"),
            NumericFieldStyle::InlineInput,
        ),
        num_field(
            "ty",
            "Move Y",
            "painter.dialog.transform.ty",
            [-2000.0, 2000.0, 1.0],
            Some("px"),
            NumericFieldStyle::InlineInput,
        ),
        num_field(
            "scale_x",
            "Scale X",
            "painter.dialog.transform.scale_x",
            [1.0, 400.0, 5.0],
            Some("%"),
            NumericFieldStyle::InlineSliderStepper,
        ),
        num_field(
            "scale_y",
            "Scale Y",
            "painter.dialog.transform.scale_y",
            [1.0, 400.0, 5.0],
            Some("%"),
            NumericFieldStyle::InlineSliderStepper,
        ),
        num_field(
            "rotation_deg",
            "Rotation",
            "painter.dialog.transform.rotation",
            [-360.0, 360.0, 5.0],
            Some("°"),
            NumericFieldStyle::InlineSliderStepper,
        ),
        num_field(
            "skew_x_deg",
            "Skew X",
            "painter.dialog.transform.skew_x",
            [-85.0, 85.0, 1.0],
            Some("°"),
            NumericFieldStyle::InlineSliderStepper,
        ),
        num_field(
            "skew_y_deg",
            "Skew Y",
            "painter.dialog.transform.skew_y",
            [-85.0, 85.0, 1.0],
            Some("°"),
            NumericFieldStyle::InlineSliderStepper,
        ),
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
    ];
    let field_groups = vec![
        generic_group(
            "position_scale",
            "Position & Scale",
            "painter.dialog.transform.group.position_scale",
            &["tx", "ty", "scale_x", "scale_y"],
        ),
        generic_group(
            "rotation_skew",
            "Rotation & Skew",
            "painter.dialog.transform.group.rotation_skew",
            &["rotation_deg", "skew_x_deg", "skew_y_deg"],
        ),
        generic_group(
            "pivot_options",
            "Pivot & Options",
            "painter.dialog.transform.group.pivot_options",
            &["anchor", "flip_h", "flip_v"],
        ),
    ];
    let buttons = vec![
        DialogButton {
            id: "reset".to_string(),
            label: "Reset".to_string(),
            label_key: Some("ui.button.reset".to_string()),
            command_id: "ui.dialog.reset".to_string(),
            params: json!({}),
            use_dialog_fields: false,
            close_on_success: false,
            variant: ButtonVariant::Secondary,
            slot: DialogButtonSlot::Left,
        },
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
            id: "apply_duplicate".to_string(),
            label: "Apply to Duplicate".to_string(),
            label_key: Some("painter.dialog.transform.apply_duplicate".to_string()),
            command_id: "painter.transform.each".to_string(),
            params: json!({ "duplicate": true, "keep_preview_session": true }),
            use_dialog_fields: true,
            close_on_success: false,
            variant: ButtonVariant::Secondary,
            slot: DialogButtonSlot::Right,
        },
        DialogButton {
            id: "confirm".to_string(),
            label: "OK".to_string(),
            label_key: Some("ui.button.ok".to_string()),
            command_id: "painter.transform.each".to_string(),
            params: json!({ "duplicate": false }),
            use_dialog_fields: true,
            close_on_success: true,
            variant: ButtonVariant::Primary,
            slot: DialogButtonSlot::Right,
        },
    ];
    let open_args = json!({
        "kind": "painter.transform.each",
        "title": "Transform Each",
        "title_key": "painter.dialog.transform.each_title",
        "confirm_command": "painter.transform.each",
        "preview_command": "painter.transform.batchPreview",
        "cancel_command": "painter.transform.batchCancel",
        "preferred_width": 540.0,
        "show_live_preview": true,
        "live_preview": true,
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
        },
        "field_specs": field_specs,
        "field_groups": field_groups,
        "buttons": buttons,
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

fn parse_step_repeat_args(
    args: &Value,
    cmd: &str,
) -> Result<(u32, TransformOperation, StepRepeatPivotMode, [f64; 2], bool)> {
    let copies = parse_copies_arg(args, cmd)?;
    let (op, _) = parse_transform_operation(args, cmd)?;
    let pivot_mode = match args.get("pivot_mode") {
        None => StepRepeatPivotMode::ObjectAnchor,
        Some(v) => {
            let raw = v.as_str().ok_or_else(|| invalid(cmd, "`pivot_mode` must be a string"))?;
            StepRepeatPivotMode::from_id(raw).ok_or_else(|| invalid(cmd, format!("unknown pivot_mode `{raw}`")))?
        }
    };
    let pivot_x = parse_finite_f64(args, "pivot_x", 0.0, cmd)?;
    let pivot_y = parse_finite_f64(args, "pivot_y", 0.0, cmd)?;
    let group_result = parse_bool_arg(args, "group_result", copies > 1, cmd)?;
    Ok((copies, op, pivot_mode, [pivot_x, pivot_y], group_result))
}

fn apply_step_repeat(session: &mut Session, args: &Value, cmd: &str, record_history: bool) -> Result<Value> {
    let (copies, op, pivot_mode, [pivot_x, pivot_y], group_result) = parse_step_repeat_args(args, cmd)?;

    // Pre-validate every progressive step so out-of-range scales/translations fail before mutating the document.
    let mut step_ops = Vec::with_capacity(copies as usize);
    for step in 1..=copies {
        step_ops.push(op.step_n(step).map_err(|m| invalid(cmd, format!("step {step}: {m}")))?);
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

        let raster_sel_source = if target_ids.len() == 1
            && let Some(sel) = doc.selection.as_ref().filter(|s| !s.is_empty()).cloned()
            && let Some(layer) = doc.layer(target_ids[0])
            && let LayerKind::Raster(surf) = &layer.kind
        {
            let domain = sel
                .bounds()
                .map(|b| b.intersect(&doc_bounds))
                .filter(|r| !r.is_empty())
                .ok_or_else(|| EngineError::Failed("selection is empty".to_string()))?;
            let rgba = surf.copy_rect_rgba8(domain, Some(&sel));
            let piece = TiledSurface::from_rgba8_offset(domain.x0, domain.y0, domain.width(), domain.height(), &rgba);
            let pb = piece.content_bounds().ok_or_else(|| EngineError::Failed("selected area is empty".to_string()))?;
            Some((piece, [f64::from(pb.x0), f64::from(pb.y0), f64::from(pb.x1), f64::from(pb.y1)]))
        } else {
            None
        };

        let mut created_ids = Vec::with_capacity(target_ids.len() * (copies as usize));
        if let Some((piece, src_bounds)) = raster_sel_source {
            let selection_pivot = op.anchor.point_in_bounds(src_bounds);
            for step_op in &step_ops {
                let new_id = doc.alloc_layer_id();
                let mut node = LayerNode::new(new_id, format!("Layer {new_id}"), LayerKind::Raster(piece.clone()));
                let pivot = match pivot_mode {
                    StepRepeatPivotMode::ObjectAnchor => op.anchor.point_in_bounds(src_bounds),
                    StepRepeatPivotMode::SelectionCenter => selection_pivot,
                    StepRepeatPivotMode::Custom => [pivot_x, pivot_y],
                };
                let params = step_op.to_params(pivot);
                apply_affine_to_layer_node(&mut node, &params, src_bounds, doc_size, dpi, fonts_loaded);
                insert_layer_above_active(doc, node);
                created_ids.push(new_id);
            }
            doc.selection = None;
        } else {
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
                    Some([x0, y0, x1, y1]) => {
                        [x0.min(bounds[0]), y0.min(bounds[1]), x1.max(bounds[2]), y1.max(bounds[3])]
                    }
                    None => bounds,
                });
                valid_targets.push((id, bounds));
            }

            let selection_pivot = combined_bounds
                .map(|b| op.anchor.point_in_bounds(b))
                .unwrap_or([f64::from(doc_size.width) * 0.5, f64::from(doc_size.height) * 0.5]);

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
    if record_history && !op.is_identity() {
        ws.last_transform_op = Some(TransformOperation { with_copy: true, ..op });
    }

    Ok(json!({
        "copies": copies,
        "created_ids": created_ids,
        "group_id": group_id,
        "pivot_mode": pivot_mode.as_str(),
    }))
}

/// Generates a progressive series of `1..=200` transformed copies directly from the source layer(s) (1 Undo step).
pub fn handle_transform_step_repeat(session: &mut Session, args: &Value) -> Result<Value> {
    let _ = restore_batch_preview_session(session, false);
    apply_step_repeat(session, args, "painter.transform.stepRepeat", true)
}

/// Non-undoable live preview for `Transform Each` and `Step and Repeat`.
pub fn handle_transform_batch_preview(session: &mut Session, args: &Value) -> Result<Value> {
    let kind = session.slot::<PainterState>()?.active_transform_batch_preview.as_ref().map(|s| s.kind.clone());
    let Some(kind) = kind else {
        return Ok(json!({ "previewed": false }));
    };

    if kind == "painter.transform.stepRepeat" {
        if let Some(raw) = args.get("pivot_mode").and_then(Value::as_str)
            && let Some(mode) = StepRepeatPivotMode::from_id(raw)
        {
            sync_step_repeat_pivot_fields(session, mode);
        }
        let _ = restore_batch_preview_session(session, true);
        let ok = apply_step_repeat(session, args, "painter.transform.batchPreview", false).is_ok();
        return Ok(json!({ "previewed": ok, "kind": kind }));
    }

    let _ = restore_batch_preview_session(session, true);
    let Ok((op, _)) = parse_transform_operation(args, "painter.transform.batchPreview") else {
        return Ok(json!({ "previewed": false, "kind": kind }));
    };
    if op.is_identity() {
        return Ok(json!({ "previewed": true, "kind": kind }));
    }
    let ok = apply_op_per_object(session, op, false, false).is_ok();
    Ok(json!({ "previewed": ok, "kind": kind }))
}

/// Restores the pre-dialog document baseline when canceling or toggling Live Preview off.
pub fn handle_transform_batch_cancel(session: &mut Session, args: &Value) -> Result<Value> {
    let keep = parse_bool_arg(args, "keep_snapshot", false, "painter.transform.batchCancel")?;
    let restored = restore_batch_preview_session(session, keep);
    Ok(json!({ "restored": restored, "keep_snapshot": keep }))
}

/// Opens the shared `Step and Repeat` dialog (`ui.dialog.open`) with `WidgetCard` groups,
/// live preview, Reset, and dynamic `pivot_mode` field disabling.
pub fn handle_dialog_step_repeat(session: &mut Session, _args: &Value) -> Result<Value> {
    let _ = restore_batch_preview_session(session, false);
    capture_batch_preview_session(session, "painter.transform.stepRepeat");

    let (cx, cy) = session
        .slot::<PainterDocumentSlot>()
        .ok()
        .and_then(|s| s.active_doc())
        .map_or((256.0, 256.0), |d| (f64::from(d.size.width) * 0.5, f64::from(d.size.height) * 0.5));
    let opt = |val: &str, key: &str| DialogChoice { value: val.to_string(), label: key.to_string() };
    let mut pivot_x = num_field(
        "pivot_x",
        "Pivot X",
        "painter.dialog.transform.pivot_x",
        [-8192.0, 8192.0, 10.0],
        Some("px"),
        NumericFieldStyle::InlineInput,
    );
    pivot_x.disabled = true;
    let mut pivot_y = num_field(
        "pivot_y",
        "Pivot Y",
        "painter.dialog.transform.pivot_y",
        [-8192.0, 8192.0, 10.0],
        Some("px"),
        NumericFieldStyle::InlineInput,
    );
    pivot_y.disabled = true;

    let field_specs = vec![
        num_field(
            "copies",
            "Copies",
            "painter.dialog.transform.copies",
            [1.0, f64::from(MAX_STEP_REPEAT_COPIES), 1.0],
            None,
            NumericFieldStyle::InlineInput,
        ),
        num_field(
            "tx",
            "Move X",
            "painter.dialog.transform.tx",
            [-2000.0, 2000.0, 5.0],
            Some("px"),
            NumericFieldStyle::InlineInput,
        ),
        num_field(
            "ty",
            "Move Y",
            "painter.dialog.transform.ty",
            [-2000.0, 2000.0, 5.0],
            Some("px"),
            NumericFieldStyle::InlineInput,
        ),
        num_field(
            "scale_x",
            "Scale X",
            "painter.dialog.transform.scale_x",
            [1.0, 400.0, 5.0],
            Some("%"),
            NumericFieldStyle::InlineSliderStepper,
        ),
        num_field(
            "scale_y",
            "Scale Y",
            "painter.dialog.transform.scale_y",
            [1.0, 400.0, 5.0],
            Some("%"),
            NumericFieldStyle::InlineSliderStepper,
        ),
        num_field(
            "rotation_deg",
            "Rotation",
            "painter.dialog.transform.rotation",
            [-360.0, 360.0, 5.0],
            Some("°"),
            NumericFieldStyle::InlineSliderStepper,
        ),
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
        pivot_x,
        pivot_y,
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
    let field_groups = vec![
        generic_group(
            "repeat_offset",
            "Repeat & Offset",
            "painter.dialog.transform.group.repeat_offset",
            &["copies", "tx", "ty"],
        ),
        generic_group(
            "scale_rotation",
            "Scale & Rotation",
            "painter.dialog.transform.group.scale_rotation",
            &["scale_x", "scale_y", "rotation_deg"],
        ),
        generic_group(
            "pivot_output",
            "Pivot & Output",
            "painter.dialog.transform.group.pivot_output",
            &["pivot_mode", "pivot_x", "pivot_y", "anchor", "group_result"],
        ),
    ];
    let buttons = vec![
        DialogButton {
            id: "reset".to_string(),
            label: "Reset".to_string(),
            label_key: Some("ui.button.reset".to_string()),
            command_id: "ui.dialog.reset".to_string(),
            params: json!({}),
            use_dialog_fields: false,
            close_on_success: false,
            variant: ButtonVariant::Secondary,
            slot: DialogButtonSlot::Left,
        },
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
            command_id: "painter.transform.stepRepeat".to_string(),
            params: json!({}),
            use_dialog_fields: true,
            close_on_success: true,
            variant: ButtonVariant::Primary,
            slot: DialogButtonSlot::Right,
        },
    ];
    let initial_fields = json!({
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
    });
    let open_args = json!({
        "kind": "painter.transform.stepRepeat",
        "title": "Step and Repeat",
        "title_key": "painter.dialog.transform.step_repeat_title",
        "confirm_command": "painter.transform.stepRepeat",
        "preview_command": "painter.transform.batchPreview",
        "cancel_command": "painter.transform.batchCancel",
        "preferred_width": 460.0,
        "show_live_preview": true,
        "live_preview": true,
        "fields": initial_fields,
        "field_specs": field_specs,
        "field_groups": field_groups,
        "buttons": buttons,
    });
    let out = session.execute(CommandInvocation::new("ui.dialog.open", open_args)).map(|o| o.data)?;
    let _ = handle_transform_batch_preview(session, &initial_fields);
    Ok(out)
}
