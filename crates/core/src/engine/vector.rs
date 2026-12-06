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
    pub stroke: Option<[u8; 4]>,
    pub stroke_width: f32,
    /// Accumulated rotation angle in radians for Oriented Bounding Box (OBB) persistence in
    /// `SelectShape` (synced with `text.rotation_rad` when `text.is_some()`).
    #[serde(default, skip_serializing_if = "is_zero_f32")]
    pub angle_rad: f32,
    /// When `Some`, this vector item is a live editable Text Object.
    /// `fill` stores the text fill RGBA, `stroke`/`stroke_width` store the optional outline, and
    /// `nodes` stores the 4 oriented bounding-box corners for unified `SelectShape` hit-testing.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<VectorTextData>,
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
                if self.is_text() { "Text" } else { "Path" },
                self.id
            )
        } else {
            self.name.clone()
        }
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
            angle_rad: 0.0,
            text: None,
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

        Self {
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
            nodes,
            fill,
            stroke,
            stroke_width,
            angle_rad: 0.0,
            text: None,
        }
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
            angle_rad: 0.0,
            text: None,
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
            angle_rad: 0.0,
            text: None,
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
            angle_rad: 0.0,
            text: None,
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
            angle_rad: text.rotation_rad,
            text: Some(text),
        };
        item.sync_text_nodes();
        item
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
            self.stroke_width * 0.5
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
            self.stroke_width * 0.5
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
pub fn split_segment_at_midpoint(item: &mut VectorShapeItem, seg_idx: usize) {
    let n = item.nodes.len();
    let seg_count = if item.closed { n } else { n.saturating_sub(1) };
    if n < 2 || seg_idx >= seg_count {
        return;
    }

    let next_idx = (seg_idx + 1) % n;
    let p0 = item.nodes[seg_idx].pos;
    let p1 = item.nodes[seg_idx].handle_out;
    let p2 = item.nodes[next_idx].handle_in;
    let p3 = item.nodes[next_idx].pos;

    let mid = |a: [f32; 2], b: [f32; 2]| -> [f32; 2] { [(a[0] + b[0]) * 0.5, (a[1] + b[1]) * 0.5] };
    let is_line = p1 == p0 && p2 == p3;

    let q0 = mid(p0, p1);
    let q1 = mid(p1, p2);
    let q2 = mid(p2, p3);
    let r0 = mid(q0, q1);
    let r1 = mid(q1, q2);
    let s = mid(r0, r1);

    item.nodes[seg_idx].handle_out = if is_line { p0 } else { q0 };
    item.nodes[next_idx].handle_in = if is_line { p3 } else { q2 };

    let new_node = BezierNode {
        pos: s,
        handle_in: if is_line { s } else { r0 },
        handle_out: if is_line { s } else { r1 },
        smooth: !is_line,
    };
    item.nodes.insert(seg_idx + 1, new_node);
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

    let do_fill = item.fill.is_some_and(|c| c[3] > 0) && item.closed;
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

    let pad = (item.stroke_width.max(0.0) * 0.5 + 2.0).ceil();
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

    // 1. 4×4 sub-pixel anti-aliased scanline fill (non-zero winding rule)
    let fill_cov: Option<Vec<f32>> = if do_fill && pts.len() >= 3 {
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
                if crossings.is_empty() {
                    continue;
                }
                crossings.sort_by(|a, b| a.0.total_cmp(&b.0));

                let mut winding = 0i32;
                let mut span_start = 0.0f32;
                for &(ix, dir) in &crossings {
                    let prev_winding = winding;
                    winding += dir;
                    if prev_winding == 0 && winding != 0 {
                        span_start = ix;
                    } else if prev_winding != 0 && winding == 0 {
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
                }
            }
        }
        Some(cov)
    } else {
        None
    };

    // 2. Anti-aliased capsule SDF stroke along polyline segments
    let stroke_cov: Option<Vec<f32>> = if do_stroke {
        let mut cov = vec![0.0f32; area];
        let half_w = item.stroke_width * 0.5;
        let seg_pad = half_w + 1.5;

        for seg in pts.windows(2) {
            let a = seg[0];
            let b = seg[1];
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
                    let d = point_to_segment_dist(px, py, a, b);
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
        Some(cov)
    } else {
        None
    };

    // 3. Composite fill then stroke onto dst_rgba respecting selection & alpha_locked
    let fill_rgba = item.fill.unwrap_or([0, 0, 0, 0]);
    let fill_alpha = fill_rgba[3] as f32 / 255.0;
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
            let fc = fill_cov.as_ref().map_or(0.0, |v| v[cidx]);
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
                let fa = (fc * fill_alpha * sel_a).clamp(0.0, 1.0);
                cur = composite_stroke_pixel(
                    cur,
                    [fill_rgba[0], fill_rgba[1], fill_rgba[2]],
                    fa,
                    BlendMode::Normal,
                    alpha_locked,
                    false,
                );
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
    let do_fill = item.fill.is_some_and(|c| c[3] > 0) && item.closed;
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

    let pad = (item.stroke_width.max(0.0) * 0.5 + 2.0).ceil();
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

/// Render all [`VectorShapeItem`]s cleanly onto a fresh transparent RGBA8 buffer for
/// `LayerNodeKind::Vector` display, invoking `rasterize_text` for Text Objects in exact z-order.
pub fn render_vector_layer_rgba_with_text<F>(
    items: &[VectorShapeItem],
    w: u32,
    h: u32,
    mut rasterize_text: F,
) -> Vec<u8>
where
    F: FnMut(&VectorShapeItem) -> Option<RasterizedTextBitmap>,
{
    let len = (w as usize).saturating_mul(h as usize).saturating_mul(4);
    let mut buf = vec![0u8; len];
    if w == 0 || h == 0 {
        return buf;
    }
    let mut scratch = Vec::new();
    for item in items
        .iter()
        .filter(|item| item.visible && item.opacity_pct > 0)
    {
        let direct =
            item.opacity_pct >= 100 && item.blend_mode == painter_protocol::BlendMode::Normal;
        let target = if direct {
            &mut buf
        } else {
            scratch.resize(len, 0);
            scratch.fill(0);
            &mut scratch
        };
        if item.is_text() {
            if let Some(bmp) = rasterize_text(item) {
                composite_bitmap_onto_buf(target, w, h, &bmp);
            }
        } else {
            let _ = rasterize_vector_item_into(item, target, w, h, None, false);
        }
        if !direct {
            let opacity = f32::from(item.opacity_pct.min(100)) / 100.0;
            for (dst, src) in buf
                .as_chunks_mut::<4>()
                .0
                .iter_mut()
                .zip(scratch.as_chunks::<4>().0)
            {
                let [r, g, b, a] = *src;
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
    if !item.closed || item.fill.is_none() {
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
    for node in &mut item.nodes {
        node.pos = [node.pos[0] + dx, node.pos[1] + dy];
        node.handle_in = [node.handle_in[0] + dx, node.handle_in[1] + dy];
        node.handle_out = [node.handle_out[0] + dx, node.handle_out[1] + dy];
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
    for node in &mut item.nodes {
        node.pos = scale_point_around(node.pos, pivot, sx, sy);
        node.handle_in = scale_point_around(node.handle_in, pivot, sx, sy);
        node.handle_out = scale_point_around(node.handle_out, pivot, sx, sy);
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
    for node in &mut item.nodes {
        node.pos = rotate_point_around(node.pos, pivot, sin, cos);
        node.handle_in = rotate_point_around(node.handle_in, pivot, sin, cos);
        node.handle_out = rotate_point_around(node.handle_out, pivot, sin, cos);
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
}
