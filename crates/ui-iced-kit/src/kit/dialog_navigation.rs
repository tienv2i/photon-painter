//! Shared side navigation for long lists of dialog tabs.
use crate::{KitEvent, theme::ThemeTokens};
use iced::widget::{button, column, container, pick_list, row, scrollable, space, text};
use iced::{Alignment, Background, Border, Element, Length};
use photon_painter_engine_ui::{ButtonVariant, DIALOG_TAB_FIELD_KEY, DialogChoice};
use photon_painter_ui_kit::DialogTabModel;

fn change(window_id: u64, dialog_id: u64, id: String) -> KitEvent {
    KitEvent::DialogFieldChanged { window_id, dialog_id, field: DIALOG_TAB_FIELD_KEY.to_owned(), value: id.into() }
}

pub(super) fn side<'a>(
    tokens: ThemeTokens,
    window_id: u64,
    dialog_id: u64,
    tabs: &[DialogTabModel],
    width: f32,
    available: f32,
) -> Element<'a, KitEvent> {
    let row_height = if available < tabs.len() as f32 * 32.0 + 16.0 { 28.0 } else { 32.0 };
    let mut list = column![].padding(8).spacing(2);
    for tab in tabs {
        let active = tab.active;
        let indicator =
            container(space::vertical()).width(Length::Fixed(2.5)).height(Length::Fixed(16.0)).style(move |_| {
                container::Style {
                    background: active.then_some(Background::Color(tokens.accent)),
                    border: Border { radius: 2.0.into(), ..Border::default() },
                    ..container::Style::default()
                }
            });
        let label = text(tab.label.clone())
            .size(tokens.raw.font_size_sm)
            .color(if active { tokens.text } else { tokens.text_muted })
            .wrapping(text::Wrapping::None);
        let content = row![indicator, label].spacing(6).align_y(Alignment::Center).height(Length::Fill);
        list = list.push(
            button(content)
                .width(Length::Fill)
                .height(row_height)
                .padding([0, 6])
                .style(move |_, status| tokens.button_style(status, ButtonVariant::Ghost, active))
                .on_press(change(window_id, dialog_id, tab.id.clone())),
        );
    }
    container(scrollable(list).height(Length::Fill))
        .width(width)
        .height(Length::Fill)
        .style(move |_| tokens.toolbar_style())
        .into()
}

pub(super) fn compact<'a>(
    tokens: ThemeTokens,
    window_id: u64,
    dialog_id: u64,
    tabs: &[DialogTabModel],
) -> Element<'a, KitEvent> {
    let options: Vec<_> = tabs.iter().map(|t| DialogChoice { label: t.label.clone(), value: t.id.clone() }).collect();
    let selected = tabs.iter().position(|t| t.active).map(|i| options[i].clone());
    container(
        pick_list(options, selected, move |c: DialogChoice| change(window_id, dialog_id, c.value))
            .width(Length::Fill)
            .text_size(tokens.raw.font_size_sm)
            .padding(4)
            .style(move |_, s| tokens.pick_list_style(s))
            .menu_style(move |_| tokens.pick_menu_style()),
    )
    .padding([4, 8])
    .width(Length::Fill)
    .into()
}

/// Keep the first and last control clear of the header and footer on compact cards.
pub(super) fn body_padding(metrics: photon_painter_ui_kit::DialogMetrics, vertical: bool) -> [u16; 2] {
    let y = if vertical { metrics.footer_spacing } else { metrics.body_padding };
    [y as u16, metrics.body_padding as u16]
}
