//! Tier 3 Drawing & Vector Tools: Eyedropper, Flood Fill, Gradient, Parametric Shapes,
//! Cubic Bézier Pen & Vector Node Editing, plus Krita Quick Brush Resize & Color Sampler helpers.

use egui::{Color32, CornerRadius, Painter, Pos2, Rect, Shape, Stroke, StrokeKind, Ui, Vec2};
use painter_core::engine::{BezierNode, VectorShapeItem, flatten_bezier_path};
use painter_protocol::{
    BlendMode, GradientKind, GradientParams, GradientRepeat, GradientStop, ShapeKind, ToolId,
};
use painter_ui_components::{
    ButtonVariant, CanvasViewTransform, Strings, UiGradientStop, gradient_ramp_editor,
    paint_vector_nodes_overlay, sharp_button, sharp_checkbox, sharp_dropdown, sharp_palette,
    sharp_scrubber, sharp_segmented_control, toolbar_divider,
};

/// Tools that support Krita `Shift + Left-Drag` quick brush size resize.
pub fn is_brush_resize_tool(tool: ToolId) -> bool {
    matches!(
        tool,
        ToolId::Brush | ToolId::Eraser | ToolId::Clone | ToolId::Blur | ToolId::Dodge
    )
}

/// Tools that support Krita `Ctrl + Click/Drag` quick color sampling on canvas.
pub fn is_quick_sampler_host_tool(tool: ToolId) -> bool {
    matches!(
        tool,
        ToolId::Brush
            | ToolId::Eraser
            | ToolId::Fill
            | ToolId::Gradient
            | ToolId::Shape
            | ToolId::Pen
    )
}

/// Krita-style smooth proportional horizontal brush resize formula.
pub fn compute_quick_brush_size(start_size: f32, dx: f32) -> f32 {
    (start_size * (1.0 + dx / 120.0)).clamp(1.0, 500.0)
}

/// Snap the vector `start -> end` to the nearest 15° angle increment.
pub fn snap_angle_15_deg(start: [f32; 2], end: [f32; 2]) -> [f32; 2] {
    let dx = end[0] - start[0];
    let dy = end[1] - start[1];
    let len = dx.hypot(dy);
    if len <= 1e-4 {
        return end;
    }
    let step = std::f32::consts::PI / 12.0;
    let snapped = (dy.atan2(dx) / step).round() * step;
    [
        start[0] + len * snapped.cos(),
        start[1] + len * snapped.sin(),
    ]
}

/// Compute shape drag bounding corners `(p0, p1)` in document coordinates.
pub fn compute_shape_bounds(
    start: [f32; 2],
    end: [f32; 2],
    constrain_square: bool,
    from_center: bool,
) -> ([f32; 2], [f32; 2]) {
    let mut dx = end[0] - start[0];
    let mut dy = end[1] - start[1];
    if constrain_square {
        let side = dx.abs().max(dy.abs());
        dx = if dx < 0.0 { -side } else { side };
        dy = if dy < 0.0 { -side } else { side };
    }
    if from_center {
        (
            [start[0] - dx, start[1] - dy],
            [start[0] + dx, start[1] + dy],
        )
    } else {
        (start, [start[0] + dx, start[1] + dy])
    }
}

/// Localized label for a [`ShapeKind`].
pub fn shape_kind_label(s: &Strings, kind: ShapeKind) -> &'static str {
    match kind {
        ShapeKind::Line => s.shape_line,
        ShapeKind::Rectangle => s.shape_rect,
        ShapeKind::RoundedRect => s.shape_rounded_rect,
        ShapeKind::Ellipse => s.shape_ellipse,
        ShapeKind::Polygon => s.shape_polygon,
        ShapeKind::Star => s.shape_star,
    }
}

/// Eyedropper / Quick Color Sampler state.
pub struct EyedropperToolState {
    /// Sample kernel radius: 0 = 1×1, 1 = 3×3, 2 = 5×5.
    pub sample_radius: u32,
    pub sample_all_layers: bool,
    /// Live sampling ring HUD `(cursor_screen_pos, sampled_rgb)` while clicking/dragging.
    pub active_sample: Option<(Pos2, [u8; 3])>,
    /// Cached flattened document composite during a continuous eyedropper drag.
    pub cached_composite: Option<(u64, Vec<u8>)>,
}

impl Default for EyedropperToolState {
    fn default() -> Self {
        Self {
            sample_radius: 0,
            sample_all_layers: true,
            active_sample: None,
            cached_composite: None,
        }
    }
}

/// Flood Fill (Paint Bucket) tool state.
pub struct FillToolState {
    pub tolerance: u8,
    pub grow_px: u32,
    pub contiguous: bool,
    pub sample_all_layers: bool,
    /// `false` = Foreground color, `true` = Background color.
    pub use_bg_color: bool,
}

impl Default for FillToolState {
    fn default() -> Self {
        Self {
            tolerance: 24,
            grow_px: 0,
            contiguous: true,
            sample_all_layers: false,
            use_bg_color: false,
        }
    }
}

/// Gradient tool state.
pub struct GradientToolState {
    pub kind: GradientKind,
    pub repeat: GradientRepeat,
    pub reverse: bool,
    pub dither: bool,
    pub stops: Vec<UiGradientStop>,
    pub selected_stop: usize,
    pub preset_idx: usize,
    pub drag_start: Option<[f32; 2]>,
    pub drag_end: Option<[f32; 2]>,
}

impl GradientToolState {
    pub fn new(fg: [u8; 3], bg: [u8; 3]) -> Self {
        Self {
            kind: GradientKind::Linear,
            repeat: GradientRepeat::None,
            reverse: false,
            dither: true,
            stops: vec![
                UiGradientStop {
                    pos: 0.0,
                    color: fg,
                    alpha: 1.0,
                },
                UiGradientStop {
                    pos: 1.0,
                    color: bg,
                    alpha: 1.0,
                },
            ],
            selected_stop: 0,
            preset_idx: 0,
            drag_start: None,
            drag_end: None,
        }
    }

    pub fn apply_preset(&mut self, preset_idx: usize, fg: [u8; 3], bg: [u8; 3]) {
        self.preset_idx = preset_idx;
        self.stops = match preset_idx {
            0 => vec![
                UiGradientStop {
                    pos: 0.0,
                    color: fg,
                    alpha: 1.0,
                },
                UiGradientStop {
                    pos: 1.0,
                    color: bg,
                    alpha: 1.0,
                },
            ],
            1 => vec![
                UiGradientStop {
                    pos: 0.0,
                    color: fg,
                    alpha: 1.0,
                },
                UiGradientStop {
                    pos: 1.0,
                    color: fg,
                    alpha: 0.0,
                },
            ],
            2 => vec![
                UiGradientStop {
                    pos: 0.0,
                    color: [0, 0, 0],
                    alpha: 1.0,
                },
                UiGradientStop {
                    pos: 1.0,
                    color: [255, 255, 255],
                    alpha: 1.0,
                },
            ],
            _ => vec![
                UiGradientStop {
                    pos: 0.0,
                    color: [255, 0, 0],
                    alpha: 1.0,
                },
                UiGradientStop {
                    pos: 0.2,
                    color: [255, 220, 0],
                    alpha: 1.0,
                },
                UiGradientStop {
                    pos: 0.4,
                    color: [0, 210, 80],
                    alpha: 1.0,
                },
                UiGradientStop {
                    pos: 0.6,
                    color: [0, 190, 255],
                    alpha: 1.0,
                },
                UiGradientStop {
                    pos: 0.8,
                    color: [90, 60, 255],
                    alpha: 1.0,
                },
                UiGradientStop {
                    pos: 1.0,
                    color: [255, 0, 180],
                    alpha: 1.0,
                },
            ],
        };
        self.selected_stop = 0;
    }

    pub fn to_gradient_params(
        &self,
        start: [f32; 2],
        end: [f32; 2],
        opacity: f32,
    ) -> GradientParams {
        let stops = self
            .stops
            .iter()
            .map(|st| GradientStop {
                pos: st.pos as f64,
                color: st.color,
                alpha: st.alpha as f64,
            })
            .collect();
        GradientParams {
            start: [start[0] as f64, start[1] as f64],
            end: [end[0] as f64, end[1] as f64],
            stops,
            kind: self.kind,
            repeat: self.repeat,
            blend_mode: BlendMode::Normal,
            opacity,
            reverse: self.reverse,
            dither: self.dither,
        }
    }
}

/// Parametric Shape tool state.
pub struct ShapeToolState {
    pub kind: ShapeKind,
    pub fill_enabled: bool,
    pub stroke_enabled: bool,
    pub stroke_width: f32,
    pub corner_radius: f32,
    pub sides: u32,
    pub drag_start: Option<[f32; 2]>,
    pub drag_end: Option<[f32; 2]>,
    pub drag_shift: bool,
    pub drag_alt: bool,
}

impl Default for ShapeToolState {
    fn default() -> Self {
        Self {
            kind: ShapeKind::Rectangle,
            fill_enabled: true,
            stroke_enabled: true,
            stroke_width: 3.0,
            corner_radius: 12.0,
            sides: 5,
            drag_start: None,
            drag_end: None,
            drag_shift: false,
            drag_alt: false,
        }
    }
}

impl ShapeToolState {
    pub fn build_item(&self, id: u64, fg: [u8; 3], bg: [u8; 3]) -> Option<VectorShapeItem> {
        let start = self.drag_start?;
        let raw_end = self.drag_end?;
        if (raw_end[0] - start[0]).hypot(raw_end[1] - start[1]) < 0.5 {
            return None;
        }
        let fill_rgba = if self.fill_enabled {
            Some([fg[0], fg[1], fg[2], 255])
        } else {
            None
        };
        let stroke_col = if self.fill_enabled && self.kind != ShapeKind::Line {
            [bg[0], bg[1], bg[2], 255]
        } else {
            [fg[0], fg[1], fg[2], 255]
        };
        let stroke_rgba = if self.stroke_enabled || self.kind == ShapeKind::Line {
            Some(stroke_col)
        } else {
            None
        };
        let sw = self.stroke_width.clamp(1.0, 64.0);

        match self.kind {
            ShapeKind::Line => {
                let end = if self.drag_shift {
                    snap_angle_15_deg(start, raw_end)
                } else {
                    raw_end
                };
                Some(VectorShapeItem::from_line(id, start, end, stroke_col, sw))
            }
            ShapeKind::Rectangle => {
                let (p0, p1) = compute_shape_bounds(start, raw_end, self.drag_shift, self.drag_alt);
                Some(VectorShapeItem::from_rect(
                    id,
                    p0[0],
                    p0[1],
                    p1[0],
                    p1[1],
                    0.0,
                    fill_rgba,
                    stroke_rgba,
                    sw,
                ))
            }
            ShapeKind::RoundedRect => {
                let (p0, p1) = compute_shape_bounds(start, raw_end, self.drag_shift, self.drag_alt);
                Some(VectorShapeItem::from_rect(
                    id,
                    p0[0],
                    p0[1],
                    p1[0],
                    p1[1],
                    self.corner_radius.max(0.0),
                    fill_rgba,
                    stroke_rgba,
                    sw,
                ))
            }
            ShapeKind::Ellipse => {
                let (p0, p1) = compute_shape_bounds(start, raw_end, self.drag_shift, self.drag_alt);
                Some(VectorShapeItem::from_ellipse(
                    id,
                    p0[0],
                    p0[1],
                    p1[0],
                    p1[1],
                    fill_rgba,
                    stroke_rgba,
                    sw,
                ))
            }
            ShapeKind::Polygon => {
                let (p0, p1) = compute_shape_bounds(start, raw_end, self.drag_shift, self.drag_alt);
                let cx = (p0[0] + p1[0]) * 0.5;
                let cy = (p0[1] + p1[1]) * 0.5;
                let rx = (p1[0] - p0[0]).abs() * 0.5;
                let ry = (p1[1] - p0[1]).abs() * 0.5;
                Some(VectorShapeItem::from_polygon(
                    id,
                    cx,
                    cy,
                    rx,
                    ry,
                    self.sides.clamp(3, 24),
                    fill_rgba,
                    stroke_rgba,
                    sw,
                ))
            }
            ShapeKind::Star => {
                let (p0, p1) = compute_shape_bounds(start, raw_end, self.drag_shift, self.drag_alt);
                let cx = (p0[0] + p1[0]) * 0.5;
                let cy = (p0[1] + p1[1]) * 0.5;
                let rx = (p1[0] - p0[0]).abs() * 0.5;
                let ry = (p1[1] - p0[1]).abs() * 0.5;
                Some(VectorShapeItem::from_star(
                    id,
                    cx,
                    cy,
                    rx,
                    ry,
                    0.45,
                    self.sides.clamp(3, 24),
                    fill_rgba,
                    stroke_rgba,
                    sw,
                ))
            }
        }
    }
}

/// Active mode of the Pen (`P`) tool.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PenToolMode {
    #[default]
    DrawCurve,
    EditNodes,
}

/// Active node/handle drag target in Pen `EditNodes` mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PenNodeDragTarget {
    #[default]
    None,
    Anchor(usize),
    HandleIn(usize),
    HandleOut(usize),
}

/// Pen / Bézier Curve & Vector Node Editing state.
pub struct PenToolState {
    pub mode: PenToolMode,
    pub fill_enabled: bool,
    pub stroke_enabled: bool,
    pub stroke_width: f32,
    pub draft_doc_id: Option<u64>,
    pub draft_nodes: Vec<BezierNode>,
    pub dragging_new_node: bool,
    pub selected_item_idx: Option<usize>,
    pub selected_node_idx: Option<usize>,
    pub drag_target: PenNodeDragTarget,
    pub drag_before_pixels: Option<Vec<u8>>,
    /// Right-clicked anchor node `(item_idx, node_idx, screen_pos)` for node context popup.
    pub node_menu: Option<(usize, usize, Pos2)>,
}

impl Default for PenToolState {
    fn default() -> Self {
        Self {
            mode: PenToolMode::DrawCurve,
            fill_enabled: false,
            stroke_enabled: true,
            stroke_width: 3.0,
            draft_doc_id: None,
            draft_nodes: Vec::new(),
            dragging_new_node: false,
            selected_item_idx: None,
            selected_node_idx: None,
            drag_target: PenNodeDragTarget::None,
            drag_before_pixels: None,
            node_menu: None,
        }
    }
}

impl PenToolState {
    pub fn clear_draft(&mut self) {
        self.draft_doc_id = None;
        self.draft_nodes.clear();
        self.dragging_new_node = false;
    }

    pub fn build_draft_item(
        &self,
        id: u64,
        closed: bool,
        fg: [u8; 3],
        bg: [u8; 3],
    ) -> Option<VectorShapeItem> {
        if self.draft_nodes.len() < 2 {
            return None;
        }
        let fill = if self.fill_enabled && closed {
            Some([fg[0], fg[1], fg[2], 255])
        } else {
            None
        };
        let stroke_col = if self.fill_enabled && closed {
            [bg[0], bg[1], bg[2], 255]
        } else {
            [fg[0], fg[1], fg[2], 255]
        };
        let stroke = if self.stroke_enabled || !closed {
            Some(stroke_col)
        } else {
            None
        };
        Some(VectorShapeItem {
            id,
            closed,
            nodes: self.draft_nodes.clone(),
            fill,
            stroke,
            stroke_width: self.stroke_width.clamp(1.0, 64.0),
        })
    }
}

/// Options bar for `ToolId::Eyedropper`.
pub fn render_eyedropper_options(ui: &mut Ui, tool: &mut EyedropperToolState, s: &Strings) {
    let p = sharp_palette(ui.ctx());
    ui.label(
        egui::RichText::new(s.eyedropper_sample_size)
            .small()
            .color(p.text_secondary),
    );
    ui.allocate_ui(Vec2::new(144.0, 22.0), |ui| {
        sharp_segmented_control(
            ui,
            &mut tool.sample_radius,
            &[(0, "1×1"), (1, "3×3"), (2, "5×5")],
            22.0,
        );
    });
    toolbar_divider(ui);
    sharp_checkbox(ui, &mut tool.sample_all_layers, s.eyedropper_all_layers);
}

/// Options bar for `ToolId::Fill`.
pub fn render_fill_options(ui: &mut Ui, tool: &mut FillToolState, s: &Strings) {
    let p = sharp_palette(ui.ctx());
    let mut tol = tool.tolerance as f32;
    if sharp_scrubber(ui, s.fill_tolerance, &mut tol, 0.0..=255.0, "", 108.0) {
        tool.tolerance = tol.round().clamp(0.0, 255.0) as u8;
    }
    let mut grow = tool.grow_px as f32;
    if sharp_scrubber(ui, s.fill_grow_px, &mut grow, 0.0..=8.0, " px", 92.0) {
        tool.grow_px = grow.round().clamp(0.0, 8.0) as u32;
    }
    toolbar_divider(ui);
    sharp_checkbox(ui, &mut tool.contiguous, s.sel_contiguous);
    sharp_checkbox(ui, &mut tool.sample_all_layers, s.sel_sample_all_layers);
    toolbar_divider(ui);
    ui.label(
        egui::RichText::new(s.fill_source)
            .small()
            .color(p.text_secondary),
    );
    ui.allocate_ui(Vec2::new(96.0, 22.0), |ui| {
        sharp_segmented_control(
            ui,
            &mut tool.use_bg_color,
            &[(false, s.fill_fg), (true, s.fill_bg)],
            22.0,
        );
    });
}

/// Options bar for `ToolId::Gradient`.
pub fn render_gradient_options(
    ui: &mut Ui,
    tool: &mut GradientToolState,
    fg_color: [u8; 3],
    bg_color: [u8; 3],
    s: &Strings,
) {
    let p = sharp_palette(ui.ctx());

    ui.label(
        egui::RichText::new(s.grad_kind)
            .small()
            .color(p.text_secondary),
    );
    let kind_opts: Vec<(GradientKind, &str)> =
        GradientKind::ALL.iter().map(|&k| (k, k.label())).collect();
    sharp_dropdown(ui, "grad_kind_dd", &mut tool.kind, &kind_opts, 84.0);

    ui.label(
        egui::RichText::new(s.grad_repeat)
            .small()
            .color(p.text_secondary),
    );
    let repeat_opts: Vec<(GradientRepeat, &str)> = GradientRepeat::ALL
        .iter()
        .map(|&r| (r, r.label()))
        .collect();
    sharp_dropdown(ui, "grad_repeat_dd", &mut tool.repeat, &repeat_opts, 84.0);

    ui.label(
        egui::RichText::new(s.grad_preset)
            .small()
            .color(p.text_secondary),
    );
    let preset_opts = [
        (0usize, s.grad_preset_fg_bg),
        (1usize, s.grad_preset_fg_trans),
        (2usize, s.grad_preset_bw),
        (3usize, s.grad_preset_rainbow),
    ];
    let mut next_preset = tool.preset_idx;
    if sharp_dropdown(ui, "grad_preset_dd", &mut next_preset, &preset_opts, 112.0) {
        tool.apply_preset(next_preset, fg_color, bg_color);
    }

    toolbar_divider(ui);
    sharp_checkbox(ui, &mut tool.reverse, s.grad_reverse);
    sharp_checkbox(ui, &mut tool.dither, s.grad_dither);

    toolbar_divider(ui);
    let _ = ui
        .allocate_ui(Vec2::new(140.0, 26.0), |ui| {
            gradient_ramp_editor(
                ui,
                "grad_toolbar_ramp",
                &mut tool.stops,
                &mut tool.selected_stop,
            )
        })
        .response
        .on_hover_text(s.grad_add_hint);

    if let Some(stop) = tool.stops.get_mut(tool.selected_stop) {
        let mut alpha_pct = (stop.alpha * 100.0).round();
        if sharp_scrubber(
            ui,
            s.grad_stop_alpha,
            &mut alpha_pct,
            0.0..=100.0,
            "%",
            84.0,
        ) {
            stop.alpha = (alpha_pct / 100.0).clamp(0.0, 1.0);
        }
        if sharp_button(
            ui,
            s.fill_fg,
            None,
            ButtonVariant::Secondary,
            Vec2::new(36.0, 22.0),
        )
        .on_hover_text("Assign Foreground color to selected gradient stop")
        .clicked()
        {
            stop.color = fg_color;
        }
    }
}

/// Options bar for `ToolId::Shape`.
pub fn render_shape_options(ui: &mut Ui, tool: &mut ShapeToolState, s: &Strings) {
    let p = sharp_palette(ui.ctx());
    ui.label(
        egui::RichText::new(s.shape_kind)
            .small()
            .color(p.text_secondary),
    );
    let kind_opts: Vec<(ShapeKind, &str)> = ShapeKind::ALL
        .iter()
        .map(|&k| (k, shape_kind_label(s, k)))
        .collect();
    sharp_dropdown(ui, "shape_kind_dd", &mut tool.kind, &kind_opts, 112.0);
    toolbar_divider(ui);
    if tool.kind != ShapeKind::Line {
        sharp_checkbox(ui, &mut tool.fill_enabled, s.shape_fill);
        sharp_checkbox(ui, &mut tool.stroke_enabled, s.shape_stroke);
    }
    sharp_scrubber(
        ui,
        s.shape_stroke_width,
        &mut tool.stroke_width,
        1.0..=64.0,
        " px",
        104.0,
    );
    if tool.kind == ShapeKind::RoundedRect {
        toolbar_divider(ui);
        sharp_scrubber(
            ui,
            s.shape_corner_radius,
            &mut tool.corner_radius,
            0.0..=128.0,
            " px",
            108.0,
        );
    } else if matches!(tool.kind, ShapeKind::Polygon | ShapeKind::Star) {
        toolbar_divider(ui);
        let mut sides = tool.sides as f32;
        if sharp_scrubber(ui, s.shape_sides, &mut sides, 3.0..=24.0, "", 82.0) {
            tool.sides = sides.round().clamp(3.0, 24.0) as u32;
        }
    }
}

/// Options bar for `ToolId::Pen`.
pub fn render_pen_options(ui: &mut Ui, tool: &mut PenToolState, s: &Strings) {
    let p = sharp_palette(ui.ctx());
    let prev_mode = tool.mode;
    ui.allocate_ui(Vec2::new(196.0, 22.0), |ui| {
        sharp_segmented_control(
            ui,
            &mut tool.mode,
            &[
                (PenToolMode::DrawCurve, s.pen_draw_mode),
                (PenToolMode::EditNodes, s.pen_node_edit),
            ],
            22.0,
        );
    });
    if tool.mode != prev_mode {
        tool.clear_draft();
        tool.drag_target = PenNodeDragTarget::None;
        tool.node_menu = None;
    }
    toolbar_divider(ui);
    sharp_checkbox(ui, &mut tool.fill_enabled, s.shape_fill);
    sharp_checkbox(ui, &mut tool.stroke_enabled, s.shape_stroke);
    sharp_scrubber(
        ui,
        s.shape_stroke_width,
        &mut tool.stroke_width,
        1.0..=64.0,
        " px",
        104.0,
    );
    toolbar_divider(ui);
    ui.label(
        egui::RichText::new(s.pen_node_hint)
            .small()
            .color(p.text_muted),
    );
}

/// Paint crisp `start -> end` gradient vector overlay on canvas.
pub fn paint_gradient_drag_preview(
    painter: &Painter,
    tf: &CanvasViewTransform,
    start: [f32; 2],
    end: [f32; 2],
) {
    let a = tf.map_to_widget(Pos2::new(start[0], start[1]));
    let b = tf.map_to_widget(Pos2::new(end[0], end[1]));
    painter.line_segment(
        [a, b],
        Stroke::new(2.5, Color32::from_rgba_unmultiplied(0, 0, 0, 200)),
    );
    painter.line_segment([a, b], Stroke::new(1.2, Color32::WHITE));

    painter.circle_filled(a, 4.0, Color32::WHITE);
    painter.circle_stroke(a, 4.0, Stroke::new(1.5, Color32::BLACK));
    let end_rect = Rect::from_center_size(b, Vec2::splat(7.0));
    painter.rect_filled(end_rect, CornerRadius::ZERO, Color32::WHITE);
    painter.rect_stroke(
        end_rect,
        CornerRadius::ZERO,
        Stroke::new(1.5, Color32::BLACK),
        StrokeKind::Outside,
    );
}

/// Paint a flattened cubic Bézier [`VectorShapeItem`] preview polyline in screen space.
pub fn paint_vector_item_preview(
    painter: &Painter,
    tf: &CanvasViewTransform,
    item: &VectorShapeItem,
    accent: Color32,
) {
    let poly = flatten_bezier_path(item, 20);
    if poly.len() < 2 {
        return;
    }
    let pts: Vec<Pos2> = poly
        .into_iter()
        .map(|[x, y]| tf.map_to_widget(Pos2::new(x, y)))
        .collect();
    if item.closed && pts.len() >= 3 {
        painter.add(Shape::closed_line(
            pts.clone(),
            Stroke::new(2.5, Color32::from_rgba_unmultiplied(0, 0, 0, 180)),
        ));
        painter.add(Shape::closed_line(pts, Stroke::new(1.2, accent)));
    } else {
        painter.add(Shape::line(
            pts.clone(),
            Stroke::new(2.5, Color32::from_rgba_unmultiplied(0, 0, 0, 180)),
        ));
        painter.add(Shape::line(pts, Stroke::new(1.2, accent)));
    }
}

/// Paint live Pen tool draft curve + nodes + rubber-band segment to cursor.
pub fn paint_pen_draft_overlay(
    painter: &Painter,
    tf: &CanvasViewTransform,
    nodes: &[BezierNode],
    cursor_doc: Option<Pos2>,
    accent: Color32,
) {
    if nodes.is_empty() {
        return;
    }
    if nodes.len() >= 2 {
        let tmp = VectorShapeItem {
            id: 0,
            closed: false,
            nodes: nodes.to_vec(),
            fill: None,
            stroke: Some([255, 255, 255, 255]),
            stroke_width: 1.0,
        };
        paint_vector_item_preview(painter, tf, &tmp, accent);
    }
    if let (Some(last), Some(cur)) = (nodes.last(), cursor_doc) {
        let a = tf.map_to_widget(Pos2::new(last.pos[0], last.pos[1]));
        let b = tf.map_to_widget(cur);
        painter.line_segment(
            [a, b],
            Stroke::new(1.0, Color32::from_rgba_unmultiplied(255, 255, 255, 160)),
        );
    }
    let screen_nodes: Vec<([Pos2; 3], bool)> = nodes
        .iter()
        .map(|n| {
            (
                [
                    tf.map_to_widget(Pos2::new(n.pos[0], n.pos[1])),
                    tf.map_to_widget(Pos2::new(n.handle_in[0], n.handle_in[1])),
                    tf.map_to_widget(Pos2::new(n.handle_out[0], n.handle_out[1])),
                ],
                n.smooth,
            )
        })
        .collect();
    paint_vector_nodes_overlay(
        painter,
        &screen_nodes,
        false,
        Some(nodes.len().saturating_sub(1)),
    );
}

/// Paint vector edit overlay for all items on an active `Vector` layer.
pub fn paint_vector_edit_overlay(
    painter: &Painter,
    tf: &CanvasViewTransform,
    items: &[VectorShapeItem],
    selected_item_idx: Option<usize>,
    selected_node_idx: Option<usize>,
    accent: Color32,
) {
    if items.is_empty() {
        return;
    }
    let active_idx = selected_item_idx
        .filter(|&i| i < items.len())
        .unwrap_or(items.len() - 1);

    for (idx, item) in items.iter().enumerate() {
        let col = if idx == active_idx {
            accent
        } else {
            Color32::from_rgba_unmultiplied(accent.r(), accent.g(), accent.b(), 100)
        };
        paint_vector_item_preview(painter, tf, item, col);
    }

    if let Some(item) = items.get(active_idx) {
        let screen_nodes: Vec<([Pos2; 3], bool)> = item
            .nodes
            .iter()
            .map(|n| {
                (
                    [
                        tf.map_to_widget(Pos2::new(n.pos[0], n.pos[1])),
                        tf.map_to_widget(Pos2::new(n.handle_in[0], n.handle_in[1])),
                        tf.map_to_widget(Pos2::new(n.handle_out[0], n.handle_out[1])),
                    ],
                    n.smooth,
                )
            })
            .collect();
        paint_vector_nodes_overlay(painter, &screen_nodes, item.closed, selected_node_idx);
    }
}

/// Hit-test tangent handles first, then anchor squares, in screen space.
pub fn hit_test_vector_node_or_handle(
    tf: &CanvasViewTransform,
    item: &VectorShapeItem,
    pointer_screen: Pos2,
    hit_radius_px: f32,
) -> PenNodeDragTarget {
    // 1. Handles first (only when extended from anchor)
    for (i, n) in item.nodes.iter().enumerate() {
        let pos_s = tf.map_to_widget(Pos2::new(n.pos[0], n.pos[1]));
        let hin_s = tf.map_to_widget(Pos2::new(n.handle_in[0], n.handle_in[1]));
        if pos_s.distance(hin_s) > 1.5 && pointer_screen.distance(hin_s) <= hit_radius_px {
            return PenNodeDragTarget::HandleIn(i);
        }
        let hout_s = tf.map_to_widget(Pos2::new(n.handle_out[0], n.handle_out[1]));
        if pos_s.distance(hout_s) > 1.5 && pointer_screen.distance(hout_s) <= hit_radius_px {
            return PenNodeDragTarget::HandleOut(i);
        }
    }
    // 2. Anchor nodes
    for (i, n) in item.nodes.iter().enumerate() {
        let pos_s = tf.map_to_widget(Pos2::new(n.pos[0], n.pos[1]));
        if pointer_screen.distance(pos_s) <= hit_radius_px {
            return PenNodeDragTarget::Anchor(i);
        }
    }
    PenNodeDragTarget::None
}

/// Hit-test which vector item's nodes/polyline is closest to `pointer_screen`.
pub fn hit_test_vector_item(
    tf: &CanvasViewTransform,
    items: &[VectorShapeItem],
    pointer_screen: Pos2,
    hit_radius_px: f32,
) -> Option<usize> {
    for (idx, item) in items.iter().enumerate().rev() {
        if hit_test_vector_node_or_handle(tf, item, pointer_screen, hit_radius_px)
            != PenNodeDragTarget::None
        {
            return Some(idx);
        }
        let poly = flatten_bezier_path(item, 12);
        for seg in poly.windows(2) {
            let a = tf.map_to_widget(Pos2::new(seg[0][0], seg[0][1]));
            let b = tf.map_to_widget(Pos2::new(seg[1][0], seg[1][1]));
            if dist_point_to_segment(pointer_screen, a, b) <= hit_radius_px {
                return Some(idx);
            }
        }
    }
    None
}

fn dist_point_to_segment(p: Pos2, a: Pos2, b: Pos2) -> f32 {
    let ab = b - a;
    let len_sq = ab.length_sq();
    if len_sq <= 1e-6 {
        return p.distance(a);
    }
    let t = ((p - a).dot(ab) / len_sq).clamp(0.0, 1.0);
    p.distance(a + ab * t)
}

/// Apply a drag update to a [`BezierNode`] anchor or tangent handle.
pub fn move_vector_node_or_handle(
    item: &mut VectorShapeItem,
    target: PenNodeDragTarget,
    doc_pt: [f32; 2],
    alt_down: bool,
) {
    match target {
        PenNodeDragTarget::None => {}
        PenNodeDragTarget::Anchor(idx) => {
            if let Some(n) = item.nodes.get_mut(idx) {
                let dx = doc_pt[0] - n.pos[0];
                let dy = doc_pt[1] - n.pos[1];
                n.pos = doc_pt;
                n.handle_in[0] += dx;
                n.handle_in[1] += dy;
                n.handle_out[0] += dx;
                n.handle_out[1] += dy;
            }
        }
        PenNodeDragTarget::HandleIn(idx) => {
            if let Some(n) = item.nodes.get_mut(idx) {
                n.handle_in = doc_pt;
                if n.smooth && !alt_down {
                    n.handle_out = [2.0 * n.pos[0] - doc_pt[0], 2.0 * n.pos[1] - doc_pt[1]];
                }
            }
        }
        PenNodeDragTarget::HandleOut(idx) => {
            if let Some(n) = item.nodes.get_mut(idx) {
                n.handle_out = doc_pt;
                if n.smooth && !alt_down {
                    n.handle_in = [2.0 * n.pos[0] - doc_pt[0], 2.0 * n.pos[1] - doc_pt[1]];
                }
            }
        }
    }
}

/// Toggle a node between smooth (mirrored tangent handles) and sharp corner.
pub fn toggle_node_smooth(item: &mut VectorShapeItem, idx: usize) {
    let n = item.nodes.len();
    if idx >= n {
        return;
    }
    let next_smooth = !item.nodes[idx].smooth;
    item.nodes[idx].smooth = next_smooth;
    if next_smooth {
        let cur = item.nodes[idx].pos;
        let hin_dist =
            (item.nodes[idx].handle_in[0] - cur[0]).hypot(item.nodes[idx].handle_in[1] - cur[1]);
        let hout_dist =
            (item.nodes[idx].handle_out[0] - cur[0]).hypot(item.nodes[idx].handle_out[1] - cur[1]);
        if hin_dist < 1.0 && hout_dist < 1.0 && n >= 2 {
            // Synthesize gentle tangent handles along neighboring nodes
            let prev_idx = if idx == 0 {
                if item.closed { n - 1 } else { 0 }
            } else {
                idx - 1
            };
            let next_idx = if idx + 1 >= n {
                if item.closed { 0 } else { n - 1 }
            } else {
                idx + 1
            };
            let prev = item.nodes[prev_idx].pos;
            let next = item.nodes[next_idx].pos;
            let tx = (next[0] - prev[0]) * 0.2;
            let ty = (next[1] - prev[1]) * 0.2;
            item.nodes[idx].handle_in = [cur[0] - tx, cur[1] - ty];
            item.nodes[idx].handle_out = [cur[0] + tx, cur[1] + ty];
        } else if hout_dist >= hin_dist {
            let hout = item.nodes[idx].handle_out;
            item.nodes[idx].handle_in = [2.0 * cur[0] - hout[0], 2.0 * cur[1] - hout[1]];
        } else {
            let hin = item.nodes[idx].handle_in;
            item.nodes[idx].handle_out = [2.0 * cur[0] - hin[0], 2.0 * cur[1] - hin[1]];
        }
    } else {
        let cur = item.nodes[idx].pos;
        item.nodes[idx].handle_in = cur;
        item.nodes[idx].handle_out = cur;
    }
}
