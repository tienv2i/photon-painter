//! Shared pure-data user preference enums (`L1`, zero GUI): transparency checkerboard,
//! history/autosave bounds, and persisted AI model warm-up policy.

use serde::{Deserialize, Serialize};

pub const MIN_HISTORY_STEPS: usize = 10;
pub const MAX_HISTORY_STEPS: usize = 500;
pub const DEFAULT_HISTORY_STEPS: usize = 100;

pub const MIN_AUTOSAVE_SECS: u32 = 30;
pub const MAX_AUTOSAVE_SECS: u32 = 600;
pub const DEFAULT_AUTOSAVE_SECS: u32 = 60;

/// Transparency checkerboard palette rendered behind alpha pixels on canvas and AI Studio previews.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CheckerboardStyle {
    #[default]
    Dark,
    Medium,
    Light,
}

impl CheckerboardStyle {
    pub const ALL: &'static [Self] = &[Self::Dark, Self::Medium, Self::Light];

    pub const fn id(self) -> &'static str {
        match self {
            Self::Dark => "dark",
            Self::Medium => "medium",
            Self::Light => "light",
        }
    }

    pub const fn label_key(self) -> &'static str {
        match self {
            Self::Dark => "ui.settings.checker.dark",
            Self::Medium => "ui.settings.checker.medium",
            Self::Light => "ui.settings.checker.light",
        }
    }

    /// Returns the `(even, odd)` grayscale luminance bytes for the two checkerboard cells.
    pub const fn luma_pair(self) -> (u8, u8) {
        match self {
            Self::Dark => (46, 58),
            Self::Medium => (108, 134),
            Self::Light => (204, 236),
        }
    }

    pub fn from_id(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "dark" => Some(Self::Dark),
            "medium" | "mid" | "gray" => Some(Self::Medium),
            "light" => Some(Self::Light),
            _ => None,
        }
    }
}

/// Transparency checkerboard cell size in pixels.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CheckerboardSize {
    Small,
    #[default]
    Medium,
    Large,
}

impl CheckerboardSize {
    pub const ALL: &'static [Self] = &[Self::Small, Self::Medium, Self::Large];

    pub const fn id(self) -> &'static str {
        match self {
            Self::Small => "small",
            Self::Medium => "medium",
            Self::Large => "large",
        }
    }

    pub const fn label_key(self) -> &'static str {
        match self {
            Self::Small => "ui.settings.checker_size.small",
            Self::Medium => "ui.settings.checker_size.medium",
            Self::Large => "ui.settings.checker_size.large",
        }
    }

    pub const fn cell_px(self) -> i32 {
        match self {
            Self::Small => 8,
            Self::Medium => 12,
            Self::Large => 16,
        }
    }

    pub fn from_id(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "small" | "8" | "8px" => Some(Self::Small),
            "medium" | "default" | "12" | "12px" => Some(Self::Medium),
            "large" | "16" | "16px" => Some(Self::Large),
            _ => None,
        }
    }
}

/// Persisted AI runtime warm-up policy ID mirroring `photon-painter-ai-runtime::WarmupPolicy`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AiWarmupSetting {
    #[default]
    OnStudioOpen,
    IdleAfterStartup,
    OnDemand,
}

impl AiWarmupSetting {
    pub const ALL: &'static [Self] = &[Self::OnStudioOpen, Self::IdleAfterStartup, Self::OnDemand];

    pub const fn id(self) -> &'static str {
        match self {
            Self::OnStudioOpen => "on_studio_open",
            Self::IdleAfterStartup => "idle_after_startup",
            Self::OnDemand => "on_demand",
        }
    }

    pub const fn label_key(self) -> &'static str {
        match self {
            Self::OnStudioOpen => "ui.settings.ai_warmup.on_studio_open",
            Self::IdleAfterStartup => "ui.settings.ai_warmup.idle_after_startup",
            Self::OnDemand => "ui.settings.ai_warmup.on_demand",
        }
    }

    pub fn from_id(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "on_studio_open" | "studio" => Some(Self::OnStudioOpen),
            "idle_after_startup" | "idle" | "startup" => Some(Self::IdleAfterStartup),
            "on_demand" | "demand" | "manual" => Some(Self::OnDemand),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preference_enums_roundtrip_all_variants() {
        for &s in CheckerboardStyle::ALL {
            assert_eq!(CheckerboardStyle::from_id(s.id()), Some(s));
            let (a, b) = s.luma_pair();
            assert!(a < b);
        }
        for &sz in CheckerboardSize::ALL {
            assert_eq!(CheckerboardSize::from_id(sz.id()), Some(sz));
            assert!(sz.cell_px() >= 8);
        }
        for &p in AiWarmupSetting::ALL {
            assert_eq!(AiWarmupSetting::from_id(p.id()), Some(p));
        }
        assert_eq!(CheckerboardStyle::from_id("unknown"), None);
        assert_eq!(CheckerboardSize::from_id("99"), None);
        assert_eq!(AiWarmupSetting::from_id("nope"), None);
    }
}
