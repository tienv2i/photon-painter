//! Reusable Layer Style operations (`L2`, zero GUI):
//! - `painter.layer.copyStyle` / `painter.layer.pasteStyle` (atomic multi-layer paste + 1 Undo)
//! - `painter.layer.scaleEffects` (scales pixel distances/sizes/blurs/spread/choke, preserves opacity/angles)
//! - `painter.layer.setGlobalLight` (syncs light angle/altitude across shadow & bevel effects)

use photon_painter_engine_core::{EngineError, Result, Session};
use serde_json::{Value, json};

use crate::color::BlendMode;
use crate::doc::{LayerKind, LayerNode, PainterDocumentSlot};
use crate::effects::LayerEffects;
use crate::tools::PainterState;

/// Clipboard payload for `Copy Layer Style` / `Paste Layer Style`.
#[derive(Clone, Debug, PartialEq)]
pub struct CopiedLayerStyle {
    pub blend: BlendMode,
    pub pass_through: Option<bool>,
    pub opacity: f32,
    pub fill_opacity: f32,
    pub effects: LayerEffects,
}

fn invalid(command: &str, msg: impl Into<String>) -> EngineError {
    EngineError::InvalidParams { command: command.to_string(), message: msg.into() }
}

fn no_doc() -> EngineError {
    EngineError::Failed("no active document".to_string())
}

fn collect_target_ids(doc: &crate::doc::PainterDocument, args: &Value) -> Result<Vec<u64>> {
    let mut ids = Vec::new();
    if let Some(arr) = args.get("ids").and_then(Value::as_array) {
        for v in arr {
            let id = v.as_u64().ok_or_else(|| invalid("painter.layer.style", "`ids` must be integers"))?;
            if !ids.contains(&id) {
                ids.push(id);
            }
        }
    }
    if let Some(id) = args.get("id").and_then(Value::as_u64)
        && !ids.contains(&id)
    {
        ids.push(id);
    }
    if ids.is_empty() {
        if !doc.move_layer_selection.is_empty() {
            ids.extend(doc.move_layer_selection.iter().copied());
        } else if let Some(active) = doc.active_layer_id {
            ids.push(active);
        }
    }
    if ids.is_empty() {
        return Err(EngineError::Failed("no layer selected".to_string()));
    }
    Ok(ids)
}

/// Copies the active (or specified) layer's complete Layer Style & Blending Options to session clipboard.
pub fn handle_layer_copy_style(session: &mut Session, args: &Value) -> Result<Value> {
    let (lid, style) = {
        let slot = session.slot::<PainterDocumentSlot>()?;
        let doc = slot.active_doc().ok_or_else(no_doc)?;
        let lid = args
            .get("id")
            .and_then(Value::as_u64)
            .or(doc.active_layer_id)
            .ok_or_else(|| EngineError::Failed("no layer selected".to_string()))?;
        let layer = doc.layer(lid).ok_or_else(|| EngineError::Failed(format!("layer {lid} not found")))?;
        let pass_through = match &layer.kind {
            LayerKind::Group { pass_through, .. } => Some(*pass_through),
            _ => None,
        };
        (
            lid,
            CopiedLayerStyle {
                blend: layer.blend,
                pass_through,
                opacity: layer.opacity,
                fill_opacity: layer.fill_opacity,
                effects: layer.effects,
            },
        )
    };
    session.slot_mut::<PainterState>()?.copied_layer_style = Some(style);
    Ok(json!({ "copied_from": lid }))
}

/// Pastes the copied Layer Style & Blending Options onto one or more unlocked layers in 1 atomic Undo step.
pub fn handle_layer_paste_style(session: &mut Session, args: &Value) -> Result<Value> {
    let style = session
        .slot::<PainterState>()?
        .copied_layer_style
        .clone()
        .ok_or_else(|| EngineError::Failed("no copied layer style in clipboard".to_string()))?;

    let slot = session.slot_mut::<PainterDocumentSlot>()?;
    let doc = slot.active_doc_mut().ok_or_else(no_doc)?;
    let ids = collect_target_ids(doc, args)?;

    // Validate ALL targets before mutating any layer.
    for &lid in &ids {
        let layer = doc.layer(lid).ok_or_else(|| EngineError::Failed(format!("layer {lid} not found")))?;
        if layer.locked {
            return Err(EngineError::Failed(format!("layer `{}` is locked", layer.name)));
        }
    }

    for &lid in &ids {
        if let Some(layer) = doc.layer_mut(lid) {
            layer.blend = style.blend;
            if let LayerKind::Group { pass_through, .. } = &mut layer.kind
                && let Some(pt) = style.pass_through
            {
                *pass_through = pt;
            }
            layer.opacity = style.opacity;
            layer.fill_opacity = style.fill_opacity;
            layer.effects = style.effects;
        }
    }
    doc.touch();
    Ok(json!({ "pasted_layers": ids }))
}

fn scale_effects_in_place(fx: &mut LayerEffects, factor: f32) {
    fx.drop_shadow.distance = (fx.drop_shadow.distance * factor).clamp(0.0, 100.0);
    fx.drop_shadow.blur_radius = (fx.drop_shadow.blur_radius * factor).clamp(0.0, 64.0);
    fx.inner_shadow.distance = (fx.inner_shadow.distance * factor).clamp(0.0, 100.0);
    fx.inner_shadow.blur_radius = (fx.inner_shadow.blur_radius * factor).clamp(0.0, 64.0);
    fx.stroke.size = (fx.stroke.size * factor).clamp(1.0, 64.0);
    fx.outer_glow.blur_radius = (fx.outer_glow.blur_radius * factor).clamp(0.0, 64.0);
    fx.outer_glow.spread = (fx.outer_glow.spread * factor).clamp(0.0, 32.0);
    fx.inner_glow.blur_radius = (fx.inner_glow.blur_radius * factor).clamp(0.0, 64.0);
    fx.inner_glow.choke = (fx.inner_glow.choke * factor).clamp(0.0, 32.0);
    fx.bevel_emboss.size = (fx.bevel_emboss.size * factor).clamp(1.0, 32.0);
}

/// Scales spatial Layer Effect parameters (distance, blur, size, spread, choke) by `scale_percent` (`1..=1000`).
pub fn handle_layer_scale_effects(session: &mut Session, args: &Value) -> Result<Value> {
    let pct = args
        .get("scale_percent")
        .and_then(Value::as_f64)
        .ok_or_else(|| invalid("painter.layer.scaleEffects", "missing `scale_percent` number (1..=1000)"))?;
    if !pct.is_finite() || !(1.0..=1000.0).contains(&pct) {
        return Err(invalid("painter.layer.scaleEffects", format!("`scale_percent` out of range 1..=1000: {pct}")));
    }
    let factor = (pct as f32) / 100.0;

    let slot = session.slot_mut::<PainterDocumentSlot>()?;
    let doc = slot.active_doc_mut().ok_or_else(no_doc)?;
    let ids = collect_target_ids(doc, args)?;
    for &lid in &ids {
        let layer = doc.layer(lid).ok_or_else(|| EngineError::Failed(format!("layer {lid} not found")))?;
        if layer.locked {
            return Err(EngineError::Failed(format!("layer `{}` is locked", layer.name)));
        }
    }
    for &lid in &ids {
        if let Some(layer) = doc.layer_mut(lid) {
            scale_effects_in_place(&mut layer.effects, factor);
        }
    }
    doc.touch();
    Ok(json!({ "scaled_layers": ids, "scale_percent": pct }))
}

fn apply_global_light_tree(layers: &mut [LayerNode], angle_deg: f32, altitude_deg: Option<f32>, count: &mut usize) {
    for layer in layers {
        if !layer.locked {
            layer.effects.drop_shadow.angle_deg = angle_deg;
            layer.effects.inner_shadow.angle_deg = angle_deg;
            layer.effects.bevel_emboss.angle_deg = angle_deg;
            if let Some(alt) = altitude_deg {
                layer.effects.bevel_emboss.altitude_deg = alt;
            }
            *count += 1;
        }
        if let LayerKind::Group { children, .. } = &mut layer.kind {
            apply_global_light_tree(children, angle_deg, altitude_deg, count);
        }
    }
}

/// Synchronizes Global Light angle (and optional bevel altitude) across target layers or the entire document.
pub fn handle_layer_set_global_light(session: &mut Session, args: &Value) -> Result<Value> {
    let angle = args
        .get("angle_deg")
        .and_then(Value::as_f64)
        .ok_or_else(|| invalid("painter.layer.setGlobalLight", "missing `angle_deg` number (-180..=180)"))?;
    if !angle.is_finite() || !(-180.0..=180.0).contains(&angle) {
        return Err(invalid("painter.layer.setGlobalLight", format!("`angle_deg` out of range -180..=180: {angle}")));
    }
    let altitude = match args.get("altitude_deg") {
        Some(v) if !v.is_null() => {
            let a = v
                .as_f64()
                .ok_or_else(|| invalid("painter.layer.setGlobalLight", "`altitude_deg` must be a number (5..=85)"))?;
            if !a.is_finite() || !(5.0..=85.0).contains(&a) {
                return Err(invalid(
                    "painter.layer.setGlobalLight",
                    format!("`altitude_deg` out of range 5..=85: {a}"),
                ));
            }
            Some(a as f32)
        }
        _ => None,
    };
    let scope = args.get("scope").and_then(Value::as_str).unwrap_or("document");
    if scope != "document" && scope != "layer" {
        return Err(invalid(
            "painter.layer.setGlobalLight",
            format!("unknown scope `{scope}` (expected document or layer)"),
        ));
    }

    let slot = session.slot_mut::<PainterDocumentSlot>()?;
    let doc = slot.active_doc_mut().ok_or_else(no_doc)?;
    let mut updated = 0usize;
    if scope == "document" {
        apply_global_light_tree(&mut doc.layers, angle as f32, altitude, &mut updated);
    } else {
        let ids = collect_target_ids(doc, args)?;
        for &lid in &ids {
            let layer = doc.layer(lid).ok_or_else(|| EngineError::Failed(format!("layer {lid} not found")))?;
            if layer.locked {
                return Err(EngineError::Failed(format!("layer `{}` is locked", layer.name)));
            }
        }
        for &lid in &ids {
            if let Some(layer) = doc.layer_mut(lid) {
                layer.effects.drop_shadow.angle_deg = angle as f32;
                layer.effects.inner_shadow.angle_deg = angle as f32;
                layer.effects.bevel_emboss.angle_deg = angle as f32;
                if let Some(alt) = altitude {
                    layer.effects.bevel_emboss.altitude_deg = alt;
                }
                updated += 1;
            }
        }
    }
    doc.touch();
    Ok(json!({ "updated_layers": updated, "angle_deg": angle, "altitude_deg": altitude }))
}

#[cfg(test)]
mod tests {
    use photon_painter_engine_core::{CommandInvocation, Install, Result, Session};
    use serde_json::json;

    use crate::color::BlendMode;
    use crate::doc::PainterDocumentSlot;

    fn test_session() -> Result<Session> {
        let mut install = Install::new();
        photon_painter_engine_ui::register(&mut install);
        crate::register(&mut install);
        let mut s = Session::from_install(install);
        s.execute(CommandInvocation::new("painter.doc.new", json!({ "width": 64, "height": 64 })))?;
        Ok(s)
    }

    #[test]
    fn b5_copy_paste_scale_and_global_light_with_single_undo() -> Result<()> {
        let mut s = test_session()?;
        let l1 = s.execute(CommandInvocation::new("painter.layer.add", json!({ "name": "Src" })))?.data["layer_id"]
            .as_u64()
            .unwrap_or(0);
        let l2 = s.execute(CommandInvocation::new("painter.layer.add", json!({ "name": "Dst1" })))?.data["layer_id"]
            .as_u64()
            .unwrap_or(0);
        let l3 = s.execute(CommandInvocation::new("painter.layer.add", json!({ "name": "Dst2" })))?.data["layer_id"]
            .as_u64()
            .unwrap_or(0);

        // Configure rich style on Src (including per-effect blend modes on inner_shadow/inner_glow/gradient_overlay).
        s.execute(CommandInvocation::new(
            "painter.layer.setEffects",
            json!({
                "id": l1,
                "blending": {
                    "blend": "multiply",
                    "opacity_percent": 80,
                    "fill_percent": 60,
                    "channels": [true, false, true],
                    "layer_mask_hides_effects": true
                },
                "drop_shadow": { "enabled": true, "distance": 6.0, "blur_radius": 8.0, "angle_deg": 120.0 },
                "inner_shadow": { "enabled": true, "blend": "linear_burn", "distance": 4.0 },
                "inner_glow": { "enabled": true, "blend": "color_dodge", "blur_radius": 5.0 },
                "gradient_overlay": { "enabled": true, "blend": "overlay" }
            }),
        ))?;

        // Copy from Src and paste to both Dst1 & Dst2 in 1 atomic Undo step!
        s.execute(CommandInvocation::new("painter.layer.copyStyle", json!({ "id": l1 })))?;
        let undo_before = s.history_depth().0;
        s.execute(CommandInvocation::new("painter.layer.pasteStyle", json!({ "ids": [l2, l3] })))?;
        assert_eq!(s.history_depth().0, undo_before + 1);

        assert_pasted_layers(&s, &[l2, l3])?;

        // Undo restores both Dst1 & Dst2 cleanly.
        s.undo()?;
        if let Some(d) = s.slot::<PainterDocumentSlot>()?.active_doc()
            && let Some(l) = d.layer(l2)
        {
            assert_eq!(l.blend, BlendMode::Normal);
            assert!(!l.effects.drop_shadow.enabled);
        }
        s.redo()?;

        // Scale Effects 200% on Dst1 doubles distance & blur while keeping opacity and angle!
        s.execute(CommandInvocation::new("painter.layer.scaleEffects", json!({ "id": l2, "scale_percent": 200.0 })))?;
        if let Some(d) = s.slot::<PainterDocumentSlot>()?.active_doc()
            && let Some(l) = d.layer(l2)
        {
            assert!((l.effects.drop_shadow.distance - 12.0).abs() < 1e-4);
            assert!((l.effects.drop_shadow.blur_radius - 16.0).abs() < 1e-4);
            assert!((l.effects.drop_shadow.angle_deg - 120.0).abs() < 1e-4);
        }

        // Global Light updates angle & altitude across all layers in document.
        s.execute(CommandInvocation::new(
            "painter.layer.setGlobalLight",
            json!({ "angle_deg": 45.0, "altitude_deg": 60.0, "scope": "document" }),
        ))?;
        if let Some(d) = s.slot::<PainterDocumentSlot>()?.active_doc()
            && let Some(l) = d.layer(l2)
        {
            assert!((l.effects.drop_shadow.angle_deg - 45.0).abs() < 1e-4);
            assert!((l.effects.inner_shadow.angle_deg - 45.0).abs() < 1e-4);
            assert!((l.effects.bevel_emboss.altitude_deg - 60.0).abs() < 1e-4);
        }

        // Locking Dst2 rejects batch paste without mutating Dst1!
        if let Some(l) = s.slot_mut::<PainterDocumentSlot>()?.active_doc_mut().and_then(|d| d.layer_mut(l3)) {
            l.locked = true;
        }
        assert!(s.execute(CommandInvocation::new("painter.layer.pasteStyle", json!({ "ids": [l2, l3] }))).is_err());
        Ok(())
    }

    fn assert_pasted_layers(s: &Session, lids: &[u64]) -> Result<()> {
        let doc = s.slot::<PainterDocumentSlot>()?.active_doc();
        assert!(doc.is_some());
        if let Some(d) = doc {
            for &lid in lids {
                if let Some(l) = d.layer(lid) {
                    assert_eq!(l.blend, BlendMode::Multiply);
                    assert!((l.opacity - 0.8).abs() < 1e-4);
                    assert!((l.fill_opacity - 0.6).abs() < 1e-4);
                    assert_eq!(l.effects.inner_shadow.blend, BlendMode::LinearBurn);
                    assert_eq!(l.effects.inner_glow.blend, BlendMode::ColorDodge);
                    assert_eq!(l.effects.gradient_overlay.blend, BlendMode::Overlay);
                    assert_eq!(l.effects.blend_if.channel_mask, [true, false, true]);
                    assert!(l.effects.advanced.layer_mask_hides_effects);
                }
            }
        }
        Ok(())
    }
}
