//! A dialog color field with a picker swatch and editable RGB hex.
use crate::{
    KitEvent,
    theme::{ThemeTokens, to_iced_color},
};
use iced::widget::{button, row, space, text_input};
use iced::{Alignment, Border, Element, Length};
use photon_painter_engine_ui::DialogFieldKind;
use photon_painter_ui_kit::{DialogFieldModel, DialogMetrics, parse_hex_color};

pub(super) fn row_view<'a>(
    tokens: ThemeTokens,
    window_id: u64,
    dialog_id: u64,
    field: DialogFieldModel,
    metrics: DialogMetrics,
) -> Element<'a, KitEvent> {
    let rgb = field.text_value.is_ascii().then(|| parse_hex_color(&field.text_value)).flatten();
    let mut swatch = button(space().width(Length::Fill).height(Length::Fill)).width(44).height(28).padding(0).style(
        move |_, status| button::Style {
            background: Some(rgb.map_or(tokens.surface_alt, to_iced_color).into()),
            border: Border {
                width: metrics.border_width,
                color: if status == button::Status::Hovered { tokens.text } else { tokens.border },
                radius: tokens.raw.radius_sm.into(),
            },
            ..button::Style::default()
        },
    );
    let mut input = text_input(&field.label, &field.text_value)
        .width(Length::Fill)
        .size(tokens.raw.font_size_md)
        .padding([metrics.input_padding[1] as u16, metrics.input_padding[0] as u16])
        .style(move |_, s| tokens.input_style(s));
    if !field.disabled
        && let DialogFieldKind::Color { picker_command } = field.kind
    {
        let key = field.key;
        swatch =
            swatch.on_press(KitEvent::DialogColorRequested { dialog_id, field: key.clone(), command: picker_command });
        input = input.on_input(move |value| KitEvent::DialogFieldChanged {
            window_id,
            dialog_id,
            field: key.clone(),
            value: value.into(),
        });
    }
    row![swatch, input].spacing(8).align_y(Alignment::Center).into()
}
