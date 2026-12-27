//! Shared modal dialog metrics & view-model builder (`L4`, zero GUI).

use photon_painter_engine_ui::{
    ButtonVariant, DesignTokens, DialogButtonSlot, DialogFieldGroupKind, DialogFieldKind, DialogState,
    NumericFieldStyle, UiState,
};
use serde_json::Value;

pub const ANCHOR_CELL_SIZE: f32 = 24.0;

/// Standardized layout dimensions for centered modal dialogs across `ui-iced` and `ui-egui`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DialogMetrics {
    pub card_width: f32,
    pub min_width: f32,
    pub min_height: f32,
    pub max_width: f32,
    pub max_height: f32,
    pub resize_grip_size: f32,
    pub inline_label_width: f32,
    pub header_padding: [f32; 2],
    pub body_padding: f32,
    pub footer_padding: [f32; 2],
    pub section_spacing: f32,
    pub field_spacing: f32,
    pub footer_spacing: f32,
    pub border_width: f32,
    pub radius: f32,
    pub title_font_size: f32,
    pub label_font_size: f32,
    pub input_padding: [f32; 2],
}

impl DialogMetrics {
    pub const fn from_tokens(tokens: &DesignTokens) -> Self {
        Self {
            card_width: 528.0,
            min_width: 380.0,
            min_height: 220.0,
            max_width: tokens.dialog_max_width,
            max_height: 680.0,
            resize_grip_size: 14.0,
            inline_label_width: 204.0,
            header_padding: [14.0, 9.0],
            body_padding: 14.0,
            footer_padding: [14.0, 10.0],
            section_spacing: 10.0,
            field_spacing: 4.0,
            footer_spacing: 8.0,
            border_width: 1.0,
            radius: tokens.radius_md,
            title_font_size: tokens.font_size_lg,
            label_font_size: tokens.font_size_sm,
            input_padding: [8.0, 6.0],
        }
    }

    /// Returns the maximum `(width, height)` a modal card may occupy inside `avail` viewport bounds.
    pub fn max_viewport_size(self, avail: [f32; 2]) -> [f32; 2] {
        let max_w = (avail[0] - 24.0).clamp(160.0, self.max_width);
        let max_h = (avail[1] - 24.0).clamp(120.0, self.max_height);
        [max_w, max_h]
    }

    /// Clamps a resizable modal dialog `(width, height)` cleanly inside available viewport bounds,
    /// gracefully shrinking below `min_width`/`min_height` when the host window itself is smaller.
    pub fn clamp_size(self, avail: [f32; 2], desired: [f32; 2]) -> [f32; 2] {
        let [cap_w, cap_h] = self.max_viewport_size(avail);
        let min_w = self.min_width.min(cap_w);
        let min_h = self.min_height.min(cap_h);
        [desired[0].clamp(min_w, cap_w), desired[1].clamp(min_h, cap_h)]
    }

    /// Computes the initial top-left `(x, y)` for a newly opened modal dialog:
    /// horizontally centered, vertically biased slightly upward (optical center ~35% of free space)
    /// so dialogs sit comfortably in the upper-middle zone and remain top-left anchored on tab switches.
    pub fn initial_top_left(self, avail: [f32; 2], card_size: [f32; 2]) -> [f32; 2] {
        let x = (avail[0] - card_size[0]) * 0.5;
        let optical_y = ((avail[1] - card_size[1]) * 0.35).min(avail[1] * 0.22);
        self.clamp_top_left(avail, card_size, [x, optical_y])
    }

    /// Clamps a top-left anchored dialog position `(x, y)` inside available viewport bounds.
    pub fn clamp_top_left(self, avail: [f32; 2], card_size: [f32; 2], pos: [f32; 2]) -> [f32; 2] {
        let margin = 12.0;
        let max_x = (avail[0] - card_size[0] - margin).max(margin);
        let max_y = (avail[1] - card_size[1] - margin).max(margin);
        [pos[0].clamp(margin, max_x), pos[1].clamp(margin, max_y)]
    }

    /// Maximum scrollable body height inside a modal card of height `card_max_h`,
    /// preserving the header strip, optional tab strip, and footer action buttons intact.
    pub fn body_max_height(self, card_max_h: f32, has_tabs: bool) -> f32 {
        let chrome_h = if has_tabs { 142.0 } else { 102.0 };
        (card_max_h - chrome_h).max(48.0)
    }

    /// Keep the full height available to a side-tab card after the host window shrinks.
    pub fn side_tab_anchor(self, avail: [f32; 2], pos: [f32; 2], tab_count: usize) -> [f32; 2] {
        self.side_tab_anchor_with_width(avail, pos, tab_count, self.card_width)
    }

    /// Keep the full height and explicit width of a side-tab card inside `avail` after the host window shrinks.
    pub fn side_tab_anchor_with_width(
        self,
        avail: [f32; 2],
        pos: [f32; 2],
        tab_count: usize,
        card_width: f32,
    ) -> [f32; 2] {
        let [width, height] = self.max_viewport_size(avail);
        let desired = self.side_tab_body_height(height, tab_count) + 102.0;
        self.clamp_top_left(avail, [card_width.min(width), desired.min(height)], pos)
    }

    pub fn side_tab_body_height(self, card_height: f32, tab_count: usize) -> f32 {
        (tab_count as f32 * 32.0 + 16.0).max(340.0).min(self.body_max_height(card_height, false))
    }

    /// Clamps a dragged dialog center offset `(dx, dy)` inside available viewport bounds.
    pub fn clamp_offset(self, avail: [f32; 2], card_size: [f32; 2], offset: [f32; 2]) -> [f32; 2] {
        let max_dx = ((avail[0] - card_size[0] - 32.0) * 0.5).max(0.0);
        let max_dy = ((avail[1] - card_size[1] - 32.0) * 0.5).max(0.0);
        [offset[0].clamp(-max_dx, max_dx), offset[1].clamp(-max_dy, max_dy)]
    }
}

/// Resolved dialog field ready for pure UI rendering.
#[derive(Clone, Debug, PartialEq)]
pub struct DialogFieldModel {
    pub key: String,
    pub label: String,
    pub kind: DialogFieldKind,
    pub disabled: bool,
    pub unit: Option<String>,
    pub numeric_style: NumericFieldStyle,
    pub text_value: String,
    pub bool_value: bool,
    pub number_value: f64,
}

impl DialogFieldModel {
    /// Returns `true` when a [`DialogFieldKind::Number`] field should render as a 2-row
    /// Slider Stepper (`Label ... < [editable] > [unit]` + full-width slider).
    #[must_use]
    pub fn uses_slider_stepper(&self) -> bool {
        let DialogFieldKind::Number { min, max, .. } = self.kind else {
            return false;
        };
        if max <= min {
            return false;
        }
        match self.numeric_style {
            NumericFieldStyle::SliderStepper => true,
            NumericFieldStyle::InlineSliderStepper | NumericFieldStyle::InlineInput => false,
            NumericFieldStyle::Auto => max - min <= 1000.0,
        }
    }

    /// Returns `true` when a [`DialogFieldKind::Number`] field should render as a 1-row
    /// Inline Slider Stepper (`Label: |-----o-----| < [editable] > [unit]`).
    #[must_use]
    pub fn uses_inline_slider_stepper(&self) -> bool {
        matches!(self.kind, DialogFieldKind::Number { min, max, .. } if max > min)
            && self.numeric_style == NumericFieldStyle::InlineSliderStepper
    }

    /// Returns `true` when the control should sit on the same horizontal row as its label:
    /// toggles, color swatches, inline numeric inputs, and concise segmented groups.
    pub fn is_inline_row(&self) -> bool {
        match &self.kind {
            DialogFieldKind::Toggle | DialogFieldKind::Color { .. } => true,
            DialogFieldKind::Number { .. } => !self.uses_slider_stepper() && !self.uses_inline_slider_stepper(),
            DialogFieldKind::Select { options } => {
                options.len() <= 2 || (options.len() == 3 && options.iter().all(|o| o.chars().count() <= 14))
            }
            DialogFieldKind::LocalizedSelect { options } => {
                options.len() <= 2 || (options.len() == 3 && options.iter().all(|o| o.label.chars().count() <= 14))
            }
            _ => false,
        }
    }
}

/// Resolved footer action button in a modal dialog.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DialogButtonModel {
    pub id: String,
    pub label: String,
    pub variant: ButtonVariant,
    pub slot: DialogButtonSlot,
}

/// Resolved tab entry in a tabbed modal dialog.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DialogTabModel {
    pub id: String,
    pub label: String,
    pub active: bool,
}

/// Read-only product identity and localized facts displayed in the shared About card.
#[derive(Clone, Debug, PartialEq)]
pub struct AboutModel {
    pub name: String,
    pub version: String,
    pub description: String,
    pub details: Vec<(String, String)>,
}

impl AboutModel {
    fn resolve(ui: &UiState, dialog: &DialogState) -> Option<Self> {
        if dialog.kind != "painter.about" {
            return None;
        }
        let value = |key: &str| dialog.fields.get(key)?.as_str().map(str::to_owned);
        let details = dialog
            .resolved_fields(&ui.i18n, ui.locale)
            .into_iter()
            .filter(|f| !matches!(f.key.as_str(), "app" | "version"))
            .filter_map(|f| Some((f.label, value(&f.key)?)))
            .collect();
        Some(Self {
            name: value("app")?,
            version: value("version")?,
            description: ui.tr("painter.about.description"),
            details,
        })
    }
}

/// Resolved grouped field cluster rendered as one composite control (e.g. Contour card).
#[derive(Clone, Debug, PartialEq)]
pub struct DialogFieldGroupModel {
    pub id: String,
    pub label: String,
    pub kind: DialogFieldGroupKind,
    /// Ordered field models belonging to the group (`Contour`: enable, kind, anti-aliased, range).
    pub fields: Vec<DialogFieldModel>,
}

/// Complete domain-agnostic modal dialog model consumed identically by `ui-iced` and `ui-egui`.
#[derive(Clone, Debug, PartialEq)]
pub struct DialogViewModel {
    pub id: u64,
    pub title: String,
    pub about: Option<AboutModel>,
    pub tabs: Vec<DialogTabModel>,
    pub tab_placement: photon_painter_engine_ui::DialogTabPlacement,
    pub preferred_width: Option<f32>,
    pub active_tab: Option<String>,
    pub fields: Vec<DialogFieldModel>,
    pub field_groups: Vec<DialogFieldGroupModel>,
    pub error: Option<String>,
    pub progress: Option<(u8, String)>,
    pub show_live_preview: bool,
    pub live_preview: bool,
    /// `true` when the dialog drives a live preview (`show_live_preview` or `preview_command`)
    /// so the shell should keep the canvas undimmed underneath.
    pub has_preview: bool,
    pub live_preview_label: String,
    pub toggle_on_label: String,
    pub toggle_off_label: String,
    pub left_buttons: Vec<DialogButtonModel>,
    pub right_buttons: Vec<DialogButtonModel>,
}

impl DialogViewModel {
    /// Reserve space for a numeric label, track, input and scroll gutter.
    pub fn left_tab_width(&self, card_width: f32) -> Option<f32> {
        if self.tab_placement != photon_painter_engine_ui::DialogTabPlacement::Left
            || self.tabs.is_empty()
            || card_width < 516.0
        {
            return None;
        }
        let rail = if card_width >= 640.0 { 164.0 } else { (card_width - 340.0).min(200.0) };
        Some(rail)
    }

    /// Align numeric labels to a common grid while leaving a usable track at minimum width.
    pub fn slider_label_width(&self, metrics: DialogMetrics) -> f32 {
        let widest = self
            .fields
            .iter()
            .filter(|field| matches!(field.kind, DialogFieldKind::Number { .. } | DialogFieldKind::Color { .. }))
            .map(|field| crate::estimate_menu_text_width(&field.label, metrics.label_font_size))
            .fold(0.0_f32, f32::max);
        (((widest + 12.0) / 4.0).ceil() * 4.0).clamp(96.0, 144.0)
    }

    /// Align short forms of dimension inputs, selects, and optional anchor grid in two columns.
    pub fn compact_label_width(&self) -> Option<f32> {
        let compact = (2..=8).contains(&self.fields.len())
            && self.fields.iter().all(|field| {
                field.label.chars().count() <= 24
                    && match field.kind {
                        DialogFieldKind::Number { min, max, .. } => max - min > 400.0,
                        DialogFieldKind::AnchorGrid { .. }
                        | DialogFieldKind::LocalizedSelect { .. }
                        | DialogFieldKind::Text => true,
                        _ => false,
                    }
            });
        compact.then_some(136.0)
    }

    /// Estimate only the opening position. Resizing uses the measured bounds of the rendered card.
    pub fn compact_form_height(&self, metrics: DialogMetrics) -> Option<f32> {
        if self.about.is_some() {
            return Some(332.0);
        }
        self.compact_label_width()?;
        let chrome = metrics.max_height - metrics.body_max_height(metrics.max_height, !self.tabs.is_empty());
        let rows = self
            .fields
            .iter()
            .map(|field| match field.kind {
                DialogFieldKind::AnchorGrid { .. } => 3.0 * ANCHOR_CELL_SIZE + 4.0 * metrics.border_width,
                _ => crate::ButtonSize::Standard.min_height(),
            })
            .sum::<f32>();
        Some(chrome + 2.0 * metrics.body_padding + rows + (self.fields.len() - 1) as f32 * metrics.section_spacing)
    }

    /// Builds a localized, ready-to-render dialog model from engine `UiState`.
    pub fn from_active(ui: &UiState) -> Option<Self> {
        let dialog = ui.dialogs.last()?;
        Some(Self::from_dialog(ui, dialog))
    }

    /// Builds a localized, ready-to-render dialog model from a specific [`DialogState`].
    pub fn from_dialog(ui: &UiState, dialog: &DialogState) -> Self {
        let title = dialog.resolved_title(&ui.i18n, ui.locale);
        let active_tab = dialog
            .active_tab
            .as_ref()
            .filter(|id| dialog.tabs.iter().any(|t| &t.id == *id))
            .cloned()
            .or_else(|| dialog.tabs.first().map(|t| t.id.clone()));
        let tabs: Vec<DialogTabModel> = dialog
            .tabs
            .iter()
            .map(|t| DialogTabModel {
                id: t.id.clone(),
                label: t.resolved_label(&ui.i18n, ui.locale),
                active: active_tab.as_deref() == Some(t.id.as_str()),
            })
            .collect();
        let active_tab_fields: Option<&[String]> =
            active_tab.as_deref().and_then(|id| dialog.tabs.iter().find(|t| t.id == id)).map(|t| t.fields.as_slice());
        let specs = dialog.resolved_fields(&ui.i18n, ui.locale);
        let fields: Vec<DialogFieldModel> = specs
            .into_iter()
            .filter(|spec| active_tab_fields.is_none_or(|allowed| allowed.iter().any(|k| k == &spec.key)))
            .map(|spec| {
                let raw = dialog.fields.get(&spec.key);
                let text_value = match raw {
                    Some(Value::String(s)) => s.clone(),
                    Some(Value::Null) | None => String::new(),
                    Some(other) => other.to_string(),
                };
                let bool_value = raw.and_then(Value::as_bool).unwrap_or(false);
                let default_num = match spec.kind {
                    DialogFieldKind::Number { min, .. } => min,
                    _ => 0.0,
                };
                let number_value = raw
                    .and_then(|v| v.as_f64().or_else(|| v.as_str().and_then(|s| s.trim().parse::<f64>().ok())))
                    .unwrap_or(default_num);
                let bg_is_custom = dialog.fields.get("bg_choice").and_then(Value::as_str) == Some("custom");
                let disabled = spec.disabled
                    || (spec.key == "bg_color" && dialog.fields.contains_key("bg_choice") && !bg_is_custom);
                DialogFieldModel {
                    key: spec.key,
                    label: spec.label,
                    kind: spec.kind,
                    disabled,
                    unit: spec.unit,
                    numeric_style: spec.numeric_style,
                    text_value,
                    bool_value,
                    number_value,
                }
            })
            .collect();

        let mut field_groups = Vec::new();
        let mut grouped_keys: Vec<String> = Vec::new();
        for group in &dialog.field_groups {
            let allowed = active_tab_fields
                .is_none_or(|keys| group.fields.iter().all(|key| keys.iter().any(|allowed| allowed == key)));
            if !allowed || group.fields.is_empty() {
                continue;
            }
            let members: Option<Vec<DialogFieldModel>> =
                group.fields.iter().map(|key| fields.iter().find(|f| &f.key == key).cloned()).collect();
            let Some(members) = members else {
                continue;
            };
            grouped_keys.extend(group.fields.iter().cloned());
            field_groups.push(DialogFieldGroupModel {
                id: group.id.clone(),
                label: group.resolved_label(&ui.i18n, ui.locale),
                kind: group.kind,
                fields: members,
            });
        }
        let fields: Vec<DialogFieldModel> = fields.into_iter().filter(|f| !grouped_keys.contains(&f.key)).collect();

        let error = dialog.error.as_ref().map(|e| format!("{}: {e}", ui.tr("ui.error.prefix")));
        let progress = dialog.progress.as_ref().map(|p| (p.percent.min(100), ui.tr(&p.label_key)));
        let mut left_buttons = Vec::new();
        let mut right_buttons = Vec::new();
        for b in &dialog.buttons {
            let model = DialogButtonModel {
                id: b.id.clone(),
                label: b.resolved_label(&ui.i18n, ui.locale),
                variant: b.variant,
                slot: b.slot,
            };
            match b.slot {
                DialogButtonSlot::Left => left_buttons.push(model),
                DialogButtonSlot::Right => right_buttons.push(model),
            }
        }

        Self {
            id: dialog.id,
            about: AboutModel::resolve(ui, dialog),
            title,
            tabs,
            tab_placement: dialog.tab_placement,
            preferred_width: dialog.preferred_width,
            active_tab,
            fields,
            field_groups,
            error,
            progress,
            show_live_preview: dialog.show_live_preview,
            live_preview: dialog.live_preview,
            has_preview: dialog.show_live_preview || dialog.preview_command.is_some(),
            live_preview_label: ui.tr("ui.button.live_preview"),
            toggle_on_label: ui.tr("ui.toggle.on"),
            toggle_off_label: ui.tr("ui.toggle.off"),
            left_buttons,
            right_buttons,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use photon_painter_engine_core::Session;
    use photon_painter_engine_core::registry::Install;

    #[test]
    fn tab_placement_survives_session_and_respects_available_width() -> Result<(), Box<dyn std::error::Error>> {
        use photon_painter_engine_core::CommandInvocation;
        let mut install = Install::new();
        photon_painter_engine_ui::register(&mut install);
        let mut session = Session::from_install(install);
        let mut args = serde_json::json!({"kind":"test","confirm_command":"ui.locale.set",
            "tabs":[{"id":"a","label":"A"}]});
        for width in [None, Some(188.0)] {
            session.execute(CommandInvocation::new("ui.dialog.open", args.clone()))?;
            let ui = session.slot::<UiState>()?;
            let vm = DialogViewModel::from_active(ui).ok_or("missing dialog")?;
            assert_eq!(vm.left_tab_width(528.0), width);
            assert_eq!(vm.left_tab_width(515.0), None);
            assert_eq!(vm.left_tab_width(616.0), width.map(|_| 200.0));
            let state = ui.dialogs.last().ok_or("missing state")?;
            assert_eq!(serde_json::from_value::<DialogState>(serde_json::to_value(state)?)?, *state);
            args["tab_placement"] = serde_json::json!("left");
        }
        args["tab_placement"] = serde_json::json!("invalid");
        assert!(session.execute(CommandInvocation::new("ui.dialog.open", args)).is_err());
        Ok(())
    }

    #[test]
    fn vertical_dialog_labels_leave_room_for_a_track() -> Result<(), Box<dyn std::error::Error>> {
        use photon_painter_engine_core::CommandInvocation;
        let mut install = Install::new();
        photon_painter_engine_ui::register(&mut install);
        let mut session = Session::from_install(install);
        session.execute(CommandInvocation::new(
            "ui.dialog.open",
            serde_json::json!({
                "kind":"test","confirm_command":"ui.locale.set","tab_placement":"left",
                "tabs":[{"id":"a","label":"A"},{"id":"b","label":"B"}],
                "fields":{"amount":34}
            }),
        ))?;
        session.execute(CommandInvocation::new(
            "ui.dialog.setField",
            serde_json::json!({
                "field":photon_painter_engine_ui::DIALOG_TAB_FIELD_KEY,"value":"b"
            }),
        ))?;
        let ui = session.slot::<UiState>()?;
        let mut model = DialogViewModel::from_active(ui).ok_or("missing dialog")?;
        assert_eq!(model.active_tab.as_deref(), Some("b"));
        assert_eq!(ui.dialogs[0].fields["amount"], 34);
        let metrics = DialogMetrics::from_tokens(&DesignTokens::from_mode(photon_painter_engine_ui::UiThemeMode::Dark));
        for label in ["Fill Opacity (%)", "Độ mờ nội dung (%)"] {
            model.fields = vec![DialogFieldModel {
                key: "amount".into(),
                label: label.into(),
                kind: DialogFieldKind::Number { min: 0.0, max: 100.0, step: 1.0 },
                disabled: false,
                unit: None,
                numeric_style: NumericFieldStyle::Auto,
                text_value: "34".into(),
                bool_value: false,
                number_value: 34.0,
            }];
            let label_width = model.slider_label_width(metrics);
            let remaining = metrics.card_width
                - model.left_tab_width(metrics.card_width).ok_or("no rail")?
                - 2.0 * metrics.body_padding
                - label_width
                - 64.0
                - 18.0
                - 3.0;
            assert!(remaining >= 80.0);
        }
        Ok(())
    }

    #[test]
    fn dialog_view_model_resolves_localized_fields_footer_slots_and_live_preview()
    -> Result<(), Box<dyn std::error::Error>> {
        let mut install = Install::new();
        photon_painter_engine_ui::register(&mut install);
        let mut session = Session::from_install(install);

        let _ = session.execute(photon_painter_engine_core::CommandInvocation::new(
            "ui.locale.set",
            serde_json::json!({ "locale": "vi" }),
        ))?;
        let _ = session
            .execute(photon_painter_engine_core::CommandInvocation::new("settings.open", serde_json::json!({})))?;

        let ui = session.slot::<UiState>()?;
        let vm = DialogViewModel::from_active(ui);
        assert!(vm.is_some());
        if let Some(model) = vm {
            assert_eq!(model.title, "Cài đặt");
            assert_eq!(model.tabs.len(), 3);
            assert_eq!(model.tabs[0].id, "general");
            assert_eq!(model.tabs[0].label, "Chung");
            assert!(model.tabs[0].active);
            assert_eq!(model.tabs[1].id, "appearance");
            assert_eq!(model.tabs[1].label, "Giao diện");
            assert!(!model.tabs[1].active);
            assert_eq!(model.tabs[2].id, "debug");
            assert_eq!(model.tabs[2].label, "Debug");
            assert!(!model.tabs[2].active);
            assert_eq!(model.fields.len(), 7);
            assert!(
                model.fields.iter().filter(|f| f.key == "auto_hide_toolbar").all(DialogFieldModel::is_inline_row),
                "toggle fields should sit inline with label"
            );
            assert!(model.show_live_preview);
            assert!(model.live_preview);
            assert!(model.has_preview);
            assert_eq!(model.live_preview_label, "Xem trước");
            assert_eq!(model.left_buttons.len(), 1);
            assert_eq!(model.left_buttons[0].label, "Đặt lại");
            assert_eq!(model.right_buttons.len(), 2);
            assert_eq!(model.right_buttons[0].label, "OK");
            assert_eq!(model.right_buttons[1].label, "Huỷ");
        }
        Ok(())
    }

    #[test]
    fn settings_appearance_tab_exposes_theme_font_icon_and_scale() -> Result<(), Box<dyn std::error::Error>> {
        let mut install = Install::new();
        photon_painter_engine_ui::register(&mut install);
        let mut session = Session::from_install(install);

        let _ = session.execute(photon_painter_engine_core::CommandInvocation::new(
            "ui.locale.set",
            serde_json::json!({ "locale": "vi" }),
        ))?;
        let _ = session
            .execute(photon_painter_engine_core::CommandInvocation::new("settings.open", serde_json::json!({})))?;
        let _ = session.execute(photon_painter_engine_core::CommandInvocation::new(
            "ui.dialog.setField",
            serde_json::json!({ "field": photon_painter_engine_ui::DIALOG_TAB_FIELD_KEY, "value": "appearance" }),
        ))?;
        let ui = session.slot::<UiState>()?;
        let app_vm = DialogViewModel::from_active(ui);
        assert!(app_vm.is_some());
        if let Some(model) = app_vm {
            assert_eq!(model.active_tab.as_deref(), Some("appearance"));
            assert!(model.tabs[1].active);
            assert_eq!(model.fields.len(), 5);
            assert!(
                model.fields.iter().filter(|f| f.key == "icon_size").all(DialogFieldModel::is_inline_row),
                "3 concise options (compact/standard/large) should sit inline with label"
            );
            assert!(
                model
                    .fields
                    .iter()
                    .find(|f| f.key == "theme")
                    .is_some_and(|f| matches!(&f.kind, photon_painter_engine_ui::DialogFieldKind::LocalizedSelect { options } if options.len() == 4 && options[0].value == "system")),
                "theme should expose 4 options starting with system"
            );
            let keys: Vec<&str> = model.fields.iter().map(|f| f.key.as_str()).collect();
            assert_eq!(keys, vec!["theme", "ui_font", "font_size", "icon_size", "ui_scale"]);
        }
        Ok(())
    }

    #[test]
    fn settings_debug_tab_exposes_ime_text_input() -> Result<(), Box<dyn std::error::Error>> {
        let mut install = Install::new();
        photon_painter_engine_ui::register(&mut install);
        let mut session = Session::from_install(install);

        let _ = session.execute(photon_painter_engine_core::CommandInvocation::new(
            "ui.locale.set",
            serde_json::json!({ "locale": "vi" }),
        ))?;
        let _ = session
            .execute(photon_painter_engine_core::CommandInvocation::new("settings.open", serde_json::json!({})))?;
        let _ = session.execute(photon_painter_engine_core::CommandInvocation::new(
            "ui.dialog.setField",
            serde_json::json!({ "field": photon_painter_engine_ui::DIALOG_TAB_FIELD_KEY, "value": "debug" }),
        ))?;
        let _ = session.execute(photon_painter_engine_core::CommandInvocation::new(
            "ui.dialog.setField",
            serde_json::json!({ "field": "debug_ime_input", "value": "Tiếng Việt có dấu" }),
        ))?;

        let ui = session.slot::<UiState>()?;
        let dbg_vm = DialogViewModel::from_active(ui);
        assert!(dbg_vm.is_some());
        if let Some(model) = dbg_vm {
            assert_eq!(model.active_tab.as_deref(), Some("debug"));
            assert!(model.tabs[2].active);
            assert_eq!(model.fields.len(), 2);
            assert_eq!(model.fields[0].key, "debug_ime_input");
            assert_eq!(model.fields[0].label, "Ô nhập kiểm tra IME");
            assert_eq!(model.fields[0].text_value, "Tiếng Việt có dấu");
            assert_eq!(model.fields[1].key, "debug_config_path");
        }
        Ok(())
    }

    #[test]
    fn compact_form_reserves_grid_space_and_keeps_error_below_inputs() -> Result<(), Box<dyn std::error::Error>> {
        let number = serde_json::json!({"kind":"number","min":1.0,"max":32768.0,"step":1.0});
        let dialog: DialogState = serde_json::from_value(serde_json::json!({
            "id":1, "kind":"size", "title":"Size", "confirm_command":"test.size", "buttons":[],
            "fields":{"width":32,"height":24,"anchor":"center"},
            "field_specs":[
                {"key":"width","label":"Width","kind":number},
                {"key":"height","label":"Height","kind":number},
                {"key":"anchor","label":"Anchor","kind":{"kind":"anchor_grid",
                    "options":vec![serde_json::json!({"value":"center","label":"Center"});9]}}
            ]
        }))?;
        let mut model = DialogViewModel::from_dialog(&UiState::default(), &dialog);
        let metrics = DialogMetrics::from_tokens(&DesignTokens::from_mode(photon_painter_engine_ui::UiThemeMode::Dark));
        let h = model.compact_form_height(metrics).ok_or("missing compact layout")?;
        let [_, y] = metrics.initial_top_left([640.0, 420.0], [metrics.card_width, h]);
        assert!(y > 12.0 && y + h + 32.0 <= 408.0);
        model.error = Some("Choose an anchor point.".into());
        assert_eq!(model.compact_form_height(metrics), Some(h));
        model.fields[2].kind = model.fields[0].kind.clone();
        assert!(model.compact_form_height(metrics).is_some_and(|height| height < h));
        model.fields[0].label = "A long label that needs its own row".into();
        assert_eq!(model.compact_label_width(), None);
        Ok(())
    }

    #[test]
    fn contour_field_groups_filter_by_tab_localize_and_strip_flat_fields() -> Result<(), Box<dyn std::error::Error>> {
        use photon_painter_engine_ui::Locale;

        let dialog: DialogState = serde_json::from_value(serde_json::json!({
            "id": 7, "kind": "painter.layer_style", "title": "Layer Style", "confirm_command": "test.confirm", "buttons": [],
            "fields": {
                "ds_enabled": true,
                "ds_contour": true, "ds_contour_kind": "soft", "ds_contour_aa": true, "ds_contour_range": 50.0,
                "is_contour": false
            },
            "field_specs": [
                {"key": "ds_enabled", "label": "Enabled", "kind": {"kind": "toggle"}},
                {"key": "ds_contour", "label": "Contour", "label_key": "painter.fx.contour", "kind": {"kind": "toggle"}},
                {"key": "ds_contour_kind", "label": "Contour", "label_key": "painter.fx.contour", "kind": {"kind": "localized_select",
                    "options": [
                        {"value": "linear", "label": "painter.fx.contour.linear"},
                        {"value": "soft", "label": "painter.fx.contour.soft"},
                        {"value": "gaussian", "label": "painter.fx.contour.gaussian"}
                    ]}},
                {"key": "ds_contour_aa", "label": "Anti-aliased", "label_key": "painter.fx.anti_aliased", "kind": {"kind": "toggle"}},
                {"key": "ds_contour_range", "label": "Range (%)", "label_key": "painter.fx.range",
                    "kind": {"kind": "number", "min": 0.0, "max": 100.0, "step": 1.0}},
                {"key": "is_contour", "label": "Contour", "label_key": "painter.fx.contour", "kind": {"kind": "toggle"}}
            ],
            "tabs": [
                {"id": "drop_shadow", "label": "Drop Shadow", "fields": ["ds_enabled", "ds_contour", "ds_contour_kind", "ds_contour_aa", "ds_contour_range"]},
                {"id": "inner_shadow", "label": "Inner Shadow", "fields": ["is_contour"]}
            ],
            "field_groups": [{
                "id": "ds_contour_group", "label": "Contour", "label_key": "painter.fx.contour", "kind": "contour",
                "fields": ["ds_contour", "ds_contour_kind", "ds_contour_aa", "ds_contour_range"]
            }],
            "active_tab": "drop_shadow"
        }))?;
        assert_eq!(serde_json::from_value::<DialogState>(serde_json::to_value(&dialog)?)?, dialog);

        let mut ui = UiState::default();
        ui.locale = Locale::Vi;
        ui.i18n.insert_batch(&[
            ("painter.fx.contour", "Contour", "Đường viền (Contour)"),
            ("painter.fx.contour.linear", "Linear", "Tuyến tính"),
            ("painter.fx.contour.soft", "Soft", "Mềm"),
            ("painter.fx.contour.gaussian", "Gaussian", "Gauss"),
            ("painter.fx.anti_aliased", "Anti-aliased", "Khử răng cưa"),
            ("painter.fx.range", "Range (%)", "Phạm vi (%)"),
        ]);

        let model = DialogViewModel::from_dialog(&ui, &dialog);
        assert_eq!(model.field_groups.len(), 1);
        let group = &model.field_groups[0];
        assert_eq!(group.id, "ds_contour_group");
        assert_eq!(group.label, "Đường viền (Contour)");
        assert_eq!(group.kind, DialogFieldGroupKind::Contour);
        let keys: Vec<&str> = group.fields.iter().map(|f| f.key.as_str()).collect();
        assert_eq!(keys, vec!["ds_contour", "ds_contour_kind", "ds_contour_aa", "ds_contour_range"]);
        assert_eq!(group.fields[0].label, "Đường viền (Contour)");
        assert!(group.fields[0].bool_value);
        assert_eq!(group.fields[1].label, "Đường viền (Contour)");
        assert_eq!(group.fields[1].text_value, "soft");
        let DialogFieldKind::LocalizedSelect { options } = &group.fields[1].kind else {
            return Err("contour kind must stay LocalizedSelect".into());
        };
        let labels: Vec<&str> = options.iter().map(|o| o.label.as_str()).collect();
        assert_eq!(labels, vec!["Tuyến tính", "Mềm", "Gauss"]);
        assert_eq!(group.fields[2].label, "Khử răng cưa");
        assert!(group.fields[2].bool_value);
        assert_eq!(group.fields[3].label, "Phạm vi (%)");
        assert_eq!(group.fields[3].number_value, 50.0);
        let flat_keys: Vec<&str> = model.fields.iter().map(|f| f.key.as_str()).collect();
        assert_eq!(flat_keys, vec!["ds_enabled"], "grouped keys must be stripped from flat `dialog.fields`");
        assert_eq!(dialog.fields.get("ds_contour"), Some(&serde_json::json!(true)), "engine field state stays flat");

        ui.locale = Locale::En;
        let en = DialogViewModel::from_dialog(&ui, &dialog);
        let group = &en.field_groups[0];
        assert_eq!(group.label, "Contour");
        let DialogFieldKind::LocalizedSelect { options } = &group.fields[1].kind else {
            return Err("contour kind must stay LocalizedSelect".into());
        };
        let labels: Vec<&str> = options.iter().map(|o| o.label.as_str()).collect();
        assert_eq!(labels, vec!["Linear", "Soft", "Gaussian"]);
        assert_eq!(group.fields[2].label, "Anti-aliased");
        assert_eq!(group.fields[3].label, "Range (%)");

        // Another tab without the contour fields omits the group and keeps flat fields only.
        let mut inner = dialog.clone();
        inner.active_tab = Some("inner_shadow".into());
        let model = DialogViewModel::from_dialog(&ui, &inner);
        assert!(model.field_groups.is_empty());
        assert_eq!(model.fields.iter().map(|f| f.key.as_str()).collect::<Vec<_>>(), vec!["is_contour"]);

        // A group that references a field no active tab spec can resolve is skipped without hiding the flat fields.
        let mut partial = dialog.clone();
        if let Some(group) = partial.field_groups.first_mut() {
            group.fields.push("ds_missing_contour".into());
        }
        let model = DialogViewModel::from_dialog(&ui, &partial);
        assert!(model.field_groups.is_empty());
        assert_eq!(
            model.fields.iter().map(|f| f.key.as_str()).collect::<Vec<_>>(),
            vec!["ds_enabled", "ds_contour", "ds_contour_kind", "ds_contour_aa", "ds_contour_range"]
        );
        Ok(())
    }

    #[test]
    fn shrinking_window_keeps_side_tabs_and_footer_visible() {
        let metrics = DialogMetrics::from_tokens(&DesignTokens::from_mode(photon_painter_engine_ui::UiThemeMode::Dark));
        let origin = [456.0, 161.0];
        assert_eq!(metrics.side_tab_anchor([1440.0, 900.0], origin, 9), origin);
        let [x, y] = metrics.side_tab_anchor([640.0, 420.0], origin, 9);
        assert_eq!([x, y], [100.0, 12.0]);
        let [wx, wy] = metrics.side_tab_anchor_with_width([800.0, 600.0], [200.0, 80.0], 7, 680.0);
        assert_eq!([wx, wy], [108.0, 80.0]);
        let body = metrics.side_tab_body_height(396.0, 9);
        assert!(body >= 9.0 * 28.0 + 16.0);
        assert!(y + body + 102.0 <= 408.0);
    }

    #[test]
    fn clamp_offset_respects_viewport_margin_on_both_axes() {
        let metrics = DialogMetrics::from_tokens(&DesignTokens::from_mode(photon_painter_engine_ui::UiThemeMode::Dark));
        let clamped = metrics.clamp_offset([1000.0, 800.0], [500.0, 400.0], [999.0, -999.0]);
        assert_eq!(clamped, [234.0, -184.0]);
    }

    #[test]
    fn numeric_field_style_and_unit_roundtrip() -> Result<(), Box<dyn std::error::Error>> {
        use photon_painter_engine_ui::{DialogFieldSpec, NumericFieldStyle};
        use std::collections::BTreeMap;

        let ui = UiState::default();
        let dialog = DialogState {
            id: 77,
            kind: "test.numeric".into(),
            title: "Numeric".into(),
            title_key: None,
            confirm_command: "test.ok".into(),
            preview_command: None,
            cancel_command: None,
            fields: BTreeMap::from([
                ("rot".into(), serde_json::json!(45.0)),
                ("offset_x".into(), serde_json::json!(120.0)),
                ("copies".into(), serde_json::json!(5.0)),
                ("wide_slider".into(), serde_json::json!(500.0)),
                ("compact_slider".into(), serde_json::json!(75.0)),
            ]),
            reset_fields: BTreeMap::new(),
            field_specs: vec![
                DialogFieldSpec {
                    key: "rot".into(),
                    label: "Rotation".into(),
                    kind: DialogFieldKind::Number { min: -360.0, max: 360.0, step: 5.0 },
                    unit: Some("°".into()),
                    numeric_style: NumericFieldStyle::Auto,
                    ..Default::default()
                },
                DialogFieldSpec {
                    key: "offset_x".into(),
                    label: "Offset X".into(),
                    kind: DialogFieldKind::Number { min: -2000.0, max: 2000.0, step: 1.0 },
                    unit: Some("px".into()),
                    numeric_style: NumericFieldStyle::Auto,
                    ..Default::default()
                },
                DialogFieldSpec {
                    key: "copies".into(),
                    label: "Copies".into(),
                    kind: DialogFieldKind::Number { min: 1.0, max: 200.0, step: 1.0 },
                    unit: None,
                    numeric_style: NumericFieldStyle::InlineInput,
                    ..Default::default()
                },
                DialogFieldSpec {
                    key: "wide_slider".into(),
                    label: "Wide".into(),
                    kind: DialogFieldKind::Number { min: 0.0, max: 5000.0, step: 10.0 },
                    unit: Some("%".into()),
                    numeric_style: NumericFieldStyle::SliderStepper,
                    ..Default::default()
                },
                DialogFieldSpec {
                    key: "compact_slider".into(),
                    label: "Scale".into(),
                    kind: DialogFieldKind::Number { min: 1.0, max: 400.0, step: 5.0 },
                    unit: Some("%".into()),
                    numeric_style: NumericFieldStyle::InlineSliderStepper,
                    ..Default::default()
                },
            ],
            tabs: Vec::new(),
            tab_placement: photon_painter_engine_ui::DialogTabPlacement::Top,
            preferred_width: None,
            field_groups: Vec::new(),
            active_tab: None,
            buttons: Vec::new(),
            error: None,
            progress: None,
            show_live_preview: false,
            live_preview: false,
        };

        let model = DialogViewModel::from_dialog(&ui, &dialog);
        assert_eq!(model.fields.len(), 5);
        assert!(model.fields[0].uses_slider_stepper());
        assert!(!model.fields[0].uses_inline_slider_stepper());
        assert!(!model.fields[0].is_inline_row());
        assert_eq!(model.fields[0].unit.as_deref(), Some("°"));

        assert!(!model.fields[1].uses_slider_stepper());
        assert!(!model.fields[1].uses_inline_slider_stepper());
        assert!(model.fields[1].is_inline_row());
        assert_eq!(model.fields[1].unit.as_deref(), Some("px"));

        assert!(!model.fields[2].uses_slider_stepper());
        assert!(!model.fields[2].uses_inline_slider_stepper());
        assert!(model.fields[2].is_inline_row());
        assert_eq!(model.fields[2].unit, None);

        assert!(model.fields[3].uses_slider_stepper());
        assert!(!model.fields[3].uses_inline_slider_stepper());
        assert!(!model.fields[3].is_inline_row());
        assert_eq!(model.fields[3].unit.as_deref(), Some("%"));

        assert!(!model.fields[4].uses_slider_stepper());
        assert!(model.fields[4].uses_inline_slider_stepper());
        assert!(!model.fields[4].is_inline_row());
        assert_eq!(model.fields[4].unit.as_deref(), Some("%"));
        Ok(())
    }

    #[test]
    fn initial_top_left_is_horizontally_centered_and_biased_upward() {
        let metrics = DialogMetrics::from_tokens(&DesignTokens::from_mode(photon_painter_engine_ui::UiThemeMode::Dark));
        let avail = [1280.0, 800.0];
        let card = [528.0, 400.0];
        let [x, y] = metrics.initial_top_left(avail, card);
        assert_eq!(x, (1280.0 - 528.0) * 0.5);
        let geometric_center_y = (800.0 - 400.0) * 0.5;
        assert!(y < geometric_center_y, "initial y ({y}) should sit above geometric center ({geometric_center_y})");
        assert!(y >= 12.0);
    }

    #[test]
    fn clamp_size_shrinks_gracefully_below_min_when_window_is_tiny() {
        let metrics = DialogMetrics::from_tokens(&DesignTokens::from_mode(photon_painter_engine_ui::UiThemeMode::Dark));
        let [w, h] = metrics.clamp_size([320.0, 200.0], [528.0, 420.0]);
        assert!(w <= 320.0 - 24.0);
        assert!(h <= 200.0 - 24.0);
        assert!(metrics.body_max_height(h, true) >= 48.0);
    }
}
