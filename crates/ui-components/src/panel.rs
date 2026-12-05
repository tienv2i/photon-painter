//! Sharp seamless dock panel component matching Patchy's `PanelColumn` sections:
//! - Click collapsed header expands; double-click expanded header collapses
//! - Multi-tab header bar with SVG icons + optional trailing gear/action button
//! - Flex-fill panel variant & reusable Spring layout spacers
//! - Seamless 1px divider collapse

use egui::{CornerRadius, Pos2, Rect, Sense, Stroke, Ui, UiBuilder, Vec2};

use crate::icons::{PainterIcon, paint_svg_icon};
use crate::theme::sharp_palette;

pub struct PanelTabSpec<'a> {
    pub id: &'a str,
    pub label: &'a str,
    pub icon: PainterIcon,
}

/// Flexible vertical spring spacer that expands to consume all remaining vertical space
/// in its parent `Ui` (respecting `min_height`).
pub fn vertical_spring(ui: &mut Ui, min_height: f32) {
    vertical_spring_reserved(ui, 0.0, min_height);
}

/// Flexible vertical spring spacer that consumes remaining vertical space in its parent `Ui`
/// while leaving `reserve_below` points for trailing controls (e.g. a bottom toolbar).
pub fn vertical_spring_reserved(ui: &mut Ui, reserve_below: f32, min_height: f32) {
    let extra = (ui.available_height() - reserve_below).max(min_height);
    if extra > 0.0 {
        ui.allocate_space(Vec2::new(0.0, extra));
    }
}

/// Flexible horizontal spring spacer that consumes remaining horizontal space in its parent `Ui`
/// while leaving `reserve_right` points for trailing controls.
pub fn horizontal_spring(ui: &mut Ui, reserve_right: f32, min_width: f32) {
    let extra = (ui.available_width() - reserve_right).max(min_width);
    if extra > 0.0 {
        ui.allocate_space(Vec2::new(extra, 0.0));
    }
}

/// Render a sharp seamless dock panel header bar and return its allocated height.
fn render_dock_header(
    ui: &mut Ui,
    id_salt: &str,
    tabs: &[PanelTabSpec<'_>],
    active_tab: &mut usize,
    collapsed: &mut bool,
    show_title_row: bool,
    add_header_right: impl FnOnce(&mut Ui),
) -> f32 {
    let p = sharp_palette(ui.ctx());
    let should_show_header = show_title_row || tabs.len() > 1 || *collapsed;
    if !should_show_header {
        return 0.0;
    }

    let header_h = 25.0;
    let (header_rect, _) =
        ui.allocate_exact_size(Vec2::new(ui.available_width(), header_h), Sense::hover());
    ui.painter()
        .rect_filled(header_rect, CornerRadius::ZERO, p.bg_elevated);

    // Collapse chevron button on the left
    let chev_rect = Rect::from_min_size(header_rect.min, Vec2::new(22.0, header_h));
    let chev_resp = ui.interact(
        chev_rect,
        ui.scope_id().with((id_salt, "collapse")),
        Sense::click(),
    );
    if chev_resp.clicked() {
        *collapsed = !*collapsed;
    }
    if chev_resp.hovered() {
        ui.painter()
            .rect_filled(chev_rect, CornerRadius::ZERO, p.bg_hover);
    }
    paint_svg_icon(
        ui.painter(),
        Rect::from_center_size(chev_rect.center(), Vec2::splat(12.0)),
        if *collapsed {
            PainterIcon::ChevronRight
        } else {
            PainterIcon::ChevronDown
        },
        p.text_secondary,
    );

    // Tabs along the header
    let mut cursor_x = chev_rect.right();
    let font_id = egui::TextStyle::Small.resolve(ui.style());
    for (idx, tab) in tabs.iter().enumerate() {
        let is_active = *active_tab == idx;
        let galley = ui.painter().layout_no_wrap(
            tab.label.to_owned(),
            font_id.clone(),
            if is_active && !*collapsed {
                p.text_primary
            } else {
                p.text_muted
            },
        );
        let tab_w = 13.0 + 4.0 + galley.size().x + 12.0;
        let tab_rect = Rect::from_min_size(
            Pos2::new(cursor_x, header_rect.top()),
            Vec2::new(tab_w, header_h),
        );
        let resp = ui.interact(
            tab_rect,
            ui.scope_id().with((id_salt, "tab", tab.id)),
            Sense::click(),
        );
        if resp.double_clicked() && is_active && !*collapsed {
            *collapsed = true;
        } else if resp.clicked() {
            *active_tab = idx;
            *collapsed = false;
        }
        let bg = if is_active && !*collapsed {
            p.bg_surface
        } else if resp.hovered() {
            p.bg_hover
        } else {
            egui::Color32::TRANSPARENT
        };
        ui.painter().rect_filled(tab_rect, CornerRadius::ZERO, bg);
        if is_active && !*collapsed {
            ui.painter().rect_filled(
                Rect::from_min_max(
                    tab_rect.left_top(),
                    Pos2::new(tab_rect.right(), tab_rect.top() + 2.0),
                ),
                CornerRadius::ZERO,
                p.accent,
            );
        }
        let ic_rect = Rect::from_center_size(
            Pos2::new(tab_rect.left() + 11.0, tab_rect.center().y),
            Vec2::splat(12.0),
        );
        paint_svg_icon(
            ui.painter(),
            ic_rect,
            tab.icon,
            if is_active && !*collapsed {
                p.text_primary
            } else {
                p.text_muted
            },
        );
        ui.painter().galley(
            Pos2::new(
                ic_rect.right() + 4.0,
                tab_rect.center().y - galley.size().y * 0.5,
            ),
            galley,
            if is_active && !*collapsed {
                p.text_primary
            } else {
                p.text_muted
            },
        );
        cursor_x = tab_rect.right();
    }

    // Trailing blank header strip: single-click expands collapsed, double-click collapses expanded
    let right_action_w = 24.0;
    let blank_right = (header_rect.right() - right_action_w).max(cursor_x);
    if blank_right > cursor_x + 4.0 {
        let blank_rect = Rect::from_min_max(
            Pos2::new(cursor_x, header_rect.top()),
            Pos2::new(blank_right, header_rect.bottom()),
        );
        let blank_resp = ui.interact(
            blank_rect,
            ui.scope_id().with((id_salt, "blank_hdr")),
            Sense::click(),
        );
        if *collapsed && blank_resp.clicked() {
            *collapsed = false;
        } else if !*collapsed && blank_resp.double_clicked() {
            *collapsed = true;
        }
    }

    // Right-end header widget slot (e.g. Color settings gear).
    // Uses `new_child` so parent layout cursor remains strictly at `header_rect.bottom()`.
    let action_rect = Rect::from_min_max(
        Pos2::new(header_rect.right() - right_action_w, header_rect.top()),
        header_rect.right_bottom(),
    );
    let mut action_ui = ui.new_child(
        UiBuilder::new()
            .max_rect(action_rect)
            .layout(egui::Layout::right_to_left(egui::Align::Center)),
    );
    add_header_right(&mut action_ui);

    ui.painter().line_segment(
        [header_rect.left_bottom(), header_rect.right_bottom()],
        Stroke::new(1.0, p.border),
    );
    header_h
}

/// Render a sharp seamless dock panel with optional trailing header action (e.g. Color settings gear).
/// Returns the total rendered height of the panel.
#[allow(clippy::too_many_arguments)]
pub fn dock_panel_with_header_action(
    ui: &mut Ui,
    id_salt: &str,
    tabs: &[PanelTabSpec<'_>],
    active_tab: &mut usize,
    collapsed: &mut bool,
    show_title_row: bool,
    add_header_right: impl FnOnce(&mut Ui),
    add_body: impl FnOnce(&mut Ui, usize),
) -> f32 {
    let p = sharp_palette(ui.ctx());
    let start_y = ui.cursor().top();
    render_dock_header(
        ui,
        id_salt,
        tabs,
        active_tab,
        collapsed,
        show_title_row,
        add_header_right,
    );

    if !*collapsed {
        let body_w = (ui.available_width() - 16.0).max(40.0);
        egui::Frame::NONE
            .fill(p.bg_surface)
            .inner_margin(egui::Margin::symmetric(8, 6))
            .show(ui, |ui| {
                ui.set_width(body_w);
                ui.set_max_width(body_w);
                add_body(ui, *active_tab);
            });
        let sep_y = ui.cursor().top();
        let x0 = ui.max_rect().left();
        let x1 = ui.max_rect().right();
        ui.painter().line_segment(
            [Pos2::new(x0, sep_y), Pos2::new(x1, sep_y)],
            Stroke::new(1.0, p.border),
        );
    }
    (ui.cursor().top() - start_y).max(0.0)
}

/// Render a sharp seamless dock panel that expands vertically to occupy all remaining parent height
/// (minus `reserve_below` for panels stacked beneath it), ideal for a primary fill section like Layers.
/// Returns the total rendered height of the panel.
#[allow(clippy::too_many_arguments)]
pub fn dock_panel_flex(
    ui: &mut Ui,
    id_salt: &str,
    tabs: &[PanelTabSpec<'_>],
    active_tab: &mut usize,
    collapsed: &mut bool,
    show_title_row: bool,
    reserve_below: f32,
    min_body_height: f32,
    add_body: impl FnOnce(&mut Ui, usize),
) -> f32 {
    let p = sharp_palette(ui.ctx());
    let start_y = ui.cursor().top();
    render_dock_header(
        ui,
        id_salt,
        tabs,
        active_tab,
        collapsed,
        show_title_row,
        |_| {},
    );

    if !*collapsed {
        let body_w = (ui.available_width() - 16.0).max(40.0);
        let target_outer_h = (ui.available_height() - reserve_below).max(min_body_height + 12.0);
        let target_inner_h = (target_outer_h - 12.0).max(min_body_height);
        egui::Frame::NONE
            .fill(p.bg_surface)
            .inner_margin(egui::Margin::symmetric(8, 6))
            .show(ui, |ui| {
                ui.set_width(body_w);
                ui.set_max_width(body_w);
                ui.set_min_height(target_inner_h);
                ui.set_max_height(target_inner_h);
                add_body(ui, *active_tab);
            });
        let sep_y = ui.cursor().top();
        let x0 = ui.max_rect().left();
        let x1 = ui.max_rect().right();
        ui.painter().line_segment(
            [Pos2::new(x0, sep_y), Pos2::new(x1, sep_y)],
            Stroke::new(1.0, p.border),
        );
    }
    (ui.cursor().top() - start_y).max(0.0)
}

/// Convenience wrapper for `dock_panel_with_header_action` with no trailing header button.
/// Returns the total rendered height of the panel.
pub fn dock_panel(
    ui: &mut Ui,
    id_salt: &str,
    tabs: &[PanelTabSpec<'_>],
    active_tab: &mut usize,
    collapsed: &mut bool,
    show_title_row: bool,
    add_body: impl FnOnce(&mut Ui, usize),
) -> f32 {
    dock_panel_with_header_action(
        ui,
        id_salt,
        tabs,
        active_tab,
        collapsed,
        show_title_row,
        |_| {},
        add_body,
    )
}
