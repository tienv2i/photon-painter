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
        match key {
            "roboto" => Self::Roboto,
            "roboto_condensed" => Self::RobotoCondensed,
            "noto_serif" => Self::NotoSerif,
            "noto_serif_display" => Self::NotoSerifDisplay,
            "liberation_serif" => Self::LiberationSerif,
            "noto_sans_mono" => Self::NotoSansMono,
            _ => Self::NotoSans,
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
}
