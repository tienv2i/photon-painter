//! Static contour curve preview canvas (`L5`).
//!
//! Draws the sampled contour falloff using the shared pure `ui-kit::contour_curve` math.

use iced::widget::canvas::{self, Path, Stroke};
use iced::{Color, Point, Rectangle, Size, Theme};
use photon_painter_ui_kit::{CONTOUR_CURVE_SAMPLES, contour_curve_points};

use crate::theme::ThemeTokens;

pub(super) const TRIGGER_PREVIEW_W: f32 = 48.0;
pub(super) const TRIGGER_PREVIEW_H: f32 = 20.0;
pub(super) const POPOVER_PREVIEW_H: f32 = 92.0;

pub(super) struct ContourPreviewProgram {
    pub(super) tokens: ThemeTokens,
    pub(super) kind: String,
    pub(super) range: f32,
    pub(super) active: bool,
    pub(super) small: bool,
}

impl<Message> canvas::Program<Message> for ContourPreviewProgram {
    type State = ();

    fn draw(
        &self,
        _state: &Self::State,
        renderer: &iced::Renderer,
        _theme: &Theme,
        bounds: Rectangle,
        _cursor: iced::mouse::Cursor,
    ) -> Vec<canvas::Geometry> {
        let mut frame = canvas::Frame::new(renderer, bounds.size());
        let w = bounds.width;
        let h = bounds.height;
        let pad = if self.small { 2.0 } else { 6.0 };
        let pw = (w - pad * 2.0).max(1.0);
        let ph = (h - pad * 2.0).max(1.0);
        let border = self.tokens.border;
        let grid_col = Color { a: 0.25, ..border };
        let curve_col = if self.active { self.tokens.accent } else { self.tokens.text_muted };

        frame.fill_rectangle(Point::ORIGIN, bounds.size(), self.tokens.background);
        if !self.small {
            for i in 0..=4 {
                let t = i as f32 / 4.0;
                frame.stroke(
                    &Path::line(Point::new(pad + t * pw, pad), Point::new(pad + t * pw, pad + ph)),
                    Stroke::default().with_color(grid_col).with_width(1.0),
                );
                frame.stroke(
                    &Path::line(Point::new(pad, pad + t * ph), Point::new(pad + pw, pad + t * ph)),
                    Stroke::default().with_color(grid_col).with_width(1.0),
                );
            }
            // Diagonal reference (unmodulated falloff).
            frame.stroke(
                &Path::line(Point::new(pad, pad + ph), Point::new(pad + pw, pad)),
                Stroke::default().with_color(Color { a: 0.35, ..self.tokens.text_muted }).with_width(1.0),
            );
        }

        let points = contour_curve_points(&self.kind, self.range, CONTOUR_CURVE_SAMPLES);
        let path = Path::new(|builder| {
            for (i, &(x, y)) in points.iter().enumerate() {
                let point = Point::new(pad + x * pw, pad + y * ph);
                if i == 0 {
                    builder.move_to(point);
                } else {
                    builder.line_to(point);
                }
            }
        });
        frame.stroke(&path, Stroke::default().with_color(curve_col).with_width(if self.small { 1.25 } else { 1.75 }));
        frame.stroke(
            &Path::rectangle(Point::new(0.5, 0.5), Size::new(w - 1.0, h - 1.0)),
            Stroke::default().with_color(border).with_width(1.0),
        );
        vec![frame.into_geometry()]
    }
}
