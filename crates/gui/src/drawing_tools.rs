//! Tier 3 Drawing & Vector Tools: Eyedropper, Flood Fill, Gradient, Parametric Shapes,
//! Cubic Bézier Pen & Vector Node Editing, plus Krita Quick Brush Resize & Color Sampler helpers.

use egui::{Color32, CornerRadius, Painter, Pos2, Rect, Shape, Stroke, StrokeKind, Ui, Vec2};
use painter_core::engine::{
    BezierNode, LiveCornerWidget, SymmetryMode, VectorFillRule, VectorLineCap, VectorLineJoin,
    VectorShapeItem, VectorStrokeAlign, combined_vector_obb, flatten_bezier_path,
    point_in_vector_item_fill,
};
use painter_protocol::{
    BlendMode, GradientKind, GradientParams, GradientRepeat, GradientStop, ShapeKind, ToolId,
};
use painter_ui_components::{
    ButtonVariant, CanvasViewTransform, GradientPresetEntry, GradientPresetRef, PainterIcon,
    Strings, TransformRotateHud, UiGradientStop, UserGradientPreset, VectorSwatchOutcome,
    gradient_preset_dropdown, paint_transform_overlay_ex, paint_vector_nodes_overlay, sharp_button,
    sharp_checkbox, sharp_dropdown_tipped, sharp_icon_button, sharp_palette, sharp_scrubber,
    toolbar_divider, vector_style_swatch_popup,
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

/// Tools that support Photoshop `Alt + Click/Drag` quick color sampling on canvas
/// (excludes Shape/Pen/Clone where `Alt` is reserved for draw-from-center, handle break, and clone source).
pub fn is_alt_quick_sampler_host_tool(tool: ToolId) -> bool {
    matches!(
        tool,
        ToolId::Brush | ToolId::Eraser | ToolId::Fill | ToolId::Gradient
    )
}

/// Exact 1:1 screen-space horizontal brush resize formula:
/// dragging `dx_screen` pixels right expands the brush rim by `dx_screen` screen pixels
/// (`diameter_doc += 2 * dx_screen / zoom`), keeping cursor and brush outline 100% in sync
/// across all zoom levels and brush sizes.
pub fn compute_quick_brush_size(start_size: f32, dx_screen: f32, zoom: f32) -> f32 {
    let z = zoom.max(0.01);
    (start_size + (2.0 * dx_screen / z)).clamp(1.0, 500.0)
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

/// Active sub-mode for the Eyedropper / Measure tool slot.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum EyedropperSubMode {
    #[default]
    Eyedropper,
    Measure,
}

/// Display units for the Measure / Ruler tool.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum MeasureUnit {
    #[default]
    Px,
    Mm,
    In,
}

impl MeasureUnit {
    /// Short unit suffix for toolbar and canvas badge readouts.
    pub const fn suffix(self) -> &'static str {
        match self {
            Self::Px => "px",
            Self::Mm => "mm",
            Self::In => "in",
        }
    }

    /// Multiplicative conversion factor from document pixels to this unit.
    pub fn scale_from_px(self, dpi: f32) -> f32 {
        match self {
            Self::Px => 1.0,
            Self::In => 1.0 / dpi.max(1.0),
            Self::Mm => 25.4 / dpi.max(1.0),
        }
    }
}

struct MeasureMetrics {
    dist: f32,
    dx: f32,
    dy: f32,
    angle_deg: f32,
    unit_str: &'static str,
}

fn compute_measure_metrics(
    start: [f32; 2],
    end: [f32; 2],
    dpi: f32,
    unit: MeasureUnit,
) -> MeasureMetrics {
    let dx_px = end[0] - start[0];
    let dy_px = end[1] - start[1];
    let dist_px = dx_px.hypot(dy_px);
    let mut angle_deg = if dist_px <= 1e-4 {
        0.0
    } else {
        (-dy_px).atan2(dx_px).to_degrees()
    };
    if angle_deg.abs() < 0.05 {
        angle_deg = 0.0;
    }
    let scale = unit.scale_from_px(dpi);
    let clean_zero = |v: f32| if v.abs() < 0.05 { 0.0 } else { v };
    MeasureMetrics {
        dist: dist_px * scale,
        dx: clean_zero(dx_px * scale),
        dy: clean_zero(dy_px * scale),
        angle_deg,
        unit_str: unit.suffix(),
    }
}

/// Eyedropper / Quick Color Sampler & Measure tool state.
pub struct EyedropperToolState {
    /// Sample kernel radius: 0 = 1×1, 1 = 3×3, 2 = 5×5.
    pub sample_radius: u32,
    pub sample_all_layers: bool,
    /// Live sampling ring HUD `(cursor_screen_pos, sampled_rgb)` while clicking/dragging.
    pub active_sample: Option<(Pos2, [u8; 3])>,
    /// Cached flattened document composite during a continuous eyedropper drag:
    /// `(doc_id, pixel revision, rgba)`.
    pub cached_composite: Option<(u64, u64, Vec<u8>)>,
    pub sub_mode: EyedropperSubMode,
    pub measure_start: Option<[f32; 2]>,
    pub measure_end: Option<[f32; 2]>,
    pub measure_unit: MeasureUnit,
    pub measure_dragging: bool,
}

impl Default for EyedropperToolState {
    fn default() -> Self {
        Self {
            sample_radius: 0,
            sample_all_layers: true,
            active_sample: None,
            cached_composite: None,
            sub_mode: EyedropperSubMode::Eyedropper,
            measure_start: None,
            measure_end: None,
            measure_unit: MeasureUnit::Px,
            measure_dragging: false,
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

/// Which endpoint handle of an active [`GradientLiveDraft`] is being dragged on canvas.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GradientHandleDrag {
    None,
    Start,
    End,
}

/// Active interactive gradient live-preview session on canvas (before `Apply` / `Cancel`).
pub struct GradientLiveDraft {
    pub doc_id: u64,
    pub layer_id: u64,
    pub quick_mask: bool,
    pub start: [f32; 2],
    pub end: [f32; 2],
    /// Snapshot of original layer RGBA (or Quick Mask Gray8) before live previewing.
    pub before_buf: Vec<u8>,
    /// Whether `selections_by_doc` had a mask before Quick Mask previewing.
    pub before_sel_present: bool,
}

/// Result returned by [`render_gradient_options`].
#[derive(Debug, Default, Clone, Copy)]
pub struct GradientToolbarOutcome {
    pub params_changed: bool,
    pub open_editor: bool,
    pub open_manager: bool,
    pub apply: bool,
    pub cancel: bool,
}

pub fn builtin_gradient_preset_name(idx: usize, s: &Strings) -> &'static str {
    match idx {
        0 => s.grad_preset_fg_bg,
        1 => s.grad_preset_fg_trans,
        2 => s.grad_preset_bw,
        3 => s.grad_preset_rainbow,
        4 => "Sunset",
        5 => "Ocean",
        6 => "Forest",
        _ => "Chrome",
    }
}

/// Build the full list of read-only built-in presets for Tier 2 dropdown/manager widgets.
pub fn builtin_gradient_entries(fg: [u8; 3], bg: [u8; 3], s: &Strings) -> Vec<GradientPresetEntry> {
    (0..BUILTIN_GRADIENT_PRESET_COUNT)
        .map(|i| {
            let (name, stops) = builtin_gradient_preset(i, fg, bg, s);
            GradientPresetEntry {
                name: name.to_owned(),
                stops,
            }
        })
        .collect()
}

pub const BUILTIN_GRADIENT_PRESET_COUNT: usize = 8;

/// Built-in preset `(name, stops)` for index `0..BUILTIN_GRADIENT_PRESET_COUNT`.
pub fn builtin_gradient_preset(
    idx: usize,
    fg: [u8; 3],
    bg: [u8; 3],
    s: &Strings,
) -> (&str, Vec<UiGradientStop>) {
    match idx {
        0 => (
            s.grad_preset_fg_bg,
            vec![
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
        ),
        1 => (
            s.grad_preset_fg_trans,
            vec![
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
        ),
        2 => (
            s.grad_preset_bw,
            vec![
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
        ),
        3 => (
            s.grad_preset_rainbow,
            vec![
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
        ),
        4 => (
            "Sunset",
            vec![
                UiGradientStop {
                    pos: 0.0,
                    color: [30, 27, 75],
                    alpha: 1.0,
                },
                UiGradientStop {
                    pos: 0.35,
                    color: [190, 24, 93],
                    alpha: 1.0,
                },
                UiGradientStop {
                    pos: 0.72,
                    color: [249, 115, 22],
                    alpha: 1.0,
                },
                UiGradientStop {
                    pos: 1.0,
                    color: [253, 224, 71],
                    alpha: 1.0,
                },
            ],
        ),
        5 => (
            "Ocean",
            vec![
                UiGradientStop {
                    pos: 0.0,
                    color: [12, 74, 110],
                    alpha: 1.0,
                },
                UiGradientStop {
                    pos: 0.4,
                    color: [2, 132, 199],
                    alpha: 1.0,
                },
                UiGradientStop {
                    pos: 0.78,
                    color: [45, 212, 191],
                    alpha: 1.0,
                },
                UiGradientStop {
                    pos: 1.0,
                    color: [224, 242, 254],
                    alpha: 1.0,
                },
            ],
        ),
        6 => (
            "Forest",
            vec![
                UiGradientStop {
                    pos: 0.0,
                    color: [5, 46, 22],
                    alpha: 1.0,
                },
                UiGradientStop {
                    pos: 0.45,
                    color: [21, 128, 61],
                    alpha: 1.0,
                },
                UiGradientStop {
                    pos: 0.82,
                    color: [132, 204, 22],
                    alpha: 1.0,
                },
                UiGradientStop {
                    pos: 1.0,
                    color: [254, 249, 195],
                    alpha: 1.0,
                },
            ],
        ),
        _ => (
            "Chrome",
            vec![
                UiGradientStop {
                    pos: 0.0,
                    color: [17, 24, 39],
                    alpha: 1.0,
                },
                UiGradientStop {
                    pos: 0.35,
                    color: [249, 250, 251],
                    alpha: 1.0,
                },
                UiGradientStop {
                    pos: 0.58,
                    color: [75, 85, 99],
                    alpha: 1.0,
                },
                UiGradientStop {
                    pos: 1.0,
                    color: [229, 231, 235],
                    alpha: 1.0,
                },
            ],
        ),
    }
}

/// Gradient tool state.
pub struct GradientToolState {
    pub kind: GradientKind,
    pub repeat: GradientRepeat,
    pub blend_mode: BlendMode,
    pub opacity_pct: f32,
    pub reverse: bool,
    pub dither: bool,
    pub stops: Vec<UiGradientStop>,
    pub selected_stop: usize,
    pub active_preset: GradientPresetRef,
    pub custom_presets: Vec<UserGradientPreset>,
    pub drag_handle: GradientHandleDrag,
    pub live_draft: Option<GradientLiveDraft>,
}

impl GradientToolState {
    pub fn new(fg: [u8; 3], bg: [u8; 3], custom_presets: Vec<UserGradientPreset>) -> Self {
        Self {
            kind: GradientKind::Linear,
            repeat: GradientRepeat::None,
            blend_mode: BlendMode::Normal,
            opacity_pct: 100.0,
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
            active_preset: GradientPresetRef::BuiltIn(0),
            custom_presets,
            drag_handle: GradientHandleDrag::None,
            live_draft: None,
        }
    }

    pub fn active_preset_label(&self, s: &Strings) -> String {
        match self.active_preset {
            GradientPresetRef::BuiltIn(idx) => builtin_gradient_preset_name(idx, s).to_owned(),
            GradientPresetRef::Custom(idx) => self
                .custom_presets
                .get(idx)
                .map(|p| p.name.clone())
                .unwrap_or_else(|| "Custom".to_owned()),
            GradientPresetRef::Detached => "Custom (Unsaved)".to_owned(),
        }
    }

    /// Keep dynamic `FG -> BG` and `FG -> Transparent` presets automatically synchronized
    /// when the user changes Foreground / Background colors.
    pub fn sync_dynamic_colors(&mut self, fg: [u8; 3], bg: [u8; 3]) -> bool {
        match self.active_preset {
            GradientPresetRef::BuiltIn(0)
                if self.stops.len() == 2
                    && (self.stops[0].color != fg || self.stops[1].color != bg) =>
            {
                self.stops[0].color = fg;
                self.stops[1].color = bg;
                return true;
            }
            GradientPresetRef::BuiltIn(1)
                if self.stops.len() == 2
                    && (self.stops[0].color != fg || self.stops[1].color != fg) =>
            {
                self.stops[0].color = fg;
                self.stops[1].color = fg;
                return true;
            }
            _ => {}
        }
        false
    }

    pub fn apply_builtin_preset(&mut self, idx: usize, fg: [u8; 3], bg: [u8; 3], s: &Strings) {
        let (_, stops) = builtin_gradient_preset(idx, fg, bg, s);
        self.active_preset = GradientPresetRef::BuiltIn(idx);
        self.stops = stops;
        self.selected_stop = 0;
    }

    pub fn apply_custom_preset(&mut self, idx: usize) {
        if let Some(p) = self.custom_presets.get(idx) {
            self.active_preset = GradientPresetRef::Custom(idx);
            self.stops = p.stops.clone();
            self.selected_stop = 0;
        }
    }

    pub fn to_gradient_params(&self, start: [f32; 2], end: [f32; 2]) -> GradientParams {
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
            blend_mode: self.blend_mode,
            opacity: (self.opacity_pct / 100.0).clamp(0.0, 1.0),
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
            visible_filled_stroke_color(fg, bg)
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
    pub drag_before_items: Option<Vec<VectorShapeItem>>,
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
            drag_before_items: None,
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
            visible_filled_stroke_color(fg, bg)
        } else {
            [fg[0], fg[1], fg[2], 255]
        };
        let stroke = if self.stroke_enabled || !closed {
            Some(stroke_col)
        } else {
            None
        };
        Some(VectorShapeItem {
            name: String::new(),
            shape_kind: None,
            visible: true,
            locked: false,
            opacity_pct: 100,
            blend_mode: painter_protocol::BlendMode::Normal,
            id,
            closed,
            nodes: self.draft_nodes.clone(),
            fill,
            fill_gradient: None,
            fill_rule: VectorFillRule::NonZero,
            stroke,
            stroke_width: self.stroke_width.clamp(1.0, 64.0),
            stroke_dash: Vec::new(),
            stroke_cap: VectorLineCap::Round,
            stroke_join: VectorLineJoin::Round,
            stroke_align: VectorStrokeAlign::Center,
            angle_rad: 0.0,
            live_shape: None,
            text: None,
            blend: None,
        })
    }
}

/// The eight resize handles of a vector selection bounding box, in screen order.
#[allow(dead_code)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScaleHandle {
    N,
    NE,
    E,
    SE,
    S,
    SW,
    W,
    NW,
}

#[allow(dead_code)]
impl ScaleHandle {
    pub const ALL: [ScaleHandle; 8] = [
        Self::N,
        Self::NE,
        Self::E,
        Self::SE,
        Self::S,
        Self::SW,
        Self::W,
        Self::NW,
    ];

    /// Document-space anchor of this handle on `[min_x, min_y, max_x, max_y]`.
    pub fn point(self, bounds: [f32; 4]) -> [f32; 2] {
        let [min_x, min_y, max_x, max_y] = bounds;
        let cx = (min_x + max_x) * 0.5;
        let cy = (min_y + max_y) * 0.5;
        match self {
            Self::N => [cx, min_y],
            Self::NE => [max_x, min_y],
            Self::E => [max_x, cy],
            Self::SE => [max_x, max_y],
            Self::S => [cx, max_y],
            Self::SW => [min_x, max_y],
            Self::W => [min_x, cy],
            Self::NW => [min_x, min_y],
        }
    }

    /// Which side(s) this handle resizes. Corner handles are diagonal, edge handles are axial.
    pub fn axis(self) -> (bool, bool) {
        match self {
            Self::N | Self::S => (false, true),
            Self::E | Self::W => (true, false),
            Self::NE | Self::SE | Self::SW | Self::NW => (true, true),
        }
    }
}

/// A transform handle of the shared vector selection bounding box.
#[allow(dead_code)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TransformHandle {
    Scale(ScaleHandle),
    Rotate,
}

/// Sub-tool mode for the unified `A` flyout group (`Path Selection` vs `Direct Selection`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PathSelectMode {
    /// Select & transform whole Paths / Shapes (`Path Selection`, filled arrow).
    #[default]
    PathSelection,
    /// Select & edit individual Anchor Nodes and Bézier Handles (`Direct Selection`, hollow arrow).
    DirectSelection,
}

/// Interactive sub-mode inside the `Edit Path` (`Shift+A`) flyout group.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum EditPathSubMode {
    /// Select & drag anchor nodes, Bézier handles, segments, and live corners.
    #[default]
    Select,
    /// 1-click on any segment to insert a new anchor node at the exact click point (`+`).
    AddNode,
    /// 1-click on any anchor node to delete it immediately (`-`).
    DeleteNode,
    /// 1-click on an anchor node or segment to slice/cut into two disconnected endpoints.
    SlicePath,
    /// Click anchor = sharp corner; drag anchor = pull mirrored smooth handles; drag handle = break corner (cusp).
    ConvertPoint,
}

/// Live hover / hit target for `Direct Selection` (`A` / `Shift+A`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DirectSelectHoverTarget {
    #[default]
    None,
    HandleIn(u64, usize),
    HandleOut(u64, usize),
    Anchor(u64, usize),
    /// Live Corner Widget `(item_id, corner_idx)` for parametric shapes (only in `DirectSelection`).
    CornerWidget(u64, usize),
    /// Segment between `(node_a, node_b)` on `item_id` (dragging moves both endpoints).
    Segment(u64, usize, usize),
}

/// Active mouse drag mode inside `Direct Selection`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DirectSelectDragMode {
    #[default]
    None,
    MoveNodes,
    HandleIn,
    HandleOut,
    BendSegment,
    CornerRadius,
    MarqueeNodes,
    /// Pulling fresh mirrored tangent handles out of an anchor in `ConvertPoint` mode.
    ConvertPullHandles,
}

/// Inspector actions emitted by the `Direct Selection` options bar.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DirectSelectInspectorAction {
    ToggleSmooth,
    SetNodeCorner,
    SetNodeCusp,
    SetNodeSmooth,
    CutAtNode,
    SplitSegment,
    SegmentToLine,
    SegmentToCurve,
    BreakSegment,
    DetachSegment,
    JoinEndpoints,
    DeleteNodes,
    ToggleClosed,
}

/// Current mouse interaction of the `Path Selection` tool. Drag payloads live on the app so this
/// state stays cheap to clone/reset when the document or active layer changes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SelectShapeDragMode {
    #[default]
    None,
    MarqueeSelect,
    Move,
    Scale,
    Rotate,
    MovePivot,
}

/// Unified `Path Selection` + `Direct Selection` (`A`) state for Vector Layers.
#[derive(Debug, Clone, Default)]
pub struct SelectShapeToolState {
    /// Active flyout sub-tool (`PathSelection` or `DirectSelection`).
    pub mode: PathSelectMode,
    /// Active sub-mode inside `Edit Path` (`DirectSelection`) flyout.
    pub edit_path_sub_mode: EditPathSubMode,
    /// Shape/path ids selected on `active_layer_id` (Path Selection).
    pub selected_ids: Vec<u64>,
    /// Multi-node selection `(item_id, node_idx)` (Direct Selection).
    pub selected_nodes: Vec<(u64, usize)>,
    /// Selected single segment `(item_id, seg_idx, next_idx)` (Direct Selection).
    pub selected_segment: Option<(u64, usize, usize)>,
    /// Layer the selection belongs to; cleared when the active layer changes.
    pub active_layer_id: Option<u64>,
    /// Document the selection belongs to; cleared when the active document changes.
    pub active_doc_id: Option<u64>,
    pub drag_mode: SelectShapeDragMode,
    /// Custom free pivot point in document coordinates for `SelectShape` rotation (`None` = OBB center).
    pub custom_pivot: Option<[f32; 2]>,
    // Direct Selection transient drag state
    pub direct_drag_mode: DirectSelectDragMode,
    pub direct_drag_start_doc: [f32; 2],
    pub direct_drag_before: Option<Vec<VectorShapeItem>>,
    pub direct_marquee: Option<[f32; 4]>,
    pub direct_marquee_additive: bool,
    pub direct_active_handle: Option<(u64, usize)>,
    pub direct_active_segment: Option<(u64, usize, usize)>,
    pub direct_hover_target: DirectSelectHoverTarget,
    /// Active Live Corner Widget drag state `(item_id, corner_idx)`.
    pub direct_active_corner: Option<(u64, usize)>,
    pub direct_corner_start_radius: f32,
    pub direct_corner_single: bool,
    pub direct_corner_live_radius: Option<f32>,
    pub direct_last_nonzero_radius: f32,
}

impl SelectShapeToolState {
    pub fn clear(&mut self) {
        self.selected_ids.clear();
        self.selected_nodes.clear();
        self.selected_segment = None;
        self.drag_mode = SelectShapeDragMode::None;
        self.custom_pivot = None;
        self.clear_direct_drag();
    }

    pub fn clear_direct_drag(&mut self) {
        self.direct_drag_mode = DirectSelectDragMode::None;
        self.direct_drag_before = None;
        self.direct_marquee = None;
        self.direct_marquee_additive = false;
        self.direct_active_handle = None;
        self.direct_active_segment = None;
        self.direct_active_corner = None;
        self.direct_corner_single = false;
        self.direct_corner_live_radius = None;
    }

    /// Drop ids/nodes that no longer exist on the layer (e.g. after Undo/Redo or deletion).
    pub fn prune(&mut self, live_ids: &[u64]) {
        self.selected_ids.retain(|id| live_ids.contains(id));
        self.selected_nodes.retain(|(id, _)| live_ids.contains(id));
        if let Some((sid, _, _)) = self.selected_segment
            && !live_ids.contains(&sid)
        {
            self.selected_segment = None;
        }
        if self.selected_ids.is_empty() {
            self.drag_mode = SelectShapeDragMode::None;
        }
    }

    /// Prune selected nodes against exact per-item node counts.
    pub fn prune_nodes(&mut self, items: &[VectorShapeItem]) {
        self.selected_nodes.retain(|&(item_id, nidx)| {
            items
                .iter()
                .find(|it| it.id == item_id)
                .is_some_and(|it| nidx < it.nodes.len())
        });
    }
}

/// Inspector action emitted by [`render_select_shape_options`] so the app can apply it to every
/// selected shape with a single undoable `UndoDelta::VectorLayerPatch`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum SelectShapeInspectorAction {
    /// `Some(rgba)` enables / recolors fill, `None` disables it.
    SetFill(Option<[u8; 4]>),
    ToggleGradientFill([u8; 4], [u8; 4]),
    /// `Some(rgba)` enables / recolors stroke, `None` disables it.
    SetStroke(Option<[u8; 4]>),
    SetStrokeWidth(f32),
    /// `0` = Solid, `1` = Dashed `[10, 6]`, `2` = Dotted `[2, 6]`
    SetStrokeDashPreset(u8),
    SetStrokeAlign(VectorStrokeAlign),
    SetFillRule(VectorFillRule),
    BringToFront,
    Raise,
    Lower,
    SendToBack,
    Duplicate,
    Delete,
    ToSelection,
    TransformEach,
}

/// Compact Fill / Stroke / Width / Align controls shared by `Select Shape` and `Edit Path`.
#[allow(clippy::too_many_arguments)]
pub fn render_vector_style_controls(
    ui: &mut Ui,
    id_prefix: &str,
    selected: &[&VectorShapeItem],
    fg_color: [u8; 3],
    bg_color: [u8; 3],
    compact: bool,
    s: &Strings,
) -> Option<SelectShapeInspectorAction> {
    let fg_rgba = [fg_color[0], fg_color[1], fg_color[2], 255];
    let mut action = None;

    // --- Style: Fill (Checkbox synced with both solid fill and gradient fill + real color swatch popup) ---
    let fill_on = selected
        .iter()
        .all(|item| item.fill.is_some() || item.fill_gradient.is_some());
    let current_fill = selected.iter().find_map(|item| item.fill);
    let current_grad = selected
        .iter()
        .find_map(|item| item.fill_gradient.map(|g| (g.start_color, g.end_color)));
    let fallback_fill = current_fill
        .or_else(|| current_grad.map(|(st, _)| st))
        .unwrap_or(fg_rgba);
    let mut next_fill_on = fill_on;
    if sharp_checkbox(ui, &mut next_fill_on, s.vector_fill).changed() {
        action = Some(SelectShapeInspectorAction::SetFill(if next_fill_on {
            Some(fallback_fill)
        } else {
            None
        }));
    }
    if let Some(out) = vector_style_swatch_popup(
        ui,
        &format!("{id_prefix}_fill_swatch"),
        s.vector_fill,
        current_fill,
        current_grad,
        true,
        fg_color,
        bg_color,
        s.vector_fill,
    ) {
        action = Some(match out {
            VectorSwatchOutcome::SetNone => SelectShapeInspectorAction::SetFill(None),
            VectorSwatchOutcome::SetSolid(rgba) => SelectShapeInspectorAction::SetFill(Some(rgba)),
            VectorSwatchOutcome::ToggleGradient(st, en) => {
                SelectShapeInspectorAction::ToggleGradientFill(st, en)
            }
        });
    }

    toolbar_divider(ui);

    // --- Style: Stroke + Width ---
    let stroke_on = selected.iter().all(|item| item.stroke.is_some());
    let current_stroke = selected.iter().find_map(|item| item.stroke);
    let fallback_stroke = current_stroke.unwrap_or(fg_rgba);
    let mut next_stroke_on = stroke_on;
    if sharp_checkbox(ui, &mut next_stroke_on, s.vector_stroke).changed() {
        action = Some(SelectShapeInspectorAction::SetStroke(if next_stroke_on {
            Some(fallback_stroke)
        } else {
            None
        }));
    }
    if let Some(out) = vector_style_swatch_popup(
        ui,
        &format!("{id_prefix}_stroke_swatch"),
        s.vector_stroke,
        current_stroke,
        None,
        false,
        fg_color,
        bg_color,
        s.vector_stroke,
    ) {
        action = Some(match out {
            VectorSwatchOutcome::SetNone => SelectShapeInspectorAction::SetStroke(None),
            VectorSwatchOutcome::SetSolid(rgba) => {
                SelectShapeInspectorAction::SetStroke(Some(rgba))
            }
            VectorSwatchOutcome::ToggleGradient(st, _) => {
                SelectShapeInspectorAction::SetStroke(Some(st))
            }
        });
    }
    let mut stroke_width = selected
        .first()
        .map(|item| item.stroke_width)
        .unwrap_or(1.0)
        .clamp(1.0, 64.0);
    if sharp_scrubber(
        ui,
        s.vector_stroke_width,
        &mut stroke_width,
        1.0..=64.0,
        " px",
        if compact { 82.0 } else { 96.0 },
    ) {
        action = Some(SelectShapeInspectorAction::SetStrokeWidth(stroke_width));
    }

    if !compact {
        let mut dash_preset: u8 = selected
            .first()
            .map(|it| {
                if it.stroke_dash.is_empty() {
                    0
                } else if it.stroke_dash[0] <= 3.5 {
                    2
                } else {
                    1
                }
            })
            .unwrap_or(0);
        let prev_dash = dash_preset;
        sharp_dropdown_tipped(
            ui,
            format!("{id_prefix}_dash_dd"),
            &mut dash_preset,
            &[(0u8, "Solid"), (1u8, "Dash"), (2u8, "Dot")],
            56.0,
            s.vector_tip_dash,
        );
        if dash_preset != prev_dash {
            action = Some(SelectShapeInspectorAction::SetStrokeDashPreset(dash_preset));
        }
        let mut align = selected
            .first()
            .map(|it| it.stroke_align)
            .unwrap_or(VectorStrokeAlign::Center);
        let prev_align = align;
        sharp_dropdown_tipped(
            ui,
            format!("{id_prefix}_align_dd"),
            &mut align,
            &[
                (VectorStrokeAlign::Center, "Ctr"),
                (VectorStrokeAlign::Inside, "In"),
                (VectorStrokeAlign::Outside, "Out"),
            ],
            48.0,
            s.vector_tip_stroke_align,
        );
        if align != prev_align {
            action = Some(SelectShapeInspectorAction::SetStrokeAlign(align));
        }
        let mut fill_rule = selected
            .first()
            .map(|it| it.fill_rule)
            .unwrap_or(VectorFillRule::NonZero);
        let prev_rule = fill_rule;
        sharp_dropdown_tipped(
            ui,
            format!("{id_prefix}_rule_dd"),
            &mut fill_rule,
            &[
                (VectorFillRule::NonZero, "NZ"),
                (VectorFillRule::EvenOdd, "EO"),
            ],
            42.0,
            s.vector_tip_fill_rule,
        );
        if fill_rule != prev_rule {
            action = Some(SelectShapeInspectorAction::SetFillRule(fill_rule));
        }
    }

    action
}

/// Options bar Inspector for `ToolId::SelectShape` (Krita "Select Shapes" tool).
///
/// Returns at most one action per frame; the app applies it to every shape in `selected_ids`
/// and commits a single `UndoDelta::VectorLayerPatch`.
pub fn render_select_shape_options(
    ui: &mut Ui,
    items: &[VectorShapeItem],
    selected_ids: &[u64],
    fg_color: [u8; 3],
    bg_color: [u8; 3],
    s: &Strings,
) -> Option<SelectShapeInspectorAction> {
    let p = sharp_palette(ui.ctx());
    let selected: Vec<&VectorShapeItem> = items
        .iter()
        .filter(|item| selected_ids.contains(&item.id))
        .collect();
    if selected.is_empty() {
        ui.label(egui::RichText::new("0").small().color(p.text_muted))
            .on_hover_text(s.vector_select_hint);
        return None;
    }

    let mut action =
        render_vector_style_controls(ui, "sel_shape", &selected, fg_color, bg_color, false, s);

    toolbar_divider(ui);

    // --- Arrange (Z-order) — Icon-first ---
    let ib = Vec2::new(24.0, 22.0);
    if sharp_icon_button(ui, PainterIcon::OrderFront, ib, false, s.vector_bring_front).clicked() {
        action = Some(SelectShapeInspectorAction::BringToFront);
    }
    if sharp_icon_button(ui, PainterIcon::OrderForward, ib, false, s.vector_raise).clicked() {
        action = Some(SelectShapeInspectorAction::Raise);
    }
    if sharp_icon_button(ui, PainterIcon::OrderBackward, ib, false, s.vector_lower).clicked() {
        action = Some(SelectShapeInspectorAction::Lower);
    }
    if sharp_icon_button(ui, PainterIcon::OrderBack, ib, false, s.vector_send_back).clicked() {
        action = Some(SelectShapeInspectorAction::SendToBack);
    }

    toolbar_divider(ui);

    // --- Actions — Icon-first ---
    if sharp_icon_button(ui, PainterIcon::Plus, ib, false, s.vector_tip_duplicate).clicked() {
        action = Some(SelectShapeInspectorAction::Duplicate);
    }
    if sharp_icon_button(ui, PainterIcon::Trash, ib, false, s.vector_tip_delete).clicked() {
        action = Some(SelectShapeInspectorAction::Delete);
    }
    if sharp_icon_button(
        ui,
        PainterIcon::MarqueeRect,
        ib,
        false,
        "Convert selected vector/text objects into a pixel selection",
    )
    .clicked()
    {
        action = Some(SelectShapeInspectorAction::ToSelection);
    }
    if sharp_icon_button(ui, PainterIcon::Transform, ib, false, s.menu_transform_each).clicked() {
        action = Some(SelectShapeInspectorAction::TransformEach);
    }

    action
}

/// Options bar for `ToolId::Eyedropper`.
pub fn render_eyedropper_options(ui: &mut Ui, tool: &mut EyedropperToolState, s: &Strings) {
    let sample_opts = [(0u32, "Point (1x1)"), (1u32, "3x3 Avg"), (2u32, "5x5 Avg")];
    sharp_dropdown_tipped(
        ui,
        "eyedropper_sample_dd",
        &mut tool.sample_radius,
        &sample_opts,
        96.0,
        "Eyedropper sample area size",
    );
    toolbar_divider(ui);
    sharp_checkbox(ui, &mut tool.sample_all_layers, s.eyedropper_all_layers)
        .on_hover_text("Sample composite color across all visible layers");
}

/// Options bar for the Measure / Ruler sub-mode of `ToolId::Eyedropper`.
pub fn render_measure_options(ui: &mut Ui, tool: &mut EyedropperToolState, dpi: f32, s: &Strings) {
    let p = sharp_palette(ui.ctx());
    let unit_opts = [
        (MeasureUnit::Px, "px"),
        (MeasureUnit::Mm, "mm"),
        (MeasureUnit::In, "in"),
    ];
    let unit_tip = format!("{} ({})", s.tool_measure, s.new_doc_unit);
    sharp_dropdown_tipped(
        ui,
        "measure_unit_dd",
        &mut tool.measure_unit,
        &unit_opts,
        64.0,
        &unit_tip,
    );
    toolbar_divider(ui);
    if let (Some(a), Some(b)) = (tool.measure_start, tool.measure_end) {
        let m = compute_measure_metrics(a, b, dpi, tool.measure_unit);
        let readout = format!(
            "D: {:.1} {}  Δx: {:.1}  Δy: {:.1}  ∠: {:.1}°",
            m.dist, m.unit_str, m.dx, m.dy, m.angle_deg
        );
        ui.label(
            egui::RichText::new(readout)
                .monospace()
                .color(p.text_primary),
        );
        ui.add_space(4.0);
        if sharp_icon_button(
            ui,
            PainterIcon::Close,
            Vec2::new(24.0, 22.0),
            false,
            "Clear measurement",
        )
        .clicked()
        {
            tool.measure_start = None;
            tool.measure_end = None;
            tool.measure_dragging = false;
        }
    } else {
        ui.label(egui::RichText::new("D: —").monospace().color(p.text_muted))
            .on_hover_text("Drag on canvas to measure distance and angle");
    }
}

/// Options bar for `ToolId::Fill`.
pub fn render_fill_options(ui: &mut Ui, tool: &mut FillToolState, s: &Strings) {
    let mut tol = tool.tolerance as f32;
    if sharp_scrubber(ui, s.fill_tolerance, &mut tol, 0.0..=255.0, "", 104.0) {
        tool.tolerance = tol.round().clamp(0.0, 255.0) as u8;
    }
    let mut grow = tool.grow_px as f32;
    if sharp_scrubber(ui, s.fill_grow_px, &mut grow, 0.0..=8.0, " px", 88.0) {
        tool.grow_px = grow.round().clamp(0.0, 8.0) as u32;
    }
    toolbar_divider(ui);
    sharp_checkbox(ui, &mut tool.contiguous, s.sel_contiguous)
        .on_hover_text("Fill only adjacent connected pixels");
    ui.add_space(4.0);
    sharp_checkbox(ui, &mut tool.sample_all_layers, s.sel_sample_all_layers)
        .on_hover_text("Detect fill boundaries across all visible layers");
    toolbar_divider(ui);
    let src_opts = [(false, s.fill_fg), (true, s.fill_bg)];
    sharp_dropdown_tipped(
        ui,
        "fill_src_dd",
        &mut tool.use_bg_color,
        &src_opts,
        84.0,
        "Fill color source (Foreground or Background)",
    );
}

/// Options bar for `ToolId::Gradient`.
pub fn render_gradient_options(
    ui: &mut Ui,
    tool: &mut GradientToolState,
    fg_color: [u8; 3],
    bg_color: [u8; 3],
    editor_open: bool,
    manager_open: bool,
    s: &Strings,
) -> GradientToolbarOutcome {
    let mut out = GradientToolbarOutcome::default();
    if tool.sync_dynamic_colors(fg_color, bg_color) {
        out.params_changed = true;
    }

    // 1. Read-only Tier 2 Gradient Preset Dropdown + dedicated Edit / Manage dialog buttons
    let builtins = builtin_gradient_entries(fg_color, bg_color, s);
    let label = tool.active_preset_label(s);
    if let Some(picked) = gradient_preset_dropdown(
        ui,
        &tool.stops,
        &label,
        tool.active_preset,
        tool.reverse,
        &builtins,
        &tool.custom_presets,
    ) {
        match picked {
            GradientPresetRef::BuiltIn(idx) => {
                tool.apply_builtin_preset(idx, fg_color, bg_color, s);
                out.params_changed = true;
            }
            GradientPresetRef::Custom(idx) => {
                tool.apply_custom_preset(idx);
                out.params_changed = true;
            }
            GradientPresetRef::Detached => {}
        }
    }

    if sharp_icon_button(
        ui,
        PainterIcon::Sliders,
        Vec2::new(24.0, 22.0),
        editor_open,
        "Edit Gradient...",
    )
    .clicked()
    {
        out.open_editor = true;
    }
    if sharp_icon_button(
        ui,
        PainterIcon::Settings,
        Vec2::new(24.0, 22.0),
        manager_open,
        "Manage Gradient Presets...",
    )
    .clicked()
    {
        out.open_manager = true;
    }

    toolbar_divider(ui);

    // 2. Geometry Type, Repeat, Blend Mode, Opacity
    let kind_opts: Vec<(GradientKind, &str)> =
        GradientKind::ALL.iter().map(|&k| (k, k.label())).collect();
    if sharp_dropdown_tipped(
        ui,
        "grad_kind_dd",
        &mut tool.kind,
        &kind_opts,
        82.0,
        "Gradient geometry type",
    ) {
        out.params_changed = true;
    }
    ui.add_space(4.0);

    let repeat_opts: Vec<(GradientRepeat, &str)> = GradientRepeat::ALL
        .iter()
        .map(|&r| (r, r.label()))
        .collect();
    if sharp_dropdown_tipped(
        ui,
        "grad_repeat_dd",
        &mut tool.repeat,
        &repeat_opts,
        82.0,
        "Gradient repeat mode",
    ) {
        out.params_changed = true;
    }
    ui.add_space(4.0);

    let blend_opts: Vec<(BlendMode, &str)> =
        BlendMode::ALL.iter().map(|&b| (b, b.label())).collect();
    if sharp_dropdown_tipped(
        ui,
        "grad_blend_dd",
        &mut tool.blend_mode,
        &blend_opts,
        86.0,
        "Gradient blend mode",
    ) {
        out.params_changed = true;
    }
    ui.add_space(4.0);

    if sharp_scrubber(
        ui,
        s.opt_opacity,
        &mut tool.opacity_pct,
        1.0..=100.0,
        "%",
        90.0,
    ) {
        out.params_changed = true;
    }

    toolbar_divider(ui);
    if sharp_checkbox(ui, &mut tool.reverse, s.grad_reverse)
        .on_hover_text("Reverse gradient color direction")
        .changed()
    {
        out.params_changed = true;
    }
    ui.add_space(4.0);
    if sharp_checkbox(ui, &mut tool.dither, s.grad_dither)
        .on_hover_text("Reduce color banding with subtle dithering")
        .changed()
    {
        out.params_changed = true;
    }

    // 3. Apply / Cancel when an interactive live gradient preview is active
    if tool.live_draft.is_some() {
        toolbar_divider(ui);
        if sharp_button(
            ui,
            s.apply_action,
            Some(PainterIcon::Check),
            ButtonVariant::Primary,
            Vec2::new(68.0, 22.0),
        )
        .on_hover_text("Apply Gradient (Enter)")
        .clicked()
        {
            out.apply = true;
        }
        if sharp_button(
            ui,
            s.dialog_cancel,
            Some(PainterIcon::CancelCircle),
            ButtonVariant::Danger,
            Vec2::new(68.0, 22.0),
        )
        .on_hover_text("Cancel Gradient (Esc)")
        .clicked()
        {
            out.cancel = true;
        }
    }

    out
}

/// Where newly drawn Shape / Pen items are committed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum VectorDrawTarget {
    /// Prefer a Vector layer: append if active layer is Vector, otherwise auto-create a new Vector layer above it.
    #[default]
    VectorLayer,
    /// Rasterize / flatten directly onto the active Paint layer (or append if active layer is Vector).
    FlattenToLayer,
}

/// Options bar for `ToolId::Shape`.
pub fn render_shape_options(
    ui: &mut Ui,
    tool: &mut ShapeToolState,
    target: &mut VectorDrawTarget,
    s: &Strings,
) {
    let target_opts = [
        (VectorDrawTarget::VectorLayer, "Vector Layer"),
        (VectorDrawTarget::FlattenToLayer, "Flatten Layer"),
    ];
    sharp_dropdown_tipped(
        ui,
        "shape_target_dd",
        target,
        &target_opts,
        108.0,
        "Vector Layer: auto-create/use a Vector layer; Flatten Layer: rasterize directly onto active layer",
    );
    toolbar_divider(ui);
    let kind_opts: Vec<(ShapeKind, &str)> = ShapeKind::ALL
        .iter()
        .map(|&k| (k, shape_kind_label(s, k)))
        .collect();
    sharp_dropdown_tipped(
        ui,
        "shape_kind_dd",
        &mut tool.kind,
        &kind_opts,
        112.0,
        "Vector shape type",
    );
    toolbar_divider(ui);
    if tool.kind != ShapeKind::Line {
        sharp_checkbox(ui, &mut tool.fill_enabled, s.shape_fill)
            .on_hover_text("Enable shape interior fill");
        ui.add_space(4.0);
        sharp_checkbox(ui, &mut tool.stroke_enabled, s.shape_stroke)
            .on_hover_text("Enable shape outline stroke");
        ui.add_space(4.0);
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
            104.0,
        );
    } else if matches!(tool.kind, ShapeKind::Polygon | ShapeKind::Star) {
        toolbar_divider(ui);
        let mut sides = tool.sides as f32;
        if sharp_scrubber(ui, s.shape_sides, &mut sides, 3.0..=24.0, "", 82.0) {
            tool.sides = sides.round().clamp(3.0, 24.0) as u32;
        }
    }
}

/// Choose a visible stroke/border color when both Fill and Stroke are enabled.
///
/// If the user picked a non-white BG color, honor it directly; when BG is still the default
/// pure white `[255, 255, 255]` (which would be invisible on a white canvas), fall back to a
/// high-contrast dark or mid-gray outline so the border is always immediately visible.
fn visible_filled_stroke_color(fg: [u8; 3], bg: [u8; 3]) -> [u8; 4] {
    if bg != [255, 255, 255] {
        return [bg[0], bg[1], bg[2], 255];
    }
    let luma = (u16::from(fg[0]) * 77 + u16::from(fg[1]) * 150 + u16::from(fg[2]) * 29) >> 8;
    if luma < 48 {
        [110, 110, 110, 255]
    } else {
        [24, 24, 24, 255]
    }
}

/// Outcome returned by [`render_pen_options`] when the user finishes or cancels an active curve.
#[derive(Debug, Clone, Copy, Default)]
pub struct PenOptionsOutcome {
    pub commit_draft: bool,
    pub cancel_draft: bool,
}

/// Options bar for `ToolId::Pen`.
pub fn render_pen_options(
    ui: &mut Ui,
    tool: &mut PenToolState,
    target: &mut VectorDrawTarget,
    s: &Strings,
) -> PenOptionsOutcome {
    let mut outcome = PenOptionsOutcome::default();
    let p = sharp_palette(ui.ctx());
    let target_opts = [
        (VectorDrawTarget::VectorLayer, "Vector Layer"),
        (VectorDrawTarget::FlattenToLayer, "Flatten Layer"),
    ];
    sharp_dropdown_tipped(
        ui,
        "pen_target_dd",
        target,
        &target_opts,
        108.0,
        "Vector Layer: auto-create/use a Vector layer; Flatten Layer: rasterize directly onto active layer",
    );
    toolbar_divider(ui);
    let prev_mode = tool.mode;
    let mode_opts = [
        (PenToolMode::DrawCurve, s.pen_draw_mode),
        (PenToolMode::EditNodes, s.pen_node_edit),
    ];
    sharp_dropdown_tipped(
        ui,
        "pen_mode_dd",
        &mut tool.mode,
        &mode_opts,
        108.0,
        "Pen mode: Draw new Bézier curve or Edit existing anchor nodes",
    );
    if tool.mode != prev_mode {
        if prev_mode == PenToolMode::DrawCurve && tool.draft_nodes.len() >= 2 {
            outcome.commit_draft = true;
        } else {
            tool.clear_draft();
        }
        tool.drag_target = PenNodeDragTarget::None;
        tool.node_menu = None;
    }
    toolbar_divider(ui);
    sharp_checkbox(ui, &mut tool.fill_enabled, s.shape_fill)
        .on_hover_text("Fill closed path interior");
    ui.add_space(4.0);
    sharp_checkbox(ui, &mut tool.stroke_enabled, s.shape_stroke)
        .on_hover_text("Stroke path outline");
    ui.add_space(4.0);
    sharp_scrubber(
        ui,
        s.shape_stroke_width,
        &mut tool.stroke_width,
        1.0..=64.0,
        " px",
        104.0,
    );
    if tool.mode == PenToolMode::DrawCurve && tool.draft_nodes.len() >= 2 {
        toolbar_divider(ui);
        if sharp_icon_button(
            ui,
            PainterIcon::Check,
            Vec2::new(24.0, 22.0),
            false,
            "Finish path (Enter / Double-click)",
        )
        .clicked()
        {
            outcome.commit_draft = true;
        }
        if sharp_icon_button(
            ui,
            PainterIcon::Close,
            Vec2::new(24.0, 22.0),
            false,
            "Cancel draft path (Esc)",
        )
        .clicked()
        {
            outcome.cancel_draft = true;
        }
    }
    toolbar_divider(ui);
    ui.label(
        egui::RichText::new(s.pen_node_hint)
            .small()
            .color(p.text_muted),
    );
    outcome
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

/// Paint Measure / Ruler tool overlay on canvas with endpoints, horizontal angle reference,
/// and a sharp dark-background distance/angle badge near the midpoint.
pub fn paint_measure_overlay(
    painter: &Painter,
    tf: &CanvasViewTransform,
    start: [f32; 2],
    end: [f32; 2],
    dpi: f32,
    unit: MeasureUnit,
    accent: Color32,
) {
    let a = tf.map_to_widget(Pos2::new(start[0], start[1]));
    let b = tf.map_to_widget(Pos2::new(end[0], end[1]));
    let halo = Color32::from_rgba_unmultiplied(0, 0, 0, 200);

    // Horizontal reference tick from `a` (24px) so angle is visually clear
    let ref_end = a + Vec2::new(24.0, 0.0);
    painter.line_segment(
        [a, ref_end],
        Stroke::new(2.0, Color32::from_rgba_unmultiplied(0, 0, 0, 150)),
    );
    painter.line_segment(
        [a, ref_end],
        Stroke::new(1.0, Color32::from_rgba_unmultiplied(255, 255, 255, 170)),
    );

    // Primary measurement segment
    painter.line_segment([a, b], Stroke::new(2.5, halo));
    painter.line_segment([a, b], Stroke::new(1.25, accent));

    // Crisp 6px crosshairs at `a` and `b`
    let arm = 6.0_f32;
    let halo_stroke = Stroke::new(2.5, halo);
    let fg_stroke = Stroke::new(1.25, accent);
    for pt in [a, b] {
        let h = [Pos2::new(pt.x - arm, pt.y), Pos2::new(pt.x + arm, pt.y)];
        let v = [Pos2::new(pt.x, pt.y - arm), Pos2::new(pt.x, pt.y + arm)];
        painter.line_segment(h, halo_stroke);
        painter.line_segment(v, halo_stroke);
        painter.line_segment(h, fg_stroke);
        painter.line_segment(v, fg_stroke);
    }

    // Sharp dark-background badge near midpoint
    let m = compute_measure_metrics(start, end, dpi, unit);
    let badge_text = format!("{:.1} {} ({:.1}°)", m.dist, m.unit_str, m.angle_deg);
    let galley = painter.layout_no_wrap(badge_text, egui::FontId::monospace(11.0), Color32::WHITE);
    let pad = Vec2::new(6.0, 3.0);
    let badge_size = galley.size() + pad * 2.0;
    let mid = Pos2::new((a.x + b.x) * 0.5, (a.y + b.y) * 0.5);
    let badge_rect = Rect::from_center_size(
        Pos2::new(mid.x, mid.y - badge_size.y * 0.5 - 8.0),
        badge_size,
    );
    painter.rect_filled(
        badge_rect,
        CornerRadius::ZERO,
        Color32::from_rgba_unmultiplied(16, 18, 22, 225),
    );
    painter.rect_stroke(
        badge_rect,
        CornerRadius::ZERO,
        Stroke::new(1.0, accent),
        StrokeKind::Inside,
    );
    painter.galley(
        Pos2::new(
            badge_rect.left() + pad.x,
            badge_rect.center().y - galley.size().y * 0.5,
        ),
        galley,
        Color32::WHITE,
    );
}

fn draw_dashed_segment(painter: &Painter, p0: Pos2, p1: Pos2, stroke: Stroke) {
    let delta = p1 - p0;
    let len = delta.length();
    if len <= 1.0 {
        return;
    }
    let dir = delta / len;
    let dash = 6.0_f32;
    let gap = 4.0_f32;
    let step = dash + gap;
    let mut t = 0.0_f32;
    while t < len {
        let t_end = (t + dash).min(len);
        painter.line_segment([p0 + dir * t, p0 + dir * t_end], stroke);
        t += step;
    }
}

/// Paint Symmetry axis guide lines (Vertical, Horizontal, DualAxis, or N-fold Radial)
/// and a crisp 8×8 center diamond marker at `(cfg.axis_x, cfg.axis_y)`.
pub fn paint_symmetry_overlay(
    painter: &Painter,
    tf: &CanvasViewTransform,
    doc_w: u32,
    doc_h: u32,
    cfg: &painter_core::engine::SymmetryConfig,
    accent: Color32,
) {
    if !cfg.is_active() {
        return;
    }
    let w = doc_w as f32;
    let h = doc_h as f32;
    let halo_stroke = Stroke::new(2.5, Color32::from_rgba_unmultiplied(0, 0, 0, 170));
    let line_stroke = Stroke::new(1.25, accent);
    let draw_guide = |doc_p0: Pos2, doc_p1: Pos2| {
        let p0 = tf.map_to_widget(doc_p0);
        let p1 = tf.map_to_widget(doc_p1);
        draw_dashed_segment(painter, p0, p1, halo_stroke);
        draw_dashed_segment(painter, p0, p1, line_stroke);
    };

    match cfg.mode {
        SymmetryMode::Off => return,
        SymmetryMode::Vertical => {
            draw_guide(Pos2::new(cfg.axis_x, 0.0), Pos2::new(cfg.axis_x, h));
        }
        SymmetryMode::Horizontal => {
            draw_guide(Pos2::new(0.0, cfg.axis_y), Pos2::new(w, cfg.axis_y));
        }
        SymmetryMode::DualAxis => {
            draw_guide(Pos2::new(cfg.axis_x, 0.0), Pos2::new(cfg.axis_x, h));
            draw_guide(Pos2::new(0.0, cfg.axis_y), Pos2::new(w, cfg.axis_y));
        }
        SymmetryMode::Radial => {
            let n = cfg.clamped_radial_segments();
            let radius = w.max(h);
            let origin = Pos2::new(cfg.axis_x, cfg.axis_y);
            for k in 0..n {
                let angle = f32::from(k) * std::f32::consts::TAU / f32::from(n);
                let (sin_a, cos_a) = angle.sin_cos();
                draw_guide(
                    origin,
                    Pos2::new(cfg.axis_x + radius * cos_a, cfg.axis_y + radius * sin_a),
                );
            }
        }
    }

    // Crisp 8×8 diamond center marker at (axis_x, axis_y)
    let center = tf.map_to_widget(Pos2::new(cfg.axis_x, cfg.axis_y));
    let r = 4.0_f32;
    let diamond = vec![
        Pos2::new(center.x, center.y - r),
        Pos2::new(center.x + r, center.y),
        Pos2::new(center.x, center.y + r),
        Pos2::new(center.x - r, center.y),
    ];
    painter.add(Shape::convex_polygon(
        diamond,
        Color32::from_rgba_unmultiplied(16, 18, 22, 220),
        Stroke::new(1.5, accent),
    ));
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
            name: String::new(),
            shape_kind: None,
            visible: true,
            locked: false,
            opacity_pct: 100,
            blend_mode: painter_protocol::BlendMode::Normal,
            id: 0,
            closed: false,
            nodes: nodes.to_vec(),
            fill: None,
            fill_gradient: None,
            fill_rule: VectorFillRule::NonZero,
            stroke: Some([255, 255, 255, 255]),
            stroke_width: 1.0,
            stroke_dash: Vec::new(),
            stroke_cap: VectorLineCap::Round,
            stroke_join: VectorLineJoin::Round,
            stroke_align: VectorStrokeAlign::Center,
            angle_rad: 0.0,
            live_shape: None,
            text: None,
            blend: None,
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

/// Options bar Inspector for `Direct Selection` (`A` flyout sub-tool):
/// node count badge, Corner/Smooth toggle, Add Node (Split), Delete Node(s), and Close/Open Path.
/// Options bar Inspector for `Edit Path` (`DirectSelection`), including the 5-mode switcher,
/// node-type controls (`Corner` / `Cusp` / `Smooth`), `Cut at Node`, segment ops, and path close/delete.
pub fn render_direct_select_options(
    ui: &mut Ui,
    sub_mode: &mut EditPathSubMode,
    items: &[VectorShapeItem],
    selected_nodes: &[(u64, usize)],
    selected_segment: Option<(u64, usize, usize)>,
    s: &Strings,
) -> Option<DirectSelectInspectorAction> {
    let mut action = None;
    let p = sharp_palette(ui.ctx());
    let has_nodes = !selected_nodes.is_empty();
    let has_seg = selected_segment.is_some();
    let ib = Vec2::new(24.0, 22.0);

    // 5-mode Edit Path switcher
    for (mode, icon, tip) in [
        (
            EditPathSubMode::Select,
            PainterIcon::DirectSelect,
            s.tool_edit_path,
        ),
        (
            EditPathSubMode::AddNode,
            PainterIcon::NodeAdd,
            s.tool_edit_path_add,
        ),
        (
            EditPathSubMode::DeleteNode,
            PainterIcon::NodeDelete,
            s.tool_edit_path_delete,
        ),
        (
            EditPathSubMode::SlicePath,
            PainterIcon::PathSlice,
            s.tool_edit_path_slice,
        ),
        (
            EditPathSubMode::ConvertPoint,
            PainterIcon::NodeCusp,
            s.tool_edit_path_convert,
        ),
    ] {
        if sharp_icon_button(ui, icon, ib, *sub_mode == mode, tip).clicked() {
            *sub_mode = mode;
        }
    }
    toolbar_divider(ui);

    // Compact numeric readout only (zero prose clutter — all hints live in tooltips)
    if let Some((iid, nidx)) = selected_nodes.first().copied()
        && selected_nodes.len() == 1
        && !has_seg
        && let Some(node) = items
            .iter()
            .find(|it| it.id == iid)
            .and_then(|it| it.nodes.get(nidx))
    {
        ui.label(
            egui::RichText::new(format!("{:.0}, {:.0}", node.pos[0], node.pos[1]))
                .monospace()
                .small()
                .color(p.text_secondary),
        )
        .on_hover_text("Selected anchor node coordinates (px)");
        toolbar_divider(ui);
    } else if has_seg {
        ui.label(egui::RichText::new("1 seg").small().color(p.text_secondary))
            .on_hover_text("Selected segment (Del = Break, Double-click = Split at cursor)");
        toolbar_divider(ui);
    } else if selected_nodes.len() > 1 {
        ui.label(
            egui::RichText::new(format!("{}", selected_nodes.len()))
                .small()
                .color(p.text_secondary),
        )
        .on_hover_text("Selected anchor nodes");
        toolbar_divider(ui);
    }

    if has_seg {
        if sharp_icon_button(
            ui,
            PainterIcon::SegmentToLine,
            ib,
            false,
            "Convert selected segment to a straight line",
        )
        .clicked()
        {
            action = Some(DirectSelectInspectorAction::SegmentToLine);
        }
        if sharp_icon_button(
            ui,
            PainterIcon::SegmentToCurve,
            ib,
            false,
            "Convert selected segment to an editable cubic Bézier curve",
        )
        .clicked()
        {
            action = Some(DirectSelectInspectorAction::SegmentToCurve);
        }
        if sharp_icon_button(
            ui,
            PainterIcon::SegmentSplit,
            ib,
            false,
            "Split segment at midpoint (or double-click segment to split at cursor)",
        )
        .clicked()
        {
            action = Some(DirectSelectInspectorAction::SplitSegment);
        }
        if sharp_icon_button(
            ui,
            PainterIcon::SegmentDetach,
            ib,
            false,
            "Detach segment as an independent open path",
        )
        .clicked()
        {
            action = Some(DirectSelectInspectorAction::DetachSegment);
        }
        if sharp_icon_button(
            ui,
            PainterIcon::SegmentBreak,
            ib,
            false,
            "Break / delete selected segment while keeping both anchor nodes (Del)",
        )
        .clicked()
        {
            action = Some(DirectSelectInspectorAction::BreakSegment);
        }
    } else {
        ui.add_enabled_ui(has_nodes, |ui| {
            if sharp_icon_button(
                ui,
                PainterIcon::NodeCorner,
                ib,
                false,
                "Convert selected anchor node(s) to sharp corner (collapse handles)",
            )
            .clicked()
            {
                action = Some(DirectSelectInspectorAction::SetNodeCorner);
            }
            if sharp_icon_button(ui, PainterIcon::NodeCusp, ib, false, s.ctx_cusp_node).clicked() {
                action = Some(DirectSelectInspectorAction::SetNodeCusp);
            }
            if sharp_icon_button(
                ui,
                PainterIcon::NodeSmooth,
                ib,
                false,
                "Convert selected anchor node(s) to smooth mirrored tangents",
            )
            .clicked()
            {
                action = Some(DirectSelectInspectorAction::SetNodeSmooth);
            }
            if sharp_icon_button(ui, PainterIcon::PathSlice, ib, false, s.ctx_cut_at_node).clicked()
            {
                action = Some(DirectSelectInspectorAction::CutAtNode);
            }
            if sharp_icon_button(
                ui,
                PainterIcon::SegmentSplit,
                ib,
                false,
                "Insert midpoint anchor node after selected node (de Casteljau)",
            )
            .clicked()
            {
                action = Some(DirectSelectInspectorAction::SplitSegment);
            }
            if selected_nodes.len() == 2
                && sharp_icon_button(
                    ui,
                    PainterIcon::PathJoin,
                    ib,
                    false,
                    "Connect two selected open endpoint nodes with a segment",
                )
                .clicked()
            {
                action = Some(DirectSelectInspectorAction::JoinEndpoints);
            }
            if sharp_icon_button(
                ui,
                PainterIcon::PathClose,
                ib,
                false,
                "Toggle open / closed path",
            )
            .clicked()
            {
                action = Some(DirectSelectInspectorAction::ToggleClosed);
            }
            if sharp_icon_button(
                ui,
                PainterIcon::Trash,
                ib,
                false,
                "Delete selected anchor node(s) (Del)",
            )
            .clicked()
            {
                action = Some(DirectSelectInspectorAction::DeleteNodes);
            }
        });
    }

    action
}

/// Compute the screen-space position of a [`LiveCornerWidget`] along its inward bisector at
/// `max(14px_screen, current_radius_screen)`.
pub fn corner_widget_screen_pos(tf: &CanvasViewTransform, w: &LiveCornerWidget) -> Pos2 {
    let v_scr = tf.map_to_widget(Pos2::new(w.vertex_doc[0], w.vertex_doc[1]));
    let tip_scr = tf.map_to_widget(Pos2::new(
        w.vertex_doc[0] + w.inward_dir[0],
        w.vertex_doc[1] + w.inward_dir[1],
    ));
    let dir_scr = (tip_scr - v_scr).normalized();
    let dist_scr = (w.current_radius * tf.zoom() as f32).max(14.0);
    v_scr + dir_scr * dist_scr
}

/// Generous, closest-wins hit-test for `Direct Selection`:
/// 1. Bézier handles (`14px` radius) of visible handles (selected nodes + adjacent curve endpoints)
/// 2. Anchor nodes (`13px` radius)
/// 3. Live Corner Widgets (`11px` radius) for parametric shapes
/// 4. Path segments (`9px` radius) so clicking/dragging a segment moves both endpoints cleanly!
pub fn hit_test_direct_select(
    tf: &CanvasViewTransform,
    items: &[VectorShapeItem],
    selected_nodes: &[(u64, usize)],
    pointer_screen: Pos2,
) -> DirectSelectHoverTarget {
    let shows_handles = |item: &VectorShapeItem, nidx: usize| -> bool {
        if selected_nodes.contains(&(item.id, nidx)) {
            return true;
        }
        let n = item.nodes.len();
        if n < 2 {
            return false;
        }
        let prev = if nidx == 0 {
            if item.closed { Some(n - 1) } else { None }
        } else {
            Some(nidx - 1)
        };
        let next = if nidx + 1 == n {
            if item.closed { Some(0) } else { None }
        } else {
            Some(nidx + 1)
        };
        prev.is_some_and(|p| selected_nodes.contains(&(item.id, p)))
            || next.is_some_and(|nx| selected_nodes.contains(&(item.id, nx)))
    };

    // 1. Closest visible Bézier handle within 14px
    let mut best_handle: Option<(f32, DirectSelectHoverTarget)> = None;
    for item in items.iter().rev() {
        if item.is_text() || !item.is_editable() {
            continue;
        }
        for (nidx, node) in item.nodes.iter().enumerate() {
            if !shows_handles(item, nidx) {
                continue;
            }
            if node.handle_in != node.pos {
                let hi = tf.map_to_widget(Pos2::new(node.handle_in[0], node.handle_in[1]));
                let d = pointer_screen.distance(hi);
                if d <= 14.0 && best_handle.is_none_or(|b| d < b.0) {
                    best_handle = Some((d, DirectSelectHoverTarget::HandleIn(item.id, nidx)));
                }
            }
            if node.handle_out != node.pos {
                let ho = tf.map_to_widget(Pos2::new(node.handle_out[0], node.handle_out[1]));
                let d = pointer_screen.distance(ho);
                if d <= 14.0 && best_handle.is_none_or(|b| d < b.0) {
                    best_handle = Some((d, DirectSelectHoverTarget::HandleOut(item.id, nidx)));
                }
            }
        }
    }
    if let Some((_, target)) = best_handle {
        return target;
    }

    // 2. Closest anchor node within 13px
    let mut best_anchor: Option<(f32, DirectSelectHoverTarget)> = None;
    for item in items.iter().rev() {
        if item.is_text() || !item.is_editable() {
            continue;
        }
        for (nidx, node) in item.nodes.iter().enumerate() {
            let pos = tf.map_to_widget(Pos2::new(node.pos[0], node.pos[1]));
            let d = pointer_screen.distance(pos);
            if d <= 13.0 && best_anchor.is_none_or(|b| d < b.0) {
                best_anchor = Some((d, DirectSelectHoverTarget::Anchor(item.id, nidx)));
            }
        }
    }
    if let Some((_, target)) = best_anchor {
        return target;
    }

    // 3. Closest Live Corner Widget within 11px (parametric shapes only)
    let mut best_corner: Option<(f32, DirectSelectHoverTarget)> = None;
    for item in items.iter().rev() {
        if item.is_text() || !item.is_editable() || item.live_shape.is_none() {
            continue;
        }
        for w in item.live_corner_widgets() {
            let pos = corner_widget_screen_pos(tf, &w);
            let d = pointer_screen.distance(pos);
            if d <= 11.0 && best_corner.is_none_or(|b| d < b.0) {
                best_corner = Some((
                    d,
                    DirectSelectHoverTarget::CornerWidget(item.id, w.corner_idx),
                ));
            }
        }
    }
    if let Some((_, target)) = best_corner {
        return target;
    }

    // 4. Closest path segment within 9px
    let mut best_seg: Option<(f32, DirectSelectHoverTarget)> = None;
    for item in items.iter().rev() {
        if item.is_text() || item.nodes.len() < 2 {
            continue;
        }
        let n = item.nodes.len();
        let seg_count = if item.closed { n } else { n - 1 };
        let steps = 12usize;
        for si in 0..seg_count {
            let next_i = (si + 1) % n;
            let a = &item.nodes[si];
            let b = &item.nodes[next_i];
            let mut prev_pt = tf.map_to_widget(Pos2::new(a.pos[0], a.pos[1]));
            for step in 1..=steps {
                let t = step as f32 / steps as f32;
                let u = 1.0 - t;
                let px = u * u * u * a.pos[0]
                    + 3.0 * u * u * t * a.handle_out[0]
                    + 3.0 * u * t * t * b.handle_in[0]
                    + t * t * t * b.pos[0];
                let py = u * u * u * a.pos[1]
                    + 3.0 * u * u * t * a.handle_out[1]
                    + 3.0 * u * t * t * b.handle_in[1]
                    + t * t * t * b.pos[1];
                let cur_pt = tf.map_to_widget(Pos2::new(px, py));
                let d = dist_point_to_segment(pointer_screen, prev_pt, cur_pt);
                if d <= 9.0 && best_seg.is_none_or(|best| d < best.0) {
                    best_seg = Some((d, DirectSelectHoverTarget::Segment(item.id, si, next_i)));
                }
                prev_pt = cur_pt;
            }
        }
    }
    if let Some((_, target)) = best_seg {
        return target;
    }

    DirectSelectHoverTarget::None
}

/// Paint the `Direct Selection` multi-node, Bézier handle & Live Corner Widget overlay over all
/// editable paths on the active Vector layer, with generous high-contrast nodes, live hover glow,
/// corner radius badge (`R: …px`), and marquee.
#[allow(clippy::too_many_arguments)]
pub fn paint_direct_select_overlay(
    painter: &Painter,
    tf: &CanvasViewTransform,
    items: &[VectorShapeItem],
    selected_nodes: &[(u64, usize)],
    selected_segment: Option<(u64, usize, usize)>,
    hover_target: DirectSelectHoverTarget,
    active_corner_hud: Option<(u64, usize, f32)>,
    marquee: Option<[f32; 4]>,
    accent: Color32,
) {
    let path_stroke = Stroke::new(
        1.25,
        Color32::from_rgba_unmultiplied(accent.r(), accent.g(), accent.b(), 210),
    );
    let hover_seg_stroke = Stroke::new(2.5, Color32::from_rgb(56, 189, 248));
    let handle_line = Stroke::new(1.25, Color32::from_rgb(56, 189, 248));
    let halo_stroke = Stroke::new(1.0, Color32::from_rgba_unmultiplied(0, 0, 0, 170));

    for item in items {
        if item.is_text() || item.nodes.is_empty() {
            continue;
        }
        // Thin vector path contour
        let poly = flatten_bezier_path(item, 16);
        for seg in poly.windows(2) {
            let a = tf.map_to_widget(Pos2::new(seg[0][0], seg[0][1]));
            let b = tf.map_to_widget(Pos2::new(seg[1][0], seg[1][1]));
            painter.line_segment([a, b], path_stroke);
        }
        // For Live Blend objects, also sketch subtle contours of the first & last keyframe shapes
        if item.is_blend() {
            let steps = painter_core::engine::evaluate_vector_blend(item);
            let kf_stroke = Stroke::new(
                1.0,
                Color32::from_rgba_unmultiplied(accent.r(), accent.g(), accent.b(), 120),
            );
            for kf in [steps.first(), steps.last()].into_iter().flatten() {
                let kpoly = flatten_bezier_path(kf, 12);
                for seg in kpoly.windows(2) {
                    let a = tf.map_to_widget(Pos2::new(seg[0][0], seg[0][1]));
                    let b = tf.map_to_widget(Pos2::new(seg[1][0], seg[1][1]));
                    painter.line_segment([a, b], kf_stroke);
                }
            }
        }

        // Highlight selected segment distinctly from hover
        if let Some((sid, si, next_i)) = selected_segment
            && sid == item.id
            && si < item.nodes.len()
            && next_i < item.nodes.len()
        {
            let a = &item.nodes[si];
            let b = &item.nodes[next_i];
            let steps = 20usize;
            let sel_halo = Stroke::new(4.5, Color32::from_rgba_unmultiplied(255, 255, 255, 210));
            let sel_stroke = Stroke::new(2.5, accent);
            let mut prev_pt = tf.map_to_widget(Pos2::new(a.pos[0], a.pos[1]));
            for step in 1..=steps {
                let t = step as f32 / steps as f32;
                let u = 1.0 - t;
                let px = u * u * u * a.pos[0]
                    + 3.0 * u * u * t * a.handle_out[0]
                    + 3.0 * u * t * t * b.handle_in[0]
                    + t * t * t * b.pos[0];
                let py = u * u * u * a.pos[1]
                    + 3.0 * u * u * t * a.handle_out[1]
                    + 3.0 * u * t * t * b.handle_in[1]
                    + t * t * t * b.pos[1];
                let cur_pt = tf.map_to_widget(Pos2::new(px, py));
                painter.line_segment([prev_pt, cur_pt], sel_halo);
                painter.line_segment([prev_pt, cur_pt], sel_stroke);
                prev_pt = cur_pt;
            }
        }

        // Highlight hovered segment so user clearly sees they can drag it
        if let DirectSelectHoverTarget::Segment(hid, si, next_i) = hover_target
            && hid == item.id
            && si < item.nodes.len()
            && next_i < item.nodes.len()
        {
            let a = &item.nodes[si];
            let b = &item.nodes[next_i];
            let steps = 16usize;
            let mut prev_pt = tf.map_to_widget(Pos2::new(a.pos[0], a.pos[1]));
            for step in 1..=steps {
                let t = step as f32 / steps as f32;
                let u = 1.0 - t;
                let px = u * u * u * a.pos[0]
                    + 3.0 * u * u * t * a.handle_out[0]
                    + 3.0 * u * t * t * b.handle_in[0]
                    + t * t * t * b.pos[0];
                let py = u * u * u * a.pos[1]
                    + 3.0 * u * u * t * a.handle_out[1]
                    + 3.0 * u * t * t * b.handle_in[1]
                    + t * t * t * b.pos[1];
                let cur_pt = tf.map_to_widget(Pos2::new(px, py));
                painter.line_segment([prev_pt, cur_pt], hover_seg_stroke);
                prev_pt = cur_pt;
            }
        }

        let n = item.nodes.len();
        for (nidx, node) in item.nodes.iter().enumerate() {
            let is_sel = selected_nodes.contains(&(item.id, nidx));
            let is_adj = if n >= 2 {
                let prev = if nidx == 0 {
                    if item.closed { Some(n - 1) } else { None }
                } else {
                    Some(nidx - 1)
                };
                let next = if nidx + 1 == n {
                    if item.closed { Some(0) } else { None }
                } else {
                    Some(nidx + 1)
                };
                prev.is_some_and(|p| selected_nodes.contains(&(item.id, p)))
                    || next.is_some_and(|nx| selected_nodes.contains(&(item.id, nx)))
            } else {
                false
            };
            let pos = tf.map_to_widget(Pos2::new(node.pos[0], node.pos[1]));

            if is_sel || is_adj {
                if node.handle_in != node.pos {
                    let hi = tf.map_to_widget(Pos2::new(node.handle_in[0], node.handle_in[1]));
                    let hovered = hover_target == DirectSelectHoverTarget::HandleIn(item.id, nidx);
                    let r = if hovered { 6.5 } else { 5.0 };
                    painter.line_segment([pos, hi], handle_line);
                    painter.circle_filled(
                        hi,
                        r,
                        if hovered {
                            Color32::from_rgb(56, 189, 248)
                        } else {
                            Color32::WHITE
                        },
                    );
                    painter.circle_stroke(hi, r, Stroke::new(1.5, Color32::from_rgb(14, 116, 144)));
                }
                if node.handle_out != node.pos {
                    let ho = tf.map_to_widget(Pos2::new(node.handle_out[0], node.handle_out[1]));
                    let hovered = hover_target == DirectSelectHoverTarget::HandleOut(item.id, nidx);
                    let r = if hovered { 6.5 } else { 5.0 };
                    painter.line_segment([pos, ho], handle_line);
                    painter.circle_filled(
                        ho,
                        r,
                        if hovered {
                            Color32::from_rgb(56, 189, 248)
                        } else {
                            Color32::WHITE
                        },
                    );
                    painter.circle_stroke(ho, r, Stroke::new(1.5, Color32::from_rgb(14, 116, 144)));
                }
            }

            // High-visibility anchor square (8x8 unselected, 10x10 selected/hovered) with dark halo
            let is_hovered = hover_target == DirectSelectHoverTarget::Anchor(item.id, nidx);
            let (sz, fill, border) = if is_sel {
                (10.0, accent, Stroke::new(1.5, Color32::WHITE))
            } else if is_hovered {
                (
                    10.0,
                    Color32::from_rgb(56, 189, 248),
                    Stroke::new(1.5, Color32::WHITE),
                )
            } else {
                (8.0, Color32::WHITE, Stroke::new(1.5, accent))
            };
            let rect = Rect::from_center_size(pos, Vec2::splat(sz));
            painter.rect_stroke(
                rect.expand(1.0),
                CornerRadius::ZERO,
                halo_stroke,
                StrokeKind::Outside,
            );
            painter.rect_filled(rect, CornerRadius::ZERO, fill);
            painter.rect_stroke(rect, CornerRadius::ZERO, border, StrokeKind::Inside);
        }

        // Live Corner Widgets (only rendered in DirectSelection for parametric shapes)
        if item.is_editable() && item.live_shape.is_some() {
            let p = sharp_palette(painter.ctx());
            let dark_halo = Color32::from_rgba_unmultiplied(0, 0, 0, 175);
            for w in item.live_corner_widgets() {
                let pos = corner_widget_screen_pos(tf, &w);
                let is_hovered =
                    hover_target == DirectSelectHoverTarget::CornerWidget(item.id, w.corner_idx);
                let is_active = active_corner_hud
                    .is_some_and(|(aid, aci, _)| aid == item.id && aci == w.corner_idx);
                let r = if is_hovered || is_active { 6.0 } else { 5.0 };
                let ring_col = if is_active || is_hovered {
                    Color32::from_rgb(56, 189, 248)
                } else {
                    accent
                };
                painter.circle_filled(pos, r + 1.0, dark_halo);
                painter.circle_filled(pos, r, Color32::WHITE);
                painter.circle_stroke(pos, r, Stroke::new(1.5, ring_col));
                painter.circle_filled(pos, 1.8, ring_col);

                if let Some((aid, aci, rad)) = active_corner_hud
                    && aid == item.id
                    && aci == w.corner_idx
                {
                    let v_scr = tf.map_to_widget(Pos2::new(w.vertex_doc[0], w.vertex_doc[1]));
                    painter.line_segment([v_scr, pos], Stroke::new(1.2, ring_col));
                    let label = format!("R: {rad:.1}px");
                    let galley = painter.layout_no_wrap(
                        label,
                        egui::FontId::proportional(11.0),
                        p.text_primary,
                    );
                    let pad_x = 6.0;
                    let pad_y = 3.0;
                    let bsize =
                        Vec2::new(galley.size().x + pad_x * 2.0, galley.size().y + pad_y * 2.0);
                    let brect = Rect::from_min_size(pos + Vec2::new(12.0, -bsize.y - 8.0), bsize);
                    painter.rect_filled(brect, CornerRadius::same(2), p.bg_surface);
                    painter.rect_stroke(
                        brect,
                        CornerRadius::same(2),
                        Stroke::new(1.0, p.accent),
                        StrokeKind::Inside,
                    );
                    painter.galley(
                        Pos2::new(
                            brect.left() + pad_x,
                            brect.center().y - galley.size().y * 0.5,
                        ),
                        galley,
                        p.text_primary,
                    );
                }
            }
        }
    }

    if let Some([x0, y0, x1, y1]) = marquee {
        let a = tf.map_to_widget(Pos2::new(x0, y0));
        let b = tf.map_to_widget(Pos2::new(x1, y1));
        let rect = Rect::from_two_pos(a, b);
        painter.rect_filled(
            rect,
            CornerRadius::ZERO,
            Color32::from_rgba_unmultiplied(accent.r(), accent.g(), accent.b(), 36),
        );
        painter.rect_stroke(
            rect,
            CornerRadius::ZERO,
            Stroke::new(1.0, accent),
            StrokeKind::Inside,
        );
    }
}

/// Paint the `SelectShape` (object-level) overlay: a thin highlight per selected shape, the
/// oriented bounding box (OBB) with eight scale handles, top rotation handle, draggable pivot
/// reticle, optional live rotation HUD, plus the dashed rubber-band rectangle while a marquee
/// drag is in progress.
#[allow(clippy::too_many_arguments)]
pub fn paint_select_shape_overlay(
    painter: &Painter,
    tf: &CanvasViewTransform,
    items: &[VectorShapeItem],
    selected_ids: &[u64],
    custom_pivot_doc: Option<[f32; 2]>,
    rotate_hud: Option<TransformRotateHud>,
    marquee_rect_doc: Option<[f32; 4]>,
    accent: Color32,
) {
    let dark = Color32::from_rgba_unmultiplied(0, 0, 0, 190);
    let to_screen = |p: [f32; 2]| tf.map_to_widget(Pos2::new(p[0], p[1]));

    for item in items.iter().filter(|it| selected_ids.contains(&it.id)) {
        paint_vector_item_preview(painter, tf, item, accent);
        if item.is_blend() {
            // Draw Spine endpoint anchors so the user immediately sees the Illustrator-style live Spine
            for nd in &item.nodes {
                let p = to_screen(nd.pos);
                painter.circle_filled(p, 3.5, Color32::WHITE);
                painter.circle_stroke(p, 3.5, Stroke::new(1.25, accent));
            }
        }
    }

    if let Some((obb_corners, _angle)) = combined_vector_obb(items, selected_ids) {
        let screen_corners = obb_corners.map(to_screen);
        let pivot_doc = custom_pivot_doc.unwrap_or([
            (obb_corners[0][0] + obb_corners[1][0] + obb_corners[2][0] + obb_corners[3][0]) * 0.25,
            (obb_corners[0][1] + obb_corners[1][1] + obb_corners[2][1] + obb_corners[3][1]) * 0.25,
        ]);
        let pivot_screen = to_screen(pivot_doc);
        paint_transform_overlay_ex(painter, screen_corners, pivot_screen, rotate_hud);
    }

    if let Some([ax, ay, bx, by]) = marquee_rect_doc {
        let (x0, x1) = (ax.min(bx), ax.max(bx));
        let (y0, y1) = (ay.min(by), ay.max(by));
        let c0 = to_screen([x0, y0]);
        let c1 = to_screen([x1, y0]);
        let c2 = to_screen([x1, y1]);
        let c3 = to_screen([x0, y1]);
        let edges = [(c0, c1), (c1, c2), (c2, c3), (c3, c0)];
        for (a, b) in edges {
            paint_dashed_segment(painter, a, b, 6.0, 4.0, Stroke::new(1.0, dark));
            paint_dashed_segment(painter, a, b, 6.0, 4.0, Stroke::new(1.0, accent));
        }
    }
}

/// Cursor icon for hovering a vector selection handle.
#[allow(dead_code)]
pub fn cursor_for_transform_handle(handle: TransformHandle) -> egui::CursorIcon {
    use egui::CursorIcon;
    match handle {
        TransformHandle::Rotate => CursorIcon::Grabbing,
        TransformHandle::Scale(ScaleHandle::N | ScaleHandle::S) => CursorIcon::ResizeVertical,
        TransformHandle::Scale(ScaleHandle::E | ScaleHandle::W) => CursorIcon::ResizeHorizontal,
        TransformHandle::Scale(ScaleHandle::NW | ScaleHandle::SE) => CursorIcon::ResizeNwSe,
        TransformHandle::Scale(ScaleHandle::NE | ScaleHandle::SW) => CursorIcon::ResizeNeSw,
    }
}

/// Draw one dashed line segment in screen space (egui strokes have no dash pattern).
fn paint_dashed_segment(painter: &Painter, a: Pos2, b: Pos2, dash: f32, gap: f32, stroke: Stroke) {
    let total = (b - a).length();
    if total <= 1e-3 {
        return;
    }
    let dir = (b - a) / total;
    let mut t = 0.0;
    while t < total {
        let t1 = (t + dash).min(total);
        painter.line_segment([a + dir * t, a + dir * t1], stroke);
        t = t1 + gap;
    }
}

/// Hit-test tangent handles first, then anchor squares, in screen space.
pub fn hit_test_vector_node_or_handle(
    tf: &CanvasViewTransform,
    item: &VectorShapeItem,
    pointer_screen: Pos2,
    hit_radius_px: f32,
) -> PenNodeDragTarget {
    if item.is_text() || !item.is_editable() {
        return PenNodeDragTarget::None;
    }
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

/// True geometry-aware hit-test for a single `VectorShapeItem` (exact stroke distance +
/// interior fill polygon for closed filled/text shapes; hollow strokes pass through inside).
pub fn hit_test_single_vector_item(
    tf: &CanvasViewTransform,
    item: &VectorShapeItem,
    pointer_screen: Pos2,
    hit_radius_px: f32,
) -> bool {
    if !item.is_editable() || item.opacity_pct == 0 {
        return false;
    }
    if item.is_blend() {
        for step in painter_core::engine::evaluate_vector_blend(item) {
            if hit_test_single_vector_item(tf, &step, pointer_screen, hit_radius_px) {
                return true;
            }
        }
    }
    let doc_pt = tf.map_to_document(pointer_screen);
    let stroke_half_screen = if item.stroke.is_some() {
        (item.stroke_width * 0.5) as f64 * tf.zoom().abs()
    } else {
        0.0
    } as f32;
    let edge_radius = hit_radius_px + stroke_half_screen;
    let poly = flatten_bezier_path(item, 12);
    for seg in poly.windows(2) {
        let a = tf.map_to_widget(Pos2::new(seg[0][0], seg[0][1]));
        let b = tf.map_to_widget(Pos2::new(seg[1][0], seg[1][1]));
        if dist_point_to_segment(pointer_screen, a, b) <= edge_radius {
            return true;
        }
    }
    item.closed
        && (item.fill.is_some() || item.is_text())
        && point_in_vector_item_fill(item, [doc_pt.x, doc_pt.y])
}

/// Hit-test the topmost `VectorShapeItem` under `pointer_screen` (nodes/handles, stroke, or fill).
pub fn hit_test_vector_item(
    tf: &CanvasViewTransform,
    items: &[VectorShapeItem],
    pointer_screen: Pos2,
    hit_radius_px: f32,
) -> Option<usize> {
    for (idx, item) in items.iter().enumerate().rev() {
        if hit_test_vector_node_or_handle(tf, item, pointer_screen, hit_radius_px)
            != PenNodeDragTarget::None
            || hit_test_single_vector_item(tf, item, pointer_screen, hit_radius_px)
        {
            return Some(idx);
        }
    }
    None
}

/// Hit-test the shared selection bounding box: eight scale squares plus the rotate button
/// floating ~24 screen px above the midpoint of the top edge. Checked before shape bodies.
#[allow(dead_code)]
pub fn hit_test_selection_handles(
    tf: &CanvasViewTransform,
    bounds: [f32; 4],
    pointer_screen: Pos2,
    hit_radius_px: f32,
) -> Option<TransformHandle> {
    let top_mid_doc = ScaleHandle::N.point(bounds);
    let top_mid = tf.map_to_widget(Pos2::new(top_mid_doc[0], top_mid_doc[1]));
    let rotate_center = top_mid - Vec2::new(0.0, 24.0);
    if pointer_screen.distance(rotate_center) <= hit_radius_px {
        return Some(TransformHandle::Rotate);
    }
    for handle in ScaleHandle::ALL {
        let p = handle.point(bounds);
        let center = tf.map_to_widget(Pos2::new(p[0], p[1]));
        if pointer_screen.distance(center) <= hit_radius_px {
            return Some(TransformHandle::Scale(handle));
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
    if target != PenNodeDragTarget::None {
        item.live_shape = None;
    }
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
                if alt_down {
                    n.smooth = false;
                } else if n.smooth {
                    n.handle_out = [2.0 * n.pos[0] - doc_pt[0], 2.0 * n.pos[1] - doc_pt[1]];
                }
            }
        }
        PenNodeDragTarget::HandleOut(idx) => {
            if let Some(n) = item.nodes.get_mut(idx) {
                n.handle_out = doc_pt;
                if alt_down {
                    n.smooth = false;
                } else if n.smooth {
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
    item.live_shape = None;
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
