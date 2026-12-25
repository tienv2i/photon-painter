//! High-contrast GPU tool cursor renderer for [`super::InteractiveImageStage`] (`L5`).

use iced::advanced::renderer::{Quad, Renderer as CoreRenderer};
use iced::{Border, Color, Point, Rectangle, Shadow, Size};
use photon_painter_ui_kit::{ToolCursorBadge, ToolCursorGlyph, ToolCursorSpec};

const DARK_OUTLINE: Color = Color { r: 16.0 / 255.0, g: 18.0 / 255.0, b: 24.0 / 255.0, a: 0.88 };
const LIGHT_CORE: Color = Color { r: 1.0, g: 1.0, b: 1.0, a: 0.95 };
const MINI_OFFSET_X: f32 = 11.0;
const MINI_OFFSET_Y: f32 = 11.0;

/// Renders a high-contrast GPU tool cursor (arrow or precision crosshair + mini-glyph + badge)
/// anchored at `center` in stage-local coordinates.
pub(super) fn draw_tool_cursor<Renderer: CoreRenderer>(renderer: &mut Renderer, center: Point, spec: ToolCursorSpec) {
    let cx = center.x.round();
    let cy = center.y.round();
    let badge_anchor = match spec.glyph {
        ToolCursorGlyph::ArrowFilled => {
            draw_pointer_arrow(renderer, cx, cy, DARK_OUTLINE, LIGHT_CORE);
            Point::new(cx + 12.0, cy + 12.0)
        }
        ToolCursorGlyph::ArrowHollow => {
            draw_pointer_arrow(renderer, cx, cy, LIGHT_CORE, DARK_OUTLINE);
            Point::new(cx + 12.0, cy + 12.0)
        }
        ToolCursorGlyph::PrecisionCrosshair => {
            draw_precision_crosshair(renderer, cx, cy);
            Point::new(cx + 9.0, cy + 9.0)
        }
        other => {
            draw_precision_crosshair(renderer, cx, cy);
            let mini = Point::new(cx + MINI_OFFSET_X, cy + MINI_OFFSET_Y);
            draw_mini_glyph(renderer, mini, other);
            Point::new(cx + 19.0, cy + 5.0)
        }
    };
    if spec.badge != ToolCursorBadge::None {
        draw_badge(renderer, badge_anchor, spec.badge);
    }
}

fn fill_rect<Renderer: CoreRenderer>(renderer: &mut Renderer, x: f32, y: f32, w: f32, h: f32, color: Color) {
    renderer.fill_quad(
        Quad {
            bounds: Rectangle::new(Point::new(x, y), Size::new(w, h)),
            border: Border::default(),
            shadow: Shadow::default(),
            snap: true,
        },
        color,
    );
}

fn fill_dot<Renderer: CoreRenderer>(renderer: &mut Renderer, x: f32, y: f32, size: f32, color: Color) {
    let half = size * 0.5;
    renderer.fill_quad(
        Quad {
            bounds: Rectangle::new(Point::new(x - half, y - half), Size::new(size, size)),
            border: Border { color: Color::TRANSPARENT, width: 0.0, radius: half.into() },
            shadow: Shadow::default(),
            snap: false,
        },
        color,
    );
}

fn stroke_ring<Renderer: CoreRenderer>(
    renderer: &mut Renderer,
    cx: f32,
    cy: f32,
    radius: f32,
    width: f32,
    color: Color,
) {
    let d = radius * 2.0;
    renderer.fill_quad(
        Quad {
            bounds: Rectangle::new(Point::new(cx - radius, cy - radius), Size::new(d, d)),
            border: Border { color, width, radius: radius.into() },
            shadow: Shadow::default(),
            snap: false,
        },
        Color::TRANSPARENT,
    );
}

fn stroke_duo_ring<Renderer: CoreRenderer>(renderer: &mut Renderer, cx: f32, cy: f32, radius: f32) {
    stroke_ring(renderer, cx, cy, radius + 0.65, 2.3, DARK_OUTLINE);
    stroke_ring(renderer, cx, cy, radius, 1.0, LIGHT_CORE);
}

fn stroke_seg<Renderer: CoreRenderer>(
    renderer: &mut Renderer,
    a: (f32, f32),
    b: (f32, f32),
    thickness: f32,
    color: Color,
) {
    let dx = b.0 - a.0;
    let dy = b.1 - a.1;
    let len = dx.hypot(dy);
    if len <= 1e-4 {
        fill_dot(renderer, a.0, a.1, thickness, color);
        return;
    }
    let steps = (len * 1.5).ceil().clamp(2.0, 64.0) as usize;
    for i in 0..=steps {
        let t = i as f32 / steps as f32;
        fill_dot(renderer, a.0 + dx * t, a.1 + dy * t, thickness, color);
    }
}

type Seg = ((f32, f32), (f32, f32));

fn stroke_duo_segments<Renderer: CoreRenderer>(renderer: &mut Renderer, origin: Point, segments: &[Seg]) {
    for &(a, b) in segments {
        let p0 = (origin.x + a.0, origin.y + a.1);
        let p1 = (origin.x + b.0, origin.y + b.1);
        stroke_seg(renderer, p0, p1, 2.4, DARK_OUTLINE);
    }
    for &(a, b) in segments {
        let p0 = (origin.x + a.0, origin.y + a.1);
        let p1 = (origin.x + b.0, origin.y + b.1);
        stroke_seg(renderer, p0, p1, 1.1, LIGHT_CORE);
    }
}

fn stroke_duo_arc<Renderer: CoreRenderer>(
    renderer: &mut Renderer,
    center: (f32, f32),
    radii: (f32, f32),
    angles: (f32, f32),
    steps: usize,
) {
    let n = steps.max(4);
    for (thickness, color) in [(2.4, DARK_OUTLINE), (1.1, LIGHT_CORE)] {
        for i in 0..=n {
            let t = i as f32 / n as f32;
            let ang = angles.0 + (angles.1 - angles.0) * t;
            let (s, c) = ang.sin_cos();
            fill_dot(renderer, center.0 + radii.0 * c, center.1 + radii.1 * s, thickness, color);
        }
    }
}

/// Renders a crisp 4-arm precision crosshair with a 2.5 px center gap and 1 px target pip.
fn draw_precision_crosshair<Renderer: CoreRenderer>(renderer: &mut Renderer, cx: f32, cy: f32) {
    let gap = 2.5_f32;
    let arm = 5.5_f32;
    let arms = [
        (cx - gap - arm, cy - 0.5, arm, 1.0),
        (cx + gap, cy - 0.5, arm, 1.0),
        (cx - 0.5, cy - gap - arm, 1.0, arm),
        (cx - 0.5, cy + gap, 1.0, arm),
    ];
    for &(x, y, w, h) in &arms {
        fill_rect(renderer, x - 0.75, y - 0.75, w + 1.5, h + 1.5, DARK_OUTLINE);
    }
    for &(x, y, w, h) in &arms {
        fill_rect(renderer, x, y, w, h, LIGHT_CORE);
    }
    fill_dot(renderer, cx, cy, 2.2, DARK_OUTLINE);
    fill_dot(renderer, cx, cy, 1.0, LIGHT_CORE);
}

/// Renders a classic vector pointer arrow anchored at its tip `(cx, cy)`.
/// `fill` is the interior color (`DARK_OUTLINE` for PathSelect, `LIGHT_CORE` for DirectSelect),
/// `outline` is the contrasting 1 px border color.
fn draw_pointer_arrow<Renderer: CoreRenderer>(renderer: &mut Renderer, cx: f32, cy: f32, fill: Color, outline: Color) {
    // Classic vector arrow scanline spans (row_y, left_x, right_x) for rows 0..=13.
    const SPANS: [(f32, f32, f32); 14] = [
        (0.0, 0.0, 1.0),
        (1.0, 0.0, 2.0),
        (2.0, 0.0, 3.0),
        (3.0, 0.0, 4.0),
        (4.0, 0.0, 5.0),
        (5.0, 0.0, 6.0),
        (6.0, 0.0, 7.0),
        (7.0, 0.0, 8.0),
        (8.0, 0.0, 9.0),
        (9.0, 0.0, 10.0),
        (10.0, 0.0, 4.5),
        (11.0, 0.0, 3.5),
        (12.0, 0.0, 2.5),
        (13.0, 0.0, 1.5),
    ];
    // Contrasting 1 px outer silhouette first.
    for &(ry, lx, rx) in &SPANS {
        fill_rect(renderer, cx + lx - 1.0, cy + ry - 1.0, (rx - lx) + 2.0, 3.0, outline);
    }
    // Crisp interior fill on top.
    for &(ry, lx, rx) in &SPANS {
        fill_rect(renderer, cx + lx, cy + ry, rx - lx, 1.0, fill);
    }
}

fn draw_mini_glyph<Renderer: CoreRenderer>(renderer: &mut Renderer, origin: Point, glyph: ToolCursorGlyph) {
    match glyph {
        ToolCursorGlyph::Eyedropper => draw_mini_eyedropper(renderer, origin),
        ToolCursorGlyph::FillBucket => draw_mini_fill_bucket(renderer, origin),
        ToolCursorGlyph::Gradient => draw_mini_gradient(renderer, origin),
        ToolCursorGlyph::Lasso => draw_mini_lasso(renderer, origin),
        ToolCursorGlyph::Wand => draw_mini_wand(renderer, origin),
        ToolCursorGlyph::Marquee => draw_mini_marquee(renderer, origin),
        ToolCursorGlyph::Crop => draw_mini_crop(renderer, origin),
        ToolCursorGlyph::Pen => draw_mini_pen(renderer, origin),
        ToolCursorGlyph::CurvaturePen => {
            draw_mini_pen(renderer, origin);
            stroke_duo_arc(renderer, (origin.x + 3.2, origin.y - 0.5), (2.2, 2.8), (-1.2, 1.2), 8);
        }
        ToolCursorGlyph::ConvertPoint => {
            stroke_duo_segments(renderer, origin, &[((-3.2, 2.8), (0.0, -3.0)), ((0.0, -3.0), (3.2, 2.8))]);
        }
        ToolCursorGlyph::AddAnchor => {
            draw_mini_pen(renderer, origin);
            draw_badge(renderer, Point::new(origin.x + 4.8, origin.y + 4.2), ToolCursorBadge::Plus);
        }
        ToolCursorGlyph::DeleteAnchor => {
            draw_mini_pen(renderer, origin);
            draw_badge(renderer, Point::new(origin.x + 4.8, origin.y + 4.2), ToolCursorBadge::Minus);
        }
        ToolCursorGlyph::Width => draw_mini_width(renderer, origin),
        ToolCursorGlyph::CloneTarget => draw_mini_clone_target(renderer, origin),
        ToolCursorGlyph::RotateView => draw_mini_rotate_view(renderer, origin),
        ToolCursorGlyph::PrecisionCrosshair | ToolCursorGlyph::ArrowFilled | ToolCursorGlyph::ArrowHollow => {}
    }
}

fn draw_mini_eyedropper<Renderer: CoreRenderer>(renderer: &mut Renderer, origin: Point) {
    stroke_duo_segments(renderer, origin, &[((-3.5, 3.5), (1.8, -1.8)), ((-0.6, -2.6), (2.6, 0.6))]);
    fill_dot(renderer, origin.x + 2.8, origin.y - 2.8, 3.6, DARK_OUTLINE);
    fill_dot(renderer, origin.x + 2.8, origin.y - 2.8, 1.8, LIGHT_CORE);
}

fn draw_mini_fill_bucket<Renderer: CoreRenderer>(renderer: &mut Renderer, origin: Point) {
    stroke_duo_segments(
        renderer,
        origin,
        &[
            ((-3.5, 0.0), (-0.5, -3.2)),
            ((-0.5, -3.2), (2.8, 0.0)),
            ((2.8, 0.0), (-0.2, 3.2)),
            ((-0.2, 3.2), (-3.5, 0.0)),
            ((3.6, 0.6), (3.6, 3.4)),
        ],
    );
}

fn draw_mini_gradient<Renderer: CoreRenderer>(renderer: &mut Renderer, origin: Point) {
    let x = origin.x - 4.0;
    let y = origin.y - 2.5;
    fill_rect(renderer, x - 1.0, y - 1.0, 10.0, 7.0, DARK_OUTLINE);
    fill_rect(renderer, x, y, 4.0, 5.0, DARK_OUTLINE);
    fill_rect(renderer, x + 4.0, y, 4.0, 5.0, LIGHT_CORE);
    renderer.fill_quad(
        Quad {
            bounds: Rectangle::new(Point::new(x, y), Size::new(8.0, 5.0)),
            border: Border { color: LIGHT_CORE, width: 1.0, radius: 0.0.into() },
            shadow: Shadow::default(),
            snap: true,
        },
        Color::TRANSPARENT,
    );
}

fn draw_mini_lasso<Renderer: CoreRenderer>(renderer: &mut Renderer, origin: Point) {
    stroke_duo_arc(renderer, (origin.x, origin.y - 0.5), (3.8, 2.5), (0.0, std::f32::consts::TAU), 18);
    stroke_duo_segments(renderer, origin, &[((-0.8, 2.0), (-2.4, 4.6))]);
}

fn draw_mini_wand<Renderer: CoreRenderer>(renderer: &mut Renderer, origin: Point) {
    stroke_duo_segments(
        renderer,
        origin,
        &[((-3.5, 3.5), (1.5, -1.5)), ((2.2, -4.2), (2.2, -0.4)), ((0.3, -2.3), (4.1, -2.3))],
    );
}

fn draw_mini_marquee<Renderer: CoreRenderer>(renderer: &mut Renderer, origin: Point) {
    stroke_duo_segments(
        renderer,
        origin,
        &[
            ((-3.5, -3.0), (-1.2, -3.0)),
            ((1.2, -3.0), (3.5, -3.0)),
            ((-3.5, 3.0), (-1.2, 3.0)),
            ((1.2, 3.0), (3.5, 3.0)),
            ((-3.5, -3.0), (-3.5, -1.0)),
            ((-3.5, 1.0), (-3.5, 3.0)),
            ((3.5, -3.0), (3.5, -1.0)),
            ((3.5, 1.0), (3.5, 3.0)),
        ],
    );
}

fn draw_mini_crop<Renderer: CoreRenderer>(renderer: &mut Renderer, origin: Point) {
    stroke_duo_segments(
        renderer,
        origin,
        &[
            ((-2.2, -4.0), (-2.2, 2.2)),
            ((-2.2, 2.2), (4.0, 2.2)),
            ((-4.0, -2.2), (2.2, -2.2)),
            ((2.2, -2.2), (2.2, 4.0)),
        ],
    );
}

fn draw_mini_pen<Renderer: CoreRenderer>(renderer: &mut Renderer, origin: Point) {
    stroke_duo_segments(
        renderer,
        origin,
        &[
            ((-3.5, -3.5), (1.4, -1.8)),
            ((1.4, -1.8), (3.4, 3.4)),
            ((3.4, 3.4), (-1.8, 1.4)),
            ((-1.8, 1.4), (-3.5, -3.5)),
            ((-3.5, -3.5), (0.2, 0.2)),
        ],
    );
}

fn draw_mini_width<Renderer: CoreRenderer>(renderer: &mut Renderer, origin: Point) {
    stroke_duo_segments(
        renderer,
        origin,
        &[((0.0, -3.8), (0.0, 3.8)), ((-3.6, 0.0), (3.6, 0.0)), ((-3.6, -1.5), (-3.6, 1.5)), ((3.6, -1.5), (3.6, 1.5))],
    );
}

fn draw_mini_clone_target<Renderer: CoreRenderer>(renderer: &mut Renderer, origin: Point) {
    stroke_duo_ring(renderer, origin.x, origin.y, 3.2);
    stroke_duo_segments(
        renderer,
        origin,
        &[((-4.6, 0.0), (-2.6, 0.0)), ((2.6, 0.0), (4.6, 0.0)), ((0.0, -4.6), (0.0, -2.6)), ((0.0, 2.6), (0.0, 4.6))],
    );
}

fn draw_mini_rotate_view<Renderer: CoreRenderer>(renderer: &mut Renderer, origin: Point) {
    stroke_duo_arc(renderer, (origin.x, origin.y), (3.4, 3.4), (-0.4, 4.4), 16);
    stroke_duo_segments(renderer, origin, &[((2.8, -1.5), (4.2, -3.2)), ((2.8, -1.5), (1.2, -2.5))]);
}

/// Renders a crisp contextual micro-badge (`+`, `−`, `×`, `○`, `*`, `∧`, `□`, `⌒`) at `origin`.
fn draw_badge<Renderer: CoreRenderer>(renderer: &mut Renderer, origin: Point, badge: ToolCursorBadge) {
    match badge {
        ToolCursorBadge::None => {}
        ToolCursorBadge::Plus => {
            stroke_duo_segments(renderer, origin, &[((-2.8, 0.0), (2.8, 0.0)), ((0.0, -2.8), (0.0, 2.8))]);
        }
        ToolCursorBadge::Minus => {
            stroke_duo_segments(renderer, origin, &[((-2.8, 0.0), (2.8, 0.0))]);
        }
        ToolCursorBadge::Multiply => {
            stroke_duo_segments(renderer, origin, &[((-2.4, -2.4), (2.4, 2.4)), ((2.4, -2.4), (-2.4, 2.4))]);
        }
        ToolCursorBadge::CloseLoop => {
            stroke_duo_ring(renderer, origin.x, origin.y, 2.7);
        }
        ToolCursorBadge::NewPath => {
            stroke_duo_segments(
                renderer,
                origin,
                &[((0.0, -2.8), (0.0, 2.8)), ((-2.4, -1.4), (2.4, 1.4)), ((2.4, -1.4), (-2.4, 1.4))],
            );
        }
        ToolCursorBadge::Cusp => {
            stroke_duo_segments(renderer, origin, &[((-2.8, 2.2), (0.0, -2.4)), ((0.0, -2.4), (2.8, 2.2))]);
        }
        ToolCursorBadge::Node => {
            let x = origin.x - 2.5;
            let y = origin.y - 2.5;
            fill_rect(renderer, x - 0.8, y - 0.8, 6.6, 6.6, DARK_OUTLINE);
            renderer.fill_quad(
                Quad {
                    bounds: Rectangle::new(Point::new(x, y), Size::new(5.0, 5.0)),
                    border: Border { color: LIGHT_CORE, width: 1.2, radius: 0.0.into() },
                    shadow: Shadow::default(),
                    snap: true,
                },
                Color::TRANSPARENT,
            );
        }
        ToolCursorBadge::Segment => {
            stroke_duo_arc(
                renderer,
                (origin.x, origin.y + 1.8),
                (3.2, 3.2),
                (std::f32::consts::PI + 0.45, std::f32::consts::TAU - 0.45),
                10,
            );
        }
    }
}
