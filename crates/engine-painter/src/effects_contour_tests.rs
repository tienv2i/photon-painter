//! Headless `L2` tests for Layer Style Contour options: renderer falloff, validation,
//! dialog field round-trip, live preview, and style operations.

use photon_painter_engine_core::registry::Install;
use photon_painter_engine_core::{CommandInvocation, EngineError, Result, Session};
use photon_painter_engine_ui::{DialogFieldGroupKind, DialogFieldKind, UiState};
use serde_json::json;

use crate::compose::flatten_document;
use crate::doc::PainterDocumentSlot;
use crate::effects::{Contour, ContourKind, LayerEffects};

fn boot_painter() -> Session {
    let mut install = Install::new();
    photon_painter_engine_ui::register(&mut install);
    crate::register(&mut install);
    Session::from_install(install)
}

fn box_session() -> Result<Session> {
    let mut session = boot_painter();
    session.execute(CommandInvocation::new(
        "painter.doc.new",
        json!({ "width": 64, "height": 64, "bg_preset": "transparent" }),
    ))?;
    session.execute(CommandInvocation::new("painter.layer.add", json!({ "name": "Box" })))?;
    let slot = session.slot_mut::<PainterDocumentSlot>()?;
    let doc = slot.active_doc_mut().ok_or_else(|| EngineError::Failed("no doc".into()))?;
    let lid = doc.active_layer_id.ok_or_else(|| EngineError::Failed("no active layer".into()))?;
    let surf = doc.raster_surface_mut(lid).map_err(EngineError::Failed)?;
    for y in 20..44 {
        for x in 20..44 {
            surf.write_pixel(x, y, [220, 40, 40, 255]);
        }
    }
    Ok(session)
}

fn flattened(session: &Session) -> Result<Vec<u8>> {
    let slot = session.slot::<PainterDocumentSlot>()?;
    let doc = slot.active_doc().ok_or_else(|| EngineError::Failed("no doc".into()))?;
    Ok(flatten_document(doc))
}

fn alpha_sum(flat: &[u8]) -> u64 {
    flat.as_chunks::<4>().0.iter().map(|px| u64::from(px[3])).sum()
}

fn active_effects(session: &Session) -> Result<LayerEffects> {
    let slot = session.slot::<PainterDocumentSlot>()?;
    let doc = slot.active_doc().ok_or_else(|| EngineError::Failed("no doc".into()))?;
    let lid = doc.active_layer_id.ok_or_else(|| EngineError::Failed("no active layer".into()))?;
    effects_of(doc, lid)
}

fn effects_of(doc: &crate::doc::PainterDocument, lid: u64) -> Result<LayerEffects> {
    doc.layer(lid).map(|layer| layer.effects).ok_or_else(|| EngineError::Failed("layer missing".into()))
}

#[test]
fn contour_linear_matches_baseline_range_zero_noops_and_soft_gaussian_soften_edges() -> Result<()> {
    let mut session = box_session()?;
    session.execute(CommandInvocation::new(
        "painter.layer.setEffects",
        json!({
            "ds_enabled": true,
            "ds_color": "#000000",
            "ds_opacity": 100,
            "ds_angle": 0,
            "ds_distance": 0,
            "ds_blur": 12
        }),
    ))?;
    let baseline = flattened(&session)?;
    assert!(
        baseline.as_chunks::<4>().0.iter().any(|px| px[3] > 0 && px[3] < 255),
        "shadow must have partial-alpha edge pixels"
    );

    // Linear contour is the identity: pixel-for-pixel identical to no contour.
    session.execute(CommandInvocation::new(
        "painter.layer.setEffects",
        json!({ "ds_contour": true, "ds_contour_kind": "linear", "ds_contour_range": 100 }),
    ))?;
    assert_eq!(flattened(&session)?, baseline, "Linear contour must be a strict no-op");

    // range = 0 is a no-op even for a non-linear contour.
    session.execute(CommandInvocation::new(
        "painter.layer.setEffects",
        json!({ "ds_contour": true, "ds_contour_kind": "soft", "ds_contour_range": 0 }),
    ))?;
    assert_eq!(flattened(&session)?, baseline, "range=0 must disable contour modulation");

    // Soft contour at full range softens (reduces) partial-alpha shadow edge values.
    session.execute(CommandInvocation::new(
        "painter.layer.setEffects",
        json!({ "ds_contour": true, "ds_contour_kind": "soft", "ds_contour_range": 100 }),
    ))?;
    let soft = flattened(&session)?;
    assert_ne!(soft, baseline, "Soft contour must change partial-alpha edge pixels");
    for (base, soft_px) in baseline.as_chunks::<4>().0.iter().zip(soft.as_chunks::<4>().0.iter()) {
        assert!(soft_px[3] <= base[3], "contour falloff must not raise edge alpha");
        if base[3] < 255 {
            assert!(soft_px[3] <= base[3]);
        }
    }
    let soft_sum = alpha_sum(&soft);
    let base_sum = alpha_sum(&baseline);
    assert!(soft_sum < base_sum, "Soft contour must reduce total shadow alpha: {soft_sum} vs {base_sum}");

    // Gaussian contour tightens edges further than Soft.
    session.execute(CommandInvocation::new(
        "painter.layer.setEffects",
        json!({ "ds_contour": true, "ds_contour_kind": "gaussian", "ds_contour_range": 100 }),
    ))?;
    let gauss = flattened(&session)?;
    let gauss_sum = alpha_sum(&gauss);
    assert!(gauss_sum < soft_sum, "Gaussian contour must reduce alpha more than Soft: {gauss_sum} vs {soft_sum}");

    // Interior of the layer is untouched by the shadow contour.
    let center = (32 * 64 + 32) * 4;
    assert_eq!(&gauss[center..center + 4], &[220, 40, 40, 255]);
    Ok(())
}

#[test]
fn contour_validation_rejects_unknown_kind_and_non_object_nested_contour() -> Result<()> {
    let mut session = box_session()?;
    session.execute(CommandInvocation::new(
        "painter.layer.setEffects",
        json!({ "ds_enabled": true, "ds_contour": true, "ds_contour_kind": "soft", "ds_contour_range": 70 }),
    ))?;
    let before = active_effects(&session)?;

    for bad in [
        json!({ "ds_contour_kind": "spike" }),
        json!({ "drop_shadow": { "contour": { "kind": "spike" } } }),
        json!({ "outer_glow": { "contour": "soft" } }),
        json!({ "inner_glow": { "contour": { "kind": 42 } } }),
    ] {
        let err = session.execute(CommandInvocation::new("painter.layer.setEffects", bad));
        assert!(matches!(err, Err(EngineError::InvalidParams { .. })), "expected InvalidParams, got {err:?}");
    }
    assert_eq!(active_effects(&session)?, before, "invalid contour args must not mutate effects");

    // invalid preview also fails before mutating the layer or dropping the preview snapshot.
    session.execute(CommandInvocation::new("painter.effectsDialog.open", json!({})))?;
    let err = session.execute(CommandInvocation::new("painter.effects.preview", json!({ "ds_contour_kind": "spike" })));
    assert!(matches!(err, Err(EngineError::InvalidParams { .. })));
    assert!(session.slot::<crate::tools::PainterState>()?.active_effects_preview.is_some());
    assert_eq!(active_effects(&session)?, before);
    Ok(())
}

#[test]
fn contour_nested_payload_and_style_ops_preserve_contour() -> Result<()> {
    let mut session = box_session()?;
    let l1 = session.slot::<PainterDocumentSlot>()?.active_doc().and_then(|d| d.active_layer_id).unwrap_or(0);
    let l2 = session.execute(CommandInvocation::new("painter.layer.add", json!({ "name": "Dst" })))?.data["layer_id"]
        .as_u64()
        .unwrap_or(0);

    let expected = Contour { enabled: true, kind: ContourKind::Gaussian, anti_aliased: false, range: 80.0 };
    session.execute(CommandInvocation::new(
        "painter.layer.setEffects",
        json!({
            "id": l1,
            "outer_glow": {
                "enabled": true,
                "color": "#00FF00",
                "opacity": 100,
                "blur_radius": 10,
                "contour": { "enabled": true, "kind": "gaussian", "anti_aliased": false, "range": 80 }
            }
        }),
    ))?;
    assert_eq!(
        effects_of(
            session.slot::<PainterDocumentSlot>()?.active_doc().ok_or_else(|| EngineError::Failed("no doc".into()))?,
            l1
        )?
        .outer_glow
        .contour,
        expected
    );

    // Copy/Paste Layer Style carries contour; Scale Effects preserves the percentage range.
    session.execute(CommandInvocation::new("painter.layer.copyStyle", json!({ "id": l1 })))?;
    session.execute(CommandInvocation::new("painter.layer.pasteStyle", json!({ "ids": [l2] })))?;
    {
        let slot = session.slot::<PainterDocumentSlot>()?;
        let doc = slot.active_doc().ok_or_else(|| EngineError::Failed("no doc".into()))?;
        let dst = doc.layer(l2).ok_or_else(|| EngineError::Failed("dst missing".into()))?;
        assert_eq!(dst.effects.outer_glow.contour, expected);
    }
    session
        .execute(CommandInvocation::new("painter.layer.scaleEffects", json!({ "id": l2, "scale_percent": 200.0 })))?;
    {
        let slot = session.slot::<PainterDocumentSlot>()?;
        let doc = slot.active_doc().ok_or_else(|| EngineError::Failed("no doc".into()))?;
        let dst = doc.layer(l2).ok_or_else(|| EngineError::Failed("dst missing".into()))?;
        assert_eq!(dst.effects.outer_glow.contour, expected);
        assert!((dst.effects.outer_glow.blur_radius - 20.0).abs() < 1e-4);
    }
    Ok(())
}

#[test]
fn contour_dialog_fields_tabs_live_preview_cancel_and_commit_one_undo() -> Result<()> {
    let mut session = box_session()?;
    session
        .execute(CommandInvocation::new("painter.layer.setEffects", json!({ "ds_enabled": true, "ds_blur": 12 })))?;
    let baseline = flattened(&session)?;
    let baseline_effects = active_effects(&session)?;

    session.execute(CommandInvocation::new("painter.effectsDialog.open", json!({ "tab": "drop_shadow" })))?;
    {
        let ui = session.slot::<UiState>()?;
        let dlg = ui.dialogs.last().ok_or_else(|| EngineError::Failed("dialog missing".into()))?;
        assert_eq!(dlg.fields.get("ds_contour"), Some(&json!(false)));
        assert_eq!(dlg.fields.get("ds_contour_kind"), Some(&json!("soft")));
        assert_eq!(dlg.fields.get("ds_contour_range"), Some(&json!(50.0)));
        assert_eq!(dlg.fields.get("ds_contour_aa"), Some(&json!(true)));
        for (tab, pfx) in [
            ("drop_shadow", "ds"),
            ("inner_shadow", "is"),
            ("outer_glow", "og"),
            ("inner_glow", "ig"),
            ("bevel_emboss", "bv"),
        ] {
            let tab_spec = dlg.tabs.iter().find(|t| t.id == tab).ok_or_else(|| EngineError::Failed(tab.into()))?;
            for suffix in ["contour", "contour_kind", "contour_aa", "contour_range"] {
                let key = format!("{pfx}_{suffix}");
                assert!(tab_spec.fields.contains(&key), "{tab} missing `{key}`");
                assert!(dlg.field_specs.iter().any(|spec| spec.key == key), "dialog field_specs missing `{key}`");
                assert!(dlg.fields.contains_key(&key), "dialog initial fields missing `{key}`");
            }
        }
        let kind_spec = dlg
            .field_specs
            .iter()
            .find(|spec| spec.key == "ds_contour_kind")
            .ok_or_else(|| EngineError::Failed("missing contour kind spec".into()))?;
        let DialogFieldKind::LocalizedSelect { options } = &kind_spec.kind else {
            return Err(EngineError::Failed("contour kind must be LocalizedSelect".into()));
        };
        let values: Vec<&str> = options.iter().map(|o| o.value.as_str()).collect();
        assert_eq!(values, vec!["linear", "soft", "gaussian"]);

        assert_eq!(dlg.field_groups.len(), 5, "one composite contour group per contour-capable effect");
        for (pfx, id) in [
            ("ds", "ds_contour_group"),
            ("is", "is_contour_group"),
            ("og", "og_contour_group"),
            ("ig", "ig_contour_group"),
            ("bv", "bv_contour_group"),
        ] {
            let group = dlg
                .field_groups
                .iter()
                .find(|group| group.id == id)
                .ok_or_else(|| EngineError::Failed(format!("missing group `{id}`")))?;
            assert_eq!(group.kind, DialogFieldGroupKind::Contour);
            assert_eq!(group.label_key.as_deref(), Some("painter.fx.contour"));
            assert_eq!(
                group.fields,
                vec![
                    format!("{pfx}_contour"),
                    format!("{pfx}_contour_kind"),
                    format!("{pfx}_contour_aa"),
                    format!("{pfx}_contour_range")
                ]
            );
        }
    }

    // Live preview via dialog fields changes pixels; Cancel restores original effects.
    for (field, value) in
        [("ds_contour", json!(true)), ("ds_contour_kind", json!("gaussian")), ("ds_contour_range", json!(100))]
    {
        session.execute(CommandInvocation::new("ui.dialog.setField", json!({ "field": field, "value": value })))?;
    }
    let previewed = flattened(&session)?;
    assert_ne!(previewed, baseline, "live preview must update canvas pixels");
    session.execute(CommandInvocation::new("ui.dialog.cancel", json!({})))?;
    assert_eq!(active_effects(&session)?, baseline_effects);
    assert_eq!(flattened(&session)?, baseline);

    // Re-open, set fields and Apply -> 1 Undo step; Undo restores baseline.
    session.execute(CommandInvocation::new("painter.effectsDialog.open", json!({ "tab": "drop_shadow" })))?;
    for (field, value) in
        [("ds_contour", json!(true)), ("ds_contour_kind", json!("gaussian")), ("ds_contour_range", json!(100))]
    {
        session.execute(CommandInvocation::new("ui.dialog.setField", json!({ "field": field, "value": value })))?;
    }
    let undo_before = session.history_depth().0;
    session.execute(CommandInvocation::new("ui.dialog.confirm", json!({})))?;
    assert_eq!(session.history_depth().0, undo_before + 1, "Apply must record exactly one Undo step");
    assert_eq!(
        active_effects(&session)?.drop_shadow.contour,
        Contour { enabled: true, kind: ContourKind::Gaussian, anti_aliased: true, range: 100.0 }
    );
    assert_eq!(flattened(&session)?, previewed);
    session.undo()?;
    assert_eq!(active_effects(&session)?, baseline_effects);
    assert_eq!(flattened(&session)?, baseline);
    Ok(())
}
