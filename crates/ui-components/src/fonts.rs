//! Single-active embedded font manager (zero OS font scan, zero system font cache reads).
//!
//! Embeds 7 open-source fonts (SIL OFL-1.1 / Apache-2.0) with full Latin + Vietnamese coverage:
//! - `NotoSans` (reused from `comp-egui-kit`)
//! - `Roboto`, `RobotoCondensed`
//! - `NotoSerif`, `NotoSerifDisplay`, `LiberationSerif`
//! - `NotoSansMono`
//!
//! Only the currently selected font is registered into `egui::FontDefinitions`, keeping
//! memory footprint minimal and rendering identical across GNOME, KDE, and Windows.

use std::sync::Arc;

use comp_egui_kit::NOTO_SANS_REGULAR_BYTES;
use egui::epaint::text::FontData;
use egui::{Context, FontDefinitions, FontFamily};
use serde::{Deserialize, Serialize};

const ROBOTO_REGULAR_BYTES: &[u8] = include_bytes!("../assets/fonts/Roboto-Regular.ttf");
const ROBOTO_CONDENSED_BYTES: &[u8] = include_bytes!("../assets/fonts/RobotoCondensed-Regular.ttf");
const NOTO_SERIF_REGULAR_BYTES: &[u8] = include_bytes!("../assets/fonts/NotoSerif-Regular.ttf");
const NOTO_SERIF_DISPLAY_BYTES: &[u8] =
    include_bytes!("../assets/fonts/NotoSerifDisplay-Regular.ttf");
const LIBERATION_SERIF_BYTES: &[u8] = include_bytes!("../assets/fonts/LiberationSerif-Regular.ttf");
const NOTO_SANS_MONO_REGULAR_BYTES: &[u8] =
    include_bytes!("../assets/fonts/NotoSansMono-Regular.ttf");

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EmbeddedFont {
    #[default]
    NotoSans,
    Roboto,
    RobotoCondensed,
    NotoSerif,
    NotoSerifDisplay,
    LiberationSerif,
    NotoSansMono,
}

impl EmbeddedFont {
    pub const ALL: [Self; 7] = [
        Self::NotoSans,
        Self::Roboto,
        Self::RobotoCondensed,
        Self::NotoSerif,
        Self::NotoSerifDisplay,
        Self::LiberationSerif,
        Self::NotoSansMono,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            Self::NotoSans => "Noto Sans",
            Self::Roboto => "Roboto",
            Self::RobotoCondensed => "Roboto Condensed",
            Self::NotoSerif => "Noto Serif",
            Self::NotoSerifDisplay => "Noto Serif Display",
            Self::LiberationSerif => "Liberation Serif",
            Self::NotoSansMono => "Noto Sans Mono",
        }
    }

    const fn key(self) -> &'static str {
        match self {
            Self::NotoSans => "embedded-noto-sans",
            Self::Roboto => "embedded-roboto",
            Self::RobotoCondensed => "embedded-roboto-condensed",
            Self::NotoSerif => "embedded-noto-serif",
            Self::NotoSerifDisplay => "embedded-noto-serif-display",
            Self::LiberationSerif => "embedded-liberation-serif",
            Self::NotoSansMono => "embedded-noto-sans-mono",
        }
    }

    pub const fn font_bytes(self) -> &'static [u8] {
        self.bytes()
    }

    pub const fn serde_key(self) -> &'static str {
        match self {
            Self::NotoSans => "noto_sans",
            Self::Roboto => "roboto",
            Self::RobotoCondensed => "roboto_condensed",
            Self::NotoSerif => "noto_serif",
            Self::NotoSerifDisplay => "noto_serif_display",
            Self::LiberationSerif => "liberation_serif",
            Self::NotoSansMono => "noto_sans_mono",
        }
    }

    pub fn from_serde_key(key: &str) -> Self {
        Self::try_from_serde_key(key).unwrap_or(Self::NotoSans)
    }

    pub fn try_from_serde_key(key: &str) -> Option<Self> {
        match key {
            "noto_sans" => Some(Self::NotoSans),
            "roboto" => Some(Self::Roboto),
            "roboto_condensed" => Some(Self::RobotoCondensed),
            "noto_serif" => Some(Self::NotoSerif),
            "noto_serif_display" => Some(Self::NotoSerifDisplay),
            "liberation_serif" => Some(Self::LiberationSerif),
            "noto_sans_mono" => Some(Self::NotoSansMono),
            _ => None,
        }
    }

    const fn bytes(self) -> &'static [u8] {
        match self {
            Self::NotoSans => NOTO_SANS_REGULAR_BYTES,
            Self::Roboto => ROBOTO_REGULAR_BYTES,
            Self::RobotoCondensed => ROBOTO_CONDENSED_BYTES,
            Self::NotoSerif => NOTO_SERIF_REGULAR_BYTES,
            Self::NotoSerifDisplay => NOTO_SERIF_DISPLAY_BYTES,
            Self::LiberationSerif => LIBERATION_SERIF_BYTES,
            Self::NotoSansMono => NOTO_SANS_MONO_REGULAR_BYTES,
        }
    }
}

/// Build `FontDefinitions` containing ONLY the single active embedded font.
pub fn single_embedded_font_definitions(font: EmbeddedFont) -> FontDefinitions {
    let mut defs = FontDefinitions::empty();
    let key = font.key().to_owned();
    defs.font_data
        .insert(key.clone(), Arc::new(FontData::from_static(font.bytes())));
    defs.families
        .entry(FontFamily::Proportional)
        .or_default()
        .push(key.clone());
    defs.families
        .entry(FontFamily::Monospace)
        .or_default()
        .push(key);
    defs
}

/// Lightweight font family descriptor used by Text Tool dropdowns without scanning OS fonts at
/// startup.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct FontFamilyOption {
    pub serde_key: String,
    pub label: String,
    pub is_system: bool,
}

impl FontFamilyOption {
    pub fn embedded(font: EmbeddedFont) -> Self {
        Self {
            serde_key: font.serde_key().to_owned(),
            label: font.label().to_owned(),
            is_system: false,
        }
    }

    pub fn system(family: impl Into<String>) -> Self {
        let label = family.into();
        Self {
            serde_key: format!("sys:{label}"),
            label,
            is_system: true,
        }
    }
}

/// Default list containing only the 7 built-in embedded fonts (`0ms` OS font scan).
pub fn embedded_font_family_options() -> Vec<FontFamilyOption> {
    EmbeddedFont::ALL
        .iter()
        .copied()
        .map(FontFamilyOption::embedded)
        .collect()
}

#[derive(Default)]
pub struct EmbeddedFontManager {
    applied: Option<EmbeddedFont>,
}

impl EmbeddedFontManager {
    pub fn new() -> Self {
        Self::default()
    }

    /// Install the selected embedded font if it changed. Zero-cost no-op on subsequent frames.
    pub fn sync(&mut self, ctx: &Context, font: EmbeddedFont) -> FontFamily {
        if self.applied != Some(font) {
            ctx.set_fonts(single_embedded_font_definitions(font));
            self.applied = Some(font);
        }
        FontFamily::Proportional
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loads_only_one_embedded_font_at_a_time() {
        for font in EmbeddedFont::ALL {
            let defs = single_embedded_font_definitions(font);
            assert_eq!(defs.font_data.len(), 1);
        }
        let ctx = Context::default();
        let mut mgr = EmbeddedFontManager::new();
        for font in EmbeddedFont::ALL {
            mgr.sync(&ctx, font);
        }
    }

    #[test]
    fn font_family_options_preserve_embedded_and_system_keys() {
        let opts = embedded_font_family_options();
        assert_eq!(opts.len(), EmbeddedFont::ALL.len());
        assert!(!opts[0].is_system);
        assert_eq!(opts[0].serde_key, "noto_sans");

        assert_eq!(
            EmbeddedFont::try_from_serde_key("roboto_condensed"),
            Some(EmbeddedFont::RobotoCondensed)
        );
        assert_eq!(EmbeddedFont::try_from_serde_key("sys:DejaVu Sans"), None);

        let sys = FontFamilyOption::system("DejaVu Sans");
        assert!(sys.is_system);
        assert_eq!(sys.serde_key, "sys:DejaVu Sans");
        assert_eq!(sys.label, "DejaVu Sans");
    }
}
