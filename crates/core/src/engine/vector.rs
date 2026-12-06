//! Tier 1 Vector, Shape, and Cubic Bézier Path Engine (0% GUI dependencies).

use std::f32::consts::{FRAC_PI_2, PI, TAU};

use painter_protocol::{BlendMode, SelectionOp};
use serde::{Deserialize, Serialize};

use crate::engine::blend::composite_stroke_pixel;
use crate::engine::selection::SelectionMask;
use crate::engine::surface::{PixelPatchUndo, PixelRect, extract_rgba_patch};

/// Cubic Bézier quarter-circle handle factor `4/3 * (sqrt(2) - 1)`.
const KAPPA: f32 = 0.552_284_8;

/// Single anchor node of a cubic Bézier path in document coordinates.
/// For sharp corner nodes, `handle_in == pos` and `handle_out == pos`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BezierNode {
    pub pos: [f32; 2],
    pub handle_in: [f32; 2],
    pub handle_out: [f32; 2],
    pub smooth: bool,
}

impl BezierNode {
    /// Construct a sharp corner node with collapsed handles.
    pub const fn corner(pos: [f32; 2]) -> Self {
        Self {
            pos,
            handle_in: pos,
            handle_out: pos,
            smooth: false,
        }
    }
}

/// Horizontal text alignment for editable [`VectorTextData`] objects.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VectorTextAlign {
    #[default]
    Left,
    Center,
    Right,
}

fn default_text_line_height() -> f32 {
    1.25
}

/// Editable non-destructive Text Object payload stored inside a [`VectorShapeItem`] on a
/// `LayerNodeKind::Vector` layer (Krita-style unified Vector Layer).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct VectorTextData {
    pub content: String,
    /// Font identifier matching `EmbeddedFont::serde_key` (e.g. `"noto_sans"`, `"roboto"`).
    pub font_key: String,
    pub font_size: f32,
    pub bold: bool,
    pub italic: bool,
    pub align: VectorTextAlign,
    /// Optional fixed text box width for word wrapping (`None` = auto width from longest line).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub box_width: Option<f32>,
    /// Line-height multiplier (defaults to `1.25`).
    #[serde(default = "default_text_line_height")]
    pub line_height: f32,
    /// Document-space top-left origin of the unrotated text bounding box.
    pub anchor: [f32; 2],
    /// Non-destructive rotation in radians around the text box center.
    #[serde(default)]
    pub rotation_rad: f32,
    /// Cached unrotated layout size `[width, height]` in document pixels.
    #[serde(default)]
    pub layout_size: [f32; 2],
}

impl VectorTextData {
    /// Center of the text box in document coordinates.
    pub fn center(&self) -> [f32; 2] {
        [
            self.anchor[0] + self.layout_size[0] * 0.5,
            self.anchor[1] + self.layout_size[1] * 0.5,
        ]
    }

    /// Four oriented bounding-box corners (TL, TR, BR, BL) rotated around [`Self::center`].
    pub fn oriented_corners(&self) -> [[f32; 2]; 4] {
        let x0 = self.anchor[0];
        let y0 = self.anchor[1];
        let x1 = x0 + self.layout_size[0].max(8.0);
        let y1 = y0 + self.layout_size[1].max(8.0);
        let raw = [[x0, y0], [x1, y0], [x1, y1], [x0, y1]];
        if self.rotation_rad.abs() < 1e-6 {
            return raw;
        }
        let c = self.center();
        let (sin, cos) = self.rotation_rad.sin_cos();
        [
            rotate_point_around(raw[0], c, sin, cos),
            rotate_point_around(raw[1], c, sin, cos),
            rotate_point_around(raw[2], c, sin, cos),
            rotate_point_around(raw[3], c, sin, cos),
        ]
    }
}

/// Straight RGBA8 bitmap produced by an external text rasterizer callback (e.g. `usvg`/`resvg`
/// in `painter-gui`) for compositing a Text Object onto a Vector Layer buffer.
#[derive(Debug, Clone)]
pub struct RasterizedTextBitmap {
    pub width: u32,
    pub height: u32,
    pub origin_x: i32,
    pub origin_y: i32,
    pub rgba: Vec<u8>,
}

/// Parametric shape, editable cubic Bézier path, or live editable Text Object for Vector Layers.
/// Non-destructive parametric geometry for Live Shapes (Rectangle, Polygon, Star, Ellipse).
/// Stored on [`VectorShapeItem::live_shape`] and automatically cleared (`None`) when the user
/// edits individual Bézier anchors/handles directly.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum LiveShapeParams {
    Rect {
        center: [f32; 2],
        half_size: [f32; 2],
        angle_rad: f32,
        /// Per-corner radii `[TL, TR, BR, BL]` in document pixels.
        radii: [f32; 4],
    },
    Polygon {
        center: [f32; 2],
        rx: f32,
        ry: f32,
        angle_rad: f32,
        sides: u32,
        corner_radius: f32,
    },
    Star {
        center: [f32; 2],
        rx: f32,
        ry: f32,
        angle_rad: f32,
        points: u32,
        inner_ratio: f32,
        corner_radius: f32,
    },
    Ellipse {
        center: [f32; 2],
        rx: f32,
        ry: f32,
        angle_rad: f32,
    },
}

/// Geometry descriptor for a single Live Corner Widget shown in `DirectSelection`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LiveCornerWidget {
    pub corner_idx: usize,
    /// Unrounded geometric vertex in document coordinates.
    pub vertex_doc: [f32; 2],
    /// Unit vector pointing inward along the corner bisector in document coordinates.
    pub inward_dir: [f32; 2],
    /// Current corner radius in document pixels.
    pub current_radius: f32,
    /// Maximum allowable corner radius in document pixels.
    pub max_radius: f32,
}

/// Fill rule for closed vector paths (`NonZero` winding default, or `EvenOdd` parity).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VectorFillRule {
    #[default]
    NonZero,
    EvenOdd,
}

/// Stroke endpoint cap style for open paths and dash segments.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VectorLineCap {
    #[default]
    Round,
    Butt,
    Square,
}

/// Stroke corner join style.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VectorLineJoin {
    #[default]
    Round,
    Miter,
    Bevel,
}

/// Stroke alignment relative to a closed path boundary.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VectorStrokeAlign {
    #[default]
    Center,
    Inside,
    Outside,
}

/// Optional linear or radial gradient fill directly on a [`VectorShapeItem`].
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct VectorGradientFill {
    pub start_color: [u8; 4],
    pub end_color: [u8; 4],
    #[serde(default)]
    pub angle_deg: f32,
    #[serde(default)]
    pub radial: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct VectorShapeItem {
    pub id: u64,
    #[serde(default)]
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shape_kind: Option<painter_protocol::ShapeKind>,
    #[serde(default = "vector_visible")]
    pub visible: bool,
    #[serde(default)]
    pub locked: bool,
    #[serde(default = "vector_opacity")]
    pub opacity_pct: u8,
    #[serde(default)]
    pub blend_mode: painter_protocol::BlendMode,
    pub closed: bool,
    pub nodes: Vec<BezierNode>,
    pub fill: Option<[u8; 4]>,
    /// Optional linear/radial gradient fill (takes precedence over solid `fill` when `Some`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fill_gradient: Option<VectorGradientFill>,
    pub stroke: Option<[u8; 4]>,
    pub stroke_width: f32,
    /// Fill rule (`NonZero` default, or `EvenOdd`).
    #[serde(default)]
    pub fill_rule: VectorFillRule,
    /// Optional alternating dash/gap pattern in document pixels (empty = solid stroke).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub stroke_dash: Vec<f32>,
    /// Stroke cap style (`Round` default, `Butt`, or `Square`).
    #[serde(default)]
    pub stroke_cap: VectorLineCap,
    /// Stroke corner join style (`Round` default, `Miter`, or `Bevel`).
    #[serde(default)]
    pub stroke_join: VectorLineJoin,
    /// Stroke alignment (`Center` default, `Inside`, or `Outside`).
    #[serde(default)]
    pub stroke_align: VectorStrokeAlign,
    /// Accumulated rotation angle in radians for Oriented Bounding Box (OBB) persistence in
    /// `SelectShape` (synced with `text.rotation_rad` when `text.is_some()`).
    #[serde(default, skip_serializing_if = "is_zero_f32")]
    pub angle_rad: f32,
    /// Optional non-destructive parametric shape parameters for Live Shapes & Corner Widgets.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub live_shape: Option<LiveShapeParams>,
    /// When `Some`, this vector item is a live editable Text Object.
    /// `fill` stores the text fill RGBA, `stroke`/`stroke_width` store the optional outline, and
    /// `nodes` stores the 4 oriented bounding-box corners for unified `SelectShape` hit-testing.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<VectorTextData>,
    /// When `Some`, this vector item is a Live Illustrator-style Blend Object whose Spine
    /// is stored in `self.nodes` / `self.closed`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub blend: Option<crate::engine::blend_vector::VectorBlendData>,
}

fn is_zero_f32(v: &f32) -> bool {
    v.abs() < 1e-6
}

fn vector_visible() -> bool {
    true
}

fn vector_opacity() -> u8 {
    100
}

impl VectorShapeItem {
    pub fn display_name(&self) -> String {
        if self.name.trim().is_empty() {
            format!(
                "{} {}",
                if self.is_blend() {
                    "Blend"
                } else if self.is_text() {
                    "Text"
                } else {
                    "Path"
                },
                self.id
            )
        } else {
            self.name.clone()
        }
    }

    pub fn is_blend(&self) -> bool {
        self.blend.is_some()
    }

    pub fn is_editable(&self) -> bool {
        self.visible && !self.locked
    }

    /// Open straight line segment from `p0` to `p1`.
    pub fn from_line(
        id: u64,
        p0: [f32; 2],
        p1: [f32; 2],
        stroke: [u8; 4],
        stroke_width: f32,
    ) -> Self {
        Self {
            id,
            name: format!("Line {id}"),
            shape_kind: Some(painter_protocol::ShapeKind::Line),
            visible: true,
            locked: false,
            opacity_pct: 100,
            blend_mode: painter_protocol::BlendMode::Normal,
            closed: false,
            nodes: vec![BezierNode::corner(p0), BezierNode::corner(p1)],
            fill: None,
            stroke: Some(stroke),
            stroke_width,
            fill_rule: VectorFillRule::NonZero,
            fill_gradient: None,
            stroke_dash: Vec::new(),
            stroke_cap: VectorLineCap::Round,
            stroke_join: VectorLineJoin::Round,
            stroke_align: VectorStrokeAlign::Center,
            angle_rad: 0.0,
            live_shape: None,
            text: None,
            blend: None,
        }
    }

    /// Axis-aligned rectangle or rounded rectangle (when `corner_radius > 0.0`).
    #[allow(clippy::too_many_arguments)]
    pub fn from_rect(
        id: u64,
        x0: f32,
        y0: f32,
        x1: f32,
        y1: f32,
        corner_radius: f32,
        fill: Option<[u8; 4]>,
        stroke: Option<[u8; 4]>,
        stroke_width: f32,
    ) -> Self {
        let left = x0.min(x1);
        let right = x0.max(x1);
        let top = y0.min(y1);
        let bottom = y0.max(y1);
        let w = right - left;
        let h = bottom - top;
        let r = corner_radius.max(0.0).min(w * 0.5).min(h * 0.5);

        let nodes = if r <= 1e-4 {
            vec![
                BezierNode::corner([left, top]),
                BezierNode::corner([right, top]),
                BezierNode::corner([right, bottom]),
                BezierNode::corner([left, bottom]),
            ]
        } else {
            let k = r * KAPPA;
            vec![
                // Top-left arc end -> top edge
                BezierNode {
                    pos: [left + r, top],
                    handle_in: [left + r - k, top],
                    handle_out: [left + r, top],
                    smooth: false,
                },
                // Top-right arc start
                BezierNode {
                    pos: [right - r, top],
                    handle_in: [right - r, top],
                    handle_out: [right - r + k, top],
                    smooth: false,
                },
                // Top-right arc end -> right edge
                BezierNode {
                    pos: [right, top + r],
                    handle_in: [right, top + r - k],
                    handle_out: [right, top + r],
                    smooth: false,
                },
                // Bottom-right arc start
                BezierNode {
                    pos: [right, bottom - r],
                    handle_in: [right, bottom - r],
                    handle_out: [right, bottom - r + k],
                    smooth: false,
                },
                // Bottom-right arc end -> bottom edge
                BezierNode {
                    pos: [right - r, bottom],
                    handle_in: [right - r + k, bottom],
                    handle_out: [right - r, bottom],
                    smooth: false,
                },
                // Bottom-left arc start
                BezierNode {
                    pos: [left + r, bottom],
                    handle_in: [left + r, bottom],
                    handle_out: [left + r - k, bottom],
                    smooth: false,
                },
                // Bottom-left arc end -> left edge
                BezierNode {
                    pos: [left, bottom - r],
                    handle_in: [left, bottom - r + k],
                    handle_out: [left, bottom - r],
                    smooth: false,
                },
                // Top-left arc start
                BezierNode {
                    pos: [left, top + r],
                    handle_in: [left, top + r],
                    handle_out: [left, top + r - k],
                    smooth: false,
                },
            ]
        };

        let cx = (left + right) * 0.5;
        let cy = (top + bottom) * 0.5;
        let hx = w * 0.5;
        let hy = h * 0.5;
        let mut item = Self {
            id,
            name: format!("Rectangle {id}"),
            shape_kind: Some(if r <= 1e-4 {
                painter_protocol::ShapeKind::Rectangle
            } else {
                painter_protocol::ShapeKind::RoundedRect
            }),
            visible: true,
            locked: false,
            opacity_pct: 100,
            blend_mode: painter_protocol::BlendMode::Normal,
            closed: true,
            nodes: Vec::new(),
            fill,
            stroke,
            stroke_width,
            fill_rule: VectorFillRule::NonZero,
            fill_gradient: None,
            stroke_dash: Vec::new(),
            stroke_cap: VectorLineCap::Round,
            stroke_join: VectorLineJoin::Round,
            stroke_align: VectorStrokeAlign::Center,
            angle_rad: 0.0,
            live_shape: Some(LiveShapeParams::Rect {
                center: [cx, cy],
                half_size: [hx, hy],
                angle_rad: 0.0,
                radii: [r; 4],
            }),
            text: None,
            blend: None,
        };
        let _ = nodes;
        item.rebuild_nodes_from_live_shape();
        item
    }

    /// 4-node cubic Bézier ellipse inscribed in `[x0, y0]..[x1, y1]` using `KAPPA = 0.55228475`.
    #[allow(clippy::too_many_arguments)]
    pub fn from_ellipse(
        id: u64,
        x0: f32,
        y0: f32,
        x1: f32,
        y1: f32,
        fill: Option<[u8; 4]>,
        stroke: Option<[u8; 4]>,
        stroke_width: f32,
    ) -> Self {
        let left = x0.min(x1);
        let right = x0.max(x1);
        let top = y0.min(y1);
        let bottom = y0.max(y1);
        let cx = (left + right) * 0.5;
        let cy = (top + bottom) * 0.5;
        let rx = (right - left) * 0.5;
        let ry = (bottom - top) * 0.5;
        let kx = rx * KAPPA;
        let ky = ry * KAPPA;

        let nodes = vec![
            // Top
            BezierNode {
                pos: [cx, cy - ry],
                handle_in: [cx - kx, cy - ry],
                handle_out: [cx + kx, cy - ry],
                smooth: true,
            },
            // Right
            BezierNode {
                pos: [cx + rx, cy],
                handle_in: [cx + rx, cy - ky],
                handle_out: [cx + rx, cy + ky],
                smooth: true,
            },
            // Bottom
            BezierNode {
                pos: [cx, cy + ry],
                handle_in: [cx + kx, cy + ry],
                handle_out: [cx - kx, cy + ry],
                smooth: true,
            },
            // Left
            BezierNode {
                pos: [cx - rx, cy],
                handle_in: [cx - rx, cy + ky],
                handle_out: [cx - rx, cy - ky],
                smooth: true,
            },
        ];

        Self {
            id,
            name: format!("Ellipse {id}"),
            shape_kind: Some(painter_protocol::ShapeKind::Ellipse),
            visible: true,
            locked: false,
            opacity_pct: 100,
            blend_mode: painter_protocol::BlendMode::Normal,
            closed: true,
            nodes,
            fill,
            stroke,
            stroke_width,
            fill_rule: VectorFillRule::NonZero,
            fill_gradient: None,
            stroke_dash: Vec::new(),
            stroke_cap: VectorLineCap::Round,
            stroke_join: VectorLineJoin::Round,
            stroke_align: VectorStrokeAlign::Center,
            angle_rad: 0.0,
            live_shape: Some(LiveShapeParams::Ellipse {
                center: [cx, cy],
                rx,
                ry,
                angle_rad: 0.0,
            }),
            text: None,
            blend: None,
        }
    }

    /// Regular polygon with `sides` vertices (clamped to `>= 3`).
    #[allow(clippy::too_many_arguments)]
    pub fn from_polygon(
        id: u64,
        cx: f32,
        cy: f32,
        rx: f32,
        ry: f32,
        sides: u32,
        fill: Option<[u8; 4]>,
        stroke: Option<[u8; 4]>,
        stroke_width: f32,
    ) -> Self {
        let n = sides.max(3);
        let mut nodes = Vec::with_capacity(n as usize);
        for i in 0..n {
            let angle = -FRAC_PI_2 + (i as f32) * (TAU / n as f32);
            nodes.push(BezierNode::corner([
                cx + rx * angle.cos(),
                cy + ry * angle.sin(),
            ]));
        }
        Self {
            id,
            name: format!("Polygon {id}"),
            shape_kind: Some(painter_protocol::ShapeKind::Polygon),
            visible: true,
            locked: false,
            opacity_pct: 100,
            blend_mode: painter_protocol::BlendMode::Normal,
            closed: true,
            nodes,
            fill,
            stroke,
            stroke_width,
            fill_rule: VectorFillRule::NonZero,
            fill_gradient: None,
            stroke_dash: Vec::new(),
            stroke_cap: VectorLineCap::Round,
            stroke_join: VectorLineJoin::Round,
            stroke_align: VectorStrokeAlign::Center,
            angle_rad: 0.0,
            live_shape: Some(LiveShapeParams::Polygon {
                center: [cx, cy],
                rx,
                ry,
                angle_rad: 0.0,
                sides: n,
                corner_radius: 0.0,
            }),
            text: None,
            blend: None,
        }
    }

    /// Star polygon with `points` outer tips (clamped to `>= 3`) and `inner_ratio` in `0.05..=0.99`.
    #[allow(clippy::too_many_arguments)]
    pub fn from_star(
        id: u64,
        cx: f32,
        cy: f32,
        outer_rx: f32,
        outer_ry: f32,
        inner_ratio: f32,
        points: u32,
        fill: Option<[u8; 4]>,
        stroke: Option<[u8; 4]>,
        stroke_width: f32,
    ) -> Self {
        let n = points.max(3);
        let ratio = inner_ratio.clamp(0.05, 0.99);
        let inner_rx = outer_rx * ratio;
        let inner_ry = outer_ry * ratio;
        let total = n * 2;
        let mut nodes = Vec::with_capacity(total as usize);
        for i in 0..total {
            let angle = -FRAC_PI_2 + (i as f32) * (PI / n as f32);
            let (rx, ry) = if i % 2 == 0 {
                (outer_rx, outer_ry)
            } else {
                (inner_rx, inner_ry)
            };
            nodes.push(BezierNode::corner([
                cx + rx * angle.cos(),
                cy + ry * angle.sin(),
            ]));
        }
        Self {
            id,
            name: format!("Star {id}"),
            shape_kind: Some(painter_protocol::ShapeKind::Star),
            visible: true,
            locked: false,
            opacity_pct: 100,
            blend_mode: painter_protocol::BlendMode::Normal,
            closed: true,
            nodes,
            fill,
            stroke,
            stroke_width,
            fill_rule: VectorFillRule::NonZero,
            fill_gradient: None,
            stroke_dash: Vec::new(),
            stroke_cap: VectorLineCap::Round,
            stroke_join: VectorLineJoin::Round,
            stroke_align: VectorStrokeAlign::Center,
            angle_rad: 0.0,
            live_shape: Some(LiveShapeParams::Star {
                center: [cx, cy],
                rx: outer_rx,
                ry: outer_ry,
                angle_rad: 0.0,
                points: n,
                inner_ratio: ratio,
                corner_radius: 0.0,
            }),
            text: None,
            blend: None,
        }
    }

    /// Live editable Text Object item backed by [`VectorTextData`].
    pub fn from_text(
        id: u64,
        text: VectorTextData,
        fill: [u8; 4],
        stroke: Option<[u8; 4]>,
        stroke_width: f32,
    ) -> Self {
        let mut item = Self {
            id,
            name: format!("Text {id}"),
            shape_kind: None,
            visible: true,
            locked: false,
            opacity_pct: 100,
            blend_mode: painter_protocol::BlendMode::Normal,
            closed: true,
            nodes: Vec::with_capacity(4),
            fill: Some(fill),
            stroke,
            stroke_width,
            fill_rule: VectorFillRule::NonZero,
            fill_gradient: None,
            stroke_dash: Vec::new(),
            stroke_cap: VectorLineCap::Round,
            stroke_join: VectorLineJoin::Round,
            stroke_align: VectorStrokeAlign::Center,
            angle_rad: text.rotation_rad,
            live_shape: None,
            text: Some(text),
            blend: None,
        };
        item.sync_text_nodes();
        item
    }

    /// Rebuild `self.nodes` from `self.live_shape` using exact `KAPPA` cubic Bézier arcs.
    /// Returns `true` if `self.live_shape` was `Some` and nodes were regenerated.
    pub fn rebuild_nodes_from_live_shape(&mut self) -> bool {
        let Some(live) = self.live_shape.clone() else {
            return false;
        };
        let transform_local = |p: [f32; 2], center: [f32; 2], sin_a: f32, cos_a: f32| -> [f32; 2] {
            [
                center[0] + p[0] * cos_a - p[1] * sin_a,
                center[1] + p[0] * sin_a + p[1] * cos_a,
            ]
        };
        let transform_nodes =
            |mut nodes: Vec<BezierNode>, center: [f32; 2], angle_rad: f32| -> Vec<BezierNode> {
                let (sin_a, cos_a) = angle_rad.sin_cos();
                for n in &mut nodes {
                    n.pos = transform_local(n.pos, center, sin_a, cos_a);
                    n.handle_in = transform_local(n.handle_in, center, sin_a, cos_a);
                    n.handle_out = transform_local(n.handle_out, center, sin_a, cos_a);
                }
                nodes
            };

        let build_filleted_ring = |verts: &[[f32; 2]], radius: f32| -> Vec<BezierNode> {
            let n = verts.len();
            if n < 3 {
                return verts.iter().copied().map(BezierNode::corner).collect();
            }
            if radius <= 1e-4 {
                return verts.iter().copied().map(BezierNode::corner).collect();
            }
            let mut out = Vec::with_capacity(n * 2);
            for i in 0..n {
                let v = verts[i];
                let prev = verts[(i + n - 1) % n];
                let next = verts[(i + 1) % n];
                let vp = [prev[0] - v[0], prev[1] - v[1]];
                let vn = [next[0] - v[0], next[1] - v[1]];
                let lp = vp[0].hypot(vp[1]);
                let ln = vn[0].hypot(vn[1]);
                let d_max = (lp * 0.5).min(ln * 0.5);
                if d_max <= 1e-4 {
                    out.push(BezierNode::corner(v));
                    continue;
                }
                let d = radius.clamp(0.0, d_max);
                let up = [vp[0] / lp, vp[1] / lp];
                let un = [vn[0] / ln, vn[1] / ln];
                let p_in = [v[0] + up[0] * d, v[1] + up[1] * d];
                let p_out = [v[0] + un[0] * d, v[1] + un[1] * d];
                let k = d * KAPPA;
                out.push(BezierNode {
                    pos: p_in,
                    handle_in: p_in,
                    handle_out: [p_in[0] - up[0] * k, p_in[1] - up[1] * k],
                    smooth: false,
                });
                out.push(BezierNode {
                    pos: p_out,
                    handle_in: [p_out[0] - un[0] * k, p_out[1] - un[1] * k],
                    handle_out: p_out,
                    smooth: false,
                });
            }
            out
        };

        match live {
            LiveShapeParams::Rect {
                center,
                half_size,
                angle_rad,
                radii,
            } => {
                let hx = half_size[0].abs();
                let hy = half_size[1].abs();
                let max_r = hx.min(hy).max(0.0);
                let corners = [[-hx, -hy], [hx, -hy], [hx, hy], [-hx, hy]];
                let mut local_nodes = Vec::with_capacity(8);
                let mut any_rounded = false;
                for i in 0..4 {
                    let r = radii[i].clamp(0.0, max_r);
                    let v = corners[i];
                    if r <= 1e-4 {
                        local_nodes.push(BezierNode::corner(v));
                    } else {
                        any_rounded = true;
                        let prev = corners[(i + 3) % 4];
                        let next = corners[(i + 1) % 4];
                        let vp = [prev[0] - v[0], prev[1] - v[1]];
                        let vn = [next[0] - v[0], next[1] - v[1]];
                        let lp = vp[0].hypot(vp[1]).max(1e-4);
                        let ln = vn[0].hypot(vn[1]).max(1e-4);
                        let up = [vp[0] / lp, vp[1] / lp];
                        let un = [vn[0] / ln, vn[1] / ln];
                        let p_in = [v[0] + up[0] * r, v[1] + up[1] * r];
                        let p_out = [v[0] + un[0] * r, v[1] + un[1] * r];
                        let k = r * KAPPA;
                        local_nodes.push(BezierNode {
                            pos: p_in,
                            handle_in: p_in,
                            handle_out: [p_in[0] - up[0] * k, p_in[1] - up[1] * k],
                            smooth: false,
                        });
                        local_nodes.push(BezierNode {
                            pos: p_out,
                            handle_in: [p_out[0] - un[0] * k, p_out[1] - un[1] * k],
                            handle_out: p_out,
                            smooth: false,
                        });
                    }
                }
                self.closed = true;
                self.angle_rad = angle_rad;
                self.shape_kind = Some(if any_rounded {
                    painter_protocol::ShapeKind::RoundedRect
                } else {
                    painter_protocol::ShapeKind::Rectangle
                });
                self.nodes = transform_nodes(local_nodes, center, angle_rad);
            }
            LiveShapeParams::Polygon {
                center,
                rx,
                ry,
                angle_rad,
                sides,
                corner_radius,
            } => {
                let n = sides.max(3);
                let mut verts = Vec::with_capacity(n as usize);
                for i in 0..n {
                    let a = -FRAC_PI_2 + (i as f32) * (TAU / n as f32);
                    verts.push([rx * a.cos(), ry * a.sin()]);
                }
                let local_nodes = build_filleted_ring(&verts, corner_radius);
                self.closed = true;
                self.angle_rad = angle_rad;
                self.shape_kind = Some(painter_protocol::ShapeKind::Polygon);
                self.nodes = transform_nodes(local_nodes, center, angle_rad);
            }
            LiveShapeParams::Star {
                center,
                rx,
                ry,
                angle_rad,
                points,
                inner_ratio,
                corner_radius,
            } => {
                let n = points.max(3);
                let ratio = inner_ratio.clamp(0.05, 0.99);
                let total = n * 2;
                let mut verts = Vec::with_capacity(total as usize);
                for i in 0..total {
                    let a = -FRAC_PI_2 + (i as f32) * (PI / n as f32);
                    let (vx, vy) = if i % 2 == 0 {
                        (rx, ry)
                    } else {
                        (rx * ratio, ry * ratio)
                    };
                    verts.push([vx * a.cos(), vy * a.sin()]);
                }
                let local_nodes = build_filleted_ring(&verts, corner_radius);
                self.closed = true;
                self.angle_rad = angle_rad;
                self.shape_kind = Some(painter_protocol::ShapeKind::Star);
                self.nodes = transform_nodes(local_nodes, center, angle_rad);
            }
            LiveShapeParams::Ellipse {
                center,
                rx,
                ry,
                angle_rad,
            } => {
                let kx = rx * KAPPA;
                let ky = ry * KAPPA;
                let local_nodes = vec![
                    BezierNode {
                        pos: [0.0, -ry],
                        handle_in: [-kx, -ry],
                        handle_out: [kx, -ry],
                        smooth: true,
                    },
                    BezierNode {
                        pos: [rx, 0.0],
                        handle_in: [rx, -ky],
                        handle_out: [rx, ky],
                        smooth: true,
                    },
                    BezierNode {
                        pos: [0.0, ry],
                        handle_in: [kx, ry],
                        handle_out: [-kx, ry],
                        smooth: true,
                    },
                    BezierNode {
                        pos: [-rx, 0.0],
                        handle_in: [-rx, ky],
                        handle_out: [-rx, -ky],
                        smooth: true,
                    },
                ];
                self.closed = true;
                self.angle_rad = angle_rad;
                self.shape_kind = Some(painter_protocol::ShapeKind::Ellipse);
                self.nodes = transform_nodes(local_nodes, center, angle_rad);
            }
        }
        true
    }

    /// Return Live Corner Widgets in document space for editable parametric corners (only used in
    /// `DirectSelection`). Returns an empty list for freeform Bézier paths, Text, or Ellipses.
    pub fn live_corner_widgets(&self) -> Vec<LiveCornerWidget> {
        let Some(live) = &self.live_shape else {
            return Vec::new();
        };
        let rot_vec = |v: [f32; 2], sin_a: f32, cos_a: f32| -> [f32; 2] {
            [v[0] * cos_a - v[1] * sin_a, v[0] * sin_a + v[1] * cos_a]
        };
        match *live {
            LiveShapeParams::Rect {
                center,
                half_size,
                angle_rad,
                radii,
            } => {
                let hx = half_size[0].abs();
                let hy = half_size[1].abs();
                let max_r = hx.min(hy).max(0.0);
                if max_r <= 1.0 {
                    return Vec::new();
                }
                let (sin_a, cos_a) = angle_rad.sin_cos();
                let inv_sqrt2 = std::f32::consts::FRAC_1_SQRT_2;
                let specs = [
                    ([-hx, -hy], [inv_sqrt2, inv_sqrt2]),
                    ([hx, -hy], [-inv_sqrt2, inv_sqrt2]),
                    ([hx, hy], [-inv_sqrt2, -inv_sqrt2]),
                    ([-hx, hy], [inv_sqrt2, -inv_sqrt2]),
                ];
                specs
                    .into_iter()
                    .enumerate()
                    .map(|(idx, (lv, ld))| {
                        let rv = rot_vec(lv, sin_a, cos_a);
                        LiveCornerWidget {
                            corner_idx: idx,
                            vertex_doc: [center[0] + rv[0], center[1] + rv[1]],
                            inward_dir: rot_vec(ld, sin_a, cos_a),
                            current_radius: radii[idx].clamp(0.0, max_r),
                            max_radius: max_r,
                        }
                    })
                    .collect()
            }
            LiveShapeParams::Polygon {
                center,
                rx,
                ry,
                angle_rad,
                sides,
                corner_radius,
            } => {
                let n = sides.max(3);
                let (sin_a, cos_a) = angle_rad.sin_cos();
                let verts: Vec<[f32; 2]> = (0..n)
                    .map(|i| {
                        let a = -FRAC_PI_2 + (i as f32) * (TAU / n as f32);
                        [rx * a.cos(), ry * a.sin()]
                    })
                    .collect();
                let mut out = Vec::with_capacity(n as usize);
                for i in 0..n as usize {
                    let v = verts[i];
                    let prev = verts[(i + n as usize - 1) % n as usize];
                    let next = verts[(i + 1) % n as usize];
                    let lp = (prev[0] - v[0]).hypot(prev[1] - v[1]);
                    let ln = (next[0] - v[0]).hypot(next[1] - v[1]);
                    let max_r = (lp * 0.5).min(ln * 0.5);
                    if max_r <= 1.0 {
                        continue;
                    }
                    let rv = rot_vec(v, sin_a, cos_a);
                    let to_c = [-rv[0], -rv[1]];
                    let clen = to_c[0].hypot(to_c[1]).max(1e-4);
                    out.push(LiveCornerWidget {
                        corner_idx: i,
                        vertex_doc: [center[0] + rv[0], center[1] + rv[1]],
                        inward_dir: [to_c[0] / clen, to_c[1] / clen],
                        current_radius: corner_radius.clamp(0.0, max_r),
                        max_radius: max_r,
                    });
                }
                out
            }
            LiveShapeParams::Star {
                center,
                rx,
                ry,
                angle_rad,
                points,
                inner_ratio,
                corner_radius,
            } => {
                let n = points.max(3);
                let ratio = inner_ratio.clamp(0.05, 0.99);
                let total = (n * 2) as usize;
                let (sin_a, cos_a) = angle_rad.sin_cos();
                let verts: Vec<[f32; 2]> = (0..total)
                    .map(|i| {
                        let a = -FRAC_PI_2 + (i as f32) * (PI / n as f32);
                        let (vx, vy) = if i % 2 == 0 {
                            (rx, ry)
                        } else {
                            (rx * ratio, ry * ratio)
                        };
                        [vx * a.cos(), vy * a.sin()]
                    })
                    .collect();
                let mut out = Vec::with_capacity(n as usize);
                for k in 0..n as usize {
                    let i = k * 2;
                    let v = verts[i];
                    let prev = verts[(i + total - 1) % total];
                    let next = verts[(i + 1) % total];
                    let lp = (prev[0] - v[0]).hypot(prev[1] - v[1]);
                    let ln = (next[0] - v[0]).hypot(next[1] - v[1]);
                    let max_r = (lp * 0.5).min(ln * 0.5);
                    if max_r <= 1.0 {
                        continue;
                    }
                    let rv = rot_vec(v, sin_a, cos_a);
                    let to_c = [-rv[0], -rv[1]];
                    let clen = to_c[0].hypot(to_c[1]).max(1e-4);
                    out.push(LiveCornerWidget {
                        corner_idx: k,
                        vertex_doc: [center[0] + rv[0], center[1] + rv[1]],
                        inward_dir: [to_c[0] / clen, to_c[1] / clen],
                        current_radius: corner_radius.clamp(0.0, max_r),
                        max_radius: max_r,
                    });
                }
                out
            }
            LiveShapeParams::Ellipse { .. } => Vec::new(),
        }
    }

    /// Update the parametric corner radius (all corners when `single_corner` is `None`, or a
    /// single corner on a `Rect` when `Some(idx)`), then rebuild `self.nodes`.
    pub fn set_live_corner_radius(&mut self, single_corner: Option<usize>, radius: f32) -> bool {
        let Some(live) = &mut self.live_shape else {
            return false;
        };
        let r = radius.max(0.0);
        match live {
            LiveShapeParams::Rect {
                half_size, radii, ..
            } => {
                let max_r = half_size[0].abs().min(half_size[1].abs()).max(0.0);
                let clamped = r.clamp(0.0, max_r);
                if let Some(idx) = single_corner {
                    if idx < 4 {
                        radii[idx] = clamped;
                    }
                } else {
                    *radii = [clamped; 4];
                }
            }
            LiveShapeParams::Polygon { corner_radius, .. }
            | LiveShapeParams::Star { corner_radius, .. } => {
                *corner_radius = r;
            }
            LiveShapeParams::Ellipse { .. } => return false,
        }
        self.rebuild_nodes_from_live_shape()
    }

    /// True when this vector item is a live editable Text Object rather than a Bézier path.
    pub const fn is_text(&self) -> bool {
        self.text.is_some()
    }

    /// Effective orientation angle in radians (`text.rotation_rad` for Text objects, `angle_rad`
    /// otherwise).
    pub fn effective_angle_rad(&self) -> f32 {
        self.text
            .as_ref()
            .map_or(self.angle_rad, |t| t.rotation_rad)
    }

    /// Synchronize the 4 oriented bounding-box corner nodes from `self.text` so all `SelectShape`
    /// bounds, hit-testing, marquee selection, and transform handles stay aligned.
    pub fn sync_text_nodes(&mut self) {
        if let Some(t) = &self.text {
            let corners = t.oriented_corners();
            self.angle_rad = t.rotation_rad;
            self.closed = true;
            self.nodes = corners.into_iter().map(BezierNode::corner).collect();
        }
    }

    /// Oriented bounding box `([TL, TR, BR, BL], angle_rad)` in document coordinates.
    /// Preserves the shape's rotated orientation after `SelectShape` rotation instead of snapping
    /// back to an axis-aligned box.
    pub fn oriented_bounds(&self) -> Option<([[f32; 2]; 4], f32)> {
        if let Some(t) = &self.text {
            return Some((t.oriented_corners(), t.rotation_rad));
        }
        let angle = self.angle_rad;
        if angle.abs() <= 1e-6 {
            let [x0, y0, x1, y1] = self.bounds()?;
            return Some(([[x0, y0], [x1, y0], [x1, y1], [x0, y1]], 0.0));
        }
        let pts = flatten_bezier_path(self, 24);
        if pts.is_empty() {
            return None;
        }
        let (sin_neg, cos_neg) = (-angle).sin_cos();
        let mut min_lx = f32::INFINITY;
        let mut min_ly = f32::INFINITY;
        let mut max_lx = f32::NEG_INFINITY;
        let mut max_ly = f32::NEG_INFINITY;
        for &[px, py] in &pts {
            let lx = px * cos_neg - py * sin_neg;
            let ly = px * sin_neg + py * cos_neg;
            min_lx = min_lx.min(lx);
            min_ly = min_ly.min(ly);
            max_lx = max_lx.max(lx);
            max_ly = max_ly.max(ly);
        }
        let pad = if self.stroke.is_some() && self.stroke_width > 0.0 {
            if self.closed && self.stroke_align == VectorStrokeAlign::Outside {
                self.stroke_width
            } else {
                self.stroke_width * 0.5
            }
        } else {
            0.0
        };
        min_lx -= pad;
        min_ly -= pad;
        max_lx += pad;
        max_ly += pad;
        let (sin_pos, cos_pos) = angle.sin_cos();
        let to_doc = |lx: f32, ly: f32| -> [f32; 2] {
            [lx * cos_pos - ly * sin_pos, lx * sin_pos + ly * cos_pos]
        };
        Some((
            [
                to_doc(min_lx, min_ly),
                to_doc(max_lx, min_ly),
                to_doc(max_lx, max_ly),
                to_doc(min_lx, max_ly),
            ],
            angle,
        ))
    }

    /// Tight AABB `[min_x, min_y, max_x, max_y]` in document coordinates, computed from the
    /// flattened polyline and padded by half the `stroke_width` when a visible stroke is set.
    pub fn bounds(&self) -> Option<[f32; 4]> {
        if self.blend.is_some() {
            let steps = crate::engine::blend_vector::evaluate_vector_blend(self);
            let mut acc: Option<[f32; 4]> = None;
            for step in &steps {
                if let Some(b) = step.bounds() {
                    acc = Some(match acc {
                        None => b,
                        Some(a) => [
                            a[0].min(b[0]),
                            a[1].min(b[1]),
                            a[2].max(b[2]),
                            a[3].max(b[3]),
                        ],
                    });
                }
            }
            for nd in &self.nodes {
                let p = nd.pos;
                acc = Some(match acc {
                    None => [p[0], p[1], p[0], p[1]],
                    Some(a) => [
                        a[0].min(p[0]),
                        a[1].min(p[1]),
                        a[2].max(p[0]),
                        a[3].max(p[1]),
                    ],
                });
            }
            return acc;
        }
        let pts = flatten_bezier_path(self, 24);
        if pts.is_empty() {
            return None;
        }
        let mut min_x = f32::INFINITY;
        let mut min_y = f32::INFINITY;
        let mut max_x = f32::NEG_INFINITY;
        let mut max_y = f32::NEG_INFINITY;
        for &[px, py] in &pts {
            min_x = min_x.min(px);
            min_y = min_y.min(py);
            max_x = max_x.max(px);
            max_y = max_y.max(py);
        }
        if !min_x.is_finite() || !min_y.is_finite() || !max_x.is_finite() || !max_y.is_finite() {
            return None;
        }
        let pad = if self.stroke.is_some() && self.stroke_width > 0.0 {
            if self.closed && self.stroke_align == VectorStrokeAlign::Outside {
                self.stroke_width
            } else {
                self.stroke_width * 0.5
            }
        } else {
            0.0
        };
        Some([min_x - pad, min_y - pad, max_x + pad, max_y + pad])
    }
}

/// Flatten a cubic Bézier [`VectorShapeItem`] into a polyline in document coordinates.
pub fn flatten_bezier_path(item: &VectorShapeItem, steps_per_segment: usize) -> Vec<[f32; 2]> {
    let n = item.nodes.len();
    if n == 0 {
        return Vec::new();
    }
    if n == 1 {
        return vec![item.nodes[0].pos];
    }

    let steps = steps_per_segment.max(1);
    let seg_count = if item.closed { n } else { n - 1 };
    let mut pts = Vec::with_capacity(seg_count * steps + 1);
    pts.push(item.nodes[0].pos);

    for i in 0..seg_count {
        let a = &item.nodes[i];
        let b = &item.nodes[(i + 1) % n];
        let p0 = a.pos;
        let p1 = a.handle_out;
        let p2 = b.handle_in;
        let p3 = b.pos;

        if p1 == p0 && p2 == p3 {
            pts.push(p3);
        } else {
            for s in 1..=steps {
                let t = s as f32 / steps as f32;
                let u = 1.0 - t;
                let u2 = u * u;
                let t2 = t * t;
                let b0 = u2 * u;
                let b1 = 3.0 * u2 * t;
                let b2 = 3.0 * u * t2;
                let b3 = t2 * t;
                pts.push([
                    b0 * p0[0] + b1 * p1[0] + b2 * p2[0] + b3 * p3[0],
                    b0 * p0[1] + b1 * p1[1] + b2 * p2[1] + b3 * p3[1],
                ]);
            }
        }
    }

    pts
}

/// Split segment `seg_idx` at `t = 0.5` using exact de Casteljau subdivision, inserting a new
/// node at `seg_idx + 1` while preserving the exact cubic Bézier curve geometry.
/// Subdivide cubic Bézier segment `seg_idx` at parameter `t ∈ (0.01, 0.99)` using exact
/// de Casteljau subdivision, preserving the curve shape identically.
pub fn split_segment_at_t(item: &mut VectorShapeItem, seg_idx: usize, t: f32) -> bool {
    let n = item.nodes.len();
    let seg_count = if item.closed { n } else { n.saturating_sub(1) };
    if n < 2 || seg_idx >= seg_count {
        return false;
    }

    let t = t.clamp(0.01, 0.99);
    let next_idx = (seg_idx + 1) % n;
    let p0 = item.nodes[seg_idx].pos;
    let p1 = item.nodes[seg_idx].handle_out;
    let p2 = item.nodes[next_idx].handle_in;
    let p3 = item.nodes[next_idx].pos;

    let lerp = |a: [f32; 2], b: [f32; 2]| -> [f32; 2] {
        [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]
    };
    let is_line = p1 == p0 && p2 == p3;

    let q0 = lerp(p0, p1);
    let q1 = lerp(p1, p2);
    let q2 = lerp(p2, p3);
    let r0 = lerp(q0, q1);
    let r1 = lerp(q1, q2);
    let s = lerp(r0, r1);

    item.nodes[seg_idx].handle_out = if is_line { p0 } else { q0 };
    item.nodes[next_idx].handle_in = if is_line { p3 } else { q2 };

    let new_node = BezierNode {
        pos: s,
        handle_in: if is_line { s } else { r0 },
        handle_out: if is_line { s } else { r1 },
        smooth: !is_line,
    };
    item.nodes.insert(seg_idx + 1, new_node);
    item.live_shape = None;
    true
}

/// Evaluate cubic Bézier segment `seg_idx` at parameter `t ∈ [0, 1]`.
pub fn eval_cubic_segment(
    p0: [f32; 2],
    p1: [f32; 2],
    p2: [f32; 2],
    p3: [f32; 2],
    t: f32,
) -> [f32; 2] {
    let it = 1.0 - t;
    let it2 = it * it;
    let t2 = t * t;
    let b0 = it2 * it;
    let b1 = 3.0 * it2 * t;
    let b2 = 3.0 * it * t2;
    let b3 = t2 * t;
    [
        b0 * p0[0] + b1 * p1[0] + b2 * p2[0] + b3 * p3[0],
        b0 * p0[1] + b1 * p1[1] + b2 * p2[1] + b3 * p3[1],
    ]
}

/// Find the closest parameter `t ∈ [0.02, 0.98]` on cubic segment `seg_idx` to document point `pt`.
pub fn closest_t_on_segment(item: &VectorShapeItem, seg_idx: usize, pt: [f32; 2]) -> f32 {
    let n = item.nodes.len();
    let seg_count = if item.closed { n } else { n.saturating_sub(1) };
    if n < 2 || seg_idx >= seg_count {
        return 0.5;
    }
    let next_idx = (seg_idx + 1) % n;
    let p0 = item.nodes[seg_idx].pos;
    let p1 = item.nodes[seg_idx].handle_out;
    let p2 = item.nodes[next_idx].handle_in;
    let p3 = item.nodes[next_idx].pos;

    let mut best_t = 0.5f32;
    let mut best_d2 = f32::INFINITY;
    const SAMPLES: usize = 32;
    for i in 1..SAMPLES {
        let t = i as f32 / SAMPLES as f32;
        let q = eval_cubic_segment(p0, p1, p2, p3, t);
        let d2 = (q[0] - pt[0]).powi(2) + (q[1] - pt[1]).powi(2);
        if d2 < best_d2 {
            best_d2 = d2;
            best_t = t;
        }
    }
    // Two-pass local refinement around best_t
    let mut step = 0.5 / SAMPLES as f32;
    for _ in 0..6 {
        for cand in [best_t - step, best_t + step] {
            let t = cand.clamp(0.02, 0.98);
            let q = eval_cubic_segment(p0, p1, p2, p3, t);
            let d2 = (q[0] - pt[0]).powi(2) + (q[1] - pt[1]).powi(2);
            if d2 < best_d2 {
                best_d2 = d2;
                best_t = t;
            }
        }
        step *= 0.5;
    }
    best_t.clamp(0.02, 0.98)
}

pub fn split_segment_at_midpoint(item: &mut VectorShapeItem, seg_idx: usize) {
    let _ = split_segment_at_t(item, seg_idx, 0.5);
}

/// Distance from point `(px, py)` to line segment `a..b`.
#[inline]
fn point_to_segment_dist(px: f32, py: f32, a: [f32; 2], b: [f32; 2]) -> f32 {
    let vx = b[0] - a[0];
    let vy = b[1] - a[1];
    let len_sq = vx * vx + vy * vy;
    if len_sq <= 1e-10 {
        return (px - a[0]).hypot(py - a[1]);
    }
    let t = (((px - a[0]) * vx + (py - a[1]) * vy) / len_sq).clamp(0.0, 1.0);
    let cx = a[0] + vx * t;
    let cy = a[1] + vy * t;
    (px - cx).hypot(py - cy)
}

/// Core vector rasterizer returning `(rect, changed)` without allocating undo patches.
#[allow(clippy::too_many_arguments)]
fn rasterize_vector_item_into(
    item: &VectorShapeItem,
    dst_rgba: &mut [u8],
    w: u32,
    h: u32,
    selection: Option<&SelectionMask>,
    alpha_locked: bool,
) -> Option<(PixelRect, bool)> {
    if w == 0 || h == 0 {
        return None;
    }
    let expected = (w as usize).checked_mul(h as usize)?.checked_mul(4)?;
    if dst_rgba.len() != expected {
        return None;
    }

    let do_fill = (item.closed || item.nodes.len() >= 3)
        && (item.fill.is_some_and(|c| c[3] > 0)
            || item
                .fill_gradient
                .is_some_and(|g| g.start_color[3] > 0 || g.end_color[3] > 0));
    let do_stroke = item.stroke.is_some_and(|c| c[3] > 0) && item.stroke_width > 0.0;
    if !do_fill && !do_stroke {
        return None;
    }

    let pts = flatten_bezier_path(item, 24);
    if pts.len() < 2 {
        return None;
    }

    let mut min_x = f32::INFINITY;
    let mut min_y = f32::INFINITY;
    let mut max_x = f32::NEG_INFINITY;
    let mut max_y = f32::NEG_INFINITY;
    for &[px, py] in &pts {
        min_x = min_x.min(px);
        min_y = min_y.min(py);
        max_x = max_x.max(px);
        max_y = max_y.max(py);
    }
    if !min_x.is_finite() || !min_y.is_finite() {
        return None;
    }

    let stroke_extent = if item.closed && item.stroke_align == VectorStrokeAlign::Outside {
        item.stroke_width.max(0.0)
    } else {
        item.stroke_width.max(0.0) * 0.5
    };
    let pad = (stroke_extent + 2.0).ceil();
    let mut rect = PixelRect::from_clamped(
        (min_x - pad).floor() as i32,
        (min_y - pad).floor() as i32,
        (max_x + pad).ceil() as i32,
        (max_y + pad).ceil() as i32,
        w,
        h,
    )?;

    let sel_active = selection.filter(|s| !s.is_empty());
    if let Some(sel) = sel_active
        && let Some(sb) = sel.bounds()
    {
        let ix0 = rect.x0.max(sb.x0);
        let iy0 = rect.y0.max(sb.y0);
        let ix1 = rect.x1.min(sb.x1);
        let iy1 = rect.y1.min(sb.y1);
        if ix1 <= ix0 || iy1 <= iy0 {
            return None;
        }
        rect = PixelRect {
            x0: ix0,
            y0: iy0,
            x1: ix1,
            y1: iy1,
        };
    }

    let rw = rect.width() as usize;
    let rh = rect.height() as usize;
    let area = rw * rh;

    // 1. 4×4 sub-pixel anti-aliased scanline fill (NonZero or EvenOdd)
    let need_fill_cov = pts.len() >= 3
        && (do_fill
            || (do_stroke && item.closed && item.stroke_align != VectorStrokeAlign::Center));
    let fill_cov: Option<Vec<f32>> = if need_fill_cov {
        let mut cov = vec![0.0f32; area];
        let mut crossings: Vec<(f32, i32)> = Vec::with_capacity(64);
        let x0_f = rect.x0 as f32;
        let x1_f = rect.x1 as f32;

        for ly in 0..rh {
            let y_base = (rect.y0 as usize + ly) as f32;
            let row_off = ly * rw;
            for sy_idx in 0..4 {
                let sy = y_base + (sy_idx as f32 + 0.5) * 0.25;
                crossings.clear();
                for seg in pts.windows(2) {
                    let p0 = seg[0];
                    let p1 = seg[1];
                    let (y0, y1) = (p0[1], p1[1]);
                    if (y0 <= sy && y1 > sy) || (y1 <= sy && y0 > sy) {
                        let t = (sy - y0) / (y1 - y0);
                        let ix = p0[0] + t * (p1[0] - p0[0]);
                        let dir = if y1 > y0 { 1 } else { -1 };
                        crossings.push((ix, dir));
                    }
                }
                if !item.closed && pts.len() >= 3 {
                    let p0 = pts[pts.len() - 1];
                    let p1 = pts[0];
                    let (y0, y1) = (p0[1], p1[1]);
                    if (y0 <= sy && y1 > sy) || (y1 <= sy && y0 > sy) {
                        let t = (sy - y0) / (y1 - y0);
                        let ix = p0[0] + t * (p1[0] - p0[0]);
                        let dir = if y1 > y0 { 1 } else { -1 };
                        crossings.push((ix, dir));
                    }
                }
                if crossings.is_empty() {
                    continue;
                }
                crossings.sort_by(|a, b| a.0.total_cmp(&b.0));

                let mut winding = 0i32;
                let mut parity = 0usize;
                let mut span_start = 0.0f32;
                let mut was_inside = false;
                for &(ix, dir) in &crossings {
                    winding += dir;
                    parity += 1;
                    let is_inside = match item.fill_rule {
                        VectorFillRule::NonZero => winding != 0,
                        VectorFillRule::EvenOdd => (parity & 1) != 0,
                    };
                    if !was_inside && is_inside {
                        span_start = ix;
                    } else if was_inside && !is_inside {
                        let sx0 = span_start.max(x0_f);
                        let sx1 = ix.min(x1_f);
                        if sx1 > sx0 {
                            let px_start = (sx0.floor() as u32).max(rect.x0);
                            let px_end = (sx1.ceil() as u32).min(rect.x1);
                            for px in px_start..px_end {
                                let pxf = px as f32;
                                let mut hits = 0u32;
                                for sx_idx in 0..4 {
                                    let sample_x = pxf + (sx_idx as f32 + 0.5) * 0.25;
                                    if sample_x >= sx0 && sample_x < sx1 {
                                        hits += 1;
                                    }
                                }
                                if hits > 0 {
                                    cov[row_off + (px - rect.x0) as usize] += hits as f32 / 16.0;
                                }
                            }
                        }
                    }
                    was_inside = is_inside;
                }
            }
        }
        Some(cov)
    } else {
        None
    };

    // 2. Anti-aliased SDF stroke along polyline segments (supporting dash, cap & align)
    let stroke_cov: Option<Vec<f32>> = if do_stroke {
        let mut cov = vec![0.0f32; area];
        let half_w = if item.closed && item.stroke_align != VectorStrokeAlign::Center {
            item.stroke_width
        } else {
            item.stroke_width * 0.5
        };
        let seg_pad = half_w + 1.5;

        let segments: Vec<([f32; 2], [f32; 2])> =
            if item.stroke_dash.is_empty() || item.stroke_dash.iter().all(|&d| d <= 0.0) {
                pts.windows(2).map(|seg| (seg[0], seg[1])).collect()
            } else {
                dash_polyline_segments(&pts, &item.stroke_dash)
            };

        for (a, b) in segments {
            let sx0 = (a[0].min(b[0]) - seg_pad).floor().max(rect.x0 as f32) as u32;
            let sy0 = (a[1].min(b[1]) - seg_pad).floor().max(rect.y0 as f32) as u32;
            let sx1 = (a[0].max(b[0]) + seg_pad).ceil().min(rect.x1 as f32) as u32;
            let sy1 = (a[1].max(b[1]) + seg_pad).ceil().min(rect.y1 as f32) as u32;
            if sx1 <= sx0 || sy1 <= sy0 {
                continue;
            }
            for y in sy0..sy1 {
                let py = y as f32 + 0.5;
                let row_off = (y - rect.y0) as usize * rw;
                for x in sx0..sx1 {
                    let px = x as f32 + 0.5;
                    let d = match item.stroke_cap {
                        VectorLineCap::Round => point_to_segment_dist(px, py, a, b),
                        VectorLineCap::Butt => point_to_segment_dist_butt(px, py, a, b, half_w),
                        VectorLineCap::Square => point_to_segment_dist_square(px, py, a, b, half_w),
                    };
                    let c = (half_w + 0.5 - d).clamp(0.0, 1.0);
                    if c > 0.0 {
                        let idx = row_off + (x - rect.x0) as usize;
                        if c > cov[idx] {
                            cov[idx] = c;
                        }
                    }
                }
            }
        }
        if item.closed
            && item.stroke_align != VectorStrokeAlign::Center
            && let Some(ref fcov) = fill_cov
        {
            for (sc, &fc) in cov.iter_mut().zip(fcov.iter()) {
                *sc *= match item.stroke_align {
                    VectorStrokeAlign::Inside => fc,
                    VectorStrokeAlign::Outside => 1.0 - fc,
                    VectorStrokeAlign::Center => 1.0,
                };
            }
        }
        Some(cov)
    } else {
        None
    };

    // 3. Composite fill then stroke onto dst_rgba respecting selection & alpha_locked
    let fill_rgba = item.fill.unwrap_or([0, 0, 0, 0]);
    let fill_alpha = fill_rgba[3] as f32 / 255.0;
    let grad_ctx = item.fill_gradient.map(|g| {
        let cx = (min_x + max_x) * 0.5;
        let cy = (min_y + max_y) * 0.5;
        let hw = ((max_x - min_x) * 0.5).max(0.5);
        let hh = ((max_y - min_y) * 0.5).max(0.5);
        let rad = g.angle_deg.to_radians();
        let dx = rad.cos();
        let dy = rad.sin();
        let proj_half = (hw * dx.abs() + hh * dy.abs()).max(0.5);
        let rad_max = hw.hypot(hh).max(0.5);
        (g, cx, cy, dx, dy, proj_half, rad_max)
    });
    let stroke_rgba = item.stroke.unwrap_or([0, 0, 0, 0]);
    let stroke_alpha = stroke_rgba[3] as f32 / 255.0;
    let wu = w as usize;
    let mut changed = false;

    for ly in 0..rh {
        let y = rect.y0 + ly as u32;
        let dst_row = (y as usize) * wu;
        let cov_row = ly * rw;
        for lx in 0..rw {
            let x = rect.x0 + lx as u32;
            let sel_a = sel_active.map_or(1.0, |s| s.alpha_at(x, y));
            if sel_a <= 1e-5 {
                continue;
            }
            let cidx = cov_row + lx;
            let fc = if do_fill {
                fill_cov.as_ref().map_or(0.0, |v| v[cidx])
            } else {
                0.0
            };
            let sc = stroke_cov.as_ref().map_or(0.0, |v| v[cidx]);
            if fc <= 1e-5 && sc <= 1e-5 {
                continue;
            }

            let off = (dst_row + (x as usize)) * 4;
            let orig = [
                dst_rgba[off],
                dst_rgba[off + 1],
                dst_rgba[off + 2],
                dst_rgba[off + 3],
            ];
            let mut cur = orig;

            if fc > 1e-5 {
                let (frgb, fa_base) =
                    if let Some((g, cx, cy, dx, dy, proj_half, rad_max)) = grad_ctx {
                        let px = x as f32 + 0.5;
                        let py = y as f32 + 0.5;
                        let t = if g.radial {
                            ((px - cx).hypot(py - cy) / rad_max).clamp(0.0, 1.0)
                        } else {
                            let proj = (px - cx) * dx + (py - cy) * dy;
                            (0.5 + proj / (2.0 * proj_half)).clamp(0.0, 1.0)
                        };
                        let inv = 1.0 - t;
                        let rgb = [
                            (f32::from(g.start_color[0]) * inv + f32::from(g.end_color[0]) * t)
                                .round()
                                .clamp(0.0, 255.0) as u8,
                            (f32::from(g.start_color[1]) * inv + f32::from(g.end_color[1]) * t)
                                .round()
                                .clamp(0.0, 255.0) as u8,
                            (f32::from(g.start_color[2]) * inv + f32::from(g.end_color[2]) * t)
                                .round()
                                .clamp(0.0, 255.0) as u8,
                        ];
                        let a = (f32::from(g.start_color[3]) * inv + f32::from(g.end_color[3]) * t)
                            / 255.0;
                        (rgb, a)
                    } else {
                        ([fill_rgba[0], fill_rgba[1], fill_rgba[2]], fill_alpha)
                    };
                let fa = (fc * fa_base * sel_a).clamp(0.0, 1.0);
                cur = composite_stroke_pixel(cur, frgb, fa, BlendMode::Normal, alpha_locked, false);
            }
            if sc > 1e-5 {
                let sa = (sc * stroke_alpha * sel_a).clamp(0.0, 1.0);
                cur = composite_stroke_pixel(
                    cur,
                    [stroke_rgba[0], stroke_rgba[1], stroke_rgba[2]],
                    sa,
                    BlendMode::Normal,
                    alpha_locked,
                    false,
                );
            }

            if cur != orig {
                dst_rgba[off..off + 4].copy_from_slice(&cur);
                changed = true;
            }
        }
    }

    Some((rect, changed))
}

/// Rasterize a single [`VectorShapeItem`] onto `dst_rgba` (4×4 AA scanline fill + capsule SDF
/// stroke), returning a tight [`PixelPatchUndo`] if any pixels changed.
#[allow(clippy::too_many_arguments)]
pub fn rasterize_vector_item_rgba(
    doc_id: u64,
    layer_id: u64,
    item: &VectorShapeItem,
    dst_rgba: &mut [u8],
    w: u32,
    h: u32,
    selection: Option<&SelectionMask>,
    alpha_locked: bool,
) -> Option<PixelPatchUndo> {
    if w == 0 || h == 0 {
        return None;
    }
    let expected = (w as usize).checked_mul(h as usize)?.checked_mul(4)?;
    if dst_rgba.len() != expected {
        return None;
    }

    // Pre-compute tight AABB to snapshot `before` before mutating `dst_rgba`.
    let do_fill = (item.closed || item.nodes.len() >= 3)
        && (item.fill.is_some_and(|c| c[3] > 0)
            || item
                .fill_gradient
                .is_some_and(|g| g.start_color[3] > 0 || g.end_color[3] > 0));
    let do_stroke = item.stroke.is_some_and(|c| c[3] > 0) && item.stroke_width > 0.0;
    if !do_fill && !do_stroke {
        return None;
    }
    let pts = flatten_bezier_path(item, 24);
    if pts.len() < 2 {
        return None;
    }

    let mut min_x = f32::INFINITY;
    let mut min_y = f32::INFINITY;
    let mut max_x = f32::NEG_INFINITY;
    let mut max_y = f32::NEG_INFINITY;
    for &[px, py] in &pts {
        min_x = min_x.min(px);
        min_y = min_y.min(py);
        max_x = max_x.max(px);
        max_y = max_y.max(py);
    }
    if !min_x.is_finite() || !min_y.is_finite() {
        return None;
    }

    let stroke_extent = if item.closed && item.stroke_align == VectorStrokeAlign::Outside {
        item.stroke_width.max(0.0)
    } else {
        item.stroke_width.max(0.0) * 0.5
    };
    let pad = (stroke_extent + 2.0).ceil();
    let mut rect = PixelRect::from_clamped(
        (min_x - pad).floor() as i32,
        (min_y - pad).floor() as i32,
        (max_x + pad).ceil() as i32,
        (max_y + pad).ceil() as i32,
        w,
        h,
    )?;

    if let Some(sel) = selection.filter(|s| !s.is_empty())
        && let Some(sb) = sel.bounds()
    {
        let ix0 = rect.x0.max(sb.x0);
        let iy0 = rect.y0.max(sb.y0);
        let ix1 = rect.x1.min(sb.x1);
        let iy1 = rect.y1.min(sb.y1);
        if ix1 <= ix0 || iy1 <= iy0 {
            return None;
        }
        rect = PixelRect {
            x0: ix0,
            y0: iy0,
            x1: ix1,
            y1: iy1,
        };
    }

    let before = extract_rgba_patch(dst_rgba, w, rect);
    let (_, changed) = rasterize_vector_item_into(item, dst_rgba, w, h, selection, alpha_locked)?;
    if !changed {
        return None;
    }
    let after = extract_rgba_patch(dst_rgba, w, rect);
    Some(PixelPatchUndo {
        doc_id,
        layer_id,
        rect,
        before,
        after,
    })
}

/// Composite a straight RGBA8 bitmap onto a destination RGBA8 layer buffer using normal alpha blend.
fn composite_bitmap_onto_buf(buf: &mut [u8], w: u32, h: u32, bmp: &RasterizedTextBitmap) {
    if bmp.width == 0 || bmp.height == 0 || w == 0 || h == 0 {
        return;
    }
    let expected = (bmp.width as usize)
        .saturating_mul(bmp.height as usize)
        .saturating_mul(4);
    if bmp.rgba.len() < expected {
        return;
    }
    for sy in 0..bmp.height {
        let dy = bmp.origin_y + sy as i32;
        if dy < 0 || dy >= h as i32 {
            continue;
        }
        for sx in 0..bmp.width {
            let dx = bmp.origin_x + sx as i32;
            if dx < 0 || dx >= w as i32 {
                continue;
            }
            let src_off = ((sy as usize) * (bmp.width as usize) + (sx as usize)) * 4;
            let a = bmp.rgba[src_off + 3];
            if a == 0 {
                continue;
            }
            let dst_off = ((dy as usize) * (w as usize) + (dx as usize)) * 4;
            let dst = [
                buf[dst_off],
                buf[dst_off + 1],
                buf[dst_off + 2],
                buf[dst_off + 3],
            ];
            let src_rgb = [
                bmp.rgba[src_off],
                bmp.rgba[src_off + 1],
                bmp.rgba[src_off + 2],
            ];
            let out = composite_stroke_pixel(
                dst,
                src_rgb,
                a as f32 / 255.0,
                BlendMode::Normal,
                false,
                false,
            );
            buf[dst_off..dst_off + 4].copy_from_slice(&out);
        }
    }
}

/// Composite `items` in z-order onto an existing RGBA8 buffer `buf` (`w × h`), invoking
/// `rasterize_text` for Text Objects. Used by both full vector layer rendering and incremental
/// backdrop-cached live editing.
pub fn render_vector_items_onto_rgba_with_text<F>(
    buf: &mut [u8],
    items: &[VectorShapeItem],
    w: u32,
    h: u32,
    mut rasterize_text: F,
) where
    F: FnMut(&VectorShapeItem) -> Option<RasterizedTextBitmap>,
{
    let len = (w as usize).saturating_mul(h as usize).saturating_mul(4);
    if w == 0 || h == 0 || buf.len() < len {
        return;
    }
    let mut scratch = Vec::new();
    for item in items
        .iter()
        .filter(|item| item.visible && item.opacity_pct > 0)
    {
        let direct =
            item.opacity_pct >= 100 && item.blend_mode == painter_protocol::BlendMode::Normal;
        let target: &mut [u8] = if direct {
            &mut buf[..len]
        } else {
            scratch.resize(len, 0);
            scratch.fill(0);
            &mut scratch[..len]
        };
        if item.is_blend() {
            let steps = crate::engine::blend_vector::evaluate_vector_blend(item);
            for step in &steps {
                let _ = rasterize_vector_item_into(step, target, w, h, None, false);
            }
        } else if item.is_text() {
            if let Some(bmp) = rasterize_text(item) {
                composite_bitmap_onto_buf(target, w, h, &bmp);
            }
        } else {
            let _ = rasterize_vector_item_into(item, target, w, h, None, false);
        }
        if !direct {
            let opacity = f32::from(item.opacity_pct.min(100)) / 100.0;
            for (dst, src) in buf[..len]
                .as_chunks_mut::<4>()
                .0
                .iter_mut()
                .zip(scratch[..len].as_chunks::<4>().0)
            {
                let [r, g, b, a] = *src;
                if a == 0 {
                    continue;
                }
                *dst = super::blend::composite_stroke_pixel(
                    *dst,
                    [r, g, b],
                    f32::from(a) / 255.0 * opacity,
                    item.blend_mode,
                    false,
                    false,
                );
            }
        }
    }
}

/// Render all [`VectorShapeItem`]s cleanly onto a fresh transparent RGBA8 buffer for
/// `LayerNodeKind::Vector` display, invoking `rasterize_text` for Text Objects in exact z-order.
pub fn render_vector_layer_rgba_with_text<F>(
    items: &[VectorShapeItem],
    w: u32,
    h: u32,
    rasterize_text: F,
) -> Vec<u8>
where
    F: FnMut(&VectorShapeItem) -> Option<RasterizedTextBitmap>,
{
    let len = (w as usize).saturating_mul(h as usize).saturating_mul(4);
    let mut buf = vec![0u8; len];
    render_vector_items_onto_rgba_with_text(&mut buf, items, w, h, rasterize_text);
    buf
}

/// Render all [`VectorShapeItem`]s cleanly onto a fresh transparent RGBA8 buffer for
/// `LayerNodeKind::Vector` display (Bézier paths only; use [`render_vector_layer_rgba_with_text`]
/// when rendering layers that may contain Text Objects).
pub fn render_vector_layer_rgba(items: &[VectorShapeItem], w: u32, h: u32) -> Vec<u8> {
    render_vector_layer_rgba_with_text(items, w, h, |_| None)
}

/// Union AABB `[min_x, min_y, max_x, max_y]` of the selected shapes. Shapes whose `id` is not
/// present in `selected_ids` are ignored; `None` means no selected shape has usable geometry.
pub fn combined_vector_bounds(items: &[VectorShapeItem], selected_ids: &[u64]) -> Option<[f32; 4]> {
    let mut acc: Option<[f32; 4]> = None;
    for item in items
        .iter()
        .filter(|it| it.visible && selected_ids.contains(&it.id))
    {
        if let Some(b) = item.bounds() {
            acc = Some(match acc {
                None => b,
                Some([min_x, min_y, max_x, max_y]) => [
                    min_x.min(b[0]),
                    min_y.min(b[1]),
                    max_x.max(b[2]),
                    max_y.max(b[3]),
                ],
            });
        }
    }
    acc
}

/// Oriented bounding box `([TL, TR, BR, BL], angle_rad)` for the selected vector items.
/// When a single item is selected, returns its true oriented bounding box (preserving rotation);
/// when multiple items are selected, falls back to the shared axis-aligned union bounds (`angle = 0`).
pub fn combined_vector_obb(
    items: &[VectorShapeItem],
    selected_ids: &[u64],
) -> Option<([[f32; 2]; 4], f32)> {
    let mut selected_iter = items
        .iter()
        .filter(|it| it.visible && selected_ids.contains(&it.id));
    let first = selected_iter.next()?;
    if selected_iter.next().is_none() {
        return first.oriented_bounds();
    }
    let [x0, y0, x1, y1] = combined_vector_bounds(items, selected_ids)?;
    Some(([[x0, y0], [x1, y0], [x1, y1], [x0, y1]], 0.0))
}

/// Even-odd ray-casting hit test against the filled area of a closed shape. Returns `false`
/// immediately for open paths or items without a fill (stroke-only shapes are hit-tested via
/// `item_intersects_rect` / a stroke-distance check in the GUI).
pub fn point_in_vector_item_fill(item: &VectorShapeItem, doc_pt: [f32; 2]) -> bool {
    if item.fill.is_none() && item.fill_gradient.is_none() {
        return false;
    }
    let pts = flatten_bezier_path(item, 24);
    if pts.len() < 3 {
        return false;
    }
    let (px, py) = (doc_pt[0], doc_pt[1]);
    let mut inside = false;
    for seg in pts.windows(2) {
        let (y0, y1) = (seg[0][1], seg[1][1]);
        if (y0 > py) != (y1 > py) {
            let ix = seg[0][0] + (py - y0) * (seg[1][0] - seg[0][0]) / (y1 - y0);
            if px < ix {
                inside = !inside;
            }
        }
    }
    if !item.closed {
        let p0 = pts[pts.len() - 1];
        let p1 = pts[0];
        let (y0, y1) = (p0[1], p1[1]);
        if (y0 > py) != (y1 > py) {
            let ix = p0[0] + (py - y0) * (p1[0] - p0[0]) / (y1 - y0);
            if px < ix {
                inside = !inside;
            }
        }
    }
    inside
}

/// True when a vector shape's geometry overlaps the document-space marquee rectangle
/// `[min_x, min_y, max_x, max_y]`. Used by rubber-band shape selection.
pub fn item_intersects_rect(item: &VectorShapeItem, rect: [f32; 4]) -> bool {
    if rect[2] <= rect[0] || rect[3] <= rect[1] {
        return false;
    }
    if !item.is_editable() {
        return false;
    }
    let Some(bounds) = item.bounds() else {
        return false;
    };
    if bounds[2] < rect[0] || bounds[0] > rect[2] || bounds[3] < rect[1] || bounds[1] > rect[3] {
        return false;
    }

    let pts = flatten_bezier_path(item, 24);
    if pts.is_empty() {
        return false;
    }
    // Any flattened sample inside the marquee counts as an overlap.
    if pts
        .iter()
        .any(|&[px, py]| px >= rect[0] && px <= rect[2] && py >= rect[1] && py <= rect[3])
    {
        return true;
    }
    // A segment may cross the marquee with both endpoints outside it.
    for seg in pts.windows(2) {
        if point_to_segment_dist_bbox_intersects(seg[0], seg[1], rect) {
            return true;
        }
    }
    // A large filled shape can contain the whole marquee without any edge crossing it.
    let corners = [
        [rect[0], rect[1]],
        [rect[2], rect[1]],
        [rect[2], rect[3]],
        [rect[0], rect[3]],
    ];
    corners.iter().any(|&c| point_in_vector_item_fill(item, c))
}

/// Segment vs axis-aligned rectangle overlap (Liang–Barsky style slab clipping).
fn point_to_segment_dist_bbox_intersects(a: [f32; 2], b: [f32; 2], rect: [f32; 4]) -> bool {
    let dx = b[0] - a[0];
    let dy = b[1] - a[1];
    let mut t0 = 0.0f32;
    let mut t1 = 1.0f32;
    for (p, q) in [
        (-dx, a[0] - rect[0]),
        (dx, rect[2] - a[0]),
        (-dy, a[1] - rect[1]),
        (dy, rect[3] - a[1]),
    ] {
        if p.abs() < 1e-12 {
            if q < 0.0 {
                return false;
            }
        } else {
            let t = q / p;
            if p < 0.0 {
                t0 = t0.max(t);
            } else {
                t1 = t1.min(t);
            }
            if t0 > t1 {
                return false;
            }
        }
    }
    true
}

/// Translate `pos`, `handle_in` and `handle_out` of every node by `(dx, dy)` (and text anchor
/// when `item` is a Text Object).
pub fn translate_vector_item(item: &mut VectorShapeItem, dx: f32, dy: f32) {
    if let Some(t) = &mut item.text {
        t.anchor = [t.anchor[0] + dx, t.anchor[1] + dy];
        item.sync_text_nodes();
        return;
    }
    if let Some(live) = &mut item.live_shape {
        match live {
            LiveShapeParams::Rect { center, .. }
            | LiveShapeParams::Polygon { center, .. }
            | LiveShapeParams::Star { center, .. }
            | LiveShapeParams::Ellipse { center, .. } => {
                center[0] += dx;
                center[1] += dy;
            }
        }
    }
    for node in &mut item.nodes {
        node.pos = [node.pos[0] + dx, node.pos[1] + dy];
        node.handle_in = [node.handle_in[0] + dx, node.handle_in[1] + dy];
        node.handle_out = [node.handle_out[0] + dx, node.handle_out[1] + dy];
    }
    if let Some(blend) = &mut item.blend {
        for kf in &mut blend.keyframes {
            translate_vector_item(kf, dx, dy);
        }
    }
}

/// Scale all node anchors and Bézier handles around `pivot`, keeping handles aligned with the
/// same relative geometry after the transform. For Text Objects, scales `font_size` and layout
/// dimensions non-destructively so glyphs re-rasterize crisply at any size.
pub fn scale_vector_item(item: &mut VectorShapeItem, pivot: [f32; 2], sx: f32, sy: f32) {
    if let Some(t) = &mut item.text {
        let old_center = t.center();
        let new_center = scale_point_around(old_center, pivot, sx, sy);
        let ax = sx.abs();
        let ay = sy.abs();
        let font_scale = if ax > 1e-4 && ay > 1e-4 {
            (ax + ay) * 0.5
        } else {
            ax.max(ay)
        };
        t.font_size = (t.font_size * font_scale).clamp(6.0, 512.0);
        t.layout_size = [
            (t.layout_size[0] * ax).max(8.0),
            (t.layout_size[1] * ay).max(8.0),
        ];
        if let Some(bw) = &mut t.box_width {
            *bw = (*bw * ax).max(24.0);
        }
        t.anchor = [
            new_center[0] - t.layout_size[0] * 0.5,
            new_center[1] - t.layout_size[1] * 0.5,
        ];
        item.sync_text_nodes();
        return;
    }
    if let Some(live) = &mut item.live_shape {
        let angle = match *live {
            LiveShapeParams::Rect { angle_rad, .. }
            | LiveShapeParams::Polygon { angle_rad, .. }
            | LiveShapeParams::Star { angle_rad, .. }
            | LiveShapeParams::Ellipse { angle_rad, .. } => angle_rad,
        };
        if angle.abs() <= 1e-5 || (sx - sy).abs() <= 1e-4 {
            match live {
                LiveShapeParams::Rect {
                    center, half_size, ..
                } => {
                    *center = scale_point_around(*center, pivot, sx, sy);
                    half_size[0] = (half_size[0] * sx.abs()).max(0.5);
                    half_size[1] = (half_size[1] * sy.abs()).max(0.5);
                }
                LiveShapeParams::Polygon { center, rx, ry, .. }
                | LiveShapeParams::Star { center, rx, ry, .. }
                | LiveShapeParams::Ellipse { center, rx, ry, .. } => {
                    *center = scale_point_around(*center, pivot, sx, sy);
                    *rx = (*rx * sx.abs()).max(0.5);
                    *ry = (*ry * sy.abs()).max(0.5);
                }
            }
            item.rebuild_nodes_from_live_shape();
            return;
        } else {
            item.live_shape = None;
        }
    }
    for node in &mut item.nodes {
        node.pos = scale_point_around(node.pos, pivot, sx, sy);
        node.handle_in = scale_point_around(node.handle_in, pivot, sx, sy);
        node.handle_out = scale_point_around(node.handle_out, pivot, sx, sy);
    }
    if let Some(blend) = &mut item.blend {
        for kf in &mut blend.keyframes {
            scale_vector_item(kf, pivot, sx, sy);
        }
    }
}

/// Scale `item` around `pivot` along the local axes rotated by `angle_rad`, so scaling an
/// oriented bounding box (OBB) stretches cleanly along its rotated edges without skewing.
pub fn scale_vector_item_oriented(
    item: &mut VectorShapeItem,
    pivot: [f32; 2],
    angle_rad: f32,
    sx: f32,
    sy: f32,
) {
    if angle_rad.abs() <= 1e-6 || item.is_text() {
        scale_vector_item(item, pivot, sx, sy);
        return;
    }
    let (sin_neg, cos_neg) = (-angle_rad).sin_cos();
    let (sin_pos, cos_pos) = angle_rad.sin_cos();
    let transform_pt = |p: [f32; 2]| -> [f32; 2] {
        let local = rotate_point_around(p, pivot, sin_neg, cos_neg);
        let scaled = scale_point_around(local, pivot, sx, sy);
        rotate_point_around(scaled, pivot, sin_pos, cos_pos)
    };
    if let Some(live) = &mut item.live_shape {
        match live {
            LiveShapeParams::Rect {
                center, half_size, ..
            } => {
                *center = transform_pt(*center);
                half_size[0] = (half_size[0] * sx.abs()).max(0.5);
                half_size[1] = (half_size[1] * sy.abs()).max(0.5);
            }
            LiveShapeParams::Polygon { center, rx, ry, .. }
            | LiveShapeParams::Star { center, rx, ry, .. }
            | LiveShapeParams::Ellipse { center, rx, ry, .. } => {
                *center = transform_pt(*center);
                *rx = (*rx * sx.abs()).max(0.5);
                *ry = (*ry * sy.abs()).max(0.5);
            }
        }
        item.rebuild_nodes_from_live_shape();
        return;
    }
    for node in &mut item.nodes {
        node.pos = transform_pt(node.pos);
        node.handle_in = transform_pt(node.handle_in);
        node.handle_out = transform_pt(node.handle_out);
    }
}

#[inline]
fn scale_point_around(p: [f32; 2], pivot: [f32; 2], sx: f32, sy: f32) -> [f32; 2] {
    [
        pivot[0] + (p[0] - pivot[0]) * sx,
        pivot[1] + (p[1] - pivot[1]) * sy,
    ]
}

/// Rotate all node anchors and Bézier handles around `pivot` by `angle_rad` (counter-clockwise).
/// For Text Objects, rotates the box center around `pivot` and accumulates `rotation_rad`.
pub fn rotate_vector_item(item: &mut VectorShapeItem, pivot: [f32; 2], angle_rad: f32) {
    let (sin, cos) = angle_rad.sin_cos();
    if let Some(t) = &mut item.text {
        let old_center = t.center();
        let new_center = rotate_point_around(old_center, pivot, sin, cos);
        t.rotation_rad += angle_rad;
        t.anchor = [
            new_center[0] - t.layout_size[0] * 0.5,
            new_center[1] - t.layout_size[1] * 0.5,
        ];
        item.sync_text_nodes();
        return;
    }
    item.angle_rad += angle_rad;
    if let Some(live) = &mut item.live_shape {
        match live {
            LiveShapeParams::Rect {
                center,
                angle_rad: a,
                ..
            }
            | LiveShapeParams::Polygon {
                center,
                angle_rad: a,
                ..
            }
            | LiveShapeParams::Star {
                center,
                angle_rad: a,
                ..
            }
            | LiveShapeParams::Ellipse {
                center,
                angle_rad: a,
                ..
            } => {
                *center = rotate_point_around(*center, pivot, sin, cos);
                *a += angle_rad;
            }
        }
    }
    for node in &mut item.nodes {
        node.pos = rotate_point_around(node.pos, pivot, sin, cos);
        node.handle_in = rotate_point_around(node.handle_in, pivot, sin, cos);
        node.handle_out = rotate_point_around(node.handle_out, pivot, sin, cos);
    }
    if let Some(blend) = &mut item.blend {
        for kf in &mut blend.keyframes {
            rotate_vector_item(kf, pivot, angle_rad);
        }
    }
}

#[inline]
fn rotate_point_around(p: [f32; 2], pivot: [f32; 2], sin: f32, cos: f32) -> [f32; 2] {
    let dx = p[0] - pivot[0];
    let dy = p[1] - pivot[1];
    [
        pivot[0] + dx * cos - dy * sin,
        pivot[1] + dx * sin + dy * cos,
    ]
}

/// Transform a [`VectorShapeItem`] non-destructively using a [`FloatingTransformSession`],
/// supporting Free Transform (affine), Skew / Distort / Perspective (projective homography),
/// and 4×4 Bicubic Warp while preserving 100% vector editability.
pub fn transform_vector_item_with_session(
    item: &mut VectorShapeItem,
    session: &crate::engine::transform::FloatingTransformSession,
) {
    if let Some(t) = &mut item.text {
        let old_center = t.center();
        let new_center = session.map_doc_point(old_center);
        let ax = session.transform.scale_x.abs();
        let ay = session.transform.scale_y.abs();
        let font_scale = if ax > 1e-4 && ay > 1e-4 {
            (ax + ay) * 0.5
        } else {
            ax.max(ay)
        };
        t.font_size = (t.font_size * font_scale).clamp(6.0, 512.0);
        t.layout_size = [
            (t.layout_size[0] * ax).max(8.0),
            (t.layout_size[1] * ay).max(8.0),
        ];
        if let Some(bw) = &mut t.box_width {
            *bw = (*bw * ax).max(24.0);
        }
        t.rotation_rad += session.transform.angle_rad;
        t.anchor = [
            new_center[0] - t.layout_size[0] * 0.5,
            new_center[1] - t.layout_size[1] * 0.5,
        ];
        item.sync_text_nodes();
        return;
    }

    item.live_shape = None;

    // In 4×4 Bicubic Warp mode, promote straight line segments to cubic Bézier handles at 1/3
    // and 2/3 along each edge before mapping so rectangles/polygons curve smoothly with the warp.
    if session.warp_grid.is_some() && item.nodes.len() >= 2 {
        let n = item.nodes.len();
        let seg_count = if item.closed { n } else { n - 1 };
        let orig_pos: Vec<[f32; 2]> = item.nodes.iter().map(|nd| nd.pos).collect();
        for i in 0..seg_count {
            let j = (i + 1) % n;
            let p0 = orig_pos[i];
            let p1 = orig_pos[j];
            let out_collapsed = (item.nodes[i].handle_out[0] - p0[0]).abs() < 1e-4
                && (item.nodes[i].handle_out[1] - p0[1]).abs() < 1e-4;
            let in_collapsed = (item.nodes[j].handle_in[0] - p1[0]).abs() < 1e-4
                && (item.nodes[j].handle_in[1] - p1[1]).abs() < 1e-4;
            if out_collapsed && in_collapsed {
                item.nodes[i].handle_out =
                    [p0[0] + (p1[0] - p0[0]) / 3.0, p0[1] + (p1[1] - p0[1]) / 3.0];
                item.nodes[j].handle_in = [
                    p0[0] + (p1[0] - p0[0]) * (2.0 / 3.0),
                    p0[1] + (p1[1] - p0[1]) * (2.0 / 3.0),
                ];
            }
        }
    }

    for node in &mut item.nodes {
        node.pos = session.map_doc_point(node.pos);
        node.handle_in = session.map_doc_point(node.handle_in);
        node.handle_out = session.map_doc_point(node.handle_out);
    }
    if let Some(blend) = &mut item.blend {
        for kf in &mut blend.keyframes {
            transform_vector_item_with_session(kf, session);
        }
    }

    if session.custom_quad.is_none() && session.warp_grid.is_none() {
        item.angle_rad += session.transform.angle_rad;
    }
}

/// Apply a lossless quick orthogonal transform (Flip H/V, Rotate 90° CW/CCW/180°) directly
/// to the selected editable vector items (or all editable items if `selected_ids` is empty).
/// Returns `true` if at least one item was transformed.
pub fn quick_transform_vector_items(
    items: &mut [VectorShapeItem],
    selected_ids: &[u64],
    kind: crate::engine::transform::QuickTransformKind,
) -> bool {
    let target_ids: Vec<u64> = items
        .iter()
        .filter(|it| it.is_editable() && (selected_ids.is_empty() || selected_ids.contains(&it.id)))
        .map(|it| it.id)
        .collect();
    if target_ids.is_empty() {
        return false;
    }
    let Some(bounds) = combined_vector_bounds(items, &target_ids) else {
        return false;
    };
    let pivot = [(bounds[0] + bounds[2]) * 0.5, (bounds[1] + bounds[3]) * 0.5];
    for item in items.iter_mut() {
        if !target_ids.contains(&item.id) {
            continue;
        }
        match kind {
            crate::engine::transform::QuickTransformKind::FlipHorizontal => {
                if item.live_shape.is_some() {
                    item.live_shape = None;
                }
                scale_vector_item(item, pivot, -1.0, 1.0);
            }
            crate::engine::transform::QuickTransformKind::FlipVertical => {
                if item.live_shape.is_some() {
                    item.live_shape = None;
                }
                scale_vector_item(item, pivot, 1.0, -1.0);
            }
            crate::engine::transform::QuickTransformKind::Rotate90Cw => {
                rotate_vector_item(item, pivot, FRAC_PI_2);
            }
            crate::engine::transform::QuickTransformKind::Rotate90Ccw => {
                rotate_vector_item(item, pivot, -FRAC_PI_2);
            }
            crate::engine::transform::QuickTransformKind::Rotate180 => {
                rotate_vector_item(item, pivot, PI);
            }
        }
    }
    true
}

/// Rasterize the alpha coverage of `items` (including Text Objects via `rasterize_text`) into a
/// fresh 8-bit [`SelectionMask`] of size `w × h`.
pub fn rasterize_vector_items_to_selection_mask_with_text<F>(
    items: &[VectorShapeItem],
    w: u32,
    h: u32,
    rasterize_text: F,
) -> SelectionMask
where
    F: FnMut(&VectorShapeItem) -> Option<RasterizedTextBitmap>,
{
    let mut mask = SelectionMask::new_empty(w, h);
    if w == 0 || h == 0 {
        return mask;
    }
    let len = (w as usize).saturating_mul(h as usize).saturating_mul(4);
    let rgba = render_vector_layer_rgba_with_text(items, w, h, rasterize_text);
    if rgba.len() == len && len.is_multiple_of(4) {
        let alphas: Vec<u8> = rgba.as_chunks::<4>().0.iter().map(|px| px[3]).collect();
        mask.combine_mask(&alphas, SelectionOp::Replace);
    }
    mask
}

/// Rasterize the alpha coverage of `items` into a fresh 8-bit [`SelectionMask`] of size `w × h`
/// (the "Convert Vector Shapes to Pixel Selection" operation).
pub fn rasterize_vector_items_to_selection_mask(
    items: &[VectorShapeItem],
    w: u32,
    h: u32,
) -> SelectionMask {
    rasterize_vector_items_to_selection_mask_with_text(items, w, h, |_| None)
}

/// Split a polyline into visible dashed `(a, b)` sub-segments according to `pattern` (alternating
/// dash/gap lengths in document pixels).
fn dash_polyline_segments(pts: &[[f32; 2]], pattern: &[f32]) -> Vec<([f32; 2], [f32; 2])> {
    let mut pat: Vec<f32> = pattern.iter().copied().filter(|&v| v > 1e-3).collect();
    if pat.is_empty() {
        return pts.windows(2).map(|s| (s[0], s[1])).collect();
    }
    if pat.len() % 2 == 1 {
        let copy = pat.clone();
        pat.extend(copy);
    }
    let mut out = Vec::new();
    let mut pat_idx = 0usize;
    let mut rem = pat[0];
    let mut draw = true;
    for seg in pts.windows(2) {
        let mut a = seg[0];
        let b = seg[1];
        let mut seg_len = (b[0] - a[0]).hypot(b[1] - a[1]);
        if seg_len <= 1e-5 {
            continue;
        }
        let dir = [(b[0] - a[0]) / seg_len, (b[1] - a[1]) / seg_len];
        while seg_len > 1e-5 {
            let take = seg_len.min(rem);
            let next = [a[0] + dir[0] * take, a[1] + dir[1] * take];
            if draw {
                out.push((a, next));
            }
            a = next;
            seg_len -= take;
            rem -= take;
            if rem <= 1e-5 {
                pat_idx = (pat_idx + 1) % pat.len();
                rem = pat[pat_idx];
                draw = !draw;
            }
        }
    }
    out
}

fn point_to_segment_dist_butt(px: f32, py: f32, a: [f32; 2], b: [f32; 2], half_w: f32) -> f32 {
    let dx = b[0] - a[0];
    let dy = b[1] - a[1];
    let len = dx.hypot(dy);
    if len <= 1e-5 {
        return (px - a[0]).hypot(py - a[1]);
    }
    let ux = dx / len;
    let uy = dy / len;
    let rx = px - a[0];
    let ry = py - a[1];
    let along = rx * ux + ry * uy;
    let perp = (rx * (-uy) + ry * ux).abs();
    if along < 0.0 || along > len {
        let overshoot = if along < 0.0 { -along } else { along - len };
        return half_w + overshoot;
    }
    perp
}

fn point_to_segment_dist_square(px: f32, py: f32, a: [f32; 2], b: [f32; 2], half_w: f32) -> f32 {
    let dx = b[0] - a[0];
    let dy = b[1] - a[1];
    let len = dx.hypot(dy);
    if len <= 1e-5 {
        return (px - a[0]).abs().max((py - a[1]).abs());
    }
    let ux = dx / len;
    let uy = dy / len;
    let rx = px - a[0];
    let ry = py - a[1];
    let along = rx * ux + ry * uy;
    let perp = (rx * (-uy) + ry * ux).abs();
    let end_dist = if along < 0.0 {
        -along
    } else if along > len {
        along - len
    } else {
        0.0
    };
    perp.max(end_dist).min(half_w + 2.0)
}

#[cfg(test)]
mod layer_item_tests {
    use super::*;
    use painter_protocol::BlendMode;

    #[test]
    fn legacy_shapes_get_layer_defaults_and_render_item_blend() {
        let mut lower = VectorShapeItem::from_rect(
            1,
            0.0,
            0.0,
            8.0,
            8.0,
            0.0,
            Some([200, 160, 100, 255]),
            None,
            0.0,
        );
        let legacy = serde_json::json!({
            "id": 2, "closed": true, "nodes": lower.nodes, "fill": [100, 50, 200, 255],
            "stroke": null, "stroke_width": 0.0
        });
        let mut upper: VectorShapeItem = serde_json::from_value(legacy).unwrap();
        assert_eq!(upper.display_name(), "Path 2");
        assert!(upper.visible && !upper.locked);
        assert_eq!(
            (upper.opacity_pct, upper.blend_mode),
            (100, BlendMode::Normal)
        );
        upper.opacity_pct = 50;
        upper.blend_mode = BlendMode::Multiply;
        upper.locked = true;
        assert!(!item_intersects_rect(&upper, [0.0, 0.0, 8.0, 8.0]));
        let rendered = render_vector_layer_rgba(&[lower.clone(), upper.clone()], 8, 8);
        assert_eq!(rendered.as_chunks::<4>().0[36], [139, 96, 89, 255]);
        lower.visible = false;
        let rendered = render_vector_layer_rgba(&[lower, upper], 8, 8);
        assert_eq!(rendered.as_chunks::<4>().0[36], [100, 50, 200, 128]);
    }

    #[test]
    fn vector_obb_persists_rotation_and_oriented_scale() {
        let mut rect = VectorShapeItem::from_rect(
            10,
            100.0,
            100.0,
            200.0,
            140.0,
            0.0,
            Some([255, 0, 0, 255]),
            None,
            0.0,
        );
        let pivot = [150.0, 120.0];
        let angle = std::f32::consts::FRAC_PI_4; // 45°
        rotate_vector_item(&mut rect, pivot, angle);
        assert!((rect.effective_angle_rad() - angle).abs() < 1e-5);

        let (obb, obb_angle) = combined_vector_obb(&[rect.clone()], &[10]).expect("obb");
        assert!((obb_angle - angle).abs() < 1e-5);
        // OBB edge lengths must stay 100 × 40 (not inflated AABB!)
        let top_len = ((obb[1][0] - obb[0][0]).hypot(obb[1][1] - obb[0][1])).abs();
        let left_len = ((obb[3][0] - obb[0][0]).hypot(obb[3][1] - obb[0][1])).abs();
        assert!((top_len - 100.0).abs() < 1e-2, "top_len={top_len}");
        assert!((left_len - 40.0).abs() < 1e-2, "left_len={left_len}");

        // Oriented scale 2x along rotated X axis must produce 200 × 40 OBB
        scale_vector_item_oriented(&mut rect, pivot, obb_angle, 2.0, 1.0);
        let (obb2, _) = rect.oriented_bounds().expect("obb2");
        let top_len2 = ((obb2[1][0] - obb2[0][0]).hypot(obb2[1][1] - obb2[0][1])).abs();
        let left_len2 = ((obb2[3][0] - obb2[0][0]).hypot(obb2[3][1] - obb2[0][1])).abs();
        assert!((top_len2 - 200.0).abs() < 1e-2, "top_len2={top_len2}");
        assert!((left_len2 - 40.0).abs() < 1e-2, "left_len2={left_len2}");
    }

    #[test]
    fn live_shape_corner_widgets_and_independent_radii_rebuild_cleanly() {
        let mut rect = VectorShapeItem::from_rect(
            20,
            0.0,
            0.0,
            100.0,
            80.0,
            0.0,
            Some([0, 128, 255, 255]),
            None,
            0.0,
        );
        assert_eq!(rect.nodes.len(), 4);
        let widgets = rect.live_corner_widgets();
        assert_eq!(widgets.len(), 4);
        assert!((widgets[0].max_radius - 40.0).abs() < 1e-3);

        // Round only corner 0 (TL) to 15px -> 5 nodes (2 for rounded corner + 3 sharp corners)
        assert!(rect.set_live_corner_radius(Some(0), 15.0));
        assert_eq!(rect.nodes.len(), 5);
        assert_eq!(
            rect.shape_kind,
            Some(painter_protocol::ShapeKind::RoundedRect)
        );

        // Round all 4 corners to 10px -> 8 nodes
        assert!(rect.set_live_corner_radius(None, 10.0));
        assert_eq!(rect.nodes.len(), 8);

        // Polygon live corner rounding
        let mut poly = VectorShapeItem::from_polygon(
            21,
            50.0,
            50.0,
            40.0,
            40.0,
            6,
            Some([255, 200, 0, 255]),
            None,
            0.0,
        );
        assert_eq!(poly.live_corner_widgets().len(), 6);
        assert!(poly.set_live_corner_radius(None, 8.0));
        assert_eq!(poly.nodes.len(), 12);
    }

    #[test]
    fn dashed_vector_stroke_leaves_transparent_gaps() {
        let mut line =
            VectorShapeItem::from_line(30, [2.0, 8.0], [62.0, 8.0], [255, 0, 0, 255], 2.0);
        line.stroke_dash = vec![10.0, 10.0];
        let rgba = render_vector_layer_rgba(&[line], 64, 16);
        // x=6 is inside first dash [2..12] -> red; x=17 is inside first gap [12..22] -> transparent
        let dash_off = (8 * 64 + 6) * 4;
        let gap_off = (8 * 64 + 17) * 4;
        assert!(rgba[dash_off + 3] > 200);
        assert_eq!(rgba[gap_off + 3], 0);
    }

    #[test]
    fn vector_stroke_align_inside_and_outside_respect_fill_boundary() {
        let mut inside_rect = VectorShapeItem::from_rect(
            31,
            10.0,
            10.0,
            30.0,
            30.0,
            0.0,
            None,
            Some([255, 0, 0, 255]),
            4.0,
        );
        inside_rect.stroke_align = VectorStrokeAlign::Inside;
        let rgba_in = render_vector_layer_rgba(&[inside_rect], 40, 40);
        // Inside boundary (12, 20) has stroke; outside (8, 20) is transparent
        assert!(rgba_in[(20 * 40 + 12) * 4 + 3] > 200);
        assert_eq!(rgba_in[(20 * 40 + 8) * 4 + 3], 0);

        let mut outside_rect = VectorShapeItem::from_rect(
            32,
            10.0,
            10.0,
            30.0,
            30.0,
            0.0,
            None,
            Some([0, 255, 0, 255]),
            4.0,
        );
        outside_rect.stroke_align = VectorStrokeAlign::Outside;
        let rgba_out = render_vector_layer_rgba(&[outside_rect], 40, 40);
        // Outside boundary (8, 20) has stroke; inside (12, 20) is transparent
        assert!(rgba_out[(20 * 40 + 8) * 4 + 3] > 200);
        assert_eq!(rgba_out[(20 * 40 + 12) * 4 + 3], 0);
    }

    #[test]
    fn vector_gradient_fill_renders_smooth_transition() {
        let mut rect = VectorShapeItem::from_rect(33, 4.0, 4.0, 36.0, 20.0, 0.0, None, None, 0.0);
        rect.fill_gradient = Some(VectorGradientFill {
            start_color: [255, 0, 0, 255],
            end_color: [0, 0, 255, 255],
            angle_deg: 0.0,
            radial: false,
        });
        let rgba = render_vector_layer_rgba(&[rect], 40, 24);
        let left = (12 * 40 + 6) * 4;
        let right = (12 * 40 + 33) * 4;
        assert!(rgba[left] > rgba[left + 2]);
        assert!(rgba[right + 2] > rgba[right]);
    }

    #[test]
    fn thick_outside_stroke_is_not_clipped_and_open_path_preserves_fill() {
        let mut rect = VectorShapeItem::from_rect(
            34,
            20.0,
            20.0,
            40.0,
            40.0,
            0.0,
            Some([0, 0, 255, 255]),
            Some([255, 0, 0, 255]),
            10.0,
        );
        rect.stroke_align = VectorStrokeAlign::Outside;
        let rgba = render_vector_layer_rgba(&[rect.clone()], 60, 60);
        // Full 10px outside border extends down to x=11 (well beyond half_w=5 -> x=15)
        assert!(rgba[(30 * 60 + 12) * 4 + 3] > 200);
        assert_eq!(rgba[(30 * 60 + 12) * 4], 255);

        // Opening the path keeps interior fill visible (SVG semantics)
        rect.closed = false;
        let rgba_open = render_vector_layer_rgba(&[rect], 60, 60);
        assert!(rgba_open[(30 * 60 + 30) * 4 + 3] > 200);
        assert_eq!(rgba_open[(30 * 60 + 30) * 4 + 2], 255);
    }
}
