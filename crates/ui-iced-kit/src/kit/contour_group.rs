//! Composite Layer Style Contour control for dialog field groups (`L5`).
//!
//! Renders an enable toggle plus a preview/dropdown trigger that opens an anchored popover
//! (never a new dialog) containing the curve picker, Anti-aliased checkbox, and Range slider.

mod checkbox;
mod overlay;
mod popover;
mod preview;
mod widget;

use iced::widget::{Canvas, column, container, row, space, text};
use iced::{Alignment, Border, Element, Length};
use photon_painter_engine_ui::{DialogFieldGroupKind, DialogFieldKind, IconId};
use photon_painter_ui_kit::{DialogFieldGroupModel, DialogFieldModel, DialogMetrics};

use super::{divider, toggle_control};
use crate::KitEvent;
use crate::pill::vector_icon_widget;
use crate::theme::ThemeTokens;
use popover::ContourPopoverData;
use preview::{ContourPreviewProgram, TRIGGER_PREVIEW_H, TRIGGER_PREVIEW_W};
use widget::ContourTriggerWidget;

fn field_by_suffix<'a>(fields: &'a [DialogFieldModel], suffix: &str) -> Option<&'a DialogFieldModel> {
    fields.iter().find(|field| field.key.ends_with(suffix))
}

/// Renders a grouped dialog field cluster as one composite control.
pub(super) fn render_group<'a>(
    tokens: ThemeTokens,
    window_id: u64,
    dialog_id: u64,
    group: DialogFieldGroupModel,
    metrics: DialogMetrics,
    toggle_labels: [&str; 2],
) -> Option<Element<'a, KitEvent>> {
    match group.kind {
        DialogFieldGroupKind::Contour => Some(contour_control(tokens, window_id, dialog_id, group, metrics)),
        DialogFieldGroupKind::Generic => {
            Some(generic_group(tokens, window_id, dialog_id, group, metrics, toggle_labels))
        }
    }
}

fn group_frame<'a>(tokens: ThemeTokens, body: impl Into<Element<'a, KitEvent>>) -> Element<'a, KitEvent> {
    container(body)
        .width(Length::Fill)
        .padding(10)
        .style(move |_| iced::widget::container::Style {
            background: Some(tokens.surface.into()),
            text_color: Some(tokens.text),
            border: Border { color: tokens.border, width: 1.0, radius: tokens.raw.radius_md.into() },
            ..iced::widget::container::Style::default()
        })
        .into()
}

fn generic_group<'a>(
    tokens: ThemeTokens,
    window_id: u64,
    dialog_id: u64,
    group: DialogFieldGroupModel,
    metrics: DialogMetrics,
    toggle_labels: [&str; 2],
) -> Element<'a, KitEvent> {
    let widest_inline_slider = group
        .fields
        .iter()
        .filter(|f| f.uses_inline_slider_stepper())
        .map(|f| photon_painter_ui_kit::estimate_menu_text_width(&format!("{}:", f.label), metrics.label_font_size))
        .fold(0.0_f32, f32::max);
    let inline_slider_w =
        (widest_inline_slider > 0.0).then(|| (((widest_inline_slider + 8.0) / 4.0).ceil() * 4.0).clamp(64.0, 128.0));

    let mut body = column![text(group.label).size(metrics.label_font_size).color(tokens.text), divider(tokens),]
        .spacing(8)
        .width(Length::Fill);
    let mut fields = group.fields.into_iter().peekable();
    while let Some(field) = fields.next() {
        if matches!(field.kind, DialogFieldKind::AnchorGrid { .. })
            && fields.peek().is_some_and(|next| matches!(next.kind, DialogFieldKind::Toggle))
        {
            let mut companion_toggles = Vec::new();
            while companion_toggles.len() < 3
                && fields.peek().is_some_and(|next| matches!(next.kind, DialogFieldKind::Toggle))
            {
                if let Some(t) = fields.next() {
                    companion_toggles.push(t);
                }
            }
            let anchor_h = 3.0 * photon_painter_ui_kit::dialog::ANCHOR_CELL_SIZE + 4.0;
            let anchor_color = if field.disabled { tokens.text_muted.scale_alpha(0.55) } else { tokens.text_muted };
            let anchor_label = container(
                text(field.label.clone())
                    .size(metrics.label_font_size)
                    .line_height(1.0)
                    .color(anchor_color)
                    .wrapping(text::Wrapping::None),
            )
            .height(Length::Fixed(anchor_h))
            .align_y(Alignment::Center);
            let anchor_ctrl = super::typed_field(tokens, window_id, dialog_id, field, metrics, toggle_labels, false);
            let left_col = row![anchor_label, space::horizontal(), anchor_ctrl]
                .spacing(10)
                .width(Length::FillPortion(1))
                .align_y(Alignment::Center);

            let v_div = container(space::vertical()).width(Length::Fixed(1.0)).height(Length::Fixed(anchor_h)).style(
                move |_| iced::widget::container::Style {
                    background: Some(tokens.border.into()),
                    ..iced::widget::container::Style::default()
                },
            );

            let mut right_col = column![].spacing(14).width(Length::Fill);
            for toggle in companion_toggles {
                right_col = right_col.push(super::labeled_dialog_field(
                    tokens,
                    [window_id, dialog_id],
                    toggle,
                    metrics,
                    toggle_labels,
                    None,
                    false,
                ));
            }
            let right_box = container(right_col)
                .width(Length::FillPortion(1))
                .height(Length::Fixed(anchor_h))
                .align_y(Alignment::Center);
            body =
                body.push(row![left_col, v_div, right_box].spacing(14).width(Length::Fill).align_y(Alignment::Center));
            continue;
        }
        let lw = if field.uses_inline_slider_stepper() { inline_slider_w } else { None };
        body = body.push(super::labeled_dialog_field(
            tokens,
            [window_id, dialog_id],
            field,
            metrics,
            toggle_labels,
            lw,
            false,
        ));
    }
    group_frame(tokens, body)
}

/// Resolved localized label for the currently selected contour kind.
pub(super) fn selected_kind_label(kind_field: &DialogFieldModel) -> String {
    match &kind_field.kind {
        DialogFieldKind::LocalizedSelect { options } => options
            .iter()
            .find(|option| option.value == kind_field.text_value)
            .map(|option| option.label.clone())
            .unwrap_or_else(|| kind_field.text_value.clone()),
        _ => kind_field.text_value.clone(),
    }
}

fn contour_control<'a>(
    tokens: ThemeTokens,
    window_id: u64,
    dialog_id: u64,
    group: DialogFieldGroupModel,
    metrics: DialogMetrics,
) -> Element<'a, KitEvent> {
    let DialogFieldGroupModel { label, fields, .. } = group;
    let enabled_field = field_by_suffix(&fields, "_contour").cloned();
    let kind_field = field_by_suffix(&fields, "_contour_kind").cloned();
    let aa_field = field_by_suffix(&fields, "_contour_aa").cloned();
    let range_field = field_by_suffix(&fields, "_contour_range").cloned();

    let enabled = enabled_field.as_ref().is_some_and(|f| f.bool_value);
    let kind_key = kind_field.as_ref().map(|f| f.text_value.clone()).unwrap_or_default();
    let range = range_field.as_ref().map_or(50.0, |f| f.number_value as f32);

    let mut header = row![].spacing(8).width(Length::Fill).align_y(Alignment::Center);
    match enabled_field {
        Some(field) => {
            let key = field.key.clone();
            header =
                header.push(toggle_control(tokens, field.bool_value, label.clone(), !field.disabled, move |next| {
                    KitEvent::DialogFieldChanged {
                        window_id,
                        dialog_id,
                        field: key.clone(),
                        value: serde_json::json!(next),
                    }
                }));
        }
        None => {
            header = header.push(text(label.clone()).size(metrics.label_font_size).color(tokens.text));
        }
    }

    let (Some(kind_field), Some(aa_field), Some(range_field)) = (kind_field, aa_field, range_field) else {
        return group_frame(tokens, column![header, divider(tokens)].spacing(8).width(Length::Fill));
    };

    let kind_label = selected_kind_label(&kind_field);
    let trigger_content: Element<'a, KitEvent> = container(
        row![
            Canvas::new(ContourPreviewProgram { tokens, kind: kind_key, range, active: enabled, small: true })
                .width(Length::Fixed(TRIGGER_PREVIEW_W))
                .height(Length::Fixed(TRIGGER_PREVIEW_H)),
            text(kind_label)
                .size(metrics.label_font_size)
                .color(if enabled { tokens.text } else { tokens.text_muted })
                .wrapping(text::Wrapping::None),
            space::horizontal(),
            vector_icon_widget(IconId::ChevronDown, 10.0, tokens.text_muted),
        ]
        .spacing(6)
        .width(Length::Fill)
        .align_y(Alignment::Center),
    )
    .width(Length::Fill)
    .padding([3, 6])
    .style(move |_| trigger_style(tokens, enabled))
    .into();

    let trigger_enabled = !kind_field.disabled && !range_field.disabled && !aa_field.disabled;
    let trigger = ContourTriggerWidget {
        group_id: format!("{window_id}:{dialog_id}:{}", kind_field.key),
        content: trigger_content,
        trigger_enabled,
        data: ContourPopoverData {
            tokens,
            window_id,
            dialog_id,
            title: label,
            enabled,
            kind_field,
            aa_field,
            range_field,
        },
    };
    header = header.push(Element::new(trigger));

    let body = column![header, divider(tokens)].spacing(8).width(Length::Fill);
    group_frame(tokens, body)
}

fn trigger_style(tokens: ThemeTokens, enabled: bool) -> container::Style {
    container::Style {
        background: Some(tokens.surface_alt.into()),
        text_color: Some(if enabled { tokens.text } else { tokens.text_muted }),
        border: Border { color: tokens.border, width: 1.0, radius: tokens.raw.radius_sm.into() },
        ..container::Style::default()
    }
}
