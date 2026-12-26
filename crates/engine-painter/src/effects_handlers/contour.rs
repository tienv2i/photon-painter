//! Layer Style Contour options: validation, patch parsing, dialog fields, and field specs (`L2`).

use photon_painter_engine_core::{EngineError, Result};
use photon_painter_engine_ui::{
    DialogChoice, DialogFieldGroupKind, DialogFieldGroupSpec, DialogFieldKind, DialogFieldSpec,
};
use serde_json::{Map, Value, json};

use crate::effects::{Contour, ContourKind, LayerEffects};

/// `(effect JSON key, dialog field prefix)` pairs that expose Contour options.
pub(crate) const EFFECTS: [(&str, &str); 5] =
    [("drop_shadow", "ds"), ("inner_shadow", "is"), ("outer_glow", "og"), ("inner_glow", "ig"), ("bevel_emboss", "bv")];

fn invalid(cmd_id: &str, msg: impl Into<String>) -> EngineError {
    EngineError::InvalidParams { command: cmd_id.to_string(), message: msg.into() }
}

fn parse_kind(raw: &Value, key: &str, cmd_id: &str) -> Result<ContourKind> {
    let Some(s) = raw.as_str() else {
        return Err(invalid(cmd_id, format!("`{key}` must be a string")));
    };
    ContourKind::parse(s)
        .ok_or_else(|| invalid(cmd_id, format!("unknown contour kind `{s}` (expected linear, soft, or gaussian)")))
}

/// Validates all Contour enum values before any effect layer is mutated.
pub(crate) fn validate_args(args: &Value, cmd_id: &str) -> Result<()> {
    for (fx_key, pfx) in EFFECTS {
        if let Some(contour) = args.get(fx_key).and_then(|v| v.get("contour")) {
            if !contour.is_object() {
                return Err(invalid(cmd_id, format!("`{fx_key}.contour` must be an object")));
            }
            if let Some(kind) = contour.get("kind") {
                parse_kind(kind, &format!("{fx_key}.contour.kind"), cmd_id)?;
            }
        }
        let flat_key = format!("{pfx}_contour_kind");
        if let Some(kind) = args.get(&flat_key) {
            parse_kind(kind, &flat_key, cmd_id)?;
        }
    }
    Ok(())
}

fn patch_one(target: &mut Contour, nested: Option<&Value>, args: &Value, pfx: &str) {
    if let Some(c) = nested.filter(|v| v.is_object()) {
        if let Some(v) = c.get("enabled").and_then(Value::as_bool) {
            target.enabled = v;
        }
        if let Some(k) = c.get("kind").and_then(Value::as_str).and_then(ContourKind::parse) {
            target.kind = k;
        }
        if let Some(v) = c.get("anti_aliased").and_then(Value::as_bool) {
            target.anti_aliased = v;
        }
        if let Some(v) = super::arg_f32(c, "range", 0.0, 100.0) {
            target.range = v;
        }
    }
    let key = |suffix: &str| format!("{pfx}_{suffix}");
    if let Some(v) = args.get(key("contour")).and_then(Value::as_bool) {
        target.enabled = v;
    }
    if let Some(k) = args.get(key("contour_kind")).and_then(Value::as_str).and_then(ContourKind::parse) {
        target.kind = k;
    }
    if let Some(v) = args.get(key("contour_aa")).and_then(Value::as_bool) {
        target.anti_aliased = v;
    }
    if let Some(v) = super::arg_f32(args, &key("contour_range"), 0.0, 100.0) {
        target.range = v;
    }
}

fn nested<'a>(args: &'a Value, fx_key: &str) -> Option<&'a Value> {
    args.get(fx_key).and_then(|v| v.get("contour"))
}

/// Applies all Contour patches (nested `effect.contour` objects or flat `<prefix>_contour*` keys).
pub(crate) fn patch_effects(fx: &mut LayerEffects, args: &Value) {
    patch_one(&mut fx.drop_shadow.contour, nested(args, "drop_shadow"), args, "ds");
    patch_one(&mut fx.inner_shadow.contour, nested(args, "inner_shadow"), args, "is");
    patch_one(&mut fx.outer_glow.contour, nested(args, "outer_glow"), args, "og");
    patch_one(&mut fx.inner_glow.contour, nested(args, "inner_glow"), args, "ig");
    patch_one(&mut fx.bevel_emboss.contour, nested(args, "bevel_emboss"), args, "bv");
}

const fn contour_of(fx: &LayerEffects, pfx: &str) -> Contour {
    match pfx.as_bytes() {
        b"ds" => fx.drop_shadow.contour,
        b"is" => fx.inner_shadow.contour,
        b"og" => fx.outer_glow.contour,
        b"ig" => fx.inner_glow.contour,
        _ => fx.bevel_emboss.contour,
    }
}

/// Seeds the dialog's initial flat `<prefix>_contour*` field values.
pub(crate) fn insert_initial_fields(initial: &mut Map<String, Value>, fx: &LayerEffects) {
    for (_, pfx) in EFFECTS {
        let c = contour_of(fx, pfx);
        initial.insert(format!("{pfx}_contour"), json!(c.enabled));
        initial.insert(format!("{pfx}_contour_kind"), json!(c.kind.key()));
        initial.insert(format!("{pfx}_contour_aa"), json!(c.anti_aliased));
        initial.insert(format!("{pfx}_contour_range"), json!(c.range.round()));
    }
}

fn kind_options() -> Vec<DialogChoice> {
    ContourKind::ALL
        .iter()
        .map(|kind| DialogChoice { value: kind.key().to_string(), label: format!("painter.fx.contour.{}", kind.key()) })
        .collect()
}

/// Field specs for the Contour controls of every effect tab.
pub(crate) fn field_specs() -> Vec<DialogFieldSpec> {
    let mut specs = Vec::with_capacity(EFFECTS.len() * 4);
    for (_, pfx) in EFFECTS {
        specs.push(super::toggle_spec(&format!("{pfx}_contour"), "Contour", "painter.fx.contour"));
        specs.push(DialogFieldSpec {
            key: format!("{pfx}_contour_kind"),
            label: "Contour".to_string(),
            label_key: Some("painter.fx.contour".to_string()),
            kind: DialogFieldKind::LocalizedSelect { options: kind_options() },
            disabled: false,
            ..Default::default()
        });
        specs.push(super::toggle_spec(&format!("{pfx}_contour_aa"), "Anti-aliased", "painter.fx.anti_aliased"));
        specs.push(super::num_spec(&format!("{pfx}_contour_range"), "Range (%)", "painter.fx.range", 0.0, 100.0, 1.0));
    }
    specs
}

/// Composite Contour group specs for every effect tab (`[enable, kind, anti-aliased, range]`).
pub(crate) fn group_specs() -> Vec<DialogFieldGroupSpec> {
    EFFECTS
        .iter()
        .map(|(_, pfx)| DialogFieldGroupSpec {
            id: format!("{pfx}_contour_group"),
            label: "Contour".to_string(),
            label_key: Some("painter.fx.contour".to_string()),
            kind: DialogFieldGroupKind::Contour,
            fields: vec![
                format!("{pfx}_contour"),
                format!("{pfx}_contour_kind"),
                format!("{pfx}_contour_aa"),
                format!("{pfx}_contour_range"),
            ],
        })
        .collect()
}
