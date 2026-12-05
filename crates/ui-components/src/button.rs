//! Unified sharp (zero corner-radius) button & segmented-control components.

use egui::{CornerRadius, Pos2, Rect, Response, Sense, Stroke, StrokeKind, Ui, Vec2};

use crate::icons::{PainterIcon, paint_svg_icon};
use crate::theme::sharp_palette;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ButtonVariant {
    Primary,
    Secondary,
    Ghost,
    Danger,
}

/// Sharp text (and optional leading SVG icon) button with `CornerRadius::ZERO`.
pub fn sharp_button(
    ui: &mut Ui,
    label: &str,
    icon: Option<PainterIcon>,
    variant: ButtonVariant,
    min_size: Vec2,
) -> Response {
    let p = sharp_palette(ui.ctx());
    let font_id = egui::TextStyle::Button.resolve(ui.style());
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_owned(), font_id, p.text_primary);
    let icon_w = if icon.is_some() { 15.0 + 6.0 } else { 0.0 };
    let desired = Vec2::new(
        (galley.size().x + icon_w + 18.0).max(min_size.x),
        (galley.size().y + 10.0).max(min_size.y),
    );
    let (rect, response) = ui.allocate_exact_size(desired, Sense::click());

    if ui.is_rect_visible(rect) {
        let (bg, fg, border) = match variant {
            ButtonVariant::Primary => {
                let bg = if response.is_pointer_button_down_on() {
                    p.accent
                } else if response.hovered() {
                    p.accent_hover
                } else {
                    p.accent
                };
                (bg, p.accent_text, bg)
            }
            ButtonVariant::Secondary => {
                let bg = if response.is_pointer_button_down_on() {
                    p.bg_pressed
                } else if response.hovered() {
                    p.bg_hover
                } else {
                    p.bg_elevated
                };
                let b = if response.hovered() {
                    p.border_strong
                } else {
                    p.border
                };
                (bg, p.text_primary, b)
            }
            ButtonVariant::Ghost => {
                let bg = if response.is_pointer_button_down_on() {
                    p.bg_pressed
                } else if response.hovered() {
                    p.bg_hover
                } else {
                    egui::Color32::TRANSPARENT
                };
                let b = if response.hovered() {
                    p.border
                } else {
                    egui::Color32::TRANSPARENT
                };
                (bg, p.text_primary, b)
            }
            ButtonVariant::Danger => {
                let bg = if response.is_pointer_button_down_on() {
                    egui::Color32::from_rgb(
                        (u16::from(p.danger.r()) * 85 / 100) as u8,
                        (u16::from(p.danger.g()) * 85 / 100) as u8,
                        (u16::from(p.danger.b()) * 85 / 100) as u8,
                    )
                } else if response.hovered() {
                    egui::Color32::from_rgb(
                        p.danger.r().saturating_add(20),
                        p.danger.g().saturating_add(20),
                        p.danger.b().saturating_add(20),
                    )
                } else {
                    p.danger
                };
                (bg, egui::Color32::WHITE, bg)
            }
        };

        let painter = ui.painter();
        painter.rect_filled(rect, CornerRadius::ZERO, bg);
        if border != egui::Color32::TRANSPARENT {
            painter.rect_stroke(
                rect,
                CornerRadius::ZERO,
                Stroke::new(1.0, border),
                StrokeKind::Inside,
            );
        }

        let content_w = galley.size().x + icon_w;
        let mut x = rect.center().x - content_w * 0.5;
        if let Some(ic) = icon {
            let ic_rect =
                Rect::from_center_size(Pos2::new(x + 7.5, rect.center().y), Vec2::splat(14.0));
            paint_svg_icon(painter, ic_rect, ic, fg);
            x += icon_w;
        }
        let text_galley = ui.painter().layout_no_wrap(
            label.to_owned(),
            egui::TextStyle::Button.resolve(ui.style()),
            fg,
        );
        let text_pos = Pos2::new(x, rect.center().y - text_galley.size().y * 0.5);
        painter.galley(text_pos, text_galley, fg);
    }

    response
}

/// Boolean switch for compact settings rows.
pub fn sharp_toggle_switch(ui: &mut Ui, enabled: &mut bool, label: &str) -> Response {
    let p = sharp_palette(ui.ctx());
    let (rect, mut response) = ui.allocate_exact_size(Vec2::new(36.0, 22.0), Sense::click());
    if response.clicked() {
        *enabled = !*enabled;
        response.mark_changed();
    }
    let track = egui::Rect::from_center_size(rect.center(), Vec2::new(34.0, 16.0));
    let thumb = egui::Rect::from_center_size(
        track.center() + Vec2::new(if *enabled { 9.0 } else { -9.0 }, 0.0),
        Vec2::splat(10.0),
    );
    let fill = if *enabled {
        p.accent
    } else if response.hovered() {
        p.bg_hover
    } else {
        p.bg_surface
    };
    let border = if *enabled || response.has_focus() {
        p.accent
    } else {
        p.border_strong
    };
    ui.painter().rect_filled(track, CornerRadius::ZERO, fill);
    ui.painter().rect_stroke(
        track,
        CornerRadius::ZERO,
        Stroke::new(1.0, border),
        StrokeKind::Inside,
    );
    ui.painter().rect_filled(
        thumb,
        CornerRadius::ZERO,
        if *enabled {
            p.accent_text
        } else {
            p.text_muted
        },
    );
    response.widget_info(|| {
        egui::WidgetInfo::selected(egui::Role::Switch, ui.is_enabled(), *enabled, label)
    });
    response.on_hover_text(label)
}

/// Sharp square SVG icon button (toolbar, panel headers, dialog close).
pub fn sharp_icon_button(
    ui: &mut Ui,
    icon: PainterIcon,
    size: Vec2,
    selected: bool,
    tooltip: &str,
) -> Response {
    let p = sharp_palette(ui.ctx());
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    if ui.is_rect_visible(rect) {
        let bg = if selected {
            p.bg_selected
        } else if response.is_pointer_button_down_on() {
            p.bg_pressed
        } else if response.hovered() {
            p.bg_hover
        } else {
            egui::Color32::TRANSPARENT
        };
        let fg = if selected {
            p.accent_hover
        } else {
            p.text_primary
        };
        let painter = ui.painter();
        painter.rect_filled(rect, CornerRadius::ZERO, bg);
        if selected {
            painter.rect_stroke(
                rect,
                CornerRadius::ZERO,
                Stroke::new(1.0, p.accent),
                StrokeKind::Inside,
            );
        }
        let icon_side = (size.x.min(size.y) - 8.0).clamp(12.0, 20.0);
        let icon_rect = Rect::from_center_size(rect.center(), Vec2::splat(icon_side));
        paint_svg_icon(painter, icon_rect, icon, fg);
    }
    if tooltip.is_empty() {
        response
    } else {
        response.on_hover_text(tooltip)
    }
}

/// Sharp Tool Rail button with active left accent stripe and SVG icon.
pub fn sharp_tool_button(
    ui: &mut Ui,
    icon: PainterIcon,
    size: Vec2,
    selected: bool,
    tooltip: &str,
) -> Response {
    sharp_tool_button_flyout(ui, icon, size, selected, false, tooltip)
}

/// Sharp Tool Rail button with active left accent stripe, SVG icon, and an optional
/// 4×4px bottom-right flyout triangle indicating sub-tools on right-click.
pub fn sharp_tool_button_flyout(
    ui: &mut Ui,
    icon: PainterIcon,
    size: Vec2,
    active: bool,
    has_flyout: bool,
    tooltip: &str,
) -> Response {
    let p = sharp_palette(ui.ctx());
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    if ui.is_rect_visible(rect) {
        let bg = if active {
            p.bg_selected
        } else if response.is_pointer_button_down_on() {
            p.bg_pressed
        } else if response.hovered() {
            p.bg_hover
        } else {
            egui::Color32::TRANSPARENT
        };
        let fg = if active {
            p.text_primary
        } else {
            p.text_secondary
        };
        let painter = ui.painter();
        painter.rect_filled(rect, CornerRadius::ZERO, bg);
        if active {
            let accent_bar =
                Rect::from_min_max(rect.left_top(), Pos2::new(rect.left() + 2.0, rect.bottom()));
            painter.rect_filled(accent_bar, CornerRadius::ZERO, p.accent);
        }
        let icon_side = (size.x.min(size.y) - 10.0).clamp(14.0, 20.0);
        let icon_rect = Rect::from_center_size(rect.center(), Vec2::splat(icon_side));
        paint_svg_icon(painter, icon_rect, icon, fg);
        if has_flyout {
            let tri_color = if active { p.text_primary } else { p.text_muted };
            let br = Pos2::new(rect.right() - 2.0, rect.bottom() - 2.0);
            let pts = vec![
                Pos2::new(br.x, br.y - 4.0),
                Pos2::new(br.x, br.y),
                Pos2::new(br.x - 4.0, br.y),
            ];
            painter.add(egui::Shape::convex_polygon(pts, tri_color, Stroke::NONE));
        }
    }
    if tooltip.is_empty() {
        response
    } else {
        response.on_hover_text(tooltip)
    }
}

/// Sharp segmented control `[ A | B | C ]` with `CornerRadius::ZERO` and 1px separators.
pub fn sharp_segmented_control<T: Copy + PartialEq>(
    ui: &mut Ui,
    current: &mut T,
    options: &[(T, &str)],
    height: f32,
) -> bool {
    let p = sharp_palette(ui.ctx());
    let mut changed = false;
    let total_w = ui.available_width().max(120.0);
    let seg_w = total_w / options.len().max(1) as f32;
    let (outer_rect, _) = ui.allocate_exact_size(Vec2::new(total_w, height), Sense::hover());

    let painter = ui.painter();
    painter.rect_filled(outer_rect, CornerRadius::ZERO, p.bg_elevated);

    let base_id = ui.next_auto_id();
    for (idx, &(value, label)) in options.iter().enumerate() {
        let x0 = outer_rect.left() + idx as f32 * seg_w;
        let x1 = if idx + 1 == options.len() {
            outer_rect.right()
        } else {
            x0 + seg_w
        };
        let seg_rect = Rect::from_min_max(
            Pos2::new(x0, outer_rect.top()),
            Pos2::new(x1, outer_rect.bottom()),
        );
        let resp = ui.interact(seg_rect, base_id.with(("seg", idx)), Sense::click());
        let is_active = *current == value;
        if resp.clicked() && !is_active {
            *current = value;
            changed = true;
        }
        let bg = if is_active {
            p.accent
        } else if resp.hovered() {
            p.bg_hover
        } else {
            p.bg_elevated
        };
        let fg = if is_active {
            p.accent_text
        } else {
            p.text_primary
        };
        ui.painter().rect_filled(seg_rect, CornerRadius::ZERO, bg);
        if idx > 0 {
            ui.painter().line_segment(
                [seg_rect.left_top(), seg_rect.left_bottom()],
                Stroke::new(1.0, p.border_strong),
            );
        }
        let galley = ui.painter().layout_no_wrap(
            label.to_owned(),
            egui::TextStyle::Button.resolve(ui.style()),
            fg,
        );
        let pos = Pos2::new(
            seg_rect.center().x - galley.size().x * 0.5,
            seg_rect.center().y - galley.size().y * 0.5,
        );
        ui.painter().galley(pos, galley, fg);
    }

    ui.painter().rect_stroke(
        outer_rect,
        CornerRadius::ZERO,
        Stroke::new(1.0, p.border_strong),
        StrokeKind::Inside,
    );
    changed
}
