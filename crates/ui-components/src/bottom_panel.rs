//! Pure Tier 2 Bottom Right-Sidebar Dock Panel (`Properties | Info | History`).
//!
//! 0% `painter-core`, 0% `fw-*`, pure props-driven UI component.

use egui::Ui;

use crate::i18n::Strings;
use crate::icons::PainterIcon;
use crate::new_document::format_bytes_human;
use crate::panel::{PanelTabSpec, dock_panel};

#[derive(Debug, Clone)]
pub struct BottomDocInfo<'a> {
    pub title: &'a str,
    pub width: u32,
    pub height: u32,
    pub dpi: u32,
    pub color_space_tag: String,
    pub color_profile_label: &'a str,
    pub estimated_layer_bytes: u64,
}

#[derive(Debug, Clone)]
pub struct BottomPanelProps<'a> {
    pub active_doc: Option<BottomDocInfo<'a>>,
    pub fg_color: [u8; 3],
    pub bg_color: [u8; 3],
    pub cursor_pos: Option<[f32; 2]>,
    pub history_entries: &'a [String],
    pub show_titles: bool,
}

/// Render the collapsible bottom dock group (`Properties | Info | History`) and return its measured height.
pub fn render_studio_bottom_panel(
    ui: &mut Ui,
    props: &BottomPanelProps<'_>,
    active_tab: &mut usize,
    collapsed: &mut bool,
    s: &Strings,
) -> f32 {
    let tabs = [
        PanelTabSpec {
            id: "props",
            label: s.panel_properties,
            icon: PainterIcon::Sliders,
        },
        PanelTabSpec {
            id: "info",
            label: s.panel_info,
            icon: PainterIcon::Info,
        },
        PanelTabSpec {
            id: "history",
            label: s.panel_history,
            icon: PainterIcon::History,
        },
    ];
    dock_panel(
        ui,
        "panel_bottom_group",
        &tabs,
        active_tab,
        collapsed,
        props.show_titles,
        |ui, tab_idx| match tab_idx {
            0 => {
                if let Some(doc) = &props.active_doc {
                    ui.label(format!("Document: {}", doc.title));
                    ui.label(format!("Size: {} × {} px", doc.width, doc.height));
                    ui.label(format!(
                        "{} DPI · {} · {}",
                        doc.dpi, doc.color_space_tag, doc.color_profile_label
                    ));
                    ui.label(format!(
                        "RAM: {}{}",
                        format_bytes_human(doc.estimated_layer_bytes),
                        s.new_doc_per_layer
                    ));
                } else {
                    ui.label(s.home_tab);
                }
            }
            1 => {
                if let Some(doc) = &props.active_doc {
                    ui.label(format!(
                        "{} × {} px ({} DPI)",
                        doc.width, doc.height, doc.dpi
                    ));
                }
                ui.label(format!(
                    "FG: #{:02X}{:02X}{:02X}   BG: #{:02X}{:02X}{:02X}",
                    props.fg_color[0],
                    props.fg_color[1],
                    props.fg_color[2],
                    props.bg_color[0],
                    props.bg_color[1],
                    props.bg_color[2]
                ));
                if let Some(pos) = props.cursor_pos {
                    ui.label(format!("{}: {:.0}, {:.0}", s.status_cursor, pos[0], pos[1]));
                }
            }
            _ => {
                for entry in props.history_entries.iter().rev().take(10) {
                    ui.label(entry);
                }
            }
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::i18n::UiLocale;

    #[test]
    fn bottom_panel_renders_all_tabs_cleanly() {
        let ctx = egui::Context::default();
        let hist = vec!["New Document".to_owned(), "Brush Stroke".to_owned()];
        let props = BottomPanelProps {
            active_doc: Some(BottomDocInfo {
                title: "Canvas 1",
                width: 1920,
                height: 1080,
                dpi: 72,
                color_space_tag: "RGBA8".to_owned(),
                color_profile_label: "sRGB",
                estimated_layer_bytes: 8_294_400,
            }),
            fg_color: [240, 20, 40],
            bg_color: [255, 255, 255],
            cursor_pos: Some([120.0, 240.0]),
            history_entries: &hist,
            show_titles: true,
        };
        for tab in 0..3 {
            let mut active_tab = tab;
            let mut collapsed = false;
            for loc in [UiLocale::En, UiLocale::Vi] {
                let s = Strings::for_locale(loc);
                let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
                    let h =
                        render_studio_bottom_panel(ui, &props, &mut active_tab, &mut collapsed, &s);
                    assert!(h > 0.0);
                });
                out.textures_delta.clear();
            }
        }
    }
}
