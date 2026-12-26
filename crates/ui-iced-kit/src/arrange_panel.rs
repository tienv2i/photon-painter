//! Shared **Arrange & Grid** sidebar panel (`Align`, `Pathfinder`, `Multi-Node Transform`, `Grid`) (`L5`).
//!
//! Renders identically in Docked tabs, Docked flyout overlays, and Floating sidebar cards.

use iced::widget::{Row, button, center, column, container, row, scrollable, space, text, tooltip};
use iced::{Alignment, Background, Border, Color, Element, Length};
use photon_painter_engine_ui::{ButtonVariant, IconId, Rgba8};
use photon_painter_ui_kit::{ArrangeActionSpec, ArrangePanelSpec};
use serde_json::json;

use crate::kit::divider;
use crate::pill::vector_icon_widget;
use crate::scrubber::CompactScrubber;
use crate::studio::StudioEvent;
use crate::theme::ThemeTokens;

fn rgba(c: Rgba8) -> Color {
    Color::from_rgba8(c.r, c.g, c.b, c.a as f32 / 255.0)
}

fn section_title<'a>(tokens: ThemeTokens, title: &str) -> Element<'a, StudioEvent> {
    text(title.to_string())
        .size(tokens.raw.font_size_sm)
        .color(tokens.text_muted)
        .wrapping(iced::widget::text::Wrapping::None)
        .into()
}

fn run_cmd(command_id: &str, params: serde_json::Value) -> StudioEvent {
    StudioEvent::RunCommand { command_id: command_id.to_string(), params }
}

fn icon_btn<'a>(
    tokens: ThemeTokens,
    icon: IconId,
    tip: String,
    active: bool,
    enabled: bool,
    event: StudioEvent,
) -> Element<'a, StudioEvent> {
    let fg = if !enabled {
        tokens.text_muted
    } else if active {
        tokens.accent
    } else {
        tokens.text
    };
    let mut b = button(center(vector_icon_widget(icon, 14.0, fg)))
        .width(Length::Fixed(24.0))
        .height(Length::Fixed(24.0))
        .padding(0)
        .style(move |_, st| tokens.button_style(st, ButtonVariant::Ghost, active));
    if enabled {
        b = b.on_press(event);
    }
    crate::overlay_safe_tooltip(
        b,
        container(text(tip).size(tokens.raw.font_size_sm).color(tokens.text))
            .padding([4, 8])
            .style(move |_| tokens.panel_style()),
        tooltip::Position::Top,
        4.0,
    )
}

fn action_strip<'a>(tokens: ThemeTokens, actions: &'a [ArrangeActionSpec]) -> Element<'a, StudioEvent> {
    let mut r = Row::new().spacing(2).align_y(Alignment::Center);
    for a in actions {
        let ev = run_cmd(&a.command_id, a.params.clone());
        r = r.push(icon_btn(tokens, a.icon, a.tooltip.clone(), a.active, a.enabled, ev));
    }
    r.into()
}

fn action_strip_owned<'a>(tokens: ThemeTokens, actions: Vec<ArrangeActionSpec>) -> Element<'a, StudioEvent> {
    let mut r = Row::new().spacing(2).align_y(Alignment::Center);
    for a in actions {
        let ev = run_cmd(&a.command_id, a.params);
        r = r.push(icon_btn(tokens, a.icon, a.tooltip, a.active, a.enabled, ev));
    }
    r.into()
}

fn segmented_row<'a>(
    tokens: ThemeTokens,
    items: &[(&str, &str, StudioEvent)],
    selected: &str,
) -> Element<'a, StudioEvent> {
    let sel_bg = rgba(tokens.raw.surface_selected);
    let mut r = Row::new().spacing(0).width(Length::Fill).align_y(Alignment::Center);
    for (id, label, ev) in items {
        let active = *id == selected;
        let fg = if active { tokens.accent } else { tokens.text_muted };
        let b = button(center(
            text((*label).to_string())
                .size(tokens.raw.font_size_sm)
                .color(fg)
                .wrapping(iced::widget::text::Wrapping::None),
        ))
        .width(Length::Fill)
        .height(Length::Fixed(22.0))
        .padding([0, 4])
        .style(move |_, st| {
            let mut style = tokens.button_style(st, ButtonVariant::Ghost, active);
            style.background = Some(Background::Color(if active { sel_bg } else { tokens.surface_alt }));
            style.border = Border { color: tokens.border, width: 1.0, radius: 0.0.into() };
            style
        })
        .on_press(ev.clone());
        r = r.push(b);
    }
    container(r)
        .width(Length::Fill)
        .style(move |_| container::Style {
            border: Border { color: tokens.border, width: 1.0, radius: tokens.raw.radius_sm.into() },
            ..container::Style::default()
        })
        .into()
}

fn scope_chip<'a>(tokens: ThemeTokens, label: String) -> Element<'a, StudioEvent> {
    let sel_bg = rgba(tokens.raw.surface_selected);
    container(text(label).size(10.0).color(tokens.accent).wrapping(iced::widget::text::Wrapping::None))
        .padding([1, 5])
        .style(move |_| container::Style {
            background: Some(Background::Color(sel_bg)),
            border: Border { color: tokens.border, width: 1.0, radius: tokens.raw.radius_sm.into() },
            ..container::Style::default()
        })
        .into()
}

/// Renders the shared **Arrange & Grid** panel body (used in both Docked and Floating sidebars).
pub fn arrange_panel_body<'a>(tokens: ThemeTokens, spec: &'a ArrangePanelSpec) -> Element<'a, StudioEvent> {
    arrange_panel_body_sized(tokens, spec, None)
}

pub(crate) fn arrange_panel_body_sized<'a>(
    tokens: ThemeTokens,
    spec: &'a ArrangePanelSpec,
    max_height: Option<f32>,
) -> Element<'a, StudioEvent> {
    let align_hdr = row![
        section_title(tokens, &spec.align_title),
        space().width(Length::Fill),
        scope_chip(tokens, spec.scope_badge.clone()),
    ]
    .align_y(Alignment::Center);
    let align_row_1: Vec<_> = spec.align_actions.iter().take(6).cloned().collect();
    let align_row_2: Vec<_> = spec.align_actions.iter().skip(6).cloned().collect();
    let align_controls = if align_row_2.is_empty() {
        action_strip(tokens, &spec.align_actions)
    } else {
        row![
            action_strip_owned(tokens, align_row_1),
            space().width(Length::Fixed(4.0)),
            action_strip_owned(tokens, align_row_2),
        ]
        .align_y(Alignment::Center)
        .into()
    };

    let pf_hdr = section_title(tokens, &spec.pathfinder_title);
    let pf_row = action_strip(tokens, &spec.pathfinder_actions);

    let tf_toggle_btn = {
        let active = spec.transform_box_checked;
        let fg = if !spec.transform_box_enabled {
            tokens.text_muted
        } else if active {
            tokens.accent
        } else {
            tokens.text
        };
        let mut b = button(
            row![
                vector_icon_widget(IconId::FreeTransform, 13.0, fg),
                text(spec.transform_box_label.clone())
                    .size(tokens.raw.font_size_sm)
                    .color(fg)
                    .wrapping(iced::widget::text::Wrapping::None),
            ]
            .spacing(4)
            .align_y(Alignment::Center),
        )
        .height(Length::Fixed(22.0))
        .padding([0, 6])
        .style(move |_, st| tokens.button_style(st, ButtonVariant::Ghost, active));
        if spec.transform_box_enabled {
            b = b.on_press(run_cmd("painter.path.setTransformBox", json!({ "enabled": !active })));
        }
        b
    };
    let tf_hdr = row![section_title(tokens, &spec.transform_title), space().width(Length::Fill), tf_toggle_btn]
        .align_y(Alignment::Center);
    let tf_row = action_strip(tokens, &spec.transform_actions);

    let grid_section = build_grid_section(tokens, spec);

    let scroll = scrollable(
        column![
            align_hdr,
            align_controls,
            divider(tokens),
            pf_hdr,
            pf_row,
            divider(tokens),
            tf_hdr,
            tf_row,
            divider(tokens),
            grid_section,
        ]
        .spacing(6)
        .padding([6, 8])
        .width(Length::Fill),
    )
    .width(Length::Fill)
    .height(if max_height.is_some() { Length::Shrink } else { Length::Fill });
    if let Some(max_h) = max_height {
        container(scroll).width(Length::Fill).max_height(max_h).into()
    } else {
        scroll.into()
    }
}

fn build_grid_section<'a>(tokens: ThemeTokens, spec: &'a ArrangePanelSpec) -> Element<'a, StudioEvent> {
    let grid_hdr = row![
        section_title(tokens, &spec.grid_title),
        space().width(Length::Fill),
        icon_btn(
            tokens,
            IconId::Eye,
            spec.grid_show_tip.clone(),
            spec.grid_show,
            true,
            run_cmd("painter.view.grid", json!({ "custom": !spec.grid_show })),
        ),
        icon_btn(
            tokens,
            IconId::TransformScale,
            spec.grid_snap_tip.clone(),
            spec.grid_snap,
            true,
            run_cmd("painter.view.grid", json!({ "snap": !spec.grid_snap })),
        ),
        icon_btn(
            tokens,
            IconId::AnchorGrid,
            spec.grid_draw_tip.clone(),
            spec.grid_draw_active,
            spec.has_doc,
            run_cmd("painter.tool.select", json!({ "tool": "shape", "sub_mode": "grid" })),
        ),
    ]
    .spacing(2)
    .align_y(Alignment::Center);

    let mode_seg = segmented_row(
        tokens,
        &[
            (
                "custom",
                &spec.grid_mode_labels[0],
                run_cmd("painter.view.grid", json!({ "custom": true, "isometric": false, "pixel": false })),
            ),
            (
                "iso",
                &spec.grid_mode_labels[1],
                run_cmd("painter.view.grid", json!({ "custom": false, "isometric": true, "pixel": false })),
            ),
            (
                "pixel",
                &spec.grid_mode_labels[2],
                run_cmd("painter.view.grid", json!({ "custom": false, "isometric": false, "pixel": true })),
            ),
        ],
        &spec.grid_mode,
    );

    let cols_scrubber: Element<'a, StudioEvent> = CompactScrubber::new(
        tokens,
        spec.grid_cols_label.clone(),
        spec.grid_cols.to_string(),
        f32::from(spec.grid_cols),
        1.0,
        128.0,
        1.0,
        0.0,
        true,
        move |v| run_cmd("painter.view.grid", json!({ "cols": v.round().clamp(1.0, 128.0) as u16 })),
    )
    .into();
    let rows_scrubber: Element<'a, StudioEvent> = CompactScrubber::new(
        tokens,
        spec.grid_rows_label.clone(),
        spec.grid_rows.to_string(),
        f32::from(spec.grid_rows),
        1.0,
        128.0,
        1.0,
        0.0,
        true,
        move |v| run_cmd("painter.view.grid", json!({ "rows": v.round().clamp(1.0, 128.0) as u16 })),
    )
    .into();
    let cells_row = row![
        icon_btn(
            tokens,
            IconId::Minus,
            spec.grid_dec_tip.clone(),
            false,
            spec.grid_cols > 1 || spec.grid_rows > 1,
            run_cmd("painter.view.grid", json!({ "delta": -1 })),
        ),
        cols_scrubber,
        icon_btn(
            tokens,
            IconId::LinkChain,
            spec.grid_link_tip.clone(),
            spec.grid_link,
            true,
            run_cmd("painter.view.grid", json!({ "link": !spec.grid_link })),
        ),
        rows_scrubber,
        icon_btn(
            tokens,
            IconId::Plus,
            spec.grid_inc_tip.clone(),
            false,
            spec.grid_cols < 128 || spec.grid_rows < 128,
            run_cmd("painter.view.grid", json!({ "delta": 1 })),
        ),
    ]
    .spacing(3)
    .align_y(Alignment::Center);

    let style_seg = segmented_row(
        tokens,
        &[
            ("lines", &spec.grid_style_labels[0], run_cmd("painter.view.grid", json!({ "style": "lines" }))),
            ("cells", &spec.grid_style_labels[1], run_cmd("painter.view.grid", json!({ "style": "cells" }))),
        ],
        &spec.grid_style,
    );

    let mut create_btn = button(
        text(spec.grid_create_label.clone())
            .size(tokens.raw.font_size_sm)
            .color(if spec.has_doc { tokens.text } else { tokens.text_muted })
            .wrapping(iced::widget::text::Wrapping::None),
    )
    .height(Length::Fixed(24.0))
    .padding([0, 8])
    .style(move |_, st| tokens.button_style(st, ButtonVariant::Secondary, false));
    if spec.has_doc {
        create_btn = create_btn.on_press(run_cmd("painter.shape.createGrid", json!({})));
    }

    let style_row = row![style_seg, create_btn].spacing(6).align_y(Alignment::Center);

    column![grid_hdr, mode_seg, cells_row, style_row].spacing(6).width(Length::Fill).into()
}
