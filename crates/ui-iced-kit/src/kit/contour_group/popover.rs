//! Popover body layout for the Layer Style Contour control (`L5`).
//!
//! Builds the localized preview + curve picker + Anti-aliased checkbox + Range slider.

use iced::widget::{Canvas, column, container, row, scrollable, space, text};
use iced::{Alignment, Border, Color, Element, Length, Shadow, Vector};
use photon_painter_engine_ui::{DialogChoice, DialogFieldKind};
use photon_painter_ui_kit::{DialogFieldModel, DialogMetrics};

use super::super::{divider, segmented_group, typed_field};
use super::checkbox::checkbox_control;
use super::preview::{ContourPreviewProgram, POPOVER_PREVIEW_H};
use super::selected_kind_label;
use crate::KitEvent;
use crate::theme::ThemeTokens;

pub(super) const POPOVER_W: f32 = 272.0;

fn popover_card_style(tokens: ThemeTokens) -> container::Style {
    container::Style {
        background: Some(tokens.surface.into()),
        text_color: Some(tokens.text),
        border: Border { color: tokens.border, width: 1.0, radius: tokens.raw.radius_md.into() },
        shadow: Shadow { color: Color { a: 0.22, ..Color::BLACK }, offset: Vector::new(0.0, 3.0), blur_radius: 10.0 },
        ..container::Style::default()
    }
}

/// Resolved model for the contour popover content.
#[derive(Clone)]
pub(super) struct ContourPopoverData {
    pub(super) tokens: ThemeTokens,
    pub(super) window_id: u64,
    pub(super) dialog_id: u64,
    pub(super) title: String,
    pub(super) enabled: bool,
    pub(super) kind_field: DialogFieldModel,
    pub(super) aa_field: DialogFieldModel,
    pub(super) range_field: DialogFieldModel,
}

impl ContourPopoverData {
    fn kind_label(&self) -> String {
        selected_kind_label(&self.kind_field)
    }

    fn kind_options(&self) -> Vec<DialogChoice> {
        match &self.kind_field.kind {
            DialogFieldKind::LocalizedSelect { options } => options.clone(),
            _ => Vec::new(),
        }
    }

    fn kind(&self) -> String {
        self.kind_field.text_value.clone()
    }

    fn range(&self) -> f32 {
        self.range_field.number_value as f32
    }

    pub(super) fn content(&self, card_width: f32) -> Element<'static, KitEvent> {
        let tokens = self.tokens;
        let window_id = self.window_id;
        let dialog_id = self.dialog_id;
        let metrics = DialogMetrics::from_tokens(&tokens.raw);
        let label_size = metrics.label_font_size;

        let preview = Canvas::new(ContourPreviewProgram {
            tokens,
            kind: self.kind(),
            range: self.range(),
            active: self.enabled,
            small: false,
        })
        .width(Length::Fill)
        .height(Length::Fixed(POPOVER_PREVIEW_H));

        let options = self.kind_options();
        let labels: Vec<String> = options.iter().map(|option| option.label.clone()).collect();
        let selected = self.kind_label();
        let kind_key = self.kind_field.key.clone();
        let kind_enabled = !self.kind_field.disabled;
        let kind_picker = segmented_group(tokens, &labels, &selected, kind_enabled, move |chosen| {
            let value = options
                .iter()
                .find(|option| option.label == chosen)
                .map_or_else(|| chosen.clone(), |o| o.value.clone());
            KitEvent::DialogFieldChanged {
                window_id,
                dialog_id,
                field: kind_key.clone(),
                value: serde_json::json!(value),
            }
        });

        let aa_key = self.aa_field.key.clone();
        let aa_control = checkbox_control(
            tokens,
            self.aa_field.bool_value,
            self.aa_field.label.clone(),
            !self.aa_field.disabled,
            label_size,
            move |next| KitEvent::DialogFieldChanged {
                window_id,
                dialog_id,
                field: aa_key.clone(),
                value: serde_json::json!(next),
            },
        );

        let range_control =
            typed_field(tokens, window_id, dialog_id, self.range_field.clone(), metrics, ["On", "Off"], true);

        let body = column![
            row![
                text(self.title.clone()).size(label_size).color(tokens.text),
                space::horizontal(),
                text(self.kind_label()).size(label_size).color(tokens.text_muted),
            ]
            .width(Length::Fill)
            .align_y(Alignment::Center),
            preview,
            kind_picker,
            divider(tokens),
            aa_control,
            column![text(self.range_field.label.clone()).size(label_size).color(tokens.text_muted), range_control,]
                .spacing(4)
                .width(Length::Fill),
        ]
        .spacing(8)
        .width(Length::Fill);

        // Shrink-to-fit when space allows; clip + scroll only when the viewport constrains us.
        container(container(scrollable(body).height(Length::Shrink).width(Length::Fill)).clip(true))
            .width(Length::Fixed(card_width))
            .padding(12)
            .style(move |_| popover_card_style(tokens))
            .into()
    }
}
