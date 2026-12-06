//! Patchy-grade `CanvasViewTransform`, Zoom Ladder, View Navigation State,
//! Dynamic Rulers, Pixel Grid (>= 600%), Compass HUD, and Status Bar Zoom Control.
//!
//! Pure viewport/camera math (`widget = pan + R(angle) * zoom * document`):
//! zero coupling to pixel buffers, layers, undo history, or file formats —
//! compatible with Krita's separated `KisCoordinatesConverter` architecture.

use comp_egui_kit::PaletteTokens;
use egui::{
    Align2, Color32, CornerRadius, FontId, Painter, Pos2, Rect, Sense, Shape, Stroke, StrokeKind,
    TextureFilter, Ui, Vec2,
};

use crate::icons::{PainterIcon, paint_svg_icon};
use crate::theme::sharp_palette;

pub const MIN_VIEW_ZOOM_PCT: f64 = 0.01;
pub const MAX_VIEW_ZOOM_PCT: f64 = 12800.0;
pub const FIT_MARGIN_PX: f32 = 10.0;
pub const PIXEL_GRID_MIN_ZOOM_PCT: f64 = 600.0;
pub const ZOOM_DRAG_FACTOR_PER_PX: f64 = 1.008;
pub const ZOOM_CLICK_SLOP_PX: f32 = 4.0;

/// Photoshop / Patchy canonical view-zoom ladder (%).
pub const ZOOM_LADDER_PCT: &[f64] = &[
    0.01, 0.02, 0.05, 0.1, 0.2, 0.3, 0.4, 0.56, 0.8, 1.0, 1.5, 2.0, 3.13, 4.17, 6.25, 8.33, 12.5,
    16.67, 25.0, 33.33, 50.0, 66.67, 100.0, 200.0, 300.0, 400.0, 500.0, 600.0, 700.0, 800.0,
    1200.0, 1600.0, 3200.0, 6400.0, 12800.0,
];

pub const STATUS_ZOOM_PRESETS_PCT: &[f64] = &[800.0, 400.0, 200.0, 100.0, 66.67, 50.0, 25.0, 12.5];

/// Step up or down along the canonical Zoom Ladder from `current_view_pct`.
pub fn next_zoom_ladder_step(current_view_pct: f64, zoom_in: bool) -> f64 {
    let eps = 0.02;
    if zoom_in {
        for &rung in ZOOM_LADDER_PCT {
            if rung > current_view_pct * (1.0 + eps * 0.01) && (rung - current_view_pct).abs() > eps
            {
                return rung;
            }
        }
        MAX_VIEW_ZOOM_PCT
    } else {
        for &rung in ZOOM_LADDER_PCT.iter().rev() {
            if rung < current_view_pct * (1.0 - eps * 0.01) && (current_view_pct - rung).abs() > eps
            {
                return rung;
            }
        }
        MIN_VIEW_ZOOM_PCT
    }
}

/// Format view zoom percent per Patchy: 2 decimals `< 100%`, 1 decimal `< 1000%`, integer `>= 1000%`.
pub fn format_zoom_pct(pct: f64) -> String {
    if pct >= 1000.0 {
        format!("{:.0}%", pct.round())
    } else if pct >= 100.0 {
        let s = format!("{pct:.1}");
        format!("{}%", s.strip_suffix(".0").unwrap_or(&s))
    } else {
        let s = format!("{pct:.2}");
        let trimmed = s.trim_end_matches('0').trim_end_matches('.');
        format!("{trimmed}%")
    }
}

/// Patchy display interpolation rule:
/// - Upright `100%` and `>= 200%`: `Nearest` (sharp pixel blocks).
/// - Below `200%` (fractional / zoomed out) or rotated `< 200%`: `Linear`.
pub fn display_texture_filter(view_zoom_pct: f64, rotated: bool) -> TextureFilter {
    if view_zoom_pct >= 200.0 {
        return TextureFilter::Nearest;
    }
    if !rotated && (view_zoom_pct - 100.0).abs() < 0.25 {
        return TextureFilter::Nearest;
    }
    TextureFilter::Linear
}

/// Normalize angle into `(-180.0, 180.0]`, snapping tiny dust near `0.0` back to exact `0.0`.
pub fn normalized_angle(degrees: f64) -> f64 {
    if !degrees.is_finite() {
        return 0.0;
    }
    let mut a = (degrees + 180.0).rem_euclid(360.0) - 180.0;
    if a <= -180.0 {
        a += 360.0;
    }
    if a.abs() < 1e-4 { 0.0 } else { a }
}

fn exact_cos_sin(angle_deg: f64) -> (f64, f64) {
    let a = normalized_angle(angle_deg);
    if a == 0.0 {
        (1.0, 0.0)
    } else if (a - 90.0).abs() < 1e-6 {
        (0.0, 1.0)
    } else if (a - 180.0).abs() < 1e-6 || (a + 180.0).abs() < 1e-6 {
        (-1.0, 0.0)
    } else if (a + 90.0).abs() < 1e-6 {
        (0.0, -1.0)
    } else {
        let r = a.to_radians();
        (r.cos(), r.sin())
    }
}

/// Unified 2D camera mapping: `widget = pan + R(angle) * zoom * document`.
#[derive(Debug, Clone, Copy)]
pub struct CanvasViewTransform {
    zoom: f64,
    pan: Pos2,
    angle_deg: f64,
    mirrored_x: bool,
    doc_size: Vec2,
    cos: f64,
    sin: f64,
    bounds_offset: Vec2,
    extent: Vec2,
}

impl CanvasViewTransform {
    pub fn new(zoom: f64, pan: Pos2, angle_deg: f64, doc_size: Vec2) -> Self {
        Self::new_with_mirror(zoom, pan, angle_deg, false, doc_size)
    }

    pub fn new_with_mirror(
        zoom: f64,
        pan: Pos2,
        angle_deg: f64,
        mirrored_x: bool,
        doc_size: Vec2,
    ) -> Self {
        let zoom = zoom.max(1e-6);
        let angle_deg = normalized_angle(angle_deg);
        let (cos, sin) = exact_cos_sin(angle_deg);
        let (bounds_offset, extent) = if angle_deg == 0.0 {
            (
                Vec2::ZERO,
                Vec2::new(
                    (doc_size.x as f64 * zoom) as f32,
                    (doc_size.y as f64 * zoom) as f32,
                ),
            )
        } else {
            let w = doc_size.x as f64 * zoom;
            let h = doc_size.y as f64 * zoom;
            let corners = [
                (0.0_f64, 0.0_f64),
                (w * cos, w * sin),
                (w * cos - h * sin, w * sin + h * cos),
                (-h * sin, h * cos),
            ];
            let mut min_x = f64::INFINITY;
            let mut min_y = f64::INFINITY;
            let mut max_x = f64::NEG_INFINITY;
            let mut max_y = f64::NEG_INFINITY;
            for (cx, cy) in corners {
                min_x = min_x.min(cx);
                min_y = min_y.min(cy);
                max_x = max_x.max(cx);
                max_y = max_y.max(cy);
            }
            (
                Vec2::new(min_x as f32, min_y as f32),
                Vec2::new((max_x - min_x) as f32, (max_y - min_y) as f32),
            )
        };
        Self {
            zoom,
            pan,
            angle_deg,
            mirrored_x,
            doc_size,
            cos,
            sin,
            bounds_offset,
            extent,
        }
    }

    pub fn zoom(&self) -> f64 {
        self.zoom
    }

    pub fn pan(&self) -> Pos2 {
        self.pan
    }

    pub fn angle_deg(&self) -> f64 {
        self.angle_deg
    }

    pub fn axis_aligned(&self) -> bool {
        self.angle_deg == 0.0
    }

    pub fn mirrored_x(&self) -> bool {
        self.mirrored_x
    }

    pub fn extent(&self) -> Vec2 {
        self.extent
    }

    pub fn bounds_offset(&self) -> Vec2 {
        self.bounds_offset
    }

    pub fn map_to_widget(&self, doc_pt: Pos2) -> Pos2 {
        let doc_x = if self.mirrored_x {
            self.doc_size.x as f64 - doc_pt.x as f64
        } else {
            doc_pt.x as f64
        };
        let doc_y = doc_pt.y as f64;
        if self.axis_aligned() {
            Pos2::new(
                (self.pan.x as f64 + doc_x * self.zoom) as f32,
                (self.pan.y as f64 + doc_y * self.zoom) as f32,
            )
        } else {
            let sx = doc_x * self.zoom;
            let sy = doc_y * self.zoom;
            Pos2::new(
                (self.pan.x as f64 + sx * self.cos - sy * self.sin) as f32,
                (self.pan.y as f64 + sx * self.sin + sy * self.cos) as f32,
            )
        }
    }

    pub fn map_to_document(&self, widget_pt: Pos2) -> Pos2 {
        let dx = widget_pt.x as f64 - self.pan.x as f64;
        let dy = widget_pt.y as f64 - self.pan.y as f64;
        let (ux, uy) = if self.axis_aligned() {
            (dx / self.zoom, dy / self.zoom)
        } else {
            let rx = dx * self.cos + dy * self.sin;
            let ry = -dx * self.sin + dy * self.cos;
            (rx / self.zoom, ry / self.zoom)
        };
        let doc_x = if self.mirrored_x {
            self.doc_size.x as f64 - ux
        } else {
            ux
        };
        Pos2::new(doc_x as f32, uy as f32)
    }

    pub fn map_document_rect(&self, rect: Rect) -> [Pos2; 4] {
        [
            self.map_to_widget(rect.left_top()),
            self.map_to_widget(rect.right_top()),
            self.map_to_widget(rect.right_bottom()),
            self.map_to_widget(rect.left_bottom()),
        ]
    }

    /// Bounding box of the full document in widget coordinates.
    pub fn document_widget_bounds(&self) -> Rect {
        Rect::from_min_size(self.pan + self.bounds_offset, self.extent)
    }

    /// Pan placing `doc_pt` exactly at `widget_pt` at this zoom and angle.
    pub fn pan_placing(&self, doc_pt: Pos2, widget_pt: Pos2) -> Pos2 {
        let mapped_origin = self.map_to_widget(doc_pt) - self.pan.to_vec2();
        Pos2::new(widget_pt.x - mapped_origin.x, widget_pt.y - mapped_origin.y)
    }

    pub fn doc_size(&self) -> Vec2 {
        self.doc_size
    }
}

/// Per-document viewport camera state (zoom, pan, rotation, mirror, resize re-anchor).
#[derive(Debug, Clone)]
pub struct CanvasViewState {
    pub zoom: f64,
    pub pan: Pos2,
    pub angle_deg: f64,
    pub mirrored_x: bool,
    pub initialized: bool,
    last_view_rect: Option<Rect>,
}

impl Default for CanvasViewState {
    fn default() -> Self {
        Self {
            zoom: 1.0,
            pan: Pos2::ZERO,
            angle_deg: 0.0,
            mirrored_x: false,
            initialized: false,
            last_view_rect: None,
        }
    }
}

impl CanvasViewState {
    pub fn transform(&self, doc_size: Vec2) -> CanvasViewTransform {
        CanvasViewTransform::new_with_mirror(
            self.zoom,
            self.pan,
            self.angle_deg,
            self.mirrored_x,
            doc_size,
        )
    }

    /// Toggle horizontal mirror view (Krita `M` shortcut), keeping viewport center anchored.
    pub fn toggle_mirror_x(&mut self, view_rect: Rect, doc_size: Vec2) {
        let old_tf = self.transform(doc_size);
        let center_doc = old_tf.map_to_document(view_rect.center());
        self.mirrored_x = !self.mirrored_x;
        let new_tf = self.transform(doc_size);
        self.pan = new_tf.pan_placing(center_doc, view_rect.center());
        self.recenter_fitting_axes(view_rect, doc_size);
    }

    pub fn view_zoom_pct(&self, ppp: f32) -> f64 {
        (self.zoom * ppp.max(0.5) as f64 * 100.0).clamp(MIN_VIEW_ZOOM_PCT, MAX_VIEW_ZOOM_PCT)
    }

    fn clamp_logical_zoom(logical_zoom: f64, ppp: f32) -> f64 {
        let p = ppp.max(0.5) as f64;
        let min_z = (MIN_VIEW_ZOOM_PCT / 100.0) / p;
        let max_z = (MAX_VIEW_ZOOM_PCT / 100.0) / p;
        logical_zoom.clamp(min_z, max_z)
    }

    /// Opening view: small documents open at 100% view zoom centered; large documents fit.
    pub fn fit_to_view_without_enlarging(&mut self, view_rect: Rect, doc_size: Vec2, ppp: f32) {
        let avail_w = (view_rect.width() - FIT_MARGIN_PX * 2.0).max(32.0) as f64;
        let avail_h = (view_rect.height() - FIT_MARGIN_PX * 2.0).max(32.0) as f64;
        let unit_tf = CanvasViewTransform::new(1.0, Pos2::ZERO, self.angle_deg, doc_size);
        let fit_z = (avail_w / unit_tf.extent().x.max(1.0) as f64)
            .min(avail_h / unit_tf.extent().y.max(1.0) as f64);
        let actual_z = 1.0 / ppp.max(0.5) as f64;
        self.zoom = Self::clamp_logical_zoom(fit_z.min(actual_z), ppp);
        self.center_document_in_view(view_rect, doc_size);
        self.initialized = true;
        self.last_view_rect = Some(view_rect);
    }

    /// Fit Screen: fits entire document (rotated or upright) inside `view_rect` with 10px margin.
    pub fn fit_to_view(&mut self, view_rect: Rect, doc_size: Vec2, ppp: f32) {
        let avail_w = (view_rect.width() - FIT_MARGIN_PX * 2.0).max(32.0) as f64;
        let avail_h = (view_rect.height() - FIT_MARGIN_PX * 2.0).max(32.0) as f64;
        let unit_tf = CanvasViewTransform::new(1.0, Pos2::ZERO, self.angle_deg, doc_size);
        let fit_z = (avail_w / unit_tf.extent().x.max(1.0) as f64)
            .min(avail_h / unit_tf.extent().y.max(1.0) as f64);
        self.zoom = Self::clamp_logical_zoom(fit_z, ppp);
        self.center_document_in_view(view_rect, doc_size);
        self.initialized = true;
        self.last_view_rect = Some(view_rect);
    }

    /// Fill Screen: larger axis ratio, centered.
    pub fn fill_to_view(&mut self, view_rect: Rect, doc_size: Vec2, ppp: f32) {
        let avail_w = view_rect.width().max(32.0) as f64;
        let avail_h = view_rect.height().max(32.0) as f64;
        let unit_tf = CanvasViewTransform::new(1.0, Pos2::ZERO, self.angle_deg, doc_size);
        let fill_z = (avail_w / unit_tf.extent().x.max(1.0) as f64)
            .max(avail_h / unit_tf.extent().y.max(1.0) as f64);
        self.zoom = Self::clamp_logical_zoom(fill_z, ppp);
        self.center_document_in_view(view_rect, doc_size);
        self.initialized = true;
        self.last_view_rect = Some(view_rect);
    }

    /// Set exact view zoom (%) keeping the view center anchored (or centered if document fits).
    pub fn set_view_zoom_centered(
        &mut self,
        view_zoom_pct: f64,
        ppp: f32,
        view_rect: Rect,
        doc_size: Vec2,
    ) {
        let old_tf = self.transform(doc_size);
        let center_doc = old_tf.map_to_document(view_rect.center());
        self.zoom = Self::clamp_logical_zoom((view_zoom_pct / 100.0) / ppp.max(0.5) as f64, ppp);
        let new_tf = self.transform(doc_size);
        self.pan = new_tf.pan_placing(center_doc, view_rect.center());
        self.recenter_fitting_axes(view_rect, doc_size);
        self.initialized = true;
        self.last_view_rect = Some(view_rect);
    }

    /// Zoom by `factor` anchored at `widget_pt` (clamped onto document frame like Patchy).
    pub fn zoom_at_widget_point(
        &mut self,
        widget_pt: Pos2,
        factor: f64,
        ppp: f32,
        view_rect: Rect,
        doc_size: Vec2,
    ) {
        let old_tf = self.transform(doc_size);
        let raw_doc = old_tf.map_to_document(widget_pt);
        let clamped_doc = Pos2::new(
            raw_doc.x.clamp(0.0, doc_size.x),
            raw_doc.y.clamp(0.0, doc_size.y),
        );
        let anchor_widget = old_tf.map_to_widget(clamped_doc);
        self.zoom = Self::clamp_logical_zoom(self.zoom * factor, ppp);
        let new_tf = self.transform(doc_size);
        self.pan = new_tf.pan_placing(clamped_doc, anchor_widget);
        self.recenter_fitting_axes(view_rect, doc_size);
        self.initialized = true;
        self.last_view_rect = Some(view_rect);
    }

    /// Zoom Marquee: fit `doc_rect` into `view_rect` with 10px margin.
    pub fn zoom_to_document_rect(
        &mut self,
        doc_rect: Rect,
        view_rect: Rect,
        doc_size: Vec2,
        ppp: f32,
    ) {
        let rw = doc_rect.width().max(2.0) as f64;
        let rh = doc_rect.height().max(2.0) as f64;
        let avail_w = (view_rect.width() - FIT_MARGIN_PX * 2.0).max(32.0) as f64;
        let avail_h = (view_rect.height() - FIT_MARGIN_PX * 2.0).max(32.0) as f64;
        let target_z = (avail_w / rw).min(avail_h / rh);
        self.zoom = Self::clamp_logical_zoom(target_z, ppp);
        let new_tf = self.transform(doc_size);
        self.pan = new_tf.pan_placing(doc_rect.center(), view_rect.center());
        self.initialized = true;
        self.last_view_rect = Some(view_rect);
    }

    /// Pivot view rotation about `view_rect.center()` keeping the document point there fixed.
    pub fn set_rotation_about_center(&mut self, angle_deg: f64, view_rect: Rect, doc_size: Vec2) {
        let old_tf = self.transform(doc_size);
        let center_doc = old_tf.map_to_document(view_rect.center());
        self.angle_deg = normalized_angle(angle_deg);
        let new_tf = self.transform(doc_size);
        self.pan = new_tf.pan_placing(center_doc, view_rect.center());
        self.initialized = true;
        self.last_view_rect = Some(view_rect);
    }

    pub fn center_document_in_view(&mut self, view_rect: Rect, doc_size: Vec2) {
        let tf = self.transform(doc_size);
        let ext = tf.extent();
        let top_left = Pos2::new(
            view_rect.center().x - ext.x * 0.5,
            view_rect.center().y - ext.y * 0.5,
        );
        self.pan = top_left - tf.bounds_offset();
    }

    fn recenter_fitting_axes(&mut self, view_rect: Rect, doc_size: Vec2) {
        let tf = self.transform(doc_size);
        let ext = tf.extent();
        let bounds = tf.document_widget_bounds();
        let mut new_tl = bounds.min;
        if ext.x <= view_rect.width() {
            new_tl.x = view_rect.center().x - ext.x * 0.5;
        }
        if ext.y <= view_rect.height() {
            new_tl.y = view_rect.center().y - ext.y * 0.5;
        }
        self.pan = new_tl - tf.bounds_offset();
    }

    /// Re-anchor cleanly when OS window or sidebar resizes.
    pub fn sync_viewport_resize(&mut self, view_rect: Rect, doc_size: Vec2, ppp: f32) {
        if !self.initialized {
            self.fit_to_view_without_enlarging(view_rect, doc_size, ppp);
            return;
        }
        if let Some(prev) = self.last_view_rect
            && ((prev.width() - view_rect.width()).abs() > 0.5
                || (prev.height() - view_rect.height()).abs() > 0.5
                || (prev.min - view_rect.min).length() > 0.5)
        {
            let tf = self.transform(doc_size);
            let center_doc = tf.map_to_document(prev.center());
            self.pan = tf.pan_placing(center_doc, view_rect.center());
            self.recenter_fitting_axes(view_rect, doc_size);
            self.last_view_rect = Some(view_rect);
        }
    }

    pub fn scroll_page(&mut self, dx_pages: f32, dy_pages: f32, view_rect: Rect, doc_size: Vec2) {
        let tf = self.transform(doc_size);
        let ext = tf.extent();
        if ext.x > view_rect.width() {
            self.pan.x -= dx_pages * view_rect.width() * 0.85;
        }
        if ext.y > view_rect.height() {
            self.pan.y -= dy_pages * view_rect.height() * 0.85;
        }
        self.constrain_pan(view_rect, doc_size);
    }

    pub fn scroll_to_corner(&mut self, top_left: bool, view_rect: Rect, doc_size: Vec2) {
        let tf = self.transform(doc_size);
        let ext = tf.extent();
        let mut target_tl = tf.document_widget_bounds().min;
        if ext.x > view_rect.width() {
            target_tl.x = if top_left {
                view_rect.left() + FIT_MARGIN_PX
            } else {
                view_rect.right() - FIT_MARGIN_PX - ext.x
            };
        }
        if ext.y > view_rect.height() {
            target_tl.y = if top_left {
                view_rect.top() + FIT_MARGIN_PX
            } else {
                view_rect.bottom() - FIT_MARGIN_PX - ext.y
            };
        }
        self.pan = target_tl - tf.bounds_offset();
    }

    pub fn constrain_pan(&mut self, view_rect: Rect, doc_size: Vec2) {
        if !self.pan.x.is_finite() || !self.pan.y.is_finite() {
            self.pan = Pos2::ZERO;
        }
        if !view_rect.is_finite() || view_rect.width() <= 0.0 || view_rect.height() <= 0.0 {
            return;
        }
        let tf = self.transform(doc_size);
        let ext = tf.extent();
        let mut tl = tf.document_widget_bounds().min;
        let keep_x = 64.0_f32
            .min(ext.x * 0.5)
            .min(view_rect.width().max(1.0) * 0.4);
        let keep_y = 64.0_f32
            .min(ext.y * 0.5)
            .min(view_rect.height().max(1.0) * 0.4);
        let min_x = view_rect.left() + keep_x - ext.x;
        let max_x = view_rect.right() - keep_x;
        let min_y = view_rect.top() + keep_y - ext.y;
        let max_y = view_rect.bottom() - keep_y;
        let (lo_x, hi_x) = if min_x <= max_x {
            (min_x, max_x)
        } else {
            (max_x, min_x)
        };
        let (lo_y, hi_y) = if min_y <= max_y {
            (min_y, max_y)
        } else {
            (max_y, min_y)
        };
        tl.x = tl.x.clamp(lo_x, hi_x);
        tl.y = tl.y.clamp(lo_y, hi_y);
        self.pan = tl - tf.bounds_offset();
    }
}

/// Paint a sharp rotated (or upright) filled + stroked document quad.
pub fn paint_doc_quad(painter: &Painter, corners: [Pos2; 4], fill: Color32, stroke: Stroke) {
    if fill.a() > 0 {
        painter.add(Shape::convex_polygon(corners.to_vec(), fill, Stroke::NONE));
    }
    if stroke.width > 0.0 {
        painter.add(Shape::closed_line(corners.to_vec(), stroke));
    }
}

/// Draw one texture across the document quad.
///
/// Shared by the per-layer, flattened and channel-view display paths so every path uses the same
/// vertex order and UV mapping.
pub fn paint_full_texture_mesh(
    painter: &Painter,
    texture: egui::TextureId,
    corners: &[Pos2; 4],
    tint: Color32,
) {
    let mut mesh = egui::Mesh::with_texture(texture);
    let uvs = [
        Pos2::new(0.0, 0.0),
        Pos2::new(1.0, 0.0),
        Pos2::new(1.0, 1.0),
        Pos2::new(0.0, 1.0),
    ];
    for (pos, uv) in corners.iter().zip(uvs.iter()) {
        mesh.vertices.push(egui::epaint::Vertex {
            pos: *pos,
            uv: *uv,
            color: tint,
        });
    }
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(0, 2, 3);
    painter.add(egui::Shape::mesh(mesh));
}

/// Paint crisp `1px` pixel grid lines when `view_zoom_pct >= 600%` and upright.
pub fn paint_pixel_grid(
    painter: &Painter,
    clip_rect: Rect,
    tf: &CanvasViewTransform,
    view_zoom_pct: f64,
) {
    if view_zoom_pct < PIXEL_GRID_MIN_ZOOM_PCT || !tf.axis_aligned() {
        return;
    }
    let doc_tl = tf.map_to_document(clip_rect.left_top());
    let doc_br = tf.map_to_document(clip_rect.right_bottom());
    let x0 = (doc_tl.x.floor() as i32).max(1);
    let x1 = (doc_br.x.ceil() as i32).min(tf.doc_size().x as i32 - 1);
    let y0 = (doc_tl.y.floor() as i32).max(1);
    let y1 = (doc_br.y.ceil() as i32).min(tf.doc_size().y as i32 - 1);

    let grid_color = Color32::from_rgba_unmultiplied(128, 128, 128, 95);
    let stroke = Stroke::new(1.0, grid_color);
    let bounds = tf.document_widget_bounds().intersect(clip_rect);
    if bounds.width() <= 0.0 || bounds.height() <= 0.0 {
        return;
    }
    for x in x0..=x1 {
        let sx = tf.map_to_widget(Pos2::new(x as f32, 0.0)).x.round() + 0.5;
        painter.line_segment(
            [Pos2::new(sx, bounds.top()), Pos2::new(sx, bounds.bottom())],
            stroke,
        );
    }
    for y in y0..=y1 {
        let sy = tf.map_to_widget(Pos2::new(0.0, y as f32)).y.round() + 0.5;
        painter.line_segment(
            [Pos2::new(bounds.left(), sy), Pos2::new(bounds.right(), sy)],
            stroke,
        );
    }
}

/// Paint Patchy-style dynamic rulers with adaptive tick spacing & live cursor position markers.
pub fn paint_dynamic_rulers(
    painter: &Painter,
    avail_rect: Rect,
    ruler_top_h: f32,
    ruler_left_w: f32,
    tf: &CanvasViewTransform,
    cursor_doc_pos: Option<Pos2>,
    p: PaletteTokens,
) {
    let corner = Rect::from_min_size(avail_rect.min, Vec2::new(ruler_left_w, ruler_top_h));
    let top_ruler = Rect::from_min_max(
        Pos2::new(avail_rect.left() + ruler_left_w, avail_rect.top()),
        Pos2::new(avail_rect.right(), avail_rect.top() + ruler_top_h),
    );
    let left_ruler = Rect::from_min_max(
        Pos2::new(avail_rect.left(), avail_rect.top() + ruler_top_h),
        Pos2::new(avail_rect.left() + ruler_left_w, avail_rect.bottom()),
    );

    painter.rect_filled(corner, CornerRadius::ZERO, p.bg_elevated);
    painter.rect_filled(top_ruler, CornerRadius::ZERO, p.bg_surface);
    painter.rect_filled(left_ruler, CornerRadius::ZERO, p.bg_surface);

    let tick_stroke = Stroke::new(1.0, p.text_muted);
    let font = FontId::proportional(9.5);

    if tf.axis_aligned() {
        // Choose clean 1-2-5 major tick step so labels sit ~65-110px apart
        let target_doc_step = 75.0 / tf.zoom().max(1e-4);
        let step = choose_ruler_step(target_doc_step);
        let sub_step = step / 5.0;

        let top_p = painter.with_clip_rect(top_ruler);
        let doc_x0 = (tf.map_to_document(top_ruler.left_top()).x as f64 / step).floor() * step;
        let doc_x1 = (tf.map_to_document(top_ruler.right_top()).x as f64 / step).ceil() * step;
        let mut x = doc_x0;
        while x <= doc_x1 {
            let sx = tf.map_to_widget(Pos2::new(x as f32, 0.0)).x;
            top_p.line_segment(
                [
                    Pos2::new(sx, top_ruler.bottom() - 8.0),
                    Pos2::new(sx, top_ruler.bottom()),
                ],
                tick_stroke,
            );
            top_p.text(
                Pos2::new(sx + 3.0, top_ruler.top() + 2.0),
                Align2::LEFT_TOP,
                format!("{:.0}", x),
                font.clone(),
                p.text_muted,
            );
            for k in 1..5 {
                let sub_x = tf
                    .map_to_widget(Pos2::new((x + sub_step * k as f64) as f32, 0.0))
                    .x;
                top_p.line_segment(
                    [
                        Pos2::new(sub_x, top_ruler.bottom() - 4.0),
                        Pos2::new(sub_x, top_ruler.bottom()),
                    ],
                    tick_stroke,
                );
            }
            x += step;
        }

        let left_p = painter.with_clip_rect(left_ruler);
        let doc_y0 = (tf.map_to_document(left_ruler.left_top()).y as f64 / step).floor() * step;
        let doc_y1 = (tf.map_to_document(left_ruler.left_bottom()).y as f64 / step).ceil() * step;
        let mut y = doc_y0;
        while y <= doc_y1 {
            let sy = tf.map_to_widget(Pos2::new(0.0, y as f32)).y;
            left_p.line_segment(
                [
                    Pos2::new(left_ruler.right() - 8.0, sy),
                    Pos2::new(left_ruler.right(), sy),
                ],
                tick_stroke,
            );
            left_p.text(
                Pos2::new(left_ruler.left() + 2.0, sy + 2.0),
                Align2::LEFT_TOP,
                format!("{:.0}", y),
                font.clone(),
                p.text_muted,
            );
            for k in 1..5 {
                let sub_y = tf
                    .map_to_widget(Pos2::new(0.0, (y + sub_step * k as f64) as f32))
                    .y;
                left_p.line_segment(
                    [
                        Pos2::new(left_ruler.right() - 4.0, sub_y),
                        Pos2::new(left_ruler.right(), sub_y),
                    ],
                    tick_stroke,
                );
            }
            y += step;
        }

        // Cursor position indicator lines on rulers
        if let Some(cdoc) = cursor_doc_pos {
            let cscreen = tf.map_to_widget(cdoc);
            let accent = Stroke::new(1.5, p.accent);
            if top_ruler.x_range().contains(cscreen.x) {
                top_p.line_segment(
                    [
                        Pos2::new(cscreen.x, top_ruler.top()),
                        Pos2::new(cscreen.x, top_ruler.bottom()),
                    ],
                    accent,
                );
            }
            if left_ruler.y_range().contains(cscreen.y) {
                left_p.line_segment(
                    [
                        Pos2::new(left_ruler.left(), cscreen.y),
                        Pos2::new(left_ruler.right(), cscreen.y),
                    ],
                    accent,
                );
            }
        }
    }

    let border = Stroke::new(1.0, p.border);
    painter.line_segment([top_ruler.left_bottom(), top_ruler.right_bottom()], border);
    painter.line_segment([left_ruler.right_top(), left_ruler.right_bottom()], border);
    painter.line_segment([corner.left_bottom(), corner.right_bottom()], border);
    painter.line_segment([corner.right_top(), corner.right_bottom()], border);
}

fn choose_ruler_step(target: f64) -> f64 {
    let mag = 10.0_f64.powf(target.max(1.0).log10().floor());
    for m in [1.0, 2.0, 5.0, 10.0] {
        let s = mag * m;
        if s >= target {
            return s.max(5.0);
        }
    }
    (mag * 10.0).max(5.0)
}

/// Paint Patchy-style Compass HUD at viewport center while actively rotating the view.
pub fn paint_compass_hud(painter: &Painter, view_rect: Rect, angle_deg: f64, p: PaletteTokens) {
    let center = view_rect.center();
    let radius = 34.0;
    painter.circle_filled(
        center,
        radius,
        Color32::from_rgba_unmultiplied(p.bg_surface.r(), p.bg_surface.g(), p.bg_surface.b(), 220),
    );
    painter.circle_stroke(center, radius, Stroke::new(1.5, p.border_strong));

    // North arrow rotated by `angle_deg`
    let (cos, sin) = exact_cos_sin(angle_deg);
    let tip = Pos2::new(
        center.x + (sin * (radius - 6.0) as f64) as f32,
        center.y - (cos * (radius - 6.0) as f64) as f32,
    );
    let tail = Pos2::new(
        center.x - (sin * (radius - 10.0) as f64) as f32,
        center.y + (cos * (radius - 10.0) as f64) as f32,
    );
    painter.line_segment([center, tail], Stroke::new(2.0, p.text_muted));
    painter.line_segment([center, tip], Stroke::new(2.5, p.danger));
    painter.circle_filled(center, 3.0, p.text_primary);

    // Angle readout pill below compass
    let label_rect = Rect::from_center_size(
        Pos2::new(center.x, center.y + radius + 14.0),
        Vec2::new(62.0, 20.0),
    );
    painter.rect_filled(label_rect, CornerRadius::ZERO, p.bg_elevated);
    painter.rect_stroke(
        label_rect,
        CornerRadius::ZERO,
        Stroke::new(1.0, p.border_strong),
        StrokeKind::Inside,
    );
    painter.text(
        label_rect.center(),
        Align2::CENTER_CENTER,
        format!("{:.1}°", angle_deg),
        FontId::proportional(11.0),
        p.text_primary,
    );
}

#[derive(Debug, Default, Clone, Copy, PartialEq)]
pub struct StatusZoomOutcome {
    pub set_zoom_pct: Option<f64>,
    pub fit_screen: bool,
}

/// Patchy-style Status Bar Zoom Box (wheel ladder, horizontal drag scrub, preset menu, Fit button).
pub fn status_zoom_control(ui: &mut Ui, view_zoom_pct: f64, fit_label: &str) -> StatusZoomOutcome {
    let p = sharp_palette(ui.ctx());
    let mut out = StatusZoomOutcome::default();

    let box_w = 72.0;
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(box_w, 18.0), Sense::click_and_drag());
    if resp.hovered() || resp.dragged() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
    }
    if resp.dragged() {
        let factor = ZOOM_DRAG_FACTOR_PER_PX.powf(resp.drag_delta().x as f64);
        out.set_zoom_pct =
            Some((view_zoom_pct * factor).clamp(MIN_VIEW_ZOOM_PCT, MAX_VIEW_ZOOM_PCT));
    }
    if resp.hovered() {
        let sy = ui.ctx().input(|i| i.smooth_scroll_delta.y);
        if sy.abs() > 0.5 {
            out.set_zoom_pct = Some(next_zoom_ladder_step(view_zoom_pct, sy > 0.0));
        }
    }

    ui.painter()
        .rect_filled(rect, CornerRadius::ZERO, p.bg_elevated);
    ui.painter().rect_stroke(
        rect,
        CornerRadius::ZERO,
        Stroke::new(
            1.0,
            if resp.hovered() {
                p.accent
            } else {
                p.border_strong
            },
        ),
        StrokeKind::Inside,
    );
    ui.painter().text(
        Pos2::new(rect.left() + 6.0, rect.center().y),
        Align2::LEFT_CENTER,
        format_zoom_pct(view_zoom_pct),
        egui::TextStyle::Small.resolve(ui.style()),
        p.text_primary,
    );

    // Preset menu button (chevron)
    let chev_rect = Rect::from_min_max(
        Pos2::new(rect.right() - 16.0, rect.top()),
        rect.right_bottom(),
    );
    paint_svg_icon(
        ui.painter(),
        Rect::from_center_size(chev_rect.center(), Vec2::splat(10.0)),
        PainterIcon::ChevronUp,
        p.text_muted,
    );

    let popup_id = ui.scope_id().with("status_zoom_presets");
    if resp.clicked() {
        ui.ctx().data_mut(|d| {
            let open = d.get_temp::<bool>(popup_id).unwrap_or(false);
            d.insert_temp(popup_id, !open);
        });
    }
    let is_open = ui
        .ctx()
        .data(|d| d.get_temp::<bool>(popup_id).unwrap_or(false));
    if is_open {
        let menu_h = STATUS_ZOOM_PRESETS_PCT.len() as f32 * 22.0 + 4.0;
        let menu_pos = Pos2::new(rect.left(), rect.top() - menu_h - 2.0);
        egui::Area::new(egui::Id::unique("status_zoom_popup"))
            .order(egui::Order::Foreground)
            .fixed_pos(menu_pos)
            .show(ui.ctx(), |ui| {
                egui::Frame::NONE
                    .fill(p.bg_surface)
                    .stroke(Stroke::new(1.0, p.border_strong))
                    .inner_margin(egui::Margin::symmetric(0, 2))
                    .show(ui, |ui| {
                        ui.set_width(88.0);
                        ui.spacing_mut().item_spacing = Vec2::ZERO;
                        for &preset in STATUS_ZOOM_PRESETS_PCT {
                            let (r, b) =
                                ui.allocate_exact_size(Vec2::new(88.0, 22.0), Sense::click());
                            let active = (view_zoom_pct - preset).abs() < 0.2;
                            if b.hovered() {
                                ui.painter().rect_filled(r, CornerRadius::ZERO, p.bg_hover);
                            } else if active {
                                ui.painter()
                                    .rect_filled(r, CornerRadius::ZERO, p.bg_selected);
                            }
                            ui.painter().text(
                                Pos2::new(r.left() + 8.0, r.center().y),
                                Align2::LEFT_CENTER,
                                format_zoom_pct(preset),
                                egui::TextStyle::Small.resolve(ui.style()),
                                p.text_primary,
                            );
                            if b.clicked() {
                                out.set_zoom_pct = Some(preset);
                                ui.ctx().data_mut(|d| d.insert_temp(popup_id, false));
                            }
                        }
                    });
            });
    }

    ui.add_space(4.0);
    let (fit_rect, fit_resp) = ui.allocate_exact_size(Vec2::new(30.0, 18.0), Sense::click());
    if fit_resp.hovered() {
        ui.painter()
            .rect_filled(fit_rect, CornerRadius::ZERO, p.bg_hover);
    }
    ui.painter().text(
        fit_rect.center(),
        Align2::CENTER_CENTER,
        "Fit",
        egui::TextStyle::Small.resolve(ui.style()),
        if fit_resp.hovered() {
            p.text_primary
        } else {
            p.text_secondary
        },
    );
    if fit_resp.on_hover_text(fit_label).clicked() {
        out.fit_screen = true;
    }

    out
}

/// Pure UI representation of a Bézier selection anchor node for canvas overlay painting.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct UiSelectionBezierNode {
    pub pos: [f32; 2],
    pub h_in: [f32; 2],
    pub h_out: [f32; 2],
    pub smooth: bool,
}

/// Draw a live Bézier Selection path preview with cubic segments, anchor squares, and control handles.
pub fn paint_bezier_selection_preview_overlay(
    painter: &Painter,
    tf: &CanvasViewTransform,
    nodes: &[UiSelectionBezierNode],
    cursor_doc: Option<Pos2>,
    close_snap_radius_px: f32,
) {
    if nodes.is_empty() {
        return;
    }
    let dark = Stroke::new(2.0, Color32::from_rgba_unmultiplied(0, 0, 0, 210));
    let light = Stroke::new(1.0, Color32::WHITE);
    let handle_stroke = Stroke::new(1.0, Color32::from_rgb(70, 175, 255));

    // Sample cubic segments between consecutive anchors.
    let mut poly: Vec<Pos2> = Vec::new();
    for pair in nodes.windows(2) {
        let a = &pair[0];
        let b = &pair[1];
        let p0 = Pos2::new(a.pos[0], a.pos[1]);
        let p1 = Pos2::new(a.h_out[0], a.h_out[1]);
        let p3 = Pos2::new(b.pos[0], b.pos[1]);
        let p2 = Pos2::new(b.h_in[0], b.h_in[1]);
        const STEPS: usize = 20;
        for s in 0..=STEPS {
            let t = s as f32 / STEPS as f32;
            let u = 1.0 - t;
            let x = u * u * u * p0.x
                + 3.0 * u * u * t * p1.x
                + 3.0 * u * t * t * p2.x
                + t * t * t * p3.x;
            let y = u * u * u * p0.y
                + 3.0 * u * u * t * p1.y
                + 3.0 * u * t * t * p2.y
                + t * t * t * p3.y;
            poly.push(tf.map_to_widget(Pos2::new(x, y)));
        }
    }
    if poly.len() >= 2 {
        painter.add(Shape::line(poly.clone(), dark));
        painter.add(Shape::line(poly, light));
    }

    // Rubber-band line from last anchor to cursor.
    if let (Some(last), Some(cur)) = (nodes.last(), cursor_doc) {
        let a = tf.map_to_widget(Pos2::new(last.pos[0], last.pos[1]));
        let b = tf.map_to_widget(cur);
        painter.line_segment([a, b], dark);
        painter.line_segment([a, b], light);
    }

    // Draw control handles and anchor squares.
    let first_screen = tf.map_to_widget(Pos2::new(nodes[0].pos[0], nodes[0].pos[1]));
    let snap_close = nodes.len() >= 3
        && cursor_doc
            .is_some_and(|c| tf.map_to_widget(c).distance(first_screen) <= close_snap_radius_px);

    for (idx, n) in nodes.iter().enumerate() {
        let anchor = tf.map_to_widget(Pos2::new(n.pos[0], n.pos[1]));
        for h in [n.h_in, n.h_out] {
            if (h[0] - n.pos[0]).hypot(h[1] - n.pos[1]) > 0.5 {
                let hp = tf.map_to_widget(Pos2::new(h[0], h[1]));
                painter.line_segment([anchor, hp], handle_stroke);
                painter.circle_filled(hp, 3.0, Color32::from_rgb(70, 175, 255));
            }
        }
        let half = if idx == 0 && snap_close { 4.5 } else { 3.0 };
        let fill = if idx == 0 && snap_close {
            Color32::from_rgb(80, 220, 120)
        } else {
            Color32::WHITE
        };
        let rect = Rect::from_center_size(anchor, Vec2::splat(half * 2.0));
        painter.rect_filled(rect, 0.0, fill);
        painter.rect_stroke(
            rect,
            0.0,
            Stroke::new(1.0, Color32::BLACK),
            StrokeKind::Outside,
        );
    }
}

/// Draw a high-contrast (black outer + white inner) elliptical marquee preview in widget space
/// by transforming sampled document-space ellipse points through `tf` (handles rotation/mirror).
pub fn paint_ellipse_selection_preview_overlay(
    painter: &Painter,
    tf: &CanvasViewTransform,
    a: Pos2,
    b: Pos2,
) {
    let doc_rect = Rect::from_two_pos(a, b);
    let rx = doc_rect.width() * 0.5;
    let ry = doc_rect.height() * 0.5;
    if rx < 0.25 && ry < 0.25 {
        return;
    }
    let center = doc_rect.center();
    const SEGMENTS: usize = 64;
    let mut pts = Vec::with_capacity(SEGMENTS);
    for i in 0..SEGMENTS {
        let theta = (i as f32 / SEGMENTS as f32) * std::f32::consts::TAU;
        let doc_pt = Pos2::new(center.x + rx * theta.cos(), center.y + ry * theta.sin());
        pts.push(tf.map_to_widget(doc_pt));
    }
    painter.add(Shape::closed_line(
        pts.clone(),
        Stroke::new(2.0, Color32::BLACK),
    ));
    painter.add(Shape::closed_line(pts, Stroke::new(1.0, Color32::WHITE)));
}

/// Draw a live Polygonal Lasso polyline preview with vertex handles and a rubber-band segment
/// to the current hovered document point.
pub fn paint_polygonal_lasso_preview_overlay(
    painter: &Painter,
    tf: &CanvasViewTransform,
    points: &[(f32, f32)],
    hover_doc_pt: Option<Pos2>,
    accent: Color32,
) {
    if points.is_empty() {
        return;
    }
    let mut screen_pts: Vec<Pos2> = points
        .iter()
        .filter(|&&(x, y)| x.is_finite() && y.is_finite())
        .map(|&(x, y)| tf.map_to_widget(Pos2::new(x, y)))
        .filter(|p| p.x.is_finite() && p.y.is_finite())
        .collect();
    if screen_pts.is_empty() {
        return;
    }
    if let Some(hp) = hover_doc_pt
        && hp.x.is_finite()
        && hp.y.is_finite()
    {
        let sp = tf.map_to_widget(hp);
        if sp.x.is_finite() && sp.y.is_finite() {
            screen_pts.push(sp);
        }
    }
    if screen_pts.len() >= 2 {
        painter.add(Shape::line(
            screen_pts.clone(),
            Stroke::new(2.0, Color32::BLACK),
        ));
        painter.add(Shape::line(screen_pts, Stroke::new(1.0, Color32::WHITE)));
    }

    // Check if cursor is within close-snap threshold of first vertex
    let first_screen = tf.map_to_widget(Pos2::new(points[0].0, points[0].1));
    let snap_close = points.len() >= 3
        && hover_doc_pt.is_some_and(|hp| tf.map_to_widget(hp).distance(first_screen) <= 8.0);

    for (idx, &(x, y)) in points.iter().enumerate() {
        let sp = tf.map_to_widget(Pos2::new(x, y));
        let half = if idx == 0 && snap_close { 4.0 } else { 2.5 };
        let fill = if idx == 0 && snap_close {
            accent
        } else {
            Color32::WHITE
        };
        let r = Rect::from_center_size(sp, Vec2::splat(half * 2.0));
        painter.rect_filled(r, CornerRadius::ZERO, fill);
        painter.rect_stroke(
            r,
            CornerRadius::ZERO,
            Stroke::new(1.0, Color32::BLACK),
            StrokeKind::Outside,
        );
    }
}

/// Convert a document-space AABB `[min_x, min_y, max_x, max_y]` into 4 screen-space corners
/// `[TL, TR, BR, BL]` compatible with `hit_test_transform_handle`.
pub fn passive_transform_screen_corners(tf: &CanvasViewTransform, bounds: [f32; 4]) -> [Pos2; 4] {
    [
        tf.map_to_widget(Pos2::new(bounds[0], bounds[1])),
        tf.map_to_widget(Pos2::new(bounds[2], bounds[1])),
        tf.map_to_widget(Pos2::new(bounds[2], bounds[3])),
        tf.map_to_widget(Pos2::new(bounds[0], bounds[3])),
    ]
}

/// Paint the Move Tool hover outline around the layer/group that clicking will pick.
pub fn paint_move_hover_outline_overlay(
    painter: &Painter,
    tf: &CanvasViewTransform,
    bounds: [f32; 4],
    accent: Color32,
) {
    let corners = passive_transform_screen_corners(tf, bounds);
    let hover_color = Color32::from_rgba_unmultiplied(accent.r(), accent.g(), accent.b(), 190);
    let stroke = Stroke::new(1.25, hover_color);
    for i in 0..4 {
        painter.line_segment([corners[i], corners[(i + 1) % 4]], stroke);
    }
}

/// Paint the Move Tool rubber-band marquee selection rectangle + live outlines on matching layers.
pub fn paint_move_marquee_overlay_ui(
    painter: &Painter,
    tf: &CanvasViewTransform,
    a_doc: Pos2,
    b_doc: Pos2,
    preview_bounds: &[[f32; 4]],
    accent: Color32,
) {
    for &b in preview_bounds {
        paint_move_hover_outline_overlay(painter, tf, b, accent);
    }
    let pa = tf.map_to_widget(a_doc);
    let pb = tf.map_to_widget(b_doc);
    let rect = Rect::from_two_pos(pa, pb);
    let fill = Color32::from_rgba_unmultiplied(accent.r(), accent.g(), accent.b(), 36);
    painter.rect_filled(rect, CornerRadius::ZERO, fill);
    painter.rect_stroke(
        rect,
        CornerRadius::ZERO,
        Stroke::new(1.0, accent),
        StrokeKind::Inside,
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn view_transform_round_trips_at_upright_and_rotated_angles() {
        let doc_size = Vec2::new(1920.0, 1080.0);
        for mirrored in [false, true] {
            for angle in [0.0, 30.0, 90.0, -63.5, 180.0] {
                let tf = CanvasViewTransform::new_with_mirror(
                    1.75,
                    Pos2::new(140.0, 85.0),
                    angle,
                    mirrored,
                    doc_size,
                );
                let pt = Pos2::new(420.5, 310.25);
                let screen = tf.map_to_widget(pt);
                let back = tf.map_to_document(screen);
                assert!(
                    (back.x - pt.x).abs() < 1e-3,
                    "x mismatch at {angle} mirrored={mirrored}"
                );
                assert!(
                    (back.y - pt.y).abs() < 1e-3,
                    "y mismatch at {angle} mirrored={mirrored}"
                );
            }
        }
    }

    #[test]
    fn zoom_ladder_steps_cleanly_up_and_down() {
        assert_eq!(next_zoom_ladder_step(100.0, true), 200.0);
        assert_eq!(next_zoom_ladder_step(200.0, false), 100.0);
        assert_eq!(next_zoom_ladder_step(100.0, false), 66.67);
        assert_eq!(next_zoom_ladder_step(150.0, true), 200.0);
    }

    #[test]
    fn opening_view_fits_large_and_keeps_small_at_actual_size() {
        let vp = Rect::from_min_size(Pos2::ZERO, Vec2::new(1000.0, 800.0));
        let mut st_small = CanvasViewState::default();
        st_small.fit_to_view_without_enlarging(vp, Vec2::new(400.0, 300.0), 1.0);
        assert!((st_small.view_zoom_pct(1.0) - 100.0).abs() < 0.1);

        let mut st_large = CanvasViewState::default();
        st_large.fit_to_view_without_enlarging(vp, Vec2::new(4000.0, 2000.0), 1.0);
        assert!(st_large.view_zoom_pct(1.0) < 30.0);

        // Constrain pan must never panic even at tiny zoom levels
        st_small.zoom = 0.01;
        st_small.pan = Pos2::new(-5000.0, 5000.0);
        st_small.constrain_pan(vp, Vec2::new(400.0, 300.0));
        assert!(st_small.pan.x.is_finite() && st_small.pan.y.is_finite());
    }

    #[test]
    fn passive_transform_screen_corners_maps_tl_tr_br_bl() {
        let tf = CanvasViewTransform::new(2.0, Pos2::new(10.0, 20.0), 0.0, Vec2::new(200.0, 100.0));
        let bounds = [5.0, 10.0, 55.0, 40.0];
        let corners = passive_transform_screen_corners(&tf, bounds);
        assert_eq!(corners[0], tf.map_to_widget(Pos2::new(5.0, 10.0)));
        assert_eq!(corners[1], tf.map_to_widget(Pos2::new(55.0, 10.0)));
        assert_eq!(corners[2], tf.map_to_widget(Pos2::new(55.0, 40.0)));
        assert_eq!(corners[3], tf.map_to_widget(Pos2::new(5.0, 40.0)));
    }

    #[test]
    fn selection_and_move_overlays_paint_in_egui_pass() {
        let ctx = egui::Context::default();
        let tf =
            CanvasViewTransform::new(1.5, Pos2::new(40.0, 30.0), 15.0, Vec2::new(400.0, 300.0));

        let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
            let painter = ui.painter();

            // Empty inputs should early-return cleanly
            paint_bezier_selection_preview_overlay(painter, &tf, &[], None, 8.0);
            paint_ellipse_selection_preview_overlay(
                painter,
                &tf,
                Pos2::new(10.0, 10.0),
                Pos2::new(10.1, 10.1),
            );
            paint_polygonal_lasso_preview_overlay(painter, &tf, &[], None, Color32::LIGHT_BLUE);

            // Non-empty Bezier selection with handles + snap-close hover
            let nodes = [
                UiSelectionBezierNode {
                    pos: [10.0, 10.0],
                    h_in: [10.0, 10.0],
                    h_out: [30.0, 10.0],
                    smooth: true,
                },
                UiSelectionBezierNode {
                    pos: [60.0, 40.0],
                    h_in: [40.0, 40.0],
                    h_out: [60.0, 40.0],
                    smooth: false,
                },
                UiSelectionBezierNode {
                    pos: [30.0, 80.0],
                    h_in: [30.0, 80.0],
                    h_out: [30.0, 80.0],
                    smooth: false,
                },
            ];
            paint_bezier_selection_preview_overlay(
                painter,
                &tf,
                &nodes,
                Some(Pos2::new(11.0, 11.0)),
                8.0,
            );

            // Ellipse selection preview
            paint_ellipse_selection_preview_overlay(
                painter,
                &tf,
                Pos2::new(20.0, 20.0),
                Pos2::new(120.0, 90.0),
            );

            // Polygonal lasso preview with finite filtering and close-snap
            paint_polygonal_lasso_preview_overlay(
                painter,
                &tf,
                &[(10.0, 10.0), (50.0, 15.0), (40.0, 60.0)],
                Some(Pos2::new(11.0, 11.0)),
                Color32::from_rgb(0, 140, 255),
            );

            // Move hover outline and marquee overlay
            paint_move_hover_outline_overlay(
                painter,
                &tf,
                [10.0, 20.0, 110.0, 90.0],
                Color32::from_rgb(0, 140, 255),
            );
            paint_move_marquee_overlay_ui(
                painter,
                &tf,
                Pos2::new(0.0, 0.0),
                Pos2::new(150.0, 120.0),
                &[[10.0, 20.0, 110.0, 90.0], [120.0, 30.0, 180.0, 80.0]],
                Color32::from_rgb(0, 140, 255),
            );
        });
        output.textures_delta.clear();
        assert!(!output.shapes.is_empty());
    }
}
