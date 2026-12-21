//! About content uses the same scroll area, title bar and footer as other dialogs.
use crate::{AppIconKind, KitEvent, app_icon_handle, theme::ThemeTokens};
use iced::widget::{Column, column, container, image, row, space, text};
use iced::{Alignment, Border, Element, Length};
use photon_painter_ui_kit::{DialogFieldModel, dialog::AboutModel};

pub(super) fn start_body<'a>(
    tokens: ThemeTokens,
    about: Option<AboutModel>,
    fields: Vec<DialogFieldModel>,
) -> (Column<'a, KitEvent>, Vec<DialogFieldModel>) {
    match about {
        Some(model) => (column![content(tokens, model)], Vec::new()),
        None => (column![], fields),
    }
}

fn content<'a>(tokens: ThemeTokens, model: AboutModel) -> Element<'a, KitEvent> {
    let t = tokens.raw;
    let version = container(text(format!("v{}", model.version)).size(t.font_size_sm).color(tokens.text))
        .padding([3, 9])
        .style(move |_| container::Style {
            background: Some(crate::theme::to_iced_color(t.surface_selected).into()),
            border: Border { radius: t.radius_md.into(), ..Border::default() },
            ..container::Style::default()
        });
    let identity = column![text(model.name).size(t.font_size_lg * 1.6).color(tokens.text), version].spacing(6);
    let mut header = row![].align_y(Alignment::Center).spacing(16);
    if let Some(icon) = app_icon_handle(AppIconKind::Painter) {
        header = header.push(image(icon).width(80).height(80));
    }
    let mut facts = column![].spacing(12);
    for (label, value) in model.details {
        facts = facts.push(
            row![
                text(label).size(t.font_size_md).color(tokens.text_muted),
                space::horizontal(),
                text(value).size(t.font_size_md).color(tokens.text)
            ]
            .spacing(12)
            .align_y(Alignment::Center),
        );
    }
    column![
        header.push(identity),
        text(model.description).size(t.font_size_md).color(tokens.text),
        super::divider(tokens),
        facts
    ]
    .padding([4, 12])
    .spacing(16)
    .width(Length::Fill)
    .into()
}
