//! Versioned manifest and worker protocol for external Photon Painter plugins.
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, path::PathBuf};

pub const API_VERSION: u32 = 1;
pub const MANIFEST_FILE: &str = "plugin.json";
pub const MAX_PIXELS: usize = 64 * 1024 * 1024;
pub const MAX_MESSAGE: usize = 64 * 1024;
pub type Settings = BTreeMap<String, serde_json::Value>;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Text {
    pub en: String,
    #[serde(default)]
    pub vi: Option<String>,
}

impl Text {
    pub fn localized(&self, vietnamese: bool) -> &str {
        if vietnamese {
            self.vi.as_deref().unwrap_or(&self.en)
        } else {
            &self.en
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Manifest {
    pub id: String,
    pub version: String,
    pub api_version: u32,
    pub name: Text,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<Text>,
    pub executable: PathBuf,
    #[serde(default)]
    pub warm_up: bool,
    #[serde(default)]
    pub settings: Vec<Setting>,
    pub actions: Vec<Action>,
    /// Optional settings dialog. Without it the manager hides the plugin's settings button.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub settings_dialog: Option<SettingsDialog>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Setting {
    pub id: String,
    pub label: Text,
    pub tooltip: Option<Text>,
    #[serde(flatten)]
    pub kind: SettingKind,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum SettingKind {
    Bool {
        default: bool,
    },
    Integer {
        min: i32,
        max: i32,
        default: i32,
    },
    Choice {
        values: Vec<Choice>,
        default: String,
    },
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Choice {
    pub value: String,
    pub label: Text,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Action {
    pub id: String,
    pub label: Text,
    /// Optional display group: actions sharing a group id are folded into one submenu.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group: Option<Text>,
    pub input: InputKind,
    pub output: OutputKind,
    pub dialog: Option<Dialog>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Dialog {
    pub title: Text,
    #[serde(default)]
    pub fields: Vec<String>,
    #[serde(default)]
    pub layout: DialogLayout,
    /// Optional plugin-declared left sidebar for [`DialogLayout::CanvasStudio`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub left_sidebar: Option<DialogSidebar>,
    /// Optional extra action/toggle buttons rendered on the [`DialogLayout::CanvasStudio`] top bar.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub toolbar_actions: Vec<DialogToolbarAction>,
}

/// Optional plugin-declared left sidebar for [`DialogLayout::CanvasStudio`].
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct DialogSidebar {
    /// Optional header title for the left sidebar.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<Text>,
    /// Preferred width in logical pixels (host clamps to `140..=260`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub width: Option<u16>,
    /// Setting field IDs to render in the left sidebar (automatically omitted from the right sidebar).
    #[serde(default)]
    pub fields: Vec<String>,
}

/// Optional plugin-declared button on the [`DialogLayout::CanvasStudio`] top canvas bar.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct DialogToolbarAction {
    /// Stable action identifier returned to the host/worker when clicked.
    pub id: String,
    /// Localized button / tooltip label.
    pub label: Text,
    /// Optional host icon key (e.g. `"wand"`, `"brush"`, `"eye"`, `"sliders"`, `"crop"`, `"layers"`, `"reset"`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    /// Optional boolean setting ID toggled directly in place when clicked.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub toggle_field: Option<String>,
}

/// Plugin-declared settings dialog (`Manifest::settings_dialog`).
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SettingsDialog {
    pub title: Text,
    /// How the dialog body is rendered.
    #[serde(default)]
    pub layout: SettingsLayout,
    /// Shown above the fields.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<Text>,
    /// Only these fields are shown; empty means every manifest setting.
    #[serde(default)]
    pub fields: Vec<String>,
    /// Manifest choices selectable as the "download this model" target.
    #[serde(default)]
    pub download: Option<SettingsDownload>,
}

/// Body layout for [`SettingsDialog`].
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SettingsLayout {
    /// Manifest fields only.
    #[default]
    Form,
    /// Field rows plus a model cache list (installed / missing / size) with
    /// Download and Delete buttons, driven by the host.
    ModelManager,
}

/// Model-cache list declaration: one row per [`SettingKind::Choice`] value.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SettingsDownload {
    /// Choice setting whose values are models (e.g. `model`).
    pub field: String,
    /// Relative path (from the plugin package root) the worker writes its model status
    /// report to when invoked with action [`MODEL_STATUS_ACTION`].
    pub status: String,
}

/// Built-in action the host invokes (with a 1×1 raster) to list cached models.
/// The worker writes one JSON object per line to the requested output file:
/// `{"model": "...", "installed": true, "bytes": 1234}` (extra keys are ignored).
pub const MODEL_STATUS_ACTION: &str = "__photon_model_status";
/// Host-provided directory for cached model assets.
pub const MODEL_CACHE_DIR_SETTING: &str = "__photon_model_cache_dir";
/// Relative path (from the worker's working directory) of the status report to write.
pub const MODEL_STATUS_PATH_SETTING: &str = "__photon_status_path";
/// Passing `{"__photon_model_op": "delete"}` to `download-model` deletes the model in the
/// `download.field` choice instead of downloading it. The worker owns its cache layout,
/// so it performs the removal; the host never guesses file paths.
pub const MODEL_OPERATION_SETTING: &str = "__photon_model_op";
/// Value of [`MODEL_OPERATION_SETTING`] for deletion.
pub const MODEL_OPERATION_DELETE: &str = "delete";
/// Optional transient setting key passed when the user clicks a non-toggle [`DialogToolbarAction`].
pub const TOOLBAR_ACTION_SETTING: &str = "__photon_toolbar_action";

/// How the host renders an action's dialog.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DialogLayout {
    /// Compact modal with only the declared `fields`.
    #[default]
    Form,
    /// Large studio window: image + mask canvas on the left, manifest fields on the right.
    CanvasStudio,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum InputKind {
    ActiveRasterLayer,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OutputKind {
    AlphaMask,
    Rgba,
}

impl SettingKind {
    pub fn default_value(&self) -> serde_json::Value {
        match self {
            Self::Bool { default } => (*default).into(),
            Self::Integer { default, .. } => (*default).into(),
            Self::Choice { default, .. } => default.clone().into(),
        }
    }

    pub fn accepts(&self, value: &serde_json::Value) -> bool {
        match self {
            Self::Bool { .. } => value.is_boolean(),
            Self::Integer { min, max, .. } => value
                .as_i64()
                .is_some_and(|n| (i64::from(*min)..=i64::from(*max)).contains(&n)),
            Self::Choice { values, .. } => value
                .as_str()
                .is_some_and(|id| values.iter().any(|option| option.value == id)),
        }
    }
}

impl Manifest {
    pub fn normalize(&self, values: &Settings) -> Settings {
        self.settings
            .iter()
            .map(|field| {
                let value = values
                    .get(&field.id)
                    .filter(|value| field.kind.accepts(value))
                    .cloned()
                    .unwrap_or_else(|| field.kind.default_value());
                (field.id.clone(), value)
            })
            .collect()
    }
}

/// Each line on stdio contains one request or response. Raster payloads are tightly packed
/// files in a host-owned per-job directory. Use stderr for worker logs.
#[derive(Debug, Serialize, Deserialize)]
#[serde(tag = "method", rename_all = "snake_case")]
pub enum Request {
    Hello,
    Prepare {
        settings: Settings,
    },
    Invoke {
        action: String,
        settings: Settings,
        width: u32,
        height: u32,
        input: PathBuf,
        output: PathBuf,
        /// Optional user-painted selection mask (tightly packed Gray8, `width × height`,
        /// 0 = untouched, 255 = inside). The host only transports it; meaning is plugin-defined.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        mask: Option<PathBuf>,
    },
}

/// Optional worker events emitted before the final response to a job.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "phase", rename_all = "snake_case")]
pub enum JobProgress {
    Downloading { received: u64, total: Option<u64> },
    Loading,
    Processing,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum Response {
    Progress { progress: JobProgress },
    Hello { api_version: u32 },
    Ready,
    Complete,
    Error { message: String },
}

pub fn pixel_count(width: u32, height: u32) -> Option<usize> {
    let count = usize::try_from(u64::from(width) * u64::from(height)).ok()?;
    (count > 0 && count <= MAX_PIXELS).then_some(count)
}
