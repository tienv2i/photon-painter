//! Sharp studio UI widgets for Filter & Adjustments dialogs:
//! - Target scope bar (`Active Layer` | `All Layers` | `Selection` + `Clip to Selection` + status)
//! - Interactive Levels histogram + Input/Output triangular handle tracks
//! - Interactive Curves graph with background histogram, LUT polyline, and 7×7 square handles

use egui::{
    Color32, CornerRadius, Mesh, Painter, Pos2, Rect, RichText, Sense, Shape, Stroke, StrokeKind,
    Ui, Vec2, epaint::Vertex,
};

use crate::button::sharp_segmented_control;
use crate::chrome::{sharp_dropdown, sharp_inline_slider_row, sharp_scrubber};
use crate::dialog::{setting_row, sharp_checkbox};
use crate::gradient_ui::{UiGradientStop, paint_gradient_swatch};
use crate::i18n::Strings;
use crate::theme::sharp_palette;

const HISTOGRAM_HEIGHT: f32 = 110.0;
const LEVELS_MARKER_TRACK_HEIGHT: f32 = 16.0;
const LEVELS_OUTPUT_BAR_HEIGHT: f32 = 14.0;
const CURVES_GRAPH_HEIGHT: f32 = 190.0;
const CURVES_HANDLE_SIZE: f32 = 7.0;
const CURVES_HIT_RADIUS: f32 = 10.0;
const GAMMA_MIN: f32 = 0.1;
const GAMMA_MAX: f32 = 10.0;
const CURVE_POINT_MIN_DX: f32 = 0.005;

/// Target scope for Filter & Adjustments operations.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UiApplyTarget {
    ActiveLayer,
    AllLayers,
    SelectionMask,
}

/// Active color channel selector for Levels & Curves.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UiChannelTarget {
    Rgb,
    Red,
    Green,
    Blue,
}

/// Localized labels for [`apply_target_bar`].
#[derive(Debug, Clone, Copy)]
pub struct ApplyTargetLabels<'a> {
    pub apply_to: &'a str,
    pub active_layer: &'a str,
    pub all_layers: &'a str,
    pub selection_mask: &'a str,
    pub clip_to_selection: &'a str,
}

/// Compact 1-row target scope bar (`Apply to` + segmented control + optional `Clip to Selection`)
/// plus a 1-line summary / block reason underneath.
///
/// Returns `true` if `target` or `clip_to_selection` changed.
#[allow(clippy::too_many_arguments)]
pub fn apply_target_bar(
    ui: &mut Ui,
    target: &mut UiApplyTarget,
    clip_to_selection: &mut bool,
    has_selection: bool,
    allow_selection_target: bool,
    target_summary: &str,
    is_blocked: bool,
    labels: &ApplyTargetLabels<'_>,
) -> bool {
    let p = sharp_palette(ui.ctx());
    let mut changed = false;

    let show_selection_tab = allow_selection_target && has_selection;
    let show_clip_checkbox = has_selection && *target != UiApplyTarget::SelectionMask;

    let font_id = egui::TextStyle::Body.resolve(ui.style());
    let clip_reserved = if show_clip_checkbox {
        let clip_galley = ui.painter().layout_no_wrap(
            labels.clip_to_selection.to_owned(),
            font_id,
            p.text_primary,
        );
        // checkbox box (15) + gap (7) + text + item spacing (10)
        15.0 + 7.0 + clip_galley.size().x + 10.0
    } else {
        0.0
    };

    ui.horizontal(|ui| {
        ui.label(RichText::new(labels.apply_to).color(p.text_secondary));
        let seg_w = (ui.available_width() - clip_reserved).max(150.0);
        ui.allocate_ui(Vec2::new(seg_w, 22.0), |ui| {
            ui.set_width(seg_w);
            if show_selection_tab {
                let options = [
                    (UiApplyTarget::ActiveLayer, labels.active_layer),
                    (UiApplyTarget::AllLayers, labels.all_layers),
                    (UiApplyTarget::SelectionMask, labels.selection_mask),
                ];
                if sharp_segmented_control(ui, target, &options, 22.0) {
                    changed = true;
                }
            } else {
                let options = [
                    (UiApplyTarget::ActiveLayer, labels.active_layer),
                    (UiApplyTarget::AllLayers, labels.all_layers),
                ];
                if sharp_segmented_control(ui, target, &options, 22.0) {
                    changed = true;
                }
            }
        });

        if show_clip_checkbox
            && sharp_checkbox(ui, clip_to_selection, labels.clip_to_selection).changed()
        {
            changed = true;
        }
    });

    if !target_summary.is_empty() {
        let summary_color = if is_blocked { p.danger } else { p.text_muted };
        ui.label(RichText::new(target_summary).small().color(summary_color));
    }

    changed
}

/// Interactive Levels histogram widget with Input Levels (`in_black`, `gamma`, `in_white`)
/// and Output Levels (`out_black`, `out_white`) triangular handles.
///
/// Returns `true` if any parameter changed.
pub fn levels_histogram_widget(
    ui: &mut Ui,
    hist_bins: &[u32; 256],
    in_black: &mut u8,
    gamma: &mut f32,
    in_white: &mut u8,
    out_black: &mut u8,
    out_white: &mut u8,
) -> bool {
    let p = sharp_palette(ui.ctx());
    let mut changed = false;

    let width = ui.available_width().max(160.0);
    let (hist_rect, _) = ui.allocate_exact_size(Vec2::new(width, HISTOGRAM_HEIGHT), Sense::hover());
    let hist_inner = hist_rect.shrink(1.0);

    {
        let painter = ui.painter();
        painter.rect_filled(hist_rect, CornerRadius::ZERO, p.bg_app);
        paint_quarter_grid(painter, hist_inner, p.border, false);
        paint_histogram_bars(
            &painter.with_clip_rect(hist_inner),
            hist_inner,
            hist_bins,
            p.text_secondary,
        );
        painter.rect_stroke(
            hist_rect,
            CornerRadius::ZERO,
            Stroke::new(1.0, p.border_strong),
            StrokeKind::Inside,
        );
    }

    // Input levels track (in_black, gamma, in_white)
    ui.add_space(2.0);
    let (in_track_rect, in_resp) = ui.allocate_exact_size(
        Vec2::new(width, LEVELS_MARKER_TRACK_HEIGHT),
        Sense::click_and_drag(),
    );
    let in_inner = in_track_rect.shrink2(Vec2::new(1.0, 0.0));

    let prev_in_b = *in_black;
    let prev_gamma = *gamma;
    let prev_in_w = *in_white;

    let b_x = u8_to_x(*in_black, in_inner);
    let w_x = u8_to_x(*in_white, in_inner);
    let g_x = gamma_to_x(*in_black, *in_white, *gamma, in_inner);

    let in_active_id = in_resp.id.with("active_in");
    let mut active_in = ui
        .data_mut(|d| d.get_temp::<Option<u8>>(in_active_id))
        .flatten();

    let pointer_down = ui.input(|i| i.pointer.primary_down());
    if (in_resp.is_pointer_button_down_on() || in_resp.clicked())
        && active_in.is_none()
        && let Some(pos) = in_resp.interact_pointer_pos()
    {
        active_in = Some(nearest_handle(&[b_x, g_x, w_x], pos.x) as u8);
    }

    if let Some(handle) = active_in
        && (in_resp.dragged() || in_resp.is_pointer_button_down_on() || in_resp.clicked())
        && let Some(pos) = in_resp.interact_pointer_pos()
    {
        match handle {
            0 => {
                let max_b = (*in_white).saturating_sub(2);
                *in_black = x_to_u8(pos.x, in_inner).min(max_b);
            }
            1 => {
                *gamma = x_to_gamma(pos.x, *in_black, *in_white, in_inner);
            }
            _ => {
                let min_w = (*in_black).saturating_add(2);
                *in_white = x_to_u8(pos.x, in_inner).max(min_w);
            }
        }
    }

    if !pointer_down {
        active_in = None;
    }
    ui.data_mut(|d| d.insert_temp(in_active_id, active_in));

    if *in_black != prev_in_b || (*gamma - prev_gamma).abs() > 1e-4 || *in_white != prev_in_w {
        changed = true;
    }

    // Recompute marker positions after possible drag update
    let b_x = u8_to_x(*in_black, in_inner);
    let w_x = u8_to_x(*in_white, in_inner);
    let g_x = gamma_to_x(*in_black, *in_white, *gamma, in_inner);

    {
        let painter = ui.painter();
        painter.line_segment(
            [in_inner.left_top(), in_inner.right_top()],
            Stroke::new(1.0, p.border_strong),
        );
        paint_triangle_marker(
            painter,
            b_x,
            in_inner.top(),
            Color32::from_gray(24),
            if active_in == Some(0) {
                p.accent
            } else {
                p.border_strong
            },
        );
        paint_triangle_marker(
            painter,
            g_x,
            in_inner.top(),
            Color32::from_gray(136),
            if active_in == Some(1) {
                p.accent
            } else {
                p.border_strong
            },
        );
        paint_triangle_marker(
            painter,
            w_x,
            in_inner.top(),
            Color32::from_gray(242),
            if active_in == Some(2) {
                p.accent
            } else {
                p.border_strong
            },
        );
    }

    // Output levels gradient bar + markers
    ui.add_space(6.0);
    let (out_bar_rect, _) =
        ui.allocate_exact_size(Vec2::new(width, LEVELS_OUTPUT_BAR_HEIGHT), Sense::hover());
    paint_horizontal_gradient_rect(ui.painter(), out_bar_rect, Color32::BLACK, Color32::WHITE);
    ui.painter().rect_stroke(
        out_bar_rect,
        CornerRadius::ZERO,
        Stroke::new(1.0, p.border_strong),
        StrokeKind::Inside,
    );

    ui.add_space(2.0);
    let (out_track_rect, out_resp) = ui.allocate_exact_size(
        Vec2::new(width, LEVELS_MARKER_TRACK_HEIGHT),
        Sense::click_and_drag(),
    );
    let out_inner = out_track_rect.shrink2(Vec2::new(1.0, 0.0));

    let prev_out_b = *out_black;
    let prev_out_w = *out_white;

    let ob_x = u8_to_x(*out_black, out_inner);
    let ow_x = u8_to_x(*out_white, out_inner);

    let out_active_id = out_resp.id.with("active_out");
    let mut active_out = ui
        .data_mut(|d| d.get_temp::<Option<u8>>(out_active_id))
        .flatten();

    if (out_resp.is_pointer_button_down_on() || out_resp.clicked())
        && active_out.is_none()
        && let Some(pos) = out_resp.interact_pointer_pos()
    {
        active_out = Some(nearest_handle(&[ob_x, ow_x], pos.x) as u8);
    }

    if let Some(handle) = active_out
        && (out_resp.dragged() || out_resp.is_pointer_button_down_on() || out_resp.clicked())
        && let Some(pos) = out_resp.interact_pointer_pos()
    {
        let val = x_to_u8(pos.x, out_inner);
        if handle == 0 {
            *out_black = val;
        } else {
            *out_white = val;
        }
    }

    if !pointer_down {
        active_out = None;
    }
    ui.data_mut(|d| d.insert_temp(out_active_id, active_out));

    if *out_black != prev_out_b || *out_white != prev_out_w {
        changed = true;
    }

    let ob_x = u8_to_x(*out_black, out_inner);
    let ow_x = u8_to_x(*out_white, out_inner);
    {
        let painter = ui.painter();
        paint_triangle_marker(
            painter,
            ob_x,
            out_inner.top(),
            Color32::from_gray(24),
            if active_out == Some(0) {
                p.accent
            } else {
                p.border_strong
            },
        );
        paint_triangle_marker(
            painter,
            ow_x,
            out_inner.top(),
            Color32::from_gray(242),
            if active_out == Some(1) {
                p.accent
            } else {
                p.border_strong
            },
        );
    }

    changed
}

/// Interactive Curves editor widget with 4×4 grid, diagonal identity guide, faint histogram,
/// 256-entry LUT polyline preview, and sharp 7×7 square control-point handles.
///
/// - Left-click empty space: inserts a new point `(x, y)` clamped `0..1` sorted by `x`.
/// - Drag handle: moves point (endpoints stay at `x = 0.0` / `x = 1.0`, interior points keep `x` order).
/// - Right-click interior handle: deletes it (preserving at least 2 endpoints).
///
/// Returns `true` if `points` changed.
pub fn curves_editor_widget(
    ui: &mut Ui,
    hist_bins: &[u32; 256],
    points: &mut Vec<(f32, f32)>,
    lut_preview: &[u8; 256],
) -> bool {
    let p = sharp_palette(ui.ctx());
    let mut changed = false;

    let width = ui.available_width().max(160.0);
    let (graph_rect, resp) = ui.allocate_exact_size(
        Vec2::new(width, CURVES_GRAPH_HEIGHT),
        Sense::click_and_drag(),
    );
    let inner = graph_rect.shrink(1.0);

    // Interaction handling
    let active_id = resp.id.with("active_pt");
    let mut active_idx = ui
        .data_mut(|d| d.get_temp::<Option<usize>>(active_id))
        .flatten();

    if resp.secondary_clicked()
        && let Some(pos) = resp.interact_pointer_pos()
        && let Some(idx) = find_curve_handle(points, pos, inner)
        && remove_interior_curve_point(points, idx)
    {
        active_idx = None;
        changed = true;
    }

    let pointer_down = ui.input(|i| i.pointer.primary_down());
    if (resp.is_pointer_button_down_on() || resp.clicked())
        && active_idx.is_none()
        && let Some(pos) = resp.interact_pointer_pos()
    {
        if let Some(idx) = find_curve_handle(points, pos, inner) {
            active_idx = Some(idx);
        } else {
            let (nx, ny) = screen_to_curve(pos, inner);
            let inserted = insert_curve_point(points, nx, ny);
            active_idx = Some(inserted);
            changed = true;
        }
    }

    if let Some(idx) = active_idx
        && idx < points.len()
        && (resp.dragged() || resp.is_pointer_button_down_on())
        && let Some(pos) = resp.interact_pointer_pos()
    {
        let (raw_x, raw_y) = screen_to_curve(pos, inner);
        if move_curve_point(points, idx, raw_x, raw_y) {
            changed = true;
        }
    }

    if !pointer_down {
        active_idx = None;
    }
    ui.data_mut(|d| d.insert_temp(active_id, active_idx));

    // Painting
    let painter = ui.painter();
    painter.rect_filled(graph_rect, CornerRadius::ZERO, p.bg_app);

    let clipped = painter.with_clip_rect(inner);
    paint_quarter_grid(&clipped, inner, p.border, true);
    clipped.line_segment(
        [inner.left_bottom(), inner.right_top()],
        Stroke::new(1.0, p.border_strong),
    );
    paint_histogram_bars(
        &clipped,
        inner,
        hist_bins,
        p.text_muted.gamma_multiply(0.22),
    );

    let poly: Vec<Pos2> = lut_preview
        .iter()
        .enumerate()
        .map(|(i, &v)| curve_to_screen(i as f32 / 255.0, v as f32 / 255.0, inner))
        .collect();
    clipped.add(Shape::line(poly, Stroke::new(2.0, p.accent)));

    let hover_idx = resp
        .hover_pos()
        .and_then(|pos| find_curve_handle(points, pos, inner));

    for (idx, &(x, y)) in points.iter().enumerate() {
        let center = curve_to_screen(x, y, inner);
        let handle_rect = Rect::from_center_size(center, Vec2::splat(CURVES_HANDLE_SIZE));
        let is_hot = active_idx == Some(idx) || hover_idx == Some(idx);
        let fill = if is_hot { p.accent } else { p.bg_surface };
        let stroke_color = if is_hot {
            p.accent_text
        } else {
            p.text_primary
        };
        painter.rect_filled(handle_rect, CornerRadius::ZERO, fill);
        painter.rect_stroke(
            handle_rect,
            CornerRadius::ZERO,
            Stroke::new(1.0, stroke_color),
            StrokeKind::Inside,
        );
    }

    painter.rect_stroke(
        graph_rect,
        CornerRadius::ZERO,
        Stroke::new(1.0, p.border_strong),
        StrokeKind::Inside,
    );

    changed
}

fn paint_quarter_grid(painter: &Painter, rect: Rect, color: Color32, include_horizontal: bool) {
    let stroke = Stroke::new(1.0, color);
    for step in 1..4 {
        let t = step as f32 * 0.25;
        let x = rect.left() + t * rect.width();
        painter.line_segment(
            [Pos2::new(x, rect.top()), Pos2::new(x, rect.bottom())],
            stroke,
        );
        if include_horizontal {
            let y = rect.top() + t * rect.height();
            painter.line_segment(
                [Pos2::new(rect.left(), y), Pos2::new(rect.right(), y)],
                stroke,
            );
        }
    }
}

fn paint_histogram_bars(painter: &Painter, rect: Rect, hist_bins: &[u32; 256], color: Color32) {
    let max_log = hist_bins
        .iter()
        .map(|&c| (c as f32).ln_1p())
        .fold(0.0_f32, f32::max);
    if max_log <= 0.0 {
        return;
    }
    let w = rect.width().max(1.0);
    let h = rect.height().max(1.0);
    for (i, &count) in hist_bins.iter().enumerate() {
        if count == 0 {
            continue;
        }
        let norm = ((count as f32).ln_1p() / max_log).clamp(0.0, 1.0);
        let x0 = rect.left() + (i as f32 / 256.0) * w;
        let x1 = rect.left() + ((i + 1) as f32 / 256.0) * w;
        let bar_h = norm * h;
        let bar_rect = Rect::from_min_max(
            Pos2::new(x0, rect.bottom() - bar_h),
            Pos2::new(x1.max(x0 + 0.75), rect.bottom()),
        );
        painter.rect_filled(bar_rect, CornerRadius::ZERO, color);
    }
}

fn paint_triangle_marker(painter: &Painter, x: f32, top_y: f32, fill: Color32, border: Color32) {
    let half_w = 5.0;
    let h = 11.0;
    let pts = vec![
        Pos2::new(x, top_y + 1.0),
        Pos2::new(x + half_w, top_y + 1.0 + h),
        Pos2::new(x - half_w, top_y + 1.0 + h),
    ];
    painter.add(Shape::convex_polygon(pts, fill, Stroke::new(1.0, border)));
}

fn paint_horizontal_gradient_rect(painter: &Painter, rect: Rect, left: Color32, right: Color32) {
    let mut mesh = Mesh::default();
    let uv = Pos2::ZERO;
    mesh.vertices.push(Vertex {
        pos: rect.left_top(),
        uv,
        color: left,
    });
    mesh.vertices.push(Vertex {
        pos: rect.right_top(),
        uv,
        color: right,
    });
    mesh.vertices.push(Vertex {
        pos: rect.right_bottom(),
        uv,
        color: right,
    });
    mesh.vertices.push(Vertex {
        pos: rect.left_bottom(),
        uv,
        color: left,
    });
    mesh.indices.extend_from_slice(&[0, 1, 2, 0, 2, 3]);
    painter.add(Shape::mesh(mesh));
}

fn u8_to_x(val: u8, rect: Rect) -> f32 {
    rect.left() + (val as f32 / 255.0) * rect.width()
}

fn x_to_u8(x: f32, rect: Rect) -> u8 {
    let t = ((x - rect.left()) / rect.width().max(1.0)).clamp(0.0, 1.0);
    (t * 255.0).round() as u8
}

fn gamma_to_x(in_black: u8, in_white: u8, gamma: f32, rect: Rect) -> f32 {
    let b_x = u8_to_x(in_black, rect);
    let w_x = u8_to_x(in_white, rect);
    let t = 0.5_f32.powf(gamma.clamp(GAMMA_MIN, GAMMA_MAX));
    b_x + t * (w_x - b_x)
}

fn x_to_gamma(x: f32, in_black: u8, in_white: u8, rect: Rect) -> f32 {
    let b_x = u8_to_x(in_black, rect);
    let w_x = u8_to_x(in_white, rect);
    let span = (w_x - b_x).max(1.0);
    let t_min = 0.5_f32.powf(GAMMA_MAX);
    let t_max = 0.5_f32.powf(GAMMA_MIN);
    let t = ((x - b_x) / span).clamp(t_min, t_max);
    (t.ln() / 0.5_f32.ln()).clamp(GAMMA_MIN, GAMMA_MAX)
}

fn nearest_handle(xs: &[f32], target_x: f32) -> usize {
    xs.iter()
        .enumerate()
        .min_by(|(_, a), (_, b)| (*a - target_x).abs().total_cmp(&(*b - target_x).abs()))
        .map_or(0, |(idx, _)| idx)
}

fn curve_to_screen(x: f32, y: f32, rect: Rect) -> Pos2 {
    Pos2::new(
        rect.left() + x.clamp(0.0, 1.0) * rect.width(),
        rect.bottom() - y.clamp(0.0, 1.0) * rect.height(),
    )
}

fn screen_to_curve(pos: Pos2, rect: Rect) -> (f32, f32) {
    let x = ((pos.x - rect.left()) / rect.width().max(1.0)).clamp(0.0, 1.0);
    let y = ((rect.bottom() - pos.y) / rect.height().max(1.0)).clamp(0.0, 1.0);
    (x, y)
}

fn find_curve_handle(points: &[(f32, f32)], pointer: Pos2, rect: Rect) -> Option<usize> {
    points
        .iter()
        .enumerate()
        .filter_map(|(idx, &(x, y))| {
            let d = curve_to_screen(x, y, rect).distance(pointer);
            (d <= CURVES_HIT_RADIUS).then_some((idx, d))
        })
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(idx, _)| idx)
}

fn insert_curve_point(points: &mut Vec<(f32, f32)>, x: f32, y: f32) -> usize {
    let cx = x.clamp(0.0, 1.0);
    let cy = y.clamp(0.0, 1.0);
    let idx = points.partition_point(|pt| pt.0 < cx);
    points.insert(idx, (cx, cy));
    idx
}

fn move_curve_point(points: &mut [(f32, f32)], idx: usize, raw_x: f32, raw_y: f32) -> bool {
    if idx >= points.len() {
        return false;
    }
    let ny = raw_y.clamp(0.0, 1.0);
    let nx = if points.len() >= 2 && idx == 0 {
        0.0
    } else if points.len() >= 2 && idx + 1 == points.len() {
        1.0
    } else {
        let min_x = if idx > 0 {
            points[idx - 1].0 + CURVE_POINT_MIN_DX
        } else {
            0.0
        };
        let max_x = if idx + 1 < points.len() {
            points[idx + 1].0 - CURVE_POINT_MIN_DX
        } else {
            1.0
        };
        if min_x <= max_x {
            raw_x.clamp(min_x, max_x)
        } else {
            0.5 * (min_x + max_x)
        }
    };

    if (points[idx].0 - nx).abs() > 1e-5 || (points[idx].1 - ny).abs() > 1e-5 {
        points[idx] = (nx, ny);
        true
    } else {
        false
    }
}

fn remove_interior_curve_point(points: &mut Vec<(f32, f32)>, idx: usize) -> bool {
    if points.len() > 2 && idx > 0 && idx + 1 < points.len() {
        points.remove(idx);
        true
    } else {
        false
    }
}

/// Borrowed 256-bin channel histograms for Levels & Curves dialog UIs.
#[derive(Debug, Clone, Copy)]
pub struct UiHistogramRef<'a> {
    pub luma: &'a [u32; 256],
    pub r: &'a [u32; 256],
    pub g: &'a [u32; 256],
    pub b: &'a [u32; 256],
}

impl<'a> UiHistogramRef<'a> {
    /// Zeroed histogram reference useful for tests or empty documents.
    pub fn zero() -> Self {
        static ZERO: [u32; 256] = [0; 256];
        Self {
            luma: &ZERO,
            r: &ZERO,
            g: &ZERO,
            b: &ZERO,
        }
    }

    pub fn bins_for_channel(&self, channel: UiChannelTarget) -> &'a [u32; 256] {
        match channel {
            UiChannelTarget::Rgb => self.luma,
            UiChannelTarget::Red => self.r,
            UiChannelTarget::Green => self.g,
            UiChannelTarget::Blue => self.b,
        }
    }
}

/// Pure UI identifier tuple for Sharpen / Unsharp Mask controls.
struct SharpenIds<'a>(&'a str, &'a str, &'a str);

/// Pure Tier 2 parameter DTOs for every interactive Filter & Adjustment dialog body.
#[derive(Debug, Clone)]
pub enum FilterDialogBodyKind {
    BrightnessContrast {
        brightness: f32,
        contrast: f32,
    },
    Hsl {
        hue_deg: f32,
        saturation: f32,
        lightness: f32,
    },
    Levels {
        channel: UiChannelTarget,
        in_black: u8,
        gamma: f32,
        in_white: u8,
        out_black: u8,
        out_white: u8,
    },
    Curves {
        channel: UiChannelTarget,
        points: Vec<(f32, f32)>,
        lut_preview: Box<[u8; 256]>,
    },
    GaussianBlur {
        radius_x: f32,
        radius_y: f32,
        link_axes: bool,
    },
    Sharpen {
        amount: f32,
        radius: f32,
        threshold: u8,
    },
    BoxBlur {
        radius_x: f32,
        radius_y: f32,
        iterations: u8,
        link_axes: bool,
    },
    MotionBlur {
        angle_deg: f32,
        distance: f32,
    },
    SurfaceBlur {
        radius: u32,
        threshold: u8,
    },
    UnsharpMask {
        amount: f32,
        radius: f32,
        threshold: u8,
    },
    HighPass {
        radius: f32,
    },
    AddNoise {
        amount: f32,
        monochromatic: bool,
        seed: u32,
    },
    ColorBalance {
        shadows: [f32; 3],
        midtones: [f32; 3],
        highlights: [f32; 3],
        preserve_luminosity: bool,
        active_tone: u8,
    },
    Threshold {
        level: u8,
    },
    Posterize {
        levels: u8,
    },
    GradientMap {
        preset_idx: usize,
        stops: Vec<UiGradientStop>,
        reverse: bool,
    },
}

impl FilterDialogBodyKind {
    pub fn supports_selection_mask(&self) -> bool {
        !matches!(
            self,
            Self::Hsl { .. }
                | Self::AddNoise { .. }
                | Self::ColorBalance { .. }
                | Self::GradientMap { .. }
        )
    }
}

/// Mutable pure UI state for the Filter & Adjustment dialog body.
#[derive(Debug, Clone)]
pub struct FilterDialogBodyState {
    pub target: UiApplyTarget,
    pub clip_to_selection: bool,
    pub kind: FilterDialogBodyKind,
}

/// Immutable display context passed to [`render_filter_dialog_body_ui`].
#[derive(Debug, Clone, Copy)]
pub struct FilterDialogBodyProps<'a> {
    pub histogram: UiHistogramRef<'a>,
    pub is_blocked: bool,
    pub target_summary: &'a str,
    pub has_selection: bool,
    pub supports_selection_mask: bool,
}

/// Outcome flags emitted by [`render_filter_dialog_body_ui`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct FilterDialogUiOutcome {
    pub target_changed: bool,
    pub params_changed: bool,
    pub gradient_preset_changed: bool,
}

fn render_channel_selector(ui: &mut Ui, channel: &mut UiChannelTarget, s: &Strings) -> bool {
    let p = sharp_palette(ui.ctx());
    let mut changed = false;
    ui.horizontal(|ui| {
        ui.label(RichText::new(s.channel).color(p.text_secondary));
        let options = [
            (UiChannelTarget::Rgb, s.channel_rgb),
            (UiChannelTarget::Red, s.channel_red),
            (UiChannelTarget::Green, s.channel_green),
            (UiChannelTarget::Blue, s.channel_blue),
        ];
        let seg_w = ui.available_width().max(180.0);
        ui.allocate_ui(Vec2::new(seg_w, 22.0), |ui| {
            ui.set_width(seg_w);
            if sharp_segmented_control(ui, channel, &options, 22.0) {
                changed = true;
            }
        });
    });
    changed
}

fn render_labeled_slider(
    ui: &mut Ui,
    label: &str,
    id_salt: &str,
    value: &mut f32,
    range: std::ops::RangeInclusive<f32>,
    suffix: &str,
) -> bool {
    let p = sharp_palette(ui.ctx());
    ui.label(RichText::new(label).color(p.text_secondary));
    let (changed, _committed) = sharp_inline_slider_row(ui, id_salt, value, range, suffix);
    changed
}

fn render_u8_slider(
    ui: &mut Ui,
    label: &str,
    id_salt: &str,
    value: &mut u8,
    range: std::ops::RangeInclusive<f32>,
    suffix: &str,
) -> bool {
    let mut v = *value as f32;
    if render_labeled_slider(ui, label, id_salt, &mut v, range.clone(), suffix) {
        *value = v.round().clamp(*range.start(), *range.end()) as u8;
        true
    } else {
        false
    }
}

fn render_linked_xy_sliders(
    ui: &mut Ui,
    id_x: &str,
    id_y: &str,
    radius_x: &mut f32,
    radius_y: &mut f32,
    link_axes: bool,
    s: &Strings,
) -> bool {
    let mut changed = false;
    let prev_x = *radius_x;
    let prev_y = *radius_y;
    if render_labeled_slider(ui, s.radius_x, id_x, radius_x, 0.0..=100.0, " px") {
        if link_axes && (*radius_x - prev_x).abs() > 1e-4 {
            *radius_y = *radius_x;
        }
        changed = true;
    }
    ui.add_space(6.0);
    if render_labeled_slider(ui, s.radius_y, id_y, radius_y, 0.0..=100.0, " px") {
        if link_axes && (*radius_y - prev_y).abs() > 1e-4 {
            *radius_x = *radius_y;
        }
        changed = true;
    }
    changed
}

fn render_sharpen_controls(
    ui: &mut Ui,
    ids: SharpenIds<'_>,
    amount: &mut f32,
    radius: &mut f32,
    radius_max: f32,
    threshold: &mut u8,
    s: &Strings,
) -> bool {
    let SharpenIds(id_amount, id_radius, id_threshold) = ids;
    let mut changed = false;
    let mut amount_pct = (*amount * 100.0).clamp(0.0, 500.0);
    if render_labeled_slider(ui, s.amount, id_amount, &mut amount_pct, 0.0..=500.0, "%") {
        *amount = amount_pct / 100.0;
        changed = true;
    }
    ui.add_space(6.0);
    if render_labeled_slider(ui, s.radius, id_radius, radius, 0.1..=radius_max, " px") {
        changed = true;
    }
    ui.add_space(6.0);
    if render_u8_slider(ui, s.threshold, id_threshold, threshold, 0.0..=255.0, "") {
        changed = true;
    }
    changed
}

/// Pure Tier 2 renderer for the Filter & Adjustment dialog body (`apply_target_bar` + controls).
pub fn render_filter_dialog_body_ui(
    ui: &mut Ui,
    state: &mut FilterDialogBodyState,
    props: &FilterDialogBodyProps<'_>,
    s: &Strings,
) -> FilterDialogUiOutcome {
    let p = sharp_palette(ui.ctx());
    let labels = ApplyTargetLabels {
        apply_to: s.apply_to,
        active_layer: s.apply_active_layer,
        all_layers: s.apply_all_layers,
        selection_mask: s.apply_selection_mask,
        clip_to_selection: s.clip_to_selection,
    };

    let target_changed = apply_target_bar(
        ui,
        &mut state.target,
        &mut state.clip_to_selection,
        props.has_selection,
        props.supports_selection_mask,
        props.target_summary,
        props.is_blocked,
        &labels,
    );
    let mut outcome = FilterDialogUiOutcome {
        target_changed,
        ..Default::default()
    };

    ui.add_space(6.0);
    let targeting_mask = state.target == UiApplyTarget::SelectionMask;

    ui.add_enabled_ui(!props.is_blocked, |ui| match &mut state.kind {
        FilterDialogBodyKind::BrightnessContrast {
            brightness,
            contrast,
        } => {
            if render_labeled_slider(
                ui,
                s.brightness,
                "bc_brightness",
                brightness,
                -100.0..=100.0,
                "",
            ) {
                outcome.params_changed = true;
            }
            ui.add_space(6.0);
            if render_labeled_slider(ui, s.contrast, "bc_contrast", contrast, -100.0..=100.0, "") {
                outcome.params_changed = true;
            }
        }
        FilterDialogBodyKind::Hsl {
            hue_deg,
            saturation,
            lightness,
        } => {
            if render_labeled_slider(ui, s.hue, "hsl_hue", hue_deg, -180.0..=180.0, "°") {
                outcome.params_changed = true;
            }
            ui.add_space(6.0);
            if render_labeled_slider(
                ui,
                s.saturation,
                "hsl_saturation",
                saturation,
                -100.0..=100.0,
                "",
            ) {
                outcome.params_changed = true;
            }
            ui.add_space(6.0);
            if render_labeled_slider(
                ui,
                s.lightness,
                "hsl_lightness",
                lightness,
                -100.0..=100.0,
                "",
            ) {
                outcome.params_changed = true;
            }
        }
        FilterDialogBodyKind::Levels {
            channel,
            in_black,
            gamma,
            in_white,
            out_black,
            out_white,
        } => {
            if !targeting_mask {
                if render_channel_selector(ui, channel, s) {
                    outcome.params_changed = true;
                }
                ui.add_space(6.0);
            }
            let bins = props.histogram.bins_for_channel(*channel);
            if levels_histogram_widget(ui, bins, in_black, gamma, in_white, out_black, out_white) {
                outcome.params_changed = true;
            }
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(format!(
                        "{}: {} · {}: {:.2} · {}",
                        s.input_levels, *in_black, s.gamma, *gamma, *in_white
                    ))
                    .small()
                    .color(p.text_secondary),
                );
            });
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(format!(
                        "{}: {} – {}",
                        s.output_levels, *out_black, *out_white
                    ))
                    .small()
                    .color(p.text_secondary),
                );
            });
        }
        FilterDialogBodyKind::Curves {
            channel,
            points,
            lut_preview,
        } => {
            if !targeting_mask {
                if render_channel_selector(ui, channel, s) {
                    outcome.params_changed = true;
                }
                ui.add_space(6.0);
            }
            let bins = props.histogram.bins_for_channel(*channel);
            if curves_editor_widget(ui, bins, points, lut_preview) {
                outcome.params_changed = true;
            }
            ui.add_space(4.0);
            ui.label(RichText::new(s.curves_hint).small().color(p.text_muted));
        }
        FilterDialogBodyKind::GaussianBlur {
            radius_x,
            radius_y,
            link_axes,
        } => {
            if render_linked_xy_sliders(
                ui,
                "blur_radius_x",
                "blur_radius_y",
                radius_x,
                radius_y,
                *link_axes,
                s,
            ) {
                outcome.params_changed = true;
            }
            ui.add_space(6.0);
            if sharp_checkbox(ui, link_axes, s.link_axes).changed() && *link_axes {
                *radius_y = *radius_x;
                outcome.params_changed = true;
            }
        }
        FilterDialogBodyKind::Sharpen {
            amount,
            radius,
            threshold,
        } => {
            if render_sharpen_controls(
                ui,
                SharpenIds("sharpen_amount", "sharpen_radius", "sharpen_threshold"),
                amount,
                radius,
                20.0,
                threshold,
                s,
            ) {
                outcome.params_changed = true;
            }
        }
        FilterDialogBodyKind::BoxBlur {
            radius_x,
            radius_y,
            iterations,
            link_axes,
        } => {
            if render_linked_xy_sliders(
                ui,
                "box_blur_radius_x",
                "box_blur_radius_y",
                radius_x,
                radius_y,
                *link_axes,
                s,
            ) {
                outcome.params_changed = true;
            }
            ui.add_space(6.0);
            if render_u8_slider(
                ui,
                s.filter_iterations,
                "box_blur_iterations",
                iterations,
                1.0..=5.0,
                "",
            ) {
                outcome.params_changed = true;
            }
            ui.add_space(6.0);
            if sharp_checkbox(ui, link_axes, s.link_axes).changed() && *link_axes {
                *radius_y = *radius_x;
                outcome.params_changed = true;
            }
        }
        FilterDialogBodyKind::MotionBlur {
            angle_deg,
            distance,
        } => {
            if render_labeled_slider(
                ui,
                s.filter_angle,
                "motion_blur_angle",
                angle_deg,
                -180.0..=180.0,
                "°",
            ) {
                outcome.params_changed = true;
            }
            ui.add_space(6.0);
            if render_labeled_slider(
                ui,
                s.filter_distance,
                "motion_blur_distance",
                distance,
                0.0..=200.0,
                " px",
            ) {
                outcome.params_changed = true;
            }
        }
        FilterDialogBodyKind::SurfaceBlur { radius, threshold } => {
            let mut radius_f = *radius as f32;
            if render_labeled_slider(
                ui,
                s.radius,
                "surface_blur_radius",
                &mut radius_f,
                0.0..=25.0,
                " px",
            ) {
                *radius = radius_f.round().clamp(0.0, 25.0) as u32;
                outcome.params_changed = true;
            }
            ui.add_space(6.0);
            if render_u8_slider(
                ui,
                s.threshold,
                "surface_blur_threshold",
                threshold,
                1.0..=255.0,
                "",
            ) {
                outcome.params_changed = true;
            }
        }
        FilterDialogBodyKind::UnsharpMask {
            amount,
            radius,
            threshold,
        } => {
            if render_sharpen_controls(
                ui,
                SharpenIds("usm_amount", "usm_radius", "usm_threshold"),
                amount,
                radius,
                50.0,
                threshold,
                s,
            ) {
                outcome.params_changed = true;
            }
        }
        FilterDialogBodyKind::HighPass { radius } => {
            if render_labeled_slider(ui, s.radius, "high_pass_radius", radius, 0.1..=100.0, " px") {
                outcome.params_changed = true;
            }
        }
        FilterDialogBodyKind::AddNoise {
            amount,
            monochromatic,
            seed,
        } => {
            if render_labeled_slider(ui, s.amount, "add_noise_amount", amount, 0.0..=100.0, "%") {
                outcome.params_changed = true;
            }
            ui.add_space(6.0);
            let mut seed_f = (*seed % 100_000) as f32;
            setting_row(ui, s.filter_seed, |ui| {
                let w = ui.available_width().max(80.0);
                if sharp_scrubber(ui, "", &mut seed_f, 0.0..=99_999.0, "", w) {
                    *seed = seed_f.round().clamp(0.0, 99_999.0) as u32;
                    outcome.params_changed = true;
                }
            });
            ui.add_space(6.0);
            if sharp_checkbox(ui, monochromatic, s.filter_monochromatic).changed() {
                outcome.params_changed = true;
            }
        }
        FilterDialogBodyKind::ColorBalance {
            shadows,
            midtones,
            highlights,
            preserve_luminosity,
            active_tone,
        } => {
            let tone_options = [
                (0u8, s.filter_shadows),
                (1u8, s.filter_midtones),
                (2u8, s.filter_highlights),
            ];
            let seg_w = ui.available_width().max(180.0);
            ui.allocate_ui(Vec2::new(seg_w, 22.0), |ui| {
                ui.set_width(seg_w);
                sharp_segmented_control(ui, active_tone, &tone_options, 22.0);
            });
            ui.add_space(6.0);
            let (vals, id_cr, id_mg, id_yb) = match *active_tone {
                0 => (shadows, "cb_s_cr", "cb_s_mg", "cb_s_yb"),
                2 => (highlights, "cb_h_cr", "cb_h_mg", "cb_h_yb"),
                _ => (midtones, "cb_m_cr", "cb_m_mg", "cb_m_yb"),
            };
            if render_labeled_slider(ui, "Cyan – Red", id_cr, &mut vals[0], -100.0..=100.0, "") {
                outcome.params_changed = true;
            }
            ui.add_space(6.0);
            if render_labeled_slider(
                ui,
                "Magenta – Green",
                id_mg,
                &mut vals[1],
                -100.0..=100.0,
                "",
            ) {
                outcome.params_changed = true;
            }
            ui.add_space(6.0);
            if render_labeled_slider(ui, "Yellow – Blue", id_yb, &mut vals[2], -100.0..=100.0, "")
            {
                outcome.params_changed = true;
            }
            ui.add_space(6.0);
            if sharp_checkbox(ui, preserve_luminosity, s.filter_preserve_luma).changed() {
                outcome.params_changed = true;
            }
        }
        FilterDialogBodyKind::Threshold { level } => {
            if render_u8_slider(
                ui,
                s.filter_threshold_level,
                "threshold_level",
                level,
                0.0..=255.0,
                "",
            ) {
                outcome.params_changed = true;
            }
        }
        FilterDialogBodyKind::Posterize { levels } => {
            if render_u8_slider(
                ui,
                s.filter_posterize_levels,
                "posterize_levels",
                levels,
                2.0..=64.0,
                "",
            ) {
                outcome.params_changed = true;
            }
        }
        FilterDialogBodyKind::GradientMap {
            preset_idx,
            stops,
            reverse,
        } => {
            let options = [
                (0usize, "Sunset"),
                (1usize, "Black & White"),
                (2usize, "Sepia"),
                (3usize, "Cyber Teal"),
            ];
            setting_row(ui, s.filter_gradient_preset, |ui| {
                let w = ui.available_width().max(120.0);
                if sharp_dropdown(ui, "gradient_map_preset", preset_idx, &options, w) {
                    outcome.gradient_preset_changed = true;
                    outcome.params_changed = true;
                    ui.ctx().request_repaint();
                }
            });
            ui.add_space(6.0);
            let preview_w = ui.available_width().max(120.0);
            let (rect, _) = ui.allocate_exact_size(Vec2::new(preview_w, 22.0), Sense::hover());
            paint_gradient_swatch(
                ui.painter(),
                rect,
                stops,
                *reverse,
                Stroke::new(1.0, p.border_strong),
            );
            ui.add_space(6.0);
            if sharp_checkbox(ui, reverse, s.filter_reverse).changed() {
                outcome.params_changed = true;
            }
        }
    });

    outcome
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gamma_screen_roundtrip_is_accurate() {
        let rect = Rect::from_min_size(Pos2::new(10.0, 0.0), Vec2::new(255.0, 16.0));
        for &g in &[0.25_f32, 0.5, 1.0, 1.8, 2.2, 5.0] {
            let x = gamma_to_x(20, 235, g, rect);
            let back = x_to_gamma(x, 20, 235, rect);
            assert!((back - g).abs() < 1e-3, "g={g}, back={back}");
        }
    }

    #[test]
    fn curve_point_insert_move_and_delete_preserve_endpoints_and_order() {
        let mut pts = vec![(0.0, 0.0), (1.0, 1.0)];
        let idx = insert_curve_point(&mut pts, 0.4, 0.65);
        assert_eq!(idx, 1);
        assert_eq!(pts.len(), 3);

        // Endpoints keep x=0 / x=1
        assert!(move_curve_point(&mut pts, 0, 0.3, 0.1));
        assert_eq!(pts[0].0, 0.0);
        assert!((pts[0].1 - 0.1).abs() < 1e-5);

        // Interior point cannot cross neighbor endpoints
        assert!(move_curve_point(&mut pts, 1, 0.999, 0.8));
        assert!(pts[1].0 < pts[2].0);

        // Endpoints cannot be deleted; interior point can
        assert!(!remove_interior_curve_point(&mut pts, 0));
        assert!(!remove_interior_curve_point(&mut pts, 2));
        assert!(remove_interior_curve_point(&mut pts, 1));
        assert_eq!(pts.len(), 2);
    }

    fn identity_lut_256() -> [u8; 256] {
        let mut lut = [0u8; 256];
        for (i, v) in lut.iter_mut().enumerate() {
            *v = i as u8;
        }
        lut
    }

    fn all_filter_body_kinds() -> Vec<FilterDialogBodyKind> {
        vec![
            FilterDialogBodyKind::BrightnessContrast {
                brightness: 10.0,
                contrast: -5.0,
            },
            FilterDialogBodyKind::Hsl {
                hue_deg: 15.0,
                saturation: 20.0,
                lightness: -10.0,
            },
            FilterDialogBodyKind::Levels {
                channel: UiChannelTarget::Rgb,
                in_black: 10,
                gamma: 1.2,
                in_white: 245,
                out_black: 0,
                out_white: 255,
            },
            FilterDialogBodyKind::Curves {
                channel: UiChannelTarget::Red,
                points: vec![(0.0, 0.0), (0.5, 0.6), (1.0, 1.0)],
                lut_preview: Box::new(identity_lut_256()),
            },
            FilterDialogBodyKind::GaussianBlur {
                radius_x: 3.0,
                radius_y: 3.0,
                link_axes: true,
            },
            FilterDialogBodyKind::Sharpen {
                amount: 1.0,
                radius: 1.5,
                threshold: 4,
            },
            FilterDialogBodyKind::BoxBlur {
                radius_x: 2.0,
                radius_y: 4.0,
                iterations: 2,
                link_axes: false,
            },
            FilterDialogBodyKind::MotionBlur {
                angle_deg: 45.0,
                distance: 12.0,
            },
            FilterDialogBodyKind::SurfaceBlur {
                radius: 5,
                threshold: 20,
            },
            FilterDialogBodyKind::UnsharpMask {
                amount: 1.5,
                radius: 2.0,
                threshold: 8,
            },
            FilterDialogBodyKind::HighPass { radius: 10.0 },
            FilterDialogBodyKind::AddNoise {
                amount: 12.5,
                monochromatic: true,
                seed: 1337,
            },
            FilterDialogBodyKind::ColorBalance {
                shadows: [0.0; 3],
                midtones: [10.0, -5.0, 2.0],
                highlights: [0.0; 3],
                preserve_luminosity: true,
                active_tone: 1,
            },
            FilterDialogBodyKind::Threshold { level: 128 },
            FilterDialogBodyKind::Posterize { levels: 6 },
            FilterDialogBodyKind::GradientMap {
                preset_idx: 0,
                stops: vec![
                    UiGradientStop {
                        pos: 0.0,
                        color: [20, 10, 40],
                        alpha: 1.0,
                    },
                    UiGradientStop {
                        pos: 1.0,
                        color: [255, 190, 90],
                        alpha: 1.0,
                    },
                ],
                reverse: false,
            },
        ]
    }

    #[test]
    fn filter_dialog_body_renders_all_16_kinds_cleanly() {
        use crate::i18n::UiLocale;

        let ctx = egui::Context::default();
        let mut hist = [0u32; 256];
        hist[64] = 120;
        hist[128] = 240;
        hist[192] = 90;
        let hist_ref = UiHistogramRef {
            luma: &hist,
            r: &hist,
            g: &hist,
            b: &hist,
        };

        for kind in all_filter_body_kinds() {
            let supports_mask = kind.supports_selection_mask();
            for (loc, is_blocked, has_sel) in
                [(UiLocale::En, false, true), (UiLocale::Vi, true, false)]
            {
                let s = Strings::for_locale(loc);
                let mut state = FilterDialogBodyState {
                    target: UiApplyTarget::ActiveLayer,
                    clip_to_selection: has_sel,
                    kind: kind.clone(),
                };
                let props = FilterDialogBodyProps {
                    histogram: hist_ref,
                    is_blocked,
                    target_summary: "Active Layer: Layer 1",
                    has_selection: has_sel,
                    supports_selection_mask: supports_mask,
                };
                let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
                    egui::CentralPanel::default().show(ui, |ui| {
                        ui.set_width(400.0);
                        let res = render_filter_dialog_body_ui(ui, &mut state, &props, &s);
                        assert_eq!(res, FilterDialogUiOutcome::default());
                    });
                });
                out.textures_delta.clear();
            }
        }
    }

    #[test]
    fn filter_dialog_body_renders_selection_mask_mode_for_levels_and_curves() {
        use crate::i18n::UiLocale;

        let ctx = egui::Context::default();
        let s = Strings::for_locale(UiLocale::En);
        let props = FilterDialogBodyProps {
            histogram: UiHistogramRef::zero(),
            is_blocked: false,
            target_summary: "Selection Mask",
            has_selection: true,
            supports_selection_mask: true,
        };

        for kind in [
            FilterDialogBodyKind::Levels {
                channel: UiChannelTarget::Rgb,
                in_black: 0,
                gamma: 1.0,
                in_white: 255,
                out_black: 0,
                out_white: 255,
            },
            FilterDialogBodyKind::Curves {
                channel: UiChannelTarget::Rgb,
                points: vec![(0.0, 0.0), (1.0, 1.0)],
                lut_preview: Box::new(identity_lut_256()),
            },
        ] {
            assert!(kind.supports_selection_mask());
            let mut state = FilterDialogBodyState {
                target: UiApplyTarget::SelectionMask,
                clip_to_selection: false,
                kind,
            };
            let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
                egui::CentralPanel::default().show(ui, |ui| {
                    ui.set_width(400.0);
                    let res = render_filter_dialog_body_ui(ui, &mut state, &props, &s);
                    assert_eq!(res, FilterDialogUiOutcome::default());
                });
            });
            out.textures_delta.clear();
        }
    }

    #[test]
    fn filter_dialog_body_kind_selection_mask_support_matches_policy() {
        let kinds = all_filter_body_kinds();
        assert_eq!(kinds.len(), 16);
        let mask_unsupported: Vec<bool> =
            kinds.iter().map(|k| !k.supports_selection_mask()).collect();
        // Hsl (1), AddNoise (11), ColorBalance (12), GradientMap (15) do not support selection mask
        assert_eq!(
            mask_unsupported,
            vec![
                false, true, false, false, false, false, false, false, false, false, false, true,
                true, false, false, true,
            ]
        );
    }
}
