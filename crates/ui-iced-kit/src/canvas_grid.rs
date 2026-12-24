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
    if !overlay.iso_grid && !overlay.pixel_grid {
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
    let path = Path::new(|p| {
        lines(rect, zoom, overlay.pixel_grid, overlay.iso_grid, |a, b| {
            p.move_to(point(a));
            p.line_to(point(b));
        })
    });
    let mut frame = Frame::new(renderer, clip.size());
    let mut color = overlay.accent.unwrap_or(iced::Color::BLACK);
    color.a = 0.36;
    frame.stroke(&path, Stroke::default().with_color(color).with_width(1.0));
    renderer.with_layer(clip, |r| {
        r.with_translation(Vector::new(clip.x, clip.y), |r| r.draw_geometry(frame.into_geometry()))
    });
}

#[cfg(test)]
mod tests {
    use super::lines;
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
