//! Tier 2: Brush Preset Picker, Live Footprint Cursor Outline, and Animated Marching Ants
//! (0% `fw-*`, 0% `painter-core` dependencies).

use egui::{
    Color32, CornerRadius, Frame, Margin, Painter, Pos2, Rect, Sense, Shape, Stroke, StrokeKind,
    Ui, Vec2,
};

use crate::canvas_view::CanvasViewTransform;
use crate::icons::{PainterIcon, paint_svg_icon};
use crate::theme::sharp_palette;

pub struct BrushPresetUiItem<'a> {
    pub id: &'a str,
    pub name: &'a str,
    pub is_square: bool,
    pub size: u16,
    pub hardness: u8,
    pub roundness: u8,
    pub angle_deg: i16,
    pub is_eraser: bool,
}

/// Paint a tiny crisp vector brush tip glyph inside `rect` (reflecting round/square, roundness, angle, hardness).
pub fn paint_brush_tip_preview(
    painter: &Painter,
    rect: Rect,
    is_square: bool,
    hardness: u8,
    roundness: u8,
    angle_deg: i16,
    color: Color32,
) {
    let center = rect.center();
    let r = (rect.width().min(rect.height()) * 0.38).max(2.5);
    let rn = (roundness as f32 / 100.0).clamp(0.15, 1.0);
    let rad = (angle_deg as f32).to_radians();
    let (ca, sa) = (rad.cos(), rad.sin());
    let soft_alpha = if hardness < 40 { 165 } else { 240 };
    let fill = Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), soft_alpha);

    if is_square {
        let pts = [(-r, -r * rn), (r, -r * rn), (r, r * rn), (-r, r * rn)]
            .map(|(x, y)| Pos2::new(center.x + x * ca - y * sa, center.y + x * sa + y * ca));
        painter.add(Shape::convex_polygon(pts.to_vec(), fill, Stroke::NONE));
    } else if roundness >= 95 {
        if hardness < 40 {
            let halo = Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), 65);
            painter.circle_filled(center, r * 1.15, halo);
        }
        painter.circle_filled(center, r, fill);
    } else {
        let mut pts = Vec::with_capacity(20);
        for i in 0..20 {
            let t = (i as f32 / 20.0) * std::f32::consts::TAU;
            let x = t.cos() * r;
            let y = t.sin() * r * rn;
            pts.push(Pos2::new(
                center.x + x * ca - y * sa,
                center.y + x * sa + y * ca,
            ));
        }
        painter.add(Shape::convex_polygon(pts, fill, Stroke::NONE));
    }
}

/// Patchy-style Options Bar Brush Preset Picker button + filterable popup list.
/// Returns `Some(preset_id)` when the user selects a preset.
pub fn brush_preset_picker<'a>(
    ui: &mut Ui,
    active_id: &str,
    presets: &[BrushPresetUiItem<'a>],
    filter_text: &mut String,
    filter_hint: &str,
) -> Option<&'a str> {
    let p = sharp_palette(ui.ctx());
    let mut picked: Option<&'a str> = None;

    let active = presets
        .iter()
        .find(|it| it.id == active_id)
        .or_else(|| presets.first());
    let btn_w = 136.0;
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(btn_w, 22.0), Sense::click());
    let popup_id = ui.scope_id().with("brush_preset_picker_popup");
    let is_open = egui::Popup::is_id_open(ui.ctx(), popup_id);

    let bg = if is_open {
        p.bg_selected
    } else if resp.hovered() {
        p.bg_hover
    } else {
        p.bg_elevated
    };
    ui.painter().rect_filled(rect, CornerRadius::ZERO, bg);
    ui.painter().rect_stroke(
        rect,
        CornerRadius::ZERO,
        Stroke::new(
            1.0,
            if is_open || resp.hovered() {
                p.accent
            } else {
                p.border
            },
        ),
        StrokeKind::Inside,
    );

    if let Some(cur) = active {
        let thumb = Rect::from_min_size(
            Pos2::new(rect.left() + 3.0, rect.top() + 2.0),
            Vec2::splat(18.0),
        );
        paint_brush_tip_preview(
            ui.painter(),
            thumb,
            cur.is_square,
            cur.hardness,
            cur.roundness,
            cur.angle_deg,
            if cur.is_eraser {
                p.accent_hover
            } else {
                p.text_primary
            },
        );
        let text_clip = Rect::from_min_max(
            Pos2::new(thumb.right() + 4.0, rect.top()),
            Pos2::new(rect.right() - 16.0, rect.bottom()),
        );
        let galley = ui.painter().layout_no_wrap(
            cur.name.to_owned(),
            egui::TextStyle::Small.resolve(ui.style()),
            p.text_primary,
        );
        ui.painter().with_clip_rect(text_clip).galley(
            Pos2::new(text_clip.left(), rect.center().y - galley.size().y * 0.5),
            galley,
            p.text_primary,
        );
    }
    paint_svg_icon(
        ui.painter(),
        Rect::from_center_size(
            Pos2::new(rect.right() - 9.0, rect.center().y),
            Vec2::splat(10.0),
        ),
        PainterIcon::ChevronDown,
        p.text_secondary,
    );

    egui::Popup::menu(&resp)
        .id(popup_id)
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        .show(|ui| {
            ui.set_width(256.0);
            ui.set_max_width(256.0);
            Frame::NONE
                .inner_margin(Margin::symmetric(8, 8))
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 4.0;
                    ui.add_sized(
                        Vec2::new(240.0, 22.0),
                        egui::TextEdit::singleline(filter_text).hint_text(filter_hint),
                    );
                    let q = filter_text.trim().to_ascii_lowercase();
                    egui::ScrollArea::vertical()
                        .id_salt("brush_preset_list_scroll")
                        .max_height(260.0)
                        .auto_shrink([false, true])
                        .show(ui, |ui| {
                            ui.spacing_mut().item_spacing.y = 2.0;
                            for preset in presets {
                                if !q.is_empty() && !preset.name.to_ascii_lowercase().contains(&q) {
                                    continue;
                                }
                                let row_h = 28.0;
                                let (rr, rresp) =
                                    ui.allocate_exact_size(Vec2::new(240.0, row_h), Sense::click());
                                let selected = preset.id == active_id;
                                let rbg = if selected {
                                    p.bg_selected
                                } else if rresp.hovered() {
                                    p.bg_hover
                                } else {
                                    p.bg_surface
                                };
                                ui.painter().rect_filled(rr, CornerRadius::ZERO, rbg);
                                ui.painter().rect_stroke(
                                    rr,
                                    CornerRadius::ZERO,
                                    Stroke::new(1.0, if selected { p.accent } else { p.border }),
                                    StrokeKind::Inside,
                                );

                                let th = Rect::from_center_size(
                                    Pos2::new(rr.left() + 14.0, rr.center().y),
                                    Vec2::splat(20.0),
                                );
                                ui.painter()
                                    .rect_filled(th, CornerRadius::ZERO, p.bg_elevated);
                                paint_brush_tip_preview(
                                    ui.painter(),
                                    th,
                                    preset.is_square,
                                    preset.hardness,
                                    preset.roundness,
                                    preset.angle_deg,
                                    if preset.is_eraser {
                                        p.accent_hover
                                    } else {
                                        p.text_primary
                                    },
                                );

                                let name_g = ui.painter().layout_no_wrap(
                                    preset.name.to_owned(),
                                    egui::TextStyle::Body.resolve(ui.style()),
                                    p.text_primary,
                                );
                                ui.painter().galley(
                                    Pos2::new(
                                        th.right() + 8.0,
                                        rr.center().y - name_g.size().y * 0.5,
                                    ),
                                    name_g,
                                    p.text_primary,
                                );

                                let meta = format!("{}px · {}%", preset.size, preset.hardness);
                                let meta_g = ui.painter().layout_no_wrap(
                                    meta,
                                    egui::TextStyle::Small.resolve(ui.style()),
                                    p.text_muted,
                                );
                                ui.painter().galley(
                                    Pos2::new(
                                        rr.right() - 8.0 - meta_g.size().x,
                                        rr.center().y - meta_g.size().y * 0.5,
                                    ),
                                    meta_g,
                                    p.text_muted,
                                );

                                if rresp.clicked() {
                                    picked = Some(preset.id);
                                    ui.close();
                                }
                            }
                        });
                });
        });

    picked
}

/// Paint Patchy/Krita-style live Footprint Brush Outline + two-tone center `+` cross on the canvas.
#[allow(clippy::too_many_arguments)]
pub fn paint_brush_cursor_outline(
    painter: &Painter,
    center: Pos2,
    size_px: f32,
    zoom: f32,
    is_square: bool,
    roundness_pct: u8,
    angle_deg: f32,
    view_angle_deg: f32,
    eraser_mode: bool,
) {
    let radius = (size_px * zoom * 0.5).max(1.5);
    let rn = (roundness_pct as f32 / 100.0).clamp(0.1, 1.0);
    let total_rad = (angle_deg + view_angle_deg).to_radians();
    let (ca, sa) = (total_rad.cos(), total_rad.sin());

    let outer_col = if eraser_mode {
        Color32::from_rgb(220, 64, 92)
    } else {
        Color32::BLACK
    };
    let inner_col = Color32::WHITE;

    if is_square {
        let pts = [
            (-radius, -radius * rn),
            (radius, -radius * rn),
            (radius, radius * rn),
            (-radius, radius * rn),
        ]
        .map(|(x, y)| Pos2::new(center.x + x * ca - y * sa, center.y + x * sa + y * ca));
        painter.add(Shape::closed_line(
            pts.to_vec(),
            Stroke::new(2.0, outer_col),
        ));
        painter.add(Shape::closed_line(
            pts.to_vec(),
            Stroke::new(1.0, inner_col),
        ));
    } else if roundness_pct >= 98 {
        painter.circle_stroke(center, radius + 0.5, Stroke::new(1.5, outer_col));
        painter.circle_stroke(center, radius, Stroke::new(1.0, inner_col));
    } else {
        let segs = 36usize;
        let mut pts = Vec::with_capacity(segs);
        for i in 0..segs {
            let t = (i as f32 / segs as f32) * std::f32::consts::TAU;
            let x = t.cos() * radius;
            let y = t.sin() * radius * rn;
            pts.push(Pos2::new(
                center.x + x * ca - y * sa,
                center.y + x * sa + y * ca,
            ));
        }
        painter.add(Shape::closed_line(pts.clone(), Stroke::new(2.0, outer_col)));
        painter.add(Shape::closed_line(pts, Stroke::new(1.0, inner_col)));
    }

    // Two-tone center `+` cross (Patchy style: dark halo + crisp light core)
    let arm = 4.0;
    painter.line_segment(
        [
            Pos2::new(center.x - arm, center.y),
            Pos2::new(center.x + arm, center.y),
        ],
        Stroke::new(2.5, Color32::BLACK),
    );
    painter.line_segment(
        [
            Pos2::new(center.x, center.y - arm),
            Pos2::new(center.x, center.y + arm),
        ],
        Stroke::new(2.5, Color32::BLACK),
    );
    painter.line_segment(
        [
            Pos2::new(center.x - arm, center.y),
            Pos2::new(center.x + arm, center.y),
        ],
        Stroke::new(1.0, Color32::WHITE),
    );
    painter.line_segment(
        [
            Pos2::new(center.x, center.y - arm),
            Pos2::new(center.x, center.y + arm),
        ],
        Stroke::new(1.0, Color32::WHITE),
    );
}

/// Paint animated two-tone Marching Ants along document-space contour segments `(x0, y0, x1, y1)`.
pub fn paint_selection_marching_ants(
    painter: &Painter,
    tf: &CanvasViewTransform,
    segments: &[(i32, i32, i32, i32)],
    time_sec: f64,
) {
    if segments.is_empty() {
        return;
    }
    let dash_len = 5.0_f32;
    let phase = ((time_sec * 18.0) % (dash_len as f64 * 2.0)) as f32;

    for &(x0, y0, x1, y1) in segments {
        let a = tf.map_to_widget(Pos2::new(x0 as f32, y0 as f32));
        let b = tf.map_to_widget(Pos2::new(x1 as f32, y1 as f32));
        let v = b - a;
        let len = v.length();
        if len < 0.5 {
            continue;
        }
        // Solid black base line
        painter.line_segment([a, b], Stroke::new(1.0, Color32::BLACK));
        // Animated white dashes on top
        let dir = v / len;
        let mut d = -phase;
        while d < len {
            let s0 = d.max(0.0);
            let s1 = (d + dash_len).min(len);
            if s1 > s0 {
                painter.line_segment(
                    [a + dir * s0, a + dir * s1],
                    Stroke::new(1.0, Color32::WHITE),
                );
            }
            d += dash_len * 2.0;
        }
    }
}
