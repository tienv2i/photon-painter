//! Seamless left Tool Rail and resizable right Dock Sidebar with 1px edge-to-edge dividers.

use egui::{CornerRadius, Frame, Margin, Painter, Panel, Pos2, Rect, Sense, Stroke, Ui, Vec2};

use crate::theme::sharp_palette;

/// Render the seamless left vertical Tool Rail (1-column or 2-column width).
pub fn dock_tool_rail_left(ui: &mut Ui, two_columns: bool, add_contents: impl FnOnce(&mut Ui)) {
    let p = sharp_palette(ui.ctx());
    let width = if two_columns { 66.0 } else { 36.0 };
    Panel::left("painter_tool_rail")
        .resizable(false)
        .exact_size(width)
        .show_separator_line(false)
        .frame(
            Frame::NONE
                .fill(p.bg_surface)
                .inner_margin(Margin::symmetric(2, 3)),
        )
        .show(ui, |ui| {
            add_contents(ui);
            let clip = ui.clip_rect();
            let rx = ui.max_rect().right() + 2.0;
            ui.painter().line_segment(
                [
                    Pos2::new(rx - 0.5, clip.top()),
                    Pos2::new(rx - 0.5, clip.bottom()),
                ],
                Stroke::new(1.0, p.border),
            );
        });
}

fn paint_double_chevrons(painter: &Painter, center: Pos2, collapse: bool, color: egui::Color32) {
    let stroke = Stroke::new(1.25, color);
    for offset_x in [-2.5_f32, 2.5_f32] {
        let (tail_x, tip_x) = if collapse {
            (center.x + offset_x + 1.5, center.x + offset_x - 1.5)
        } else {
            (center.x + offset_x - 1.5, center.x + offset_x + 1.5)
        };
        painter.line_segment(
            [
                Pos2::new(tail_x, center.y - 3.0),
                Pos2::new(tip_x, center.y),
            ],
            stroke,
        );
        painter.line_segment(
            [
                Pos2::new(tip_x, center.y),
                Pos2::new(tail_x, center.y + 3.0),
            ],
            stroke,
        );
    }
}

/// Render the seamless left vertical Tool Rail with a top `18px` 1-col / 2-col toggle strip,
/// a scrollable middle tool list, and a pinned bottom section separated by a `1px` divider.
/// Returns `true` when the top toggle button is clicked.
pub fn dock_tool_rail_left_with_toggle(
    ui: &mut Ui,
    two_columns: bool,
    toggle_tooltip: &str,
    bottom_reserved_height: f32,
    add_tools: impl FnOnce(&mut Ui),
    add_bottom: impl FnOnce(&mut Ui),
) -> bool {
    let p = sharp_palette(ui.ctx());
    let width = if two_columns { 66.0 } else { 36.0 };
    let mut toggled = false;

    Panel::left("painter_tool_rail")
        .resizable(false)
        .exact_size(width)
        .show_separator_line(false)
        .frame(Frame::NONE.fill(p.bg_surface).inner_margin(Margin::ZERO))
        .show(ui, |ui| {
            let full_rect = ui.max_rect();
            ui.spacing_mut().item_spacing = Vec2::ZERO;

            // Top 18px full-width sharp strip with vector-drawn double chevrons + 1px divider
            let (toggle_rect, toggle_resp) =
                ui.allocate_exact_size(Vec2::new(full_rect.width(), 18.0), Sense::click());
            if ui.is_rect_visible(toggle_rect) {
                let bg = if toggle_resp.is_pointer_button_down_on() {
                    p.bg_pressed
                } else if toggle_resp.hovered() {
                    p.bg_hover
                } else {
                    p.bg_elevated
                };
                let fg = if toggle_resp.hovered() || toggle_resp.is_pointer_button_down_on() {
                    p.text_primary
                } else {
                    p.text_secondary
                };
                ui.painter()
                    .rect_filled(toggle_rect, CornerRadius::ZERO, bg);
                paint_double_chevrons(ui.painter(), toggle_rect.center(), two_columns, fg);
                let div_y = toggle_rect.bottom() - 0.5;
                ui.painter().line_segment(
                    [
                        Pos2::new(full_rect.left(), div_y),
                        Pos2::new(full_rect.right(), div_y),
                    ],
                    Stroke::new(1.0, p.border),
                );
            }
            let toggle_resp = if toggle_tooltip.is_empty() {
                toggle_resp
            } else {
                toggle_resp.on_hover_text(toggle_tooltip)
            };
            if toggle_resp.clicked() {
                toggled = true;
            }

            // Middle scrollable tool area (never collides with pinned bottom section)
            let reserved = bottom_reserved_height.max(0.0);
            let available_height = ui.available_height();
            let scroll_max_h = (available_height - reserved).max(40.0);
            let inner_w = (full_rect.width() - 4.0).max(1.0);

            egui::ScrollArea::vertical()
                .id_salt("tool_rail_scroll")
                .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
                .max_height(scroll_max_h)
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    Frame::NONE
                        .inner_margin(Margin::symmetric(2, 3))
                        .show(ui, |ui| {
                            ui.set_width(inner_w);
                            add_tools(ui);
                        });
                });

            // Bottom pinned section separated by a 1px divider
            let sep_y = ui.cursor().top() + 0.5;
            ui.painter().line_segment(
                [
                    Pos2::new(full_rect.left(), sep_y),
                    Pos2::new(full_rect.right(), sep_y),
                ],
                Stroke::new(1.0, p.border),
            );
            Frame::NONE
                .inner_margin(Margin {
                    left: 2,
                    right: 2,
                    top: 4,
                    bottom: 3,
                })
                .show(ui, |ui| {
                    ui.set_width(inner_w);
                    add_bottom(ui);
                });

            // Right edge 1px border
            let rx = full_rect.right() - 0.5;
            ui.painter().line_segment(
                [
                    Pos2::new(rx, full_rect.top()),
                    Pos2::new(rx, full_rect.bottom()),
                ],
                Stroke::new(1.0, p.border),
            );
        });

    toggled
}

/// Draw a crisp `1px` horizontal divider across the tool rail between tool groups.
pub fn tool_rail_group_divider(ui: &mut Ui) {
    let p = sharp_palette(ui.ctx());
    let w = ui.available_width().max(1.0);
    let (rect, _) = ui.allocate_exact_size(Vec2::new(w, 5.0), Sense::hover());
    if ui.is_rect_visible(rect) {
        let y = rect.center().y.round() + 0.5;
        ui.painter().line_segment(
            [Pos2::new(rect.left(), y), Pos2::new(rect.right(), y)],
            Stroke::new(1.0, p.border),
        );
    }
}

/// Render the seamless right Dock Sidebar with a sharp 1px interactive resize splitter.
/// Returns `Some(new_width)` when the user drags the left edge splitter.
pub fn dock_sidebar_right(
    ui: &mut Ui,
    width: f32,
    min_width: f32,
    max_width: f32,
    add_contents: impl FnOnce(&mut Ui),
) -> Option<f32> {
    let p = sharp_palette(ui.ctx());
    let mut resized_width = None;

    Panel::right("painter_right_sidebar")
        .resizable(false)
        .exact_size(width.clamp(min_width, max_width))
        .show_separator_line(false)
        .frame(Frame::NONE.fill(p.bg_surface).inner_margin(Margin::ZERO))
        .show(ui, |ui| {
            let full_rect = ui.max_rect();
            let splitter_rect = Rect::from_min_max(
                Pos2::new(full_rect.left() - 2.0, full_rect.top()),
                Pos2::new(full_rect.left() + 3.0, full_rect.bottom()),
            );
            let split_resp = ui.interact(
                splitter_rect,
                ui.scope_id().with("right_sidebar_splitter"),
                Sense::drag(),
            );
            if split_resp.hovered() || split_resp.dragged() {
                ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
            }
            if split_resp.dragged() {
                let next_w = (width - split_resp.drag_delta().x).clamp(min_width, max_width);
                resized_width = Some(next_w);
            }

            let divider_color = if split_resp.hovered() || split_resp.dragged() {
                p.accent
            } else {
                p.border
            };
            ui.painter().line_segment(
                [
                    Pos2::new(full_rect.left() + 0.5, full_rect.top()),
                    Pos2::new(full_rect.left() + 0.5, full_rect.bottom()),
                ],
                Stroke::new(1.0, divider_color),
            );

            let inner_rect = Rect::from_min_max(
                Pos2::new(full_rect.left() + 1.0, full_rect.top()),
                full_rect.right_bottom(),
            );
            ui.scope_builder(egui::UiBuilder::new().max_rect(inner_rect), |ui| {
                egui::ScrollArea::vertical()
                    .id_salt("right_sidebar_scroll")
                    .scroll_bar_visibility(
                        egui::scroll_area::ScrollBarVisibility::VisibleWhenNeeded,
                    )
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.spacing_mut().item_spacing = Vec2::ZERO;
                        add_contents(ui);
                    });
            });
        });

    resized_width
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run_tool_rail_frame(
        ctx: &egui::Context,
        viewport_h: f32,
        two_cols: bool,
        bottom_reserved: f32,
        tool_count: usize,
    ) -> (Rect, Rect, bool) {
        let mut tools_rect = Rect::NOTHING;
        let mut bottom_rect = Rect::NOTHING;
        let mut toggled = false;

        let raw = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(
                Pos2::ZERO,
                Vec2::new(800.0, viewport_h),
            )),
            ..Default::default()
        };
        let mut out = ctx.run_ui(raw, |ui| {
            toggled = dock_tool_rail_left_with_toggle(
                ui,
                two_cols,
                "Toggle",
                bottom_reserved,
                |ui| {
                    tools_rect = ui.max_rect();
                    for _ in 0..tool_count {
                        ui.allocate_exact_size(Vec2::splat(30.0), Sense::click());
                    }
                    tool_rail_group_divider(ui);
                },
                |ui| {
                    let (r, _) = ui.allocate_exact_size(
                        Vec2::new(ui.available_width(), (bottom_reserved - 8.0).max(10.0)),
                        Sense::hover(),
                    );
                    bottom_rect = r;
                },
            );
            egui::CentralPanel::default().show(ui, |_ui| {});
        });
        out.textures_delta.clear();

        (tools_rect, bottom_rect, toggled)
    }

    #[test]
    fn tool_rail_scroll_and_bottom_do_not_collide_on_short_window() {
        let ctx = egui::Context::default();
        // Run two frames so egui settles panel sizes cleanly
        let _ = run_tool_rail_frame(&ctx, 220.0, false, 80.0, 20);
        let (tools_rect, bottom_rect, _) = run_tool_rail_frame(&ctx, 220.0, false, 80.0, 20);
        // Tools start below the 18px toggle strip, bottom is pinned below scroll area
        assert!(tools_rect.top() >= 18.0);
        assert!(bottom_rect.top() >= 130.0);
        assert!(bottom_rect.bottom() <= 220.0 + 0.5);
    }

    #[test]
    fn tool_rail_toggle_click_returns_true() {
        let ctx = egui::Context::default();
        let _ = run_tool_rail_frame(&ctx, 600.0, false, 80.0, 5);
        let mut toggled = false;
        let raw = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(800.0, 600.0))),
            events: vec![
                egui::Event::PointerMoved(Pos2::new(16.0, 9.0)),
                egui::Event::PointerButton {
                    pos: Pos2::new(16.0, 9.0),
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: egui::Modifiers::NONE,
                },
                egui::Event::PointerButton {
                    pos: Pos2::new(16.0, 9.0),
                    button: egui::PointerButton::Primary,
                    pressed: false,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
            ..Default::default()
        };
        let mut out = ctx.run_ui(raw, |ui| {
            toggled =
                dock_tool_rail_left_with_toggle(ui, false, "Toggle", 80.0, |_ui| {}, |_ui| {});
            egui::CentralPanel::default().show(ui, |_ui| {});
        });
        out.textures_delta.clear();
        assert!(toggled);
    }
}
