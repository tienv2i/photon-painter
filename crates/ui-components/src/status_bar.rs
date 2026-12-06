//! Pure Tier 2 Connected Status Bar Component (`StatusBarProps -> Vec<UiIntent>`).
//!
//! 0% `painter-core`, 0% `fw-*`, 100% pure UI props and intents.

use egui::{Align, Layout, RichText, Ui, Vec2};

use crate::button::{ButtonVariant, sharp_button};
use crate::canvas_view::status_zoom_control;
use crate::chrome::{status_bar_strip, toolbar_divider};
use crate::i18n::Strings;
use crate::intent::UiIntent;
use crate::theme::sharp_palette;

#[derive(Debug, Clone)]
pub struct StatusBarDocProps<'a> {
    pub width: u32,
    pub height: u32,
    pub dpi: u32,
    pub color_space_tag: &'a str,
    pub view_zoom_pct: f64,
    pub view_angle_deg: f64,
    pub view_mirrored: bool,
    pub has_active_selection: bool,
}

#[derive(Debug, Clone)]
pub struct StatusBarProps<'a> {
    pub active_doc: Option<StatusBarDocProps<'a>>,
    pub channel_filter_chip: Option<String>,
    pub cursor_canvas_pos: Option<[f32; 2]>,
    pub quick_mask: bool,
    pub show_selection_edges: bool,
    pub status_notice: Option<&'a str>,
    pub desktop_label: &'a str,
    pub effective_scale: f32,
    pub is_dev: bool,
}

/// Render the bottom status strip and emit pure [`UiIntent`] actions.
pub fn render_studio_status_bar(
    ui: &mut Ui,
    props: &StatusBarProps<'_>,
    s: &Strings,
) -> Vec<UiIntent> {
    let mut intents = Vec::new();
    let ctx = ui.ctx().clone();
    status_bar_strip(ui, |ui| {
        let p = sharp_palette(&ctx);
        if let Some(doc) = &props.active_doc {
            let zout = status_zoom_control(ui, doc.view_zoom_pct, s.fit_canvas);
            if let Some(pct) = zout.set_zoom_pct {
                intents.push(UiIntent::SetZoomPct(pct));
            }
            if zout.fit_screen {
                intents.push(UiIntent::ZoomFit);
            }
            if let Some(chip) = &props.channel_filter_chip {
                toolbar_divider(ui);
                if sharp_button(
                    ui,
                    chip,
                    None,
                    ButtonVariant::Primary,
                    Vec2::new(112.0, 18.0),
                )
                .clicked()
                {
                    intents.push(UiIntent::ResetChannelView);
                }
            }
            if doc.view_angle_deg.abs() > 0.05 {
                toolbar_divider(ui);
                ui.label(
                    RichText::new(format!("{:.1}°", doc.view_angle_deg)).color(p.accent_hover),
                );
            }
            if doc.view_mirrored {
                toolbar_divider(ui);
                ui.label(RichText::new("Mirrored").color(p.accent_hover));
            }
            toolbar_divider(ui);
            ui.label(
                RichText::new(format!(
                    "{} × {} px · {} DPI · {}",
                    doc.width, doc.height, doc.dpi, doc.color_space_tag
                ))
                .color(p.text_secondary),
            );
            if let Some(pos) = props.cursor_canvas_pos {
                toolbar_divider(ui);
                ui.label(
                    RichText::new(format!("X: {:.0}  Y: {:.0}", pos[0], pos[1]))
                        .color(p.text_secondary),
                );
            }
            if props.quick_mask {
                toolbar_divider(ui);
                ui.label(RichText::new(s.quick_mask_active).color(p.danger));
            }
            if !props.show_selection_edges && doc.has_active_selection {
                toolbar_divider(ui);
                ui.label(RichText::new(s.sel_edges_hidden).color(p.accent_hover));
            }
            if let Some(notice) = props.status_notice {
                toolbar_divider(ui);
                ui.label(RichText::new(notice).color(p.accent_hover));
            }
        } else {
            ui.label(
                RichText::new(props.status_notice.unwrap_or(s.status_ready))
                    .color(p.text_secondary),
            );
        }

        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let channel = if props.is_dev { "DEV" } else { "PROD" };
            ui.label(
                RichText::new(format!(
                    "{} · {}: {:.0}% · {channel}",
                    props.desktop_label,
                    s.status_scale,
                    props.effective_scale * 100.0
                ))
                .color(p.text_muted),
            );
        });
    });
    intents
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::i18n::UiLocale;

    #[test]
    fn status_bar_renders_cleanly_in_both_locales_and_empty_state() {
        let ctx = egui::Context::default();
        for loc in [UiLocale::En, UiLocale::Vi] {
            let s = Strings::for_locale(loc);
            let props_doc = StatusBarProps {
                active_doc: Some(StatusBarDocProps {
                    width: 1920,
                    height: 1080,
                    dpi: 300,
                    color_space_tag: "RGBA8 · sRGB",
                    view_zoom_pct: 100.0,
                    view_angle_deg: 15.0,
                    view_mirrored: true,
                    has_active_selection: true,
                }),
                channel_filter_chip: Some("Chan: R".to_owned()),
                cursor_canvas_pos: Some([42.0, 84.0]),
                quick_mask: true,
                show_selection_edges: false,
                status_notice: Some("Ready"),
                desktop_label: "Wayland",
                effective_scale: 1.0,
                is_dev: true,
            };
            let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
                let intents = render_studio_status_bar(ui, &props_doc, &s);
                assert!(intents.is_empty());
            });
            out.textures_delta.clear();

            let props_empty = StatusBarProps {
                active_doc: None,
                channel_filter_chip: None,
                cursor_canvas_pos: None,
                quick_mask: false,
                show_selection_edges: true,
                status_notice: None,
                desktop_label: "Wayland",
                effective_scale: 1.0,
                is_dev: false,
            };
            let mut out2 = ctx.run_ui(egui::RawInput::default(), |ui| {
                let intents = render_studio_status_bar(ui, &props_empty, &s);
                assert!(intents.is_empty());
            });
            out2.textures_delta.clear();
        }
    }
}
