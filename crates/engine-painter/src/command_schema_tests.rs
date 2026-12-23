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
    for key in ["x0", "y0", "x1", "y1", "kind", "target_mode", "fill_color", "stroke_color", "add_to_active"] {
        assert!(p.get(key).is_some(), "painter.shape.create schema missing `{key}`");
    }
    let kinds = p["kind"]["enum"].as_array().ok_or(EngineError::Failed("kind enum".into()))?;
    for kind in crate::ShapeKind::ALL {
        assert!(kinds.iter().any(|v| v.as_str() == Some(kind.id())), "missing kind {}", kind.id());
    }
    let modes = p["target_mode"]["enum"].as_array().ok_or(EngineError::Failed("target_mode enum".into()))?;
    assert_eq!(modes, &vec![json!("vector"), json!("auto"), json!("raster_float")]);

    let err = session.execute(CommandInvocation::new("painter.shape.create", json!({})));
    assert!(matches!(err, Err(EngineError::InvalidParams { .. })));

    let out = session.execute(CommandInvocation::new(
        "painter.shape.create",
        json!({ "x0": 10, "y0": 10, "x1": 50, "y1": 40, "kind": "ellipse", "target_mode": "vector" }),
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
fn raster_float_shape_leaves_raster_layer_unchanged_until_dropped() -> Result<()> {
    let mut session = new_session()?;
    let before = {
        let slot = session.slot::<PainterDocumentSlot>()?;
        let doc = slot.active_doc().ok_or(EngineError::Failed("missing doc".into()))?;
        slot_layers_len(doc)
    };
    let out = session.execute(CommandInvocation::new(
        "painter.shape.create",
        json!({ "x0": 20, "y0": 20, "x1": 90, "y1": 60, "target_mode": "raster_float", "fill_color": [255, 0, 0, 255] }),
    ))?;
    assert_eq!(out.data["floated"], true);
    let after = {
        let slot = session.slot::<PainterDocumentSlot>()?;
        slot_layers_len(slot.active_doc().ok_or(EngineError::Failed("missing doc".into()))?)
    };
    assert_eq!(before, after, "float-rasterized shape must not add a layer before being dropped");
    Ok(())
}

fn slot_layers_len(doc: &crate::doc::PainterDocument) -> usize {
    doc.layers.len()
}
