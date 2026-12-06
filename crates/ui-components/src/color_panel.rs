//! Pure Tier 2 Top Right-Sidebar Dock Panel (`Color | Swatches`).
//!
//! 0% `painter-core`, 0% `fw-*`, pure props-driven UI component emitting [`UiIntent`].

use egui::{Color32, CornerRadius, Sense, Stroke, StrokeKind, Ui, Vec2};

use crate::button::sharp_icon_button;
use crate::chrome::{
    ColorPickTarget, color_channel_slider, color_cube_picker, fg_bg_swatch_pair, hsv_to_rgb,
    rgb_to_hsv, sharp_menu_selectable_item, sharp_popup_frame, sharp_scrubber, sharp_text_input,
};
use crate::color_picker::parse_picker_hex;
use crate::i18n::Strings;
use crate::icons::PainterIcon;
use crate::intent::UiIntent;
use crate::panel::{PanelTabSpec, dock_panel_with_header_action};
use crate::theme::sharp_palette;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ColorPanelViewMode {
    HueCube,
    RgbSliders,
    HsbSliders,
    CmykSliders,
}

#[derive(Debug, Clone)]
pub struct ColorPanelProps<'a> {
    pub fg_color: [u8; 3],
    pub bg_color: [u8; 3],
    pub custom_swatches: &'a [[u8; 3]],
    pub show_titles: bool,
}

#[derive(Debug)]
pub struct ColorPanelState<'a> {
    pub active_tab: &'a mut usize,
    pub collapsed: &'a mut bool,
    pub view_mode: &'a mut ColorPanelViewMode,
    pub hex_input: &'a mut String,
}

/// Convert sRGB `[0..255]` triplet to `[C, M, Y, K]` percentages `[0..=100]`.
pub fn rgb_to_cmyk(rgb: [u8; 3]) -> [f32; 4] {
    let r = rgb[0] as f32 / 255.0;
    let g = rgb[1] as f32 / 255.0;
    let b = rgb[2] as f32 / 255.0;
    let k = 1.0 - r.max(g).max(b);
    if k >= 0.9999 {
        return [0.0, 0.0, 0.0, 100.0];
    }
    let inv = 1.0 - k;
    let c = ((1.0 - r - k) / inv * 100.0).round().clamp(0.0, 100.0);
    let m = ((1.0 - g - k) / inv * 100.0).round().clamp(0.0, 100.0);
    let y = ((1.0 - b - k) / inv * 100.0).round().clamp(0.0, 100.0);
    [c, m, y, (k * 100.0).round().clamp(0.0, 100.0)]
}

/// Convert `[C, M, Y, K]` percentages `[0..=100]` to sRGB `[0..255]` triplet.
pub fn cmyk_to_rgb(c_pct: f32, m_pct: f32, y_pct: f32, k_pct: f32) -> [u8; 3] {
    let c = (c_pct / 100.0).clamp(0.0, 1.0);
    let m = (m_pct / 100.0).clamp(0.0, 1.0);
    let y = (y_pct / 100.0).clamp(0.0, 1.0);
    let k = (k_pct / 100.0).clamp(0.0, 1.0);
    let r = ((1.0 - c) * (1.0 - k) * 255.0).round().clamp(0.0, 255.0) as u8;
    let g = ((1.0 - m) * (1.0 - k) * 255.0).round().clamp(0.0, 255.0) as u8;
    let b = ((1.0 - y) * (1.0 - k) * 255.0).round().clamp(0.0, 255.0) as u8;
    [r, g, b]
}

struct ChannelSliderSpec {
    label: &'static str,
    value: f32,
    max: f32,
    suffix: &'static str,
    left: Color32,
    right: Color32,
}

fn render_channel_sliders<const N: usize>(
    ui: &mut Ui,
    mut specs: [ChannelSliderSpec; N],
) -> Option<[f32; N]> {
    let mut changed = false;
    for spec in &mut specs {
        changed |= color_channel_slider(
            ui,
            spec.label,
            &mut spec.value,
            spec.max,
            spec.suffix,
            spec.left,
            spec.right,
        );
    }
    changed.then(|| specs.map(|s| s.value))
}

fn render_color_tab_body(
    ui: &mut Ui,
    props: &ColorPanelProps<'_>,
    cur_view: ColorPanelViewMode,
    hex_input: &mut String,
    s: &Strings,
    intents: &mut Vec<UiIntent>,
) {
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        ui.push_id("color_panel_well", |ui| {
            let well = fg_bg_swatch_pair(
                ui,
                "color_panel_well",
                props.fg_color,
                props.bg_color,
                false,
                s.fg_swatch_tip,
                s.bg_swatch_tip,
                s.fg_bg_swap,
                s.fg_bg_reset,
            );
            if well.clicked_fg {
                intents.push(UiIntent::OpenColorPickerTarget { foreground: true });
            } else if well.clicked_bg {
                intents.push(UiIntent::OpenColorPickerTarget { foreground: false });
            } else if well.swapped {
                intents.push(UiIntent::SwapColors);
            } else if well.reset {
                intents.push(UiIntent::ResetColors);
            }
        });

        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 3.0;
            match cur_view {
                ColorPanelViewMode::HueCube => {
                    if let Some(pick) = color_cube_picker(ui, props.fg_color, 86.0) {
                        match pick.target {
                            ColorPickTarget::Foreground => {
                                intents.push(UiIntent::SetFgColor(pick.rgb));
                            }
                            ColorPickTarget::Background => {
                                intents.push(UiIntent::SetBgColor(pick.rgb));
                            }
                        }
                    }
                }
                ColorPanelViewMode::RgbSliders => {
                    let [r, g, b] = props.fg_color;
                    if let Some([nr, ng, nb]) = render_channel_sliders(
                        ui,
                        [
                            ChannelSliderSpec {
                                label: "R",
                                value: r as f32,
                                max: 255.0,
                                suffix: "",
                                left: Color32::from_rgb(0, g, b),
                                right: Color32::from_rgb(255, g, b),
                            },
                            ChannelSliderSpec {
                                label: "G",
                                value: g as f32,
                                max: 255.0,
                                suffix: "",
                                left: Color32::from_rgb(r, 0, b),
                                right: Color32::from_rgb(r, 255, b),
                            },
                            ChannelSliderSpec {
                                label: "B",
                                value: b as f32,
                                max: 255.0,
                                suffix: "",
                                left: Color32::from_rgb(r, g, 0),
                                right: Color32::from_rgb(r, g, 255),
                            },
                        ],
                    ) {
                        intents.push(UiIntent::SetFgColor([nr as u8, ng as u8, nb as u8]));
                    }
                }
                ColorPanelViewMode::HsbSliders => {
                    let (h, sat, val) = rgb_to_hsv(props.fg_color);
                    let pure = hsv_to_rgb(h, 1.0, 1.0);
                    let gray = hsv_to_rgb(h, 0.0, val);
                    let full_s = hsv_to_rgb(h, 1.0, val);
                    let full_v = hsv_to_rgb(h, sat, 1.0);
                    if let Some([h_deg, s_pct, b_pct]) = render_channel_sliders(
                        ui,
                        [
                            ChannelSliderSpec {
                                label: "H",
                                value: (h * 360.0).round(),
                                max: 359.0,
                                suffix: "°",
                                left: Color32::from_rgb(255, 48, 48),
                                right: Color32::from_rgb(pure[0], pure[1], pure[2]),
                            },
                            ChannelSliderSpec {
                                label: "S",
                                value: (sat * 100.0).round(),
                                max: 100.0,
                                suffix: "%",
                                left: Color32::from_rgb(gray[0], gray[1], gray[2]),
                                right: Color32::from_rgb(full_s[0], full_s[1], full_s[2]),
                            },
                            ChannelSliderSpec {
                                label: "B",
                                value: (val * 100.0).round(),
                                max: 100.0,
                                suffix: "%",
                                left: Color32::BLACK,
                                right: Color32::from_rgb(full_v[0], full_v[1], full_v[2]),
                            },
                        ],
                    ) {
                        let rgb = hsv_to_rgb(
                            (h_deg / 360.0).clamp(0.0, 1.0),
                            (s_pct / 100.0).clamp(0.0, 1.0),
                            (b_pct / 100.0).clamp(0.0, 1.0),
                        );
                        intents.push(UiIntent::SetFgColor(rgb));
                    }
                }
                ColorPanelViewMode::CmykSliders => {
                    let [c, m, y, k] = rgb_to_cmyk(props.fg_color);
                    if let Some([nc, nm, ny, nk]) = render_channel_sliders(
                        ui,
                        [
                            ChannelSliderSpec {
                                label: "C",
                                value: c,
                                max: 100.0,
                                suffix: "%",
                                left: Color32::WHITE,
                                right: Color32::from_rgb(0, 180, 230),
                            },
                            ChannelSliderSpec {
                                label: "M",
                                value: m,
                                max: 100.0,
                                suffix: "%",
                                left: Color32::WHITE,
                                right: Color32::from_rgb(230, 0, 140),
                            },
                            ChannelSliderSpec {
                                label: "Y",
                                value: y,
                                max: 100.0,
                                suffix: "%",
                                left: Color32::WHITE,
                                right: Color32::from_rgb(245, 220, 0),
                            },
                            ChannelSliderSpec {
                                label: "K",
                                value: k,
                                max: 100.0,
                                suffix: "%",
                                left: Color32::WHITE,
                                right: Color32::BLACK,
                            },
                        ],
                    ) {
                        intents.push(UiIntent::SetFgColor(cmyk_to_rgb(nc, nm, ny, nk)));
                    }
                }
            }
        });
    });

    ui.add_space(4.0);
    let row_w = ui.available_width();
    let hex_w = 62.0;
    let rgb_w = ((row_w - 14.0 - hex_w - 16.0) / 3.0).clamp(36.0, 58.0);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        ui.label("#");
        let resp = sharp_text_input(ui, hex_input, "RRGGBB", Vec2::new(hex_w, 22.0));
        if resp.changed()
            && let Some(parsed) = parse_picker_hex(hex_input)
        {
            intents.push(UiIntent::SetFgColor(parsed));
        }
        let mut r = props.fg_color[0] as f32;
        let mut g = props.fg_color[1] as f32;
        let mut b = props.fg_color[2] as f32;
        let mut ch = false;
        ch |= sharp_scrubber(ui, "R", &mut r, 0.0..=255.0, "", rgb_w);
        ch |= sharp_scrubber(ui, "G", &mut g, 0.0..=255.0, "", rgb_w);
        ch |= sharp_scrubber(ui, "B", &mut b, 0.0..=255.0, "", rgb_w);
        if ch {
            intents.push(UiIntent::SetFgColor([r as u8, g as u8, b as u8]));
        }
    });
}

fn render_swatches_tab_body(ui: &mut Ui, props: &ColorPanelProps<'_>, intents: &mut Vec<UiIntent>) {
    let p = sharp_palette(ui.ctx());
    let avail_w = ui.available_width().max(20.0);
    let cell = 20.0;
    let gap = 2.0;
    let cols = ((avail_w + gap) / (cell + gap)).floor().max(1.0) as usize;
    let alt_down = ui.ctx().input(|i| i.modifiers.alt);
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing = Vec2::splat(gap);
        for row in props.custom_swatches.chunks(cols) {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing = Vec2::splat(gap);
                for &rgb in row {
                    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(cell), Sense::click());
                    ui.painter().rect_filled(
                        rect,
                        CornerRadius::ZERO,
                        Color32::from_rgb(rgb[0], rgb[1], rgb[2]),
                    );
                    let is_fg = rgb == props.fg_color;
                    let is_bg = rgb == props.bg_color;
                    let stroke_col = if is_fg || resp.hovered() {
                        p.accent
                    } else if is_bg {
                        p.text_primary
                    } else {
                        p.border_strong
                    };
                    ui.painter().rect_stroke(
                        rect,
                        CornerRadius::ZERO,
                        Stroke::new(if is_fg { 1.5 } else { 1.0 }, stroke_col),
                        StrokeKind::Inside,
                    );
                    if resp.secondary_clicked() || (resp.clicked() && alt_down) {
                        intents.push(UiIntent::SetBgColor(rgb));
                    } else if resp.clicked() {
                        intents.push(UiIntent::SetFgColor(rgb));
                    }
                }
            });
        }
    });
}

/// Render the collapsible top dock group (`Color | Swatches`) and emit color intents.
pub fn render_studio_color_panel(
    ui: &mut Ui,
    props: &ColorPanelProps<'_>,
    panel_state: ColorPanelState<'_>,
    s: &Strings,
) -> Vec<UiIntent> {
    let mut intents = Vec::new();
    let color_tabs = [
        PanelTabSpec {
            id: "color",
            label: s.panel_color,
            icon: PainterIcon::Palette,
        },
        PanelTabSpec {
            id: "swatches",
            label: s.panel_swatches,
            icon: PainterIcon::Grid,
        },
    ];
    let cur_color_tab = *panel_state.active_tab;
    let cur_color_view = *panel_state.view_mode;
    let view_mode_ref = panel_state.view_mode;
    let hex_input = panel_state.hex_input;
    let mut add_fg_swatch = false;

    dock_panel_with_header_action(
        ui,
        "panel_color_group",
        &color_tabs,
        panel_state.active_tab,
        panel_state.collapsed,
        props.show_titles,
        |ui| {
            if cur_color_tab == 0 {
                let gear_resp = sharp_icon_button(
                    ui,
                    PainterIcon::Settings,
                    Vec2::splat(22.0),
                    false,
                    s.panel_color,
                );
                egui::Popup::menu(&gear_resp)
                    .frame(sharp_popup_frame(ui.ctx()))
                    .show(|ui| {
                        ui.set_width(164.0);
                        ui.spacing_mut().item_spacing = Vec2::ZERO;
                        for (mode, lbl) in [
                            (ColorPanelViewMode::HueCube, s.color_view_cube),
                            (ColorPanelViewMode::RgbSliders, s.color_view_rgb),
                            (ColorPanelViewMode::HsbSliders, s.color_view_hsb),
                            (ColorPanelViewMode::CmykSliders, s.color_view_cmyk),
                        ] {
                            if sharp_menu_selectable_item(ui, lbl, *view_mode_ref == mode) {
                                *view_mode_ref = mode;
                                ui.close();
                            }
                        }
                    });
            } else if sharp_icon_button(
                ui,
                PainterIcon::Plus,
                Vec2::splat(22.0),
                false,
                s.swatch_add_fg,
            )
            .clicked()
            {
                add_fg_swatch = true;
            }
        },
        |ui, tab_idx| match tab_idx {
            0 => render_color_tab_body(ui, props, cur_color_view, hex_input, s, &mut intents),
            _ => render_swatches_tab_body(ui, props, &mut intents),
        },
    );
    if add_fg_swatch {
        intents.push(UiIntent::AddFgToSwatches);
    }

    intents
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::i18n::{Strings, UiLocale};

    #[test]
    fn color_panel_renders_all_view_modes_and_swatches_in_en_and_vi() {
        let ctx = egui::Context::default();
        let swatches = [[0, 0, 0], [255, 255, 255], [220, 40, 40]];
        for locale in [UiLocale::En, UiLocale::Vi] {
            let s = Strings::for_locale(locale);
            for tab in [0usize, 1usize] {
                for mode in [
                    ColorPanelViewMode::HueCube,
                    ColorPanelViewMode::RgbSliders,
                    ColorPanelViewMode::HsbSliders,
                    ColorPanelViewMode::CmykSliders,
                ] {
                    let mut active_tab = tab;
                    let mut collapsed = false;
                    let mut view_mode = mode;
                    let mut hex_input = "DC2828".to_owned();
                    let props = ColorPanelProps {
                        fg_color: [220, 40, 40],
                        bg_color: [255, 255, 255],
                        custom_swatches: &swatches,
                        show_titles: true,
                    };
                    let mut intents = Vec::new();
                    let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
                        ui.set_max_width(280.0);
                        intents = render_studio_color_panel(
                            ui,
                            &props,
                            ColorPanelState {
                                active_tab: &mut active_tab,
                                collapsed: &mut collapsed,
                                view_mode: &mut view_mode,
                                hex_input: &mut hex_input,
                            },
                            &s,
                        );
                    });
                    assert!(intents.is_empty());
                    out.textures_delta.clear();
                }
            }
        }
    }

    #[test]
    fn cmyk_roundtrip_preserves_primaries_and_black() {
        assert_eq!(rgb_to_cmyk([0, 0, 0]), [0.0, 0.0, 0.0, 100.0]);
        assert_eq!(cmyk_to_rgb(0.0, 0.0, 0.0, 100.0), [0, 0, 0]);
        assert_eq!(cmyk_to_rgb(100.0, 0.0, 0.0, 0.0), [0, 255, 255]);
    }
}
