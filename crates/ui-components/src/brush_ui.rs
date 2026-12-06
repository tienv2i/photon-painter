//! Tier 2: Brush Preset Picker, Live Footprint Cursor Outline, and Animated Marching Ants
//! (0% `fw-*`, 0% `painter-core` dependencies).

use egui::{
    Color32, CornerRadius, Painter, Pos2, Rect, Sense, Shape, Stroke, StrokeKind, TextureId, Ui,
    Vec2,
};

use crate::canvas_view::CanvasViewTransform;
use crate::chrome::{sharp_popup_frame, sharp_text_input};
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
        .frame(sharp_popup_frame(ui.ctx()))
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        .show(|ui| {
            ui.set_width(244.0);
            ui.set_max_width(244.0);
            ui.spacing_mut().item_spacing.y = 4.0;
            sharp_text_input(ui, filter_text, filter_hint, Vec2::new(244.0, 22.0));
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
                            Pos2::new(th.right() + 8.0, rr.center().y - name_g.size().y * 0.5),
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

/// Paint semi-transparent reddish-coral mask stroke while painting Spot Healing.
pub fn paint_spot_healing_overlay_ui(
    painter: &Painter,
    tf: &CanvasViewTransform,
    points: &[[f32; 2]],
    brush_size: f32,
) {
    if points.is_empty() {
        return;
    }
    let color = Color32::from_rgba_unmultiplied(230, 72, 72, 95);
    let radius = (brush_size * 0.5 * tf.zoom() as f32).max(1.5);
    let mut widget_pts: Vec<Pos2> = Vec::with_capacity(points.len());
    for &[x, y] in points {
        let p = tf.map_to_widget(Pos2::new(x, y));
        if widget_pts
            .last()
            .is_none_or(|prev| prev.distance_sq(p) >= 0.25)
        {
            widget_pts.push(p);
        }
    }
    if widget_pts.len() <= 1 {
        let p = widget_pts
            .first()
            .copied()
            .unwrap_or_else(|| tf.map_to_widget(Pos2::new(points[0][0], points[0][1])));
        painter.circle_filled(p, radius, color);
    } else {
        painter.line(widget_pts, Stroke::new(radius * 2.0, color));
    }
}

/// Paint Clone Stamp source crosshair on the canvas.
pub fn paint_clone_source_overlay_ui(
    painter: &Painter,
    tf: &CanvasViewTransform,
    source_doc: [f32; 2],
    brush_size: f32,
) {
    let center = tf.map_to_widget(Pos2::new(source_doc[0], source_doc[1]));
    let r = (brush_size * 0.5 * tf.zoom() as f32).max(6.0);
    let arm = (r * 0.6).clamp(6.0, 14.0);
    let dark = Stroke::new(2.0, Color32::from_rgba_unmultiplied(0, 0, 0, 200));
    let light = Stroke::new(1.0, Color32::WHITE);
    painter.circle_stroke(center, r, dark);
    painter.circle_stroke(center, r, light);

    let cross = [
        [
            Pos2::new(center.x - arm, center.y),
            Pos2::new(center.x + arm, center.y),
        ],
        [
            Pos2::new(center.x, center.y - arm),
            Pos2::new(center.x, center.y + arm),
        ],
    ];
    for stroke in [dark, light] {
        for seg in cross {
            painter.line_segment(seg, stroke);
        }
    }
}

/// Pure Tier 2 props for [`paint_text_draft_overlay_ui`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct UiTextDraftOverlayProps {
    pub anchor_doc: Option<[f32; 2]>,
    /// Optional rasterized preview texture and its bitmap dimensions `(width, height)`.
    pub preview_bitmap: Option<(TextureId, u32, u32)>,
    pub origin_offset: [f32; 2],
    pub layout_size: [f32; 2],
    pub font_size: f32,
    pub rotation_rad: f32,
}

/// Paint live Text Tool preview texture and bounding box on the canvas, returning the
/// axis-aligned widget-space bounding rectangle when `anchor_doc` is present.
pub fn paint_text_draft_overlay_ui(
    painter: &Painter,
    tf: &CanvasViewTransform,
    props: UiTextDraftOverlayProps,
) -> Option<Rect> {
    let anchor = props.anchor_doc?;
    if let Some((tex_id, bw, bh)) = props.preview_bitmap
        && bw > 0
        && bh > 0
    {
        let ox = anchor[0] + props.origin_offset[0];
        let oy = anchor[1] + props.origin_offset[1];
        let w = bw as f32;
        let h = bh as f32;
        let tl = tf.map_to_widget(Pos2::new(ox, oy));
        let tr = tf.map_to_widget(Pos2::new(ox + w, oy));
        let br = tf.map_to_widget(Pos2::new(ox + w, oy + h));
        let bl = tf.map_to_widget(Pos2::new(ox, oy + h));

        let mut mesh = egui::epaint::Mesh::with_texture(tex_id);
        mesh.vertices = vec![
            egui::epaint::Vertex {
                pos: tl,
                uv: Pos2::new(0.0, 0.0),
                color: Color32::WHITE,
            },
            egui::epaint::Vertex {
                pos: tr,
                uv: Pos2::new(1.0, 0.0),
                color: Color32::WHITE,
            },
            egui::epaint::Vertex {
                pos: br,
                uv: Pos2::new(1.0, 1.0),
                color: Color32::WHITE,
            },
            egui::epaint::Vertex {
                pos: bl,
                uv: Pos2::new(0.0, 1.0),
                color: Color32::WHITE,
            },
        ];
        mesh.indices = vec![0, 1, 2, 0, 2, 3];
        painter.add(egui::Shape::mesh(mesh));
    }

    let box_w = props.layout_size[0].max(48.0);
    let box_h = props.layout_size[1].max((props.font_size * 1.25).max(24.0));
    let outline_stroke = Stroke::new(1.0, Color32::from_rgb(0x4d, 0x9c, 0xff));

    if props.rotation_rad.abs() > 1e-4 || !tf.axis_aligned() {
        let x0 = anchor[0];
        let y0 = anchor[1];
        let x1 = x0 + box_w;
        let y1 = y0 + box_h;
        let cx = x0 + box_w * 0.5;
        let cy = y0 + box_h * 0.5;
        let (sin, cos) = props.rotation_rad.sin_cos();
        let pts = [[x0, y0], [x1, y0], [x1, y1], [x0, y1]].map(|[px, py]| {
            let doc_pos = if props.rotation_rad.abs() > 1e-4 {
                let dx = px - cx;
                let dy = py - cy;
                Pos2::new(cx + dx * cos - dy * sin, cy + dx * sin + dy * cos)
            } else {
                Pos2::new(px, py)
            };
            tf.map_to_widget(doc_pos)
        });
        for i in 0..4 {
            painter.line_segment([pts[i], pts[(i + 1) % 4]], outline_stroke);
        }
        Some(Rect::from_points(&pts))
    } else {
        let b0 = tf.map_to_widget(Pos2::new(anchor[0], anchor[1]));
        let b1 = tf.map_to_widget(Pos2::new(anchor[0] + box_w, anchor[1] + box_h));
        let rect = Rect::from_two_pos(b0, b1);
        painter.rect_stroke(
            rect,
            CornerRadius::ZERO,
            outline_stroke,
            StrokeKind::Outside,
        );
        Some(rect)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_transform() -> CanvasViewTransform {
        CanvasViewTransform::new(1.5, Pos2::new(100.0, 80.0), 0.0, Vec2::new(800.0, 600.0))
    }

    #[test]
    fn spot_healing_overlay_ui_emits_dot_and_polyline_shapes() {
        let tf = test_transform();

        let empty_ctx = egui::Context::default();
        let mut empty_out = empty_ctx.run_ui(egui::RawInput::default(), |ui| {
            paint_spot_healing_overlay_ui(ui.painter(), &tf, &[], 24.0);
        });
        assert!(empty_out.shapes.is_empty());
        empty_out.textures_delta.clear();

        let dot_ctx = egui::Context::default();
        let mut dot_out = dot_ctx.run_ui(egui::RawInput::default(), |ui| {
            paint_spot_healing_overlay_ui(ui.painter(), &tf, &[[10.0, 20.0]], 24.0);
        });
        assert_eq!(dot_out.shapes.len(), 1);
        dot_out.textures_delta.clear();

        let line_ctx = egui::Context::default();
        let mut line_out = line_ctx.run_ui(egui::RawInput::default(), |ui| {
            paint_spot_healing_overlay_ui(
                ui.painter(),
                &tf,
                &[[10.0, 20.0], [10.05, 20.05], [30.0, 40.0], [60.0, 45.0]],
                24.0,
            );
        });
        assert_eq!(line_out.shapes.len(), 1);
        line_out.textures_delta.clear();
    }

    #[test]
    fn clone_source_overlay_ui_emits_two_tone_circle_and_crosshair() {
        let ctx = egui::Context::default();
        let tf = test_transform();

        let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
            paint_clone_source_overlay_ui(ui.painter(), &tf, [50.0, 60.0], 32.0);
        });
        // 2 circles (dark + light) + 4 crosshair segments (2 dark + 2 light) = 6 shapes
        assert_eq!(output.shapes.len(), 6);
        output.textures_delta.clear();
    }

    #[test]
    fn text_draft_overlay_ui_renders_axis_aligned_rotated_and_preview_bitmap() {
        let tf = test_transform();

        let none_ctx = egui::Context::default();
        let mut none_out = none_ctx.run_ui(egui::RawInput::default(), |ui| {
            let rect = paint_text_draft_overlay_ui(
                ui.painter(),
                &tf,
                UiTextDraftOverlayProps {
                    anchor_doc: None,
                    preview_bitmap: None,
                    origin_offset: [0.0, 0.0],
                    layout_size: [100.0, 40.0],
                    font_size: 24.0,
                    rotation_rad: 0.0,
                },
            );
            assert!(rect.is_none());
        });
        assert!(none_out.shapes.is_empty());
        none_out.textures_delta.clear();

        let upright_ctx = egui::Context::default();
        let mut upright_out = upright_ctx.run_ui(egui::RawInput::default(), |ui| {
            let rect = paint_text_draft_overlay_ui(
                ui.painter(),
                &tf,
                UiTextDraftOverlayProps {
                    anchor_doc: Some([20.0, 30.0]),
                    preview_bitmap: Some((TextureId::Managed(42), 80, 30)),
                    origin_offset: [-2.0, -4.0],
                    layout_size: [20.0, 10.0], // clamped to [48.0, 30.0]
                    font_size: 24.0,
                    rotation_rad: 0.0,
                },
            )
            .expect("expected bounding rect");
            assert!((rect.width() - 48.0 * 1.5).abs() < 1e-3);
            assert!((rect.height() - 30.0 * 1.5).abs() < 1e-3);
        });
        // preview image + rect stroke
        assert_eq!(upright_out.shapes.len(), 2);
        upright_out.textures_delta.clear();

        let rot_ctx = egui::Context::default();
        let mut rot_out = rot_ctx.run_ui(egui::RawInput::default(), |ui| {
            let rotated_rect = paint_text_draft_overlay_ui(
                ui.painter(),
                &tf,
                UiTextDraftOverlayProps {
                    anchor_doc: Some([20.0, 30.0]),
                    preview_bitmap: None,
                    origin_offset: [0.0, 0.0],
                    layout_size: [120.0, 40.0],
                    font_size: 24.0,
                    rotation_rad: 0.5,
                },
            );
            assert!(rotated_rect.is_some());
        });
        // 4 oriented edge segments
        assert_eq!(rot_out.shapes.len(), 4);
        rot_out.textures_delta.clear();

        // View-rotated canvas transform maps preview bitmap corners as an oriented 4-vertex mesh
        let view_rot_tf =
            CanvasViewTransform::new(1.5, Pos2::new(120.0, 90.0), 35.0, Vec2::new(800.0, 600.0));
        let view_rot_ctx = egui::Context::default();
        let mut view_rot_out = view_rot_ctx.run_ui(egui::RawInput::default(), |ui| {
            let rect = paint_text_draft_overlay_ui(
                ui.painter(),
                &view_rot_tf,
                UiTextDraftOverlayProps {
                    anchor_doc: Some([100.0, 80.0]),
                    preview_bitmap: Some((TextureId::Managed(99), 80, 40)),
                    origin_offset: [-4.0, -5.0],
                    layout_size: [72.0, 30.0],
                    font_size: 24.0,
                    rotation_rad: 0.0,
                },
            )
            .expect("expected view-rotated bounding rect");
            assert!(rect.width() > 40.0 && rect.height() > 40.0);
        });
        // 1 preview Mesh + 4 oriented outline segments
        assert_eq!(view_rot_out.shapes.len(), 5);
        match &view_rot_out.shapes[0].shape {
            egui::Shape::Mesh(mesh) => {
                assert_eq!(mesh.vertices.len(), 4);
                assert_eq!(mesh.indices, vec![0, 1, 2, 0, 2, 3]);
                let expected_tl = view_rot_tf.map_to_widget(Pos2::new(96.0, 75.0));
                let expected_tr = view_rot_tf.map_to_widget(Pos2::new(176.0, 75.0));
                assert!((mesh.vertices[0].pos - expected_tl).length() < 1e-3);
                assert!((mesh.vertices[1].pos - expected_tr).length() < 1e-3);
                // Top edge is rotated (not horizontal in widget space)
                assert!((mesh.vertices[1].pos.y - mesh.vertices[0].pos.y).abs() > 10.0);
            }
            other => panic!("expected textured Mesh shape, got {other:?}"),
        }
        view_rot_out.textures_delta.clear();
    }
}
