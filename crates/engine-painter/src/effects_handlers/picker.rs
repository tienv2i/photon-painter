//! Bind the shared picker to a single color in an existing Layer Style draft.
use super::{hex_of, invalid, parse_rgba};
use photon_painter_engine_core::{CommandInvocation, Result, Session};
use photon_painter_engine_ui::{DialogFieldKind, UiState};
use serde_json::{Value, json};

pub(crate) const ID: &str = "painter.effects.pickColor";
const KEYS: [&str; 10] = [
    "ds_color",
    "is_color",
    "st_color",
    "co_color",
    "go_start_color",
    "go_end_color",
    "og_color",
    "ig_color",
    "bv_hi_color",
    "bv_sh_color",
];

pub(crate) fn schema() -> Value {
    json!({"type":"object","required":["dialog_id","field"],"properties":{
        "dialog_id":{"type":"integer","minimum":1},
        "field":{"type":"string","enum":KEYS},
        "color":{"type":"array","minItems":3,"maxItems":4,"items":{"type":"integer","minimum":0,"maximum":255}}
    }})
}

pub(crate) fn enabled(s: &Session) -> std::result::Result<(), String> {
    if s.slot::<UiState>().is_ok_and(|ui| ui.dialogs.iter().any(|d| d.kind == "painter.layer_style")) {
        Ok(())
    } else {
        Err("Layer Style is not open".into())
    }
}

pub(crate) fn run(s: &mut Session, args: &Value) -> Result<Value> {
    let parent = args["dialog_id"].as_u64().ok_or_else(|| invalid(ID, "missing dialog_id"))?;
    let key =
        args["field"].as_str().filter(|key| KEYS.contains(key)).ok_or_else(|| invalid(ID, "unknown color field"))?;
    let ui = s.slot::<UiState>()?;
    let dialog = ui
        .dialogs
        .iter()
        .find(|d| d.id == parent && d.kind == "painter.layer_style")
        .ok_or_else(|| invalid(ID, "stale Layer Style dialog"))?;
    if !dialog
        .field_specs
        .iter()
        .any(|f| f.key == key && !f.disabled && matches!(f.kind, DialogFieldKind::Color { .. }))
    {
        return Err(invalid(ID, "unavailable color field"));
    }
    if let Some(raw) = args.get("color") {
        let valid = raw
            .as_array()
            .is_some_and(|a| (3..=4).contains(&a.len()) && a.iter().all(|v| v.as_u64().is_some_and(|c| c <= 255)));
        let color = parse_rgba(raw).filter(|_| valid).ok_or_else(|| invalid(ID, "expected RGB bytes"))?;
        let value = hex_of(color);
        s.execute(CommandInvocation::new("ui.dialog.setField", json!({"dialog_id":parent,"field":key,"value":value})))?;
        return Ok(json!({"dialog_id":parent,"field":key,"value":value}));
    }
    if ui.dialogs.last().is_none_or(|d| d.id != parent) {
        return Err(invalid(ID, "another dialog is active"));
    }
    let current = dialog
        .fields
        .get(key)
        .and_then(parse_rgba)
        .or_else(|| dialog.reset_fields.get(key).and_then(parse_rgba))
        .ok_or_else(|| invalid(ID, "missing color"))?;
    let picker = s.execute(CommandInvocation::new(
        "painter.colorPicker.open",
        json!({
            "color":hex_of(current),"only_web_colors":false,"title_key":"painter.fx.picker",
            "preview_command":ID,"preview_params":{"dialog_id":parent,"field":key},
            "parent_dialog":parent
        }),
    ))?;
    Ok(picker.data)
}

#[cfg(test)]
mod tests {
    use super::{ID, KEYS};
    use crate::{PainterDocumentSlot, PainterState};
    use photon_painter_engine_core::{CommandInvocation, Result, Session, registry::Install};
    use photon_painter_engine_ui::UiState;
    use serde_json::json;

    #[test]
    fn picker_is_scoped_to_its_parent_color_and_cancel_restores_the_layer() -> Result<()> {
        let mut install = Install::new();
        photon_painter_engine_ui::register(&mut install);
        crate::register(&mut install);
        let mut s = Session::from_install(install);
        s.execute(CommandInvocation::new("painter.doc.new", json!({"width":32,"height":32})))?;
        let ws = s.slot::<PainterState>()?;
        let colors = (ws.fg_color, ws.bg_color);
        let before = s.slot::<PainterDocumentSlot>()?.active_doc().map(|doc| doc.layers[0].effects);
        s.execute(CommandInvocation::new("painter.effectsDialog.open", json!({})))?;
        let id = s.slot::<UiState>()?.dialogs[0].id;
        assert!(s.execute(CommandInvocation::new(ID, json!({"dialog_id":id,"field":"ds_angle"}))).is_err());
        for key in KEYS {
            let args = json!({"dialog_id":id,"field":key});
            let old = s.slot::<UiState>()?.dialogs[0].fields.clone();
            s.execute(CommandInvocation::new(ID, args.clone()))?;
            s.execute(CommandInvocation::new("painter.colorPicker.set", json!({"hex":"#123456"})))?;
            s.execute(CommandInvocation::new("ui.dialog.cancel", json!({})))?;
            assert_eq!(s.slot::<UiState>()?.dialogs[0].fields, old);
            s.execute(CommandInvocation::new(ID, args))?;
            s.execute(CommandInvocation::new("painter.colorPicker.set", json!({"hex":"#AABBCC"})))?;
            s.execute(CommandInvocation::new("ui.dialog.confirm", json!({})))?;
            let ui = s.slot::<UiState>()?;
            assert_eq!(ui.dialogs.len(), 1);
            let mut expected = old;
            expected.insert(key.into(), json!("#AABBCC"));
            assert_eq!(ui.dialogs[0].fields, expected);
        }
        let ws = s.slot::<PainterState>()?;
        assert_eq!((ws.fg_color, ws.bg_color), colors);
        s.execute(CommandInvocation::new("ui.dialog.cancel", json!({})))?;
        assert_eq!(s.slot::<PainterDocumentSlot>()?.active_doc().map(|doc| doc.layers[0].effects), before);
        Ok(())
    }
}
