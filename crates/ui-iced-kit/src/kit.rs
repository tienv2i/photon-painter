//! Shared `iced` component kit backed 100% by `photon-painter-ui-kit` tokens, button styles, and dialog specs.
//!
//! Domain-agnostic so both `PhotonCZ Viewer (iced+wgpu)` and future `photon-painter-editor` reuse this kit.

use iced::advanced::layout::{self, Limits, Node};
use iced::advanced::renderer::{Quad, Renderer as CoreRenderer};
use iced::advanced::widget::Tree;
use iced::advanced::{Clipboard, Layout, Shell, Widget};
use iced::widget::image::Handle;
use iced::widget::{
    button, center, column, container, image, mouse_area, opaque, pick_list, pin, row, scrollable, slider, space,
    stack, text, text_input, toggler, tooltip,
};
use iced::{Alignment, Border, Color, Element, Length, Padding, Point, Rectangle, Shadow, Size, Theme, mouse};
use photon_painter_engine_ui::{ButtonVariant, DIALOG_TAB_FIELD_KEY, DialogFieldKind, IconId};
use photon_painter_ui_kit::{
    ButtonModel, ButtonSize, ContextMenuEntry, ContextMenuMetrics, DialogFieldModel, DialogMetrics, DialogTabModel,
    DialogViewModel, ToggleSwitchMetrics, segment_edge,
};
use serde_json::{Value, json};

pub use crate::pill::{action_icon_button, floating_pill_bar, vector_icon_widget};
use crate::theme::ThemeTokens;
use crate::{ControlLookup, KitEvent};

mod about;
mod anchor_grid;
mod contour_group;
mod dialog_color;
mod dialog_navigation;
mod numeric_field;
pub use anchor_grid::anchor_grid;
pub use numeric_field::{numeric_inline_field, numeric_inline_slider_stepper_field, numeric_slider_stepper_field};

/// Renders a themed toolbar/action button strictly bound to a registered `control_id`.
pub fn action_button<'a>(
    tokens: ThemeTokens,
    controls: &'a impl ControlLookup,
    window_id: u64,
    control_id: &'a str,
    active: bool,
) -> Element<'a, KitEvent> {
    let model = ButtonModel::from_control(controls.control(control_id), control_id, active);
    let pad = ButtonSize::Compact.padding();
    let mut btn = button(
        container(text(model.label).size(ButtonSize::Compact.font_size(&tokens.raw)).wrapping(text::Wrapping::None))
            .height(Length::Fill)
            .align_y(Alignment::Center),
    )
    .height(Length::Fixed(ButtonSize::Compact.min_height()))
    .padding([0, pad[0] as u16])
    .style(move |_, st| tokens.button_style(st, model.variant, model.active));
    if model.enabled && !controls.is_ui_locked() {
        btn = btn.on_press(KitEvent::TriggerControl { window_id, control_id: model.id });
    }
    let elem: Element<'a, KitEvent> = btn.into();
    if let Some(tip_text) = model.tooltip {
        crate::overlay_safe_tooltip(
            elem,
            container(text(tip_text).size(tokens.raw.font_size_sm)).padding(6).style(move |_| tokens.panel_style()),
            tooltip::Position::Bottom,
            4.0,
        )
    } else {
        elem
    }
}

/// Renders a vector icon button enabled or locked based on `enabled`.
pub fn icon_button_enabled<'a, Message: Clone + 'a>(
    tokens: ThemeTokens,
    icon: IconId,
    variant: ButtonVariant,
    enabled: bool,
    msg: Message,
) -> Element<'a, Message> {
    let fg = if enabled { tokens.text } else { tokens.text_muted };
    let icon_px = (tokens.raw.icon_size_sm - 1.0).max(11.0);
    let mut b = button(center(vector_icon_widget(icon, icon_px, fg)))
        .width(Length::Fixed(26.0))
        .height(Length::Fixed(26.0))
        .padding(0)
        .style(move |_, st| tokens.button_style(st, variant, false));
    if enabled {
        b = b.on_press(msg);
    }
    b.into()
}

/// Reusable lock toggle icon button (`26×26 px`, `Ghost` idle, accent highlight when locked).
pub fn size_lock_button<'a, Message: Clone + 'a>(
    tokens: ThemeTokens,
    locked: bool,
    tip: String,
    msg: Message,
) -> Element<'a, Message> {
    let icon_color = if locked { tokens.accent } else { tokens.text_muted };
    let btn = button(
        container(vector_icon_widget(IconId::Lock, 13.0, icon_color))
            .width(Length::Fill)
            .height(Length::Fill)
            .align_x(Alignment::Center)
            .align_y(Alignment::Center),
    )
    .width(Length::Fixed(26.0))
    .height(Length::Fixed(26.0))
    .padding(0)
    .style(move |_, st| tokens.button_style(st, ButtonVariant::Ghost, locked))
    .on_press(msg);
    iced::widget::tooltip(
        btn,
        container(text(tip).size(tokens.raw.font_size_sm)).padding([3, 6]).style(move |_| tokens.panel_style()),
        iced::widget::tooltip::Position::Top,
    )
    .into()
}

/// Reusable single-line text input styled for dense modal forms (`DesignTokens`).
pub fn form_input_field<'a, Message: Clone + 'a>(
    tokens: ThemeTokens,
    placeholder: &'a str,
    value: &'a str,
    on_change: Option<impl Fn(String) -> Message + 'a>,
) -> Element<'a, Message> {
    let mut ti = text_input(placeholder, value)
        .width(Length::Fill)
        .size(tokens.raw.font_size_md)
        .padding([5, 8])
        .style(move |_, st| tokens.input_style(st));
    if let Some(f) = on_change {
        ti = ti.on_input(f);
    }
    ti.into()
}

/// Reusable standard-height modal action button (`Reset`, `OK`, `Apply`, `Cancel`).
pub fn form_action_button<'a, Message: Clone + 'a>(
    tokens: ThemeTokens,
    label: String,
    variant: ButtonVariant,
    msg: Message,
) -> Element<'a, Message> {
    button(container(text(label).size(tokens.raw.font_size_sm)).height(Length::Fill).align_y(Alignment::Center))
        .height(Length::Fixed(ButtonSize::Standard.min_height()))
        .padding([0, 14])
        .style(move |_, st| tokens.button_style(st, variant, false))
        .on_press(msg)
        .into()
}

/// Reusable compact `24×24 px` Ghost close button for modal card headers.
pub fn form_close_button<'a, Message: Clone + 'a>(tokens: ThemeTokens, msg: Message) -> Element<'a, Message> {
    button(
        container(vector_icon_widget(IconId::Close, 14.0, tokens.text_muted))
            .width(Length::Fill)
            .height(Length::Fill)
            .align_x(Alignment::Center)
            .align_y(Alignment::Center),
    )
    .width(Length::Fixed(24.0))
    .height(Length::Fixed(24.0))
    .padding(0)
    .style(move |_, st| tokens.button_style(st, ButtonVariant::Ghost, false))
    .on_press(msg)
    .into()
}

/// Renders an enabled icon button (`Minimize`, `Maximize`, `Close`, ...) sized uniformly with `ui-egui`.
pub fn icon_button<'a, Message: Clone + 'a>(
    tokens: ThemeTokens,
    icon: IconId,
    variant: ButtonVariant,
    msg: Message,
) -> Element<'a, Message> {
    icon_button_enabled(tokens, icon, variant, true, msg)
}

/// Renders a compact list/filmstrip item button using shared `ui-kit` styling.
pub fn list_item_button<'a, Message: Clone + 'a>(
    tokens: ThemeTokens,
    label: &'a str,
    active: bool,
    enabled: bool,
    msg: Message,
) -> Element<'a, Message> {
    let variant = if active { ButtonVariant::Primary } else { ButtonVariant::Secondary };
    let pad = ButtonSize::Compact.padding();
    let mut b = button(
        container(text(label).size(ButtonSize::Compact.font_size(&tokens.raw)).wrapping(text::Wrapping::None))
            .height(Length::Fill)
            .align_y(Alignment::Center),
    )
    .height(Length::Fixed(ButtonSize::Compact.min_height()))
    .padding([0, pad[0] as u16])
    .style(move |_, st| tokens.button_style(st, variant, active));
    if enabled {
        b = b.on_press(msg);
    }
    b.into()
}

/// Renders a themed dialog footer button (`ButtonSize::Standard`).
fn dialog_button_shortcut_hint(button_id: &str) -> Option<&'static str> {
    match button_id {
        "confirm" => Some("Enter"),
        "cancel" => Some("Esc"),
        "save" => Some("S / Enter"),
        "discard" => Some("D / N"),
        "reset" => Some("Alt+R"),
        _ => None,
    }
}

fn dialog_button_with_shortcut_tip<'a>(
    tokens: ThemeTokens,
    window_id: u64,
    dialog_id: u64,
    button_id: impl Into<String>,
    label: impl Into<String>,
    variant: ButtonVariant,
) -> Element<'a, KitEvent> {
    let button_id = button_id.into();
    let label = label.into();
    let tip = dialog_button_shortcut_hint(&button_id).map(|k| format!("{label} ({k})"));
    let btn = dialog_button(tokens, window_id, dialog_id, button_id, label, variant);
    let Some(tip_text) = tip else {
        return btn;
    };
    crate::overlay_safe_tooltip(
        btn,
        container(text(tip_text).size(tokens.raw.font_size_sm).color(tokens.text))
            .padding([4, 8])
            .style(move |_| tokens.panel_style()),
        iced::widget::tooltip::Position::Top,
        4.0,
    )
}

pub fn dialog_button<'a>(
    tokens: ThemeTokens,
    window_id: u64,
    dialog_id: u64,
    button_id: impl Into<String>,
    label: impl Into<String>,
    variant: ButtonVariant,
) -> Element<'a, KitEvent> {
    let active = variant == ButtonVariant::Primary;
    let button_id = button_id.into();
    let inspect_id = format!("dialog.{dialog_id}.{button_id}");
    let label = label.into();
    let pad = ButtonSize::Standard.padding();
    let min_inner_w = (84.0 - pad[0] * 2.0).max(0.0);
    // Iced drops zero-height children. Balance the width spacers to keep the label centered.
    let content = column![
        space().width(min_inner_w).height(1),
        text(label).size(ButtonSize::Standard.font_size(&tokens.raw)).wrapping(text::Wrapping::None),
        space().width(min_inner_w).height(1),
    ]
    .spacing(0)
    .align_x(Alignment::Center);
    let btn = button(container(content).height(Length::Fill).align_y(Alignment::Center))
        .height(Length::Fixed(ButtonSize::Standard.min_height()))
        .padding([0, pad[0] as u16])
        .style(move |_, st| tokens.button_style(st, variant, active))
        .on_press(KitEvent::DialogButtonPressed { window_id, dialog_id, button_id });
    crate::inspect::inspect_target(
        crate::inspect::InspectMeta::new(inspect_id, "button").layer(crate::inspect::InspectLayer::Modal),
        btn,
    )
}

/// Renders one typed field row inside a modal dialog from shared `ui-kit` [`DialogFieldModel`].
pub fn dialog_field_row<'a>(
    tokens: ThemeTokens,
    window_id: u64,
    dialog_id: u64,
    field: DialogFieldModel,
    metrics: DialogMetrics,
    toggle_labels: [&str; 2],
) -> Element<'a, KitEvent> {
    typed_field(tokens, window_id, dialog_id, field, metrics, toggle_labels, false)
}

fn typed_field<'a>(
    tokens: ThemeTokens,
    window_id: u64,
    dialog_id: u64,
    field: DialogFieldModel,
    metrics: DialogMetrics,
    toggle_labels: [&str; 2],
    force_slider: bool,
) -> Element<'a, KitEvent> {
    let fld = field.key.clone();
    match field.kind {
        DialogFieldKind::Color { .. } => dialog_color::row_view(tokens, window_id, dialog_id, field, metrics),
        DialogFieldKind::Info => container(text(field.text_value).size(tokens.raw.font_size_sm))
            .padding([metrics.input_padding[1] as u16, metrics.input_padding[0] as u16])
            .width(Length::Fill)
            .style(move |_| tokens.panel_style())
            .into(),
        DialogFieldKind::Toggle => {
            let lbl = if field.bool_value { toggle_labels[0] } else { toggle_labels[1] };
            toggle_control(tokens, field.bool_value, lbl, !field.disabled, move |next| KitEvent::DialogFieldChanged {
                window_id,
                dialog_id,
                field: fld.clone(),
                value: json!(next),
            })
        }
        DialogFieldKind::Select { options } => {
            if options.len() > 5 {
                let selected =
                    options.iter().find(|o| **o == field.text_value).cloned().or_else(|| options.first().cloned());
                let pl = pick_list(options, selected, move |chosen: String| KitEvent::DialogFieldChanged {
                    window_id,
                    dialog_id,
                    field: fld.clone(),
                    value: json!(chosen),
                })
                .width(Length::Fill)
                .text_size(tokens.raw.font_size_md)
                .padding([metrics.input_padding[1] as u16, metrics.input_padding[0] as u16])
                .style(move |_, st| tokens.pick_list_style(st))
                .menu_style(move |_| tokens.pick_menu_style());
                return pl.into();
            }
            segmented_group(tokens, &options, &field.text_value, !field.disabled, move |chosen| {
                KitEvent::DialogFieldChanged { window_id, dialog_id, field: fld.clone(), value: json!(chosen) }
            })
        }
        DialogFieldKind::AnchorGrid { options } => {
            anchor_grid(tokens, &options, &field.text_value, !field.disabled, move |value| {
                KitEvent::DialogFieldChanged { window_id, dialog_id, field: fld.clone(), value: json!(value) }
            })
        }
        DialogFieldKind::LocalizedSelect { options } => {
            let selected = options.iter().find(|option| option.value == field.text_value).cloned();
            if field.disabled {
                return text(selected.map_or_else(String::new, |option| option.label)).into();
            }
            let control = pick_list(options, selected, move |choice: photon_painter_engine_ui::DialogChoice| {
                KitEvent::DialogFieldChanged { window_id, dialog_id, field: fld.clone(), value: json!(choice.value) }
            })
            .width(Length::Fill)
            .text_size(tokens.raw.font_size_md)
            .style(move |_, st| tokens.pick_list_style(st))
            .menu_style(move |_| tokens.pick_menu_style());
            control.into()
        }
        DialogFieldKind::Number { min, max, step } => {
            if !force_slider && !field.uses_slider_stepper() {
                return numeric_inline_field(tokens, window_id, dialog_id, field, metrics);
            }
            let use_slider = (force_slider || field.uses_slider_stepper()) && max > min;
            let placeholder = fld.clone();
            let mut ti = text_input(&placeholder, &field.text_value)
                .width(if use_slider { Length::Fixed(64.0) } else { Length::Fill })
                .size(tokens.raw.font_size_md)
                .padding([metrics.input_padding[1] as u16, metrics.input_padding[0] as u16])
                .style(move |_, st| tokens.input_style(st));
            if !field.disabled {
                let fld_txt = fld.clone();
                ti = ti.on_input(move |next| {
                    let parsed = next.parse::<f64>().map_or_else(|_| Value::String(next.clone()), |n| json!(n));
                    KitEvent::DialogFieldChanged { window_id, dialog_id, field: fld_txt.clone(), value: parsed }
                });
            }
            if use_slider {
                let val = field.number_value.clamp(min, max);
                let sl = slider(min..=max, val, move |next| {
                    let rounded = ((next - min) / step).round() * step + min;
                    let snapped = (rounded * 100.0).round() / 100.0;
                    KitEvent::DialogFieldChanged {
                        window_id,
                        dialog_id,
                        field: fld.clone(),
                        value: json!(snapped.clamp(min, max)),
                    }
                })
                .step(step)
                .width(Length::Fill);
                return row![sl, ti].spacing(8).align_y(Alignment::Center).into();
            }
            ti.into()
        }
        DialogFieldKind::Text => {
            let placeholder = if field.label.trim().is_empty() { fld.clone() } else { field.label.clone() };
            let mut ti = text_input(&placeholder, &field.text_value)
                .width(Length::Fill)
                .size(tokens.raw.font_size_md)
                .padding([metrics.input_padding[1] as u16, metrics.input_padding[0] as u16])
                .style(move |_, st| tokens.input_style(st));
            if !field.disabled {
                ti = ti.on_input(move |next| KitEvent::DialogFieldChanged {
                    window_id,
                    dialog_id,
                    field: fld.clone(),
                    value: Value::String(next),
                });
            }
            ti.into()
        }
    }
}

/// Renders a filmstrip thumbnail button (showing decoded RGBA8 preview or loading placeholder).
pub fn thumb_tile_button<'a, Message: Clone + 'a>(
    tokens: ThemeTokens,
    label: &'a str,
    handle: Option<Handle>,
    active: bool,
    enabled: bool,
    msg: Message,
) -> Element<'a, Message> {
    let body: Element<'a, Message> = if let Some(h) = handle {
        center(image(h).width(Length::Fill).height(Length::Fill)).into()
    } else {
        center(text("...").size(tokens.raw.font_size_sm).color(tokens.text_muted)).into()
    };
    let mut btn = button(body)
        .width(Length::Fixed(72.0))
        .height(Length::Fixed(54.0))
        .padding(3)
        .style(move |_, st| tokens.thumb_button_style(st, active, enabled));
    if enabled {
        btn = btn.on_press(msg);
    }
    tooltip(
        btn,
        container(text(label).size(tokens.raw.font_size_sm)).padding(6).style(move |_| tokens.panel_style()),
        tooltip::Position::Top,
    )
    .into()
}

/// Renders a bottom-right corner resize grip inside a dialog footer strip.
pub fn dialog_resize_grip<'a>(tokens: ThemeTokens, size_px: f32) -> Element<'a, KitEvent> {
    Element::new(ResizeGrip { color: tokens.text_muted, size_px })
}

const GRIP_INSET: f32 = 3.0;

struct ResizeGrip {
    color: Color,
    size_px: f32,
}

impl<Renderer> Widget<KitEvent, Theme, Renderer> for ResizeGrip
where
    Renderer: CoreRenderer,
{
    fn size(&self) -> Size<Length> {
        Size::new(Length::Fixed(self.size_px), Length::Fixed(self.size_px))
    }

    fn layout(&mut self, _tree: &mut Tree, _renderer: &Renderer, limits: &Limits) -> Node {
        layout::atomic(limits, Length::Fixed(self.size_px), Length::Fixed(self.size_px))
    }

    fn draw(
        &self,
        _tree: &Tree,
        renderer: &mut Renderer,
        _theme: &Theme,
        _style: &iced::advanced::renderer::Style,
        layout: Layout<'_>,
        _cursor: mouse::Cursor,
        _viewport: &Rectangle,
    ) {
        let b = layout.bounds();
        for i in 0..8 {
            let t = i as f32;
            let px = b.x + b.width - 3.0 - t;
            let py = b.y + b.height - 10.0 + t;
            renderer.fill_quad(
                Quad {
                    bounds: Rectangle::new(Point::new(px, py), Size::new(1.5, 1.5)),
                    border: Border::default(),
                    shadow: Shadow::default(),
                    snap: true,
                },
                self.color,
            );
        }
        for i in 0..5 {
            let t = i as f32;
            let px = b.x + b.width - 3.0 - t;
            let py = b.y + b.height - 7.0 + t;
            renderer.fill_quad(
                Quad {
                    bounds: Rectangle::new(Point::new(px, py), Size::new(1.5, 1.5)),
                    border: Border::default(),
                    shadow: Shadow::default(),
                    snap: true,
                },
                self.color,
            );
        }
    }

    fn update(
        &mut self,
        _tree: &mut Tree,
        event: &iced::Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        _renderer: &Renderer,
        _clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, KitEvent>,
        _viewport: &Rectangle,
    ) {
        let bounds = layout.bounds();
        let pointer = match event {
            iced::Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) => cursor.position(),
            iced::Event::Touch(iced::touch::Event::FingerPressed { position, .. }) => Some(*position),
            _ => None,
        };
        if let Some(pointer) = pointer.filter(|point| bounds.contains(*point)) {
            // Include the grip inset and the outer card hairline.
            let inset = GRIP_INSET + 1.0;
            let bottom_right = Point::new(bounds.x + bounds.width + inset, bounds.y + bounds.height + inset);
            shell.publish(KitEvent::DialogResizeStart { pointer, bottom_right });
            shell.capture_event();
        }
    }

    fn mouse_interaction(
        &self,
        _tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        _viewport: &Rectangle,
        _renderer: &Renderer,
    ) -> mouse::Interaction {
        if cursor.is_over(layout.bounds()) {
            mouse::Interaction::ResizingDiagonallyDown
        } else {
            mouse::Interaction::default()
        }
    }
}

/// Renders a unified `[on/off]` pill toggle switch styled identically to `ui-egui::kit::toggle_control`.
pub fn toggle_control<'a, Message: Clone + 'a>(
    tokens: ThemeTokens,
    checked: bool,
    label: impl Into<String>,
    enabled: bool,
    on_toggle: impl Fn(bool) -> Message + 'a,
) -> Element<'a, Message> {
    let tm = ToggleSwitchMetrics::default();
    let raw_label = label.into();
    let label_text =
        if raw_label.is_empty() { ToggleSwitchMetrics::default_label(checked).to_string() } else { raw_label };
    let mut tg = toggler(checked)
        .label(label_text)
        .size(tm.track_height)
        .spacing(tm.gap)
        .text_size(tokens.raw.font_size_sm)
        .style(move |_, st| tokens.toggler_style(st));
    if enabled {
        tg = tg.on_toggle(on_toggle);
    }
    tg.into()
}

/// Renders a seamless multi-option horizontal segmented toggle `[opt | opt | opt]` spanning full width.
pub fn segmented_group<'a, Message: Clone + 'a>(
    tokens: ThemeTokens,
    options: &[String],
    selected: &str,
    enabled: bool,
    on_select: impl Fn(String) -> Message + Clone + 'a,
) -> Element<'a, Message> {
    let count = options.len();
    let mut r = row![].spacing(0).width(Length::Fill).height(Length::Fixed(ButtonSize::Compact.min_height()));
    for (idx, opt) in options.iter().enumerate() {
        if idx > 0 {
            r = r.push(
                container(space::vertical())
                    .width(Length::Fixed(1.0))
                    .height(Length::Fill)
                    .style(move |_| tokens.divider_style()),
            );
        }
        let active = selected == opt;
        let edge = segment_edge(idx, count);
        let opt_val = opt.clone();
        let cb = on_select.clone();
        let mut b = button(center(
            text(opt.clone()).size(ButtonSize::Compact.font_size(&tokens.raw)).wrapping(text::Wrapping::None),
        ))
        .width(Length::FillPortion(1))
        .height(Length::Fill)
        .padding([0, 4])
        .style(move |_, st| tokens.segment_button_style(st, active, edge));
        if enabled {
            b = b.on_press(cb(opt_val));
        }
        r = r.push(b);
    }
    container(r).width(Length::Fill).padding(1).clip(true).style(move |_| tokens.segmented_frame_style()).into()
}

/// Renders a 1px horizontal divider line matching `ui-egui::kit::divider`.
pub fn divider<'a, Message: 'a>(tokens: ThemeTokens) -> Element<'a, Message> {
    container(space::horizontal())
        .width(Length::Fill)
        .height(Length::Fixed(1.0))
        .style(move |_| tokens.divider_style())
        .into()
}

/// Renders a 1px vertical divider line matching `ui-egui::kit::divider`.
pub fn v_divider<'a, Message: 'a>(tokens: ThemeTokens) -> Element<'a, Message> {
    container(space::vertical())
        .width(Length::Fixed(1.0))
        .height(Length::Fill)
        .style(move |_| tokens.divider_style())
        .into()
}

/// Wraps a toolbar strip in the shared theme toolbar frame.
pub fn themed_toolbar<'a, Message: 'a>(
    tokens: ThemeTokens,
    content: impl Into<Element<'a, Message>>,
) -> Element<'a, Message> {
    container(content)
        .padding([tokens.raw.toolbar_padding[1], tokens.raw.toolbar_padding[0]])
        .width(Length::Fill)
        .style(move |_| tokens.toolbar_style())
        .into()
}

/// Wraps a panel body in the shared themed panel frame.
pub fn themed_panel<'a, Message: 'a>(
    tokens: ThemeTokens,
    content: impl Into<Element<'a, Message>>,
) -> Element<'a, Message> {
    container(content).padding(10).width(Length::Fill).style(move |_| tokens.panel_style()).into()
}

/// Top-level shared theme wrapper around every window's view tree.
pub fn themed_shell<'a, Message: 'a>(
    tokens: ThemeTokens,
    content: impl Into<Element<'a, Message>>,
) -> Element<'a, Message> {
    container(content).width(Length::Fill).height(Length::Fill).style(move |_| tokens.shell_style()).into()
}

/// Wraps a dialog header strip with a draggable titlebar zone.
pub fn dialog_header_strip<'a>(
    tokens: ThemeTokens,
    metrics: DialogMetrics,
    title: String,
    close_msg: KitEvent,
) -> Element<'a, KitEvent> {
    let pad_x = metrics.header_padding[0];
    let pad_y = metrics.header_padding[1];
    let drag_label =
        container(text(title).font(tokens.font()).size(metrics.title_font_size).wrapping(text::Wrapping::None))
            .width(Length::Fill)
            .padding(Padding { top: pad_y + 2.0, right: 8.0, bottom: pad_y + 2.0, left: pad_x })
            .align_y(iced::alignment::Vertical::Center);
    let drag_zone = mouse_area(drag_label).on_press(KitEvent::DialogDragStart).interaction(mouse::Interaction::Grab);
    let close_btn = container(icon_button(tokens, IconId::Close, ButtonVariant::Ghost, close_msg))
        .padding(Padding { top: 0.0, right: pad_x, bottom: 0.0, left: 0.0 })
        .align_y(iced::alignment::Vertical::Center);
    let content = row![drag_zone, close_btn].spacing(0).align_y(Alignment::Center);
    container(content).width(Length::Fill).style(move |_| tokens.dialog_header_style()).into()
}

/// Renders a seamless horizontal tab switcher strip directly below a modal dialog's titlebar.
pub fn dialog_tab_strip<'a>(
    tokens: ThemeTokens,
    metrics: DialogMetrics,
    window_id: u64,
    dialog_id: u64,
    tabs: &[DialogTabModel],
) -> Element<'a, KitEvent> {
    let count = tabs.len();
    let mut r = row![].spacing(0).width(Length::Fill).height(Length::Fixed(ButtonSize::Compact.min_height()));
    for (idx, tab) in tabs.iter().enumerate() {
        if idx > 0 {
            r = r.push(
                container(space::vertical())
                    .width(Length::Fixed(1.0))
                    .height(Length::Fill)
                    .style(move |_| tokens.divider_style()),
            );
        }
        let active = tab.active;
        let edge = segment_edge(idx, count);
        let tab_id = tab.id.clone();
        let b = button(center(
            text(tab.label.clone()).size(ButtonSize::Compact.font_size(&tokens.raw)).wrapping(text::Wrapping::None),
        ))
        .width(Length::FillPortion(1))
        .height(Length::Fill)
        .padding([0, 6])
        .style(move |_, st| tokens.segment_button_style(st, active, edge))
        .on_press(KitEvent::DialogFieldChanged {
            window_id,
            dialog_id,
            field: DIALOG_TAB_FIELD_KEY.to_string(),
            value: Value::String(tab_id),
        });
        r = r.push(b);
    }
    let bar = container(r).width(Length::Fill).padding(1).clip(true).style(move |_| tokens.segmented_frame_style());
    container(bar)
        .width(Length::Fill)
        .padding([6, metrics.header_padding[0] as u16])
        .style(move |_| tokens.toolbar_style())
        .into()
}

/// Wraps a dialog footer strip cleanly at the bottom edge of a modal card.
pub fn dialog_footer_strip<'a, Message: 'a>(
    tokens: ThemeTokens,
    metrics: DialogMetrics,
    content: impl Into<Element<'a, Message>>,
) -> Element<'a, Message> {
    container(content)
        .width(Length::Fill)
        .padding([metrics.footer_padding[1] as u16, metrics.footer_padding[0] as u16])
        .style(move |_| tokens.dialog_footer_style())
        .into()
}

/// Wraps a dialog footer strip with a bottom-right corner resize grip overlay.
pub fn dialog_footer_strip_resizable<'a>(
    tokens: ThemeTokens,
    metrics: DialogMetrics,
    content: impl Into<Element<'a, KitEvent>>,
) -> Element<'a, KitEvent> {
    let footer_bar = dialog_footer_strip(tokens, metrics, content);
    let grip_overlay = container(dialog_resize_grip(tokens, metrics.resize_grip_size))
        .width(Length::Fill)
        .height(Length::Shrink)
        .align_x(iced::alignment::Horizontal::Right)
        .padding(Padding { top: 0.0, right: GRIP_INSET, bottom: GRIP_INSET, left: 0.0 });
    stack![footer_bar, column![space::vertical(), grip_overlay].width(Length::Fill).height(Length::Fill)]
        .width(Length::Fill)
        .height(Length::Shrink)
        .into()
}

/// Positions a top-left anchored (optical-center initial, draggable & resizable) floating dialog card
/// layer inside the available viewport bounds.
fn positioned_dialog_card<'a, Message: 'a>(
    tokens: ThemeTokens,
    dialog_card: Element<'a, Message>,
    dialog_pos: Option<[f32; 2]>,
    dialog_size: Option<[f32; 2]>,
    preferred_width: Option<f32>,
    window_size: Size,
) -> iced::widget::Container<'a, Message> {
    let metrics = DialogMetrics::from_tokens(&tokens.raw);
    let avail = [window_size.width.max(200.0), window_size.height.max(160.0)];
    let [cap_w, cap_h] = metrics.max_viewport_size(avail);
    let max_avail_w = (avail[0] - 24.0).max(160.0);
    let max_avail_h = (avail[1] - 24.0).max(120.0);

    let card_w =
        dialog_size.map_or_else(|| preferred_width.unwrap_or(metrics.card_width).min(cap_w), |s| s[0].min(max_avail_w));
    let ref_h = dialog_size.map_or(cap_h.min(440.0), |s| s[1].min(max_avail_h));
    let clamp_h = dialog_size.map_or(metrics.min_height.min(cap_h), |s| s[1].min(max_avail_h));
    let [pos_x, pos_y] = match dialog_pos {
        Some(pos) => metrics.clamp_top_left(avail, [card_w, clamp_h], pos),
        None => metrics.initial_top_left(avail, [card_w, ref_h]),
    };

    let avail_h_from_y = (avail[1] - pos_y - 12.0).max(120.0);
    let mut card_box = container(dialog_card).width(Length::Fixed(card_w));
    if let Some([_, h]) = dialog_size {
        card_box = card_box.height(Length::Fixed(h.min(max_avail_h).min(avail_h_from_y)));
    } else {
        card_box = card_box.max_height(cap_h.min(avail_h_from_y));
    }
    let card = opaque(card_box);
    container(pin(card).x(pos_x).y(pos_y)).width(Length::Fill).height(Length::Fill)
}

/// Wraps `content` so every mouse/touch event over its layout is captured (blocking clicks,
/// drags, hover, and scroll-wheel delivery to layers beneath) — unlike `iced::widget::opaque`,
/// which only captures mouse button presses.
fn pointer_shield<'a, Message: 'a, Theme: 'a, Renderer: CoreRenderer + 'a>(
    content: impl Into<Element<'a, Message, Theme, Renderer>>,
) -> Element<'a, Message, Theme, Renderer> {
    struct PointerShield<'a, Message, Theme, Renderer> {
        content: Element<'a, Message, Theme, Renderer>,
    }

    impl<Message, Theme, Renderer> Widget<Message, Theme, Renderer> for PointerShield<'_, Message, Theme, Renderer>
    where
        Renderer: CoreRenderer,
    {
        fn tag(&self) -> iced::advanced::widget::tree::Tag {
            self.content.as_widget().tag()
        }

        fn state(&self) -> iced::advanced::widget::tree::State {
            self.content.as_widget().state()
        }

        fn children(&self) -> Vec<Tree> {
            self.content.as_widget().children()
        }

        fn diff(&self, tree: &mut Tree) {
            self.content.as_widget().diff(tree);
        }

        fn size(&self) -> Size<Length> {
            self.content.as_widget().size()
        }

        fn size_hint(&self) -> Size<Length> {
            self.content.as_widget().size_hint()
        }

        fn layout(&mut self, tree: &mut Tree, renderer: &Renderer, limits: &Limits) -> Node {
            self.content.as_widget_mut().layout(tree, renderer, limits)
        }

        fn draw(
            &self,
            tree: &Tree,
            renderer: &mut Renderer,
            theme: &Theme,
            style: &iced::advanced::renderer::Style,
            layout: Layout<'_>,
            cursor: mouse::Cursor,
            viewport: &Rectangle,
        ) {
            self.content.as_widget().draw(tree, renderer, theme, style, layout, cursor, viewport);
        }

        fn operate(
            &mut self,
            tree: &mut Tree,
            layout: Layout<'_>,
            renderer: &Renderer,
            operation: &mut dyn iced::advanced::widget::Operation,
        ) {
            self.content.as_widget_mut().operate(tree, layout, renderer, operation);
        }

        fn update(
            &mut self,
            tree: &mut Tree,
            event: &iced::Event,
            layout: Layout<'_>,
            cursor: mouse::Cursor,
            renderer: &Renderer,
            clipboard: &mut dyn Clipboard,
            shell: &mut Shell<'_, Message>,
            viewport: &Rectangle,
        ) {
            self.content.as_widget_mut().update(tree, event, layout, cursor, renderer, clipboard, shell, viewport);
            if !shell.is_event_captured()
                && cursor.is_over(layout.bounds())
                && matches!(event, iced::Event::Mouse(_) | iced::Event::Touch(_))
            {
                shell.capture_event();
            }
        }

        fn mouse_interaction(
            &self,
            state: &Tree,
            layout: Layout<'_>,
            cursor: mouse::Cursor,
            viewport: &Rectangle,
            renderer: &Renderer,
        ) -> mouse::Interaction {
            let interaction = self.content.as_widget().mouse_interaction(state, layout, cursor, viewport, renderer);
            if interaction == mouse::Interaction::None && cursor.is_over(layout.bounds()) {
                mouse::Interaction::Idle
            } else {
                interaction
            }
        }

        fn overlay<'b>(
            &'b mut self,
            state: &'b mut Tree,
            layout: Layout<'b>,
            renderer: &Renderer,
            viewport: &Rectangle,
            translation: iced::Vector,
        ) -> Option<iced::overlay::Element<'b, Message, Theme, Renderer>> {
            self.content.as_widget_mut().overlay(state, layout, renderer, viewport, translation)
        }
    }

    Element::new(PointerShield { content: content.into() })
}

/// Renders a centered modal dialog card that defines its own width over an input-blocking
/// dimmed backdrop using [`ThemeTokens::backdrop_style`].
pub fn centered_modal_overlay<'a, Message: 'a>(
    tokens: ThemeTokens,
    inspect_id: &'static str,
    base: Element<'a, Message>,
    dialog_card: Element<'a, Message>,
) -> Element<'a, Message> {
    let backdrop = crate::inspect::inspect_occluder(
        inspect_id,
        crate::inspect::InspectLayer::Modal,
        pointer_shield(
            container(container(dialog_card).center_x(Length::Fill).center_y(Length::Fill))
                .width(Length::Fill)
                .height(Length::Fill)
                .style(move |_| tokens.backdrop_style()),
        ),
    );
    stack![base, backdrop].width(Length::Fill).height(Length::Fill).into()
}

/// Renders a top-left anchored (optical-center initial, draggable & resizable) modal dialog card
/// over an input-blocking dimmed backdrop layer.
pub fn modal_overlay<'a, Message: 'a>(
    tokens: ThemeTokens,
    base: Element<'a, Message>,
    dialog_card: Element<'a, Message>,
    dialog_pos: Option<[f32; 2]>,
    dialog_size: Option<[f32; 2]>,
    window_size: Size,
) -> Element<'a, Message> {
    modal_overlay_preferred(tokens, base, dialog_card, dialog_pos, dialog_size, None, true, window_size)
}

#[allow(clippy::too_many_arguments)]
fn modal_overlay_preferred<'a, Message: 'a>(
    tokens: ThemeTokens,
    base: Element<'a, Message>,
    dialog_card: Element<'a, Message>,
    dialog_pos: Option<[f32; 2]>,
    dialog_size: Option<[f32; 2]>,
    preferred_width: Option<f32>,
    dim_backdrop: bool,
    window_size: Size,
) -> Element<'a, Message> {
    let backdrop = crate::inspect::inspect_occluder(
        "dialog.modal.backdrop",
        crate::inspect::InspectLayer::Modal,
        pointer_shield(
            positioned_dialog_card(tokens, dialog_card, dialog_pos, dialog_size, preferred_width, window_size).style(
                move |_| if dim_backdrop { tokens.backdrop_style() } else { iced::widget::container::Style::default() },
            ),
        ),
    );
    stack![base, backdrop].width(Length::Fill).height(Length::Fill).into()
}

/// Renders a floating dialog card layer above `base` without a dimmed backdrop or input shield.
pub fn floating_card_layer<'a, Message: 'a>(
    tokens: ThemeTokens,
    base: Element<'a, Message>,
    dialog_card: Element<'a, Message>,
    dialog_pos: Option<[f32; 2]>,
    dialog_size: Option<[f32; 2]>,
    window_size: Size,
) -> Element<'a, Message> {
    floating_card_layer_preferred(tokens, base, dialog_card, dialog_pos, dialog_size, None, window_size)
}

/// Renders a floating dialog card layer with an optional preferred default width.
pub fn floating_card_layer_preferred<'a, Message: 'a>(
    tokens: ThemeTokens,
    base: Element<'a, Message>,
    dialog_card: Element<'a, Message>,
    dialog_pos: Option<[f32; 2]>,
    dialog_size: Option<[f32; 2]>,
    preferred_width: Option<f32>,
    window_size: Size,
) -> Element<'a, Message> {
    let layer = positioned_dialog_card(tokens, dialog_card, dialog_pos, dialog_size, preferred_width, window_size);
    stack![base, layer].width(Length::Fill).height(Length::Fill).into()
}

/// Renders a top-left anchored (optical-center initial, draggable & resizable) modal dialog card
/// over a transparent input-blocking layer with zero canvas dimming (used for Color Picker and
/// live-preview dialogs so colors/pixels underneath stay accurate).
pub fn interaction_only_overlay<'a, Message: 'a>(
    tokens: ThemeTokens,
    base: Element<'a, Message>,
    dialog_card: Element<'a, Message>,
    dialog_pos: Option<[f32; 2]>,
    dialog_size: Option<[f32; 2]>,
    window_size: Size,
) -> Element<'a, Message> {
    let shield = crate::inspect::inspect_occluder(
        "dialog.modal.backdrop",
        crate::inspect::InspectLayer::Modal,
        pointer_shield(
            positioned_dialog_card(tokens, dialog_card, dialog_pos, dialog_size, None, window_size)
                .style(|_| iced::widget::container::Style::default()),
        ),
    );
    stack![base, shield].width(Length::Fill).height(Length::Fill).into()
}

/// Renders a clamped floating right-click context menu over the current view.
pub fn context_menu_overlay<'a, Message: 'a>(
    tokens: ThemeTokens,
    base: Element<'a, Message>,
    anchor: Point,
    window_size: Size,
    entries: &[ContextMenuEntry],
    window_id: u64,
    map_event: fn(KitEvent) -> Message,
) -> Element<'a, Message> {
    let m = ContextMenuMetrics::default();
    let menu_w =
        photon_painter_ui_kit::compute_context_entries_width(entries, tokens.raw.font_size_sm, window_size.width);
    let est_h = entries.iter().fold(m.pad_y * 2.0, |acc, e| match e {
        ContextMenuEntry::Item { .. } => acc + m.item_height,
        ContextMenuEntry::Separator => acc + 7.0,
    });
    let max_h = (window_size.height - 8.0).max(80.0);
    let clamped_h = est_h.min(max_h);
    let pos_x = anchor.x.clamp(4.0, (window_size.width - menu_w - 4.0).max(4.0));
    let pos_y = anchor.y.clamp(4.0, (window_size.height - clamped_h - 4.0).max(4.0));

    let mut items_col = column![].spacing(0).width(Length::Fill);
    for entry in entries {
        match entry {
            ContextMenuEntry::Separator => {
                items_col = items_col.push(container(divider(tokens)).padding([3, 6]).width(Length::Fill));
            }
            ContextMenuEntry::Item { id, label, shortcut, command_id, enabled } => {
                let mut r = row![
                    container(text(label.clone()).size(tokens.raw.font_size_sm).wrapping(text::Wrapping::None))
                        .width(Length::Fill)
                        .clip(true),
                ]
                .spacing(6)
                .height(Length::Fill)
                .align_y(Alignment::Center);
                if !shortcut.is_empty() {
                    let sc_color = tokens.text_muted;
                    r = r.push(
                        text(*shortcut)
                            .size(tokens.raw.font_size_sm - 1.0)
                            .color(sc_color)
                            .wrapping(text::Wrapping::None),
                    );
                }
                let enabled_val = *enabled;
                let mut b = button(r)
                    .width(Length::Fill)
                    .height(Length::Fixed(m.item_height))
                    .padding([0, m.pad_x as u16])
                    .style(move |_, st| tokens.menu_item_style(st, enabled_val));
                if enabled_val {
                    b = b.on_press(KitEvent::RunCommand {
                        window_id,
                        control_id: id.clone(),
                        command_id: (*command_id).to_string(),
                    });
                }
                items_col = items_col.push(b);
            }
        }
    }

    let inner_max_h = (max_h - m.pad_y * 2.0).max(48.0);
    let scrolled_items = container(
        scrollable(items_col)
            .direction(scrollable::Direction::Vertical(
                scrollable::Scrollbar::new().width(4).margin(0).scroller_width(4),
            ))
            .width(Length::Fill)
            .height(Length::Shrink),
    )
    .width(Length::Fill)
    .max_height(inner_max_h);

    let menu_card: Element<'a, KitEvent> = opaque(
        container(scrolled_items)
            .padding([m.pad_y as u16, 4])
            .width(Length::Fixed(menu_w))
            .style(move |_| tokens.popup_style()),
    );
    let dismiss_layer: Element<'a, KitEvent> = mouse_area(container(space()).width(Length::Fill).height(Length::Fill))
        .on_press(KitEvent::CloseContextMenu)
        .on_right_press(KitEvent::CloseContextMenu)
        .into();
    let positioned: Element<'a, KitEvent> = pin(menu_card).x(pos_x).y(pos_y).into();

    stack![base, dismiss_layer.map(map_event), positioned.map(map_event)]
        .width(Length::Fill)
        .height(Length::Fill)
        .into()
}

/// Renders an active notice banner as a seamless borderless toolbar strip with a dismiss action.
pub fn notice_banner<'a, Message: Clone + 'a>(
    tokens: ThemeTokens,
    message: &'a str,
    enabled: bool,
    dismiss_msg: Message,
) -> Element<'a, Message> {
    let text_color = if enabled { tokens.text } else { tokens.text_muted };
    let content = row![
        text(message).size(tokens.raw.font_size_sm).color(text_color),
        space::horizontal(),
        icon_button_enabled(tokens, IconId::Close, ButtonVariant::Ghost, enabled, dismiss_msg),
    ]
    .spacing(8)
    .align_y(Alignment::Center);
    themed_toolbar(tokens, content)
}

/// Renders an edge Back/Next pill button along the left/right canvas zone.
pub fn edge_nav_pill<'a>(
    tokens: ThemeTokens,
    icon: IconId,
    tip_text: String,
    window_id: u64,
    control_id: &'a str,
    enabled: bool,
) -> Element<'a, KitEvent> {
    let fg = if enabled { tokens.text } else { tokens.text_muted };
    let mut btn = button(center(vector_icon_widget(icon, 18.0, fg)))
        .width(Length::Fixed(36.0))
        .height(Length::Fixed(56.0))
        .style(move |_, st| tokens.button_style(st, ButtonVariant::Secondary, false));
    if enabled {
        btn = btn.on_press(KitEvent::TriggerControl { window_id, control_id: control_id.to_string() });
    }
    tooltip(
        btn,
        container(text(tip_text).size(tokens.raw.font_size_sm)).padding(6).style(move |_| tokens.panel_style()),
        tooltip::Position::Top,
    )
    .into()
}

/// Renders an engine-driven [`DialogViewModel`] card for embedding inside [`modal_overlay`].
pub fn dialog_model_card_view<'a, Message: 'a>(
    tokens: ThemeTokens,
    model: DialogViewModel,
    window_id: u64,
    resizable_height: bool,
    max_card_height: Option<f32>,
    map_event: fn(KitEvent) -> Message,
) -> Element<'a, Message> {
    dialog_model_card_view_sized(
        tokens,
        model,
        window_id,
        resizable_height,
        max_card_height,
        DialogMetrics::from_tokens(&tokens.raw).card_width,
        map_event,
    )
}

/// Renders an engine-driven [`DialogViewModel`] card with an explicit card width (for floating
/// dialogs restored at a resized width and for parent cards shown beneath child pickers).
#[allow(clippy::too_many_arguments)]
pub fn dialog_model_card_view_sized<'a, Message: 'a>(
    tokens: ThemeTokens,
    model: DialogViewModel,
    window_id: u64,
    resizable_height: bool,
    max_card_height: Option<f32>,
    card_width: f32,
    map_event: fn(KitEvent) -> Message,
) -> Element<'a, Message> {
    dialog_model_card(tokens, model, window_id, resizable_height, true, max_card_height, None, &[], card_width)
        .map(map_event)
}

/// Renders an engine-driven [`DialogViewModel`] (e.g., Settings/Preferences) over a locking modal backdrop.
#[allow(clippy::too_many_arguments)]
pub fn dialog_model_overlay<'a, Message: 'a>(
    tokens: ThemeTokens,
    base: Element<'a, Message>,
    model: DialogViewModel,
    window_id: u64,
    dialog_pos: Option<[f32; 2]>,
    dialog_size: Option<[f32; 2]>,
    window_size: Size,
    map_event: fn(KitEvent) -> Message,
) -> Element<'a, Message> {
    let metrics = DialogMetrics::from_tokens(&tokens.raw);
    let avail = [window_size.width.max(200.0), window_size.height.max(160.0)];
    let [_, cap_h] = metrics.max_viewport_size(avail);
    let preferred_width = model.preferred_width;
    let base_w = dialog_size.map_or_else(|| preferred_width.unwrap_or(metrics.card_width), |s| s[0]);
    let width = base_w.min((avail[0] - 24.0).max(160.0));
    let dialog_pos = if dialog_size.is_none() && model.left_tab_width(width).is_some() {
        dialog_pos.map(|pos| metrics.side_tab_anchor_with_width(avail, pos, model.tabs.len(), width))
    } else {
        dialog_pos
    };
    let max_card_h = dialog_pos.map_or(cap_h, |pos| cap_h.min((avail[1] - pos[1] - 12.0).max(120.0)));
    let dim_backdrop = !model.has_preview;
    let card =
        dialog_model_card(tokens, model, window_id, dialog_size.is_some(), true, Some(max_card_h), None, &[], width)
            .map(map_event);
    modal_overlay_preferred(tokens, base, card, dialog_pos, dialog_size, preferred_width, dim_backdrop, window_size)
}

/// Positions an engine dialog as a floating non-modal panel while leaving the uncovered canvas interactive.
#[allow(clippy::too_many_arguments)]
pub fn dialog_model_panel<'a, Message: 'a>(
    tokens: ThemeTokens,
    base: Element<'a, Message>,
    model: DialogViewModel,
    window_id: u64,
    dialog_pos: Option<[f32; 2]>,
    window_size: Size,
    map_event: fn(KitEvent) -> Message,
    preview: Option<Handle>,
    tools: &[(&str, IconId)],
) -> Element<'a, Message> {
    let panel_w = 388.0_f32.min((window_size.width - 32.0).max(240.0));
    let max_card_h = (window_size.height - 32.0).max(160.0);
    let card = dialog_model_card(tokens, model, window_id, false, false, Some(max_card_h), preview, tools, panel_w)
        .map(map_event);
    let overlay: Element<'a, Message> = if let Some([px, py]) = dialog_pos {
        let clamped_x = px.clamp(8.0, (window_size.width - panel_w - 8.0).max(8.0));
        let clamped_y = py.clamp(8.0, (window_size.height - 120.0).max(8.0));
        pin(opaque(container(card).width(Length::Fixed(panel_w)))).x(clamped_x).y(clamped_y).into()
    } else {
        container(opaque(container(card).width(Length::Fixed(panel_w))))
            .width(Length::Fill)
            .height(Length::Fill)
            .align_x(Alignment::End)
            .align_y(Alignment::Center)
            .padding(16)
            .into()
    };
    stack![base, overlay].into()
}

struct DialogBodyLayout<'a> {
    metrics: DialogMetrics,
    label_width: f32,
    compact_label_width: Option<f32>,
    tools: &'a [(&'a str, IconId)],
    toggle_labels: [&'a str; 2],
    vertical: bool,
}

fn dialog_progress_widget<'a>(
    tokens: ThemeTokens,
    metrics: DialogMetrics,
    pct: u8,
    label: String,
) -> Element<'a, KitEvent> {
    let filled = u16::from(pct.clamp(1, 100));
    let empty = 100u16.saturating_sub(filled);
    let mut track =
        row![container(space::horizontal()).width(Length::FillPortion(filled)).height(Length::Fixed(4.0)).style(
            move |_| container::Style {
                background: Some(tokens.accent.into()),
                border: Border { radius: tokens.raw.radius_sm.into(), ..Border::default() },
                ..container::Style::default()
            },
        ),]
        .width(Length::Fill);
    if empty > 0 {
        track = track.push(container(space::horizontal()).width(Length::FillPortion(empty)).height(Length::Fixed(4.0)));
    }
    let bar = container(track).width(Length::Fill).height(Length::Fixed(4.0)).style(move |_| container::Style {
        background: Some(tokens.surface_alt.into()),
        border: Border { radius: tokens.raw.radius_sm.into(), ..Border::default() },
        ..container::Style::default()
    });
    column![
        row![
            text(label).size(metrics.label_font_size).color(tokens.text_muted),
            space::horizontal(),
            text(format!("{pct}%")).size(metrics.label_font_size).color(tokens.text_muted),
        ]
        .align_y(Alignment::Center),
        bar,
    ]
    .spacing(4)
    .into()
}

pub(super) fn labeled_dialog_field<'a>(
    tokens: ThemeTokens,
    ids: [u64; 2],
    field: DialogFieldModel,
    metrics: DialogMetrics,
    toggle_labels: [&str; 2],
    label_width: Option<f32>,
    vertical: bool,
) -> Element<'a, KitEvent> {
    let [window_id, dialog_id] = ids;
    if !vertical && field.uses_inline_slider_stepper() {
        return numeric_inline_slider_stepper_field(tokens, ids, field, metrics, label_width);
    }
    if !vertical && field.uses_slider_stepper() {
        return numeric_slider_stepper_field(tokens, window_id, dialog_id, field, metrics);
    }
    let numeric_vertical = vertical && matches!(field.kind, DialogFieldKind::Number { .. });
    let is_inline_num = !vertical && matches!(field.kind, DialogFieldKind::Number { .. });
    let label = if numeric_vertical { format!("{}:", field.label) } else { field.label.clone() };
    let is_toggle = matches!(field.kind, DialogFieldKind::Toggle);
    let label_color = if field.disabled { tokens.text_muted.scale_alpha(0.55) } else { tokens.text_muted };
    let inline = numeric_vertical || is_inline_num || field.is_inline_row() || label_width.is_some();
    let control = typed_field(tokens, window_id, dialog_id, field, metrics, toggle_labels, numeric_vertical);
    if is_inline_num {
        return row![
            text(label).size(metrics.label_font_size).color(label_color).wrapping(text::Wrapping::None),
            space::horizontal(),
            control,
        ]
        .spacing(10)
        .width(Length::Fill)
        .align_y(Alignment::Center)
        .into();
    }
    if inline {
        let lbl_elem: Element<'a, KitEvent> = if let Some(w) = label_width {
            container(text(label).size(metrics.label_font_size).color(label_color).wrapping(text::Wrapping::None))
                .width(Length::Fixed(w))
                .into()
        } else {
            text(label).size(metrics.label_font_size).color(label_color).wrapping(text::Wrapping::None).into()
        };
        let mut r = row![lbl_elem].spacing(10).width(Length::Fill).align_y(Alignment::Center);
        if is_toggle || label_width.is_none() {
            r = r.push(space::horizontal());
        }
        r.push(control).into()
    } else if label.trim().is_empty() {
        control
    } else {
        column![text(label).size(metrics.label_font_size).color(label_color), control]
            .spacing(metrics.field_spacing)
            .into()
    }
}

#[allow(clippy::too_many_arguments)]
fn build_dialog_body<'a>(
    tokens: ThemeTokens,
    window_id: u64,
    dialog_id: u64,
    mut body: iced::widget::Column<'a, KitEvent>,
    fields: Vec<photon_painter_ui_kit::DialogFieldModel>,
    groups: Vec<photon_painter_ui_kit::DialogFieldGroupModel>,
    progress: Option<(u8, String)>,
    error: Option<String>,
    layout: DialogBodyLayout<'_>,
) -> Element<'a, KitEvent> {
    let DialogBodyLayout { metrics, label_width, compact_label_width, tools, toggle_labels, vertical } = layout;
    body = body.spacing(if vertical { metrics.footer_spacing } else { metrics.section_spacing });
    for field in fields {
        if field.key == "tool"
            && !tools.is_empty()
            && let DialogFieldKind::LocalizedSelect { options } = &field.kind
        {
            body = body.push(dialog_tools(tokens, options, tools, &field.text_value, [window_id, dialog_id]));
            continue;
        }
        let fixed_w = (vertical || compact_label_width.is_some() || field.is_inline_row()).then_some(label_width);
        body = body.push(labeled_dialog_field(
            tokens,
            [window_id, dialog_id],
            field,
            metrics,
            toggle_labels,
            fixed_w,
            vertical,
        ));
    }
    for group in groups {
        if let Some(widget) = contour_group::render_group(tokens, window_id, dialog_id, group, metrics, toggle_labels) {
            body = body.push(widget);
        }
    }
    if let Some((pct, label)) = progress {
        body = body.push(dialog_progress_widget(tokens, metrics, pct, label));
    }
    if let Some(err) = error {
        body = body.push(text(err).size(metrics.label_font_size).color(tokens.danger));
    }
    body.into()
}

#[allow(clippy::too_many_arguments)]
fn dialog_model_card<'a>(
    tokens: ThemeTokens,
    model: DialogViewModel,
    window_id: u64,
    resizable_height: bool,
    show_resize_grip: bool,
    max_card_height: Option<f32>,
    preview: Option<Handle>,
    tools: &[(&str, IconId)],
    card_width: f32,
) -> Element<'a, KitEvent> {
    let metrics = DialogMetrics::from_tokens(&tokens.raw);
    let side_width = model.left_tab_width(card_width);
    let vertical = model.tab_placement == photon_painter_engine_ui::DialogTabPlacement::Left && !model.tabs.is_empty();
    let compact_label_width = model.compact_label_width();
    let label_width = if vertical {
        model.slider_label_width(metrics)
    } else {
        compact_label_width.unwrap_or(metrics.inline_label_width)
    };
    let header = dialog_header_strip(
        tokens,
        metrics,
        model.title,
        KitEvent::DialogButtonPressed { window_id, dialog_id: model.id, button_id: "cancel".to_string() },
    );

    let (body, fields) = about::start_body(tokens, model.about, model.fields);
    let body = build_dialog_body(
        tokens,
        window_id,
        model.id,
        body,
        fields,
        model.field_groups,
        model.progress,
        model.error,
        DialogBodyLayout {
            metrics,
            label_width,
            compact_label_width,
            tools,
            toggle_labels: [model.toggle_on_label.as_str(), model.toggle_off_label.as_str()],
            vertical,
        },
    );
    let pinned_preview_h = if preview.is_some() { 116.0 } else { 0.0 };

    let body_height = if resizable_height { Length::Fill } else { Length::Shrink };
    let mut body_scroll = container(scrollable(
        container(body).padding(dialog_navigation::body_padding(metrics, vertical)).width(Length::Fill),
    ))
    .width(Length::Fill)
    .height(body_height);
    if !resizable_height {
        let cap_h = (max_card_height.unwrap_or(metrics.max_height) - pinned_preview_h).max(120.0);
        body_scroll =
            body_scroll.max_height(metrics.body_max_height(cap_h, !model.tabs.is_empty() && side_width.is_none()));
    }

    let mut footer_row = row![].spacing(metrics.footer_spacing).align_y(Alignment::Center);
    for btn in model.left_buttons {
        footer_row = footer_row.push(dialog_button_with_shortcut_tip(
            tokens,
            window_id,
            model.id,
            btn.id,
            btn.label,
            btn.variant,
        ));
    }
    if model.show_live_preview {
        let did = model.id;
        footer_row = footer_row.push(toggle_control(
            tokens,
            model.live_preview,
            model.live_preview_label,
            true,
            move |enabled| KitEvent::DialogLivePreviewToggled { window_id, dialog_id: did, enabled },
        ));
    }
    footer_row = footer_row.push(space::horizontal());
    for btn in model.right_buttons {
        footer_row = footer_row.push(dialog_button_with_shortcut_tip(
            tokens,
            window_id,
            model.id,
            btn.id,
            btn.label,
            btn.variant,
        ));
    }
    let footer = if show_resize_grip {
        dialog_footer_strip_resizable(tokens, metrics, footer_row)
    } else {
        dialog_footer_strip(tokens, metrics, footer_row)
    };

    let card_col = push_dialog_preview_strip(tokens, column![header, divider(tokens)], preview);
    let mut card_col = card_col;
    if let Some(width) = side_width {
        let available = metrics.body_max_height(max_card_height.unwrap_or(metrics.max_height), false);
        let tabs = dialog_navigation::side(tokens, window_id, model.id, &model.tabs, width, available);
        let rule = container(space::vertical()).width(1).height(Length::Fill).style(move |_| tokens.divider_style());
        let middle_height = if resizable_height {
            Length::Fill
        } else {
            Length::Fixed(metrics.side_tab_body_height(max_card_height.unwrap_or(metrics.max_height), model.tabs.len()))
        };
        let page = model.tabs.iter().position(|tab| tab.active).unwrap_or_default();
        let fields = iced::widget::keyed::Column::new()
            .push(page, body_scroll.height(Length::Fill))
            .width(Length::Fill)
            .height(Length::Fill);
        card_col = card_col.push(row![tabs, rule, fields].height(middle_height));
    } else {
        if !model.tabs.is_empty() {
            let tabs = if vertical {
                dialog_navigation::compact(tokens, window_id, model.id, &model.tabs)
            } else {
                dialog_tab_strip(tokens, metrics, window_id, model.id, &model.tabs)
            };
            card_col = card_col.push(tabs).push(divider(tokens));
        }
        card_col = card_col.push(body_scroll);
    }
    let card_col = card_col.push(divider(tokens)).push(footer).width(Length::Fill).height(body_height);

    container(card_col)
        .width(Length::Fill)
        .height(body_height)
        .padding(1)
        .clip(true)
        .style(move |_| tokens.dialog_style())
        .into()
}

fn push_dialog_preview_strip<'a>(
    tokens: ThemeTokens,
    card_col: iced::widget::Column<'a, KitEvent>,
    preview_handle: Option<Handle>,
) -> iced::widget::Column<'a, KitEvent> {
    let Some(preview_handle) = preview_handle else {
        return card_col;
    };
    card_col
        .push(
            container(image(preview_handle).width(Length::Fill).height(Length::Fixed(104.0)))
                .padding([6, 12])
                .width(Length::Fill),
        )
        .push(divider(tokens))
}

fn dialog_tools<'a>(
    tokens: ThemeTokens,
    options: &[photon_painter_engine_ui::DialogChoice],
    tools: &[(&str, IconId)],
    selected: &str,
    [window_id, dialog_id]: [u64; 2],
) -> Element<'a, KitEvent> {
    let mut buttons = row![].spacing(4);
    for &(value, icon) in tools {
        let Some(choice) = options.iter().find(|choice| choice.value == value) else { continue };
        let active = selected == value;
        let control = button(center(vector_icon_widget(icon, 14.0, tokens.text)))
            .width(28.0)
            .height(28.0)
            .padding(0)
            .style(move |_, status| tokens.button_style(status, ButtonVariant::Ghost, active))
            .on_press(KitEvent::DialogFieldChanged {
                window_id,
                dialog_id,
                field: "tool".to_string(),
                value: json!(choice.value),
            });
        buttons = buttons.push(tooltip(
            control,
            container(text(choice.label.clone()).size(tokens.raw.font_size_sm).color(tokens.text))
                .padding(6)
                .style(move |_| tokens.panel_style()),
            tooltip::Position::Bottom,
        ));
    }
    buttons.into()
}

/// Compact, non-blocking startup crash-recovery banner (`Primary` Recover + `Ghost` Discard).
pub fn recovery_banner<'a, M: Clone + 'a>(
    tokens: ThemeTokens,
    message: String,
    recover_label: String,
    discard_label: String,
    on_recover: M,
    on_discard: M,
) -> Element<'a, M> {
    let pad = ButtonSize::Compact.padding();
    let recover_btn = button(
        container(text(recover_label).size(ButtonSize::Compact.font_size(&tokens.raw)).wrapping(text::Wrapping::None))
            .height(Length::Fill)
            .align_y(Alignment::Center),
    )
    .height(Length::Fixed(ButtonSize::Compact.min_height()))
    .padding([0, pad[0] as u16])
    .style(move |_, st| tokens.button_style(st, ButtonVariant::Primary, false))
    .on_press(on_recover);

    let discard_btn = button(
        container(text(discard_label).size(ButtonSize::Compact.font_size(&tokens.raw)).wrapping(text::Wrapping::None))
            .height(Length::Fill)
            .align_y(Alignment::Center),
    )
    .height(Length::Fixed(ButtonSize::Compact.min_height()))
    .padding([0, pad[0] as u16])
    .style(move |_, st| tokens.button_style(st, ButtonVariant::Ghost, false))
    .on_press(on_discard);

    let content = row![
        vector_icon_widget(IconId::History, 14.0, tokens.accent),
        text(message)
            .size(tokens.raw.font_size_sm)
            .color(tokens.text)
            .wrapping(text::Wrapping::None)
            .width(Length::Fill),
        recover_btn,
        discard_btn,
    ]
    .spacing(8)
    .align_y(Alignment::Center)
    .width(Length::Fill);

    container(content)
        .padding([6, 12])
        .width(Length::Fill)
        .style(move |_| container::Style {
            background: Some(iced::Background::Color(tokens.surface_alt)),
            border: Border { color: tokens.accent, width: 1.0, radius: 0.0.into() },
            ..Default::default()
        })
        .into()
}
