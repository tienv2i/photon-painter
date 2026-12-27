//! Headless regression tests for parameterized command schemas fixed after the
//! v1.5.9 QA pass: `painter.view.zoomSet`, `painter.shape.create`, and
//! `painter.brush.set` (`color` / `fg_color` foreground color arguments).

use photon_painter_engine_core::{CommandInvocation, EngineError, Install, Result, Session};
use serde_json::{Value, json};

use crate::PainterDocumentSlot;

fn new_session() -> Result<Session> {
    let mut install = Install::new();
    photon_painter_engine_ui::register(&mut install);
    crate::register(&mut install);
    let mut session = Session::from_install(install);
    session.execute(CommandInvocation::new("painter.doc.new", json!({ "width": 120, "height": 80 })))?;
    Ok(session)
}

fn props(session: &Session, cmd_id: &str) -> Result<Value> {
    let spec =
        session.registry().find(cmd_id).ok_or_else(|| EngineError::Failed(format!("missing command {cmd_id}")))?;
    let properties = spec.params_schema.get("properties").cloned().unwrap_or(Value::Null);
    assert!(properties.is_object(), "{cmd_id} params_schema must declare explicit properties");
    Ok(properties)
}

#[test]
fn zoom_set_schema_declares_required_zoom_and_rejects_empty_params() -> Result<()> {
    let mut session = new_session()?;
    let schema =
        &session.registry().find("painter.view.zoomSet").ok_or(EngineError::Failed("missing".into()))?.params_schema;
    assert_eq!(schema["required"], json!(["zoom"]));
    let p = props(&session, "painter.view.zoomSet")?;
    assert_eq!(p["zoom"]["type"], "number");
    assert_eq!(p["zoom"]["minimum"], 0.05);
    assert_eq!(p["zoom"]["maximum"], 32.0);
    assert!(p["anchor_stage"].is_object() && p["stage_size"].is_object() && p["fit_zoom"].is_object());

    let err = session.execute(CommandInvocation::new("painter.view.zoomSet", json!({})));
    assert!(matches!(err, Err(EngineError::InvalidParams { .. })));

    let out = session.execute(CommandInvocation::new("painter.view.zoomSet", json!({ "zoom": 2.0 })))?;
    assert!((out.data["zoom"].as_f64().unwrap_or(0.0) - 2.0).abs() < 1e-4);
    Ok(())
}

#[test]
fn shape_create_schema_declares_bounds_and_runtime_options() -> Result<()> {
    let mut session = new_session()?;
    let schema =
        &session.registry().find("painter.shape.create").ok_or(EngineError::Failed("missing".into()))?.params_schema;
    assert_eq!(schema["required"], json!(["x0", "y0", "x1", "y1"]));
    let p = props(&session, "painter.shape.create")?;
    for key in ["x0", "y0", "x1", "y1", "kind", "fill_color", "stroke_color", "add_to_active"] {
        assert!(p.get(key).is_some(), "painter.shape.create schema missing `{key}`");
    }
    let kinds = p["kind"]["enum"].as_array().ok_or(EngineError::Failed("kind enum".into()))?;
    for kind in crate::ShapeKind::ALL {
        assert!(kinds.iter().any(|v| v.as_str() == Some(kind.id())), "missing kind {}", kind.id());
    }
    assert!(p.get("target_mode").is_none(), "target_mode must be removed in Layer-first architecture");

    let err = session.execute(CommandInvocation::new("painter.shape.create", json!({})));
    assert!(matches!(err, Err(EngineError::InvalidParams { .. })));

    let out = session.execute(CommandInvocation::new(
        "painter.shape.create",
        json!({ "x0": 10, "y0": 10, "x1": 50, "y1": 40, "kind": "ellipse" }),
    ))?;
    assert_eq!(out.data["kind"], "ellipse");
    assert_eq!(out.data["floated"], false);
    Ok(())
}

#[test]
fn brush_set_schema_declares_color_and_handler_applies_color_and_fg_color_alias() -> Result<()> {
    let mut session = new_session()?;
    let p = props(&session, "painter.brush.set")?;
    assert!(p.get("color").is_some(), "painter.brush.set schema missing `color`");
    assert!(p.get("fg_color").is_some(), "painter.brush.set schema missing `fg_color` alias");

    let out = session.execute(CommandInvocation::new("painter.brush.set", json!({ "color": [255, 0, 0, 255] })))?;
    assert_eq!(out.data["fg_color"], json!([255, 0, 0, 255]));

    let out = session.execute(CommandInvocation::new("painter.brush.set", json!({ "fg_color": "#00ff00" })))?;
    assert_eq!(out.data["fg_color"], json!([0, 255, 0, 255]));

    // Existing FG color must survive an unrelated brush option edit.
    session.execute(CommandInvocation::new("painter.brush.set", json!({ "size": 22.0 })))?;
    let ws = session.slot::<crate::tools::PainterState>()?;
    assert_eq!(ws.fg_color, photon_painter_engine_ui::Rgba8::rgb(0, 255, 0));
    Ok(())
}

#[test]
fn consecutive_shapes_create_independent_siblings() -> Result<()> {
    let mut session = new_session()?;
    let before = {
        let slot = session.slot::<PainterDocumentSlot>()?;
        slot_layers_len(slot.active_doc().ok_or(EngineError::Failed("missing doc".into()))?)
    };
    let out1 = session.execute(CommandInvocation::new(
        "painter.shape.create",
        json!({ "x0": 20, "y0": 20, "x1": 90, "y1": 60, "fill_color": [255, 0, 0, 255] }),
    ))?;
    assert_eq!(out1.data["floated"], false);
    let after1 = {
        let slot = session.slot::<PainterDocumentSlot>()?;
        slot_layers_len(slot.active_doc().ok_or(EngineError::Failed("missing doc".into()))?)
    };
    assert_eq!(after1, before + 1, "first shape creates 1 Vector Layer above Raster");

    let out2 = session.execute(CommandInvocation::new(
        "painter.shape.create",
        json!({ "x0": 10, "y0": 10, "x1": 40, "y1": 40, "kind": "ellipse", "fill_color": [0, 255, 0, 255] }),
    ))?;
    assert_eq!(out2.data["floated"], false);
    let after2 = {
        let slot = session.slot::<PainterDocumentSlot>()?;
        slot_layers_len(slot.active_doc().ok_or(EngineError::Failed("missing doc".into()))?)
    };
    assert_eq!(after2, after1 + 1);
    let txt = session.execute(CommandInvocation::new("painter.text.create", json!({"body":"Label","x":5,"y":6})))?;
    let doc = session.slot::<PainterDocumentSlot>()?.active_doc().ok_or(EngineError::Failed("missing doc".into()))?;
    assert_eq!(doc.layers.len(), before + 3);
    for (node, out) in doc.layers[before..].iter().zip([out1, out2, txt]) {
        assert_eq!(node.id, out.data["layer_id"]);
        assert!(!doc.is_inside_vector_layer(node.id));
    }
    Ok(())
}

fn slot_layers_len(doc: &crate::doc::PainterDocument) -> usize {
    doc.layers.len()
}

#[test]
fn strict_enum_and_bounds_validation_rejects_invalid_and_preserves_state_and_redo() -> Result<()> {
    let mut session = new_session()?;
    let base_id = session
        .slot::<PainterDocumentSlot>()?
        .active_doc()
        .and_then(|d| d.active_layer_id)
        .ok_or_else(|| EngineError::Failed("missing active layer".into()))?;
    // Seed an undoable step and undo it so Redo stack is non-empty.
    session.execute(CommandInvocation::new("painter.layer.rename", json!({ "name": "Renamed" })))?;
    session.undo()?;
    assert!(session.can_redo());

    let doc_count_before = session.slot::<PainterDocumentSlot>()?.documents.len();
    let rev_before = session.slot::<PainterDocumentSlot>()?.active_doc().map(|d| d.revision);

    // 1. brush.set stabilizer_mode
    let err = session.execute(CommandInvocation::new("painter.brush.set", json!({ "stabilizer_mode": "INVALID" })));
    assert!(matches!(err, Err(EngineError::InvalidParams { .. })));
    assert!(
        session.execute(CommandInvocation::new("painter.brush.set", json!({ "stabilizer_mode": "weighted" }))).is_ok()
    );

    // 2. doc.new bg_mode, bg_preset, color_mode, width=0, height=0
    for bad in [
        json!({ "bg_mode": "INVALID" }),
        json!({ "bg_preset": "INVALID" }),
        json!({ "color_mode": "INVALID" }),
        json!({ "width": 0, "height": 64 }),
        json!({ "width": 64, "height": 0 }),
    ] {
        let err = session.execute(CommandInvocation::new("painter.doc.new", bad));
        assert!(matches!(err, Err(EngineError::InvalidParams { .. })));
    }
    assert_eq!(session.slot::<PainterDocumentSlot>()?.documents.len(), doc_count_before);

    // 3. select.fromLayer op, target
    for bad in [json!({ "op": "INVALID" }), json!({ "target": "INVALID" })] {
        let err = session.execute(CommandInvocation::new("painter.select.fromLayer", bad));
        assert!(matches!(err, Err(EngineError::InvalidParams { .. })));
    }

    // 4. select.save_to_channel indicates, op
    for bad in [json!({ "indicates": "INVALID" }), json!({ "op": "INVALID" })] {
        let err = session.execute(CommandInvocation::new("painter.select.save_to_channel", bad));
        assert!(matches!(err, Err(EngineError::InvalidParams { .. })));
    }

    // 5. layer.select schema + invalid mode/target
    let lp = props(&session, "painter.layer.select")?;
    assert!(lp.get("id").is_some() && lp.get("mode").is_some() && lp.get("target").is_some());
    for bad in [json!({ "id": base_id, "mode": "INVALID" }), json!({ "id": base_id, "target": "INVALID" })] {
        let err = session.execute(CommandInvocation::new("painter.layer.select", bad));
        assert!(matches!(err, Err(EngineError::InvalidParams { .. })));
    }

    // Document revision and Redo stack must remain untouched after all rejected calls!
    assert_eq!(session.slot::<PainterDocumentSlot>()?.active_doc().map(|d| d.revision), rev_before);
    assert!(session.can_redo(), "InvalidParams must not clear Redo stack");

    // Valid controls succeed cleanly.
    assert!(
        session
            .execute(CommandInvocation::new(
                "painter.select.fromLayer",
                json!({ "id": base_id, "target": "content", "op": "replace" }),
            ))
            .is_ok()
    );
    assert!(
        session
            .execute(CommandInvocation::new(
                "painter.select.save_to_channel",
                json!({ "name": "Mask1", "indicates": "selected_areas", "op": "new" }),
            ))
            .is_ok()
    );
    assert!(
        session
            .execute(CommandInvocation::new(
                "painter.doc.new",
                json!({ "width": 64, "height": 64, "bg_preset": "transparent", "bg_mode": "as_canvas_color", "color_mode": "rgb8" }),
            ))
            .is_ok()
    );
    Ok(())
}

#[test]
fn shape_create_auto_enables_stroke_when_stroke_width_or_color_is_provided() -> Result<()> {
    let mut session = new_session()?;
    let out = session.execute(CommandInvocation::new(
        "painter.shape.create",
        json!({
            "x0": 10, "y0": 10, "x1": 60, "y1": 50,
            "fill_color": [40, 120, 240, 255],
            "stroke_color": [20, 20, 20, 255],
            "stroke_width": 12
        }),
    ))?;
    let lid = out.data["layer_id"].as_u64().ok_or_else(|| EngineError::Failed("missing layer_id".into()))?;
    let doc =
        session.slot::<PainterDocumentSlot>()?.active_doc().ok_or_else(|| EngineError::Failed("missing doc".into()))?;
    let node = doc.layer(lid).ok_or_else(|| EngineError::Failed("missing layer".into()))?;
    if let crate::LayerKind::Vector(v) = &node.kind {
        assert!(v.stroke.as_ref().is_some_and(|s| s.enabled && (s.width - 12.0).abs() < 1e-3));
    } else {
        return Err(EngineError::Failed("expected vector layer".into()));
    }

    // Explicit stroke_enabled: false overrides stroke_width/stroke_color hints.
    let out2 = session.execute(CommandInvocation::new(
        "painter.shape.create",
        json!({
            "x0": 10, "y0": 10, "x1": 60, "y1": 50,
            "stroke_color": [20, 20, 20, 255],
            "stroke_width": 12,
            "stroke_enabled": false
        }),
    ))?;
    let lid2 = out2.data["layer_id"].as_u64().ok_or_else(|| EngineError::Failed("missing layer_id".into()))?;
    let doc2 =
        session.slot::<PainterDocumentSlot>()?.active_doc().ok_or_else(|| EngineError::Failed("missing doc".into()))?;
    let node2 = doc2.layer(lid2).ok_or_else(|| EngineError::Failed("missing layer".into()))?;
    if let crate::LayerKind::Vector(v) = &node2.kind {
        assert!(v.stroke.is_none());
    } else {
        return Err(EngineError::Failed("expected vector layer".into()));
    }
    Ok(())
}
