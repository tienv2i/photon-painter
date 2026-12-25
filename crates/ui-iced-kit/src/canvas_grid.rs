//! Viewport-bounded grid lines in document coordinates, batched into one mesh.
use crate::image_stage::{ImageStage, StageOverlay, UvMap};
use iced::advanced::{Renderer as _, graphics::geometry::Renderer as _};
use iced::widget::canvas::{Frame, Path, Stroke};
use iced::{Point, Rectangle, Vector};

/// Chooses a power-of-two document-pixel stride so grid lines stay legible on screen
/// (about `8` logical px apart) at any zoom, converging to a true 1px pixel grid at 800%.
fn pixel_grid_step(zoom: f32) -> i32 {
    let mut step = 1_u32;
    while (step as f32) * zoom < 8.0 && step < 4096 {
        step *= 2;
    }
    step as i32
}

fn lines(
    [left, top, right, bottom]: [f32; 4],
    zoom: f32,
    pixel: bool,
    iso: bool,
    mut line: impl FnMut([f32; 2], [f32; 2]),
) {
    if right <= left || bottom <= top || zoom <= 0.0 {
        return;
    }
    if pixel {
        let step = f32::from(pixel_grid_step(zoom) as u16);
        let x_start = (left / step).ceil() as i32;
        let x_end = (right / step).floor() as i32;
        for i in x_start..=x_end {
            let x = i as f32 * step;
            line([x, top], [x, bottom]);
        }
        let y_start = (top / step).ceil() as i32;
        let y_end = (bottom / step).floor() as i32;
        for i in y_start..=y_end {
            let y = i as f32 * step;
            line([left, y], [right, y]);
        }
    }
    if !iso {
        return;
    }
    // Vertical axes and two 30 degree families meet at every other intersection.
    let slope = 1.0 / 3.0_f32.sqrt();
    let step = 32.0 * 2.0_f32.powf((0.5 / zoom).log2().ceil().max(0.0));
    for i in (left / step).ceil() as i32..=(right / step).floor() as i32 {
        let x = i as f32 * step;
        line([x, top], [x, bottom]);
    }
    let pitch = step * slope * 2.0;
    for k in [-slope, slope] {
        let low = top - (k * left).max(k * right);
        let high = bottom - (k * left).min(k * right);
        for i in (low / pitch).ceil() as i32..=(high / pitch).floor() as i32 {
            let b = i as f32 * pitch;
            let x0 = (top - b) / k;
            let x1 = (bottom - b) / k;
            let a = left.max(x0.min(x1));
            let z = right.min(x0.max(x1));
            if z > a {
                line([a, k * a + b], [z, k * z + b]);
            }
        }
    }
}

fn custom_grid_lines(
    [left, top, right, bottom]: [f32; 4],
    [doc_w, doc_h]: [f32; 2],
    [cols, rows]: [u16; 2],
    subdivisions: u8,
    mut major: impl FnMut([f32; 2], [f32; 2]),
    mut minor: impl FnMut([f32; 2], [f32; 2]),
) {
    if right <= left || bottom <= top || doc_w <= 0.0 || doc_h <= 0.0 {
        return;
    }
    let c = cols.clamp(1, 128);
    let r = rows.clamp(1, 128);
    let sub = subdivisions.clamp(1, 8);
    let total_x = u32::from(c) * u32::from(sub);
    for i in 0..=total_x {
        let x = doc_w * (i as f32) / (total_x as f32);
        if x < left - 0.5 || x > right + 0.5 {
            continue;
        }
        if i % u32::from(sub) == 0 {
            major([x, top], [x, bottom]);
        } else {
            minor([x, top], [x, bottom]);
        }
    }
    let total_y = u32::from(r) * u32::from(sub);
    for j in 0..=total_y {
        let y = doc_h * (j as f32) / (total_y as f32);
        if y < top - 0.5 || y > bottom + 0.5 {
            continue;
        }
        if j % u32::from(sub) == 0 {
            major([left, y], [right, y]);
        } else {
            minor([left, y], [right, y]);
        }
    }
}

pub(crate) fn draw(
    renderer: &mut iced::Renderer,
    stage: &ImageStage,
    overlay: &StageOverlay,
    bounds: Rectangle,
    clip: Rectangle,
) {
    let w = overlay.doc_width.max(1) as f32;
    let h = overlay.doc_height.max(1) as f32;
    let zoom = stage.draw_w / w;
    if !overlay.iso_grid && !overlay.pixel_grid && !overlay.custom_grid {
        return;
    }
    let m = UvMap::new(stage, bounds);
    let mut rect = [w, h, 0.0, 0.0];
    for x in [clip.x, clip.x + clip.width] {
        for y in [clip.y, clip.y + clip.height] {
            let dx = x - m.cx;
            let dy = y - m.cy;
            let u = (dx * m.cos + dy * m.sin) / zoom * if m.mirror_h { -1.0 } else { 1.0 } + w * 0.5;
            let v = (dy * m.cos - dx * m.sin) * h / m.draw_h + h * 0.5;
            rect = [rect[0].min(u.max(0.0)), rect[1].min(v.max(0.0)), rect[2].max(u.min(w)), rect[3].max(v.min(h))];
        }
    }
    let point = |[x, y]: [f32; 2]| {
        let (x, y) = m.map([x / w, y / h]);
        Point::new(x - clip.x, y - clip.y)
    };
    let mut frame = Frame::new(renderer, clip.size());
    let mut color = overlay.accent.unwrap_or(iced::Color::BLACK);
    if overlay.pixel_grid || overlay.iso_grid {
        let path = Path::new(|p| {
            lines(rect, zoom, overlay.pixel_grid, overlay.iso_grid, |a, b| {
                p.move_to(point(a));
                p.line_to(point(b));
            })
        });
        color.a = 0.36;
        frame.stroke(&path, Stroke::default().with_color(color).with_width(1.0));
    }
    if overlay.custom_grid {
        let mut minor_segs = Vec::new();
        let major_path = Path::new(|p| {
            custom_grid_lines(
                rect,
                [w, h],
                [overlay.grid_cols, overlay.grid_rows],
                overlay.grid_subdivisions,
                |a, b| {
                    p.move_to(point(a));
                    p.line_to(point(b));
                },
                |a, b| minor_segs.push((a, b)),
            );
        });
        if !minor_segs.is_empty() {
            let minor_path = Path::new(|p| {
                for (a, b) in minor_segs {
                    p.move_to(point(a));
                    p.line_to(point(b));
                }
            });
            color.a = 0.16;
            frame.stroke(&minor_path, Stroke::default().with_color(color).with_width(1.0));
        }
        color.a = 0.36;
        frame.stroke(&major_path, Stroke::default().with_color(color).with_width(1.0));
    }
    renderer.with_layer(clip, |r| {
        r.with_translation(Vector::new(clip.x, clip.y), |r| r.draw_geometry(frame.into_geometry()))
    });
}

#[cfg(test)]
mod tests {
    use super::{custom_grid_lines, lines};
    #[test]
    fn custom_grid_emits_major_and_subdivision_lines() {
        let (mut major, mut minor) = (0usize, 0usize);
        custom_grid_lines([0.0, 0.0, 200.0, 100.0], [200.0, 100.0], [4, 2], 2, |_, _| major += 1, |_, _| minor += 1);
        assert_eq!(major, 8, "4 cols (5 vertical) + 2 rows (3 horizontal) = 8 major lines");
        assert_eq!(minor, 6, "4 vertical + 2 horizontal subdivision midlines = 6 minor lines");
    }

    #[test]
    fn pixel_grid_independent_of_zoom_and_iso_clipping() {
        let mut count = 0;
        let rect = [0.0, 0.0, 64.0, 64.0];
        lines(rect, 1.0, true, false, |_, _| count += 1);
        assert!(count > 0, "pixel grid must be visible at 100% zoom");
        assert_eq!(count, 18, "adaptive 8px grid at 100%: 9 vertical + 9 horizontal lines");
        count = 0;
        lines(rect, 8.0, true, false, |_, _| count += 1);
        assert_eq!(count, 130, "true 1px pixel grid at 800%");
        count = 0;
        lines(rect, 0.25, true, false, |_, _| count += 1);
        assert!(count > 0 && count < 18, "low zoom coarsens grid density instead of flooding lines");
        count = 0;
        lines(rect, 1.0, false, false, |_, _| count += 1);
        assert_eq!(count, 0);
        let clip_rect = [20000.0, 40.0, 20064.0, 104.0];
        lines(clip_rect, 1.0, false, true, |a, b| {
            count += 1;
            for [x, y] in [a, b] {
                assert!((20000.0..=20064.0).contains(&x) && (39.99..=104.01).contains(&y));
            }
        });
        assert!(count > 0);
    }
}
