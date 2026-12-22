//! General Blending validation, structured `blending` payload parsing, and JSON schemas (`L2`).
//!
//! Supports both the Layer Style dialog fields (`blend_mode`, `opacity_percent`,
//! `fill_opacity_percent`, `bif_ch_*`) and the structured `blending` JSON object for CLI/MCP,
//! rejecting invalid modes, out-of-range percents, or conflicting aliases before any mutation.

use photon_painter_engine_core::{EngineError, Result};
use photon_painter_engine_ui::DialogChoice;
use serde_json::{Value, json};

use crate::color::BlendMode;
use crate::doc::{LayerKind, LayerNode};

/// Canonical Layer Style tab IDs in display order.
pub const LAYER_STYLE_TAB_IDS: &[&str] = &[
    "blending",
    "drop_shadow",
    "inner_shadow",
    "stroke",
    "color_overlay",
    "gradient_overlay",
    "outer_glow",
    "inner_glow",
    "bevel_emboss",
];

fn invalid(command: &str, msg: impl Into<String>) -> EngineError {
    EngineError::InvalidParams { command: command.to_string(), message: msg.into() }
}

/// Validates an optional `tab` parameter for `painter.effectsDialog.open`.
pub fn parse_layer_style_tab(args: &Value, cmd_id: &str) -> Result<&'static str> {
    let Some(raw) = args.get("tab") else {
        return Ok("drop_shadow");
    };
    let Some(s) = raw.as_str() else {
        return Err(invalid(cmd_id, "`tab` must be a string"));
    };
    let norm = s.trim().to_ascii_lowercase();
    LAYER_STYLE_TAB_IDS
        .iter()
        .copied()
        .find(|&id| id == norm)
        .ok_or_else(|| invalid(cmd_id, format!("unknown Layer Style tab `{s}`")))
}

/// Builds localized `DialogChoice` options for the General Blending `Blend Mode` selector.
pub fn blend_mode_choices(is_group: bool) -> Vec<DialogChoice> {
    let mut out = Vec::with_capacity(BlendMode::all().len() + usize::from(is_group));
    if is_group {
        out.push(DialogChoice { value: "pass_through".to_string(), label: "painter.blend.pass_through".to_string() });
    }
    for &mode in BlendMode::all() {
        out.push(DialogChoice { value: mode.key().to_string(), label: mode.i18n_key().to_string() });
    }
    out
}

/// Partial Blend If update for one channel (`0 = Gray`, `1 = Red`, `2 = Green`, `3 = Blue`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BlendIfChannelPatch {
    pub channel_idx: usize,
    pub this_layer: Option<([u8; 2], [u8; 2])>,
    pub underlying: Option<([u8; 2], [u8; 2])>,
}

/// Validated General/Advanced Blending changes parsed from command arguments.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ParsedBlendingPatch {
    /// `(blend_mode, optional_pass_through)` when blend mode was explicitly supplied.
    pub blend: Option<(BlendMode, Option<bool>)>,
    /// Layer opacity in `0.0..=1.0`.
    pub opacity: Option<f32>,
    /// Layer fill opacity in `0.0..=1.0`.
    pub fill_opacity: Option<f32>,
    /// RGB output channel write mask `[R, G, B]`.
    pub channels: Option<[bool; 3]>,
    /// `true` when `blending.blend_if: null` explicitly resets all Blend If ranges.
    pub clear_blend_if: bool,
    /// Per-channel Blend If patches (`Gray` / `Red` / `Green` / `Blue`).
    pub blend_if_channels: Vec<BlendIfChannelPatch>,
}

impl ParsedBlendingPatch {
    /// Applies validated blending fields onto `layer` (preserving `Group.pass_through`).
    pub fn apply_to_layer(&self, layer: &mut LayerNode) {
        if let Some((mode, pt)) = self.blend {
            layer.blend = mode;
            if let (Some(pass_through), LayerKind::Group { pass_through: slot, .. }) = (pt, &mut layer.kind) {
                *slot = pass_through;
            }
        }
        if let Some(op) = self.opacity {
            layer.opacity = op;
        }
        if let Some(fo) = self.fill_opacity {
            layer.fill_opacity = fo;
        }
        if let Some(ch) = self.channels {
            layer.effects.blend_if.channel_mask = ch;
        }
        if self.clear_blend_if {
            layer.effects.blend_if.reset_ranges();
        }
        for cp in &self.blend_if_channels {
            let mut cur = layer.effects.blend_if.channel(cp.channel_idx);
            if let Some((b, w)) = cp.this_layer {
                cur.this_black = b;
                cur.this_white = w;
            }
            if let Some((b, w)) = cp.underlying {
                cur.under_black = b;
                cur.under_white = w;
            }
            layer.effects.blend_if.set_channel(cp.channel_idx, cur);
        }
    }
}

fn parse_blend_str(raw: &str, is_group: bool, cmd_id: &str) -> Result<(BlendMode, Option<bool>)> {
    let norm = raw.trim().to_ascii_lowercase().replace([' ', '-'], "_");
    if norm == "pass_through" || norm == "passthrough" {
        if !is_group {
            return Err(invalid(cmd_id, "`pass_through` blend mode is only valid for Group layers"));
        }
        return Ok((BlendMode::Normal, Some(true)));
    }
    let mode = BlendMode::parse(&norm).ok_or_else(|| invalid(cmd_id, format!("unknown blend mode `{raw}`")))?;
    Ok((mode, if is_group { Some(false) } else { None }))
}

fn parse_percent_strict(val: &Value, key: &str, cmd_id: &str) -> Result<f32> {
    let n = val
        .as_f64()
        .or_else(|| val.as_str().and_then(|s| s.trim().parse::<f64>().ok()))
        .ok_or_else(|| invalid(cmd_id, format!("`{key}` must be a number in 0..=100")))?;
    if !n.is_finite() || !(0.0..=100.0).contains(&n) {
        return Err(invalid(cmd_id, format!("`{key}` must be within 0..=100, got {n}")));
    }
    Ok((n as f32) / 100.0)
}

fn parse_legacy_opacity(val: &Value, key: &str, cmd_id: &str) -> Result<f32> {
    let n = val
        .as_f64()
        .or_else(|| val.as_str().and_then(|s| s.trim().parse::<f64>().ok()))
        .ok_or_else(|| invalid(cmd_id, format!("`{key}` must be a number")))?;
    if !n.is_finite() || !(0.0..=100.0).contains(&n) {
        return Err(invalid(cmd_id, format!("`{key}` out of range: {n}")));
    }
    let v = n as f32;
    Ok(if v > 1.0 { (v / 100.0).clamp(0.0, 1.0) } else { v.clamp(0.0, 1.0) })
}

fn parse_channels_array(val: &Value, cmd_id: &str) -> Result<[bool; 3]> {
    let arr = val.as_array().ok_or_else(|| invalid(cmd_id, "`blending.channels` must be a 3-boolean array"))?;
    if arr.len() != 3 {
        return Err(invalid(cmd_id, "`blending.channels` must contain exactly 3 booleans [R, G, B]"));
    }
    let r = arr[0].as_bool().ok_or_else(|| invalid(cmd_id, "`blending.channels[0]` must be boolean"))?;
    let g = arr[1].as_bool().ok_or_else(|| invalid(cmd_id, "`blending.channels[1]` must be boolean"))?;
    let b = arr[2].as_bool().ok_or_else(|| invalid(cmd_id, "`blending.channels[2]` must be boolean"))?;
    Ok([r, g, b])
}

/// Validates and parses General/Advanced Blending fields from `args` before any state mutation.
pub fn parse_blending_patch(args: &Value, is_group: bool, cmd_id: &str) -> Result<ParsedBlendingPatch> {
    let mut patch = ParsedBlendingPatch::default();
    let blending_obj = match args.get("blending") {
        Some(v) if !v.is_null() => Some(v.as_object().ok_or_else(|| invalid(cmd_id, "`blending` must be an object"))?),
        _ => None,
    };

    // Blend Mode: `blend_mode` (dialog) vs `blending.blend` (structured API).
    let flat_blend = args.get("blend_mode");
    let nested_blend = blending_obj.and_then(|o| o.get("blend"));
    if flat_blend.is_some() && nested_blend.is_some() {
        return Err(invalid(cmd_id, "cannot specify both `blend_mode` and `blending.blend`"));
    }
    if let Some(raw) = flat_blend.or(nested_blend) {
        let s = raw.as_str().ok_or_else(|| invalid(cmd_id, "`blend` must be a string"))?;
        patch.blend = Some(parse_blend_str(s, is_group, cmd_id)?);
    }

    // Layer Opacity: `opacity_percent` (dialog), `blending.opacity_percent`, or legacy `opacity`.
    let flat_op_pct = args.get("opacity_percent");
    let nested_op_pct = blending_obj.and_then(|o| o.get("opacity_percent"));
    let legacy_op = args.get("opacity");
    let op_count =
        usize::from(flat_op_pct.is_some()) + usize::from(nested_op_pct.is_some()) + usize::from(legacy_op.is_some());
    if op_count > 1 {
        return Err(invalid(
            cmd_id,
            "conflicting opacity parameters (use one of `opacity_percent`, `blending.opacity_percent`, or `opacity`)",
        ));
    }
    if let Some(v) = flat_op_pct {
        patch.opacity = Some(parse_percent_strict(v, "opacity_percent", cmd_id)?);
    } else if let Some(v) = nested_op_pct {
        patch.opacity = Some(parse_percent_strict(v, "blending.opacity_percent", cmd_id)?);
    } else if let Some(v) = legacy_op {
        patch.opacity = Some(parse_legacy_opacity(v, "opacity", cmd_id)?);
    }

    // Fill Opacity: `fill_opacity_percent` (dialog), `blending.fill_percent`, or legacy `fill_opacity`.
    let flat_fill_pct = args.get("fill_opacity_percent");
    let nested_fill_pct = blending_obj.and_then(|o| o.get("fill_percent"));
    let legacy_fill = args.get("fill_opacity");
    let fill_count = usize::from(flat_fill_pct.is_some())
        + usize::from(nested_fill_pct.is_some())
        + usize::from(legacy_fill.is_some());
    if fill_count > 1 {
        return Err(invalid(
            cmd_id,
            "conflicting fill opacity parameters (use one of `fill_opacity_percent`, `blending.fill_percent`, or `fill_opacity`)",
        ));
    }
    if let Some(v) = flat_fill_pct {
        patch.fill_opacity = Some(parse_percent_strict(v, "fill_opacity_percent", cmd_id)?);
    } else if let Some(v) = nested_fill_pct {
        patch.fill_opacity = Some(parse_percent_strict(v, "blending.fill_percent", cmd_id)?);
    } else if let Some(v) = legacy_fill {
        patch.fill_opacity = Some(parse_legacy_opacity(v, "fill_opacity", cmd_id)?);
    }

    // Channels: `blending.channels` vs flat `bif_ch_r/g/b`.
    let has_flat_ch =
        args.get("bif_ch_r").is_some() || args.get("bif_ch_g").is_some() || args.get("bif_ch_b").is_some();
    if let Some(ch_val) = blending_obj.and_then(|o| o.get("channels")) {
        if has_flat_ch {
            return Err(invalid(cmd_id, "cannot specify both `blending.channels` and `bif_ch_*`"));
        }
        patch.channels = Some(parse_channels_array(ch_val, cmd_id)?);
    }

    // Blend If: `blending.blend_if` vs flat `bif_this_*` / `bif_under_*`.
    let has_flat_bif = args.get("bif_this_black").is_some()
        || args.get("bif_this_white").is_some()
        || args.get("bif_under_black").is_some()
        || args.get("bif_under_white").is_some();
    if let Some(bif_val) = blending_obj.and_then(|o| o.get("blend_if")) {
        if has_flat_bif {
            return Err(invalid(cmd_id, "cannot specify both `blending.blend_if` and `bif_*`"));
        }
        if bif_val.is_null() {
            patch.clear_blend_if = true;
        } else {
            patch.blend_if_channels = parse_blend_if_array(bif_val, cmd_id)?;
        }
    }

    Ok(patch)
}

fn parse_blend_if_channel_idx(raw: &str, cmd_id: &str) -> Result<usize> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "gray" | "grey" => Ok(0),
        "red" | "r" => Ok(1),
        "green" | "g" => Ok(2),
        "blue" | "b" => Ok(3),
        other => Err(invalid(cmd_id, format!("unknown Blend If channel `{other}` (expected gray, red, green, blue)"))),
    }
}

fn parse_blend_if_side(val: &Value, key: &str, cmd_id: &str) -> Result<([u8; 2], [u8; 2])> {
    let arr =
        val.as_array().ok_or_else(|| invalid(cmd_id, format!("`{key}` must be a 2- or 4-element integer array")))?;
    let parse_u8 = |v: &Value| -> Result<u8> {
        let n = v.as_u64().ok_or_else(|| invalid(cmd_id, format!("`{key}` values must be integers in 0..=255")))?;
        if n > 255 {
            return Err(invalid(cmd_id, format!("`{key}` value {n} out of range 0..=255")));
        }
        Ok(n as u8)
    };
    match arr.len() {
        2 => {
            let b = parse_u8(&arr[0])?;
            let w = parse_u8(&arr[1])?;
            Ok(([b, b], [w, w]))
        }
        4 => {
            let b0 = parse_u8(&arr[0])?;
            let b1 = parse_u8(&arr[1])?;
            let w0 = parse_u8(&arr[2])?;
            let w1 = parse_u8(&arr[3])?;
            if b0 > b1 {
                return Err(invalid(cmd_id, format!("`{key}` inverted black split pair [{b0}, {b1}]")));
            }
            if w0 > w1 {
                return Err(invalid(cmd_id, format!("`{key}` inverted white split pair [{w0}, {w1}]")));
            }
            Ok(([b0, b1], [w0, w1]))
        }
        len => Err(invalid(cmd_id, format!("`{key}` expected 2 or 4 integers, got {len}"))),
    }
}

fn parse_blend_if_array(val: &Value, cmd_id: &str) -> Result<Vec<BlendIfChannelPatch>> {
    let arr = val.as_array().ok_or_else(|| invalid(cmd_id, "`blending.blend_if` must be an array or null"))?;
    let mut seen = [false; 4];
    let mut out = Vec::with_capacity(arr.len());
    for entry in arr {
        let obj = entry.as_object().ok_or_else(|| invalid(cmd_id, "`blending.blend_if` entries must be objects"))?;
        let ch_raw = obj
            .get("channel")
            .and_then(Value::as_str)
            .ok_or_else(|| invalid(cmd_id, "`blending.blend_if` entry missing `channel` string"))?;
        let ch_idx = parse_blend_if_channel_idx(ch_raw, cmd_id)?;
        if seen[ch_idx] {
            return Err(invalid(cmd_id, format!("duplicate Blend If channel `{ch_raw}`")));
        }
        seen[ch_idx] = true;
        let this_layer = obj.get("this_layer").map(|v| parse_blend_if_side(v, "this_layer", cmd_id)).transpose()?;
        let underlying = obj.get("underlying").map(|v| parse_blend_if_side(v, "underlying", cmd_id)).transpose()?;
        out.push(BlendIfChannelPatch { channel_idx: ch_idx, this_layer, underlying });
    }
    Ok(out)
}

fn blend_mode_enum_values() -> Vec<Value> {
    let mut vals = vec![json!("pass_through")];
    vals.extend(BlendMode::all().iter().map(|m| json!(m.key())));
    vals
}

/// Shared JSON schema for `painter.layer.setEffects` and `painter.effects.preview`.
pub fn effects_command_schema(include_id: bool) -> Value {
    let blend_enum = blend_mode_enum_values();
    let mut props = serde_json::Map::new();
    if include_id {
        props.insert("id".into(), json!({ "type": "integer", "minimum": 1 }));
    }
    props.insert("enabled".into(), json!({ "type": "boolean" }));
    props.insert("blend_mode".into(), json!({ "type": "string", "enum": blend_enum }));
    props.insert("opacity_percent".into(), json!({ "type": "number", "minimum": 0.0, "maximum": 100.0 }));
    props.insert("fill_opacity_percent".into(), json!({ "type": "number", "minimum": 0.0, "maximum": 100.0 }));
    props.insert("opacity".into(), json!({ "type": "number", "minimum": 0.0, "maximum": 100.0 }));
    props.insert("fill_opacity".into(), json!({ "type": "number", "minimum": 0.0, "maximum": 100.0 }));
    props.insert(
        "blending".into(),
        json!({
            "type": "object",
            "properties": {
                "blend": { "type": "string", "enum": blend_mode_enum_values() },
                "opacity_percent": { "type": "number", "minimum": 0.0, "maximum": 100.0 },
                "fill_percent": { "type": "number", "minimum": 0.0, "maximum": 100.0 },
                "channels": {
                    "type": "array",
                    "items": { "type": "boolean" },
                    "minItems": 3,
                    "maxItems": 3
                },
                "blend_if": {
                    "type": ["array", "null"],
                    "items": {
                        "type": "object",
                        "required": ["channel"],
                        "properties": {
                            "channel": { "type": "string", "enum": ["gray", "red", "green", "blue"] },
                            "this_layer": { "type": "array", "items": { "type": "integer", "minimum": 0, "maximum": 255 } },
                            "underlying": { "type": "array", "items": { "type": "integer", "minimum": 0, "maximum": 255 } }
                        }
                    }
                }
            }
        }),
    );
    props.insert("drop_shadow".into(), json!({ "type": "object" }));
    props.insert("inner_shadow".into(), json!({ "type": "object" }));
    props.insert("stroke".into(), json!({ "type": "object" }));
    props.insert("color_overlay".into(), json!({ "type": "object" }));
    props.insert("gradient_overlay".into(), json!({ "type": "object" }));
    props.insert("outer_glow".into(), json!({ "type": "object" }));
    props.insert("inner_glow".into(), json!({ "type": "object" }));
    props.insert("bevel_emboss".into(), json!({ "type": "object" }));
    props.insert("blend_if".into(), json!({ "type": "object" }));
    json!({
        "type": "object",
        "properties": Value::Object(props)
    })
}

/// JSON schema for `painter.effectsDialog.open`.
pub fn effects_dialog_open_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "id": { "type": "integer", "minimum": 1 },
            "tab": { "type": "string", "enum": LAYER_STYLE_TAB_IDS }
        }
    })
}

#[cfg(test)]
mod tests {
    use photon_painter_engine_core::{CommandInvocation, Install, Result, Session};
    use photon_painter_engine_ui::UiState;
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

    fn assert_layer_blending(
        s: &Session,
        expected_blend: BlendMode,
        expected_op: f32,
        expected_fill: f32,
    ) -> Result<()> {
        let layer = s.slot::<PainterDocumentSlot>()?.active_doc().and_then(|d| d.active_layer());
        assert!(layer.is_some());
        if let Some(l) = layer {
            assert_eq!(l.blend, expected_blend);
            assert!((l.opacity - expected_op).abs() < 1e-4, "expected opacity {expected_op}, got {}", l.opacity);
            assert!(
                (l.fill_opacity - expected_fill).abs() < 1e-4,
                "expected fill {expected_fill}, got {}",
                l.fill_opacity
            );
        }
        Ok(())
    }

    #[test]
    fn b1_percent_bounds_live_preview_toggle_cancel_and_single_undo() -> Result<()> {
        let mut s = test_session()?;

        // Unknown tab rejected before opening dialog.
        assert!(s.execute(CommandInvocation::new("painter.effectsDialog.open", json!({ "tab": "bogus" }))).is_err());

        // Open directly on blending tab.
        let opened = s.execute(CommandInvocation::new("painter.effectsDialog.open", json!({ "tab": "blending" })))?;
        assert_eq!(opened.data["tab"], json!("blending"));
        let dlg_id = s.slot::<UiState>()?.dialogs.last().map(|d| d.id).unwrap_or(0);

        // 1% opacity & 1% fill must become 0.01 (not 1.0!).
        s.execute(CommandInvocation::new(
            "ui.dialog.setField",
            json!({ "dialog_id": dlg_id, "field": "opacity_percent", "value": 1.0 }),
        ))?;
        s.execute(CommandInvocation::new(
            "ui.dialog.setField",
            json!({ "dialog_id": dlg_id, "field": "fill_opacity_percent", "value": 1.0 }),
        ))?;
        s.execute(CommandInvocation::new(
            "ui.dialog.setField",
            json!({ "dialog_id": dlg_id, "field": "blend_mode", "value": "multiply" }),
        ))?;
        assert_layer_blending(&s, BlendMode::Multiply, 0.01, 0.01)?;

        // Toggle Live Preview OFF -> restores original (Normal, 1.0, 1.0), keeping snapshot!
        s.execute(CommandInvocation::new(
            "ui.dialog.setLivePreview",
            json!({ "dialog_id": dlg_id, "enabled": false }),
        ))?;
        assert_layer_blending(&s, BlendMode::Normal, 1.0, 1.0)?;

        // Toggle Live Preview back ON -> re-applies draft (Multiply, 0.01, 0.01)!
        s.execute(CommandInvocation::new("ui.dialog.setLivePreview", json!({ "dialog_id": dlg_id, "enabled": true })))?;
        assert_layer_blending(&s, BlendMode::Multiply, 0.01, 0.01)?;

        // Confirm dialog -> 1 single Undo step!
        let undo_before = s.history_depth().0;
        s.execute(CommandInvocation::new("ui.dialog.confirm", json!({ "dialog_id": dlg_id })))?;
        assert_eq!(s.history_depth().0, undo_before + 1, "Apply must record exactly 1 Undo step");

        // Undo restores original Normal + 100% opacity + 100% fill; Redo restores Multiply + 1%.
        s.undo()?;
        assert_layer_blending(&s, BlendMode::Normal, 1.0, 1.0)?;
        s.redo()?;
        assert_layer_blending(&s, BlendMode::Multiply, 0.01, 0.01)?;
        Ok(())
    }

    #[test]
    fn b1_structured_blending_validation_and_locked_layer() -> Result<()> {
        let mut s = test_session()?;

        // Reject invalid blend mode, pass_through on raster, out-of-range percent, conflicting keys.
        assert!(
            s.execute(CommandInvocation::new("painter.layer.setEffects", json!({ "blending": { "blend": "bogus" } })))
                .is_err()
        );
        assert!(
            s.execute(CommandInvocation::new(
                "painter.layer.setEffects",
                json!({ "blending": { "blend": "pass_through" } }),
            ))
            .is_err()
        );
        assert!(
            s.execute(CommandInvocation::new(
                "painter.layer.setEffects",
                json!({ "blending": { "opacity_percent": 150 } }),
            ))
            .is_err()
        );
        assert!(
            s.execute(CommandInvocation::new(
                "painter.layer.setEffects",
                json!({ "opacity_percent": 50, "blending": { "opacity_percent": 50 } }),
            ))
            .is_err()
        );

        // Structured blending payload works cleanly.
        s.execute(CommandInvocation::new(
            "painter.layer.setEffects",
            json!({
                "blending": {
                    "blend": "screen",
                    "opacity_percent": 50,
                    "fill_percent": 25,
                    "channels": [true, false, true]
                }
            }),
        ))?;
        {
            let layer = s.slot::<PainterDocumentSlot>()?.active_doc().and_then(|d| d.active_layer());
            assert!(layer.is_some());
            if let Some(l) = layer {
                assert_eq!(l.blend, BlendMode::Screen);
                assert!((l.opacity - 0.5).abs() < 1e-4);
                assert!((l.fill_opacity - 0.25).abs() < 1e-4);
                assert_eq!(l.effects.blend_if.channel_mask, [true, false, true]);
            }
        }

        // Locked layer rejected without mutation.
        let lid = s.slot::<PainterDocumentSlot>()?.active_doc().and_then(|d| d.active_layer_id).unwrap_or(0);
        if let Some(l) = s.slot_mut::<PainterDocumentSlot>()?.active_doc_mut().and_then(|d| d.layer_mut(lid)) {
            l.locked = true;
        }
        assert!(
            s.execute(CommandInvocation::new(
                "painter.layer.setEffects",
                json!({ "id": lid, "blending": { "opacity_percent": 0 } }),
            ))
            .is_err()
        );
        Ok(())
    }

    #[test]
    fn b2_per_channel_blend_if_split_handles_oracle_and_validation() -> Result<()> {
        use crate::effects::BlendIfRamp;

        // PhotoCraft 8-bit split black oracle: [68, 136] -> 67=0, 68=1/69, 136=1.
        assert_eq!(BlendIfRamp::weight_8bit(67.0, [68, 136], [255, 255]), 0.0);
        assert!((BlendIfRamp::weight_8bit(68.0, [68, 136], [255, 255]) - (1.0 / 69.0)).abs() < 1e-6);
        assert_eq!(BlendIfRamp::weight_8bit(136.0, [68, 136], [255, 255]), 1.0);

        let mut s = test_session()?;

        // Reject duplicate channels, inverted pairs, out-of-range values.
        assert!(
            s.execute(CommandInvocation::new(
                "painter.layer.setEffects",
                json!({ "blending": { "blend_if": [{ "channel": "red", "this_layer": [200, 100, 255, 255] }] } }),
            ))
            .is_err()
        );
        assert!(
            s.execute(CommandInvocation::new(
                "painter.layer.setEffects",
                json!({
                    "blending": {
                        "blend_if": [
                            { "channel": "gray", "this_layer": [10, 250] },
                            { "channel": "gray", "underlying": [20, 240] }
                        ]
                    }
                }),
            ))
            .is_err()
        );

        // Apply per-channel Red split threshold + Gray threshold + channels.
        s.execute(CommandInvocation::new(
            "painter.layer.setEffects",
            json!({
                "blending": {
                    "channels": [true, false, true],
                    "blend_if": [
                        { "channel": "gray", "this_layer": [68, 136, 255, 255] },
                        { "channel": "red", "this_layer": [0, 120] }
                    ]
                }
            }),
        ))?;
        {
            let layer = s.slot::<PainterDocumentSlot>()?.active_doc().and_then(|d| d.active_layer());
            assert!(layer.is_some());
            if let Some(l) = layer {
                let bif = l.effects.blend_if;
                assert_eq!(bif.this_black, [68, 136]);
                assert_eq!(bif.channel(1).this_white, [120, 120]);
                // Transparent backdrop skips Underlying Layer check.
                assert!((bif.eval_factor([100, 200, 100, 255], [0, 0, 0, 0]) - 1.0).abs() < 1e-4);
                // High-Red pixel (R=220) hidden by Red channel even when Gray is high.
                assert_eq!(bif.eval_factor([220, 150, 150, 255], [128, 128, 128, 255]), 0.0);
            }
        }

        // `blend_if: null` resets all Blend If ranges while preserving `channel_mask`.
        s.execute(CommandInvocation::new("painter.layer.setEffects", json!({ "blending": { "blend_if": null } })))?;
        {
            let layer = s.slot::<PainterDocumentSlot>()?.active_doc().and_then(|d| d.active_layer());
            assert!(layer.is_some());
            if let Some(l) = layer {
                assert_eq!(l.effects.blend_if.this_black, [0, 0]);
                assert!(l.effects.blend_if.channel(1).is_full());
                assert_eq!(l.effects.blend_if.channel_mask, [true, false, true]);
            }
        }
        Ok(())
    }
}
