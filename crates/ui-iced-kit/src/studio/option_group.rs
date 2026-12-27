use super::{
    Alignment, ButtonVariant, Element, IconId, Length, OptionControlSpec, OptionsBarSpec, StudioEvent, ThemeTokens,
    button, column, container, json, option_control_widget, pick_list, row, scrollable, space, text,
    vector_icon_widget,
};

pub(super) fn group_tip(tooltip: &str, controls: &[OptionControlSpec]) -> String {
    if !tooltip.is_empty() {
        return tooltip.to_string();
    }
    let Some(OptionControlSpec::Dropdown { tooltip, selected, options, .. }) = controls.first() else {
        return String::new();
    };
    options
        .iter()
        .find(|(key, _)| key == selected)
        .map_or_else(|| tooltip.clone(), |(_, label)| format!("{label} · {tooltip}"))
}

fn labeled_dropdown_row<'a>(
    tokens: ThemeTokens,
    label: &str,
    selected: &str,
    options: &[(String, String)],
    command_id: &str,
    param_key: &str,
    enabled: bool,
) -> Element<'a, StudioEvent> {
    let labels: Vec<String> = options.iter().map(|(_, lbl)| lbl.clone()).collect();
    let sel_label =
        options.iter().find(|(k, _)| k == selected).map(|(_, lbl)| lbl.clone()).or_else(|| labels.first().cloned());
    let picker: Element<'a, StudioEvent> = if enabled {
        let opts_owned = options.to_vec();
        let cmd = command_id.to_string();
        let key = param_key.to_string();
        pick_list(labels, sel_label, move |chosen| {
            let val_key = opts_owned.iter().find(|(_, lbl)| lbl == &chosen).map_or(chosen, |(k, _)| k.clone());
            StudioEvent::RunCommand { command_id: cmd.clone(), params: json!({ &key: val_key }) }
        })
        .width(Length::Fixed(116.0))
        .text_size(11.5)
        .padding([3, 7])
        .style(move |_, st| tokens.pick_list_style(st))
        .menu_style(move |_| tokens.pick_menu_style())
        .into()
    } else {
        container(
            text(sel_label.unwrap_or_default()).size(11.5).color(tokens.text_muted).wrapping(text::Wrapping::None),
        )
        .width(Length::Fixed(116.0))
        .height(Length::Fixed(24.0))
        .padding([0, 7])
        .align_y(Alignment::Center)
        .style(move |_| tokens.panel_style())
        .into()
    };
    row![
        container(
            text(label.to_string())
                .size(tokens.raw.font_size_sm)
                .color(tokens.text_muted)
                .wrapping(text::Wrapping::None),
        )
        .width(Length::Fill)
        .clip(true),
        picker,
    ]
    .spacing(8)
    .align_y(Alignment::Center)
    .width(Length::Fill)
    .into()
}

/// Render choices directly when a group has a single dropdown, or as labeled form rows when
/// multiple dropdowns share one popover.
pub fn option_group_content<'a>(
    tokens: ThemeTokens,
    bar: &'a OptionsBarSpec,
    group: &str,
) -> Option<Element<'a, StudioEvent>> {
    let controls = bar.controls.iter().find_map(|c| match c {
        OptionControlSpec::OptionGroup { id, controls, enabled: true, .. } if id == group => Some(controls),
        _ => None,
    })?;
    let multi_dropdown = controls.iter().filter(|c| matches!(c, OptionControlSpec::Dropdown { .. })).count() > 1;
    let mut list = column![].spacing(4);
    let mut actions = row![].spacing(4);
    let mut has_actions = false;
    for control in controls {
        match control {
            OptionControlSpec::Divider => list = list.push(crate::kit::divider(tokens)),
            OptionControlSpec::Dropdown { selected, options, command_id, param_key, tooltip, enabled, .. } => {
                if multi_dropdown {
                    list = list.push(labeled_dropdown_row(
                        tokens, tooltip, selected, options, command_id, param_key, *enabled,
                    ));
                } else {
                    for (key, label) in options {
                        let checked = key == selected;
                        let mark: Element<'a, StudioEvent> = if checked {
                            vector_icon_widget(IconId::Check, 14.0, tokens.accent)
                        } else {
                            space().width(14).into()
                        };
                        let item = button(
                            row![
                                mark,
                                text(label.clone()).size(tokens.raw.font_size_sm).wrapping(text::Wrapping::None)
                            ]
                            .spacing(8)
                            .height(Length::Fill)
                            .align_y(Alignment::Center),
                        )
                        .width(Length::Fill)
                        .height(24)
                        .padding([0, 6])
                        .style(move |_, status| tokens.button_style(status, ButtonVariant::Ghost, checked))
                        .on_press_maybe(enabled.then(|| StudioEvent::RunCommand {
                            command_id: command_id.clone(),
                            params: json!({(param_key):key}),
                        }));
                        list = list.push(item);
                    }
                }
            }
            OptionControlSpec::IconAction { .. } => {
                has_actions = true;
                actions = actions.push(option_control_widget(tokens, control));
            }
            _ => list = list.push(option_control_widget(tokens, control)),
        }
    }
    if has_actions {
        list = list.push(actions);
    }
    Some(scrollable(container(list).width(Length::Fill)).height(Length::Shrink).into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn group_tip_prefers_explicit_tooltip_and_falls_back_to_first_dropdown() {
        let dropdown = OptionControlSpec::Dropdown {
            id: "op".into(),
            selected: "combine".into(),
            options: vec![("combine".into(), "Combine".into())],
            width: 100.0,
            command_id: "cmd".into(),
            param_key: "op".into(),
            tooltip: "Path Op".into(),
            enabled: true,
        };
        assert_eq!(group_tip("Stroke Style", std::slice::from_ref(&dropdown)), "Stroke Style");
        assert_eq!(group_tip("", &[dropdown]), "Combine · Path Op");
        assert_eq!(group_tip("", &[]), "");
    }
}
