//! Draggable-safe checkbox row for the Contour popover (`L5`).

use iced::widget::{button, center, container, row, space, text};
use iced::{Alignment, Border, Color, Element, Length};
use photon_painter_engine_ui::IconId;
use photon_painter_engine_ui::UiThemeMode;

use crate::KitEvent;
use crate::pill::vector_icon_widget;
use crate::theme::ThemeTokens;

pub(super) fn checkbox_control<'a>(
    tokens: ThemeTokens,
    checked: bool,
    label: String,
    enabled: bool,
    label_size: f32,
    on_toggle: impl Fn(bool) -> KitEvent + 'a,
) -> Element<'a, KitEvent> {
    let mark_color = if tokens.mode == UiThemeMode::HighContrast { Color::BLACK } else { Color::WHITE };
    let mark: Element<'a, KitEvent> = if checked {
        center(vector_icon_widget(IconId::Check, 11.0, mark_color)).into()
    } else {
        space::horizontal().into()
    };
    let box_el: Element<'a, KitEvent> = container(center(mark))
        .width(Length::Fixed(16.0))
        .height(Length::Fixed(16.0))
        .padding(0)
        .style(move |_| container::Style {
            background: Some(if checked { tokens.accent } else { tokens.surface }.into()),
            border: Border {
                color: if checked { tokens.accent } else { tokens.border },
                width: 1.0,
                radius: tokens.raw.radius_sm.into(),
            },
            ..container::Style::default()
        })
        .into();
    let fg = if enabled { tokens.text } else { tokens.text_muted };
    let body = row![box_el, text(label).size(label_size).color(fg).wrapping(text::Wrapping::None),]
        .spacing(8)
        .align_y(Alignment::Center);
    let mut btn = button(body).padding([4, 4]).style(move |_, status| tokens.menu_item_style(status, enabled));
    if enabled {
        btn = btn.on_press(on_toggle(!checked));
    }
    btn.into()
}
