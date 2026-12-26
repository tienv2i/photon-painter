//! Standardized numeric controls for modal dialogs and `WidgetCard` forms (`L5`).
//!
//! - [`numeric_slider_stepper_field`]: 2-row bounded parameter (`Label ... < [editable] > [unit]` + full-width slider).
//! - [`numeric_inline_field`]: 1-row coordinate / wide-range input (`[editable][unit]`, paired with its label on one row).

use iced::widget::{button, column, container, row, slider, space, text, text_input};
use iced::{Alignment, Element, Length};
use photon_painter_engine_ui::{ButtonVariant, DialogFieldKind, IconId};
use photon_painter_ui_kit::{DialogFieldModel, DialogMetrics};
use serde_json::{Value, json};

use crate::KitEvent;
use crate::pill::vector_icon_widget;
use crate::theme::ThemeTokens;

fn snap_value(value: f64, min: f64, max: f64) -> f64 {
    let clamped = value.clamp(min, max);
    let snapped = (clamped * 100.0).round() / 100.0;
    if snapped == 0.0 { 0.0 } else { snapped }
}

fn stepper_button<'a>(
    tokens: ThemeTokens,
    icon: IconId,
    enabled: bool,
    on_press: Option<KitEvent>,
) -> Element<'a, KitEvent> {
    let color = if enabled { tokens.text_muted } else { tokens.text_muted.scale_alpha(0.45) };
    let mut btn = button(container(vector_icon_widget(icon, 11.0, color)).center(Length::Fill))
        .width(Length::Fixed(22.0))
        .height(Length::Fixed(22.0))
        .padding(0)
        .style(move |_, st| tokens.button_style(st, ButtonVariant::Ghost, false));
    if enabled && let Some(msg) = on_press {
        btn = btn.on_press(msg);
    }
    btn.into()
}

fn unit_suffix<'a>(tokens: ThemeTokens, metrics: DialogMetrics, unit: Option<String>) -> Option<Element<'a, KitEvent>> {
    let u = unit.filter(|s| !s.trim().is_empty())?;
    Some(text(u).size(metrics.label_font_size).color(tokens.text_muted).wrapping(text::Wrapping::None).into())
}

/// Renders a 2-row Slider Stepper:
/// - Row 1: `Label ... < [editable] > [unit]`
/// - Row 2: full-width `slider`
pub fn numeric_slider_stepper_field<'a>(
    tokens: ThemeTokens,
    window_id: u64,
    dialog_id: u64,
    field: DialogFieldModel,
    metrics: DialogMetrics,
) -> Element<'a, KitEvent> {
    let DialogFieldKind::Number { min, max, step } = field.kind else {
        return space::horizontal().into();
    };
    let fld = field.key;
    let enabled = !field.disabled;
    let val = field.number_value.clamp(min, max);
    let step_safe = if step > 0.0 { step } else { 1.0 };

    let dec_val = snap_value(val - step_safe, min, max);
    let inc_val = snap_value(val + step_safe, min, max);

    let dec_btn = stepper_button(
        tokens,
        IconId::ChevronLeft,
        enabled && val > min + 1e-6,
        Some(KitEvent::DialogFieldChanged { window_id, dialog_id, field: fld.clone(), value: json!(dec_val) }),
    );
    let inc_btn = stepper_button(
        tokens,
        IconId::ChevronRight,
        enabled && val < max - 1e-6,
        Some(KitEvent::DialogFieldChanged { window_id, dialog_id, field: fld.clone(), value: json!(inc_val) }),
    );

    let mut ti = text_input(&fld, &field.text_value)
        .width(Length::Fixed(60.0))
        .size(tokens.raw.font_size_sm)
        .padding([3, 6])
        .style(move |_, st| tokens.input_style(st));
    if enabled {
        let fld_txt = fld.clone();
        ti = ti.on_input(move |next| {
            let parsed = next.parse::<f64>().map_or_else(|_| Value::String(next.clone()), |n| json!(n));
            KitEvent::DialogFieldChanged { window_id, dialog_id, field: fld_txt.clone(), value: parsed }
        });
    }

    let label_color = if enabled { tokens.text_muted } else { tokens.text_muted.scale_alpha(0.55) };
    let mut header = row![
        text(field.label).size(metrics.label_font_size).color(label_color).wrapping(text::Wrapping::None),
        space::horizontal(),
        dec_btn,
        ti,
        inc_btn,
    ]
    .spacing(4)
    .width(Length::Fill)
    .align_y(Alignment::Center);
    if let Some(u) = unit_suffix(tokens, metrics, field.unit) {
        header = header.push(u);
    }

    let fld_sl = fld;
    let sl = slider(min..=max, val, move |next| {
        let target = if enabled {
            let rounded = ((next - min) / step_safe).round() * step_safe + min;
            snap_value(rounded, min, max)
        } else {
            val
        };
        KitEvent::DialogFieldChanged { window_id, dialog_id, field: fld_sl.clone(), value: json!(target) }
    })
    .step(step_safe)
    .width(Length::Fill);

    column![header, sl].spacing(4).width(Length::Fill).into()
}

/// Renders a 1-row compact Inline Slider Stepper for short labels:
/// `Label: |----------o-----------| < [editable] > [unit]`
pub fn numeric_inline_slider_stepper_field<'a>(
    tokens: ThemeTokens,
    ids: [u64; 2],
    field: DialogFieldModel,
    metrics: DialogMetrics,
    label_width: Option<f32>,
) -> Element<'a, KitEvent> {
    let [window_id, dialog_id] = ids;
    let DialogFieldKind::Number { min, max, step } = field.kind else {
        return space::horizontal().into();
    };
    let fld = field.key;
    let enabled = !field.disabled;
    let val = field.number_value.clamp(min, max);
    let step_safe = if step > 0.0 { step } else { 1.0 };

    let dec_val = snap_value(val - step_safe, min, max);
    let inc_val = snap_value(val + step_safe, min, max);

    let dec_btn = stepper_button(
        tokens,
        IconId::ChevronLeft,
        enabled && val > min + 1e-6,
        Some(KitEvent::DialogFieldChanged { window_id, dialog_id, field: fld.clone(), value: json!(dec_val) }),
    );
    let inc_btn = stepper_button(
        tokens,
        IconId::ChevronRight,
        enabled && val < max - 1e-6,
        Some(KitEvent::DialogFieldChanged { window_id, dialog_id, field: fld.clone(), value: json!(inc_val) }),
    );

    let mut ti = text_input(&fld, &field.text_value)
        .width(Length::Fixed(56.0))
        .size(tokens.raw.font_size_sm)
        .padding([3, 6])
        .style(move |_, st| tokens.input_style(st));
    if enabled {
        let fld_txt = fld.clone();
        ti = ti.on_input(move |next| {
            let parsed = next.parse::<f64>().map_or_else(|_| Value::String(next.clone()), |n| json!(n));
            KitEvent::DialogFieldChanged { window_id, dialog_id, field: fld_txt.clone(), value: parsed }
        });
    }

    let label_color = if enabled { tokens.text_muted } else { tokens.text_muted.scale_alpha(0.55) };
    let label_str = format!("{}:", field.label);
    let label_elem: Element<'a, KitEvent> = if let Some(w) = label_width {
        container(text(label_str).size(metrics.label_font_size).color(label_color).wrapping(text::Wrapping::None))
            .width(Length::Fixed(w))
            .into()
    } else {
        text(label_str).size(metrics.label_font_size).color(label_color).wrapping(text::Wrapping::None).into()
    };

    let fld_sl = fld;
    let sl = slider(min..=max, val, move |next| {
        let target = if enabled {
            let rounded = ((next - min) / step_safe).round() * step_safe + min;
            snap_value(rounded, min, max)
        } else {
            val
        };
        KitEvent::DialogFieldChanged { window_id, dialog_id, field: fld_sl.clone(), value: json!(target) }
    })
    .step(step_safe)
    .width(Length::Fill);

    let mut r = row![label_elem, sl, dec_btn, ti, inc_btn].spacing(6).width(Length::Fill).align_y(Alignment::Center);
    if let Some(u) = unit_suffix(tokens, metrics, field.unit) {
        r = r.push(u);
    }
    r.into()
}

/// Renders a 1-row inline numeric input control (`[editable][unit]`) for coordinates and wide-range fields.
pub fn numeric_inline_field<'a>(
    tokens: ThemeTokens,
    window_id: u64,
    dialog_id: u64,
    field: DialogFieldModel,
    metrics: DialogMetrics,
) -> Element<'a, KitEvent> {
    let fld = field.key;
    let enabled = !field.disabled;
    let mut ti = text_input(&fld, &field.text_value)
        .width(Length::Fixed(84.0))
        .size(tokens.raw.font_size_md)
        .padding([metrics.input_padding[1] as u16, metrics.input_padding[0] as u16])
        .style(move |_, st| tokens.input_style(st));
    if enabled {
        let fld_txt = fld;
        ti = ti.on_input(move |next| {
            let parsed = next.parse::<f64>().map_or_else(|_| Value::String(next.clone()), |n| json!(n));
            KitEvent::DialogFieldChanged { window_id, dialog_id, field: fld_txt.clone(), value: parsed }
        });
    }
    let mut r = row![ti].spacing(6).align_y(Alignment::Center);
    if let Some(u) = unit_suffix(tokens, metrics, field.unit) {
        r = r.push(u);
    }
    r.into()
}
