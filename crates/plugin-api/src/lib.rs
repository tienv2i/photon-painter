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
    /// Optional collapsible Accordion section name grouping related settings (Level 3).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub section: Option<String>,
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
    /// Level 3 floating-point slider (optionally with unit suffix and bipolar gradient bar).
    Float {
        min: f64,
        max: f64,
        default: f64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        step: Option<f64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        unit: Option<String>,
        /// Optional `[left_rgb, right_rgb]` bipolar gradient hint (e.g. Cool→Warm Temp, Green→Magenta Tint).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        gradient: Option<[[u8; 3]; 2]>,
    },
    Choice {
        values: Vec<Choice>,
        default: String,
    },
    /// Level 3 tone curve control points in normalized `0.0..=1.0` coordinates.
    Curve {
        #[serde(default)]
        default: Vec<[f32; 2]>,
    },
    /// Level 3 color grading wheel `[hue_deg (0..360), sat (0..1), lum (-1..1)]`.
    ColorWheel {
        #[serde(default)]
        default: [f32; 3],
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
    /// Level 3 pixel bit-depth for raster I/O (defaults to `Rgba8`).
    #[serde(default)]
    pub pixel_format: PixelFormat,
    /// Level 3: enables host-managed JSON preset save/load for this action.
    #[serde(default)]
    pub supports_presets: bool,
    pub dialog: Option<Dialog>,
}

/// Pixel buffer format exchanged between Host and Plugin Worker (Level 3 HDR support).
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PixelFormat {
    #[default]
    Rgba8,
    Rgba16,
    RgbaF32,
}

impl PixelFormat {
    pub const fn bytes_per_pixel(self) -> usize {
        match self {
            Self::Rgba8 => 4,
            Self::Rgba16 => 8,
            Self::RgbaF32 => 16,
        }
    }
}

/// Optional EXIF / ICC metadata forwarded to Level 3 RAW / HDR plugins.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ImageMetadata {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub camera_model: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub iso: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shutter_speed: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub aperture: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub focal_length_mm: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color_space: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icc_profile_path: Option<PathBuf>,
}

/// Non-destructive plugin smart filter record persisted in `.ora` layer metadata.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PluginSmartFilterRecord {
    pub plugin_id: String,
    pub action_id: String,
    #[serde(default)]
    pub enabled: bool,
    #[serde(default)]
    pub settings: Settings,
}

/// Live 256-bin R/G/B/Luma histogram emitted by Level 3 photo/HDR plugins.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct HistogramData {
    #[serde(default)]
    pub r: Vec<u32>,
    #[serde(default)]
    pub g: Vec<u32>,
    #[serde(default)]
    pub b: Vec<u32>,
    #[serde(default)]
    pub luma: Vec<u32>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Dialog {
    pub title: Text,
    #[serde(default)]
    pub fields: Vec<String>,
    #[serde(default)]
    pub layout: DialogLayout,
    /// Optional plugin-declared left sidebar for [`DialogLayout::CanvasStudio`] /
    /// [`DialogLayout::InteractiveSession`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub left_sidebar: Option<DialogSidebar>,
    /// Optional extra action/toggle buttons rendered on the canvas top bar.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub toolbar_actions: Vec<DialogToolbarAction>,
    /// Optional interactive tools declared by a Level 2 [`DialogLayout::InteractiveSession`] plugin.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub session_tools: Vec<SessionTool>,
}

/// Interactive canvas tool declared by a Level 2 [`DialogLayout::InteractiveSession`] plugin.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SessionTool {
    pub id: String,
    pub label: Text,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shortcut: Option<String>,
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
    /// Level 2 real-time interactive session (e.g. Liquify, Puppet Warp, SAM click segmentation)
    /// backed by a shared-memory proxy framebuffer, dirty-rect updates, and declarative overlays.
    InteractiveSession,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum InputKind {
    ActiveRasterLayer,
    /// Level 3: plugin registers as a RAW file developer for extensions (e.g. `["dng", "cr2", "nef", "arw"]`).
    RawFile {
        #[serde(default)]
        extensions: Vec<String>,
    },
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
            Self::Float { default, .. } => (*default).into(),
            Self::Choice { default, .. } => default.clone().into(),
            Self::Curve { default } => {
                let pts = if default.is_empty() {
                    vec![[0.0f32, 0.0], [1.0, 1.0]]
                } else {
                    default.clone()
                };
                serde_json::to_value(pts).unwrap_or(serde_json::Value::Array(Vec::new()))
            }
            Self::ColorWheel { default } => {
                serde_json::to_value(*default).unwrap_or(serde_json::Value::Array(Vec::new()))
            }
        }
    }

    pub fn accepts(&self, value: &serde_json::Value) -> bool {
        match self {
            Self::Bool { .. } => value.is_boolean(),
            Self::Integer { min, max, .. } => value
                .as_i64()
                .is_some_and(|n| (i64::from(*min)..=i64::from(*max)).contains(&n)),
            Self::Float { min, max, .. } => value
                .as_f64()
                .is_some_and(|v| v.is_finite() && (*min..=*max).contains(&v)),
            Self::Choice { values, .. } => value
                .as_str()
                .is_some_and(|id| values.iter().any(|option| option.value == id)),
            Self::Curve { .. } => value.as_array().is_some_and(|arr| {
                arr.len() >= 2
                    && arr.iter().all(|pt| {
                        pt.as_array().is_some_and(|pair| {
                            pair.len() == 2
                                && pair[0].as_f64().is_some_and(|x| (0.0..=1.0).contains(&x))
                                && pair[1].as_f64().is_some_and(|y| (0.0..=1.0).contains(&y))
                        })
                    })
            }),
            Self::ColorWheel { .. } => value.as_array().is_some_and(|arr| {
                arr.len() == 3 && arr.iter().all(|v| v.as_f64().is_some_and(f64::is_finite))
            }),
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

/// Real-time canvas interaction event sent from Host to a Level 2 interactive plugin session.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "event", rename_all = "snake_case")]
pub enum CanvasEvent {
    PointerDown {
        x: f32,
        y: f32,
        #[serde(default)]
        pressure: f32,
        #[serde(default)]
        button: u8,
        #[serde(default)]
        shift: bool,
        #[serde(default)]
        alt: bool,
        #[serde(default)]
        ctrl: bool,
    },
    /// Coalesced batch of `[x, y, pressure]` samples in document coordinates.
    PointerMove {
        points: Vec<[f32; 3]>,
        #[serde(default)]
        shift: bool,
        #[serde(default)]
        alt: bool,
        #[serde(default)]
        ctrl: bool,
    },
    PointerUp {
        x: f32,
        y: f32,
    },
    ToolChanged {
        tool_id: String,
    },
    SettingChanged {
        settings: Settings,
    },
    ToolbarAction {
        action_id: String,
    },
    /// Level 3: point sample on canvas (e.g. White Balance Eyedropper) in document coordinates.
    SamplePoint {
        x: f32,
        y: f32,
    },
}

/// Declarative vector/HUD overlay returned by a Level 2 plugin worker in document coordinates.
/// The host projects all coordinates through `CanvasViewTransform` and renders them at native DPI.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum OverlayPrimitive {
    Circle {
        x: f32,
        y: f32,
        radius: f32,
        color: [u8; 4],
        #[serde(default)]
        filled: bool,
        #[serde(default)]
        stroke_width: f32,
    },
    Polyline {
        points: Vec<[f32; 2]>,
        color: [u8; 4],
        #[serde(default)]
        closed: bool,
        #[serde(default)]
        stroke_width: f32,
    },
    Handle {
        id: String,
        x: f32,
        y: f32,
        #[serde(default)]
        active: bool,
        #[serde(default)]
        color: [u8; 4],
    },
    Badge {
        x: f32,
        y: f32,
        text: String,
    },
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
    /// Level 2: Start a stateful interactive canvas session backed by a shared-memory proxy file.
    BeginSession {
        session_id: String,
        action: String,
        settings: Settings,
        width: u32,
        height: u32,
        input: PathBuf,
        proxy_w: u32,
        proxy_h: u32,
        /// Host-allocated shared-memory RGBA8 buffer (`proxy_w × proxy_h × 4` bytes).
        shm_path: PathBuf,
    },
    /// Level 2: Deliver one or more coalesced canvas events to an active session.
    SessionEvent {
        session_id: String,
        events: Vec<CanvasEvent>,
    },
    /// Level 2: Delegate `Ctrl+Z` undo inside the interactive session to the worker.
    SessionUndo {
        session_id: String,
    },
    /// Level 2: Delegate `Ctrl+Shift+Z` redo inside the interactive session to the worker.
    SessionRedo {
        session_id: String,
    },
    /// Level 2: Render final full-resolution output to `output` and close the session.
    CommitSession {
        session_id: String,
        output: PathBuf,
    },
    /// Level 2: Abort the session without writing output and release worker resources.
    CancelSession {
        session_id: String,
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
    Progress {
        progress: JobProgress,
    },
    Hello {
        api_version: u32,
    },
    Ready,
    Complete,
    /// Level 2: Session initialized and ready to accept `SessionEvent`s.
    SessionStarted {
        session_id: String,
        #[serde(default)]
        overlays: Vec<OverlayPrimitive>,
        #[serde(default)]
        can_undo: bool,
        #[serde(default)]
        can_redo: bool,
        /// Level 3: optional bidirectional settings patch from Worker to Host (e.g. Auto Tone / EXIF WB).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        settings_patch: Option<Settings>,
        /// Level 3: optional live 256-bin R/G/B/Luma histogram.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        histogram: Option<HistogramData>,
    },
    /// Level 2: Worker updated `shm_path` in `dirty = [x0, y0, x1, y1]` (proxy pixel coords).
    FrameReady {
        session_id: String,
        #[serde(default)]
        dirty: Option<[u32; 4]>,
        #[serde(default)]
        overlays: Vec<OverlayPrimitive>,
        #[serde(default)]
        can_undo: bool,
        #[serde(default)]
        can_redo: bool,
        /// Level 3: optional bidirectional settings patch (e.g. after `Auto Tone` or `SamplePoint` WB).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        settings_patch: Option<Settings>,
        /// Level 3: optional live 256-bin R/G/B/Luma histogram.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        histogram: Option<HistogramData>,
    },
    Error {
        message: String,
    },
}

pub fn pixel_count(width: u32, height: u32) -> Option<usize> {
    let count = usize::try_from(u64::from(width) * u64::from(height)).ok()?;
    (count > 0 && count <= MAX_PIXELS).then_some(count)
}
