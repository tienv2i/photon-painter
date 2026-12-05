//! Tier 2: Gradient Ramp Editor, Krita Quick Brush/Color HUDs, and Vector Node Overlay
//! (0% `fw-*`, 0% `painter-core` dependencies).

use std::hash::{DefaultHasher, Hasher};

use egui::{
    Color32, CornerRadius, FontId, Mesh, Painter, PointerButton, Pos2, Rect, Sense, Shape, Stroke,
    StrokeKind, Ui, Vec2, epaint::Vertex,
};

use crate::theme::sharp_palette;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct UiGradientStop {
    pub pos: f32,
    pub color: [u8; 3],
    pub alpha: f32,
}

const RAMP_BAR_HEIGHT: f32 = 22.0;
const RAMP_MARKER_STRIP_HEIGHT: f32 = 14.0;
const RAMP_SAMPLE_STRIPS: usize = 64;
const STOP_HIT_RADIUS_PX: f32 = 9.0;

/// Sample multi-stop gradient `(rgb, alpha)` at normalized position `t` in `0.0..=1.0`.
pub fn sample_gradient(stops: &[UiGradientStop], t: f32) -> ([u8; 3], f32) {
    if stops.is_empty() {
        return ([0, 0, 0], 1.0);
    }
    let t = t.clamp(0.0, 1.0);
    let mut left: Option<UiGradientStop> = None;
    let mut right: Option<UiGradientStop> = None;

    for &s in stops {
        if s.pos <= t && left.is_none_or(|cur| s.pos >= cur.pos) {
            left = Some(s);
        }
        if s.pos >= t && right.is_none_or(|cur| s.pos <= cur.pos) {
            right = Some(s);
        }
    }

    match (left, right) {
        (None, Some(r)) => (r.color, r.alpha.clamp(0.0, 1.0)),
        (Some(l), None) => (l.color, l.alpha.clamp(0.0, 1.0)),
        (Some(l), Some(r)) => {
            let span = r.pos - l.pos;
            if span <= 1e-6 {
                return (l.color, l.alpha.clamp(0.0, 1.0));
            }
            let f = ((t - l.pos) / span).clamp(0.0, 1.0);
            let lerp_u8 = |a: u8, b: u8| -> u8 {
                (a as f32 + (b as f32 - a as f32) * f)
                    .round()
                    .clamp(0.0, 255.0) as u8
            };
            let rgb = [
                lerp_u8(l.color[0], r.color[0]),
                lerp_u8(l.color[1], r.color[1]),
                lerp_u8(l.color[2], r.color[2]),
            ];
            let alpha = (l.alpha + (r.alpha - l.alpha) * f).clamp(0.0, 1.0);
            (rgb, alpha)
        }
        (None, None) => ([0, 0, 0], 1.0),
    }
}

fn sort_stops_tracking(stops: &mut Vec<UiGradientStop>, tracked_idx: usize) -> usize {
    if stops.is_empty() {
        return 0;
    }
    let mut indexed: Vec<(usize, UiGradientStop)> = stops.iter().copied().enumerate().collect();
    indexed.sort_by(|a, b| a.1.pos.total_cmp(&b.1.pos).then_with(|| a.0.cmp(&b.0)));
    let mut new_tracked = 0;
    stops.clear();
    for (new_i, (orig_i, stop)) in indexed.into_iter().enumerate() {
        if orig_i == tracked_idx {
            new_tracked = new_i;
        }
        stops.push(stop);
    }
    new_tracked
}

fn insert_gradient_stop(stops: &mut Vec<UiGradientStop>, pos: f32) -> usize {
    let pos = pos.clamp(0.0, 1.0);
    let (color, alpha) = sample_gradient(stops, pos);
    stops.push(UiGradientStop { pos, color, alpha });
    let inserted_orig_idx = stops.len() - 1;
    sort_stops_tracking(stops, inserted_orig_idx)
}

fn nearest_stop_idx(
    stops: &[UiGradientStop],
    bar_inner: Rect,
    ptr_x: f32,
    max_dist: f32,
) -> Option<usize> {
    let w = bar_inner.width().max(1.0);
    stops
        .iter()
        .enumerate()
        .filter_map(|(i, s)| {
            let sx = bar_inner.left() + s.pos.clamp(0.0, 1.0) * w;
            let d = (sx - ptr_x).abs();
            (d <= max_dist).then_some((i, d))
        })
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(i, _)| i)
}

fn paint_checkerboard(painter: &Painter, rect: Rect) {
    let clipped = painter.with_clip_rect(rect);
    let cell = 5.0_f32;
    let light = Color32::from_gray(196);
    let dark = Color32::from_gray(136);
    clipped.rect_filled(rect, CornerRadius::ZERO, light);
    let cols = (rect.width() / cell).ceil() as usize;
    let rows = (rect.height() / cell).ceil() as usize;
    for r in 0..rows {
        for c in 0..cols {
            if (r + c) % 2 == 1 {
                let cr = Rect::from_min_size(
                    Pos2::new(rect.left() + c as f32 * cell, rect.top() + r as f32 * cell),
                    Vec2::splat(cell),
                );
                clipped.rect_filled(cr, CornerRadius::ZERO, dark);
            }
        }
    }
}

fn paint_stop_marker(painter: &Painter, x: f32, top_y: f32, fill: Color32, border: Stroke) {
    // Sharp 9x11 pentagonal marker pointing up toward the ramp bar
    let half_w = 4.5_f32;
    let shoulder_y = top_y + 4.0;
    let bottom_y = top_y + 11.0;
    let pts = vec![
        Pos2::new(x, top_y),
        Pos2::new(x + half_w, shoulder_y),
        Pos2::new(x + half_w, bottom_y),
        Pos2::new(x - half_w, bottom_y),
        Pos2::new(x - half_w, shoulder_y),
    ];
    painter.add(Shape::convex_polygon(pts, fill, border));
}

/// Interactive multi-stop gradient ramp bar with click-to-insert and draggable/removable stop markers.
///
/// Returns `true` if `stops` was modified (stop added, moved, or deleted).
pub fn gradient_ramp_editor(
    ui: &mut Ui,
    id_salt: impl std::hash::Hash,
    stops: &mut Vec<UiGradientStop>,
    selected_idx: &mut usize,
) -> bool {
    let p = sharp_palette(ui.ctx());
    let mut changed = false;

    if !stops.is_empty() {
        *selected_idx = (*selected_idx).min(stops.len() - 1);
    } else {
        *selected_idx = 0;
    }

    let width = if ui.layout().main_dir().is_horizontal() {
        ui.available_width().clamp(120.0, 220.0)
    } else {
        ui.available_width().max(120.0)
    };

    let mut hasher = DefaultHasher::new();
    id_salt.hash(&mut hasher);
    let drag_state_id = ui.scope_id().with(hasher.finish()).with("grad_drag_idx");

    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing = Vec2::new(0.0, 1.0);
        ui.set_width(width);

        // 1. Horizontal ramp bar (22px)
        let (bar_rect, bar_resp) =
            ui.allocate_exact_size(Vec2::new(width, RAMP_BAR_HEIGHT), Sense::click());
        let bar_inner = bar_rect.shrink(1.0);

        if bar_resp.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::Crosshair);
        }
        if bar_resp.clicked()
            && let Some(ptr) = bar_resp.interact_pointer_pos()
        {
            let pos = ((ptr.x - bar_inner.left()) / bar_inner.width().max(1.0)).clamp(0.0, 1.0);
            *selected_idx = insert_gradient_stop(stops, pos);
            changed = true;
        }

        {
            let painter = ui.painter();
            paint_checkerboard(painter, bar_inner);
            if !stops.is_empty() {
                let inner_w = bar_inner.width().max(1.0);
                for i in 0..RAMP_SAMPLE_STRIPS {
                    let t = (i as f32 + 0.5) / RAMP_SAMPLE_STRIPS as f32;
                    let (rgb, alpha) = sample_gradient(stops, t);
                    let x0 = bar_inner.left() + (i as f32 / RAMP_SAMPLE_STRIPS as f32) * inner_w;
                    let x1 =
                        bar_inner.left() + ((i + 1) as f32 / RAMP_SAMPLE_STRIPS as f32) * inner_w;
                    let strip = Rect::from_min_max(
                        Pos2::new(x0, bar_inner.top()),
                        Pos2::new(x1, bar_inner.bottom()),
                    );
                    let col = Color32::from_rgba_unmultiplied(
                        rgb[0],
                        rgb[1],
                        rgb[2],
                        (alpha.clamp(0.0, 1.0) * 255.0).round() as u8,
                    );
                    painter.rect_filled(strip, CornerRadius::ZERO, col);
                }
            }
            painter.rect_stroke(
                bar_rect,
                CornerRadius::ZERO,
                Stroke::new(1.0, p.border),
                StrokeKind::Inside,
            );
        }

        // 2. Stop marker strip (14px)
        let (strip_rect, strip_resp) = ui.allocate_exact_size(
            Vec2::new(width, RAMP_MARKER_STRIP_HEIGHT),
            Sense::click_and_drag(),
        );

        let mut active_drag = ui
            .data_mut(|d| d.get_temp::<Option<usize>>(drag_state_id))
            .flatten();

        if strip_resp.secondary_clicked()
            && stops.len() > 2
            && let Some(ptr) = strip_resp.interact_pointer_pos()
            && let Some(rm_idx) = nearest_stop_idx(stops, bar_inner, ptr.x, STOP_HIT_RADIUS_PX)
        {
            stops.remove(rm_idx);
            if *selected_idx >= stops.len() {
                *selected_idx = stops.len() - 1;
            } else if rm_idx < *selected_idx {
                *selected_idx -= 1;
            }
            active_drag = None;
            changed = true;
        }

        let primary_down = ui.input(|i| i.pointer.primary_down());
        if primary_down
            && active_drag.is_none()
            && (strip_resp.is_pointer_button_down_on()
                || strip_resp.clicked_by(PointerButton::Primary))
            && let Some(ptr) = strip_resp.interact_pointer_pos()
            && let Some(hit_idx) = nearest_stop_idx(stops, bar_inner, ptr.x, STOP_HIT_RADIUS_PX)
        {
            *selected_idx = hit_idx;
            active_drag = Some(hit_idx);
        }

        if primary_down
            && let Some(drag_idx) = active_drag
            && drag_idx < stops.len()
            && strip_resp.dragged_by(PointerButton::Primary)
            && let Some(ptr) = strip_resp.interact_pointer_pos()
        {
            let new_pos = ((ptr.x - bar_inner.left()) / bar_inner.width().max(1.0)).clamp(0.0, 1.0);
            if (stops[drag_idx].pos - new_pos).abs() > 1e-5 {
                stops[drag_idx].pos = new_pos;
                let new_idx = sort_stops_tracking(stops, drag_idx);
                *selected_idx = new_idx;
                active_drag = Some(new_idx);
                changed = true;
            }
        }

        if active_drag.is_some()
            || strip_resp
                .hover_pos()
                .and_then(|pos| nearest_stop_idx(stops, bar_inner, pos.x, STOP_HIT_RADIUS_PX))
                .is_some()
        {
            ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
        }

        if !primary_down {
            active_drag = None;
        }
        ui.data_mut(|d| d.insert_temp(drag_state_id, active_drag));

        // Paint markers (draw unselected first, selected last so it stays crisp on top)
        let painter = ui.painter();
        let marker_top = strip_rect.top() + 1.5;
        let inner_w = bar_inner.width().max(1.0);
        for (i, stop) in stops.iter().enumerate() {
            if i == *selected_idx {
                continue;
            }
            let x = bar_inner.left() + stop.pos.clamp(0.0, 1.0) * inner_w;
            let fill = Color32::from_rgb(stop.color[0], stop.color[1], stop.color[2]);
            paint_stop_marker(
                painter,
                x,
                marker_top,
                fill,
                Stroke::new(1.0, p.border_strong),
            );
        }
        if let Some(stop) = stops.get(*selected_idx) {
            let x = bar_inner.left() + stop.pos.clamp(0.0, 1.0) * inner_w;
            let fill = Color32::from_rgb(stop.color[0], stop.color[1], stop.color[2]);
            paint_stop_marker(painter, x, marker_top, fill, Stroke::new(1.5, p.accent));
        }
    });

    changed
}

fn paint_semicircle_band(
    painter: &Painter,
    center: Pos2,
    inner_r: f32,
    outer_r: f32,
    start_angle: f32,
    end_angle: f32,
    color: Color32,
) {
    const SEGS: usize = 32;
    let mut mesh = Mesh::default();
    let uv = Pos2::ZERO;
    for i in 0..=SEGS {
        let t = i as f32 / SEGS as f32;
        let angle = start_angle + (end_angle - start_angle) * t;
        let (sa, ca) = angle.sin_cos();
        let inner_pos = Pos2::new(center.x + ca * inner_r, center.y + sa * inner_r);
        let outer_pos = Pos2::new(center.x + ca * outer_r, center.y + sa * outer_r);
        mesh.vertices.push(Vertex {
            pos: inner_pos,
            uv,
            color,
        });
        mesh.vertices.push(Vertex {
            pos: outer_pos,
            uv,
            color,
        });
    }
    for i in 0..SEGS {
        let base = (i * 2) as u32;
        mesh.indices
            .extend_from_slice(&[base, base + 1, base + 3, base, base + 3, base + 2]);
    }
    painter.add(Shape::mesh(mesh));
}

/// Paint Krita/Photoshop-style 2-half eyedropper comparison ring around `center`.
///
/// Top semicircle shows `sampled_rgb`; bottom semicircle shows `current_fg_rgb`.
pub fn paint_eyedropper_ring(
    painter: &Painter,
    center: Pos2,
    sampled_rgb: [u8; 3],
    current_fg_rgb: [u8; 3],
) {
    let inner_r = 22.0_f32;
    let outer_r = 32.0_f32;

    let sampled_col = Color32::from_rgb(sampled_rgb[0], sampled_rgb[1], sampled_rgb[2]);
    let fg_col = Color32::from_rgb(current_fg_rgb[0], current_fg_rgb[1], current_fg_rgb[2]);

    // Top half (angle PI..TAU in screen coords where -Y is up)
    paint_semicircle_band(
        painter,
        center,
        inner_r,
        outer_r,
        std::f32::consts::PI,
        std::f32::consts::TAU,
        sampled_col,
    );
    // Bottom half (angle 0..PI)
    paint_semicircle_band(
        painter,
        center,
        inner_r,
        outer_r,
        0.0,
        std::f32::consts::PI,
        fg_col,
    );

    // Crisp 1px dark + light outer & inner strokes
    let dark = Color32::from_rgba_unmultiplied(0, 0, 0, 220);
    let light = Color32::from_rgba_unmultiplied(255, 255, 255, 220);
    painter.circle_stroke(center, outer_r + 0.5, Stroke::new(1.0, dark));
    painter.circle_stroke(center, outer_r - 0.5, Stroke::new(1.0, light));
    painter.circle_stroke(center, inner_r - 0.5, Stroke::new(1.0, dark));
    painter.circle_stroke(center, inner_r + 0.5, Stroke::new(1.0, light));

    // Tiny 1px crosshair at center
    let arm = 4.0_f32;
    painter.line_segment(
        [
            Pos2::new(center.x - arm, center.y),
            Pos2::new(center.x + arm, center.y),
        ],
        Stroke::new(2.0, dark),
    );
    painter.line_segment(
        [
            Pos2::new(center.x, center.y - arm),
            Pos2::new(center.x, center.y + arm),
        ],
        Stroke::new(2.0, dark),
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

/// Paint Krita-style Shift+Drag live brush size HUD circle and sharp pixel-size badge.
pub fn paint_brush_size_hud(
    painter: &Painter,
    center: Pos2,
    radius_screen_px: f32,
    size_doc_px: f32,
) {
    let r = radius_screen_px.max(2.0);
    painter.circle_stroke(
        center,
        r + 0.5,
        Stroke::new(1.5, Color32::from_rgba_unmultiplied(0, 0, 0, 220)),
    );
    painter.circle_stroke(center, r, Stroke::new(1.0, Color32::WHITE));

    let label = format!("{size_doc_px:.0} px");
    let galley = painter.layout_no_wrap(label, FontId::proportional(11.0), Color32::WHITE);
    let badge_size = galley.size() + Vec2::new(10.0, 6.0);
    let badge_rect = Rect::from_center_size(
        Pos2::new(center.x, center.y - r - badge_size.y * 0.5 - 6.0),
        badge_size,
    );
    painter.rect_filled(
        badge_rect,
        CornerRadius::ZERO,
        Color32::from_rgba_unmultiplied(22, 24, 28, 232),
    );
    painter.rect_stroke(
        badge_rect,
        CornerRadius::ZERO,
        Stroke::new(1.0, Color32::from_rgb(84, 90, 102)),
        StrokeKind::Inside,
    );
    painter.galley(
        badge_rect.center() - galley.size() * 0.5,
        galley,
        Color32::WHITE,
    );
}

/// Paint Bezier vector path nodes & tangent handles in screen space.
///
/// `nodes[i]` is `([pos, handle_in, handle_out], smooth)`.
pub fn paint_vector_nodes_overlay(
    painter: &Painter,
    nodes: &[([Pos2; 3], bool)],
    closed: bool,
    selected_node: Option<usize>,
) {
    if nodes.is_empty() {
        return;
    }
    let accent = Color32::from_rgb(64, 156, 255);
    let guide_col = Color32::from_rgba_unmultiplied(64, 156, 255, 130);
    let handle_stroke = Color32::from_rgba_unmultiplied(255, 255, 255, 220);

    if nodes.len() >= 2 {
        let pts: Vec<Pos2> = nodes.iter().map(|([pos, _, _], _)| *pos).collect();
        if closed && nodes.len() >= 3 {
            painter.add(Shape::closed_line(pts, Stroke::new(1.0, guide_col)));
        } else {
            painter.add(Shape::line(pts, Stroke::new(1.0, guide_col)));
        }
    }

    for (i, &([pos, handle_in, handle_out], _smooth)) in nodes.iter().enumerate() {
        for handle in [handle_in, handle_out] {
            if pos.distance(handle) > 1.5 {
                painter.line_segment([pos, handle], Stroke::new(1.0, accent));
                painter.circle_filled(handle, 3.5, accent);
                painter.circle_stroke(handle, 3.5, Stroke::new(1.0, handle_stroke));
            }
        }

        let node_rect = Rect::from_center_size(pos, Vec2::splat(7.0));
        if Some(i) == selected_node {
            painter.rect_filled(node_rect, CornerRadius::ZERO, accent);
            painter.rect_stroke(
                node_rect,
                CornerRadius::ZERO,
                Stroke::new(1.0, Color32::WHITE),
                StrokeKind::Inside,
            );
        } else {
            painter.rect_filled(node_rect, CornerRadius::ZERO, Color32::WHITE);
            painter.rect_stroke(
                node_rect,
                CornerRadius::ZERO,
                Stroke::new(1.0, accent),
                StrokeKind::Inside,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gradient_stop_interpolation_samples_rgb_and_alpha() {
        let stops = vec![
            UiGradientStop {
                pos: 0.0,
                color: [0, 0, 0],
                alpha: 1.0,
            },
            UiGradientStop {
                pos: 0.5,
                color: [200, 100, 0],
                alpha: 0.5,
            },
            UiGradientStop {
                pos: 1.0,
                color: [255, 200, 100],
                alpha: 0.0,
            },
        ];

        assert_eq!(sample_gradient(&stops, -0.2), ([0, 0, 0], 1.0));
        assert_eq!(sample_gradient(&stops, 1.5), ([255, 200, 100], 0.0));

        let (rgb_mid1, a_mid1) = sample_gradient(&stops, 0.25);
        assert_eq!(rgb_mid1, [100, 50, 0]);
        assert!((a_mid1 - 0.75).abs() < 1e-5);

        let (rgb_mid2, a_mid2) = sample_gradient(&stops, 0.75);
        assert_eq!(rgb_mid2, [228, 150, 50]);
        assert!((a_mid2 - 0.25).abs() < 1e-5);
    }

    #[test]
    fn gradient_stop_insertion_and_sorting_tracks_indices() {
        let mut stops = vec![
            UiGradientStop {
                pos: 1.0,
                color: [255, 255, 255],
                alpha: 0.0,
            },
            UiGradientStop {
                pos: 0.0,
                color: [0, 0, 0],
                alpha: 1.0,
            },
        ];

        let inserted_idx = insert_gradient_stop(&mut stops, 0.5);
        assert_eq!(inserted_idx, 1);
        assert_eq!(stops.len(), 3);
        assert!((stops[0].pos - 0.0).abs() < 1e-6);
        assert!((stops[1].pos - 0.5).abs() < 1e-6);
        assert!((stops[2].pos - 1.0).abs() < 1e-6);
        assert_eq!(stops[1].color, [128, 128, 128]);
        assert!((stops[1].alpha - 0.5).abs() < 1e-5);

        // Move middle stop past the end stop and verify tracked index updates after sort
        stops[1].pos = 0.25;
        let idx_after_left = sort_stops_tracking(&mut stops, 1);
        assert_eq!(idx_after_left, 1);

        stops[0].pos = 0.8;
        let idx_after_right = sort_stops_tracking(&mut stops, 0);
        assert_eq!(idx_after_right, 1);
        assert!((stops[0].pos - 0.25).abs() < 1e-6);
        assert!((stops[1].pos - 0.8).abs() < 1e-6);
        assert!((stops[2].pos - 1.0).abs() < 1e-6);
    }
}
