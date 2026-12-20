//! Shared IME-friendly direct on-canvas text sink & Full Text Editor dialog (`L5`, `ui-iced-kit`).

use iced::widget::{
    button, column, container, mouse_area, opaque, pick_list, pin, row, scrollable, space, stack, text, text_editor,
    toggler,
};
use iced::{Alignment, Border, Color, Element, Length, Shadow, Size, Vector, keyboard, mouse};
use photon_painter_engine_ui::{ButtonVariant, IconId};
use photon_painter_ui_kit::{DialogMetrics, FullTextEditorSpec, InlineTextOverlaySpec};

use crate::ThemeTokens;
use crate::pill::vector_icon_widget;
use crate::scrubber::CompactScrubber;

/// Stable widget ID for the transparent on-canvas IME input sink (`auto-focus` target).
pub fn inline_text_sink_id() -> iced::widget::Id {
    iced::widget::Id::new("photon-inline-text-ime-sink")
}

/// Stable widget ID for the Full Text Editor dialog's multi-line `text_editor`.
pub fn full_text_editor_id() -> iced::widget::Id {
    iced::widget::Id::new("photon-full-text-editor")
}

/// Events emitted by [`full_text_editor_dialog`].
#[derive(Clone, Debug)]
pub enum FullTextEditorEvent {
    StartDrag,
    Action(text_editor::Action),
    SetFamily(String),
    SetSizePt(f32),
    SetLineHeight(f32),
    SetTracking(f32),
    SetAlign(String),
    ToggleBold(bool),
    ToggleItalic(bool),
    ToggleUnderline(bool),
    ToggleStrikethrough(bool),
    OpenColorPicker,
    SetOriginX(f32),
    SetOriginY(f32),
    ToggleLivePreview(bool),
    Reset,
    Cancel,
    Apply,
}

/// Transparent, zero-chrome IME input sink pinned at the projected canvas caret position.
///
/// Captures native OS IME (IBus/Fcitx5 Vietnamese Telex/VNI, Wayland `text-input-v3`),
/// clipboard (`Ctrl+C/V/X`), and caret/selection navigation without obscuring a single pixel
/// of the canvas.
pub fn inline_text_ime_sink<'a, M: Clone + 'a>(
    content: &'a text_editor::Content,
    on_action: impl Fn(text_editor::Action) -> M + 'a,
) -> Element<'a, M> {
    text_editor(content)
        .id(inline_text_sink_id())
        .on_action(on_action)
        .key_binding(|key_press| {
            let is_ctrl_enter = key_press.modifiers.command()
                && matches!(key_press.key, keyboard::Key::Named(keyboard::key::Named::Enter));
            let is_escape = matches!(key_press.key, keyboard::Key::Named(keyboard::key::Named::Escape));
            if is_ctrl_enter || is_escape { None } else { text_editor::Binding::from_key_press(key_press) }
        })
        .width(2.0)
        .height(Length::Fixed(2.0))
        .padding(0)
        .size(1.0)
        .style(|_, _| text_editor::Style {
            background: Color::TRANSPARENT.into(),
            border: Border { color: Color::TRANSPARENT, width: 0.0, radius: 0.0.into() },
            placeholder: Color::TRANSPARENT,
            value: Color::TRANSPARENT,
            selection: Color::TRANSPARENT,
        })
        .into()
}

/// Legacy floating card retained during migration; replaced on canvas by [`inline_text_ime_sink`].
pub fn inline_text_editor_card<'a, M: Clone + 'a>(
    tokens: ThemeTokens,
    spec: &InlineTextOverlaySpec,
    content: &'a text_editor::Content,
    on_action: impl Fn(text_editor::Action) -> M + 'a,
    on_commit: M,
    on_cancel: M,
) -> Element<'a, M> {
    let editor = text_editor(content)
        .placeholder(spec.placeholder.clone())
        .on_action(on_action)
        .key_binding(|key_press| {
            let is_ctrl_enter = key_press.modifiers.command()
                && matches!(key_press.key, keyboard::Key::Named(keyboard::key::Named::Enter));
            let is_escape = matches!(key_press.key, keyboard::Key::Named(keyboard::key::Named::Escape));
            if is_ctrl_enter || is_escape { None } else { text_editor::Binding::from_key_press(key_press) }
        })
        .height(Length::Fixed(92.0))
        .padding([6, 8])
        .size(tokens.raw.font_size_md)
        .style(move |_, status| tokens.text_editor_style(status));

    let cancel_btn =
        button(text(spec.cancel_label.clone()).size(tokens.raw.font_size_sm).wrapping(text::Wrapping::None))
            .padding([3, 10])
            .style(move |_, status| tokens.button_style(status, ButtonVariant::Secondary, false))
            .on_press(on_cancel);

    let commit_btn =
        button(text(spec.commit_label.clone()).size(tokens.raw.font_size_sm).wrapping(text::Wrapping::None))
            .padding([3, 10])
            .style(move |_, status| tokens.button_style(status, ButtonVariant::Primary, false))
            .on_press(on_commit);

    let hint_size = (tokens.raw.font_size_sm - 1.0).max(10.0);
    let footer = row![
        text(spec.hint_label.clone()).size(hint_size).color(tokens.text_muted),
        space::horizontal(),
        cancel_btn,
        commit_btn,
    ]
    .spacing(6)
    .align_y(Alignment::Center);

    let card = container(column![editor, footer].spacing(6)).width(Length::Fill).max_width(300.0).padding(8).style(
        move |_| container::Style {
            background: Some(tokens.surface.into()),
            border: Border { color: tokens.accent, width: 1.0, radius: tokens.raw.radius_md.into() },
            shadow: Shadow {
                color: Color { a: 0.35, ..Color::BLACK },
                offset: Vector::new(0.0, 4.0),
                blur_radius: 12.0,
            },
            ..container::Style::default()
        },
    );

    opaque(card)
}

/// Computes optical-center dimensions `(width, height)` for the Full Text Editor dialog,
/// clamping cleanly to small windows (`640×420`) so Titlebar and Footer are never clipped.
pub fn full_text_editor_dialog_size(viewport: Size) -> (f32, f32) {
    let max_w = (viewport.width - 24.0).max(320.0);
    let max_h = (viewport.height - 24.0).max(260.0);
    let w = 640.0f32.min(max_w);
    let h = 420.0f32.min(max_h);
    (w, h)
}

/// Renders the Full Text Editor dialog (Pattern C/B, draggable titlebar, optical-center, small-window safe).
pub fn full_text_editor_dialog<'a, M: Clone + 'a>(
    tokens: ThemeTokens,
    spec: &FullTextEditorSpec,
    content: &'a text_editor::Content,
    pos: Option<[f32; 2]>,
    viewport: Size,
    on_event: impl Fn(FullTextEditorEvent) -> M + Clone + 'a,
) -> Element<'a, M> {
    let (dialog_w, dialog_h) = full_text_editor_dialog_size(viewport);
    let compact = dialog_w < 560.0 || dialog_h < 360.0;

    // 1. Draggable Titlebar
    let drag_cb = on_event.clone();
    let close_cb = on_event.clone();
    let drag_region = mouse_area(
        row![
            vector_icon_widget(IconId::Text, 14.0, tokens.accent),
            text(spec.title.clone()).size(tokens.raw.font_size_md).color(tokens.text).wrapping(text::Wrapping::None),
            space::horizontal(),
        ]
        .spacing(8)
        .align_y(Alignment::Center)
        .width(Length::Fill)
        .height(Length::Fixed(24.0)),
    )
    .on_press(drag_cb(FullTextEditorEvent::StartDrag))
    .interaction(mouse::Interaction::Grab);

    let titlebar = container(
        row![
            drag_region,
            button(vector_icon_widget(IconId::Close, 13.0, tokens.text_muted))
                .width(Length::Fixed(24.0))
                .height(Length::Fixed(24.0))
                .padding(0)
                .style(move |_, status| tokens.button_style(status, ButtonVariant::Ghost, false))
                .on_press(close_cb(FullTextEditorEvent::Cancel)),
        ]
        .spacing(6)
        .align_y(Alignment::Center),
    )
    .width(Length::Fill)
    .padding([6, 12])
    .style(move |_| container::Style { background: Some(tokens.surface_alt.into()), ..container::Style::default() });

    // 2. Left pane: multi-line text_editor + line/char stats
    let edit_cb = on_event.clone();
    let editor_h = if compact { 112.0 } else { (dialog_h - 168.0).clamp(112.0, 236.0) };
    let editor = text_editor(content)
        .id(full_text_editor_id())
        .placeholder(spec.placeholder.clone())
        .on_action(move |act| edit_cb(FullTextEditorEvent::Action(act)))
        .key_binding(|key_press| {
            let is_ctrl_enter = key_press.modifiers.command()
                && matches!(key_press.key, keyboard::Key::Named(keyboard::key::Named::Enter));
            let is_escape = matches!(key_press.key, keyboard::Key::Named(keyboard::key::Named::Escape));
            if is_ctrl_enter || is_escape { None } else { text_editor::Binding::from_key_press(key_press) }
        })
        .height(Length::Fixed(editor_h))
        .padding([8, 10])
        .size(tokens.raw.font_size_md)
        .style(move |_, status| tokens.text_editor_style(status));

    let stats_line =
        text(format!("{}: {}  ·  {}: {}", spec.lines_label, spec.line_count, spec.chars_label, spec.char_count))
            .size(11.0)
            .color(tokens.text_muted)
            .wrapping(text::Wrapping::None);

    let editor_pane = column![editor, stats_line].spacing(6).width(Length::Fill);

    // 3. Right pane: Typography controls
    let fam_cb = on_event.clone();
    let fam_list =
        pick_list(spec.families.clone(), Some(spec.family.clone()), move |f| fam_cb(FullTextEditorEvent::SetFamily(f)))
            .width(Length::Fill)
            .text_size(tokens.raw.font_size_sm)
            .padding([4, 8])
            .style(move |_, status| tokens.pick_list_style(status))
            .menu_style(move |_| tokens.pick_menu_style());

    let mut props_col = column![
        text(spec.family_label.clone()).size(11.0).color(tokens.text_muted).wrapping(text::Wrapping::None),
        fam_list,
    ]
    .spacing(6)
    .width(Length::Fill);

    if spec.fonts_loading {
        props_col = props_col.push(
            text(spec.fonts_loading_label.clone()).size(10.5).color(tokens.accent).wrapping(text::Wrapping::None),
        );
    }

    let sz_cb = on_event.clone();
    let lh_cb = on_event.clone();
    let tr_cb = on_event.clone();
    let ox_cb = on_event.clone();
    let oy_cb = on_event.clone();

    props_col = props_col
        .push(CompactScrubber::new(
            tokens,
            spec.size_label.clone(),
            format!("{:.0} pt", spec.size_pt),
            spec.size_pt,
            6.0,
            600.0,
            1.0,
            0.0,
            true,
            move |v| sz_cb(FullTextEditorEvent::SetSizePt(v)),
        ))
        .push(CompactScrubber::new(
            tokens,
            spec.leading_label.clone(),
            format!("{:.2}x", spec.line_height_mul),
            spec.line_height_mul,
            0.5,
            4.0,
            0.05,
            0.0,
            true,
            move |v| lh_cb(FullTextEditorEvent::SetLineHeight(v)),
        ))
        .push(CompactScrubber::new(
            tokens,
            spec.tracking_label.clone(),
            format!("{:.0} px", spec.tracking),
            spec.tracking,
            -50.0,
            200.0,
            1.0,
            0.0,
            true,
            move |v| tr_cb(FullTextEditorEvent::SetTracking(v)),
        ));

    // Style toggles row: B / I / U / S
    let style_opts: [(IconId, bool, FullTextEditorEvent); 4] = [
        (IconId::TextBold, spec.bold, FullTextEditorEvent::ToggleBold(!spec.bold)),
        (IconId::TextItalic, spec.italic, FullTextEditorEvent::ToggleItalic(!spec.italic)),
        (IconId::TextUnderline, spec.underline, FullTextEditorEvent::ToggleUnderline(!spec.underline)),
        (IconId::TextStrike, spec.strikethrough, FullTextEditorEvent::ToggleStrikethrough(!spec.strikethrough)),
    ];
    let mut style_row = row![].spacing(4).align_y(Alignment::Center).width(Length::Fill);
    for (icon, active, ev) in style_opts {
        let cb = on_event.clone();
        let icon_col = if active { Color::WHITE } else { tokens.text };
        let variant = if active { ButtonVariant::Primary } else { ButtonVariant::Secondary };
        style_row = style_row.push(
            button(
                container(vector_icon_widget(icon, 14.0, icon_col))
                    .width(Length::Fill)
                    .height(Length::Fill)
                    .align_x(Alignment::Center)
                    .align_y(Alignment::Center),
            )
            .width(Length::Fill)
            .height(Length::Fixed(24.0))
            .padding(0)
            .style(move |_, status| tokens.button_style(status, variant, active))
            .on_press(cb(ev)),
        );
    }
    props_col = props_col.push(style_row);

    // Alignment segmented row
    let align_opts = [
        ("left", IconId::AlignLeft, spec.align_left_label.as_str()),
        ("center", IconId::AlignCenterH, spec.align_center_label.as_str()),
        ("right", IconId::AlignRight, spec.align_right_label.as_str()),
    ];
    let mut align_row = row![].spacing(4).align_y(Alignment::Center).width(Length::Fill);
    for (id, icon, lbl) in align_opts {
        let cb = on_event.clone();
        let active = spec.align_id == id;
        let icon_col = if active { Color::WHITE } else { tokens.text };
        let variant = if active { ButtonVariant::Primary } else { ButtonVariant::Secondary };
        align_row = align_row.push(
            button(
                container(
                    row![
                        vector_icon_widget(icon, 13.0, icon_col),
                        text(lbl.to_string()).size(11.0).color(icon_col).wrapping(text::Wrapping::None),
                    ]
                    .spacing(4)
                    .align_y(Alignment::Center),
                )
                .width(Length::Fill)
                .height(Length::Fill)
                .align_x(Alignment::Center)
                .align_y(Alignment::Center),
            )
            .width(Length::Fill)
            .height(Length::Fixed(24.0))
            .padding([0, 4])
            .style(move |_, status| tokens.button_style(status, variant, active))
            .on_press(cb(FullTextEditorEvent::SetAlign(id.to_string()))),
        );
    }
    props_col = props_col
        .push(text(spec.align_label.clone()).size(11.0).color(tokens.text_muted).wrapping(text::Wrapping::None))
        .push(align_row);

    // Color swatch trigger
    let col_cb = on_event.clone();
    let swatch_col = Color::from_rgba8(spec.color.r, spec.color.g, spec.color.b, f32::from(spec.color.a) / 255.0);
    let hex_str = format!("#{:02X}{:02X}{:02X}", spec.color.r, spec.color.g, spec.color.b);
    let color_btn = button(
        row![
            text(spec.color_label.clone()).size(11.0).color(tokens.text_muted).wrapping(text::Wrapping::None),
            space::horizontal(),
            text(hex_str).size(11.0).color(tokens.text).wrapping(text::Wrapping::None),
            container(space::horizontal().width(14.0).height(14.0)).style(move |_| container::Style {
                background: Some(swatch_col.into()),
                border: Border { color: tokens.border, width: 1.0, radius: 2.0.into() },
                ..container::Style::default()
            }),
        ]
        .spacing(6)
        .align_y(Alignment::Center)
        .height(Length::Fill),
    )
    .width(Length::Fill)
    .height(Length::Fixed(24.0))
    .padding([0, 8])
    .style(move |_, status| tokens.button_style(status, ButtonVariant::Secondary, false))
    .on_press(col_cb(FullTextEditorEvent::OpenColorPicker));
    props_col = props_col.push(color_btn);

    // Origin X / Y scrubbers side by side
    let pos_row = row![
        CompactScrubber::new(
            tokens,
            spec.x_label.clone(),
            format!("{:.0}", spec.origin_x),
            spec.origin_x as f32,
            -4096.0,
            16384.0,
            1.0,
            0.0,
            true,
            move |v| ox_cb(FullTextEditorEvent::SetOriginX(v)),
        ),
        CompactScrubber::new(
            tokens,
            spec.y_label.clone(),
            format!("{:.0}", spec.origin_y),
            spec.origin_y as f32,
            -4096.0,
            16384.0,
            1.0,
            0.0,
            true,
            move |v| oy_cb(FullTextEditorEvent::SetOriginY(v)),
        ),
    ]
    .spacing(6)
    .width(Length::Fill);
    props_col = props_col.push(pos_row);

    // Body layout (2-col on desktop, stacked scrollable on compact 640x420)
    let body_content: Element<'a, M> = if compact {
        column![editor_pane, props_col].spacing(10).width(Length::Fill).into()
    } else {
        row![
            container(editor_pane).width(Length::FillPortion(6)),
            container(space::horizontal().width(1.0).height(Length::Fill)).style(move |_| container::Style {
                background: Some(tokens.border.into()),
                ..container::Style::default()
            }),
            container(props_col).width(Length::Fixed(236.0)),
        ]
        .spacing(12)
        .width(Length::Fill)
        .into()
    };

    let body =
        scrollable(container(body_content).width(Length::Fill).padding(12)).width(Length::Fill).height(Length::Fill);

    // 4. Footer: [Live Preview toggle] ... [Reset] [Cancel] [Apply]
    let lp_cb = on_event.clone();
    let reset_cb = on_event.clone();
    let cancel_cb = on_event.clone();
    let apply_cb = on_event;
    let lp_toggle = toggler(spec.live_preview)
        .label(spec.live_preview_label.clone())
        .on_toggle(move |v| lp_cb(FullTextEditorEvent::ToggleLivePreview(v)))
        .size(16.0)
        .text_size(tokens.raw.font_size_sm)
        .style(move |_, status| tokens.toggler_style(status));

    let reset_btn = button(
        container(text(spec.reset_label.clone()).size(tokens.raw.font_size_sm).wrapping(text::Wrapping::None))
            .height(Length::Fill)
            .align_y(Alignment::Center),
    )
    .height(Length::Fixed(28.0))
    .padding([0, 12])
    .style(move |_, status| tokens.button_style(status, ButtonVariant::Secondary, false))
    .on_press(reset_cb(FullTextEditorEvent::Reset));

    let cancel_btn = button(
        container(text(spec.cancel_label.clone()).size(tokens.raw.font_size_sm).wrapping(text::Wrapping::None))
            .width(Length::Fill)
            .height(Length::Fill)
            .align_x(Alignment::Center)
            .align_y(Alignment::Center),
    )
    .width(Length::Fixed(88.0))
    .height(Length::Fixed(28.0))
    .padding([0, 10])
    .style(move |_, status| tokens.button_style(status, ButtonVariant::Secondary, false))
    .on_press(cancel_cb(FullTextEditorEvent::Cancel));

    let apply_btn = button(
        container(text(spec.apply_label.clone()).size(tokens.raw.font_size_sm).wrapping(text::Wrapping::None))
            .width(Length::Fill)
            .height(Length::Fill)
            .align_x(Alignment::Center)
            .align_y(Alignment::Center),
    )
    .width(Length::Fixed(88.0))
    .height(Length::Fixed(28.0))
    .padding([0, 10])
    .style(move |_, status| tokens.button_style(status, ButtonVariant::Primary, false))
    .on_press(apply_cb(FullTextEditorEvent::Apply));

    let footer = container(
        row![lp_toggle, space::horizontal(), reset_btn, cancel_btn, apply_btn].spacing(8).align_y(Alignment::Center),
    )
    .width(Length::Fill)
    .padding([8, 12])
    .style(move |_| container::Style { background: Some(tokens.surface_alt.into()), ..container::Style::default() });

    let sep = || {
        container(space::horizontal().width(Length::Fill).height(1.0))
            .style(move |_| container::Style { background: Some(tokens.border.into()), ..container::Style::default() })
    };

    let card = container(column![titlebar, sep(), body, sep(), footer].width(Length::Fill).height(Length::Fill))
        .width(Length::Fixed(dialog_w))
        .height(Length::Fixed(dialog_h))
        .style(move |_| container::Style {
            background: Some(tokens.surface.into()),
            border: Border { color: tokens.border, width: 1.0, radius: tokens.raw.radius_md.into() },
            shadow: Shadow {
                color: Color { a: 0.42, ..Color::BLACK },
                offset: Vector::new(0.0, 8.0),
                blur_radius: 24.0,
            },
            ..container::Style::default()
        });

    let metrics = DialogMetrics::from_tokens(&tokens.raw);
    let [ox, oy] = pos.unwrap_or_else(|| {
        metrics.initial_top_left([viewport.width.max(200.0), viewport.height.max(160.0)], [dialog_w, dialog_h])
    });
    let clamped_x = ox.clamp(8.0, (viewport.width - dialog_w - 8.0).max(8.0));
    let clamped_y = oy.clamp(8.0, (viewport.height - dialog_h - 8.0).max(8.0));

    let backdrop_alpha = if spec.live_preview { 0.08 } else { 0.45 };
    let backdrop = opaque(
        container(space::horizontal().width(Length::Fill).height(Length::Fill))
            .width(Length::Fill)
            .height(Length::Fill)
            .style(move |_| container::Style {
                background: Some(Color::from_rgba(0.0, 0.0, 0.0, backdrop_alpha).into()),
                ..container::Style::default()
            }),
    );

    stack![backdrop, pin(opaque(card)).x(clamped_x).y(clamped_y)].width(Length::Fill).height(Length::Fill).into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn full_text_editor_dialog_clamps_to_compact_640x420_window() {
        let (w_norm, h_norm) = full_text_editor_dialog_size(Size::new(1280.0, 800.0));
        assert!((w_norm - 640.0).abs() < 1e-3);
        assert!((h_norm - 420.0).abs() < 1e-3);

        let (w_small, h_small) = full_text_editor_dialog_size(Size::new(640.0, 420.0));
        assert!(w_small <= 640.0 - 24.0 + 1e-3);
        assert!(h_small <= 420.0 - 24.0 + 1e-3);
    }
}
