//! High-level studio chrome components: Menubar, Options Toolbar, Document Tab Bar,
//! Status Bar, Scrubber Input, Color Cube, FG/BG Swatch Pair, and Layer Row.

use egui::{
    Color32, ColorImage, Context, CornerRadius, Frame, Id, Margin, Panel, Pos2, Rect, Sense,
    Stroke, StrokeKind, TextureHandle, TextureId, TextureOptions, Ui, Vec2,
};

use crate::button::sharp_icon_button;
use crate::dialog::sharp_checkbox;
use crate::icons::{PainterIcon, paint_svg_icon};
use crate::theme::sharp_palette;

/// Apply flat Seamless IDE menu styling (zero idle fill, zero idle border, proper padding).
fn apply_seamless_menu_style(ui: &mut Ui) {
    let p = sharp_palette(ui.ctx());
    let style = ui.style_mut();
    style.visuals.button_frame = true;
    style.visuals.widgets.inactive.bg_fill = Color32::TRANSPARENT;
    style.visuals.widgets.inactive.weak_bg_fill = Color32::TRANSPARENT;
    style.visuals.widgets.inactive.bg_stroke = Stroke::NONE;
    style.visuals.widgets.hovered.bg_fill = p.bg_hover;
    style.visuals.widgets.hovered.weak_bg_fill = p.bg_hover;
    style.visuals.widgets.hovered.bg_stroke = Stroke::NONE;
    style.visuals.widgets.active.bg_fill = p.bg_selected;
    style.visuals.widgets.active.weak_bg_fill = p.bg_selected;
    style.visuals.widgets.active.bg_stroke = Stroke::NONE;
    style.visuals.widgets.open.bg_fill = p.bg_selected;
    style.visuals.widgets.open.weak_bg_fill = p.bg_selected;
    style.visuals.widgets.open.bg_stroke = Stroke::NONE;
}

/// Top Seamless IDE menubar strip with `1px` edge-to-edge bottom border.
pub fn menubar_strip(ui: &mut Ui, add_contents: impl FnOnce(&mut Ui)) {
    let p = sharp_palette(ui.ctx());
    Panel::top("painter_menubar")
        .exact_size(28.0)
        .show_separator_line(false)
        .frame(Frame::NONE.fill(p.bg_surface).inner_margin(Margin::ZERO))
        .show(ui, |ui| {
            apply_seamless_menu_style(ui);
            ui.spacing_mut().item_spacing = Vec2::ZERO;
            ui.spacing_mut().button_padding = Vec2::new(10.0, 5.0);
            ui.horizontal_centered(|ui| {
                add_contents(ui);
            });
            let r = ui.max_rect();
            ui.painter().line_segment(
                [
                    Pos2::new(r.left(), r.bottom() - 0.5),
                    Pos2::new(r.right(), r.bottom() - 0.5),
                ],
                Stroke::new(1.0, p.border),
            );
        });
}

const MENU_POPUP_WIDTH: f32 = 224.0;

/// Seamless IDE dropdown menu container with compact width, `4px` vertical padding, and flat rows.
pub fn sharp_menu(ui: &mut Ui, label: &str, add_items: impl FnOnce(&mut Ui)) {
    ui.menu_button(label, |ui| {
        apply_seamless_menu_style(ui);
        ui.set_width(MENU_POPUP_WIDTH);
        ui.set_max_width(MENU_POPUP_WIDTH);
        ui.spacing_mut().item_spacing = Vec2::ZERO;
        ui.spacing_mut().button_padding = Vec2::new(10.0, 5.0);
        ui.add_space(4.0);
        add_items(ui);
        ui.add_space(4.0);
    });
}

/// Full-width flat Seamless IDE menu row with optional right-aligned muted shortcut text.
pub fn sharp_menu_item(ui: &mut Ui, label: &str, shortcut: Option<&str>) -> bool {
    sharp_menu_item_response(ui, label, shortcut).clicked()
}

pub fn sharp_menu_item_response(
    ui: &mut Ui,
    label: &str,
    shortcut: Option<&str>,
) -> egui::Response {
    let p = sharp_palette(ui.ctx());
    let w = MENU_POPUP_WIDTH;
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, 26.0), Sense::click());
    if ui.is_rect_visible(rect) {
        if resp.hovered() {
            ui.painter()
                .rect_filled(rect, CornerRadius::ZERO, p.bg_hover);
        }
        let font = egui::TextStyle::Body.resolve(ui.style());
        let label_galley = ui
            .painter()
            .layout_no_wrap(label.to_owned(), font, p.text_primary);
        ui.painter()
            .with_clip_rect(rect.shrink2(Vec2::new(12.0, 0.0)))
            .galley(
                Pos2::new(
                    rect.left() + 12.0,
                    rect.center().y - label_galley.size().y * 0.5,
                ),
                label_galley,
                p.text_primary,
            );
        if let Some(sc) = shortcut {
            let sc_galley = ui.painter().layout_no_wrap(
                sc.to_owned(),
                egui::TextStyle::Small.resolve(ui.style()),
                p.text_muted,
            );
            ui.painter().galley(
                Pos2::new(
                    rect.right() - 12.0 - sc_galley.size().x,
                    rect.center().y - sc_galley.size().y * 0.5,
                ),
                sc_galley,
                p.text_muted,
            );
        }
    }
    resp
}

/// Full-width flat Seamless IDE selectable/toggle menu row with trailing SVG `Check` icon when active.
pub fn sharp_menu_selectable_item(ui: &mut Ui, label: &str, selected: bool) -> bool {
    sharp_menu_selectable_item_shortcut(ui, label, selected, None)
}

/// Full-width flat Seamless IDE selectable/toggle menu row with optional shortcut & trailing `Check`.
pub fn sharp_menu_selectable_item_shortcut(
    ui: &mut Ui,
    label: &str,
    selected: bool,
    shortcut: Option<&str>,
) -> bool {
    let p = sharp_palette(ui.ctx());
    let w = MENU_POPUP_WIDTH;
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, 26.0), Sense::click());
    if ui.is_rect_visible(rect) {
        if resp.hovered() {
            ui.painter()
                .rect_filled(rect, CornerRadius::ZERO, p.bg_hover);
        }
        let font = egui::TextStyle::Body.resolve(ui.style());
        let label_galley = ui
            .painter()
            .layout_no_wrap(label.to_owned(), font, p.text_primary);
        ui.painter().galley(
            Pos2::new(
                rect.left() + 12.0,
                rect.center().y - label_galley.size().y * 0.5,
            ),
            label_galley,
            p.text_primary,
        );
        let right_margin = if selected { 28.0 } else { 12.0 };
        if let Some(sc) = shortcut {
            let sc_galley = ui.painter().layout_no_wrap(
                sc.to_owned(),
                egui::TextStyle::Small.resolve(ui.style()),
                p.text_muted,
            );
            ui.painter().galley(
                Pos2::new(
                    rect.right() - right_margin - sc_galley.size().x,
                    rect.center().y - sc_galley.size().y * 0.5,
                ),
                sc_galley,
                p.text_muted,
            );
        }
        if selected {
            let ic_rect = Rect::from_center_size(
                Pos2::new(rect.right() - 14.0, rect.center().y),
                Vec2::splat(13.0),
            );
            paint_svg_icon(ui.painter(), ic_rect, PainterIcon::Check, p.accent_hover);
        }
    }
    resp.clicked()
}

/// Crisp `1px` menu separator with subtle vertical padding.
pub fn sharp_menu_separator(ui: &mut Ui) {
    let p = sharp_palette(ui.ctx());
    let (rect, _) = ui.allocate_exact_size(Vec2::new(MENU_POPUP_WIDTH, 9.0), Sense::hover());
    ui.painter().line_segment(
        [
            Pos2::new(rect.left() + 8.0, rect.center().y),
            Pos2::new(rect.right() - 8.0, rect.center().y),
        ],
        Stroke::new(1.0, p.border),
    );
}

/// Sharp (`CornerRadius::ZERO`) dropdown selector with full-width trigger & SVG chevron.
pub fn sharp_dropdown<T: Copy + PartialEq>(
    ui: &mut Ui,
    id_salt: impl std::hash::Hash + std::fmt::Debug,
    current: &mut T,
    options: &[(T, &str)],
    width: f32,
) -> bool {
    sharp_dropdown_tipped(ui, id_salt, current, options, width, "")
}

/// Sharp dropdown with an optional hover tooltip on the combo button.
pub fn sharp_dropdown_tipped<T: Copy + PartialEq>(
    ui: &mut Ui,
    id_salt: impl std::hash::Hash + std::fmt::Debug,
    current: &mut T,
    options: &[(T, &str)],
    width: f32,
    tooltip: &str,
) -> bool {
    let mut changed = false;
    let selected_label = options
        .iter()
        .find(|(v, _)| *v == *current)
        .map(|(_, l)| *l)
        .unwrap_or("");
    let resp = egui::ComboBox::from_id_salt(id_salt)
        .width(width)
        .selected_text(selected_label)
        .show_ui(ui, |ui| {
            apply_seamless_menu_style(ui);
            ui.set_width(width);
            ui.spacing_mut().item_spacing = Vec2::ZERO;
            ui.add_space(2.0);
            for &(val, lbl) in options {
                let is_sel = *current == val;
                let (rect, resp) = ui.allocate_exact_size(Vec2::new(width, 24.0), Sense::click());
                let p = sharp_palette(ui.ctx());
                if resp.hovered() {
                    ui.painter()
                        .rect_filled(rect, CornerRadius::ZERO, p.bg_hover);
                } else if is_sel {
                    ui.painter()
                        .rect_filled(rect, CornerRadius::ZERO, p.bg_selected);
                }
                let galley = ui.painter().layout_no_wrap(
                    lbl.to_owned(),
                    egui::TextStyle::Body.resolve(ui.style()),
                    p.text_primary,
                );
                ui.painter().galley(
                    Pos2::new(rect.left() + 8.0, rect.center().y - galley.size().y * 0.5),
                    galley,
                    p.text_primary,
                );
                if is_sel {
                    let ic_rect = Rect::from_center_size(
                        Pos2::new(rect.right() - 14.0, rect.center().y),
                        Vec2::splat(12.0),
                    );
                    paint_svg_icon(ui.painter(), ic_rect, PainterIcon::Check, p.accent_hover);
                }
                if resp.clicked() {
                    if *current != val {
                        *current = val;
                        changed = true;
                    }
                    ui.close();
                }
            }
            ui.add_space(2.0);
        })
        .response;
    if !tooltip.is_empty() {
        resp.on_hover_text(tooltip);
    }
    changed
}

/// Contextual options toolbar strip directly beneath the menubar (unified `bg_surface`).
pub fn toolbar_strip(ui: &mut Ui, add_contents: impl FnOnce(&mut Ui)) {
    let p = sharp_palette(ui.ctx());
    Panel::top("painter_toolbar")
        .exact_size(32.0)
        .show_separator_line(false)
        .frame(
            Frame::NONE
                .fill(p.bg_surface)
                .inner_margin(Margin::symmetric(8, 0)),
        )
        .show(ui, |ui| {
            // Tool option bars can be wider than the minimum window. Keep every control reachable
            // with a thin horizontal scrollbar instead of clipping the trailing options.
            let mut scroll_style = ui.spacing().scroll;
            scroll_style.floating = false;
            scroll_style.foreground_color = false;
            scroll_style.bar_width = 4.0;
            scroll_style.bar_inner_margin = 0.0;
            scroll_style.bar_outer_margin = 0.0;
            scroll_style.content_margin = Margin::ZERO;
            ui.spacing_mut().scroll = scroll_style;
            // A horizontal-only strip: let a plain wheel scroll it instead of requiring Shift.
            ui.style_mut().always_scroll_the_only_direction = true;
            egui::ScrollArea::horizontal()
                .id_salt("painter_toolbar_scroll")
                .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::VisibleWhenNeeded)
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    ui.horizontal_centered(|ui| {
                        add_contents(ui);
                    });
                });
            let r = ui.max_rect();
            ui.painter().line_segment(
                [
                    Pos2::new(r.left() - 8.0, r.bottom() - 0.5),
                    Pos2::new(r.right() + 8.0, r.bottom() - 0.5),
                ],
                Stroke::new(1.0, p.border),
            );
        });
}

/// Bottom status bar strip with `1px` edge-to-edge top border (unified `bg_surface`).
pub fn status_bar_strip(ui: &mut Ui, add_contents: impl FnOnce(&mut Ui)) {
    let p = sharp_palette(ui.ctx());
    Panel::bottom("painter_statusbar")
        .exact_size(24.0)
        .show_separator_line(false)
        .frame(
            Frame::NONE
                .fill(p.bg_surface)
                .inner_margin(Margin::symmetric(8, 0)),
        )
        .show(ui, |ui| {
            let r = ui.max_rect();
            ui.painter().line_segment(
                [
                    Pos2::new(r.left() - 8.0, r.top() + 0.5),
                    Pos2::new(r.right() + 8.0, r.top() + 0.5),
                ],
                Stroke::new(1.0, p.border),
            );
            ui.horizontal_centered(|ui| {
                add_contents(ui);
            });
        });
}

/// Vertical `1px` toolbar divider.
pub fn toolbar_divider(ui: &mut Ui) {
    let p = sharp_palette(ui.ctx());
    let (rect, _) = ui.allocate_exact_size(Vec2::new(7.0, 18.0), Sense::hover());
    ui.painter().line_segment(
        [
            Pos2::new(rect.center().x, rect.top()),
            Pos2::new(rect.center().x, rect.bottom()),
        ],
        Stroke::new(1.0, p.border_strong),
    );
}

#[derive(Debug, Clone)]
pub struct DocTabItem<'a> {
    pub id: u64,
    pub title: &'a str,
    pub zoom_pct: u32,
    pub dirty: bool,
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct TabBarOutcome {
    pub select_home: bool,
    pub select_doc: Option<u64>,
    pub close_doc: Option<u64>,
    pub new_doc: bool,
    pub context_menu_doc: Option<(u64, Pos2)>,
}

/// Sharp document tab bar above the central canvas (Home tab + Document tabs + `+` button).
pub fn document_tab_bar(
    ui: &mut Ui,
    home_label: &str,
    tabs: &[DocTabItem<'_>],
    active_doc_id: Option<u64>,
    new_doc_tooltip: &str,
    close_tooltip: &str,
) -> TabBarOutcome {
    let p = sharp_palette(ui.ctx());
    let mut out = TabBarOutcome::default();
    let bar_h = 28.0;
    let (bar_rect, _) =
        ui.allocate_exact_size(Vec2::new(ui.available_width(), bar_h), Sense::hover());
    ui.painter()
        .rect_filled(bar_rect, CornerRadius::ZERO, p.bg_app);

    let mut x = bar_rect.left();
    let font_id = egui::TextStyle::Small.resolve(ui.style());

    // Home Tab
    let home_active = active_doc_id.is_none();
    let home_w = 34.0;
    let home_rect = Rect::from_min_size(Pos2::new(x, bar_rect.top()), Vec2::new(home_w, bar_h));
    let home_resp = ui
        .interact(home_rect, ui.scope_id().with("tab_home"), Sense::click())
        .on_hover_text(home_label);
    if home_resp.clicked() {
        out.select_home = true;
    }
    let home_bg = if home_active {
        p.bg_surface
    } else if home_resp.hovered() {
        p.bg_hover
    } else {
        p.bg_app
    };
    ui.painter()
        .rect_filled(home_rect, CornerRadius::ZERO, home_bg);
    if home_active {
        ui.painter().rect_filled(
            Rect::from_min_max(
                home_rect.left_top(),
                Pos2::new(home_rect.right(), home_rect.top() + 2.0),
            ),
            CornerRadius::ZERO,
            p.accent,
        );
    }
    paint_svg_icon(
        ui.painter(),
        Rect::from_center_size(home_rect.center(), Vec2::splat(14.0)),
        PainterIcon::Home,
        if home_active {
            p.text_primary
        } else {
            p.text_muted
        },
    );
    ui.painter().line_segment(
        [home_rect.right_top(), home_rect.right_bottom()],
        Stroke::new(1.0, p.border),
    );
    x = home_rect.right();

    // Document Tabs (strictly budgeted to `bar_rect` width, ellipsized & clipped so long names never overflow)
    let plus_w = 28.0;
    let tabs_right_limit = (bar_rect.right() - plus_w).max(x);
    let avail_tabs_w = (tabs_right_limit - x).max(0.0);
    let max_tab_w = if tabs.is_empty() {
        220.0
    } else {
        (avail_tabs_w / tabs.len() as f32).clamp(64.0, 220.0)
    };
    let min_tab_w = 110.0_f32.min(max_tab_w);

    for tab in tabs {
        let remaining = tabs_right_limit - x;
        if remaining < 32.0 {
            break;
        }
        let is_active = active_doc_id == Some(tab.id);
        let text_color = if is_active {
            p.text_primary
        } else {
            p.text_secondary
        };
        let suffix = if tab.dirty { " *" } else { "" };
        let full_label = format!("{}{} ({}%)", tab.title, suffix, tab.zoom_pct);
        let natural_w = ui
            .painter()
            .layout_no_wrap(full_label.clone(), font_id.clone(), text_color)
            .size()
            .x;
        let tab_w = (natural_w + 36.0)
            .clamp(min_tab_w, max_tab_w)
            .min(remaining);
        let tab_rect = Rect::from_min_size(Pos2::new(x, bar_rect.top()), Vec2::new(tab_w, bar_h));
        let close_rect = Rect::from_center_size(
            Pos2::new(tab_rect.right() - 13.0, tab_rect.center().y),
            Vec2::splat(16.0),
        );
        let close_resp = ui
            .interact(
                close_rect,
                ui.scope_id().with(("tab_close", tab.id)),
                Sense::click(),
            )
            .on_hover_text(close_tooltip);
        let tab_click_rect = Rect::from_min_max(
            tab_rect.left_top(),
            Pos2::new(
                (close_rect.left() - 2.0).max(tab_rect.left()),
                tab_rect.bottom(),
            ),
        );
        let tab_resp = ui
            .interact(
                tab_click_rect,
                ui.scope_id().with(("tab_sel", tab.id)),
                Sense::click(),
            )
            .on_hover_text(&full_label);

        if close_resp.clicked() {
            out.close_doc = Some(tab.id);
        } else if tab_resp.clicked() {
            out.select_doc = Some(tab.id);
        }

        // Middle-click closes the tab directly.
        if tab_resp.middle_clicked() {
            out.close_doc = Some(tab.id);
        }

        // Right-click on tab or its close button opens the context menu.
        if tab_resp.secondary_clicked() || close_resp.secondary_clicked() {
            let pos = ui
                .input(|i| i.pointer.interact_pos())
                .unwrap_or(tab_rect.left_bottom());
            out.context_menu_doc = Some((tab.id, pos));
        }

        let bg = if is_active {
            p.bg_surface
        } else if tab_resp.hovered() || close_resp.hovered() {
            p.bg_hover
        } else {
            p.bg_app
        };
        ui.painter().rect_filled(tab_rect, CornerRadius::ZERO, bg);
        if is_active {
            ui.painter().rect_filled(
                Rect::from_min_max(
                    tab_rect.left_top(),
                    Pos2::new(tab_rect.right(), tab_rect.top() + 2.0),
                ),
                CornerRadius::ZERO,
                p.accent,
            );
        }

        let text_left = tab_rect.left() + 8.0;
        let text_right = (close_rect.left() - 4.0).max(text_left);
        let text_max_w = (text_right - text_left).max(0.0);
        let mut job = egui::text::LayoutJob::single_section(
            full_label,
            egui::TextFormat::simple(font_id.clone(), text_color),
        );
        job.wrap = egui::text::TextWrapping {
            max_width: text_max_w,
            max_rows: 1,
            break_anywhere: true,
            overflow_character: Some('…'),
        };
        let galley = ui.painter().layout_job(job);
        let text_clip = Rect::from_min_max(
            Pos2::new(text_left, tab_rect.top()),
            Pos2::new(text_right, tab_rect.bottom()),
        );
        ui.painter().with_clip_rect(text_clip).galley(
            Pos2::new(text_left, tab_rect.center().y - galley.size().y * 0.5),
            galley,
            text_color,
        );
        if close_resp.hovered() {
            ui.painter()
                .rect_filled(close_rect, CornerRadius::ZERO, p.bg_pressed);
        }
        paint_svg_icon(
            ui.painter(),
            close_rect.shrink(3.0),
            PainterIcon::Close,
            if close_resp.hovered() {
                p.text_primary
            } else {
                p.text_muted
            },
        );
        ui.painter().line_segment(
            [tab_rect.right_top(), tab_rect.right_bottom()],
            Stroke::new(1.0, p.border),
        );
        x = tab_rect.right();
    }

    // Add Document (+) button
    let plus_rect = Rect::from_min_size(
        Pos2::new(x.min(bar_rect.right() - plus_w), bar_rect.top()),
        Vec2::new(plus_w, bar_h),
    );
    let plus_resp = ui
        .interact(plus_rect, ui.scope_id().with("tab_add"), Sense::click())
        .on_hover_text(new_doc_tooltip);
    if plus_resp.clicked() {
        out.new_doc = true;
    }
    if plus_resp.hovered() {
        ui.painter()
            .rect_filled(plus_rect, CornerRadius::ZERO, p.bg_hover);
    }
    paint_svg_icon(
        ui.painter(),
        Rect::from_center_size(plus_rect.center(), Vec2::splat(13.0)),
        PainterIcon::Plus,
        p.text_secondary,
    );

    ui.painter().line_segment(
        [bar_rect.left_bottom(), bar_rect.right_bottom()],
        Stroke::new(1.0, p.border),
    );
    out
}

/// Compact sharp numeric scrubber (`Label: 80%`) draggable horizontally like Patchy.
/// - **Drag horizontally**: scrub value smoothly within `range`.
/// - **Click (or double-click)**: enter direct numeric text input (`Enter` / click outside commits, `Esc` cancels).
pub fn sharp_scrubber(
    ui: &mut Ui,
    label: &str,
    value: &mut f32,
    range: std::ops::RangeInclusive<f32>,
    suffix: &str,
    width: f32,
) -> bool {
    let p = sharp_palette(ui.ctx());
    let mut changed = false;
    let min = *range.start();
    let max = *range.end();
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(width, 22.0), Sense::click_and_drag());
    let edit_buf_id = resp.id.with("scrubber_edit_buf");
    let edit_init_id = resp.id.with("scrubber_edit_init");
    let edit_widget_id = resp.id.with("scrubber_edit_widget");

    let active_buf: Option<String> = ui.ctx().data_mut(|d| d.get_temp(edit_buf_id));
    if let Some(mut buf) = active_buf {
        let just_started = ui
            .ctx()
            .data_mut(|d| d.get_temp::<bool>(edit_init_id))
            .unwrap_or(false);

        let painter = ui.painter();
        painter.rect_filled(rect, CornerRadius::ZERO, p.bg_surface);
        painter.rect_stroke(
            rect,
            CornerRadius::ZERO,
            Stroke::new(1.0, p.accent),
            StrokeKind::Inside,
        );

        let inner_rect = rect.shrink2(Vec2::new(4.0, 2.0));
        let mut child_ui = ui.new_child(egui::UiBuilder::new().max_rect(inner_rect));
        let te = egui::TextEdit::singleline(&mut buf)
            .id(edit_widget_id)
            .frame(egui::Frame::NONE)
            .font(egui::TextStyle::Small)
            .text_color(p.text_primary)
            .desired_width(inner_rect.width());
        let output = te.show(&mut child_ui);
        let te_resp = output.response;

        if just_started {
            te_resp.request_focus();
            let mut state = output.state;
            let len = buf.chars().count();
            state
                .cursor
                .set_char_range(Some(egui::text::CCursorRange::two(
                    egui::text::CCursor::new(0),
                    egui::text::CCursor::new(len),
                )));
            state.store(ui.ctx(), edit_widget_id);
            ui.ctx().data_mut(|d| d.remove::<bool>(edit_init_id));
        }

        let pressed_enter = ui.input(|i| i.key_pressed(egui::Key::Enter));
        let pressed_esc = ui.input(|i| i.key_pressed(egui::Key::Escape));

        if pressed_esc {
            ui.ctx().data_mut(|d| d.remove::<String>(edit_buf_id));
        } else if pressed_enter || (!just_started && te_resp.lost_focus()) {
            let trimmed = buf
                .trim()
                .trim_end_matches(suffix.trim())
                .trim()
                .replace(',', ".");
            if let Ok(parsed) = trimmed.parse::<f32>()
                && parsed.is_finite()
            {
                let next = parsed.clamp(min, max);
                if (next - *value).abs() > 1e-4 {
                    *value = next;
                    changed = true;
                }
            }
            ui.ctx().data_mut(|d| d.remove::<String>(edit_buf_id));
        } else {
            ui.ctx().data_mut(|d| d.insert_temp(edit_buf_id, buf));
        }
        return changed;
    }

    if resp.hovered() || resp.dragged() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
    }
    if resp.dragged() {
        let span = (max - min).max(1.0);
        let step = (resp.drag_delta().x / width.max(40.0)) * span;
        let next = (*value + step).clamp(min, max);
        if (next - *value).abs() > 1e-4 {
            *value = next;
            changed = true;
        }
    } else if resp.clicked() || resp.double_clicked() {
        let initial = if (*value - value.round()).abs() < 1e-3 {
            format!("{:.0}", *value)
        } else {
            format!("{:.2}", *value)
        };
        ui.ctx().data_mut(|d| {
            d.insert_temp(edit_buf_id, initial);
            d.insert_temp(edit_init_id, true);
        });
        ui.ctx().request_repaint();
    }

    let frac = ((*value - min) / (max - min).max(1e-4)).clamp(0.0, 1.0);
    let painter = ui.painter();
    painter.rect_filled(rect, CornerRadius::ZERO, p.bg_surface);
    let fill_rect = Rect::from_min_size(rect.min, Vec2::new(rect.width() * frac, rect.height()));
    painter.rect_filled(fill_rect, CornerRadius::ZERO, p.bg_selected);
    painter.rect_stroke(
        rect,
        CornerRadius::ZERO,
        Stroke::new(
            1.0,
            if resp.hovered() || resp.dragged() {
                p.accent
            } else {
                p.border_strong
            },
        ),
        StrokeKind::Inside,
    );
    let text = if label.is_empty() {
        format!("{:.0}{suffix}", *value)
    } else {
        format!("{label}: {:.0}{suffix}", *value)
    };
    let galley = painter.layout_no_wrap(
        text,
        egui::TextStyle::Small.resolve(ui.style()),
        p.text_primary,
    );
    painter.galley(
        Pos2::new(rect.left() + 6.0, rect.center().y - galley.size().y * 0.5),
        galley,
        p.text_primary,
    );
    if !resp.dragged() {
        let tip = if label.is_empty() {
            "Drag to adjust, click to type".to_string()
        } else {
            format!("{label} — Drag to adjust, click to type")
        };
        resp.on_hover_text(tip);
    }
    changed
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ColorPickTarget {
    Foreground,
    Background,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ColorPickResult {
    pub target: ColorPickTarget,
    pub rgb: [u8; 3],
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct ColorWellOutcome {
    pub clicked_fg: bool,
    pub clicked_bg: bool,
    pub swapped: bool,
    pub reset: bool,
}

/// Patchy-style Color Well (`42×44px` standard, or `32×34px` compact for 1-column Tool Rail):
/// - Top-left FG swatch (click opens Foreground Color Picker)
/// - Bottom-right BG swatch (click opens Background Color Picker)
/// - Upper-right Swap glyph (`X`), lower-left Reset Default glyph (`D`)
#[allow(clippy::too_many_arguments)]
pub fn fg_bg_swatch_pair(
    ui: &mut Ui,
    id_salt: &str,
    fg: [u8; 3],
    bg: [u8; 3],
    compact: bool,
    fg_tooltip: &str,
    bg_tooltip: &str,
    swap_tooltip: &str,
    reset_tooltip: &str,
) -> ColorWellOutcome {
    let p = sharp_palette(ui.ctx());
    let mut out = ColorWellOutcome::default();

    let (total_w, total_h, swatch_sz, bg_off_x, bg_off_y, glyph_sz) = if compact {
        (32.0, 34.0, 18.0, 12.0, 13.0, 10.0)
    } else {
        (42.0, 44.0, 24.0, 16.0, 17.0, 13.0)
    };

    let (rect, _) = ui.allocate_exact_size(Vec2::new(total_w, total_h), Sense::hover());
    let fg_rect = Rect::from_min_size(
        Pos2::new(rect.left() + 1.0, rect.top() + 1.0),
        Vec2::splat(swatch_sz),
    );
    let bg_rect = Rect::from_min_size(
        Pos2::new(rect.left() + bg_off_x, rect.top() + bg_off_y),
        Vec2::splat(swatch_sz),
    );
    let swap_rect = Rect::from_min_size(
        Pos2::new(rect.right() - glyph_sz - 1.0, rect.top() + 1.0),
        Vec2::splat(glyph_sz),
    );
    let reset_rect = Rect::from_min_size(
        Pos2::new(rect.left() + 1.0, rect.bottom() - glyph_sz - 1.0),
        Vec2::splat(glyph_sz),
    );

    // Interact in front-to-back priority order: FG > Swap/Reset > BG
    let fg_r = ui
        .interact(
            fg_rect,
            ui.scope_id().with((id_salt, "swatch_fg")),
            Sense::click(),
        )
        .on_hover_text(fg_tooltip);
    let bg_r = ui
        .interact(
            bg_rect,
            ui.scope_id().with((id_salt, "swatch_bg")),
            Sense::click(),
        )
        .on_hover_text(bg_tooltip);
    let swap_r = ui
        .interact(
            swap_rect,
            ui.scope_id().with((id_salt, "swatch_swap")),
            Sense::click(),
        )
        .on_hover_text(swap_tooltip);
    let reset_r = ui
        .interact(
            reset_rect,
            ui.scope_id().with((id_salt, "swatch_reset")),
            Sense::click(),
        )
        .on_hover_text(reset_tooltip);

    if fg_r.clicked() {
        out.clicked_fg = true;
    } else if swap_r.clicked() {
        out.swapped = true;
    } else if reset_r.clicked() {
        out.reset = true;
    } else if bg_r.clicked() {
        out.clicked_bg = true;
    }

    let bg_hovered = bg_r.hovered() && !fg_r.hovered();
    let painter = ui.painter();

    // Paint BG swatch (double contrast border so white & black both stay crisp)
    painter.rect_filled(
        bg_rect,
        CornerRadius::ZERO,
        Color32::from_rgb(bg[0], bg[1], bg[2]),
    );
    painter.rect_stroke(
        bg_rect.shrink(1.0),
        CornerRadius::ZERO,
        Stroke::new(1.0, Color32::from_rgba_unmultiplied(255, 255, 255, 160)),
        StrokeKind::Inside,
    );
    painter.rect_stroke(
        bg_rect,
        CornerRadius::ZERO,
        Stroke::new(
            1.0,
            if bg_hovered {
                p.accent
            } else {
                Color32::from_rgb(20, 20, 24)
            },
        ),
        StrokeKind::Inside,
    );

    // Paint FG swatch on top (double contrast border)
    painter.rect_filled(
        fg_rect,
        CornerRadius::ZERO,
        Color32::from_rgb(fg[0], fg[1], fg[2]),
    );
    painter.rect_stroke(
        fg_rect.shrink(1.0),
        CornerRadius::ZERO,
        Stroke::new(1.0, Color32::from_rgba_unmultiplied(255, 255, 255, 185)),
        StrokeKind::Inside,
    );
    painter.rect_stroke(
        fg_rect,
        CornerRadius::ZERO,
        Stroke::new(
            1.0,
            if fg_r.hovered() {
                p.accent
            } else {
                Color32::from_rgb(20, 20, 24)
            },
        ),
        StrokeKind::Inside,
    );

    // Swap & Reset SVG glyphs
    paint_svg_icon(
        painter,
        swap_rect,
        PainterIcon::SwapColors,
        if swap_r.hovered() {
            p.text_primary
        } else {
            p.text_muted
        },
    );
    paint_svg_icon(
        painter,
        reset_rect,
        PainterIcon::ResetColors,
        if reset_r.hovered() {
            p.text_primary
        } else {
            p.text_muted
        },
    );

    out
}

/// Compact Patchy-style HSV Hue Cube + Hue Strip widget:
/// - Left-click / drag sets **Foreground**
/// - Right-click / drag OR `Alt` + left-click/drag sets **Background**
pub fn color_cube_picker(ui: &mut Ui, rgb: [u8; 3], field_height: f32) -> Option<ColorPickResult> {
    let p = sharp_palette(ui.ctx());
    let (mut h, mut s, mut v) = rgb_to_hsv(rgb);
    let mut pick_target: Option<ColorPickTarget> = None;

    let avail_w = ui.available_width().floor().max(80.0);
    let strip_w = 16.0;
    let gap = 5.0;
    let field_w = (avail_w - strip_w - gap).max(56.0);
    let field_h = field_height.clamp(56.0, 160.0);

    let (outer, _) = ui.allocate_exact_size(Vec2::new(avail_w, field_h), Sense::hover());
    let field_rect = Rect::from_min_size(outer.min, Vec2::new(field_w, field_h));
    let strip_rect = Rect::from_min_size(
        Pos2::new(field_rect.right() + gap, outer.top()),
        Vec2::new(strip_w, field_h),
    );

    let hue_deg = (h * 360.0).round() as u16 % 360;
    let sv_tex = get_or_build_sv_texture(ui.ctx(), hue_deg);
    let hue_tex = get_or_build_hue_texture(ui.ctx());

    ui.painter().image(
        sv_tex.id(),
        field_rect,
        Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
        Color32::WHITE,
    );
    ui.painter().rect_stroke(
        field_rect,
        CornerRadius::ZERO,
        Stroke::new(1.0, p.border_strong),
        StrokeKind::Inside,
    );

    let alt_down = ui.ctx().input(|i| i.modifiers.alt);
    let secondary_down = ui.ctx().input(|i| i.pointer.secondary_down());

    let field_resp = ui.interact(
        field_rect,
        ui.scope_id().with("color_sv_field"),
        Sense::click_and_drag(),
    );
    let field_active = field_resp.clicked()
        || field_resp.secondary_clicked()
        || field_resp.dragged()
        || field_resp.dragged_by(egui::PointerButton::Secondary);
    if field_active && let Some(pos) = field_resp.interact_pointer_pos() {
        s = ((pos.x - field_rect.left()) / field_rect.width()).clamp(0.0, 1.0);
        v = (1.0 - (pos.y - field_rect.top()) / field_rect.height()).clamp(0.0, 1.0);
        let is_bg = field_resp.secondary_clicked()
            || field_resp.dragged_by(egui::PointerButton::Secondary)
            || secondary_down
            || alt_down;
        pick_target = Some(if is_bg {
            ColorPickTarget::Background
        } else {
            ColorPickTarget::Foreground
        });
    }
    let marker_pos = Pos2::new(
        field_rect.left() + s * field_rect.width(),
        field_rect.top() + (1.0 - v) * field_rect.height(),
    );
    let marker_rect = Rect::from_center_size(marker_pos, Vec2::splat(7.0));
    ui.painter().rect_stroke(
        marker_rect,
        CornerRadius::ZERO,
        Stroke::new(1.5, Color32::WHITE),
        StrokeKind::Middle,
    );
    ui.painter().rect_stroke(
        marker_rect.expand(1.0),
        CornerRadius::ZERO,
        Stroke::new(1.0, Color32::BLACK),
        StrokeKind::Middle,
    );

    // Hue strip
    ui.painter().image(
        hue_tex.id(),
        strip_rect,
        Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
        Color32::WHITE,
    );
    ui.painter().rect_stroke(
        strip_rect,
        CornerRadius::ZERO,
        Stroke::new(1.0, p.border_strong),
        StrokeKind::Inside,
    );
    let strip_resp = ui.interact(
        strip_rect,
        ui.scope_id().with("color_hue_strip"),
        Sense::click_and_drag(),
    );
    let strip_active = strip_resp.clicked()
        || strip_resp.secondary_clicked()
        || strip_resp.dragged()
        || strip_resp.dragged_by(egui::PointerButton::Secondary);
    if strip_active && let Some(pos) = strip_resp.interact_pointer_pos() {
        h = ((pos.y - strip_rect.top()) / strip_rect.height()).clamp(0.0, 0.999);
        let is_bg = strip_resp.secondary_clicked()
            || strip_resp.dragged_by(egui::PointerButton::Secondary)
            || secondary_down
            || alt_down;
        pick_target = Some(if is_bg {
            ColorPickTarget::Background
        } else {
            ColorPickTarget::Foreground
        });
    }
    let hy = strip_rect.top() + h * strip_rect.height();
    ui.painter().line_segment(
        [
            Pos2::new(strip_rect.left(), hy),
            Pos2::new(strip_rect.right(), hy),
        ],
        Stroke::new(3.0, Color32::BLACK),
    );
    ui.painter().line_segment(
        [
            Pos2::new(strip_rect.left(), hy),
            Pos2::new(strip_rect.right(), hy),
        ],
        Stroke::new(1.2, Color32::WHITE),
    );

    pick_target.map(|target| ColorPickResult {
        target,
        rgb: hsv_to_rgb(h, s, v),
    })
}

/// Patchy-style gradient color channel slider (`R`, `G`, `B`, `H`, `S`, `B`, `C`, `M`, `Y`, `K`)
/// with live gradient track and two-tone marker.
pub fn color_channel_slider(
    ui: &mut Ui,
    label: &str,
    value: &mut f32,
    max_val: f32,
    suffix: &str,
    start_color: Color32,
    end_color: Color32,
) -> bool {
    let p = sharp_palette(ui.ctx());
    let mut changed = false;
    let total_w = ui.available_width().floor();
    let label_w = 14.0;
    let readout_w = 34.0;
    let track_w = (total_w - label_w - readout_w - 8.0).max(40.0);

    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        let (lr, _) = ui.allocate_exact_size(Vec2::new(label_w, 16.0), Sense::hover());
        ui.painter().text(
            lr.center(),
            egui::Align2::CENTER_CENTER,
            label,
            egui::TextStyle::Small.resolve(ui.style()),
            p.text_secondary,
        );

        let (tr, resp) = ui.allocate_exact_size(Vec2::new(track_w, 14.0), Sense::click_and_drag());
        if (resp.clicked() || resp.dragged())
            && let Some(pos) = resp.interact_pointer_pos()
        {
            let frac = ((pos.x - tr.left()) / tr.width().max(1.0)).clamp(0.0, 1.0);
            let next = (frac * max_val).round();
            if (next - *value).abs() > 0.5 {
                *value = next;
                changed = true;
            }
        }

        let mut mesh = egui::Mesh::default();
        mesh.colored_vertex(tr.left_top(), start_color);
        mesh.colored_vertex(tr.right_top(), end_color);
        mesh.colored_vertex(tr.right_bottom(), end_color);
        mesh.colored_vertex(tr.left_bottom(), start_color);
        mesh.add_triangle(0, 1, 2);
        mesh.add_triangle(0, 2, 3);
        ui.painter().add(egui::Shape::mesh(mesh));
        ui.painter().rect_stroke(
            tr,
            CornerRadius::ZERO,
            Stroke::new(1.0, p.border_strong),
            StrokeKind::Inside,
        );

        let mx = tr.left() + (*value / max_val.max(1.0)).clamp(0.0, 1.0) * tr.width();
        ui.painter().line_segment(
            [Pos2::new(mx, tr.top()), Pos2::new(mx, tr.bottom())],
            Stroke::new(3.0, Color32::BLACK),
        );
        ui.painter().line_segment(
            [Pos2::new(mx, tr.top()), Pos2::new(mx, tr.bottom())],
            Stroke::new(1.0, Color32::WHITE),
        );

        let (rr, _) = ui.allocate_exact_size(Vec2::new(readout_w, 16.0), Sense::hover());
        ui.painter().text(
            Pos2::new(rr.right(), rr.center().y),
            egui::Align2::RIGHT_CENTER,
            format!("{:.0}{suffix}", *value),
            egui::TextStyle::Small.resolve(ui.style()),
            p.text_primary,
        );
    });

    changed
}

fn get_or_build_sv_texture(ctx: &Context, hue_deg: u16) -> TextureHandle {
    let key = Id::unique(("painter_sv_tex", hue_deg));
    if let Some(tex) = ctx.data(|d| d.get_temp::<TextureHandle>(key)) {
        return tex;
    }
    let w = 64usize;
    let h = 64usize;
    let mut pixels = Vec::with_capacity(w * h);
    let hue = hue_deg as f32 / 360.0;
    for y in 0..h {
        let v = 1.0 - y as f32 / (h - 1) as f32;
        for x in 0..w {
            let s = x as f32 / (w - 1) as f32;
            let [r, g, b] = hsv_to_rgb(hue, s, v);
            pixels.push(Color32::from_rgb(r, g, b));
        }
    }
    let img = ColorImage {
        size: [w, h],
        source_size: Vec2::new(w as f32, h as f32),
        pixels,
    };
    let tex = ctx.load_texture(format!("painter-sv-{hue_deg}"), img, TextureOptions::LINEAR);
    ctx.data_mut(|d| d.insert_temp(key, tex.clone()));
    tex
}

fn get_or_build_hue_texture(ctx: &Context) -> TextureHandle {
    let key = Id::unique("painter_hue_strip_tex");
    if let Some(tex) = ctx.data(|d| d.get_temp::<TextureHandle>(key)) {
        return tex;
    }
    let h = 128usize;
    let mut pixels = Vec::with_capacity(h);
    for y in 0..h {
        let hue = y as f32 / (h - 1) as f32;
        let [r, g, b] = hsv_to_rgb(hue, 1.0, 1.0);
        pixels.push(Color32::from_rgb(r, g, b));
    }
    let img = ColorImage {
        size: [1, h],
        source_size: Vec2::new(1.0, h as f32),
        pixels,
    };
    let tex = ctx.load_texture("painter-hue-strip", img, TextureOptions::LINEAR);
    ctx.data_mut(|d| d.insert_temp(key, tex.clone()));
    tex
}

pub fn rgb_to_hsv(rgb: [u8; 3]) -> (f32, f32, f32) {
    let r = rgb[0] as f32 / 255.0;
    let g = rgb[1] as f32 / 255.0;
    let b = rgb[2] as f32 / 255.0;
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let d = max - min;
    let h = if d < 1e-6 {
        0.0
    } else if (max - r).abs() < 1e-6 {
        ((g - b) / d).rem_euclid(6.0) / 6.0
    } else if (max - g).abs() < 1e-6 {
        ((b - r) / d + 2.0) / 6.0
    } else {
        ((r - g) / d + 4.0) / 6.0
    };
    let s = if max < 1e-6 { 0.0 } else { d / max };
    (h, s, max)
}

pub fn hsv_to_rgb(h: f32, s: f32, v: f32) -> [u8; 3] {
    let h6 = (h.rem_euclid(1.0)) * 6.0;
    let c = v * s;
    let x = c * (1.0 - (h6 % 2.0 - 1.0).abs());
    let m = v - c;
    let (r, g, b) = match h6 as u32 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    [
        ((r + m) * 255.0).round().clamp(0.0, 255.0) as u8,
        ((g + m) * 255.0).round().clamp(0.0, 255.0) as u8,
        ((b + m) * 255.0).round().clamp(0.0, 255.0) as u8,
    ]
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct LayerRowOutcome {
    pub selected: bool,
    pub toggle_visible: bool,
    pub toggle_lock: bool,
}

/// Sharp layer/channel/path row with SVG visibility/lock icons, customizable thumbnail fill,
/// and the interactive body `Response` for attaching context menus or tooltips.
#[allow(clippy::too_many_arguments)]
pub fn layer_row_tinted_resp(
    ui: &mut Ui,
    id_salt: &str,
    id: u64,
    name: &str,
    thumb_fill: Option<Color32>,
    visible: bool,
    locked: bool,
    selected: bool,
) -> (LayerRowOutcome, egui::Response) {
    let p = sharp_palette(ui.ctx());
    let mut out = LayerRowOutcome::default();
    let row_h = 30.0;
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), row_h), Sense::hover());

    let eye_rect = Rect::from_min_size(rect.min, Vec2::new(24.0, row_h));
    let lock_rect = Rect::from_min_size(
        Pos2::new(rect.right() - 24.0, rect.top()),
        Vec2::new(24.0, row_h),
    );
    let body_rect = Rect::from_min_max(
        Pos2::new(eye_rect.right(), rect.top()),
        Pos2::new(lock_rect.left(), rect.bottom()),
    );

    let body_resp = ui.interact(
        body_rect,
        ui.scope_id().with((id_salt, "sel", id)),
        Sense::click(),
    );
    if body_resp.clicked() {
        out.selected = true;
    }

    let bg = if selected {
        p.bg_selected
    } else if body_resp.hovered() {
        p.bg_hover
    } else {
        p.bg_surface
    };
    ui.painter().rect_filled(rect, CornerRadius::ZERO, bg);
    ui.painter().line_segment(
        [rect.left_bottom(), rect.right_bottom()],
        Stroke::new(1.0, p.border),
    );

    let mut eye_ui = ui.new_child(egui::UiBuilder::new().max_rect(eye_rect));
    if sharp_icon_button(
        &mut eye_ui,
        if visible {
            PainterIcon::Eye
        } else {
            PainterIcon::EyeOff
        },
        Vec2::new(24.0, row_h),
        false,
        "",
    )
    .clicked()
    {
        out.toggle_visible = true;
    }

    // Thumbnail square
    let thumb = Rect::from_center_size(
        Pos2::new(body_rect.left() + 14.0, body_rect.center().y),
        Vec2::splat(20.0),
    );
    ui.painter().rect_filled(
        thumb,
        CornerRadius::ZERO,
        thumb_fill.unwrap_or(p.bg_elevated),
    );
    ui.painter().rect_stroke(
        thumb,
        CornerRadius::ZERO,
        Stroke::new(1.0, p.border_strong),
        StrokeKind::Inside,
    );

    let text_clip = Rect::from_min_max(
        Pos2::new(thumb.right() + 8.0, rect.top()),
        Pos2::new(lock_rect.left() - 4.0, rect.bottom()),
    );
    let text_painter = ui.painter().with_clip_rect(text_clip);
    let text_color = if visible {
        p.text_primary
    } else {
        p.text_muted
    };
    let galley = text_painter.layout_no_wrap(
        name.to_owned(),
        egui::TextStyle::Body.resolve(ui.style()),
        text_color,
    );
    text_painter.galley(
        Pos2::new(text_clip.left(), rect.center().y - galley.size().y * 0.5),
        galley,
        text_color,
    );

    let mut lock_ui = ui.new_child(egui::UiBuilder::new().max_rect(lock_rect));
    if sharp_icon_button(
        &mut lock_ui,
        if locked {
            PainterIcon::Lock
        } else {
            PainterIcon::Unlock
        },
        Vec2::new(24.0, row_h),
        false,
        "",
    )
    .clicked()
    {
        out.toggle_lock = true;
    }

    (out, body_resp)
}

/// Sharp layer/channel/path row with SVG visibility/lock icons and customizable thumbnail fill.
#[allow(clippy::too_many_arguments)]
pub fn layer_row_tinted(
    ui: &mut Ui,
    id_salt: &str,
    id: u64,
    name: &str,
    thumb_fill: Option<Color32>,
    visible: bool,
    locked: bool,
    selected: bool,
) -> LayerRowOutcome {
    layer_row_tinted_resp(ui, id_salt, id, name, thumb_fill, visible, locked, selected).0
}

/// Sharp layer row with SVG visibility/lock icons and checkerboard thumbnail.
pub fn layer_row(
    ui: &mut Ui,
    id: u64,
    name: &str,
    visible: bool,
    locked: bool,
    selected: bool,
) -> LayerRowOutcome {
    layer_row_tinted(ui, "layer", id, name, None, visible, locked, selected)
}

pub struct KritaLayerRowSpec<'a> {
    pub id: u64,
    pub name: &'a str,
    pub kind_icon: PainterIcon,
    pub show_kind_badge: bool,
    pub depth: usize,
    pub can_expand: bool,
    pub vector_child: bool,
    pub expanded: bool,
    pub visible: bool,
    pub locked: bool,
    pub alpha_locked: bool,
    pub inherit_alpha: bool,
    pub selected: bool,
    pub multi_selected: bool,
    pub color_label: Option<[u8; 3]>,
    pub thumb_fill: Option<Color32>,
    pub thumb_tex: Option<(TextureId, [u32; 2])>,
    pub alpha_lock_tip: &'a str,
    pub inherit_alpha_tip: &'a str,
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct KritaLayerRowOutcome {
    pub selected: bool,
    pub thumb_clicked: bool,
    pub double_clicked: bool,
    pub toggle_expand: bool,
    pub toggle_visible: bool,
    pub toggle_alpha_lock: bool,
    pub toggle_inherit_alpha: bool,
    pub toggle_lock: bool,
}

/// Krita-grade Layer tree row with:
/// - Left 3px Color Label bar + depth indentation + Group expand chevron
/// - Eye visibility toggle + 20×20 thumbnail with node-kind SVG badge
/// - Clipped name (or inline rename `TextEdit` when `renaming_buf` is `Some`)
/// - Right Krita icon cluster: Alpha Lock, Inherit Alpha, and Lock
///
/// Returns `(outcome, row_response, commit_rename)` so the caller can attach a right-click context menu.
pub fn krita_layer_row(
    ui: &mut Ui,
    spec: &KritaLayerRowSpec<'_>,
    mut renaming_buf: Option<&mut String>,
) -> (KritaLayerRowOutcome, egui::Response, bool) {
    let p = sharp_palette(ui.ctx());
    let mut out = KritaLayerRowOutcome::default();
    let mut commit_rename = false;
    let row_h = 32.0;
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), row_h), Sense::hover());

    // Left geometry: Color Label (3px) -> Eye (22px) -> Indent (depth*12px) -> Optional Chevron (14px) -> Thumb (20px)
    let indent = (spec.depth.min(4) as f32) * 12.0;
    let eye_rect = Rect::from_min_size(
        Pos2::new(rect.left() + 3.0, rect.top()),
        Vec2::new(22.0, row_h),
    );
    let chev_w = if spec.can_expand { 14.0 } else { 0.0 };
    let chev_rect = Rect::from_min_size(
        Pos2::new(eye_rect.right() + indent, rect.top()),
        Vec2::new(chev_w, row_h),
    );

    // Right geometry: Lock (20px) | InheritAlpha (20px) | AlphaLock (20px)
    let icon_w = 20.0;
    let lock_rect = Rect::from_min_size(
        Pos2::new(rect.right() - icon_w, rect.top()),
        Vec2::new(icon_w, row_h),
    );
    let inherit_rect = Rect::from_min_size(
        Pos2::new(lock_rect.left() - icon_w, rect.top()),
        Vec2::new(icon_w, row_h),
    );
    let alpha_rect = Rect::from_min_size(
        Pos2::new(
            if spec.vector_child {
                lock_rect.left()
            } else {
                inherit_rect.left() - icon_w
            },
            rect.top(),
        ),
        Vec2::new(icon_w, row_h),
    );

    let body_rect = Rect::from_min_max(
        Pos2::new(chev_rect.right(), rect.top()),
        Pos2::new(alpha_rect.left(), rect.bottom()),
    );
    let thumb = Rect::from_center_size(
        Pos2::new(body_rect.left() + 14.0, body_rect.center().y),
        Vec2::splat(24.0),
    );
    let body_resp = ui.interact(
        body_rect,
        ui.scope_id().with(("krita_layer_sel", spec.id)),
        Sense::click_and_drag(),
    );
    if body_resp.double_clicked() {
        out.double_clicked = true;
        out.selected = true;
    } else if body_resp.clicked() {
        out.selected = true;
        if body_resp
            .interact_pointer_pos()
            .is_some_and(|pos| thumb.contains(pos))
        {
            out.thumb_clicked = true;
        }
    }

    let bg = if spec.selected {
        p.bg_selected
    } else if spec.multi_selected || body_resp.hovered() {
        p.bg_hover
    } else {
        p.bg_surface
    };
    ui.painter().rect_filled(rect, CornerRadius::ZERO, bg);
    ui.painter().line_segment(
        [rect.left_bottom(), rect.right_bottom()],
        Stroke::new(1.0, p.border),
    );

    // 3px Color Label strip on far left
    if let Some([lr, lg, lb]) = spec.color_label {
        ui.painter().rect_filled(
            Rect::from_min_size(rect.min, Vec2::new(3.0, row_h)),
            CornerRadius::ZERO,
            Color32::from_rgb(lr, lg, lb),
        );
    }
    if !spec.selected && spec.multi_selected {
        ui.painter().rect_filled(
            Rect::from_min_size(rect.min, Vec2::new(2.0, row_h)),
            CornerRadius::ZERO,
            p.accent,
        );
    }

    if spec.vector_child {
        let x = (chev_rect.left() - 4.0).max(eye_rect.right());
        ui.painter().line_segment(
            [Pos2::new(x, rect.top()), Pos2::new(x, rect.bottom())],
            Stroke::new(1.0, p.accent),
        );
    }

    // Eye toggle
    let mut eye_ui = ui.new_child(egui::UiBuilder::new().max_rect(eye_rect));
    if sharp_icon_button(
        &mut eye_ui,
        if spec.visible {
            PainterIcon::Eye
        } else {
            PainterIcon::EyeOff
        },
        Vec2::new(22.0, row_h),
        false,
        "",
    )
    .clicked()
    {
        out.toggle_visible = true;
    }

    // Group expand/collapse chevron
    if spec.can_expand {
        let chev_resp = ui.interact(
            chev_rect,
            ui.scope_id().with(("krita_grp_exp", spec.id)),
            Sense::click(),
        );
        if chev_resp.clicked() {
            out.toggle_expand = true;
        }
        paint_svg_icon(
            ui.painter(),
            Rect::from_center_size(chev_rect.center(), Vec2::splat(11.0)),
            if spec.expanded {
                PainterIcon::ChevronDown
            } else {
                PainterIcon::ChevronRight
            },
            if chev_resp.hovered() {
                p.text_primary
            } else {
                p.text_secondary
            },
        );
    }

    // Thumbnail square: live preview texture over checkerboard, solid fill, or node-kind fallback
    if let Some((tex_id, [tw, th])) = spec.thumb_tex
        && tw > 0
        && th > 0
    {
        paint_thumb_checkerboard(ui.painter(), thumb, 4.0);
        let inner = thumb.shrink(1.0);
        let scale = (inner.width() / tw as f32).min(inner.height() / th as f32);
        let fit_size = Vec2::new((tw as f32 * scale).max(1.0), (th as f32 * scale).max(1.0));
        let fit_rect = Rect::from_center_size(inner.center(), fit_size);
        let tint = if spec.visible {
            Color32::WHITE
        } else {
            Color32::from_white_alpha(140)
        };
        ui.painter().image(
            tex_id,
            fit_rect,
            Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
            tint,
        );
        ui.painter().rect_stroke(
            thumb,
            CornerRadius::ZERO,
            Stroke::new(1.0, p.border_strong),
            StrokeKind::Inside,
        );
        if spec.show_kind_badge {
            let badge = Rect::from_min_max(
                Pos2::new(thumb.right() - 10.0, thumb.bottom() - 10.0),
                Pos2::new(thumb.right() - 1.0, thumb.bottom() - 1.0),
            );
            ui.painter().rect_filled(
                badge,
                CornerRadius::ZERO,
                Color32::from_rgba_unmultiplied(18, 22, 28, 215),
            );
            paint_svg_icon(
                ui.painter(),
                badge.shrink(1.0),
                spec.kind_icon,
                if spec.visible {
                    p.text_primary
                } else {
                    p.text_muted
                },
            );
        }
    } else if let Some(fill) = spec.thumb_fill {
        if fill.a() < 255 {
            paint_thumb_checkerboard(ui.painter(), thumb, 4.0);
        }
        ui.painter().rect_filled(thumb, CornerRadius::ZERO, fill);
        ui.painter().rect_stroke(
            thumb,
            CornerRadius::ZERO,
            Stroke::new(1.0, p.border_strong),
            StrokeKind::Inside,
        );
        if spec.show_kind_badge {
            paint_svg_icon(
                ui.painter(),
                thumb.shrink(5.0),
                spec.kind_icon,
                if spec.visible {
                    p.text_secondary
                } else {
                    p.text_muted
                },
            );
        }
    } else {
        ui.painter()
            .rect_filled(thumb, CornerRadius::ZERO, p.bg_elevated);
        ui.painter().rect_stroke(
            thumb,
            CornerRadius::ZERO,
            Stroke::new(1.0, p.border_strong),
            StrokeKind::Inside,
        );
        paint_svg_icon(
            ui.painter(),
            thumb.shrink(5.0),
            spec.kind_icon,
            if spec.visible {
                p.text_secondary
            } else {
                p.text_muted
            },
        );
    }

    // Name label or inline rename input
    let text_clip = Rect::from_min_max(
        Pos2::new(thumb.right() + 6.0, rect.top() + 3.0),
        Pos2::new(
            (alpha_rect.left() - 4.0).max(thumb.right() + 10.0),
            rect.bottom() - 3.0,
        ),
    );
    if let Some(buf) = renaming_buf.as_mut() {
        let mut edit_ui = ui.new_child(egui::UiBuilder::new().max_rect(text_clip));
        let ed = sharp_text_input(&mut edit_ui, buf, "", text_clip.size());
        ed.request_focus();
        if edit_ui
            .ctx()
            .input(|i| i.key_pressed(egui::Key::Enter) || i.key_pressed(egui::Key::Escape))
            || (ed.lost_focus() && !body_resp.double_clicked())
        {
            commit_rename = true;
        }
    } else {
        let text_painter = ui.painter().with_clip_rect(text_clip);
        let text_color = if spec.visible {
            p.text_primary
        } else {
            p.text_muted
        };
        let galley = text_painter.layout_no_wrap(
            spec.name.to_owned(),
            egui::TextStyle::Body.resolve(ui.style()),
            text_color,
        );
        text_painter.galley(
            Pos2::new(text_clip.left(), rect.center().y - galley.size().y * 0.5),
            galley,
            text_color,
        );
    }

    // Right Krita icon cluster: AlphaLock | InheritAlpha | Lock
    if !spec.vector_child {
        let mut alpha_ui = ui.new_child(egui::UiBuilder::new().max_rect(alpha_rect));
        if sharp_icon_button(
            &mut alpha_ui,
            PainterIcon::AlphaLock,
            Vec2::new(icon_w, row_h),
            spec.alpha_locked,
            spec.alpha_lock_tip,
        )
        .clicked()
        {
            out.toggle_alpha_lock = true;
        }

        let mut inh_ui = ui.new_child(egui::UiBuilder::new().max_rect(inherit_rect));
        if sharp_icon_button(
            &mut inh_ui,
            PainterIcon::InheritAlpha,
            Vec2::new(icon_w, row_h),
            spec.inherit_alpha,
            spec.inherit_alpha_tip,
        )
        .clicked()
        {
            out.toggle_inherit_alpha = true;
        }
    }
    let mut lock_ui = ui.new_child(egui::UiBuilder::new().max_rect(lock_rect));
    if sharp_icon_button(
        &mut lock_ui,
        if spec.locked {
            PainterIcon::Lock
        } else {
            PainterIcon::Unlock
        },
        Vec2::new(icon_w, row_h),
        spec.locked,
        "",
    )
    .clicked()
    {
        out.toggle_lock = true;
    }

    (out, body_resp, commit_rename)
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum VectorRowAction {
    Copy,
    Duplicate,
    Rename,
    Delete,
    Front,
    Back,
    Up,
    Down,
    Extract,
    Rasterize,
    MoveToLayer(u64),
}

pub fn vector_shape_row_menu(
    row: &egui::Response,
    s: &crate::i18n::Strings,
    editable: bool,
    move_targets: &[(u64, String)],
) -> Option<VectorRowAction> {
    use VectorRowAction::*;
    let mut result = None;
    if editable {
        egui::Popup::context_menu(row)
            .frame(sharp_popup_frame(&row.ctx))
            .show(|ui| {
                for (action, label, shortcut) in [
                    (Copy, s.shape_copy, Some("Ctrl+C")),
                    (Duplicate, s.shape_duplicate, None),
                    (Rename, s.layer_ctx_rename, Some("F2")),
                    (Front, s.shape_front, None),
                    (Up, s.layer_ctx_move_up, None),
                    (Down, s.layer_ctx_move_down, None),
                    (Back, s.shape_back, None),
                    (Extract, s.shape_extract, None),
                    (Rasterize, s.shape_rasterize, None),
                ] {
                    if sharp_menu_item(ui, label, shortcut) {
                        result = Some(action);
                        ui.close();
                    }
                }
                if !move_targets.is_empty() {
                    sharp_menu_separator(ui);
                    ui.menu_button(s.shape_move_to_layer, |ui| {
                        ui.set_min_width(156.0);
                        for (tid, tname) in move_targets {
                            if sharp_menu_item(ui, tname, None) {
                                result = Some(MoveToLayer(*tid));
                                ui.close();
                            }
                        }
                    });
                }
                sharp_menu_separator(ui);
                if sharp_menu_item(ui, s.shape_delete, Some("Del")) {
                    result = Some(Delete);
                    ui.close();
                }
            });
    }
    result
}

/// Values for the Layers inspector. The shell owns the effect and applies edits.
pub enum MaskEffectControls {
    Blur {
        radius: f32,
    },
    Transform {
        values: [f32; 4],
        max_offset: [f32; 2],
    },
}

pub fn layer_mask_controls(
    ui: &mut Ui,
    values: &mut MaskEffectControls,
    s: &crate::i18n::Strings,
) -> bool {
    let width = ui.available_width();
    match values {
        MaskEffectControls::Blur { radius } => {
            sharp_scrubber(ui, s.layer_mask_radius, radius, 0.0..=128.0, " px", width)
        }
        MaskEffectControls::Transform {
            values: [x, y, scale, rotation],
            max_offset: [max_x, max_y],
        } => {
            let mut changed = false;
            let gap = 4.0;
            let width = (width - gap).max(0.0) * 0.5;
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = gap;
                changed |= sharp_scrubber(ui, "X", x, -*max_x..=*max_x, " px", width);
                changed |= sharp_scrubber(ui, "Y", y, -*max_y..=*max_y, " px", width);
            });
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = gap;
                changed |= sharp_scrubber(ui, s.layer_mask_scale, scale, 1.0..=1000.0, "%", width);
                changed |= sharp_scrubber(
                    ui,
                    s.layer_mask_rotation,
                    rotation,
                    -180.0..=180.0,
                    "°",
                    width,
                );
            });
            changed
        }
    }
}

/// Click-only sharp toggle button (`Opacity: 100%` / `Fill: 100%`) with a 2px bottom fill indicator.
/// Returns `true` when clicked to toggle an inline slider row underneath.
pub fn sharp_value_toggle_button(
    ui: &mut Ui,
    label: &str,
    value: f32,
    range: std::ops::RangeInclusive<f32>,
    suffix: &str,
    active: bool,
    width: f32,
) -> bool {
    let p = sharp_palette(ui.ctx());
    let min_v = *range.start();
    let max_v = *range.end();
    let span = (max_v - min_v).max(1.0);

    let (rect, resp) = ui.allocate_exact_size(Vec2::new(width, 22.0), Sense::click());
    let bg = if active {
        p.bg_selected
    } else if resp.hovered() {
        p.bg_hover
    } else {
        p.bg_elevated
    };
    ui.painter().rect_filled(rect, CornerRadius::ZERO, bg);
    let frac = ((value - min_v) / span).clamp(0.0, 1.0);
    let fill_rect = Rect::from_min_max(
        Pos2::new(rect.left(), rect.bottom() - 2.0),
        Pos2::new(rect.left() + rect.width() * frac, rect.bottom()),
    );
    ui.painter()
        .rect_filled(fill_rect, CornerRadius::ZERO, p.accent);
    ui.painter().rect_stroke(
        rect,
        CornerRadius::ZERO,
        Stroke::new(
            1.0,
            if active || resp.hovered() {
                p.accent
            } else {
                p.border
            },
        ),
        StrokeKind::Inside,
    );

    let text = format!("{label}: {:.0}{suffix}", value.round());
    let galley = ui.painter().layout_no_wrap(
        text,
        egui::TextStyle::Small.resolve(ui.style()),
        p.text_primary,
    );
    let clip = rect.shrink2(Vec2::new(4.0, 0.0));
    ui.painter().with_clip_rect(clip).galley(
        Pos2::new(rect.left() + 6.0, rect.center().y - galley.size().y * 0.5),
        galley,
        p.text_primary,
    );

    resp.clicked()
}

/// Full-width sharp inline slider + direct numeric input row: `[========slider========] [100] %`.
/// Returns `(changed, close_requested)` where `close_requested` is true on `Enter` / `Escape`.
pub fn sharp_inline_slider_row(
    ui: &mut Ui,
    id_salt: &str,
    value: &mut f32,
    range: std::ops::RangeInclusive<f32>,
    suffix: &str,
) -> (bool, bool) {
    let p = sharp_palette(ui.ctx());
    let min_v = *range.start();
    let max_v = *range.end();
    let span = (max_v - min_v).max(1.0);
    let mut changed = false;
    let mut close_requested = false;

    let buf_id = ui.scope_id().with((id_salt, "inline_buf"));
    let last_val_id = ui.scope_id().with((id_salt, "inline_last_val"));
    let prev_tracked = ui.ctx().data(|d| d.get_temp::<i32>(last_val_id));
    let rounded = value.round() as i32;
    let mut buf = ui
        .ctx()
        .data(|d| d.get_temp::<String>(buf_id))
        .unwrap_or_else(|| rounded.to_string());
    if prev_tracked != Some(rounded) {
        buf = rounded.to_string();
    }

    let row_w = ui.available_width().floor().max(120.0);
    egui::Frame::NONE
        .fill(p.bg_elevated)
        .stroke(Stroke::new(1.0, p.border))
        .inner_margin(Margin::symmetric(6, 4))
        .show(ui, |ui| {
            let inner_w = (row_w - 12.0).max(100.0);
            ui.set_width(inner_w);
            ui.set_max_width(inner_w);

            let input_w = 42.0;
            let suffix_w = if suffix.is_empty() { 0.0 } else { 14.0 };
            let gaps = if suffix.is_empty() { 6.0 } else { 10.0 };
            let track_w = (inner_w - input_w - suffix_w - gaps).max(48.0);

            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 5.0;

                // Sharp interactive slider track
                let (tr, s_resp) =
                    ui.allocate_exact_size(Vec2::new(track_w, 16.0), Sense::click_and_drag());
                if (s_resp.clicked() || s_resp.dragged())
                    && let Some(pos) = s_resp.interact_pointer_pos()
                {
                    let f = ((pos.x - tr.left()) / tr.width().max(1.0)).clamp(0.0, 1.0);
                    let next = (min_v + f * span).round().clamp(min_v, max_v);
                    if (next - *value).abs() > 0.5 {
                        *value = next;
                        buf = format!("{:.0}", next);
                        changed = true;
                    }
                }

                ui.painter().rect_filled(tr, CornerRadius::ZERO, p.bg_app);
                let cur_frac = ((*value - min_v) / span).clamp(0.0, 1.0);
                let active_r = Rect::from_min_max(
                    tr.left_top(),
                    Pos2::new(tr.left() + tr.width() * cur_frac, tr.bottom()),
                );
                ui.painter()
                    .rect_filled(active_r, CornerRadius::ZERO, p.accent);
                ui.painter().rect_stroke(
                    tr,
                    CornerRadius::ZERO,
                    Stroke::new(1.0, p.border_strong),
                    StrokeKind::Inside,
                );
                let thumb_x = tr.left() + tr.width() * cur_frac;
                ui.painter().line_segment(
                    [
                        Pos2::new(thumb_x, tr.top()),
                        Pos2::new(thumb_x, tr.bottom()),
                    ],
                    Stroke::new(3.0, Color32::BLACK),
                );
                ui.painter().line_segment(
                    [
                        Pos2::new(thumb_x, tr.top()),
                        Pos2::new(thumb_x, tr.bottom()),
                    ],
                    Stroke::new(1.0, Color32::WHITE),
                );

                // Direct numeric input box
                let edit_resp = ui.add_sized(
                    Vec2::new(input_w, 20.0),
                    egui::TextEdit::singleline(&mut buf),
                );
                if edit_resp.changed() {
                    let cleaned: String = buf
                        .chars()
                        .filter(|c| c.is_ascii_digit() || *c == '.' || *c == '-')
                        .collect();
                    if let Ok(parsed) = cleaned.parse::<f32>() {
                        let clamped = parsed.round().clamp(min_v, max_v);
                        if (clamped - *value).abs() > 0.5 {
                            *value = clamped;
                            changed = true;
                        }
                    }
                }
                if edit_resp.lost_focus()
                    && ui.ctx().input(|i| {
                        i.key_pressed(egui::Key::Enter) || i.key_pressed(egui::Key::Escape)
                    })
                {
                    buf = format!("{:.0}", value.round());
                    close_requested = true;
                }

                if !suffix.is_empty() {
                    let (sr, _) = ui.allocate_exact_size(Vec2::new(suffix_w, 20.0), Sense::hover());
                    ui.painter().text(
                        sr.center(),
                        egui::Align2::CENTER_CENTER,
                        suffix,
                        egui::TextStyle::Small.resolve(ui.style()),
                        p.text_secondary,
                    );
                }
            });
        });

    let final_rounded = value.round() as i32;
    ui.ctx().data_mut(|d| {
        d.insert_temp(buf_id, buf);
        d.insert_temp(last_val_id, final_rounded);
    });

    (changed, close_requested)
}

/// Locked bottom Background row pinned at the base of the Layers panel.
/// Click to open the Background Color selector popup (Transparent / White / Black / Custom / Convert).
fn paint_thumb_checkerboard(painter: &egui::Painter, rect: Rect, cell: f32) {
    let clipped = painter.with_clip_rect(rect);
    let light = Color32::from_gray(208);
    let dark = Color32::from_gray(148);
    clipped.rect_filled(rect, CornerRadius::ZERO, light);
    let cols = (rect.width() / cell).ceil() as usize;
    let rows = (rect.height() / cell).ceil() as usize;
    for row in 0..rows {
        for col in 0..cols {
            if (row + col) % 2 == 1 {
                let cr = Rect::from_min_size(
                    Pos2::new(
                        rect.left() + col as f32 * cell,
                        rect.top() + row as f32 * cell,
                    ),
                    Vec2::splat(cell),
                );
                clipped.rect_filled(cr, CornerRadius::ZERO, dark);
            }
        }
    }
}

pub fn background_layer_row(
    ui: &mut Ui,
    label: &str,
    color_label: &str,
    rgba: [u8; 4],
) -> egui::Response {
    let p = sharp_palette(ui.ctx());
    let row_h = 32.0;
    let (rect, resp) =
        ui.allocate_exact_size(Vec2::new(ui.available_width(), row_h), Sense::click());

    let bg = if resp.hovered() {
        p.bg_hover
    } else {
        p.bg_elevated
    };
    ui.painter().rect_filled(rect, CornerRadius::ZERO, bg);
    ui.painter().line_segment(
        [rect.left_top(), rect.right_top()],
        Stroke::new(1.0, p.border_strong),
    );

    // 24×24 Swatch thumbnail (checkerboard if transparent, solid if opaque)
    let thumb = Rect::from_center_size(
        Pos2::new(rect.left() + 18.0, rect.center().y),
        Vec2::splat(24.0),
    );
    if rgba[3] == 0 {
        paint_thumb_checkerboard(ui.painter(), thumb, 4.0);
    } else {
        if rgba[3] < 255 {
            paint_thumb_checkerboard(ui.painter(), thumb, 4.0);
        }
        ui.painter().rect_filled(
            thumb,
            CornerRadius::ZERO,
            Color32::from_rgba_unmultiplied(rgba[0], rgba[1], rgba[2], rgba[3]),
        );
    }
    ui.painter().rect_stroke(
        thumb,
        CornerRadius::ZERO,
        Stroke::new(1.0, p.border_strong),
        StrokeKind::Inside,
    );

    // Right icons: Lock + ChevronDown
    let chev_rect = Rect::from_center_size(
        Pos2::new(rect.right() - 12.0, rect.center().y),
        Vec2::splat(11.0),
    );
    let lock_rect = Rect::from_center_size(
        Pos2::new(rect.right() - 28.0, rect.center().y),
        Vec2::splat(12.0),
    );
    paint_svg_icon(ui.painter(), lock_rect, PainterIcon::Lock, p.text_muted);
    paint_svg_icon(
        ui.painter(),
        chev_rect,
        PainterIcon::ChevronDown,
        if resp.hovered() {
            p.text_primary
        } else {
            p.text_secondary
        },
    );

    // Clipped text region between swatch and lock icon so text never collides with icons
    let text_clip = Rect::from_min_max(
        Pos2::new(thumb.right() + 8.0, rect.top()),
        Pos2::new(lock_rect.left() - 6.0, rect.bottom()),
    );
    let text_painter = ui.painter().with_clip_rect(text_clip);
    let title_galley = text_painter.layout_no_wrap(
        label.to_owned(),
        egui::TextStyle::Body.resolve(ui.style()),
        p.text_primary,
    );
    let tag_galley = text_painter.layout_no_wrap(
        format!("· {color_label}"),
        egui::TextStyle::Small.resolve(ui.style()),
        p.text_muted,
    );
    let tx = text_clip.left();
    let ty = rect.center().y - title_galley.size().y * 0.5;
    let tag_x = tx + title_galley.size().x + 6.0;
    text_painter.galley(Pos2::new(tx, ty), title_galley, p.text_primary);
    text_painter.galley(
        Pos2::new(tag_x, rect.center().y - tag_galley.size().y * 0.5),
        tag_galley,
        p.text_muted,
    );

    resp
}

/// Crisp Tier 2 single-line text input with `CornerRadius::ZERO`, exact height (`22px`/`24px`),
/// `8px` horizontal padding, and `1px` focus/idle border.
pub fn sharp_text_input(ui: &mut Ui, value: &mut String, hint: &str, size: Vec2) -> egui::Response {
    let p = sharp_palette(ui.ctx());
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    ui.painter()
        .rect_filled(rect, CornerRadius::ZERO, p.bg_surface);
    let inner = rect.shrink2(Vec2::new(7.0, 2.0));
    let mut resp_out = None;
    ui.scope_builder(egui::UiBuilder::new().max_rect(inner), |ui| {
        ui.set_clip_rect(inner);
        ui.centered_and_justified(|ui| {
            let te = egui::TextEdit::singleline(value)
                .hint_text(hint)
                .frame(egui::Frame::NONE)
                .desired_width(inner.width().max(24.0));
            resp_out = Some(ui.add(te));
        });
    });
    let resp = resp_out.expect("text edit always rendered");
    let border = if resp.has_focus() {
        p.accent
    } else if resp.hovered() {
        p.accent_hover
    } else {
        p.border_strong
    };
    ui.painter().rect_stroke(
        rect,
        CornerRadius::ZERO,
        Stroke::new(1.0, border),
        StrokeKind::Inside,
    );
    resp
}

/// Crisp Tier 2 dialog section container (recessed `bg_surface`, `1px` `border`, `10×8px` inner margin).
/// Always enforces `top_down` vertical layout inside so it is safe even inside `horizontal_top`.
pub fn sharp_section_frame(ui: &mut Ui, add_contents: impl FnOnce(&mut Ui)) {
    let p = sharp_palette(ui.ctx());
    egui::Frame::NONE
        .fill(p.bg_surface)
        .stroke(Stroke::new(1.0, p.border))
        .inner_margin(Margin::symmetric(10, 8))
        .corner_radius(CornerRadius::ZERO)
        .show(ui, |ui| {
            ui.vertical(|ui| {
                ui.set_width(ui.available_width());
                add_contents(ui);
            });
        });
}

/// Shared outer shell for [`sharp_titled_section`] and [`sharp_toggle_section`]:
/// `1px` `p.border`, `24px` `p.bg_elevated` header bar, `1px` edge-to-edge divider,
/// and recessed `p.bg_surface` body with `10×8px` padding and `6px` vertical item spacing.
fn sharp_section_shell<R>(
    ui: &mut Ui,
    add_header: impl FnOnce(&mut Ui) -> R,
    add_body: impl FnOnce(&mut Ui, R),
) {
    let p = sharp_palette(ui.ctx());
    egui::Frame::NONE
        .fill(p.bg_surface)
        .stroke(Stroke::new(1.0, p.border))
        .inner_margin(Margin::ZERO)
        .corner_radius(CornerRadius::ZERO)
        .show(ui, |ui| {
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing = Vec2::ZERO;
                let full_w = ui.available_width();
                ui.set_width(full_w);

                let (header_rect, _) =
                    ui.allocate_exact_size(Vec2::new(full_w, 24.0), Sense::hover());
                ui.painter()
                    .rect_filled(header_rect, CornerRadius::ZERO, p.bg_elevated);
                let header_inner = header_rect.shrink2(Vec2::new(10.0, 4.0));
                let header_clip = header_rect.shrink2(Vec2::new(10.0, 1.0));
                let mut header_out = None;
                ui.scope_builder(
                    egui::UiBuilder::new()
                        .max_rect(header_inner)
                        .layout(egui::Layout::left_to_right(egui::Align::Center)),
                    |ui| {
                        ui.set_clip_rect(header_clip);
                        ui.spacing_mut().item_spacing.x = 6.0;
                        header_out = Some(add_header(ui));
                    },
                );
                let header_out = header_out.expect("section header always rendered");

                let (div_rect, _) = ui.allocate_exact_size(Vec2::new(full_w, 1.0), Sense::hover());
                ui.painter().line_segment(
                    [
                        Pos2::new(div_rect.left(), div_rect.center().y),
                        Pos2::new(div_rect.right(), div_rect.center().y),
                    ],
                    Stroke::new(1.0, p.border),
                );

                egui::Frame::NONE
                    .inner_margin(Margin::symmetric(10, 8))
                    .show(ui, |ui| {
                        ui.vertical(|ui| {
                            ui.spacing_mut().item_spacing = Vec2::new(6.0, 6.0);
                            ui.set_width(ui.available_width());
                            add_body(ui, header_out);
                        });
                    });
            });
        });
}

/// Crisp Tier 2 titled section card (`1px` border, `24px` header bar with optional `13px` SVG icon
/// + `11.5px` strong title, `1px` divider, and `10×8px` padded body).
pub fn sharp_titled_section(
    ui: &mut Ui,
    title: &str,
    icon: Option<PainterIcon>,
    add_body: impl FnOnce(&mut Ui),
) {
    let p = sharp_palette(ui.ctx());
    sharp_section_shell(
        ui,
        |ui| {
            if let Some(ic) = icon {
                let (ic_rect, _) = ui.allocate_exact_size(Vec2::splat(13.0), Sense::hover());
                paint_svg_icon(ui.painter(), ic_rect, ic, p.text_secondary);
            }
            ui.label(
                egui::RichText::new(title)
                    .size(11.5)
                    .strong()
                    .color(p.text_primary),
            );
        },
        |ui, ()| add_body(ui),
    );
}

/// Crisp Tier 2 toggleable section card with a `sharp_checkbox` in the header bar.
/// Returns `true` if the header checkbox changed; body is rendered inside `add_enabled_ui(*enabled, ...)`.
pub fn sharp_toggle_section(
    ui: &mut Ui,
    title: &str,
    enabled: &mut bool,
    add_body: impl FnOnce(&mut Ui),
) -> bool {
    let mut toggled = false;
    sharp_section_shell(
        ui,
        |ui| {
            if sharp_checkbox(ui, enabled, title).changed() {
                toggled = true;
            }
            *enabled
        },
        |ui, is_enabled| {
            ui.add_enabled_ui(is_enabled, |ui| {
                ui.set_width(ui.available_width());
                add_body(ui);
            });
        },
    );
    toggled
}

/// Crisp Tier 2 popup/dropdown frame (`bg_surface`, `1px` `border_strong`, `6px` inner margin)
/// so popup content never touches the outer border despite global `menu_margin = 0`.
pub fn sharp_popup_frame(ctx: &egui::Context) -> egui::Frame {
    let p = sharp_palette(ctx);
    egui::Frame::NONE
        .fill(p.bg_surface)
        .stroke(Stroke::new(1.0, p.border_strong))
        .inner_margin(Margin::same(6))
        .corner_radius(CornerRadius::ZERO)
}

/// Entry shown in the quick brush preset grid inside [`show_quick_brush_popover_contents`].
pub struct QuickBrushPresetItem<'a> {
    pub id: &'a str,
    pub name: &'a str,
    pub active: bool,
}

/// Outcome returned by [`show_quick_brush_popover_contents`].
#[derive(Default)]
pub struct QuickBrushPopoverOutcome {
    pub size_changed: bool,
    pub hardness_changed: bool,
    pub opacity_changed: bool,
    pub flow_changed: bool,
    pub selected_preset: Option<String>,
}

/// Compact Tier 2 Quick Brush Popover body (`Size`, `Hardness`, `Opacity`, `Flow` + 2-column preset grid)
/// designed to be shown inside a `sharp_popup_frame` on right-click for paint/retouch tools.
#[allow(clippy::too_many_arguments)]
pub fn show_quick_brush_popover_contents(
    ui: &mut Ui,
    title: &str,
    size_px: &mut f32,
    hardness_pct: &mut f32,
    opacity_pct: &mut f32,
    flow_pct: &mut f32,
    presets: &[QuickBrushPresetItem<'_>],
    s: &crate::i18n::Strings,
) -> QuickBrushPopoverOutcome {
    let mut out = QuickBrushPopoverOutcome::default();
    let p = sharp_palette(ui.ctx());
    let w = 224.0;
    ui.set_width(w);
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing = Vec2::new(4.0, 5.0);
        ui.horizontal(|ui| {
            let (ic_rect, _) = ui.allocate_exact_size(Vec2::splat(13.0), Sense::hover());
            paint_svg_icon(ui.painter(), ic_rect, PainterIcon::Brush, p.text_secondary);
            ui.label(
                egui::RichText::new(title)
                    .size(11.5)
                    .strong()
                    .color(p.text_primary),
            );
        });
        out.size_changed = sharp_scrubber(ui, s.opt_size, size_px, 1.0..=500.0, " px", w);
        out.hardness_changed =
            sharp_scrubber(ui, s.opt_hardness, hardness_pct, 0.0..=100.0, "%", w);
        out.opacity_changed = sharp_scrubber(ui, s.opt_opacity, opacity_pct, 1.0..=100.0, "%", w);
        out.flow_changed = sharp_scrubber(ui, s.opt_flow, flow_pct, 1.0..=100.0, "%", w);

        if !presets.is_empty() {
            sharp_menu_separator(ui);
            egui::ScrollArea::vertical()
                .id_salt("quick_brush_presets_scroll")
                .max_height(132.0)
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    let col_w = ((w - 6.0) * 0.5).floor();
                    for chunk in presets.chunks(2) {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 4.0;
                            for item in chunk {
                                let variant = if item.active {
                                    crate::button::ButtonVariant::Primary
                                } else {
                                    crate::button::ButtonVariant::Secondary
                                };
                                if crate::button::sharp_button(
                                    ui,
                                    item.name,
                                    None,
                                    variant,
                                    Vec2::new(col_w, 22.0),
                                )
                                .on_hover_text(item.name)
                                .clicked()
                                {
                                    out.selected_preset = Some(item.id.to_owned());
                                }
                            }
                        });
                    }
                });
        }
    });
    out
}

/// Outcome returned by [`vector_style_swatch_popup`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VectorSwatchOutcome {
    /// Disable Fill or Stroke (`None`).
    SetNone,
    /// Enable / update solid RGBA color.
    SetSolid([u8; 4]),
    /// Toggle / enable gradient fill between `(start_rgba, end_rgba)`.
    ToggleGradient([u8; 4], [u8; 4]),
}

/// Compact Tier 2 Vector Fill/Stroke swatch button showing the actual active color (solid,
/// gradient, or diagonal red slash when `None`). Clicking opens a padded `sharp_popup_frame`
/// with `None` / `Solid` / optional `Gradient` mode buttons, native [`color_cube_picker`],
/// and quick FG/BG swatches.
#[allow(clippy::too_many_arguments)]
pub fn vector_style_swatch_popup(
    ui: &mut Ui,
    id_salt: &str,
    label: &str,
    current_color: Option<[u8; 4]>,
    gradient_preview: Option<([u8; 4], [u8; 4])>,
    allow_gradient: bool,
    fg_color: [u8; 3],
    bg_color: [u8; 3],
    tooltip: &str,
) -> Option<VectorSwatchOutcome> {
    let p = sharp_palette(ui.ctx());
    let mut outcome = None;
    let is_grad = gradient_preview.is_some();
    let is_none = current_color.is_none() && !is_grad;
    let active_rgb = current_color
        .map(|c| [c[0], c[1], c[2]])
        .or_else(|| gradient_preview.map(|(s, _)| [s[0], s[1], s[2]]))
        .unwrap_or(fg_color);
    let fg_rgba = [fg_color[0], fg_color[1], fg_color[2], 255];
    let bg_rgba = [bg_color[0], bg_color[1], bg_color[2], 255];

    let resp = ui
        .push_id(id_salt, |ui| {
            let (rect, resp) = ui.allocate_exact_size(Vec2::new(22.0, 22.0), Sense::click());
            if ui.is_rect_visible(rect) {
                let chip = rect.shrink(1.0);
                let painter = ui.painter();
                if let Some((s, e)) = gradient_preview {
                    let left = Rect::from_min_max(chip.min, Pos2::new(chip.center().x, chip.max.y));
                    let right =
                        Rect::from_min_max(Pos2::new(chip.center().x, chip.min.y), chip.max);
                    painter.rect_filled(
                        left,
                        CornerRadius::ZERO,
                        Color32::from_rgb(s[0], s[1], s[2]),
                    );
                    painter.rect_filled(
                        right,
                        CornerRadius::ZERO,
                        Color32::from_rgb(e[0], e[1], e[2]),
                    );
                } else if let Some(c) = current_color {
                    painter.rect_filled(
                        chip,
                        CornerRadius::ZERO,
                        Color32::from_rgb(c[0], c[1], c[2]),
                    );
                } else {
                    painter.rect_filled(chip, CornerRadius::ZERO, p.bg_elevated);
                    painter.line_segment(
                        [
                            Pos2::new(chip.min.x + 2.0, chip.max.y - 2.0),
                            Pos2::new(chip.max.x - 2.0, chip.min.y + 2.0),
                        ],
                        Stroke::new(1.5, Color32::from_rgb(215, 68, 68)),
                    );
                }
                painter.rect_stroke(
                    chip,
                    CornerRadius::ZERO,
                    Stroke::new(
                        if resp.hovered() { 1.5 } else { 1.0 },
                        if resp.hovered() {
                            p.accent
                        } else {
                            p.border_strong
                        },
                    ),
                    StrokeKind::Inside,
                );
            }
            resp.on_hover_text(tooltip)
        })
        .inner;

    egui::Popup::menu(&resp)
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        .frame(sharp_popup_frame(ui.ctx()))
        .show(|ui| {
            let w = 204.0;
            ui.set_width(w);
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing = Vec2::new(4.0, 5.0);
                ui.label(
                    egui::RichText::new(label)
                        .size(11.0)
                        .strong()
                        .color(p.text_primary),
                );
                ui.horizontal(|ui| {
                    let cols = if allow_gradient { 3.0 } else { 2.0 };
                    let bw = ((w - (cols - 1.0) * 4.0) / cols).floor();
                    let none_var = if is_none {
                        crate::button::ButtonVariant::Primary
                    } else {
                        crate::button::ButtonVariant::Secondary
                    };
                    if crate::button::sharp_button(ui, "None", None, none_var, Vec2::new(bw, 22.0))
                        .clicked()
                    {
                        outcome = Some(VectorSwatchOutcome::SetNone);
                    }
                    let solid_var = if !is_none && !is_grad {
                        crate::button::ButtonVariant::Primary
                    } else {
                        crate::button::ButtonVariant::Secondary
                    };
                    if crate::button::sharp_button(
                        ui,
                        "Solid",
                        None,
                        solid_var,
                        Vec2::new(bw, 22.0),
                    )
                    .clicked()
                    {
                        outcome = Some(VectorSwatchOutcome::SetSolid([
                            active_rgb[0],
                            active_rgb[1],
                            active_rgb[2],
                            255,
                        ]));
                    }
                    if allow_gradient {
                        let grad_var = if is_grad {
                            crate::button::ButtonVariant::Primary
                        } else {
                            crate::button::ButtonVariant::Secondary
                        };
                        if crate::button::sharp_button(
                            ui,
                            "Grad",
                            None,
                            grad_var,
                            Vec2::new(bw, 22.0),
                        )
                        .clicked()
                        {
                            outcome = Some(VectorSwatchOutcome::ToggleGradient(fg_rgba, bg_rgba));
                        }
                    }
                });

                if let Some(pick) = color_cube_picker(ui, active_rgb, 108.0) {
                    let rgb = pick.rgb;
                    outcome = Some(VectorSwatchOutcome::SetSolid([rgb[0], rgb[1], rgb[2], 255]));
                }

                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new("FG / BG").small().color(p.text_muted));
                    let (fg_r, fg_resp) = ui.allocate_exact_size(Vec2::splat(20.0), Sense::click());
                    ui.painter().rect_filled(
                        fg_r.shrink(1.0),
                        CornerRadius::ZERO,
                        Color32::from_rgb(fg_color[0], fg_color[1], fg_color[2]),
                    );
                    ui.painter().rect_stroke(
                        fg_r.shrink(1.0),
                        CornerRadius::ZERO,
                        Stroke::new(1.0, p.border_strong),
                        StrokeKind::Inside,
                    );
                    if fg_resp.on_hover_text("Use Foreground Color").clicked() {
                        outcome = Some(VectorSwatchOutcome::SetSolid(fg_rgba));
                    }
                    let (bg_r, bg_resp) = ui.allocate_exact_size(Vec2::splat(20.0), Sense::click());
                    ui.painter().rect_filled(
                        bg_r.shrink(1.0),
                        CornerRadius::ZERO,
                        Color32::from_rgb(bg_color[0], bg_color[1], bg_color[2]),
                    );
                    ui.painter().rect_stroke(
                        bg_r.shrink(1.0),
                        CornerRadius::ZERO,
                        Stroke::new(1.0, p.border_strong),
                        StrokeKind::Inside,
                    );
                    if bg_resp.on_hover_text("Use Background Color").clicked() {
                        outcome = Some(VectorSwatchOutcome::SetSolid(bg_rgba));
                    }
                });
            });
        });

    outcome
}

pub struct TabContextMenuProps<'a> {
    pub target_id: u64,
    pub menu_pos: Pos2,
    /// `(doc_id, dirty)` slice in tab display order.
    pub docs: &'a [(u64, bool)],
}

#[derive(Debug, Clone, Default)]
pub struct TabContextMenuOutcome {
    pub close_menu: bool,
    pub close_ids: Vec<u64>,
}

/// Show the right-click context menu for a document tab (`Close`, `Close Others`, `Close to Right`,
/// `Close Saved`, `Close All`).
pub fn show_tab_context_menu(
    ctx: &Context,
    props: &TabContextMenuProps<'_>,
    s: &crate::i18n::Strings,
) -> TabContextMenuOutcome {
    let Some(target_idx) = props.docs.iter().position(|(id, _)| *id == props.target_id) else {
        return TabContextMenuOutcome {
            close_menu: true,
            close_ids: Vec::new(),
        };
    };

    let has_others = props.docs.len() > 1;
    let has_right = target_idx + 1 < props.docs.len();
    let has_saved = props.docs.iter().any(|(_, dirty)| !dirty);

    let mut close_menu = ctx.input(|i| i.key_pressed(egui::Key::Escape));
    let mut close_ids = Vec::new();

    let area_resp = egui::Area::new(Id::unique("doc_tab_ctx_menu"))
        .fixed_pos(props.menu_pos)
        .order(egui::Order::Foreground)
        .show(ctx, |ui| {
            Frame::popup(ui.style()).show(ui, |ui| {
                ui.set_width(184.0);
                ui.spacing_mut().item_spacing = Vec2::ZERO;
                if sharp_menu_item(ui, s.close_tab, Some("Ctrl+W")) {
                    close_ids = vec![props.target_id];
                    close_menu = true;
                }
                ui.add_enabled_ui(has_others, |ui| {
                    if sharp_menu_item(ui, s.tab_close_others, None) {
                        close_ids = props
                            .docs
                            .iter()
                            .filter(|(id, _)| *id != props.target_id)
                            .map(|(id, _)| *id)
                            .collect();
                        close_menu = true;
                    }
                });
                ui.add_enabled_ui(has_right, |ui| {
                    if sharp_menu_item(ui, s.tab_close_right, None) {
                        close_ids = props.docs[target_idx + 1..]
                            .iter()
                            .map(|(id, _)| *id)
                            .collect();
                        close_menu = true;
                    }
                });
                sharp_menu_separator(ui);
                ui.add_enabled_ui(has_saved, |ui| {
                    if sharp_menu_item(ui, s.tab_close_saved, None) {
                        close_ids = props
                            .docs
                            .iter()
                            .filter(|(_, dirty)| !dirty)
                            .map(|(id, _)| *id)
                            .collect();
                        close_menu = true;
                    }
                });
                if sharp_menu_item(ui, s.menu_close_all, Some("Ctrl+Alt+W")) {
                    close_ids = props.docs.iter().map(|(id, _)| *id).collect();
                    close_menu = true;
                }
            });
        });

    if !close_menu
        && ctx.input(|i| i.pointer.any_pressed())
        && ctx
            .input(|i| i.pointer.interact_pos())
            .is_some_and(|p| !area_resp.response.rect.contains(p))
    {
        close_menu = true;
    }

    TabContextMenuOutcome {
        close_menu,
        close_ids,
    }
}

#[cfg(test)]
mod tab_menu_tests {
    use super::*;
    use crate::i18n::{Strings, UiLocale};

    #[test]
    fn tab_context_menu_renders_cleanly_in_both_locales() {
        let ctx = Context::default();
        let docs = [(1u64, false), (2u64, true)];
        let props = TabContextMenuProps {
            target_id: 1,
            menu_pos: Pos2::new(60.0, 28.0),
            docs: &docs,
        };
        for loc in [UiLocale::En, UiLocale::Vi] {
            let s = Strings::for_locale(loc);
            let mut out = ctx.run_ui(egui::RawInput::default(), |_| {
                let outcome = show_tab_context_menu(&ctx, &props, &s);
                assert!(!outcome.close_menu);
                assert!(outcome.close_ids.is_empty());
            });
            out.textures_delta.clear();
        }
    }
}
