//! Sharp Studio size binding, 3×3 anchor grid, presets, background color selector,
//! and Crop / Free-Transform canvas overlay helpers.
//!
//! Pure Tier 2 UI primitives (`0%` `fw-*`, `0%` `painter-core`, `CornerRadius::ZERO`).

use egui::{Color32, CornerRadius, Painter, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, Vec2};

use crate::button::{sharp_icon_button, sharp_segmented_control};
use crate::canvas_view::CanvasViewTransform;
use crate::chrome::{sharp_dropdown, sharp_dropdown_tipped, sharp_popup_frame};
use crate::dialog::setting_row;
use crate::i18n::Strings;
use crate::icons::{PainterIcon, paint_svg_icon};
use crate::theme::sharp_palette;

const MAX_PIXEL_DIM: f32 = 32_768.0;
const PRESET_GRID: u32 = 64;

/// Display unit for a pixel dimension.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum SizeUnit {
    #[default]
    Px,
    Pt,
    In,
    Cm,
    Mm,
}

impl SizeUnit {
    pub const ALL: [Self; 5] = [Self::Px, Self::Pt, Self::In, Self::Cm, Self::Mm];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Px => "px",
            Self::Pt => "pt",
            Self::In => "in",
            Self::Cm => "cm",
            Self::Mm => "mm",
        }
    }

    /// Pixels covered by one unit at the given `dpi`.
    pub fn pixels_per_unit(self, dpi: f32) -> f32 {
        let dpi = dpi.max(1.0);
        match self {
            Self::Px | Self::Pt => 1.0,
            Self::In => dpi,
            Self::Cm => dpi / 2.54,
            Self::Mm => dpi / 25.4,
        }
    }

    pub fn to_pixels(self, val: f32, dpi: f32) -> f32 {
        val * self.pixels_per_unit(dpi)
    }

    pub fn from_pixels(self, px: f32, dpi: f32) -> f32 {
        px / self.pixels_per_unit(dpi)
    }

    pub const fn decimals(self) -> usize {
        match self {
            Self::Px | Self::Pt => 0,
            Self::In | Self::Cm | Self::Mm => 2,
        }
    }
}

/// Bindable fields in a 2-of-3 Width / Height / Ratio constraint group.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SizeField {
    Width,
    Height,
    Ratio,
}

/// Parse free-text aspect ratios such as `"16:9"`, `"1/2"`, `"4 ÷ 3"`, `"1.5"`, `"0.75"`.
/// Returns `None` for non-positive, non-finite, or malformed inputs.
pub fn parse_ratio_text(s: &str) -> Option<f32> {
    let normalized = s.trim().replace('÷', "/").replace(['：', 'x', '×'], ":");
    if normalized.is_empty() {
        return None;
    }
    let val = if let Some((a, b)) = normalized
        .split_once(':')
        .or_else(|| normalized.split_once('/'))
    {
        let num: f32 = a.trim().parse().ok()?;
        let den: f32 = b.trim().parse().ok()?;
        if !num.is_finite() || !den.is_finite() || num <= 0.0 || den <= 0.0 {
            return None;
        }
        num / den
    } else {
        normalized.parse::<f32>().ok()?
    };
    (val.is_finite() && val > 0.0).then_some(val)
}

/// Format an aspect ratio, recognizing common ratios (`1:1`, `4:3`, `3:2`, `16:9`, `9:16`,
/// `4:5`, `2:3`, `3:4`, etc.) and falling back to 3 decimal places.
pub fn format_ratio(r: f32) -> String {
    if !r.is_finite() || r <= 0.0 {
        return "1:1".to_owned();
    }
    const COMMON: &[(&str, f32)] = &[
        ("1:1", 1.0),
        ("4:3", 4.0 / 3.0),
        ("3:2", 3.0 / 2.0),
        ("16:9", 16.0 / 9.0),
        ("9:16", 9.0 / 16.0),
        ("4:5", 4.0 / 5.0),
        ("2:3", 2.0 / 3.0),
        ("3:4", 3.0 / 4.0),
        ("5:4", 5.0 / 4.0),
        ("21:9", 21.0 / 9.0),
        ("2:1", 2.0),
        ("1:2", 0.5),
    ];
    for &(lbl, target) in COMMON {
        if (r - target).abs() < 1e-3 {
            return lbl.to_owned();
        }
    }
    format!("{r:.3}")
}

fn format_unit_value(unit: SizeUnit, val: f32) -> String {
    if unit.decimals() == 0 {
        format!("{}", val.round() as i64)
    } else {
        format!("{val:.prec$}", prec = unit.decimals())
    }
}

/// Editable **Width / Height / Ratio** binding state with a classic 2-of-3 lock invariant.
#[derive(Debug, Clone, PartialEq)]
pub struct SizeBinding {
    pub width_px: f32,
    pub height_px: f32,
    pub ratio: f32,
    pub width_unit: SizeUnit,
    pub height_unit: SizeUnit,
    pub dpi: f32,
    pub locked: Vec<SizeField>,
    pub width_text: String,
    pub height_text: String,
    pub ratio_text: String,
    pub ratio_invalid: bool,
}

impl SizeBinding {
    pub fn new(width: u32, height: u32, dpi: u32, lock_ratio: bool) -> Self {
        let width_px = width.max(1) as f32;
        let height_px = height.max(1) as f32;
        let ratio = width_px / height_px;
        let dpi_f = dpi.max(1) as f32;
        let locked = if lock_ratio {
            vec![SizeField::Ratio]
        } else {
            Vec::new()
        };
        Self {
            width_px,
            height_px,
            ratio,
            width_unit: SizeUnit::Px,
            height_unit: SizeUnit::Px,
            dpi: dpi_f,
            locked,
            width_text: format_unit_value(SizeUnit::Px, width_px),
            height_text: format_unit_value(SizeUnit::Px, height_px),
            ratio_text: format_ratio(ratio),
            ratio_invalid: false,
        }
    }

    pub fn pixel_size(&self) -> [u32; 2] {
        [
            self.width_px.round().clamp(1.0, MAX_PIXEL_DIM) as u32,
            self.height_px.round().clamp(1.0, MAX_PIXEL_DIM) as u32,
        ]
    }

    pub fn set_pixels(&mut self, w: u32, h: u32) {
        self.width_px = w.max(1) as f32;
        self.height_px = h.max(1) as f32;
        self.ratio = self.width_px / self.height_px;
        self.sync_width_text();
        self.sync_height_text();
        self.ratio_text = format_ratio(self.ratio);
        self.ratio_invalid = false;
    }

    /// Update pixel dimensions while preserving an explicitly locked aspect ratio if requested.
    pub fn set_pixels_preserving_ratio(&mut self, w: u32, h: u32, update_ratio: bool) {
        self.width_px = w.max(1) as f32;
        self.height_px = h.max(1) as f32;
        self.sync_width_text();
        self.sync_height_text();
        if update_ratio {
            self.ratio = self.width_px / self.height_px;
            self.ratio_text = format_ratio(self.ratio);
        }
        self.ratio_invalid = false;
    }

    pub fn set_ratio(&mut self, r: f32) {
        if !r.is_finite() || r <= 0.0 {
            return;
        }
        self.ratio = r;
        self.ratio_text = format_ratio(r);
        self.ratio_invalid = false;
        self.derive_from(SizeField::Ratio);
    }

    pub fn is_locked(&self, f: SizeField) -> bool {
        self.locked.contains(&f)
    }

    /// Toggle lock on `f`. At most 2 locks are held; locking a 3rd unlocks the oldest one.
    pub fn toggle_lock(&mut self, f: SizeField) {
        if let Some(pos) = self.locked.iter().position(|&x| x == f) {
            self.locked.remove(pos);
        } else {
            if self.locked.len() >= 2 {
                self.locked.remove(0);
            }
            self.locked.push(f);
        }
    }

    /// Display value of `field` in its own unit (`None` for `Ratio`).
    pub fn display_value(&self, field: SizeField) -> Option<f32> {
        match field {
            SizeField::Width => Some(self.width_unit.from_pixels(self.width_px, self.dpi)),
            SizeField::Height => Some(self.height_unit.from_pixels(self.height_px, self.dpi)),
            SizeField::Ratio => None,
        }
    }

    /// Set a field in its display unit (or ratio value) and derive dependent unlocked fields.
    pub fn set_field_value(&mut self, field: SizeField, val: f32) {
        if !val.is_finite() || val <= 0.0 {
            return;
        }
        match field {
            SizeField::Width => {
                self.width_px = self
                    .width_unit
                    .to_pixels(val, self.dpi)
                    .round()
                    .clamp(1.0, MAX_PIXEL_DIM);
            }
            SizeField::Height => {
                self.height_px = self
                    .height_unit
                    .to_pixels(val, self.dpi)
                    .round()
                    .clamp(1.0, MAX_PIXEL_DIM);
            }
            SizeField::Ratio => {
                self.ratio = val;
                self.ratio_text = format_ratio(val);
                self.ratio_invalid = false;
            }
        }
        self.derive_from(field);
    }

    fn derive_from(&mut self, edited: SizeField) {
        match edited {
            SizeField::Width => {
                if self.is_locked(SizeField::Ratio) {
                    self.height_px = (self.width_px / self.ratio.max(1e-6))
                        .round()
                        .clamp(1.0, MAX_PIXEL_DIM);
                } else {
                    self.ratio = self.width_px / self.height_px.max(1.0);
                    self.ratio_text = format_ratio(self.ratio);
                }
            }
            SizeField::Height => {
                if self.is_locked(SizeField::Ratio) {
                    self.width_px = (self.height_px * self.ratio.max(1e-6))
                        .round()
                        .clamp(1.0, MAX_PIXEL_DIM);
                } else {
                    self.ratio = self.width_px / self.height_px.max(1.0);
                    self.ratio_text = format_ratio(self.ratio);
                }
            }
            SizeField::Ratio => {
                if self.is_locked(SizeField::Height) && !self.is_locked(SizeField::Width) {
                    self.width_px = (self.height_px * self.ratio.max(1e-6))
                        .round()
                        .clamp(1.0, MAX_PIXEL_DIM);
                } else {
                    self.height_px = (self.width_px / self.ratio.max(1e-6))
                        .round()
                        .clamp(1.0, MAX_PIXEL_DIM);
                }
            }
        }
        if edited != SizeField::Width {
            self.sync_width_text();
        }
        if edited != SizeField::Height {
            self.sync_height_text();
        }
    }

    fn sync_width_text(&mut self) {
        self.width_text = format_unit_value(
            self.width_unit,
            self.width_unit.from_pixels(self.width_px, self.dpi),
        );
    }

    fn sync_height_text(&mut self) {
        self.height_text = format_unit_value(
            self.height_unit,
            self.height_unit.from_pixels(self.height_px, self.dpi),
        );
    }
}

/// Render 3 sharp Width / Height / Ratio rows with unit dropdowns and lock toggles.
/// Returns `true` if `binding.pixel_size()` changed this frame.
pub fn width_height_ratio_ui(
    ui: &mut Ui,
    binding: &mut SizeBinding,
    width_lbl: &str,
    height_lbl: &str,
    ratio_lbl: &str,
) -> bool {
    let before = binding.pixel_size();
    let ratio_edit_id = ui.make_persistent_id("size_ui_ratio_edit");
    let ratio_focused = ui.ctx().memory(|m| m.has_focus(ratio_edit_id));
    if !binding.ratio_invalid && !ratio_focused {
        let expected = format_ratio(binding.ratio);
        if binding.ratio_text != expected {
            binding.ratio_text = expected;
        }
    }

    dim_row(ui, binding, SizeField::Width, width_lbl);
    ui.add_space(4.0);
    dim_row(ui, binding, SizeField::Height, height_lbl);
    ui.add_space(4.0);
    ratio_row(ui, binding, ratio_lbl, ratio_edit_id);

    binding.pixel_size() != before
}

fn dim_row(ui: &mut Ui, binding: &mut SizeBinding, field: SizeField, label: &str) {
    let is_locked = binding.is_locked(field);
    let input_enabled = !is_locked && binding.locked.len() < 2;
    let is_width = field == SizeField::Width;
    let mut unit = if is_width {
        binding.width_unit
    } else {
        binding.height_unit
    };
    let shown = binding.display_value(field).unwrap_or(1.0);
    let edit_id = ui.make_persistent_id(("size_ui_dim_edit", is_width));
    let focused = input_enabled && ui.ctx().memory(|m| m.has_focus(edit_id));
    if !focused {
        let synced = format_unit_value(unit, shown);
        if is_width {
            binding.width_text = synced;
        } else {
            binding.height_text = synced;
        }
    }
    let mut text_buf = if is_width {
        binding.width_text.clone()
    } else {
        binding.height_text.clone()
    };

    let unit_opts: Vec<(SizeUnit, &str)> = SizeUnit::ALL.iter().map(|&u| (u, u.label())).collect();
    let tag = if is_width { "w" } else { "h" };

    setting_row(ui, label, |ui| {
        ui.spacing_mut().item_spacing.x = 4.0;

        // 1. Rightmost: Lock toggle
        if sharp_icon_button(
            ui,
            if is_locked {
                PainterIcon::Lock
            } else {
                PainterIcon::Unlock
            },
            Vec2::splat(24.0),
            is_locked,
            label,
        )
        .clicked()
        {
            binding.toggle_lock(field);
        }

        // 2. Unit dropdown
        if sharp_dropdown(ui, ("size_ui_unit", tag), &mut unit, &unit_opts, 52.0) {
            if is_width {
                binding.width_unit = unit;
                binding.sync_width_text();
            } else {
                binding.height_unit = unit;
                binding.sync_height_text();
            }
            return;
        }

        // 3. Value text edit (fills remaining width)
        let edit_w = ui.available_width().max(48.0);
        let resp = ui
            .add_enabled_ui(input_enabled, |ui| {
                ui.add_sized(
                    Vec2::new(edit_w, 24.0),
                    egui::TextEdit::singleline(&mut text_buf)
                        .id(edit_id)
                        .align(egui::Align2::RIGHT_CENTER),
                )
            })
            .inner;

        if resp.changed() && input_enabled {
            if is_width {
                binding.width_text = text_buf.clone();
            } else {
                binding.height_text = text_buf.clone();
            }
            if let Ok(parsed) = text_buf.trim().parse::<f32>()
                && parsed.is_finite()
                && parsed > 0.0
                && (parsed - shown).abs() > f32::EPSILON
            {
                binding.set_field_value(field, parsed);
            }
        } else if resp.lost_focus() {
            if is_width {
                binding.sync_width_text();
            } else {
                binding.sync_height_text();
            }
        }
    });
}

fn ratio_row(ui: &mut Ui, binding: &mut SizeBinding, label: &str, edit_id: egui::Id) {
    let p = sharp_palette(ui.ctx());
    let is_locked = binding.is_locked(SizeField::Ratio);
    let input_enabled = !is_locked && binding.locked.len() < 2;
    let mut text_buf = binding.ratio_text.clone();
    let text_color = if binding.ratio_invalid {
        p.danger
    } else {
        p.text_primary
    };

    setting_row(ui, label, |ui| {
        ui.spacing_mut().item_spacing.x = 4.0;

        // 1. Rightmost: Lock toggle
        if sharp_icon_button(
            ui,
            if is_locked {
                PainterIcon::Lock
            } else {
                PainterIcon::Unlock
            },
            Vec2::splat(24.0),
            is_locked,
            label,
        )
        .clicked()
        {
            binding.toggle_lock(SizeField::Ratio);
        }

        // 2. Ratio free-text edit
        let edit_w = ui.available_width().max(48.0);
        let resp = ui
            .add_enabled_ui(input_enabled, |ui| {
                ui.add_sized(
                    Vec2::new(edit_w, 24.0),
                    egui::TextEdit::singleline(&mut text_buf)
                        .id(edit_id)
                        .text_color(text_color)
                        .hint_text("16:9, 1/2, 1.5")
                        .align(egui::Align2::RIGHT_CENTER),
                )
            })
            .inner;

        if resp.changed() && input_enabled {
            binding.ratio_text = text_buf;
            match parse_ratio_text(&binding.ratio_text) {
                Some(r) => binding.set_field_value(SizeField::Ratio, r),
                None => binding.ratio_invalid = !binding.ratio_text.trim().is_empty(),
            }
        } else if resp.lost_focus() && binding.ratio_invalid {
            binding.ratio_text = format_ratio(binding.ratio);
            binding.ratio_invalid = false;
        }
    });
}

/// Fixed pixel size preset item.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SizePresetItem {
    pub label: &'static str,
    pub width: u32,
    pub height: u32,
}

pub const RATIO_PRESETS: &[(&str, f32)] = &[
    ("1:1", 1.0),
    ("4:3", 4.0 / 3.0),
    ("3:2", 3.0 / 2.0),
    ("16:9", 16.0 / 9.0),
    ("9:16", 9.0 / 16.0),
    ("4:5", 4.0 / 5.0),
    ("2:3", 2.0 / 3.0),
    ("3:4", 3.0 / 4.0),
];

pub const PAPER_PRESETS: &[SizePresetItem] = &[
    SizePresetItem {
        label: "A4 (210×297 mm)",
        width: 2480,
        height: 3508,
    },
    SizePresetItem {
        label: "A5 (148×210 mm)",
        width: 1748,
        height: 2480,
    },
    SizePresetItem {
        label: "A3 (297×420 mm)",
        width: 3508,
        height: 4961,
    },
    SizePresetItem {
        label: "Letter (8.5×11 in)",
        width: 2550,
        height: 3300,
    },
];

pub const STANDARD_SIZE_PRESETS: &[SizePresetItem] = &[
    SizePresetItem {
        label: "HD 720p",
        width: 1280,
        height: 720,
    },
    SizePresetItem {
        label: "FHD 1080p",
        width: 1920,
        height: 1080,
    },
    SizePresetItem {
        label: "2K QHD",
        width: 2560,
        height: 1440,
    },
    SizePresetItem {
        label: "4K UHD",
        width: 3840,
        height: 2160,
    },
    SizePresetItem {
        label: "Square 1024",
        width: 1024,
        height: 1024,
    },
    SizePresetItem {
        label: "Square 2048",
        width: 2048,
        height: 2048,
    },
];

pub const LORA_1024_PRESETS: &[SizePresetItem] = &[
    SizePresetItem {
        label: "1:1",
        width: 1024,
        height: 1024,
    },
    SizePresetItem {
        label: "4:3",
        width: 1152,
        height: 896,
    },
    SizePresetItem {
        label: "3:4",
        width: 896,
        height: 1152,
    },
    SizePresetItem {
        label: "3:2",
        width: 1216,
        height: 832,
    },
    SizePresetItem {
        label: "2:3",
        width: 832,
        height: 1216,
    },
    SizePresetItem {
        label: "16:9",
        width: 1344,
        height: 768,
    },
    SizePresetItem {
        label: "9:16",
        width: 768,
        height: 1344,
    },
];

pub const LORA_768_PRESETS: &[SizePresetItem] = &[
    SizePresetItem {
        label: "1:1",
        width: 768,
        height: 768,
    },
    SizePresetItem {
        label: "4:3",
        width: 896,
        height: 640,
    },
    SizePresetItem {
        label: "3:4",
        width: 640,
        height: 896,
    },
    SizePresetItem {
        label: "16:9",
        width: 1024,
        height: 576,
    },
    SizePresetItem {
        label: "9:16",
        width: 576,
        height: 1024,
    },
];

fn snap_down_to_grid(value: u32) -> u32 {
    (value / PRESET_GRID).max(1) * PRESET_GRID
}

/// Fit `ratio` inside `src`, snapping both edges down to multiples of 64 px.
pub fn fit_ratio_to_grid(ratio: f32, src: [u32; 2]) -> [u32; 2] {
    let [sw, sh] = [src[0].max(1), src[1].max(1)];
    if !ratio.is_finite() || ratio <= 0.0 {
        return [sw, sh];
    }
    let src_ratio = sw as f32 / sh as f32;
    if ratio >= src_ratio {
        let width = snap_down_to_grid(sw);
        let height = snap_down_to_grid((width as f32 / ratio).round() as u32);
        [width, height]
    } else {
        let height = snap_down_to_grid(sh);
        let width = snap_down_to_grid((height as f32 * ratio).round() as u32);
        [width, height]
    }
}

/// 9-point anchor position for Canvas Size placement.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum UiAnchor3x3 {
    TopLeft,
    TopCenter,
    TopRight,
    MiddleLeft,
    #[default]
    Center,
    MiddleRight,
    BottomLeft,
    BottomCenter,
    BottomRight,
}

impl UiAnchor3x3 {
    pub const ALL_ROWS: [[Self; 3]; 3] = [
        [Self::TopLeft, Self::TopCenter, Self::TopRight],
        [Self::MiddleLeft, Self::Center, Self::MiddleRight],
        [Self::BottomLeft, Self::BottomCenter, Self::BottomRight],
    ];

    pub const fn factors(self) -> (f32, f32) {
        match self {
            Self::TopLeft => (0.0, 0.0),
            Self::TopCenter => (0.5, 0.0),
            Self::TopRight => (1.0, 0.0),
            Self::MiddleLeft => (0.0, 0.5),
            Self::Center => (0.5, 0.5),
            Self::MiddleRight => (1.0, 0.5),
            Self::BottomLeft => (0.0, 1.0),
            Self::BottomCenter => (0.5, 1.0),
            Self::BottomRight => (1.0, 1.0),
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::TopLeft => "Top Left",
            Self::TopCenter => "Top Center",
            Self::TopRight => "Top Right",
            Self::MiddleLeft => "Middle Left",
            Self::Center => "Center",
            Self::MiddleRight => "Middle Right",
            Self::BottomLeft => "Bottom Left",
            Self::BottomCenter => "Bottom Center",
            Self::BottomRight => "Bottom Right",
        }
    }
}

/// Sharp (`CornerRadius::ZERO`) 3×3 grid of `20×20` anchor cells.
/// Returns `true` if `current` changed.
pub fn anchor_3x3_grid(ui: &mut Ui, label: &str, current: &mut UiAnchor3x3) -> bool {
    let p = sharp_palette(ui.ctx());
    let mut changed = false;
    let cell = 20.0;
    let gap = 2.0;
    let grid_side = cell * 3.0 + gap * 2.0;

    let total_w = ui.available_width().floor();
    let (row_rect, _) = ui.allocate_exact_size(Vec2::new(total_w, grid_side), Sense::hover());

    if !label.is_empty() {
        let galley = ui.painter().layout_no_wrap(
            label.to_owned(),
            egui::TextStyle::Body.resolve(ui.style()),
            p.text_primary,
        );
        ui.painter().galley(
            Pos2::new(row_rect.left(), row_rect.center().y - galley.size().y * 0.5),
            galley,
            p.text_primary,
        );
    }

    let control_w = (total_w * 0.56)
        .clamp(180.0, 320.0)
        .min((total_w - 110.0).max(120.0));
    let grid_origin = if label.is_empty() {
        row_rect.left_top()
    } else {
        Pos2::new(row_rect.right() - control_w, row_rect.top())
    };

    let base_id = ui.scope_id().with(("anchor_3x3_grid", label));
    for (r_idx, row) in UiAnchor3x3::ALL_ROWS.iter().enumerate() {
        for (c_idx, &anchor) in row.iter().enumerate() {
            let pos = Pos2::new(
                grid_origin.x + c_idx as f32 * (cell + gap),
                grid_origin.y + r_idx as f32 * (cell + gap),
            );
            let cell_rect = Rect::from_min_size(pos, Vec2::splat(cell));
            let resp = ui
                .interact(cell_rect, base_id.with((r_idx, c_idx)), Sense::click())
                .on_hover_text(anchor.label());
            let selected = *current == anchor;
            if resp.clicked() && !selected {
                *current = anchor;
                changed = true;
            }

            let fill = if selected {
                p.accent
            } else if resp.hovered() {
                p.bg_hover
            } else {
                p.bg_elevated
            };
            let border = if selected || resp.hovered() {
                p.accent
            } else {
                p.border_strong
            };
            let painter = ui.painter();
            painter.rect_filled(cell_rect, CornerRadius::ZERO, fill);
            painter.rect_stroke(
                cell_rect,
                CornerRadius::ZERO,
                Stroke::new(1.0, border),
                StrokeKind::Inside,
            );
            if selected {
                let inner = Rect::from_center_size(cell_rect.center(), Vec2::splat(6.0));
                painter.rect_filled(inner, CornerRadius::ZERO, Color32::WHITE);
            } else {
                let dot = Rect::from_center_size(cell_rect.center(), Vec2::splat(4.0));
                painter.rect_filled(dot, CornerRadius::ZERO, p.text_muted);
            }
        }
    }

    changed
}

/// Compact `22×22px` 3×3 reference-point / pivot selector sized for the `22px` Options Toolbar.
/// Pass `current = None` when the pivot is at a custom free position; returns `Some(anchor)` when
/// the user clicks one of the 9 cells.
pub fn compact_anchor_3x3(
    ui: &mut Ui,
    id_salt: &str,
    current: Option<UiAnchor3x3>,
    tooltip: &str,
) -> Option<UiAnchor3x3> {
    let p = sharp_palette(ui.ctx());
    let side = 22.0;
    let (rect, outer_resp) = ui.allocate_exact_size(Vec2::splat(side), Sense::hover());
    let painter = ui.painter();
    painter.rect_filled(rect, CornerRadius::same(2), p.bg_elevated);
    painter.rect_stroke(
        rect,
        CornerRadius::same(2),
        Stroke::new(1.0, p.border_strong),
        StrokeKind::Inside,
    );

    let pad = 3.0;
    let cell = (side - pad * 2.0) / 3.0;
    let base_id = ui.scope_id().with(("compact_anchor_3x3", id_salt));
    let mut picked = None;
    for (r_idx, row) in UiAnchor3x3::ALL_ROWS.iter().enumerate() {
        for (c_idx, &anchor) in row.iter().enumerate() {
            let cell_rect = Rect::from_min_size(
                Pos2::new(
                    rect.left() + pad + c_idx as f32 * cell,
                    rect.top() + pad + r_idx as f32 * cell,
                ),
                Vec2::splat(cell),
            );
            let resp = ui
                .interact(cell_rect, base_id.with((r_idx, c_idx)), Sense::click())
                .on_hover_text(format!("{tooltip}: {}", anchor.label()));
            if resp.clicked() {
                picked = Some(anchor);
            }
            let selected = current == Some(anchor);
            let dot_size = if selected { 4.2 } else { 3.0 };
            let dot_color = if selected {
                p.accent
            } else if resp.hovered() {
                p.text_primary
            } else {
                p.text_muted
            };
            let dot_rect = Rect::from_center_size(cell_rect.center(), Vec2::splat(dot_size));
            painter.rect_filled(dot_rect, CornerRadius::same(1), dot_color);
        }
    }
    let _ = outer_resp.on_hover_text(tooltip);
    picked
}

/// Background fill preset for Canvas Size / Resize dialogs.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum UiBgChoice {
    #[default]
    KeepCurrent,
    Transparent,
    White,
    Black,
    Custom,
}

impl UiBgChoice {
    const fn label_index(self) -> usize {
        match self {
            Self::KeepCurrent => 0,
            Self::Transparent => 1,
            Self::White => 2,
            Self::Black => 3,
            Self::Custom => 4,
        }
    }
}

fn paint_mini_checker(painter: &Painter, rect: Rect) {
    let col_a = Color32::from_rgb(72, 76, 84);
    let col_b = Color32::from_rgb(36, 38, 44);
    painter.rect_filled(rect, CornerRadius::ZERO, col_a);
    let mid = rect.center();
    painter.rect_filled(Rect::from_min_max(rect.min, mid), CornerRadius::ZERO, col_b);
    painter.rect_filled(Rect::from_min_max(mid, rect.max), CornerRadius::ZERO, col_b);
}

fn paint_bg_swatch(
    painter: &Painter,
    rect: Rect,
    item: UiBgChoice,
    custom_rgb: [u8; 3],
    keep_rgb: Option<[u8; 3]>,
    border: Color32,
) {
    match item {
        UiBgChoice::KeepCurrent => {
            if let Some([r, g, b]) = keep_rgb {
                painter.rect_filled(rect, CornerRadius::ZERO, Color32::from_rgb(r, g, b));
            } else {
                paint_mini_checker(painter, rect);
            }
        }
        UiBgChoice::Transparent => paint_mini_checker(painter, rect),
        UiBgChoice::White => {
            painter.rect_filled(rect, CornerRadius::ZERO, Color32::WHITE);
        }
        UiBgChoice::Black => {
            painter.rect_filled(rect, CornerRadius::ZERO, Color32::BLACK);
        }
        UiBgChoice::Custom => {
            painter.rect_filled(
                rect,
                CornerRadius::ZERO,
                Color32::from_rgb(custom_rgb[0], custom_rgb[1], custom_rgb[2]),
            );
        }
    }
    painter.rect_stroke(
        rect,
        CornerRadius::ZERO,
        Stroke::new(1.0, border),
        StrokeKind::Inside,
    );
}

/// Sharp background color preset dropdown with checkerboard / solid swatch preview.
/// `labels` maps `[KeepCurrent, Transparent, White, Black, Custom]`.
/// Returns `(changed, open_custom_picker)`.
pub fn color_preset_dropdown(
    ui: &mut Ui,
    id_salt: impl std::hash::Hash + std::fmt::Debug,
    include_keep_current: bool,
    choice: &mut UiBgChoice,
    custom_rgb: [u8; 3],
    keep_rgb: Option<[u8; 3]>,
    labels: &[&str; 5],
) -> (bool, bool) {
    let p = sharp_palette(ui.ctx());
    let mut changed = false;
    let mut open_custom_picker = false;

    let btn_w = ui.available_width().max(120.0);
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(btn_w, 24.0), Sense::click());
    let popup_id = ui.scope_id().with(("color_preset_dd", id_salt));
    let is_open = egui::Popup::is_id_open(ui.ctx(), popup_id);

    if ui.is_rect_visible(rect) {
        let bg = if resp.is_pointer_button_down_on() {
            p.bg_pressed
        } else if resp.hovered() || is_open {
            p.bg_hover
        } else {
            p.bg_elevated
        };
        let border = if is_open || resp.hovered() {
            p.accent
        } else {
            p.border_strong
        };
        let painter = ui.painter();
        painter.rect_filled(rect, CornerRadius::ZERO, bg);
        painter.rect_stroke(
            rect,
            CornerRadius::ZERO,
            Stroke::new(1.0, border),
            StrokeKind::Inside,
        );

        let swatch_rect = Rect::from_center_size(
            Pos2::new(rect.left() + 13.0, rect.center().y),
            Vec2::splat(13.0),
        );
        paint_bg_swatch(
            painter,
            swatch_rect,
            *choice,
            custom_rgb,
            keep_rgb,
            p.border_strong,
        );

        let display = if *choice == UiBgChoice::Custom {
            format!(
                "{} #{:02X}{:02X}{:02X}",
                labels[4], custom_rgb[0], custom_rgb[1], custom_rgb[2]
            )
        } else {
            labels[choice.label_index()].to_owned()
        };
        let text_clip = Rect::from_min_max(
            Pos2::new(swatch_rect.right() + 7.0, rect.top()),
            Pos2::new(rect.right() - 20.0, rect.bottom()),
        );
        let galley = painter.layout_no_wrap(
            display,
            egui::TextStyle::Body.resolve(ui.style()),
            p.text_primary,
        );
        painter.with_clip_rect(text_clip).galley(
            Pos2::new(text_clip.left(), rect.center().y - galley.size().y * 0.5),
            galley,
            p.text_primary,
        );

        let chev_rect = Rect::from_center_size(
            Pos2::new(rect.right() - 10.0, rect.center().y),
            Vec2::splat(11.0),
        );
        paint_svg_icon(painter, chev_rect, PainterIcon::ChevronDown, p.text_muted);
    }

    let items: &[UiBgChoice] = if include_keep_current {
        &[
            UiBgChoice::KeepCurrent,
            UiBgChoice::Transparent,
            UiBgChoice::White,
            UiBgChoice::Black,
            UiBgChoice::Custom,
        ]
    } else {
        &[
            UiBgChoice::Transparent,
            UiBgChoice::White,
            UiBgChoice::Black,
            UiBgChoice::Custom,
        ]
    };

    let pop_w = btn_w.max(160.0);
    egui::Popup::menu(&resp)
        .id(popup_id)
        .frame(sharp_popup_frame(ui.ctx()))
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        .show(|ui| {
            ui.set_width(pop_w);
            ui.set_max_width(pop_w);
            ui.spacing_mut().item_spacing = Vec2::ZERO;
            for &item in items {
                let is_sel = *choice == item;
                let (r_rect, r_resp) =
                    ui.allocate_exact_size(Vec2::new(pop_w, 24.0), Sense::click());
                if r_resp.hovered() {
                    ui.painter()
                        .rect_filled(r_rect, CornerRadius::ZERO, p.bg_hover);
                } else if is_sel {
                    ui.painter()
                        .rect_filled(r_rect, CornerRadius::ZERO, p.bg_selected);
                }

                let sw = Rect::from_center_size(
                    Pos2::new(r_rect.left() + 13.0, r_rect.center().y),
                    Vec2::splat(12.0),
                );
                paint_bg_swatch(
                    ui.painter(),
                    sw,
                    item,
                    custom_rgb,
                    keep_rgb,
                    p.border_strong,
                );

                let lbl = if item == UiBgChoice::Custom {
                    format!(
                        "{} #{:02X}{:02X}{:02X}",
                        labels[4], custom_rgb[0], custom_rgb[1], custom_rgb[2]
                    )
                } else {
                    labels[item.label_index()].to_owned()
                };
                let galley = ui.painter().layout_no_wrap(
                    lbl,
                    egui::TextStyle::Body.resolve(ui.style()),
                    p.text_primary,
                );
                ui.painter().galley(
                    Pos2::new(sw.right() + 7.0, r_rect.center().y - galley.size().y * 0.5),
                    galley,
                    p.text_primary,
                );
                if is_sel {
                    let chk = Rect::from_center_size(
                        Pos2::new(r_rect.right() - 12.0, r_rect.center().y),
                        Vec2::splat(12.0),
                    );
                    paint_svg_icon(ui.painter(), chk, PainterIcon::Check, p.accent_hover);
                }

                if r_resp.clicked() {
                    if *choice != item {
                        *choice = item;
                        changed = true;
                    }
                    if item == UiBgChoice::Custom {
                        open_custom_picker = true;
                    }
                    ui.close();
                }
            }
        });

    (changed, open_custom_picker)
}

fn paint_square_handle(painter: &Painter, center: Pos2, side: f32, fill: Color32, border: Color32) {
    let rect = Rect::from_center_size(center, Vec2::splat(side));
    painter.rect_filled(rect, CornerRadius::ZERO, fill);
    painter.rect_stroke(
        rect,
        CornerRadius::ZERO,
        Stroke::new(1.0, border),
        StrokeKind::Inside,
    );
}

/// Paint sharp Crop overlay:
/// - Dims exterior outside `crop_screen_rect` within `doc_rect`
/// - Crisp contrast border + 3×3 Rule-of-Thirds interior grid lines
/// - 8 sharp square handles (4 corners + 4 edge midpoints)
pub fn paint_crop_overlay(painter: &Painter, doc_rect: Rect, crop_screen_rect: Rect) {
    let p = sharp_palette(painter.ctx());
    let scrim = Color32::from_black_alpha(145);
    let inner = crop_screen_rect.intersect(doc_rect);

    if inner.width() > 0.5 && inner.height() > 0.5 {
        let bands = [
            // Top
            Rect::from_min_max(
                doc_rect.left_top(),
                Pos2::new(doc_rect.right(), inner.top()),
            ),
            // Bottom
            Rect::from_min_max(
                Pos2::new(doc_rect.left(), inner.bottom()),
                doc_rect.right_bottom(),
            ),
            // Left
            Rect::from_min_max(
                Pos2::new(doc_rect.left(), inner.top()),
                Pos2::new(inner.left(), inner.bottom()),
            ),
            // Right
            Rect::from_min_max(
                Pos2::new(inner.right(), inner.top()),
                Pos2::new(doc_rect.right(), inner.bottom()),
            ),
        ];
        for band in bands {
            if band.width() > 0.5 && band.height() > 0.5 {
                painter.rect_filled(band, CornerRadius::ZERO, scrim);
            }
        }
    } else if doc_rect.width() > 0.5 && doc_rect.height() > 0.5 {
        painter.rect_filled(doc_rect, CornerRadius::ZERO, scrim);
    }

    // Rule-of-Thirds lines inside crop rect
    let w = crop_screen_rect.width();
    let h = crop_screen_rect.height();
    if w > 12.0 && h > 12.0 {
        let third_stroke = Stroke::new(1.0, Color32::from_rgba_unmultiplied(255, 255, 255, 115));
        for i in 1..=2 {
            let f = i as f32 / 3.0;
            let x = crop_screen_rect.left() + w * f;
            let y = crop_screen_rect.top() + h * f;
            painter.line_segment(
                [
                    Pos2::new(x, crop_screen_rect.top()),
                    Pos2::new(x, crop_screen_rect.bottom()),
                ],
                third_stroke,
            );
            painter.line_segment(
                [
                    Pos2::new(crop_screen_rect.left(), y),
                    Pos2::new(crop_screen_rect.right(), y),
                ],
                third_stroke,
            );
        }
    }

    // Crisp outer dark + inner white/accent border
    painter.rect_stroke(
        crop_screen_rect,
        CornerRadius::ZERO,
        Stroke::new(2.0, Color32::from_black_alpha(180)),
        StrokeKind::Outside,
    );
    painter.rect_stroke(
        crop_screen_rect,
        CornerRadius::ZERO,
        Stroke::new(1.0, Color32::WHITE),
        StrokeKind::Inside,
    );

    // 8 sharp square handles (4 corners + 4 edge midpoints)
    let cx = crop_screen_rect.center().x;
    let cy = crop_screen_rect.center().y;
    let handles = [
        crop_screen_rect.left_top(),
        Pos2::new(cx, crop_screen_rect.top()),
        crop_screen_rect.right_top(),
        Pos2::new(crop_screen_rect.right(), cy),
        crop_screen_rect.right_bottom(),
        Pos2::new(cx, crop_screen_rect.bottom()),
        crop_screen_rect.left_bottom(),
        Pos2::new(crop_screen_rect.left(), cy),
    ];
    let border = Color32::from_rgb(20, 22, 26);
    for (idx, pt) in handles.into_iter().enumerate() {
        let fill = if idx % 2 == 0 {
            Color32::WHITE
        } else {
            p.accent
        };
        paint_square_handle(painter, pt, 8.0, fill, border);
    }
}

/// Live rotation HUD data rendered while dragging a transform rotation handle.
#[derive(Debug, Clone, Copy)]
pub struct TransformRotateHud {
    pub pivot_screen: Pos2,
    pub pointer_screen: Pos2,
    pub angle_deg: f32,
    pub snapped: bool,
}

/// Paint Free-Transform / Vector OBB overlay:
/// - Transformed bounding quad (`corners` = `[TL, TR, BR, BL]`)
/// - Visual top rotation handle matching `rot_knob` (22px outward from top edge midpoint)
/// - 8 handles (4 corners + 4 edge midpoints)
/// - Draggable pivot crosshair reticle
/// - Optional live rotation guide ray, snap tick ring (15° / 45° / 90°), and angle HUD badge
pub fn paint_transform_overlay_ex(
    painter: &Painter,
    corners: [Pos2; 4],
    pivot: Pos2,
    rotate_hud: Option<TransformRotateHud>,
) {
    let p = sharp_palette(painter.ctx());
    let dark = Color32::from_black_alpha(180);

    for i in 0..4 {
        let a = corners[i];
        let b = corners[(i + 1) % 4];
        painter.line_segment([a, b], Stroke::new(2.5, dark));
        painter.line_segment([a, b], Stroke::new(1.2, p.accent));
    }

    // Visual rotation handle (stem + circular knob 22px outward from top edge midpoint)
    let top_mid = corners[0].lerp(corners[1], 0.5);
    let top_vec = corners[1] - corners[0];
    let top_len = top_vec.length().max(1e-3);
    let normal = Vec2::new(top_vec.y / top_len, -top_vec.x / top_len);
    let rot_knob = top_mid + normal * 22.0;
    painter.line_segment([top_mid, rot_knob], Stroke::new(2.4, dark));
    painter.line_segment([top_mid, rot_knob], Stroke::new(1.2, p.accent));
    painter.circle_filled(rot_knob, 5.2, dark);
    painter.circle_filled(rot_knob, 4.2, Color32::WHITE);
    painter.circle_stroke(rot_knob, 4.2, Stroke::new(1.5, p.accent));

    let handle_points = [
        corners[0],
        top_mid,
        corners[1],
        corners[1].lerp(corners[2], 0.5),
        corners[2],
        corners[2].lerp(corners[3], 0.5),
        corners[3],
        corners[3].lerp(corners[0], 0.5),
    ];
    for pt in handle_points {
        paint_square_handle(painter, pt, 8.0, Color32::WHITE, p.accent);
    }

    // Live rotation guide ray + snap ticks (15° / 45° / 90°) + angle HUD badge
    if let Some(hud) = rotate_hud {
        painter.line_segment(
            [hud.pivot_screen, hud.pointer_screen],
            Stroke::new(2.4, dark),
        );
        painter.line_segment(
            [hud.pivot_screen, hud.pointer_screen],
            Stroke::new(1.2, p.accent),
        );
        if hud.snapped {
            let ring_r = 26.0;
            painter.circle_stroke(
                hud.pivot_screen,
                ring_r,
                Stroke::new(
                    1.0,
                    Color32::from_rgba_unmultiplied(p.accent.r(), p.accent.g(), p.accent.b(), 120),
                ),
            );
            for step in 0..24 {
                let deg = step * 15;
                let rad = (deg as f32).to_radians();
                let (s, c) = rad.sin_cos();
                let dir = Vec2::new(c, s);
                let tick_len = if deg % 90 == 0 {
                    7.0
                } else if deg % 45 == 0 {
                    5.0
                } else {
                    3.0
                };
                let p0 = hud.pivot_screen + dir * (ring_r - tick_len * 0.5);
                let p1 = hud.pivot_screen + dir * (ring_r + tick_len * 0.5);
                painter.line_segment([p0, p1], Stroke::new(2.0, dark));
                painter.line_segment([p0, p1], Stroke::new(1.1, Color32::WHITE));
            }
        }
        // Compact angle HUD badge near pointer
        let normalized_deg = ((hud.angle_deg + 180.0).rem_euclid(360.0)) - 180.0;
        let label = format!("{normalized_deg:+.1}°");
        let font = egui::FontId::proportional(11.0);
        let text_color = if hud.snapped {
            p.accent
        } else {
            p.text_primary
        };
        let galley = painter.layout_no_wrap(label, font, text_color);
        let pad_x = 6.0;
        let pad_y = 3.0;
        let badge_size = Vec2::new(galley.size().x + pad_x * 2.0, galley.size().y + pad_y * 2.0);
        let badge_pos = hud.pointer_screen + Vec2::new(14.0, -badge_size.y - 10.0);
        let badge_rect = Rect::from_min_size(badge_pos, badge_size);
        let border_col = if hud.snapped {
            p.accent
        } else {
            p.border_strong
        };
        painter.rect_filled(badge_rect, CornerRadius::same(2), p.bg_surface);
        painter.rect_stroke(
            badge_rect,
            CornerRadius::same(2),
            Stroke::new(1.0, border_col),
            StrokeKind::Inside,
        );
        painter.galley(
            Pos2::new(
                badge_rect.left() + pad_x,
                badge_rect.center().y - galley.size().y * 0.5,
            ),
            galley,
            text_color,
        );
    }

    // Pivot crosshair reticle (circle + 4 ticks + center dot)
    let arm = 9.5;
    let gap = 3.5;
    let ticks = [
        [
            Pos2::new(pivot.x - arm, pivot.y),
            Pos2::new(pivot.x - gap, pivot.y),
        ],
        [
            Pos2::new(pivot.x + gap, pivot.y),
            Pos2::new(pivot.x + arm, pivot.y),
        ],
        [
            Pos2::new(pivot.x, pivot.y - arm),
            Pos2::new(pivot.x, pivot.y - gap),
        ],
        [
            Pos2::new(pivot.x, pivot.y + gap),
            Pos2::new(pivot.x, pivot.y + arm),
        ],
    ];
    for seg in ticks {
        painter.line_segment(seg, Stroke::new(2.5, dark));
        painter.line_segment(seg, Stroke::new(1.2, Color32::WHITE));
    }
    painter.circle_stroke(pivot, 5.5, Stroke::new(2.4, dark));
    painter.circle_stroke(pivot, 5.5, Stroke::new(1.2, Color32::WHITE));
    painter.circle_filled(pivot, 2.2, p.accent);
}

/// Paint Free-Transform overlay without a live rotation HUD.
pub fn paint_transform_overlay(painter: &Painter, corners: [Pos2; 4], center: Pos2) {
    paint_transform_overlay_ex(painter, corners, center, None);
}

// ============================================================================
// Canvas Size & Image Size Dialog Layouts + Live Preview Overlays
// ============================================================================

/// Preset choice for the Canvas Size dialog.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum UiCanvasPresetChoice {
    #[default]
    Free,
    Ratio(usize),
    Lora1024(usize),
    Lora768(usize),
}

/// Resize mode for the Image Size dialog.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum UiImageResizeMode {
    #[default]
    Exact,
    PadFill,
}

/// Preset choice for the Image Size dialog.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum UiImagePresetChoice {
    #[default]
    Custom,
    Paper(usize),
    Standard(usize),
    Lora1024(usize),
    Lora768(usize),
}

/// Resampling interpolation filter for Image Size UI.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum UiResampleFilter {
    Nearest,
    Bilinear,
    #[default]
    Bicubic,
    BicubicSmoother,
    BicubicSharper,
    BicubicAutomatic,
    Gaussian,
    Lanczos,
}

impl UiResampleFilter {
    pub const ALL: [Self; 8] = [
        Self::Nearest,
        Self::Bilinear,
        Self::Bicubic,
        Self::BicubicSmoother,
        Self::BicubicSharper,
        Self::BicubicAutomatic,
        Self::Gaussian,
        Self::Lanczos,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Nearest => "Nearest Neighbor",
            Self::Bilinear => "Bilinear",
            Self::Bicubic => "Bicubic",
            Self::BicubicSmoother => "Bicubic Smoother",
            Self::BicubicSharper => "Bicubic Sharper",
            Self::BicubicAutomatic => "Bicubic Automatic",
            Self::Gaussian => "Gaussian",
            Self::Lanczos => "Lanczos3",
        }
    }
}

/// Resolve a background fill preset into `[r, g, b, a]`.
pub const fn resolve_bg_rgba(choice: UiBgChoice, custom_rgb: [u8; 3], orig_bg: [u8; 4]) -> [u8; 4] {
    match choice {
        UiBgChoice::KeepCurrent => orig_bg,
        UiBgChoice::Transparent => [0, 0, 0, 0],
        UiBgChoice::White => [255, 255, 255, 255],
        UiBgChoice::Black => [0, 0, 0, 255],
        UiBgChoice::Custom => [custom_rgb[0], custom_rgb[1], custom_rgb[2], 255],
    }
}

/// Extract opaque RGB from an existing document background color, or `None` if transparent.
pub const fn keep_rgb_from_rgba(rgba: [u8; 4]) -> Option<[u8; 3]> {
    if rgba[3] == 0 {
        None
    } else {
        Some([rgba[0], rgba[1], rgba[2]])
    }
}

fn bg_labels(s: &Strings) -> [&str; 5] {
    [
        s.bg_keep_current,
        s.bg_transparent,
        s.bg_white,
        s.bg_black,
        s.bg_custom,
    ]
}

/// Immutable document/color properties for [`render_canvas_size_dialog_body`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CanvasSizeDialogUiProps {
    pub orig_w: u32,
    pub orig_h: u32,
    pub orig_bg: [u8; 4],
    pub custom_rgb: [u8; 3],
}

/// Mutable UI draft state bound to [`render_canvas_size_dialog_body`].
pub struct CanvasSizeDialogUiState<'a> {
    pub binding: &'a mut SizeBinding,
    pub preset: &'a mut UiCanvasPresetChoice,
    pub anchor: &'a mut UiAnchor3x3,
    pub bg_choice: &'a mut UiBgChoice,
}

/// Outcome returned each frame by [`render_canvas_size_dialog_body`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct CanvasSizeDialogUiOutcome {
    pub changed: bool,
    pub open_custom_picker: bool,
}

/// Render the pure Tier 2 Canvas Size dialog body layout (`Props -> Outcome`).
pub fn render_canvas_size_dialog_body(
    ui: &mut Ui,
    props: &CanvasSizeDialogUiProps,
    state: &mut CanvasSizeDialogUiState<'_>,
    s: &Strings,
) -> CanvasSizeDialogUiOutcome {
    let p = sharp_palette(ui.ctx());
    let mut outcome = CanvasSizeDialogUiOutcome::default();

    // Current dimensions row
    setting_row(ui, s.size_current, |ui| {
        ui.label(
            egui::RichText::new(format!("{} × {} px", props.orig_w, props.orig_h))
                .color(p.text_secondary),
        );
    });
    ui.add_space(6.0);

    // Width / Height / Ratio binding
    if width_height_ratio_ui(ui, state.binding, s.size_width, s.size_height, s.size_ratio) {
        *state.preset = UiCanvasPresetChoice::Free;
        outcome.changed = true;
    }
    ui.add_space(6.0);

    // Preset dropdown (Free, RATIO_PRESETS via fit_ratio_to_grid, LoRA 1024, LoRA 768)
    let mut preset_opts: Vec<(UiCanvasPresetChoice, String)> =
        vec![(UiCanvasPresetChoice::Free, s.crop_free.to_owned())];
    for (idx, &(lbl, _)) in RATIO_PRESETS.iter().enumerate() {
        preset_opts.push((UiCanvasPresetChoice::Ratio(idx), format!("Ratio {lbl}")));
    }
    for (idx, item) in LORA_1024_PRESETS.iter().enumerate() {
        preset_opts.push((
            UiCanvasPresetChoice::Lora1024(idx),
            format!(
                "LoRA 1024 · {} ({}×{})",
                item.label, item.width, item.height
            ),
        ));
    }
    for (idx, item) in LORA_768_PRESETS.iter().enumerate() {
        preset_opts.push((
            UiCanvasPresetChoice::Lora768(idx),
            format!("LoRA 768 · {} ({}×{})", item.label, item.width, item.height),
        ));
    }
    let preset_refs: Vec<(UiCanvasPresetChoice, &str)> =
        preset_opts.iter().map(|(k, v)| (*k, v.as_str())).collect();

    setting_row(ui, s.size_preset, |ui| {
        let w = ui.available_width().max(140.0);
        if sharp_dropdown_tipped(
            ui,
            "canvas_size_preset",
            state.preset,
            &preset_refs,
            w,
            s.size_preset,
        ) {
            outcome.changed = true;
            match *state.preset {
                UiCanvasPresetChoice::Free => {}
                UiCanvasPresetChoice::Ratio(idx) => {
                    if let Some(&(_, r)) = RATIO_PRESETS.get(idx) {
                        let [pw, ph] = fit_ratio_to_grid(r, [props.orig_w, props.orig_h]);
                        state.binding.set_pixels(pw, ph);
                    }
                }
                UiCanvasPresetChoice::Lora1024(idx) => {
                    if let Some(item) = LORA_1024_PRESETS.get(idx) {
                        state.binding.set_pixels(item.width, item.height);
                    }
                }
                UiCanvasPresetChoice::Lora768(idx) => {
                    if let Some(item) = LORA_768_PRESETS.get(idx) {
                        state.binding.set_pixels(item.width, item.height);
                    }
                }
            }
        }
    });
    ui.add_space(6.0);

    // 3x3 Anchor Grid
    outcome.changed |= anchor_3x3_grid(ui, s.size_anchor, state.anchor);
    ui.add_space(6.0);

    // Background color dropdown
    let labels = bg_labels(s);
    let keep_rgb = keep_rgb_from_rgba(props.orig_bg);
    setting_row(ui, s.size_background, |ui| {
        let (bg_changed, open_picker) = color_preset_dropdown(
            ui,
            "canvas_size_bg",
            true,
            state.bg_choice,
            props.custom_rgb,
            keep_rgb,
            &labels,
        );
        outcome.changed |= bg_changed;
        if open_picker {
            outcome.open_custom_picker = true;
        }
    });

    outcome
}

/// Immutable document/color properties for [`render_image_size_dialog_body`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ImageSizeDialogUiProps {
    pub orig_w: u32,
    pub orig_h: u32,
    pub orig_bg: [u8; 4],
    pub custom_rgb: [u8; 3],
}

/// Mutable UI draft state bound to [`render_image_size_dialog_body`].
pub struct ImageSizeDialogUiState<'a> {
    pub binding: &'a mut SizeBinding,
    pub preset: &'a mut UiImagePresetChoice,
    pub filter: &'a mut UiResampleFilter,
    pub mode: &'a mut UiImageResizeMode,
    pub bg_choice: &'a mut UiBgChoice,
}

/// Outcome returned each frame by [`render_image_size_dialog_body`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ImageSizeDialogUiOutcome {
    pub changed: bool,
    pub open_custom_picker: bool,
}

/// Render the pure Tier 2 Image Size dialog body layout (`Props -> Outcome`).
pub fn render_image_size_dialog_body(
    ui: &mut Ui,
    props: &ImageSizeDialogUiProps,
    state: &mut ImageSizeDialogUiState<'_>,
    s: &Strings,
) -> ImageSizeDialogUiOutcome {
    let p = sharp_palette(ui.ctx());
    let mut outcome = ImageSizeDialogUiOutcome::default();

    // Current dimensions row
    setting_row(ui, s.size_current, |ui| {
        ui.label(
            egui::RichText::new(format!("{} × {} px", props.orig_w, props.orig_h))
                .color(p.text_secondary),
        );
    });
    ui.add_space(6.0);

    // Width / Height / Ratio binding
    if width_height_ratio_ui(ui, state.binding, s.size_width, s.size_height, s.size_ratio) {
        *state.preset = UiImagePresetChoice::Custom;
        outcome.changed = true;
    }
    ui.add_space(6.0);

    // Preset dropdown (Paper 300 DPI, Standard, AI / LoRA)
    let mut preset_opts: Vec<(UiImagePresetChoice, String)> =
        vec![(UiImagePresetChoice::Custom, s.crop_free.to_owned())];
    for (idx, item) in PAPER_PRESETS.iter().enumerate() {
        preset_opts.push((
            UiImagePresetChoice::Paper(idx),
            format!("Paper · {} ({}×{})", item.label, item.width, item.height),
        ));
    }
    for (idx, item) in STANDARD_SIZE_PRESETS.iter().enumerate() {
        preset_opts.push((
            UiImagePresetChoice::Standard(idx),
            format!("Standard · {} ({}×{})", item.label, item.width, item.height),
        ));
    }
    for (idx, item) in LORA_1024_PRESETS.iter().enumerate() {
        preset_opts.push((
            UiImagePresetChoice::Lora1024(idx),
            format!(
                "AI / LoRA 1024 · {} ({}×{})",
                item.label, item.width, item.height
            ),
        ));
    }
    for (idx, item) in LORA_768_PRESETS.iter().enumerate() {
        preset_opts.push((
            UiImagePresetChoice::Lora768(idx),
            format!(
                "AI / LoRA 768 · {} ({}×{})",
                item.label, item.width, item.height
            ),
        ));
    }
    let preset_refs: Vec<(UiImagePresetChoice, &str)> =
        preset_opts.iter().map(|(k, v)| (*k, v.as_str())).collect();

    setting_row(ui, s.size_preset, |ui| {
        let w = ui.available_width().max(140.0);
        if sharp_dropdown_tipped(
            ui,
            "image_size_preset",
            state.preset,
            &preset_refs,
            w,
            s.size_preset,
        ) {
            outcome.changed = true;
            let dims = match *state.preset {
                UiImagePresetChoice::Custom => None,
                UiImagePresetChoice::Paper(i) => PAPER_PRESETS.get(i).map(|x| (x.width, x.height)),
                UiImagePresetChoice::Standard(i) => {
                    STANDARD_SIZE_PRESETS.get(i).map(|x| (x.width, x.height))
                }
                UiImagePresetChoice::Lora1024(i) => {
                    LORA_1024_PRESETS.get(i).map(|x| (x.width, x.height))
                }
                UiImagePresetChoice::Lora768(i) => {
                    LORA_768_PRESETS.get(i).map(|x| (x.width, x.height))
                }
            };
            if let Some((pw, ph)) = dims {
                state.binding.set_pixels(pw, ph);
            }
        }
    });
    ui.add_space(6.0);

    // Resample filter dropdown
    let filter_opts: Vec<(UiResampleFilter, &str)> = UiResampleFilter::ALL
        .iter()
        .map(|&f| (f, f.label()))
        .collect();
    setting_row(ui, s.size_filter, |ui| {
        let w = ui.available_width().max(140.0);
        outcome.changed |= sharp_dropdown_tipped(
            ui,
            "image_size_filter",
            state.filter,
            &filter_opts,
            w,
            s.size_filter,
        );
    });
    ui.add_space(6.0);

    // Resize mode segmented control (Exact | Pad Fill)
    setting_row(ui, s.size_mode, |ui| {
        outcome.changed |= sharp_segmented_control(
            ui,
            state.mode,
            &[
                (UiImageResizeMode::Exact, s.size_mode_exact),
                (UiImageResizeMode::PadFill, s.size_mode_pad_fill),
            ],
            24.0,
        );
    });
    ui.add_space(6.0);

    // Background dropdown (enabled only in Pad Fill mode)
    let labels = bg_labels(s);
    let keep_rgb = keep_rgb_from_rgba(props.orig_bg);
    let pad_enabled = *state.mode == UiImageResizeMode::PadFill;
    ui.add_enabled_ui(pad_enabled, |ui| {
        setting_row(ui, s.size_background, |ui| {
            let (bg_changed, open_picker) = color_preset_dropdown(
                ui,
                "image_size_bg",
                true,
                state.bg_choice,
                props.custom_rgb,
                keep_rgb,
                &labels,
            );
            outcome.changed |= bg_changed;
            if open_picker {
                outcome.open_custom_picker = true;
            }
        });
    });

    outcome
}

fn paint_preview_badge(painter: &Painter, anchor: Pos2, text: &str) {
    let p = sharp_palette(painter.ctx());
    let font = egui::FontId::monospace(11.0);
    let galley = painter.layout_no_wrap(text.to_owned(), font, Color32::WHITE);
    let pad = Vec2::new(6.0, 3.0);
    let size = galley.size() + pad * 2.0;
    let rect = Rect::from_min_size(Pos2::new(anchor.x, anchor.y - size.y - 4.0), size);
    painter.rect_filled(
        rect,
        CornerRadius::ZERO,
        Color32::from_rgba_unmultiplied(16, 18, 22, 225),
    );
    painter.rect_stroke(
        rect,
        CornerRadius::ZERO,
        Stroke::new(1.0, p.accent),
        StrokeKind::Inside,
    );
    painter.galley(rect.min + pad, galley, Color32::WHITE);
}

fn paint_preview_quad(
    painter: &Painter,
    corners: [Pos2; 4],
    bg_rgba: [u8; 4],
    tint_alpha: u8,
    empty_alpha: u8,
    accent: Color32,
    accent_hover: Color32,
) {
    let fill_col = if bg_rgba[3] == 0 {
        Color32::from_rgba_unmultiplied(accent.r(), accent.g(), accent.b(), empty_alpha)
    } else {
        Color32::from_rgba_unmultiplied(bg_rgba[0], bg_rgba[1], bg_rgba[2], tint_alpha)
    };
    let mut mesh = egui::Mesh::default();
    for c in corners {
        mesh.vertices.push(egui::epaint::Vertex {
            pos: c,
            uv: egui::epaint::WHITE_UV,
            color: fill_col,
        });
    }
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(0, 2, 3);
    painter.add(egui::Shape::mesh(mesh));

    for i in 0..4 {
        let a = corners[i];
        let b = corners[(i + 1) % 4];
        painter.line_segment([a, b], Stroke::new(3.0, Color32::from_black_alpha(175)));
        painter.line_segment([a, b], Stroke::new(1.5, accent_hover));
    }
}

/// Draw crisp anchored Canvas Size live preview overlay on the canvas without mutating pixel buffers.
#[allow(clippy::too_many_arguments)]
pub fn paint_canvas_size_preview_overlay(
    painter: &Painter,
    tf: &CanvasViewTransform,
    dst_w: u32,
    dst_h: u32,
    offset_x: i32,
    offset_y: i32,
    bg_rgba: [u8; 4],
) {
    let p = sharp_palette(painter.ctx());
    // In current document coordinates, new canvas starts at (-offset_x, -offset_y)
    let min_doc = Pos2::new(-offset_x as f32, -offset_y as f32);
    let max_doc = Pos2::new(min_doc.x + dst_w as f32, min_doc.y + dst_h as f32);
    let rect_doc = Rect::from_min_max(min_doc, max_doc);
    let corners = tf.map_document_rect(rect_doc);

    paint_preview_quad(painter, corners, bg_rgba, 44, 26, p.accent, p.accent_hover);
    paint_preview_badge(painter, corners[0], &format!("{dst_w} × {dst_h} px"));
}

/// Draw crisp Image Size live preview overlay (Pad Fill margins or target dimensions badge).
#[allow(clippy::too_many_arguments)]
pub fn paint_image_size_preview_overlay(
    painter: &Painter,
    tf: &CanvasViewTransform,
    orig_w: u32,
    orig_h: u32,
    dst_w: u32,
    dst_h: u32,
    mode: UiImageResizeMode,
    bg_rgba: [u8; 4],
) {
    let p = sharp_palette(painter.ctx());
    let doc_rect = Rect::from_min_size(Pos2::ZERO, Vec2::new(orig_w as f32, orig_h as f32));
    let doc_corners = tf.map_document_rect(doc_rect);

    if mode == UiImageResizeMode::PadFill && orig_w > 0 && orig_h > 0 && dst_w > 0 && dst_h > 0 {
        let scale = (dst_w as f32 / orig_w as f32).min(dst_h as f32 / orig_h as f32);
        let fit_w = (orig_w as f32 * scale).clamp(1.0, dst_w as f32);
        let fit_h = (orig_h as f32 * scale).clamp(1.0, dst_h as f32);
        // Project the padded canvas extent back into original-doc coordinate space
        let pad_w_doc = orig_w as f32 * (dst_w as f32 / fit_w);
        let pad_h_doc = orig_h as f32 * (dst_h as f32 / fit_h);
        let dx = (pad_w_doc - orig_w as f32) * 0.5;
        let dy = (pad_h_doc - orig_h as f32) * 0.5;
        let pad_rect = Rect::from_min_max(
            Pos2::new(-dx, -dy),
            Pos2::new(orig_w as f32 + dx, orig_h as f32 + dy),
        );
        let pad_corners = tf.map_document_rect(pad_rect);
        paint_preview_quad(
            painter,
            pad_corners,
            bg_rgba,
            54,
            28,
            p.accent,
            p.accent_hover,
        );
        paint_preview_badge(
            painter,
            pad_corners[0],
            &format!("{dst_w} × {dst_h} px (Pad Fill)"),
        );
    } else {
        for i in 0..4 {
            let a = doc_corners[i];
            let b = doc_corners[(i + 1) % 4];
            painter.line_segment([a, b], Stroke::new(2.0, p.accent_hover));
        }
        paint_preview_badge(
            painter,
            doc_corners[0],
            &format!("{orig_w}×{orig_h} → {dst_w}×{dst_h} px"),
        );
    }
}

/// Hit-test the 16 control points of a 4×4 bicubic Bézier warp mesh in screen space.
pub fn hit_test_warp_control_point_ui(
    pointer: Pos2,
    grid: &[[f32; 2]; 16],
    tf: &CanvasViewTransform,
) -> Option<usize> {
    let mut best: Option<(usize, f32)> = None;
    for (idx, p) in grid.iter().enumerate() {
        let sp = tf.map_to_widget(Pos2::new(p[0], p[1]));
        let dist = pointer.distance(sp);
        if dist <= 12.0 && best.is_none_or(|(_, bd)| dist < bd) {
            best = Some((idx, dist));
        }
    }
    best.map(|(idx, _)| idx)
}

/// Paint the curved 3×3 Bézier Warp grid and its 16 draggable control points on the canvas.
///
/// Takes the 16 control points and 4 pre-evaluated horizontal + 4 pre-evaluated vertical
/// iso-curves in document coordinates (`0..=3` corresponding to `v`/`u` = `0`, `1/3`, `2/3`, `1`),
/// keeping Tier 2 free of `painter-core` Bézier evaluation dependencies.
pub fn paint_warp_overlay_ui(
    painter: &Painter,
    tf: &CanvasViewTransform,
    grid: &[[f32; 2]; 16],
    h_curves: &[&[[f32; 2]]; 4],
    v_curves: &[&[[f32; 2]]; 4],
    accent: Option<Color32>,
) {
    let accent = accent.unwrap_or_else(|| sharp_palette(painter.ctx()).accent);
    let grid_stroke = Stroke::new(1.0, accent);
    let sub_stroke = Stroke::new(
        1.0,
        Color32::from_rgba_unmultiplied(accent.r(), accent.g(), accent.b(), 145),
    );

    for curves in [h_curves, v_curves] {
        for (idx, curve) in curves.iter().enumerate() {
            let stroke = if idx == 0 || idx == 3 {
                grid_stroke
            } else {
                sub_stroke
            };
            let mut prev = None;
            for &[x, y] in *curve {
                let sp = tf.map_to_widget(Pos2::new(x, y));
                if let Some(pp) = prev {
                    painter.line_segment([pp, sp], stroke);
                }
                prev = Some(sp);
            }
        }
    }

    // Draw tangent handle stems from the 4 corners to their adjacent control points
    const STEMS: [(usize, usize); 8] = [
        (0, 1),
        (0, 4),
        (3, 2),
        (3, 7),
        (12, 8),
        (12, 13),
        (15, 11),
        (15, 14),
    ];
    for (a, b) in STEMS {
        let pa = tf.map_to_widget(Pos2::new(grid[a][0], grid[a][1]));
        let pb = tf.map_to_widget(Pos2::new(grid[b][0], grid[b][1]));
        painter.line_segment([pa, pb], sub_stroke);
    }

    // Draw all 16 control handles (squares for 4 corners, circles for tangents & interior points)
    for (idx, p) in grid.iter().enumerate() {
        let sp = tf.map_to_widget(Pos2::new(p[0], p[1]));
        let is_corner = matches!(idx, 0 | 3 | 12 | 15);
        if is_corner {
            paint_square_handle(painter, sp, 7.5, Color32::WHITE, accent);
        } else {
            painter.circle_filled(sp, 3.8, Color32::WHITE);
            painter.circle_stroke(sp, 3.8, grid_stroke);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn size_binding_two_of_three_lock_invariant() {
        let mut b = SizeBinding::new(1920, 1080, 96, true);
        assert!(b.is_locked(SizeField::Ratio));
        assert!(!b.is_locked(SizeField::Width));
        assert!(!b.is_locked(SizeField::Height));

        // Locking Width gives 2 locks: [Ratio, Width]
        b.toggle_lock(SizeField::Width);
        assert_eq!(b.locked, vec![SizeField::Ratio, SizeField::Width]);

        // Locking Height unlocks the oldest (Ratio) -> [Width, Height]
        b.toggle_lock(SizeField::Height);
        assert_eq!(b.locked, vec![SizeField::Width, SizeField::Height]);
        assert!(!b.is_locked(SizeField::Ratio));

        // Unlocking Width leaves [Height]
        b.toggle_lock(SizeField::Width);
        assert_eq!(b.locked, vec![SizeField::Height]);
    }

    #[test]
    fn size_binding_unit_conversions_and_ratio_derivation() {
        assert!((SizeUnit::Px.to_pixels(100.0, 300.0) - 100.0).abs() < 1e-4);
        assert!((SizeUnit::Pt.to_pixels(100.0, 300.0) - 100.0).abs() < 1e-4);
        assert!((SizeUnit::In.to_pixels(2.0, 300.0) - 600.0).abs() < 1e-4);
        assert!((SizeUnit::Cm.to_pixels(2.54, 300.0) - 300.0).abs() < 1e-3);
        assert!((SizeUnit::Mm.to_pixels(25.4, 300.0) - 300.0).abs() < 1e-3);
        assert!((SizeUnit::In.from_pixels(600.0, 300.0) - 2.0).abs() < 1e-4);

        let mut b = SizeBinding::new(1920, 1080, 96, true);
        b.set_field_value(SizeField::Width, 1280.0);
        assert_eq!(b.pixel_size(), [1280, 720]);

        b.toggle_lock(SizeField::Ratio);
        assert!(b.locked.is_empty());
        b.set_ratio(4.0 / 3.0);
        assert_eq!(b.pixel_size(), [1280, 960]);
    }

    #[test]
    fn ratio_parser_and_formatter() {
        assert!((parse_ratio_text("16:9").unwrap() - (16.0 / 9.0)).abs() < 1e-5);
        assert!((parse_ratio_text("1/2").unwrap() - 0.5).abs() < 1e-5);
        assert!((parse_ratio_text("4 ÷ 3").unwrap() - (4.0 / 3.0)).abs() < 1e-5);
        assert!((parse_ratio_text("1.5").unwrap() - 1.5).abs() < 1e-5);
        assert!((parse_ratio_text(" 0.75 ").unwrap() - 0.75).abs() < 1e-5);

        assert_eq!(parse_ratio_text(""), None);
        assert_eq!(parse_ratio_text("0"), None);
        assert_eq!(parse_ratio_text("-1.5"), None);
        assert_eq!(parse_ratio_text("16:0"), None);
        assert_eq!(parse_ratio_text("abc"), None);

        assert_eq!(format_ratio(1.0), "1:1");
        assert_eq!(format_ratio(16.0 / 9.0), "16:9");
        assert_eq!(format_ratio(4.0 / 3.0), "4:3");
        assert_eq!(format_ratio(0.8), "4:5");
        assert_eq!(format_ratio(1.2345), "1.235");
    }

    #[test]
    fn anchor_3x3_factors_cover_all_nine_positions() {
        assert_eq!(UiAnchor3x3::TopLeft.factors(), (0.0, 0.0));
        assert_eq!(UiAnchor3x3::TopCenter.factors(), (0.5, 0.0));
        assert_eq!(UiAnchor3x3::TopRight.factors(), (1.0, 0.0));
        assert_eq!(UiAnchor3x3::MiddleLeft.factors(), (0.0, 0.5));
        assert_eq!(UiAnchor3x3::Center.factors(), (0.5, 0.5));
        assert_eq!(UiAnchor3x3::MiddleRight.factors(), (1.0, 0.5));
        assert_eq!(UiAnchor3x3::BottomLeft.factors(), (0.0, 1.0));
        assert_eq!(UiAnchor3x3::BottomCenter.factors(), (0.5, 1.0));
        assert_eq!(UiAnchor3x3::BottomRight.factors(), (1.0, 1.0));
    }

    #[test]
    fn fit_ratio_to_grid_stays_within_source_and_multiple_of_64() {
        let [w, h] = fit_ratio_to_grid(16.0 / 9.0, [1920, 1080]);
        assert_eq!(w % 64, 0);
        assert_eq!(h % 64, 0);
        assert!(w <= 1920 && h <= 1080);

        let [pw, ph] = fit_ratio_to_grid(3.0 / 4.0, [1000, 1000]);
        assert_eq!(pw % 64, 0);
        assert_eq!(ph % 64, 0);
        assert!(pw <= 1000 && ph <= 1000);
    }

    #[test]
    fn canvas_and_image_size_dialog_bodies_render_cleanly_en_vi() {
        let ctx = egui::Context::default();
        for locale in [crate::i18n::UiLocale::En, crate::i18n::UiLocale::Vi] {
            let s = Strings::for_locale(locale);
            let mut canvas_binding = SizeBinding::new(1920, 1080, 96, false);
            let mut canvas_preset = UiCanvasPresetChoice::Free;
            let mut anchor = UiAnchor3x3::Center;
            let mut canvas_bg = UiBgChoice::KeepCurrent;

            let mut image_binding = SizeBinding::new(1920, 1080, 96, true);
            let mut image_preset = UiImagePresetChoice::Custom;
            let mut filter = UiResampleFilter::Lanczos;
            let mut mode = UiImageResizeMode::PadFill;
            let mut image_bg = UiBgChoice::Custom;

            let raw = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(900.0, 700.0))),
                ..Default::default()
            };
            let mut canvas_out = None;
            let mut image_out = None;
            let mut output = ctx.run_ui(raw, |ui| {
                ui.set_width(380.0);
                let c_props = CanvasSizeDialogUiProps {
                    orig_w: 1920,
                    orig_h: 1080,
                    orig_bg: [255, 255, 255, 255],
                    custom_rgb: [32, 64, 128],
                };
                let mut c_state = CanvasSizeDialogUiState {
                    binding: &mut canvas_binding,
                    preset: &mut canvas_preset,
                    anchor: &mut anchor,
                    bg_choice: &mut canvas_bg,
                };
                canvas_out = Some(render_canvas_size_dialog_body(
                    ui,
                    &c_props,
                    &mut c_state,
                    &s,
                ));

                ui.add_space(12.0);
                let i_props = ImageSizeDialogUiProps {
                    orig_w: 1920,
                    orig_h: 1080,
                    orig_bg: [0, 0, 0, 0],
                    custom_rgb: [200, 120, 40],
                };
                let mut i_state = ImageSizeDialogUiState {
                    binding: &mut image_binding,
                    preset: &mut image_preset,
                    filter: &mut filter,
                    mode: &mut mode,
                    bg_choice: &mut image_bg,
                };
                image_out = Some(render_image_size_dialog_body(
                    ui,
                    &i_props,
                    &mut i_state,
                    &s,
                ));
            });
            output.textures_delta.clear();
            let c_out = canvas_out.expect("canvas dialog body rendered");
            let i_out = image_out.expect("image dialog body rendered");
            assert!(!c_out.changed);
            assert!(!c_out.open_custom_picker);
            assert!(!i_out.changed);
            assert!(!i_out.open_custom_picker);
        }
    }

    #[test]
    fn preview_overlays_render_without_panicking() {
        let ctx = egui::Context::default();
        let tf =
            CanvasViewTransform::new(0.5, Pos2::new(100.0, 100.0), 0.0, Vec2::new(800.0, 600.0));
        let raw = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(800.0, 600.0))),
            ..Default::default()
        };
        let mut output = ctx.run_ui(raw, |ui| {
            let painter = ui.painter();
            paint_canvas_size_preview_overlay(painter, &tf, 1200, 900, 200, 150, [0, 0, 0, 0]);
            paint_image_size_preview_overlay(
                painter,
                &tf,
                800,
                600,
                1600,
                900,
                UiImageResizeMode::PadFill,
                [255, 255, 255, 255],
            );
            paint_image_size_preview_overlay(
                painter,
                &tf,
                800,
                600,
                400,
                300,
                UiImageResizeMode::Exact,
                [0, 0, 0, 255],
            );
        });
        let shape_count = output.shapes.len();
        output.textures_delta.clear();
        assert!(shape_count > 0);
    }

    #[test]
    fn resolve_bg_rgba_and_keep_rgb_helpers() {
        assert_eq!(keep_rgb_from_rgba([0, 0, 0, 0]), None);
        assert_eq!(keep_rgb_from_rgba([10, 20, 30, 255]), Some([10, 20, 30]));
        assert_eq!(
            resolve_bg_rgba(UiBgChoice::KeepCurrent, [9, 9, 9], [1, 2, 3, 255]),
            [1, 2, 3, 255]
        );
        assert_eq!(
            resolve_bg_rgba(UiBgChoice::Transparent, [9, 9, 9], [1, 2, 3, 255]),
            [0, 0, 0, 0]
        );
        assert_eq!(
            resolve_bg_rgba(UiBgChoice::White, [9, 9, 9], [0, 0, 0, 255]),
            [255, 255, 255, 255]
        );
        assert_eq!(
            resolve_bg_rgba(UiBgChoice::Black, [9, 9, 9], [255, 255, 255, 255]),
            [0, 0, 0, 255]
        );
        assert_eq!(
            resolve_bg_rgba(UiBgChoice::Custom, [11, 22, 33], [0, 0, 0, 0]),
            [11, 22, 33, 255]
        );
    }

    #[test]
    fn warp_overlay_and_hit_test_render_cleanly() {
        let ctx = egui::Context::default();
        let tf =
            CanvasViewTransform::new(1.0, Pos2::new(100.0, 100.0), 0.0, Vec2::new(800.0, 600.0));
        let grid: [[f32; 2]; 16] = std::array::from_fn(|i| {
            let col = (i % 4) as f32 * 100.0;
            let row = (i / 4) as f32 * 100.0;
            [col, row]
        });
        let h_buf: [[[f32; 2]; 5]; 4] = std::array::from_fn(|row| {
            let y = row as f32 * 100.0;
            std::array::from_fn(|s| [s as f32 * 75.0, y])
        });
        let v_buf: [[[f32; 2]; 5]; 4] = std::array::from_fn(|col| {
            let x = col as f32 * 100.0;
            std::array::from_fn(|s| [x, s as f32 * 75.0])
        });
        let h_curves: [&[[f32; 2]]; 4] = std::array::from_fn(|i| h_buf[i].as_slice());
        let v_curves: [&[[f32; 2]]; 4] = std::array::from_fn(|i| v_buf[i].as_slice());

        // Hit-test corner 0 and interior control point 5
        let corner0_screen = tf.map_to_widget(Pos2::new(0.0, 0.0));
        assert_eq!(
            hit_test_warp_control_point_ui(corner0_screen + Vec2::new(3.0, -3.0), &grid, &tf),
            Some(0)
        );
        let pt5_screen = tf.map_to_widget(Pos2::new(100.0, 100.0));
        assert_eq!(
            hit_test_warp_control_point_ui(pt5_screen, &grid, &tf),
            Some(5)
        );
        assert_eq!(
            hit_test_warp_control_point_ui(Pos2::new(-500.0, -500.0), &grid, &tf),
            None
        );

        let raw = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(800.0, 600.0))),
            ..Default::default()
        };
        let mut output = ctx.run_ui(raw, |ui| {
            let painter = ui.painter();
            paint_warp_overlay_ui(painter, &tf, &grid, &h_curves, &v_curves, None);
            paint_warp_overlay_ui(
                painter,
                &tf,
                &grid,
                &h_curves,
                &v_curves,
                Some(Color32::from_rgb(70, 160, 255)),
            );
        });
        let shape_count = output.shapes.len();
        output.textures_delta.clear();
        assert!(shape_count > 0);
    }
}
