//! Deep clone of Patchy's two-pane New Document dialog adapted to Krita's document model
//! (Color Model, Bit Depth, Color Profile, Background Mode, Paint Layer, Units & Saved Presets).

use egui::{
    Context, CornerRadius, Key, Pos2, Rect, ScrollArea, Sense, Stroke, StrokeKind, Ui, UiBuilder,
    Vec2,
};
use serde::{Deserialize, Serialize};

use crate::button::{ButtonVariant, sharp_button, sharp_icon_button, sharp_segmented_control};
use crate::chrome::sharp_dropdown;
use crate::dialog::{
    SharpDialogSpec, SharpDialogState, setting_row, sharp_checkbox, sharp_modal_dialog,
};
use crate::i18n::Strings;
use crate::icons::PainterIcon;
use crate::theme::sharp_palette;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PresetCategory {
    #[default]
    Screen,
    Mobile,
    Social,
    Web,
    Print,
    Photo,
    Icons,
    Saved,
}

impl PresetCategory {
    pub const BUILTIN: [Self; 7] = [
        Self::Screen,
        Self::Mobile,
        Self::Social,
        Self::Web,
        Self::Print,
        Self::Photo,
        Self::Icons,
    ];

    pub fn label(self, s: &Strings) -> &'static str {
        match self {
            Self::Screen => s.cat_screen,
            Self::Mobile => s.cat_mobile,
            Self::Social => s.cat_social,
            Self::Web => s.cat_web,
            Self::Print => s.cat_print,
            Self::Photo => s.cat_photo,
            Self::Icons => s.cat_icons,
            Self::Saved => s.cat_saved,
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DocUnit {
    #[default]
    Pixels,
    Millimeters,
    Centimeters,
    Inches,
}

impl DocUnit {
    pub const ALL: [Self; 4] = [
        Self::Pixels,
        Self::Millimeters,
        Self::Centimeters,
        Self::Inches,
    ];

    pub const fn suffix(self) -> &'static str {
        match self {
            Self::Pixels => "px",
            Self::Millimeters => "mm",
            Self::Centimeters => "cm",
            Self::Inches => "in",
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DocColorModel {
    #[default]
    Rgba,
    GrayscaleA,
    CmykProof,
}

impl DocColorModel {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Rgba => "RGB/Alpha",
            Self::GrayscaleA => "Grayscale/Alpha",
            Self::CmykProof => "CMYK Proof",
        }
    }

    pub const fn channels(self) -> u64 {
        match self {
            Self::Rgba => 4,
            Self::GrayscaleA => 2,
            Self::CmykProof => 5,
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DocBitDepth {
    #[default]
    UInt8,
    UInt16,
    Float16,
    Float32,
}

impl DocBitDepth {
    pub const fn label(self) -> &'static str {
        match self {
            Self::UInt8 => "8-bit integer",
            Self::UInt16 => "16-bit integer",
            Self::Float16 => "16-bit float (HDR)",
            Self::Float32 => "32-bit float (HDR)",
        }
    }

    pub const fn bytes_per_channel(self) -> u64 {
        match self {
            Self::UInt8 => 1,
            Self::UInt16 | Self::Float16 => 2,
            Self::Float32 => 4,
        }
    }

    pub const fn is_float(self) -> bool {
        matches!(self, Self::Float16 | Self::Float32)
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DocColorProfile {
    #[default]
    Srgb,
    SrgbLinear,
    DisplayP3,
    Rec2020,
}

impl DocColorProfile {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Srgb => "sRGB (Default)",
            Self::SrgbLinear => "sRGB Linear",
            Self::DisplayP3 => "Display P3",
            Self::Rec2020 => "Rec.2020",
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DocBgPreset {
    Transparent,
    #[default]
    White,
    Black,
}

impl DocBgPreset {
    pub const fn rgba(self) -> [u8; 4] {
        match self {
            Self::Transparent => [0, 0, 0, 0],
            Self::White => [255, 255, 255, 255],
            Self::Black => [0, 0, 0, 255],
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DocBgMode {
    #[default]
    AsFirstLayer,
    AsCanvasColor,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NewDocumentDraft {
    pub name: String,
    pub width_px: u32,
    pub height_px: u32,
    pub ppi: u32,
    pub unit: DocUnit,
    pub color_model: DocColorModel,
    pub bit_depth: DocBitDepth,
    pub color_profile: DocColorProfile,
    pub bg_preset: DocBgPreset,
    pub bg_mode: DocBgMode,
    pub add_empty_layer: bool,
}

impl Default for NewDocumentDraft {
    fn default() -> Self {
        Self {
            name: "Untitled-1".to_owned(),
            width_px: 1920,
            height_px: 1080,
            ppi: 72,
            unit: DocUnit::Pixels,
            color_model: DocColorModel::Rgba,
            bit_depth: DocBitDepth::UInt8,
            color_profile: DocColorProfile::Srgb,
            bg_preset: DocBgPreset::White,
            bg_mode: DocBgMode::AsFirstLayer,
            add_empty_layer: true,
        }
    }
}

impl NewDocumentDraft {
    pub fn estimated_layer_bytes(&self) -> u64 {
        (self.width_px as u64)
            * (self.height_px as u64)
            * self.color_model.channels()
            * self.bit_depth.bytes_per_channel()
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SavedDocumentPreset {
    pub id: String,
    pub name: String,
    pub width_px: u32,
    pub height_px: u32,
    pub ppi: u32,
    pub unit: DocUnit,
    pub color_model: DocColorModel,
    pub bit_depth: DocBitDepth,
    pub color_profile: DocColorProfile,
    pub bg_preset: DocBgPreset,
    pub bg_mode: DocBgMode,
    pub add_empty_layer: bool,
}

impl SavedDocumentPreset {
    pub fn apply_to(&self, draft: &mut NewDocumentDraft) {
        draft.width_px = self.width_px;
        draft.height_px = self.height_px;
        draft.ppi = self.ppi;
        draft.unit = self.unit;
        draft.color_model = self.color_model;
        draft.bit_depth = self.bit_depth;
        draft.color_profile = self.color_profile;
        draft.bg_preset = self.bg_preset;
        draft.bg_mode = self.bg_mode;
        draft.add_empty_layer = self.add_empty_layer;
    }

    pub fn from_draft(id: String, name: String, d: &NewDocumentDraft) -> Self {
        Self {
            id,
            name,
            width_px: d.width_px,
            height_px: d.height_px,
            ppi: d.ppi,
            unit: d.unit,
            color_model: d.color_model,
            bit_depth: d.bit_depth,
            color_profile: d.color_profile,
            bg_preset: d.bg_preset,
            bg_mode: d.bg_mode,
            add_empty_layer: d.add_empty_layer,
        }
    }

    pub fn matches_draft(&self, d: &NewDocumentDraft) -> bool {
        self.width_px == d.width_px
            && self.height_px == d.height_px
            && self.ppi == d.ppi
            && self.color_model == d.color_model
            && self.bit_depth == d.bit_depth
            && self.color_profile == d.color_profile
            && self.bg_preset == d.bg_preset
            && self.bg_mode == d.bg_mode
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct NewDocumentPersistence {
    pub last_category: PresetCategory,
    pub recent: Vec<SavedDocumentPreset>,
    pub user_presets: Vec<SavedDocumentPreset>,
}

impl NewDocumentPersistence {
    pub fn record_recent(&mut self, draft: &NewDocumentDraft) {
        self.recent.retain(|r| !r.matches_draft(draft));
        let label = format!("{}×{}", draft.width_px, draft.height_px);
        self.recent.insert(
            0,
            SavedDocumentPreset::from_draft("recent".to_owned(), label, draft),
        );
        self.recent.truncate(8);
    }

    pub fn save_user_preset(&mut self, draft: &NewDocumentDraft) -> String {
        let next_n = self.user_presets.len() + 1;
        let id = format!("user-{next_n}");
        let name = format!(
            "{}×{} {}",
            draft.width_px,
            draft.height_px,
            draft.unit.suffix()
        );
        self.user_presets
            .push(SavedDocumentPreset::from_draft(id.clone(), name, draft));
        id
    }
}

#[derive(Debug, Clone, Copy)]
pub struct BuiltinPreset {
    pub id: &'static str,
    pub category: PresetCategory,
    pub name: &'static str,
    pub width_px: u32,
    pub height_px: u32,
    pub ppi: u32,
    pub unit: DocUnit,
}

pub const BUILTIN_PRESETS: &[BuiltinPreset] = &[
    // Screen
    BuiltinPreset {
        id: "screen-default",
        category: PresetCategory::Screen,
        name: "Default",
        width_px: 1024,
        height_px: 768,
        ppi: 72,
        unit: DocUnit::Pixels,
    },
    BuiltinPreset {
        id: "screen-720p",
        category: PresetCategory::Screen,
        name: "720p",
        width_px: 1280,
        height_px: 720,
        ppi: 72,
        unit: DocUnit::Pixels,
    },
    BuiltinPreset {
        id: "screen-1080p",
        category: PresetCategory::Screen,
        name: "1080p",
        width_px: 1920,
        height_px: 1080,
        ppi: 72,
        unit: DocUnit::Pixels,
    },
    BuiltinPreset {
        id: "screen-1440p",
        category: PresetCategory::Screen,
        name: "1440p",
        width_px: 2560,
        height_px: 1440,
        ppi: 72,
        unit: DocUnit::Pixels,
    },
    BuiltinPreset {
        id: "screen-4k",
        category: PresetCategory::Screen,
        name: "4K UHD",
        width_px: 3840,
        height_px: 2160,
        ppi: 72,
        unit: DocUnit::Pixels,
    },
    BuiltinPreset {
        id: "screen-8k",
        category: PresetCategory::Screen,
        name: "8K UHD",
        width_px: 7680,
        height_px: 4320,
        ppi: 72,
        unit: DocUnit::Pixels,
    },
    BuiltinPreset {
        id: "screen-ultrawide",
        category: PresetCategory::Screen,
        name: "Ultrawide",
        width_px: 3440,
        height_px: 1440,
        ppi: 72,
        unit: DocUnit::Pixels,
    },
    BuiltinPreset {
        id: "screen-square-2048",
        category: PresetCategory::Screen,
        name: "Square 2K",
        width_px: 2048,
        height_px: 2048,
        ppi: 72,
        unit: DocUnit::Pixels,
    },
    // Mobile
    BuiltinPreset {
        id: "mob-iphone16",
        category: PresetCategory::Mobile,
        name: "iPhone 16",
        width_px: 1179,
        height_px: 2556,
        ppi: 72,
        unit: DocUnit::Pixels,
    },
    BuiltinPreset {
        id: "mob-iphone16pm",
        category: PresetCategory::Mobile,
        name: "iPhone 16 Pro Max",
        width_px: 1320,
        height_px: 2868,
        ppi: 72,
        unit: DocUnit::Pixels,
    },
    BuiltinPreset {
        id: "mob-android-fhd",
        category: PresetCategory::Mobile,
        name: "Android FHD",
        width_px: 1080,
        height_px: 1920,
        ppi: 72,
        unit: DocUnit::Pixels,
    },
    BuiltinPreset {
        id: "mob-android-tall",
        category: PresetCategory::Mobile,
        name: "Android Phone",
        width_px: 1080,
        height_px: 2400,
        ppi: 72,
        unit: DocUnit::Pixels,
    },
    BuiltinPreset {
        id: "mob-ipad11",
        category: PresetCategory::Mobile,
        name: "iPad 11\"",
        width_px: 1640,
        height_px: 2360,
        ppi: 72,
        unit: DocUnit::Pixels,
    },
    BuiltinPreset {
        id: "mob-ipadpro",
        category: PresetCategory::Mobile,
        name: "iPad Pro 13\"",
        width_px: 2064,
        height_px: 2752,
        ppi: 72,
        unit: DocUnit::Pixels,
    },
    // Social
    BuiltinPreset {
        id: "soc-post",
        category: PresetCategory::Social,
        name: "Social Post",
        width_px: 1080,
        height_px: 1080,
        ppi: 72,
        unit: DocUnit::Pixels,
    },
    BuiltinPreset {
        id: "soc-portrait",
        category: PresetCategory::Social,
        name: "Portrait Post",
        width_px: 1080,
        height_px: 1350,
        ppi: 72,
        unit: DocUnit::Pixels,
    },
    BuiltinPreset {
        id: "soc-story",
        category: PresetCategory::Social,
        name: "Story / Reel",
        width_px: 1080,
        height_px: 1920,
        ppi: 72,
        unit: DocUnit::Pixels,
    },
    BuiltinPreset {
        id: "soc-yt-thumb",
        category: PresetCategory::Social,
        name: "YouTube Thumb",
        width_px: 1280,
        height_px: 720,
        ppi: 72,
        unit: DocUnit::Pixels,
    },
    BuiltinPreset {
        id: "soc-yt-banner",
        category: PresetCategory::Social,
        name: "YouTube Banner",
        width_px: 2560,
        height_px: 1440,
        ppi: 72,
        unit: DocUnit::Pixels,
    },
    BuiltinPreset {
        id: "soc-x-header",
        category: PresetCategory::Social,
        name: "X Header",
        width_px: 1500,
        height_px: 500,
        ppi: 72,
        unit: DocUnit::Pixels,
    },
    // Web
    BuiltinPreset {
        id: "web-page",
        category: PresetCategory::Web,
        name: "Web Page",
        width_px: 1440,
        height_px: 900,
        ppi: 72,
        unit: DocUnit::Pixels,
    },
    BuiltinPreset {
        id: "web-og",
        category: PresetCategory::Web,
        name: "Link Preview",
        width_px: 1200,
        height_px: 630,
        ppi: 72,
        unit: DocUnit::Pixels,
    },
    BuiltinPreset {
        id: "web-email",
        category: PresetCategory::Web,
        name: "Email Header",
        width_px: 600,
        height_px: 200,
        ppi: 72,
        unit: DocUnit::Pixels,
    },
    BuiltinPreset {
        id: "web-leader",
        category: PresetCategory::Web,
        name: "Leaderboard Ad",
        width_px: 728,
        height_px: 90,
        ppi: 72,
        unit: DocUnit::Pixels,
    },
    BuiltinPreset {
        id: "web-mrec",
        category: PresetCategory::Web,
        name: "Medium Rect Ad",
        width_px: 300,
        height_px: 250,
        ppi: 72,
        unit: DocUnit::Pixels,
    },
    // Print (300 PPI)
    BuiltinPreset {
        id: "print-a6",
        category: PresetCategory::Print,
        name: "A6",
        width_px: 1240,
        height_px: 1748,
        ppi: 300,
        unit: DocUnit::Millimeters,
    },
    BuiltinPreset {
        id: "print-a5",
        category: PresetCategory::Print,
        name: "A5",
        width_px: 1748,
        height_px: 2480,
        ppi: 300,
        unit: DocUnit::Millimeters,
    },
    BuiltinPreset {
        id: "print-a4",
        category: PresetCategory::Print,
        name: "A4",
        width_px: 2480,
        height_px: 3508,
        ppi: 300,
        unit: DocUnit::Millimeters,
    },
    BuiltinPreset {
        id: "print-a3",
        category: PresetCategory::Print,
        name: "A3",
        width_px: 3508,
        height_px: 4961,
        ppi: 300,
        unit: DocUnit::Millimeters,
    },
    BuiltinPreset {
        id: "print-a2",
        category: PresetCategory::Print,
        name: "A2",
        width_px: 4961,
        height_px: 7016,
        ppi: 300,
        unit: DocUnit::Millimeters,
    },
    BuiltinPreset {
        id: "print-letter",
        category: PresetCategory::Print,
        name: "US Letter",
        width_px: 2550,
        height_px: 3300,
        ppi: 300,
        unit: DocUnit::Inches,
    },
    BuiltinPreset {
        id: "print-legal",
        category: PresetCategory::Print,
        name: "US Legal",
        width_px: 2550,
        height_px: 4200,
        ppi: 300,
        unit: DocUnit::Inches,
    },
    BuiltinPreset {
        id: "print-tabloid",
        category: PresetCategory::Print,
        name: "Tabloid",
        width_px: 3300,
        height_px: 5100,
        ppi: 300,
        unit: DocUnit::Inches,
    },
    // Photo (300 PPI)
    BuiltinPreset {
        id: "photo-4x6",
        category: PresetCategory::Photo,
        name: "4 × 6 in",
        width_px: 1800,
        height_px: 1200,
        ppi: 300,
        unit: DocUnit::Inches,
    },
    BuiltinPreset {
        id: "photo-5x7",
        category: PresetCategory::Photo,
        name: "5 × 7 in",
        width_px: 2100,
        height_px: 1500,
        ppi: 300,
        unit: DocUnit::Inches,
    },
    BuiltinPreset {
        id: "photo-8x10",
        category: PresetCategory::Photo,
        name: "8 × 10 in",
        width_px: 3000,
        height_px: 2400,
        ppi: 300,
        unit: DocUnit::Inches,
    },
    BuiltinPreset {
        id: "photo-10x15",
        category: PresetCategory::Photo,
        name: "10 × 15 cm",
        width_px: 1772,
        height_px: 1181,
        ppi: 300,
        unit: DocUnit::Centimeters,
    },
    BuiltinPreset {
        id: "photo-3x2",
        category: PresetCategory::Photo,
        name: "Photo 3:2",
        width_px: 6000,
        height_px: 4000,
        ppi: 300,
        unit: DocUnit::Pixels,
    },
    // Icons & Games
    BuiltinPreset {
        id: "icon-1024",
        category: PresetCategory::Icons,
        name: "App Icon 1024",
        width_px: 1024,
        height_px: 1024,
        ppi: 72,
        unit: DocUnit::Pixels,
    },
    BuiltinPreset {
        id: "icon-512",
        category: PresetCategory::Icons,
        name: "App Icon 512",
        width_px: 512,
        height_px: 512,
        ppi: 72,
        unit: DocUnit::Pixels,
    },
    BuiltinPreset {
        id: "tex-2048",
        category: PresetCategory::Icons,
        name: "Texture 2K",
        width_px: 2048,
        height_px: 2048,
        ppi: 72,
        unit: DocUnit::Pixels,
    },
    BuiltinPreset {
        id: "tex-4096",
        category: PresetCategory::Icons,
        name: "Texture 4K",
        width_px: 4096,
        height_px: 4096,
        ppi: 72,
        unit: DocUnit::Pixels,
    },
    BuiltinPreset {
        id: "sprite-512",
        category: PresetCategory::Icons,
        name: "Sprite Sheet",
        width_px: 512,
        height_px: 512,
        ppi: 72,
        unit: DocUnit::Pixels,
    },
    BuiltinPreset {
        id: "tile-64",
        category: PresetCategory::Icons,
        name: "Pixel Tile 64",
        width_px: 64,
        height_px: 64,
        ppi: 72,
        unit: DocUnit::Pixels,
    },
];

pub fn px_to_unit(px: u32, ppi: u32, unit: DocUnit) -> f64 {
    let ppi = ppi.max(1) as f64;
    match unit {
        DocUnit::Pixels => px as f64,
        DocUnit::Inches => px as f64 / ppi,
        DocUnit::Centimeters => (px as f64 / ppi) * 2.54,
        DocUnit::Millimeters => (px as f64 / ppi) * 25.4,
    }
}

pub fn unit_to_px(val: f64, ppi: u32, unit: DocUnit) -> u32 {
    let ppi = ppi.max(1) as f64;
    let px = match unit {
        DocUnit::Pixels => val,
        DocUnit::Inches => val * ppi,
        DocUnit::Centimeters => (val / 2.54) * ppi,
        DocUnit::Millimeters => (val / 25.4) * ppi,
    };
    px.round().clamp(16.0, 30000.0) as u32
}

pub fn format_unit_dim(px: u32, ppi: u32, unit: DocUnit) -> String {
    match unit {
        DocUnit::Pixels => format!("{px}"),
        DocUnit::Millimeters => format!("{:.0}", px_to_unit(px, ppi, unit)),
        DocUnit::Centimeters | DocUnit::Inches => {
            let v = px_to_unit(px, ppi, unit);
            let s = format!("{v:.1}");
            s.strip_suffix(".0").unwrap_or(&s).to_owned()
        }
    }
}

pub fn format_size_label(w: u32, h: u32, ppi: u32, unit: DocUnit) -> String {
    format!(
        "{} × {} {}",
        format_unit_dim(w, ppi, unit),
        format_unit_dim(h, ppi, unit),
        unit.suffix()
    )
}

pub fn format_bytes_human(bytes: u64) -> String {
    if bytes >= 1024 * 1024 {
        format!("{:.1} MiB", bytes as f64 / (1024.0 * 1024.0))
    } else {
        format!("{:.0} KiB", (bytes as f64 / 1024.0).max(1.0))
    }
}

/// Patchy's multi-word preset search rule: every whitespace-separated token must appear
/// in preset name, group name, or (if token contains a digit) its pixel/unit size.
pub fn preset_matches_search(
    name: &str,
    group_name: &str,
    width_px: u32,
    height_px: u32,
    shown_size: &str,
    query: &str,
) -> bool {
    let q = query.trim();
    if q.is_empty() {
        return true;
    }
    let name_l = name.to_ascii_lowercase();
    let group_l = group_name.to_ascii_lowercase();
    let shown_l = shown_size.to_ascii_lowercase();
    let px_a = format!("{width_px}x{height_px}");
    let px_b = format!("{width_px} x {height_px}");
    q.split_whitespace().all(|word| {
        let w = word.to_ascii_lowercase();
        let has_digit = w.chars().any(|c| c.is_ascii_digit());
        name_l.contains(&w)
            || group_l.contains(&w)
            || (has_digit && (px_a.contains(&w) || px_b.contains(&w) || shown_l.contains(&w)))
    })
}

pub struct NewDocumentDialogState {
    pub dialog: SharpDialogState,
    pub search: String,
    pub category: PresetCategory,
    pub selected_preset_id: String,
    pub draft: NewDocumentDraft,
    width_text: String,
    height_text: String,
    ppi_text: String,
}

impl Default for NewDocumentDialogState {
    fn default() -> Self {
        let draft = NewDocumentDraft::default();
        Self {
            dialog: SharpDialogState::new(Vec2::new(880.0, 560.0), Vec2::new(720.0, 440.0)),
            search: String::new(),
            category: PresetCategory::Screen,
            selected_preset_id: "screen-1080p".to_owned(),
            width_text: format!("{}", draft.width_px),
            height_text: format!("{}", draft.height_px),
            ppi_text: format!("{}", draft.ppi),
            draft,
        }
    }
}

impl NewDocumentDialogState {
    pub fn open(&mut self, default_name: String, persistence: &NewDocumentPersistence) {
        self.search.clear();
        self.category = if persistence.last_category == PresetCategory::Saved
            && persistence.user_presets.is_empty()
        {
            PresetCategory::Screen
        } else {
            persistence.last_category
        };
        if let Some(last) = persistence.recent.first() {
            last.apply_to(&mut self.draft);
            self.selected_preset_id = "recent-0".to_owned();
        } else {
            self.draft = NewDocumentDraft::default();
            self.selected_preset_id = "screen-1080p".to_owned();
        }
        self.draft.name = default_name;
        self.sync_texts_from_draft();
        self.dialog.request_auto_fit();
    }

    fn sync_texts_from_draft(&mut self) {
        self.width_text = format_unit_dim(self.draft.width_px, self.draft.ppi, self.draft.unit);
        self.height_text = format_unit_dim(self.draft.height_px, self.draft.ppi, self.draft.unit);
        self.ppi_text = format!("{}", self.draft.ppi);
    }
}

#[derive(Debug, Default)]
pub struct NewDocumentOutcome {
    pub create: Option<NewDocumentDraft>,
    pub cancel: bool,
    pub persistence_dirty: bool,
}

/// Render the two-pane Patchy-style + Krita-backed New Document modal dialog.
pub fn show_new_document_dialog(
    ctx: &Context,
    state: &mut NewDocumentDialogState,
    persistence: &mut NewDocumentPersistence,
    s: &Strings,
) -> NewDocumentOutcome {
    let mut out = NewDocumentOutcome::default();
    let mut double_click_create = false;
    let mut save_preset_clicked = false;
    let mut delete_saved_id: Option<String> = None;

    let spec = SharpDialogSpec {
        id: "new_document_dialog",
        title: s.new_doc_title,
        ok_label: s.new_doc_create,
        cancel_label: s.dialog_cancel,
        reset_label: Some(s.dialog_reset),
        live_preview_label: None,
        dim_backdrop: true,
    };

    let mut dialog = std::mem::take(&mut state.dialog);
    let dlg_out = sharp_modal_dialog(ctx, &mut dialog, &spec, None, |ui| {
        let p = sharp_palette(ui.ctx());
        let total_w = ui.available_width();

        // 1. Top Row: Search input + single-row Category Chips
        ui.horizontal(|ui| {
            let search_w = (total_w * 0.28).clamp(160.0, 260.0);
            let sr = ui.add_sized(
                Vec2::new(search_w, 24.0),
                egui::TextEdit::singleline(&mut state.search).hint_text(s.new_doc_search_hint),
            );
            if sr.has_focus() && ui.ctx().input(|i| i.key_pressed(Key::Escape)) {
                state.search.clear();
            }
            ui.add_space(6.0);

            let searching = !state.search.trim().is_empty();
            for cat in PresetCategory::BUILTIN {
                let active = !searching && state.category == cat;
                if category_chip(ui, cat.label(s), active) {
                    state.search.clear();
                    state.category = cat;
                    persistence.last_category = cat;
                    out.persistence_dirty = true;
                }
            }
            if !persistence.user_presets.is_empty() {
                let active = !searching && state.category == PresetCategory::Saved;
                if category_chip(ui, PresetCategory::Saved.label(s), active) {
                    state.search.clear();
                    state.category = PresetCategory::Saved;
                    persistence.last_category = PresetCategory::Saved;
                    out.persistence_dirty = true;
                }
            }
        });

        ui.add_space(10.0);

        // 2. Two-Pane Body: Left Preset Grid (~60%) | Right Details Pane (~40%)
        let gap = 12.0;
        let left_w = ((total_w - gap) * 0.59).floor().max(360.0);
        let right_w = (total_w - gap - left_w).floor().max(260.0);
        let body_h = 410.0;
        let (body_rect, _) = ui.allocate_exact_size(Vec2::new(total_w, body_h), Sense::hover());

        let left_rect = Rect::from_min_size(body_rect.min, Vec2::new(left_w, body_h));
        let right_rect = Rect::from_min_size(
            Pos2::new(left_rect.right() + gap, body_rect.top()),
            Vec2::new(right_w, body_h),
        );

        // --- LEFT PANE: Framed Recent Row + Preset Card Grid ---
        ui.painter()
            .rect_filled(left_rect, CornerRadius::ZERO, p.bg_app);
        ui.painter().rect_stroke(
            left_rect,
            CornerRadius::ZERO,
            Stroke::new(1.0, p.border),
            StrokeKind::Inside,
        );

        let left_inner = left_rect.shrink(8.0);
        ui.scope_builder(UiBuilder::new().max_rect(left_inner), |ui| {
            // Recent Row (up to 4 cards)
            if !persistence.recent.is_empty() {
                ui.label(
                    egui::RichText::new(s.new_doc_recent)
                        .small()
                        .color(p.text_muted),
                );
                ui.add_space(4.0);
                let cols = 4usize;
                let card_gap = 6.0;
                let card_w = ((left_inner.width() - card_gap * (cols - 1) as f32) / cols as f32)
                    .floor()
                    .max(76.0);
                let card_h = 84.0;
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = card_gap;
                    for (idx, rec) in persistence.recent.iter().take(cols).enumerate() {
                        let cid = format!("recent-{idx}");
                        let sel = state.selected_preset_id == cid;
                        let sz_lbl =
                            format_size_label(rec.width_px, rec.height_px, rec.ppi, rec.unit);
                        let ppi_lbl = format!("{} PPI", rec.ppi);
                        let (clicked, dbl) = paint_preset_card(
                            ui,
                            &cid,
                            &rec.name,
                            &sz_lbl,
                            &ppi_lbl,
                            rec.width_px,
                            rec.height_px,
                            Vec2::new(card_w, card_h),
                            sel,
                        );
                        if clicked || dbl {
                            rec.apply_to(&mut state.draft);
                            state.selected_preset_id = cid;
                            state.sync_texts_from_draft();
                        }
                        if dbl {
                            double_click_create = true;
                        }
                    }
                });
                ui.add_space(6.0);
                let sep_y = ui.cursor().top();
                ui.painter().line_segment(
                    [
                        Pos2::new(left_inner.left(), sep_y),
                        Pos2::new(left_inner.right(), sep_y),
                    ],
                    Stroke::new(1.0, p.border),
                );
                ui.add_space(6.0);
            }

            // Group caption
            let searching = !state.search.trim().is_empty();
            let caption = if searching {
                s.new_doc_search_results
            } else {
                state.category.label(s)
            };
            ui.label(egui::RichText::new(caption).small().color(p.text_muted));
            ui.add_space(4.0);

            // Grid of Preset Cards
            ScrollArea::vertical()
                .id_salt("new_doc_preset_grid_scroll")
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    let cols = 4usize;
                    let card_gap = 6.0;
                    let card_w = ((ui.available_width() - card_gap * (cols - 1) as f32 - 4.0)
                        / cols as f32)
                        .floor()
                        .max(76.0);
                    let card_h = 88.0;

                    enum CardEntry<'a> {
                        Builtin(&'a BuiltinPreset),
                        User(&'a SavedDocumentPreset),
                    }
                    let mut entries: Vec<CardEntry<'_>> = Vec::new();
                    if searching {
                        for bp in BUILTIN_PRESETS {
                            let shown =
                                format_size_label(bp.width_px, bp.height_px, bp.ppi, bp.unit);
                            if preset_matches_search(
                                bp.name,
                                bp.category.label(s),
                                bp.width_px,
                                bp.height_px,
                                &shown,
                                &state.search,
                            ) {
                                entries.push(CardEntry::Builtin(bp));
                            }
                        }
                        for up in &persistence.user_presets {
                            let shown =
                                format_size_label(up.width_px, up.height_px, up.ppi, up.unit);
                            if preset_matches_search(
                                &up.name,
                                s.cat_saved,
                                up.width_px,
                                up.height_px,
                                &shown,
                                &state.search,
                            ) {
                                entries.push(CardEntry::User(up));
                            }
                        }
                    } else if state.category == PresetCategory::Saved {
                        for up in &persistence.user_presets {
                            entries.push(CardEntry::User(up));
                        }
                    } else {
                        for bp in BUILTIN_PRESETS
                            .iter()
                            .filter(|p| p.category == state.category)
                        {
                            entries.push(CardEntry::Builtin(bp));
                        }
                    }

                    for row in entries.chunks(cols) {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = card_gap;
                            for entry in row {
                                match entry {
                                    CardEntry::Builtin(bp) => {
                                        let sel = state.selected_preset_id == bp.id;
                                        let sz = format_size_label(
                                            bp.width_px,
                                            bp.height_px,
                                            bp.ppi,
                                            bp.unit,
                                        );
                                        let ppi = format!("{} PPI", bp.ppi);
                                        let (clicked, dbl) = paint_preset_card(
                                            ui,
                                            bp.id,
                                            bp.name,
                                            &sz,
                                            &ppi,
                                            bp.width_px,
                                            bp.height_px,
                                            Vec2::new(card_w, card_h),
                                            sel,
                                        );
                                        if clicked || dbl {
                                            state.draft.width_px = bp.width_px;
                                            state.draft.height_px = bp.height_px;
                                            state.draft.ppi = bp.ppi;
                                            state.draft.unit = bp.unit;
                                            state.selected_preset_id = bp.id.to_owned();
                                            state.sync_texts_from_draft();
                                        }
                                        if dbl {
                                            double_click_create = true;
                                        }
                                    }
                                    CardEntry::User(up) => {
                                        let sel = state.selected_preset_id == up.id;
                                        let sz = format_size_label(
                                            up.width_px,
                                            up.height_px,
                                            up.ppi,
                                            up.unit,
                                        );
                                        let ppi = format!("{} PPI", up.ppi);
                                        let (clicked, dbl) = paint_preset_card(
                                            ui,
                                            &up.id,
                                            &up.name,
                                            &sz,
                                            &ppi,
                                            up.width_px,
                                            up.height_px,
                                            Vec2::new(card_w, card_h),
                                            sel,
                                        );
                                        if clicked || dbl {
                                            up.apply_to(&mut state.draft);
                                            state.selected_preset_id = up.id.clone();
                                            state.sync_texts_from_draft();
                                        }
                                        if dbl {
                                            double_click_create = true;
                                        }
                                    }
                                }
                            }
                        });
                        ui.add_space(card_gap);
                    }
                });
        });

        // --- RIGHT PANE: Document Details & Krita Color/Layer Settings ---
        ui.scope_builder(UiBuilder::new().max_rect(right_rect), |ui| {
            ui.set_width(right_w);

            // Name
            setting_row(ui, s.new_doc_name, |ui| {
                let w = ui.available_width();
                ui.add_sized(
                    Vec2::new(w, 22.0),
                    egui::TextEdit::singleline(&mut state.draft.name),
                );
            });
            ui.add_space(4.0);

            // Width + Unit
            setting_row(ui, s.new_doc_width, |ui| {
                let w = ui.available_width();
                let unit_w = 64.0;
                let prev_unit = state.draft.unit;
                sharp_dropdown(
                    ui,
                    "new_doc_unit",
                    &mut state.draft.unit,
                    &[
                        (DocUnit::Pixels, "px"),
                        (DocUnit::Millimeters, "mm"),
                        (DocUnit::Centimeters, "cm"),
                        (DocUnit::Inches, "in"),
                    ],
                    unit_w,
                );
                if state.draft.unit != prev_unit {
                    state.sync_texts_from_draft();
                }
                ui.add_space(4.0);
                let num_w = (w - unit_w - 4.0).max(60.0);
                let resp = ui.add_sized(
                    Vec2::new(num_w, 22.0),
                    egui::TextEdit::singleline(&mut state.width_text),
                );
                if resp.changed()
                    && let Ok(v) = state.width_text.trim().parse::<f64>()
                    && v > 0.0
                {
                    state.draft.width_px = unit_to_px(v, state.draft.ppi, state.draft.unit);
                    state.selected_preset_id.clear();
                }
            });
            ui.add_space(4.0);

            // Height + Swap Orientation
            setting_row(ui, s.new_doc_height, |ui| {
                let w = ui.available_width();
                let swap_w = 64.0;
                if sharp_icon_button(
                    ui,
                    PainterIcon::SwapColors,
                    Vec2::new(swap_w, 22.0),
                    false,
                    s.new_doc_swap_orientation,
                )
                .clicked()
                {
                    std::mem::swap(&mut state.draft.width_px, &mut state.draft.height_px);
                    state.sync_texts_from_draft();
                    state.selected_preset_id.clear();
                }
                ui.add_space(4.0);
                let num_w = (w - swap_w - 4.0).max(60.0);
                let resp = ui.add_sized(
                    Vec2::new(num_w, 22.0),
                    egui::TextEdit::singleline(&mut state.height_text),
                );
                if resp.changed()
                    && let Ok(v) = state.height_text.trim().parse::<f64>()
                    && v > 0.0
                {
                    state.draft.height_px = unit_to_px(v, state.draft.ppi, state.draft.unit);
                    state.selected_preset_id.clear();
                }
            });
            ui.add_space(4.0);

            // Resolution (PPI)
            setting_row(ui, s.new_doc_resolution, |ui| {
                let w = ui.available_width();
                ui.label(egui::RichText::new("PPI").color(p.text_muted));
                ui.add_space(6.0);
                let resp = ui.add_sized(
                    Vec2::new((w - 30.0).max(60.0), 22.0),
                    egui::TextEdit::singleline(&mut state.ppi_text),
                );
                if resp.changed()
                    && let Ok(v) = state.ppi_text.trim().parse::<u32>()
                    && (36..=1200).contains(&v)
                {
                    state.draft.ppi = v;
                    state.selected_preset_id.clear();
                }
            });

            ui.add_space(6.0);
            let sep1 = ui.cursor().top();
            ui.painter().line_segment(
                [
                    Pos2::new(right_rect.left(), sep1),
                    Pos2::new(right_rect.right(), sep1),
                ],
                Stroke::new(1.0, p.border),
            );
            ui.add_space(6.0);

            // Krita Color Model
            setting_row(ui, s.new_doc_color_model, |ui| {
                let w = ui.available_width();
                sharp_dropdown(
                    ui,
                    "new_doc_color_model",
                    &mut state.draft.color_model,
                    &[
                        (DocColorModel::Rgba, DocColorModel::Rgba.label()),
                        (DocColorModel::GrayscaleA, DocColorModel::GrayscaleA.label()),
                        (DocColorModel::CmykProof, DocColorModel::CmykProof.label()),
                    ],
                    w,
                );
            });
            ui.add_space(4.0);

            // Krita Bit Depth (auto-switches profile between sRGB & sRGB Linear)
            setting_row(ui, s.new_doc_bit_depth, |ui| {
                let w = ui.available_width();
                let prev = state.draft.bit_depth;
                sharp_dropdown(
                    ui,
                    "new_doc_bit_depth",
                    &mut state.draft.bit_depth,
                    &[
                        (DocBitDepth::UInt8, DocBitDepth::UInt8.label()),
                        (DocBitDepth::UInt16, DocBitDepth::UInt16.label()),
                        (DocBitDepth::Float16, DocBitDepth::Float16.label()),
                        (DocBitDepth::Float32, DocBitDepth::Float32.label()),
                    ],
                    w,
                );
                if state.draft.bit_depth != prev {
                    state.draft.color_profile = if state.draft.bit_depth.is_float() {
                        DocColorProfile::SrgbLinear
                    } else {
                        DocColorProfile::Srgb
                    };
                }
            });
            ui.add_space(4.0);

            // Krita Color Profile
            setting_row(ui, s.new_doc_color_profile, |ui| {
                let w = ui.available_width();
                sharp_dropdown(
                    ui,
                    "new_doc_color_profile",
                    &mut state.draft.color_profile,
                    &[
                        (DocColorProfile::Srgb, DocColorProfile::Srgb.label()),
                        (
                            DocColorProfile::SrgbLinear,
                            DocColorProfile::SrgbLinear.label(),
                        ),
                        (
                            DocColorProfile::DisplayP3,
                            DocColorProfile::DisplayP3.label(),
                        ),
                        (DocColorProfile::Rec2020, DocColorProfile::Rec2020.label()),
                    ],
                    w,
                );
            });

            ui.add_space(6.0);
            let sep2 = ui.cursor().top();
            ui.painter().line_segment(
                [
                    Pos2::new(right_rect.left(), sep2),
                    Pos2::new(right_rect.right(), sep2),
                ],
                Stroke::new(1.0, p.border),
            );
            ui.add_space(6.0);

            // Background Color (Dropdown)
            setting_row(ui, s.new_doc_background, |ui| {
                let w = ui.available_width();
                sharp_dropdown(
                    ui,
                    "new_doc_bg_dropdown",
                    &mut state.draft.bg_preset,
                    &[
                        (DocBgPreset::White, s.new_doc_bg_white),
                        (DocBgPreset::Black, s.new_doc_bg_black),
                        (DocBgPreset::Transparent, s.new_doc_bg_transparent),
                    ],
                    w,
                );
            });
            ui.add_space(4.0);

            // Krita Background Mode
            setting_row(ui, s.new_doc_bg_mode, |ui| {
                sharp_segmented_control(
                    ui,
                    &mut state.draft.bg_mode,
                    &[
                        (DocBgMode::AsFirstLayer, s.new_doc_bg_first_layer),
                        (DocBgMode::AsCanvasColor, s.new_doc_bg_canvas_color),
                    ],
                    22.0,
                );
            });
            ui.add_space(6.0);

            // Empty Paint Layer checkbox
            if state.draft.bg_mode == DocBgMode::AsFirstLayer {
                sharp_checkbox(
                    ui,
                    &mut state.draft.add_empty_layer,
                    s.new_doc_add_empty_layer,
                );
            }

            ui.add_space(8.0);
            let sep3 = ui.cursor().top();
            ui.painter().line_segment(
                [
                    Pos2::new(right_rect.left(), sep3),
                    Pos2::new(right_rect.right(), sep3),
                ],
                Stroke::new(1.0, p.border),
            );
            ui.add_space(8.0);

            // Save Preset / Delete Saved + Summary (size, print dims, RAM/layer)
            let is_selected_saved = state.selected_preset_id.starts_with("user-");
            ui.horizontal(|ui| {
                if sharp_button(
                    ui,
                    s.new_doc_save_preset,
                    Some(PainterIcon::Save),
                    ButtonVariant::Secondary,
                    Vec2::new(96.0, 26.0),
                )
                .clicked()
                {
                    save_preset_clicked = true;
                }
                if is_selected_saved
                    && sharp_button(
                        ui,
                        s.new_doc_delete_preset,
                        Some(PainterIcon::Trash),
                        ButtonVariant::Danger,
                        Vec2::new(72.0, 26.0),
                    )
                    .clicked()
                {
                    delete_saved_id = Some(state.selected_preset_id.clone());
                }
            });
            ui.add_space(6.0);
            let print_in_w = px_to_unit(state.draft.width_px, state.draft.ppi, DocUnit::Inches);
            let print_in_h = px_to_unit(state.draft.height_px, state.draft.ppi, DocUnit::Inches);
            let ram = format_bytes_human(state.draft.estimated_layer_bytes());
            ui.label(
                egui::RichText::new(format!(
                    "{} × {} px · {:.1} × {:.1} in · {}{}",
                    state.draft.width_px,
                    state.draft.height_px,
                    print_in_w,
                    print_in_h,
                    ram,
                    s.new_doc_per_layer
                ))
                .small()
                .color(p.text_secondary),
            );
        });
    });
    state.dialog = dialog;

    if save_preset_clicked {
        let id = persistence.save_user_preset(&state.draft);
        state.category = PresetCategory::Saved;
        persistence.last_category = PresetCategory::Saved;
        state.selected_preset_id = id;
        out.persistence_dirty = true;
    }

    if let Some(del_id) = delete_saved_id {
        persistence.user_presets.retain(|p| p.id != del_id);
        state.selected_preset_id.clear();
        if persistence.user_presets.is_empty() && state.category == PresetCategory::Saved {
            state.category = PresetCategory::Screen;
            persistence.last_category = PresetCategory::Screen;
        }
        out.persistence_dirty = true;
    }

    if dlg_out.reset {
        let keep_name = state.draft.name.clone();
        state.draft = NewDocumentDraft {
            name: keep_name,
            ..NewDocumentDraft::default()
        };
        state.selected_preset_id = "screen-1080p".to_owned();
        state.sync_texts_from_draft();
    } else if dlg_out.ok || double_click_create {
        persistence.record_recent(&state.draft);
        out.persistence_dirty = true;
        out.create = Some(state.draft.clone());
    } else if dlg_out.cancel {
        out.cancel = true;
    }

    out
}

fn category_chip(ui: &mut Ui, label: &str, active: bool) -> bool {
    let p = sharp_palette(ui.ctx());
    let font = egui::TextStyle::Small.resolve(ui.style());
    let galley = ui.painter().layout_no_wrap(
        label.to_owned(),
        font,
        if active {
            p.accent_text
        } else {
            p.text_secondary
        },
    );
    let size = Vec2::new(galley.size().x + 14.0, 24.0);
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    let bg = if active {
        p.accent
    } else if resp.hovered() {
        p.bg_hover
    } else {
        p.bg_elevated
    };
    let border = if active { p.accent } else { p.border };
    ui.painter().rect_filled(rect, CornerRadius::ZERO, bg);
    ui.painter().rect_stroke(
        rect,
        CornerRadius::ZERO,
        Stroke::new(1.0, border),
        StrokeKind::Inside,
    );
    ui.painter().galley(
        Pos2::new(
            rect.center().x - galley.size().x * 0.5,
            rect.center().y - galley.size().y * 0.5,
        ),
        galley,
        if active {
            p.accent_text
        } else {
            p.text_secondary
        },
    );
    resp.clicked()
}

#[allow(clippy::too_many_arguments)]
fn paint_preset_card(
    ui: &mut Ui,
    id: &str,
    name: &str,
    size_label: &str,
    ppi_label: &str,
    width_px: u32,
    height_px: u32,
    size: Vec2,
    selected: bool,
) -> (bool, bool) {
    let p = sharp_palette(ui.ctx());
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    let _ = ui.scope_id().with(id);

    if ui.is_rect_visible(rect) {
        let bg = if selected {
            p.bg_selected
        } else if resp.hovered() {
            p.bg_hover
        } else {
            p.bg_surface
        };
        let border = if selected {
            p.accent
        } else if resp.hovered() {
            p.border_strong
        } else {
            p.border
        };
        let painter = ui.painter();
        painter.rect_filled(rect, CornerRadius::ZERO, bg);
        painter.rect_stroke(
            rect,
            CornerRadius::ZERO,
            Stroke::new(1.0, border),
            StrokeKind::Inside,
        );

        // Aspect-ratio document silhouette preview in top portion
        let preview_area = Rect::from_min_max(
            Pos2::new(rect.left() + 8.0, rect.top() + 6.0),
            Pos2::new(rect.right() - 8.0, rect.top() + 36.0),
        );
        let aspect = (width_px.max(1) as f32) / (height_px.max(1) as f32);
        let (pw, ph) = if aspect >= 1.0 {
            let w = (preview_area.width() * 0.55).min(preview_area.height() * aspect);
            (w, (w / aspect).max(10.0))
        } else {
            let h = preview_area.height();
            ((h * aspect).max(10.0), h)
        };
        let doc_preview = Rect::from_center_size(preview_area.center(), Vec2::new(pw, ph));
        painter.rect_filled(doc_preview, CornerRadius::ZERO, p.bg_elevated);
        painter.rect_stroke(
            doc_preview,
            CornerRadius::ZERO,
            Stroke::new(1.0, if selected { p.accent } else { p.border_strong }),
            StrokeKind::Inside,
        );

        // Three centered caption lines: Name, Size in native unit, PPI
        let small_font = egui::TextStyle::Small.resolve(ui.style());
        let name_g = painter.layout_no_wrap(name.to_owned(), small_font.clone(), p.text_primary);
        let sz_g =
            painter.layout_no_wrap(size_label.to_owned(), small_font.clone(), p.text_secondary);
        let ppi_g = painter.layout_no_wrap(ppi_label.to_owned(), small_font, p.text_muted);

        let y0 = rect.top() + 41.0;
        painter.galley(
            Pos2::new(
                (rect.center().x - name_g.size().x * 0.5).max(rect.left() + 3.0),
                y0,
            ),
            name_g,
            p.text_primary,
        );
        painter.galley(
            Pos2::new(
                (rect.center().x - sz_g.size().x * 0.5).max(rect.left() + 3.0),
                y0 + 14.0,
            ),
            sz_g,
            p.text_secondary,
        );
        painter.galley(
            Pos2::new(
                (rect.center().x - ppi_g.size().x * 0.5).max(rect.left() + 3.0),
                y0 + 27.0,
            ),
            ppi_g,
            p.text_muted,
        );
    }

    (resp.clicked(), resp.double_clicked())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preset_search_matches_name_group_and_units() {
        assert!(preset_matches_search(
            "A4",
            "Print",
            2480,
            3508,
            "210 × 297 mm",
            "a4"
        ));
        assert!(preset_matches_search(
            "A4",
            "Print",
            2480,
            3508,
            "210 × 297 mm",
            "print 210"
        ));
        assert!(preset_matches_search(
            "1080p",
            "Screen",
            1920,
            1080,
            "1920 × 1080 px",
            "1920"
        ));
        assert!(!preset_matches_search(
            "1080p",
            "Screen",
            1920,
            1080,
            "1920 × 1080 px",
            "4k"
        ));
    }

    #[test]
    fn unit_conversion_round_trips_a4_at_300_ppi() {
        let mm_w = px_to_unit(2480, 300, DocUnit::Millimeters);
        assert!((mm_w - 210.0).abs() < 0.2);
        assert_eq!(unit_to_px(210.0, 300, DocUnit::Millimeters), 2480);
    }
}
