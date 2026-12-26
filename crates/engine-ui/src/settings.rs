//! Persistent user settings (`L1`, zero GUI) for backend selection, theme, and locale.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use photon_painter_engine_core::registry::{CommandSpec, Table, always_enabled, parse_params};
use photon_painter_engine_core::{CommandInvocation, EngineError, Result, Session};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::{
    AiWarmupSetting, ButtonVariant, CheckerboardSize, CheckerboardStyle, DEFAULT_AUTOSAVE_SECS, DEFAULT_HISTORY_STEPS,
    DialogButton, DialogButtonSlot, DialogChoice, DialogFieldKind, DialogFieldSpec, DialogTabSpec, Locale,
    MAX_AUTOSAVE_SECS, MAX_HISTORY_STEPS, MIN_AUTOSAVE_SECS, MIN_HISTORY_STEPS, UiAppearance, UiFontFamily, UiFontSize,
    UiIconSize, UiScalePreference, UiState, UiThemeMode,
};

/// Selectable GUI rendering backend for `PhotonCZ Viewer`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum ViewerBackend {
    #[default]
    #[serde(rename = "egui-glow")]
    EguiGlow,
    #[serde(rename = "iced-wgpu")]
    IcedWgpu,
}

impl ViewerBackend {
    pub const ALL_IDS: &'static [&'static str] = &["egui-glow", "iced-wgpu"];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::EguiGlow => "egui-glow",
            Self::IcedWgpu => "iced-wgpu",
        }
    }

    pub fn from_id(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "egui-glow" | "egui" => Some(Self::EguiGlow),
            "iced-wgpu" | "iced" => Some(Self::IcedWgpu),
            _ => None,
        }
    }

    /// Executable binary name launched by `photoncz-viewer-launcher`.
    pub const fn viewer_executable(self) -> &'static str {
        match self {
            Self::EguiGlow => "photoncz-viewer-egui-glow",
            Self::IcedWgpu => "photoncz-viewer-iced-wgpu",
        }
    }
}

/// Startup window sizing behavior when an initial image is passed at launch.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StartupWindowFit {
    #[default]
    AutoFit,
    FixedSize,
    Maximized,
}

impl StartupWindowFit {
    pub const ALL_IDS: &'static [&'static str] = &["auto_fit", "fixed_size", "maximized"];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::AutoFit => "auto_fit",
            Self::FixedSize => "fixed_size",
            Self::Maximized => "maximized",
        }
    }

    pub fn from_id(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "auto_fit" | "autofit" | "auto" => Some(Self::AutoFit),
            "fixed_size" | "fixed" => Some(Self::FixedSize),
            "maximized" | "max" => Some(Self::Maximized),
            _ => None,
        }
    }
}

const fn default_true() -> bool {
    true
}

const fn default_history_steps() -> usize {
    DEFAULT_HISTORY_STEPS
}

const fn default_autosave_secs() -> u32 {
    DEFAULT_AUTOSAVE_SECS
}

/// Persisted user preferences shared across launcher, viewer backends, and future editor.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppSettings {
    #[serde(default)]
    pub viewer_backend: ViewerBackend,
    #[serde(default)]
    pub startup_fit: StartupWindowFit,
    #[serde(default)]
    pub theme: UiThemeMode,
    #[serde(default)]
    pub appearance: UiAppearance,
    #[serde(default)]
    pub locale: Locale,
    #[serde(default)]
    pub auto_hide_toolbar: bool,
    #[serde(default = "default_true")]
    pub show_viewer_controls: bool,
    #[serde(default)]
    pub show_status_bar: bool,
    /// Canvas navigation, gesture, and shortcut scheme in Painter (default `Krita`).
    #[serde(default)]
    pub canvas_control_scheme: crate::CanvasControlScheme,
    /// Legacy boolean mirror of `canvas_control_scheme == Krita` for older `settings.json` / CLI callers.
    #[serde(default = "default_true")]
    pub krita_canvas_mode: bool,
    /// User-customized keyboard shortcut overrides (`action_id -> canonical chord`, e.g. `"shortcut.tool.brush" -> "Alt+B"`).
    #[serde(default)]
    pub shortcut_overrides: BTreeMap<String, String>,
    /// Transparency checkerboard palette for canvas and AI Studio previews.
    #[serde(default)]
    pub checkerboard_style: CheckerboardStyle,
    /// Transparency checkerboard cell size in pixels.
    #[serde(default)]
    pub checkerboard_size: CheckerboardSize,
    #[serde(default)]
    pub default_show_rulers: bool,
    #[serde(default)]
    pub default_show_grid: bool,
    #[serde(default)]
    pub default_pixel_grid: bool,
    #[serde(default = "default_true")]
    pub default_snap_enabled: bool,
    #[serde(default = "default_history_steps")]
    pub max_history_steps: usize,
    #[serde(default = "default_true")]
    pub autosave_enabled: bool,
    #[serde(default = "default_autosave_secs")]
    pub autosave_interval_secs: u32,
    #[serde(default)]
    pub ai_warmup_policy: AiWarmupSetting,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            viewer_backend: ViewerBackend::default(),
            startup_fit: StartupWindowFit::default(),
            theme: UiThemeMode::default(),
            appearance: UiAppearance::default(),
            locale: Locale::default(),
            auto_hide_toolbar: false,
            show_viewer_controls: true,
            show_status_bar: false,
            canvas_control_scheme: crate::CanvasControlScheme::Krita,
            krita_canvas_mode: true,
            shortcut_overrides: BTreeMap::new(),
            checkerboard_style: CheckerboardStyle::default(),
            checkerboard_size: CheckerboardSize::default(),
            default_show_rulers: false,
            default_show_grid: false,
            default_pixel_grid: false,
            default_snap_enabled: true,
            max_history_steps: DEFAULT_HISTORY_STEPS,
            autosave_enabled: true,
            autosave_interval_secs: DEFAULT_AUTOSAVE_SECS,
            ai_warmup_policy: AiWarmupSetting::default(),
        }
    }
}

impl AppSettings {
    /// Resolves the default user config file path (`$XDG_CONFIG_HOME/photon-painter/settings.json`).
    pub fn default_path() -> Option<PathBuf> {
        for var in ["PHOTON_PAINTER_SETTINGS", "PHOTON_CZ_SETTINGS"] {
            if let Ok(custom) = std::env::var(var)
                && !custom.trim().is_empty()
            {
                return Some(PathBuf::from(custom));
            }
        }
        let base = if let Ok(xdg) = std::env::var("XDG_CONFIG_HOME")
            && !xdg.trim().is_empty()
        {
            PathBuf::from(xdg)
        } else if let Ok(home) = std::env::var("HOME")
            && !home.trim().is_empty()
        {
            PathBuf::from(home).join(".config")
        } else {
            PathBuf::from(std::env::var("APPDATA").ok().filter(|v| !v.trim().is_empty())?)
        };
        let primary = base.join("photon-painter/settings.json");
        if !primary.exists() {
            let legacy = base.join("photon-cz/settings.json");
            if legacy.exists() {
                return Some(legacy);
            }
        }
        Some(primary)
    }

    /// Reads settings from `path`, returning defaults if missing or malformed.
    /// Legacy `canvas_control_scheme` / `krita_canvas_mode` values are normalized to the unified Krita standard.
    pub fn load_from(path: &Path) -> Self {
        let Ok(raw) = fs::read_to_string(path) else {
            return Self::default();
        };
        let mut loaded: Self = serde_json::from_str(&raw).unwrap_or_default();
        loaded.canvas_control_scheme = crate::CanvasControlScheme::Krita;
        loaded.krita_canvas_mode = true;
        loaded
    }

    /// Reads settings from [`AppSettings::default_path`].
    pub fn load_default() -> Self {
        Self::default_path().map_or_else(Self::default, |p| Self::load_from(&p))
    }

    /// Atomically writes settings JSON to `path`, creating parent directories when needed.
    pub fn save_to(&self, path: &Path) -> Result<()> {
        if let Some(parent) = path.parent()
            && !parent.as_os_str().is_empty()
        {
            fs::create_dir_all(parent)
                .map_err(|e| EngineError::Failed(format!("failed to create config dir `{}`: {e}", parent.display())))?;
        }
        let json = serde_json::to_string_pretty(self)
            .map_err(|e| EngineError::Failed(format!("failed to serialize settings: {e}")))?;
        fs::write(path, format!("{json}\n"))
            .map_err(|e| EngineError::Failed(format!("failed to write `{}`: {e}", path.display())))?;
        Ok(())
    }
}

/// Application profile scoping which fields appear inside the shared `Settings` modal dialog.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SettingsScope {
    #[default]
    Viewer,
    Painter,
}

/// Session slot holding active settings and optional disk storage path.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SettingsSlot {
    pub scope: SettingsScope,
    pub settings: AppSettings,
    pub storage_path: Option<PathBuf>,
    pub boot_backend: Option<ViewerBackend>,
    pub pending_restart_backend: Option<ViewerBackend>,
}

/// Configures which application's settings fields are displayed by `settings.open`.
pub fn set_settings_scope(session: &mut Session, scope: SettingsScope) -> Result<()> {
    session.slot_mut::<SettingsSlot>()?.scope = scope;
    Ok(())
}

/// Loads persisted settings from `path` into an initialized [`Session`] and enables saving on update.
pub fn attach_storage(session: &mut Session, path: Option<PathBuf>, boot_backend: Option<ViewerBackend>) -> Result<()> {
    let loaded = path.as_deref().map_or_else(AppSettings::default, AppSettings::load_from);
    {
        let slot = session.slot_mut::<SettingsSlot>()?;
        slot.settings = loaded.clone();
        slot.storage_path = path;
        slot.boot_backend = boot_backend;
        slot.pending_restart_backend =
            boot_backend.filter(|b| *b != loaded.viewer_backend).map(|_| loaded.viewer_backend);
    }
    if let Ok(ui) = session.slot_mut::<UiState>() {
        ui.theme = loaded.theme;
        ui.appearance = loaded.appearance;
        ui.locale = loaded.locale;
        ui.auto_hide_toolbar = loaded.auto_hide_toolbar;
        ui.show_viewer_controls = loaded.show_viewer_controls;
        ui.show_status_bar = loaded.show_status_bar;
        ui.canvas_control_scheme = crate::CanvasControlScheme::Krita;
        ui.krita_canvas_mode = true;
        ui.shortcut_overrides = loaded.shortcut_overrides;
        ui.checkerboard_style = loaded.checkerboard_style;
        ui.checkerboard_size = loaded.checkerboard_size;
        ui.default_show_rulers = loaded.default_show_rulers;
        ui.default_show_grid = loaded.default_show_grid;
        ui.default_pixel_grid = loaded.default_pixel_grid;
        ui.default_snap_enabled = loaded.default_snap_enabled;
        ui.max_history_steps = loaded.max_history_steps.clamp(MIN_HISTORY_STEPS, MAX_HISTORY_STEPS);
        ui.autosave_enabled = loaded.autosave_enabled;
        ui.autosave_interval_secs = loaded.autosave_interval_secs.clamp(MIN_AUTOSAVE_SECS, MAX_AUTOSAVE_SECS);
        ui.ai_warmup_policy = loaded.ai_warmup_policy;
        ui.bump_revision();
    }
    session.set_max_history(loaded.max_history_steps);
    Ok(())
}

pub(crate) fn persist_if_attached(session: &Session) -> Result<()> {
    let slot = session.slot::<SettingsSlot>()?;
    if let Some(path) = &slot.storage_path {
        slot.settings.save_to(path)?;
    }
    Ok(())
}

pub fn settings_table() -> Table {
    ("engine-settings", || {
        vec![
            CommandSpec {
                id: "settings.get",
                label: "Get Settings",
                summary: "Return persisted viewer backend, theme, and locale settings",
                params_schema: json!({ "type": "object" }),
                enabled: always_enabled,
                run: cmd_settings_get,
                journal: false,
                undoable: false,
            },
            CommandSpec {
                id: "settings.open",
                label: "Open Settings",
                summary: "Open the unified Settings dialog (renderer backend, theme, language)",
                params_schema: json!({ "type": "object" }),
                enabled: always_enabled,
                run: cmd_settings_open,
                journal: true,
                undoable: false,
            },
            CommandSpec {
                id: "settings.apply",
                label: "Apply Settings",
                summary: "Apply and persist renderer backend, theme, canvas, performance, AI, and locale settings",
                params_schema: settings_apply_schema(),
                enabled: always_enabled,
                run: cmd_settings_apply,
                journal: true,
                undoable: false,
            },
            CommandSpec {
                id: "settings.preview",
                label: "Preview Settings",
                summary: "Live-preview theme, appearance, canvas, and locale changes while Settings dialog is open",
                params_schema: json!({
                    "type": "object",
                    "properties": {
                        "theme": { "type": "string", "enum": ["system", "dark", "light", "high_contrast"] },
                        "ui_font": { "type": "string", "enum": ["noto_sans", "adwaita_sans", "noto_serif"] },
                        "font_size": { "type": "string", "enum": ["small", "medium", "large"] },
                        "icon_size": { "type": "string", "enum": ["compact", "standard", "large"] },
                        "ui_scale": { "type": "string", "enum": ["auto", "scale_85", "scale_100", "scale_125", "scale_150", "scale_175", "scale_200"] },
                        "locale": { "type": "string", "enum": ["en", "vi"] },
                        "auto_hide_toolbar": { "type": "boolean" },
                        "show_viewer_controls": { "type": "boolean" },
                        "show_status_bar": { "type": "boolean" },
                        "canvas_control_scheme": { "type": "string", "enum": ["photoshop", "krita", "hybrid"] },
                        "krita_canvas_mode": { "type": "boolean" },
                        "checkerboard_style": { "type": "string", "enum": ["dark", "medium", "light"] },
                        "checkerboard_size": { "type": "string", "enum": ["small", "medium", "large"] }
                    }
                }),
                enabled: always_enabled,
                run: cmd_settings_preview,
                journal: false,
                undoable: false,
            },
            CommandSpec {
                id: "settings.cancel",
                label: "Restore Settings Preview",
                summary: "Restore UI theme and locale back to persisted settings",
                params_schema: json!({ "type": "object" }),
                enabled: always_enabled,
                run: cmd_settings_cancel,
                journal: false,
                undoable: false,
            },
            CommandSpec {
                id: "settings.shortcuts.list",
                label: "List Shortcuts",
                summary: "Return customizable shortcut actions with default and active user bindings",
                params_schema: json!({ "type": "object" }),
                enabled: always_enabled,
                run: cmd_shortcuts_list,
                journal: false,
                undoable: false,
            },
            CommandSpec {
                id: "settings.shortcuts.set",
                label: "Set Shortcut Override",
                summary: "Set or clear a persisted custom keyboard shortcut for an action",
                params_schema: json!({
                    "type": "object",
                    "required": ["action", "chord"],
                    "properties": {
                        "action": { "type": "string" },
                        "chord": { "type": "string" }
                    }
                }),
                enabled: always_enabled,
                run: cmd_shortcuts_set,
                journal: true,
                undoable: false,
            },
            CommandSpec {
                id: "settings.shortcuts.reset",
                label: "Reset Shortcut Overrides",
                summary: "Reset one or all custom keyboard shortcut overrides to defaults",
                params_schema: json!({
                    "type": "object",
                    "properties": { "action": { "type": "string" } }
                }),
                enabled: always_enabled,
                run: cmd_shortcuts_reset,
                journal: true,
                undoable: false,
            },
        ]
    })
}

fn cmd_settings_get(s: &mut Session, _: &Value) -> Result<Value> {
    let slot = s.slot::<SettingsSlot>()?;
    Ok(json!({
        "settings": slot.settings,
        "storage_path": slot.storage_path,
        "boot_backend": slot.boot_backend,
        "pending_restart_backend": slot.pending_restart_backend,
    }))
}

fn settings_apply_schema() -> Value {
    let mut props = serde_json::Map::new();
    props.insert("viewer_backend".to_string(), json!({ "type": "string", "enum": ["egui-glow", "iced-wgpu"] }));
    props.insert(
        "startup_fit".to_string(),
        json!({ "type": "string", "enum": ["auto_fit", "fixed_size", "maximized"] }),
    );
    props
        .insert("theme".to_string(), json!({ "type": "string", "enum": ["system", "dark", "light", "high_contrast"] }));
    props.insert(
        "ui_font".to_string(),
        json!({ "type": "string", "enum": ["noto_sans", "adwaita_sans", "noto_serif"] }),
    );
    props.insert("font_size".to_string(), json!({ "type": "string", "enum": ["small", "medium", "large"] }));
    props.insert("icon_size".to_string(), json!({ "type": "string", "enum": ["compact", "standard", "large"] }));
    props.insert(
        "ui_scale".to_string(),
        json!({ "type": "string", "enum": ["auto", "scale_85", "scale_100", "scale_125", "scale_150", "scale_175", "scale_200"] }),
    );
    props.insert("locale".to_string(), json!({ "type": "string", "enum": ["en", "vi"] }));
    props.insert("auto_hide_toolbar".to_string(), json!({ "type": "boolean" }));
    props.insert("show_viewer_controls".to_string(), json!({ "type": "boolean" }));
    props.insert("show_status_bar".to_string(), json!({ "type": "boolean" }));
    props.insert(
        "canvas_control_scheme".to_string(),
        json!({ "type": "string", "enum": ["photoshop", "krita", "hybrid"] }),
    );
    props.insert("krita_canvas_mode".to_string(), json!({ "type": "boolean" }));
    props.insert("checkerboard_style".to_string(), json!({ "type": "string", "enum": ["dark", "medium", "light"] }));
    props.insert("checkerboard_size".to_string(), json!({ "type": "string", "enum": ["small", "medium", "large"] }));
    props.insert("default_show_rulers".to_string(), json!({ "type": "boolean" }));
    props.insert("default_show_grid".to_string(), json!({ "type": "boolean" }));
    props.insert("default_pixel_grid".to_string(), json!({ "type": "boolean" }));
    props.insert("default_snap_enabled".to_string(), json!({ "type": "boolean" }));
    props.insert(
        "max_history_steps".to_string(),
        json!({ "type": "integer", "minimum": MIN_HISTORY_STEPS, "maximum": MAX_HISTORY_STEPS }),
    );
    props.insert("autosave_enabled".to_string(), json!({ "type": "boolean" }));
    props.insert(
        "autosave_interval_secs".to_string(),
        json!({ "type": "integer", "minimum": MIN_AUTOSAVE_SECS, "maximum": MAX_AUTOSAVE_SECS }),
    );
    props.insert(
        "ai_warmup_policy".to_string(),
        json!({ "type": "string", "enum": ["on_studio_open", "idle_after_startup", "on_demand"] }),
    );
    for sc in crate::CUSTOMIZABLE_PAINTER_SHORTCUTS {
        props.insert(sc.action_id.to_string(), json!({ "type": "string" }));
    }
    json!({ "type": "object", "properties": props })
}

fn cmd_settings_open(s: &mut Session, _: &Value) -> Result<Value> {
    let (scope, settings, note_text, config_path) = {
        let slot = s.slot::<SettingsSlot>()?;
        let ui = s.slot::<UiState>()?;
        let cur = SettingsSlotSnapshot::from_slot(slot, ui);
        let cfg = slot.storage_path.as_ref().map(|p| p.display().to_string()).unwrap_or_else(|| "—".to_string());
        (slot.scope, cur.settings, cur.restart_note, cfg)
    };
    let defaults = AppSettings::default();
    let (field_specs, general_keys, appearance_keys, extra_tabs, fields, reset_fields) = {
        let ui = s.slot::<UiState>()?;
        let default_note = ui.i18n.tr(defaults.locale, "ui.settings.restart_note");
        let tr = |key: &str| ui.tr(key);
        build_settings_dialog_schema(scope, &settings, &note_text, &config_path, &defaults, &default_note, &tr)
    };
    let mut tabs = vec![
        DialogTabSpec {
            id: "general".to_string(),
            label: "General".to_string(),
            label_key: Some("ui.settings.tab.general".to_string()),
            fields: general_keys,
        },
        DialogTabSpec {
            id: "appearance".to_string(),
            label: "Appearance".to_string(),
            label_key: Some("ui.settings.tab.appearance".to_string()),
            fields: appearance_keys,
        },
    ];
    tabs.extend(extra_tabs);
    tabs.push(DialogTabSpec {
        id: "debug".to_string(),
        label: "Debug".to_string(),
        label_key: Some("ui.settings.tab.debug".to_string()),
        fields: vec!["debug_ime_input".to_string(), "debug_config_path".to_string()],
    });

    let buttons = vec![
        DialogButton {
            id: "reset".to_string(),
            label: "Reset".to_string(),
            label_key: Some("ui.button.reset".to_string()),
            command_id: "ui.dialog.reset".to_string(),
            params: Value::Null,
            use_dialog_fields: false,
            close_on_success: false,
            variant: ButtonVariant::Secondary,
            slot: DialogButtonSlot::Left,
        },
        DialogButton {
            id: "confirm".to_string(),
            label: "OK".to_string(),
            label_key: Some("ui.button.ok".to_string()),
            command_id: "settings.apply".to_string(),
            params: Value::Null,
            use_dialog_fields: true,
            close_on_success: true,
            variant: ButtonVariant::Primary,
            slot: DialogButtonSlot::Right,
        },
        DialogButton {
            id: "cancel".to_string(),
            label: "Cancel".to_string(),
            label_key: Some("ui.button.cancel".to_string()),
            command_id: "ui.dialog.cancel".to_string(),
            params: Value::Null,
            use_dialog_fields: false,
            close_on_success: false,
            variant: ButtonVariant::Secondary,
            slot: DialogButtonSlot::Right,
        },
    ];

    let out = s.execute(CommandInvocation::new(
        "ui.dialog.open",
        json!({
            "kind": "app_settings",
            "title": "Settings",
            "title_key": "ui.settings.title",
            "confirm_command": "settings.apply",
            "fields": fields,
            "reset_fields": reset_fields,
            "field_specs": field_specs,
            "tabs": tabs,
            "tab_placement": "left",
            "preferred_width": 680.0,
            "active_tab": "general",
            "show_live_preview": true,
            "live_preview": true,
            "preview_command": "settings.preview",
            "cancel_command": "settings.cancel",
            "buttons": buttons,
        }),
    ))?;
    Ok(out.data)
}

struct SettingsSlotSnapshot {
    settings: AppSettings,
    restart_note: String,
}

type SettingsDialogSchema = (
    Vec<DialogFieldSpec>,
    Vec<String>,
    Vec<String>,
    Vec<DialogTabSpec>,
    BTreeMap<String, Value>,
    BTreeMap<String, Value>,
);

fn appearance_field_specs(
    settings: &AppSettings,
    defaults: &AppSettings,
    tr: &dyn Fn(&str) -> String,
    fields: &mut BTreeMap<String, Value>,
    reset_fields: &mut BTreeMap<String, Value>,
) -> (Vec<DialogFieldSpec>, Vec<String>) {
    let font_choices = UiFontFamily::ALL
        .iter()
        .map(|f| DialogChoice { value: f.as_str().to_string(), label: tr(f.label_key()) })
        .collect();
    let font_size_choices = UiFontSize::ALL
        .iter()
        .map(|s| DialogChoice { value: s.as_str().to_string(), label: tr(s.label_key()) })
        .collect();
    let icon_size_choices = UiIconSize::ALL
        .iter()
        .map(|s| DialogChoice { value: s.as_str().to_string(), label: tr(s.label_key()) })
        .collect();
    let scale_choices = UiScalePreference::ALL
        .iter()
        .map(|s| DialogChoice { value: s.as_str().to_string(), label: tr(s.label_key()) })
        .collect();
    let theme_choices = vec![
        DialogChoice { value: "system".to_string(), label: "ui.theme.system".to_string() },
        DialogChoice { value: "dark".to_string(), label: "ui.theme.dark".to_string() },
        DialogChoice { value: "light".to_string(), label: "ui.theme.light".to_string() },
        DialogChoice { value: "high_contrast".to_string(), label: "ui.theme.high_contrast".to_string() },
    ];
    let specs = vec![
        DialogFieldSpec {
            key: "theme".to_string(),
            label: "Theme".to_string(),
            label_key: Some("ui.settings.theme".to_string()),
            kind: DialogFieldKind::LocalizedSelect { options: theme_choices },
            disabled: false,
            ..Default::default()
        },
        DialogFieldSpec {
            key: "ui_font".to_string(),
            label: "Font Family".to_string(),
            label_key: Some("ui.settings.font".to_string()),
            kind: DialogFieldKind::LocalizedSelect { options: font_choices },
            disabled: false,
            ..Default::default()
        },
        DialogFieldSpec {
            key: "font_size".to_string(),
            label: "Font Size".to_string(),
            label_key: Some("ui.settings.font_size".to_string()),
            kind: DialogFieldKind::LocalizedSelect { options: font_size_choices },
            disabled: false,
            ..Default::default()
        },
        DialogFieldSpec {
            key: "icon_size".to_string(),
            label: "Icon Size".to_string(),
            label_key: Some("ui.settings.icon_size".to_string()),
            kind: DialogFieldKind::LocalizedSelect { options: icon_size_choices },
            disabled: false,
            ..Default::default()
        },
        DialogFieldSpec {
            key: "ui_scale".to_string(),
            label: "UI Scale".to_string(),
            label_key: Some("ui.settings.ui_scale".to_string()),
            kind: DialogFieldKind::LocalizedSelect { options: scale_choices },
            disabled: false,
            ..Default::default()
        },
    ];
    let keys = vec![
        "theme".to_string(),
        "ui_font".to_string(),
        "font_size".to_string(),
        "icon_size".to_string(),
        "ui_scale".to_string(),
    ];
    fields.insert("theme".to_string(), serde_json::to_value(settings.theme).unwrap_or(json!("system")));
    fields.insert("ui_font".to_string(), json!(settings.appearance.font_family.as_str()));
    fields.insert("font_size".to_string(), json!(settings.appearance.font_size.as_str()));
    fields.insert("icon_size".to_string(), json!(settings.appearance.icon_size.as_str()));
    fields.insert("ui_scale".to_string(), json!(settings.appearance.ui_scale.as_str()));
    reset_fields.insert("theme".to_string(), serde_json::to_value(defaults.theme).unwrap_or(json!("system")));
    reset_fields.insert("ui_font".to_string(), json!(defaults.appearance.font_family.as_str()));
    reset_fields.insert("font_size".to_string(), json!(defaults.appearance.font_size.as_str()));
    reset_fields.insert("icon_size".to_string(), json!(defaults.appearance.icon_size.as_str()));
    reset_fields.insert("ui_scale".to_string(), json!(defaults.appearance.ui_scale.as_str()));
    (specs, keys)
}

fn build_painter_extra_tabs(
    settings: &AppSettings,
    defaults: &AppSettings,
    field_specs: &mut Vec<DialogFieldSpec>,
    fields: &mut BTreeMap<String, Value>,
    reset_fields: &mut BTreeMap<String, Value>,
) -> Vec<DialogTabSpec> {
    let checker_choices = CheckerboardStyle::ALL
        .iter()
        .map(|s| DialogChoice { value: s.id().to_string(), label: s.label_key().to_string() })
        .collect();
    let checker_size_choices = CheckerboardSize::ALL
        .iter()
        .map(|s| DialogChoice { value: s.id().to_string(), label: s.label_key().to_string() })
        .collect();
    let warmup_choices = AiWarmupSetting::ALL
        .iter()
        .map(|p| DialogChoice { value: p.id().to_string(), label: p.label_key().to_string() })
        .collect();

    field_specs.extend([
        DialogFieldSpec {
            key: "checkerboard_style".to_string(),
            label: "Transparency Grid".to_string(),
            label_key: Some("ui.settings.checker_style".to_string()),
            kind: DialogFieldKind::LocalizedSelect { options: checker_choices },
            disabled: false,
            ..Default::default()
        },
        DialogFieldSpec {
            key: "checkerboard_size".to_string(),
            label: "Grid Cell Size".to_string(),
            label_key: Some("ui.settings.checker_size".to_string()),
            kind: DialogFieldKind::LocalizedSelect { options: checker_size_choices },
            disabled: false,
            ..Default::default()
        },
        DialogFieldSpec {
            key: "default_show_rulers".to_string(),
            label: "Show Rulers by Default".to_string(),
            label_key: Some("ui.settings.default_show_rulers".to_string()),
            kind: DialogFieldKind::Toggle,
            disabled: false,
            ..Default::default()
        },
        DialogFieldSpec {
            key: "default_show_grid".to_string(),
            label: "Show Grid by Default".to_string(),
            label_key: Some("ui.settings.default_show_grid".to_string()),
            kind: DialogFieldKind::Toggle,
            disabled: false,
            ..Default::default()
        },
        DialogFieldSpec {
            key: "default_pixel_grid".to_string(),
            label: "Show Pixel Grid by Default".to_string(),
            label_key: Some("ui.settings.default_pixel_grid".to_string()),
            kind: DialogFieldKind::Toggle,
            disabled: false,
            ..Default::default()
        },
        DialogFieldSpec {
            key: "default_snap_enabled".to_string(),
            label: "Enable Snapping by Default".to_string(),
            label_key: Some("ui.settings.default_snap_enabled".to_string()),
            kind: DialogFieldKind::Toggle,
            disabled: false,
            ..Default::default()
        },
        DialogFieldSpec {
            key: "max_history_steps".to_string(),
            label: "Max History Steps".to_string(),
            label_key: Some("ui.settings.max_history_steps".to_string()),
            kind: DialogFieldKind::Number { min: MIN_HISTORY_STEPS as f64, max: MAX_HISTORY_STEPS as f64, step: 10.0 },
            disabled: false,
            ..Default::default()
        },
        DialogFieldSpec {
            key: "autosave_enabled".to_string(),
            label: "Enable Auto-Save".to_string(),
            label_key: Some("ui.settings.autosave_enabled".to_string()),
            kind: DialogFieldKind::Toggle,
            disabled: false,
            ..Default::default()
        },
        DialogFieldSpec {
            key: "autosave_interval_secs".to_string(),
            label: "Auto-Save Interval (s)".to_string(),
            label_key: Some("ui.settings.autosave_interval_secs".to_string()),
            kind: DialogFieldKind::Number { min: MIN_AUTOSAVE_SECS as f64, max: MAX_AUTOSAVE_SECS as f64, step: 15.0 },
            disabled: false,
            ..Default::default()
        },
        DialogFieldSpec {
            key: "ai_warmup_policy".to_string(),
            label: "Model Warm-Up Policy".to_string(),
            label_key: Some("ui.settings.ai_warmup_policy".to_string()),
            kind: DialogFieldKind::LocalizedSelect { options: warmup_choices },
            disabled: false,
            ..Default::default()
        },
    ]);

    fields.insert("checkerboard_style".to_string(), json!(settings.checkerboard_style.id()));
    fields.insert("checkerboard_size".to_string(), json!(settings.checkerboard_size.id()));
    fields.insert("default_show_rulers".to_string(), json!(settings.default_show_rulers));
    fields.insert("default_show_grid".to_string(), json!(settings.default_show_grid));
    fields.insert("default_pixel_grid".to_string(), json!(settings.default_pixel_grid));
    fields.insert("default_snap_enabled".to_string(), json!(settings.default_snap_enabled));
    fields.insert("max_history_steps".to_string(), json!(settings.max_history_steps));
    fields.insert("autosave_enabled".to_string(), json!(settings.autosave_enabled));
    fields.insert("autosave_interval_secs".to_string(), json!(settings.autosave_interval_secs));
    fields.insert("ai_warmup_policy".to_string(), json!(settings.ai_warmup_policy.id()));

    reset_fields.insert("checkerboard_style".to_string(), json!(defaults.checkerboard_style.id()));
    reset_fields.insert("checkerboard_size".to_string(), json!(defaults.checkerboard_size.id()));
    reset_fields.insert("default_show_rulers".to_string(), json!(defaults.default_show_rulers));
    reset_fields.insert("default_show_grid".to_string(), json!(defaults.default_show_grid));
    reset_fields.insert("default_pixel_grid".to_string(), json!(defaults.default_pixel_grid));
    reset_fields.insert("default_snap_enabled".to_string(), json!(defaults.default_snap_enabled));
    reset_fields.insert("max_history_steps".to_string(), json!(defaults.max_history_steps));
    reset_fields.insert("autosave_enabled".to_string(), json!(defaults.autosave_enabled));
    reset_fields.insert("autosave_interval_secs".to_string(), json!(defaults.autosave_interval_secs));
    reset_fields.insert("ai_warmup_policy".to_string(), json!(defaults.ai_warmup_policy.id()));

    let mut shortcut_keys = Vec::new();
    for sc in crate::CUSTOMIZABLE_PAINTER_SHORTCUTS {
        let active_val = settings.shortcut_overrides.get(sc.action_id).map_or(sc.default_chord, String::as_str);
        field_specs.push(DialogFieldSpec {
            key: sc.action_id.to_string(),
            label: sc.fallback_label.to_string(),
            label_key: Some(sc.label_key.to_string()),
            kind: DialogFieldKind::Text,
            disabled: false,
            ..Default::default()
        });
        shortcut_keys.push(sc.action_id.to_string());
        fields.insert(sc.action_id.to_string(), json!(active_val));
        reset_fields.insert(sc.action_id.to_string(), json!(sc.default_chord));
    }

    vec![
        DialogTabSpec {
            id: "canvas".to_string(),
            label: "Canvas".to_string(),
            label_key: Some("ui.settings.tab.canvas".to_string()),
            fields: vec![
                "checkerboard_style".to_string(),
                "checkerboard_size".to_string(),
                "default_show_rulers".to_string(),
                "default_show_grid".to_string(),
                "default_pixel_grid".to_string(),
                "default_snap_enabled".to_string(),
            ],
        },
        DialogTabSpec {
            id: "performance".to_string(),
            label: "Performance".to_string(),
            label_key: Some("ui.settings.tab.performance".to_string()),
            fields: vec![
                "max_history_steps".to_string(),
                "autosave_enabled".to_string(),
                "autosave_interval_secs".to_string(),
            ],
        },
        DialogTabSpec {
            id: "ai".to_string(),
            label: "AI & Models".to_string(),
            label_key: Some("ui.settings.tab.ai".to_string()),
            fields: vec!["ai_warmup_policy".to_string()],
        },
        DialogTabSpec {
            id: "shortcuts".to_string(),
            label: "Shortcuts".to_string(),
            label_key: Some("ui.settings.tab.shortcuts".to_string()),
            fields: shortcut_keys,
        },
    ]
}

fn build_settings_dialog_schema(
    scope: SettingsScope,
    settings: &AppSettings,
    note_text: &str,
    config_path: &str,
    defaults: &AppSettings,
    default_note: &str,
    tr: &dyn Fn(&str) -> String,
) -> SettingsDialogSchema {
    let mut field_specs = Vec::new();
    let mut general_keys = Vec::new();
    let mut fields = BTreeMap::new();
    let mut reset_fields = BTreeMap::new();

    if scope == SettingsScope::Viewer {
        let backend_choices = ViewerBackend::ALL_IDS
            .iter()
            .map(|id| DialogChoice {
                value: (*id).to_string(),
                label: match *id {
                    "egui-glow" => "ui.settings.backend.egui_glow",
                    _ => "ui.settings.backend.iced_wgpu",
                }
                .to_string(),
            })
            .collect();
        let startup_fit_choices = StartupWindowFit::ALL_IDS
            .iter()
            .map(|id| DialogChoice { value: (*id).to_string(), label: format!("ui.settings.startup_fit.{id}") })
            .collect();
        field_specs.extend([
            DialogFieldSpec {
                key: "viewer_backend".to_string(),
                label: "Renderer Backend".to_string(),
                label_key: Some("ui.settings.backend".to_string()),
                kind: DialogFieldKind::LocalizedSelect { options: backend_choices },
                disabled: false,
                ..Default::default()
            },
            DialogFieldSpec {
                key: "restart_note".to_string(),
                label: String::new(),
                label_key: None,
                kind: DialogFieldKind::Info,
                disabled: true,
                ..Default::default()
            },
            DialogFieldSpec {
                key: "startup_fit".to_string(),
                label: "Startup Window".to_string(),
                label_key: Some("ui.settings.startup_fit".to_string()),
                kind: DialogFieldKind::LocalizedSelect { options: startup_fit_choices },
                disabled: false,
                ..Default::default()
            },
        ]);
        general_keys.extend(["viewer_backend".to_string(), "restart_note".to_string(), "startup_fit".to_string()]);
        fields.insert("viewer_backend".to_string(), json!(settings.viewer_backend.as_str()));
        fields.insert("restart_note".to_string(), json!(note_text));
        fields.insert("startup_fit".to_string(), json!(settings.startup_fit.as_str()));
        reset_fields.insert("viewer_backend".to_string(), json!(defaults.viewer_backend.as_str()));
        reset_fields.insert("restart_note".to_string(), json!(default_note));
        reset_fields.insert("startup_fit".to_string(), json!(defaults.startup_fit.as_str()));
    }

    let locale_choices = Locale::ALL
        .iter()
        .map(|l| DialogChoice { value: l.code().to_string(), label: format!("ui.settings.locale.{}", l.code()) })
        .collect();
    field_specs.push(DialogFieldSpec {
        key: "locale".to_string(),
        label: "Language".to_string(),
        label_key: Some("ui.settings.locale".to_string()),
        kind: DialogFieldKind::LocalizedSelect { options: locale_choices },
        disabled: false,
        ..Default::default()
    });
    general_keys.push("locale".to_string());
    fields.insert("locale".to_string(), json!(settings.locale.code()));
    reset_fields.insert("locale".to_string(), json!(defaults.locale.code()));

    let (appearance_specs, appearance_keys) =
        appearance_field_specs(settings, defaults, tr, &mut fields, &mut reset_fields);
    field_specs.extend(appearance_specs);

    if scope == SettingsScope::Viewer {
        field_specs.extend([
            DialogFieldSpec {
                key: "auto_hide_toolbar".to_string(),
                label: "Auto-hide Top Toolbar".to_string(),
                label_key: Some("ui.settings.auto_hide_toolbar".to_string()),
                kind: DialogFieldKind::Toggle,
                disabled: false,
                ..Default::default()
            },
            DialogFieldSpec {
                key: "show_viewer_controls".to_string(),
                label: "Show Viewer Controls".to_string(),
                label_key: Some("ui.settings.show_viewer_controls".to_string()),
                kind: DialogFieldKind::Toggle,
                disabled: false,
                ..Default::default()
            },
            DialogFieldSpec {
                key: "show_status_bar".to_string(),
                label: "Show Status Bar".to_string(),
                label_key: Some("ui.settings.show_status_bar".to_string()),
                kind: DialogFieldKind::Toggle,
                disabled: false,
                ..Default::default()
            },
        ]);
        general_keys.extend([
            "auto_hide_toolbar".to_string(),
            "show_viewer_controls".to_string(),
            "show_status_bar".to_string(),
        ]);
        fields.insert("auto_hide_toolbar".to_string(), json!(settings.auto_hide_toolbar));
        fields.insert("show_viewer_controls".to_string(), json!(settings.show_viewer_controls));
        fields.insert("show_status_bar".to_string(), json!(settings.show_status_bar));
        reset_fields.insert("auto_hide_toolbar".to_string(), json!(defaults.auto_hide_toolbar));
        reset_fields.insert("show_viewer_controls".to_string(), json!(defaults.show_viewer_controls));
        reset_fields.insert("show_status_bar".to_string(), json!(defaults.show_status_bar));
    }

    let mut extra_tabs = Vec::new();
    if scope == SettingsScope::Painter {
        extra_tabs = build_painter_extra_tabs(settings, defaults, &mut field_specs, &mut fields, &mut reset_fields);
    }

    field_specs.push(DialogFieldSpec {
        key: "debug_ime_input".to_string(),
        label: "IME Input Test".to_string(),
        label_key: Some("ui.settings.debug.ime_input".to_string()),
        kind: DialogFieldKind::Text,
        disabled: false,
        ..Default::default()
    });
    field_specs.push(DialogFieldSpec {
        key: "debug_config_path".to_string(),
        label: "Config File".to_string(),
        label_key: Some("ui.settings.debug.config_path".to_string()),
        kind: DialogFieldKind::Info,
        disabled: true,
        ..Default::default()
    });
    fields.insert("debug_ime_input".to_string(), json!(""));
    reset_fields.insert("debug_ime_input".to_string(), json!(""));
    fields.insert("debug_config_path".to_string(), json!(config_path));
    reset_fields.insert("debug_config_path".to_string(), json!(config_path));

    (field_specs, general_keys, appearance_keys, extra_tabs, fields, reset_fields)
}

impl SettingsSlotSnapshot {
    fn from_slot(slot: &SettingsSlot, ui: &UiState) -> Self {
        let mut settings = slot.settings.clone();
        settings.theme = ui.theme;
        settings.appearance = ui.appearance;
        settings.locale = ui.locale;
        settings.auto_hide_toolbar = ui.auto_hide_toolbar;
        settings.show_viewer_controls = ui.show_viewer_controls;
        settings.show_status_bar = ui.show_status_bar;
        settings.canvas_control_scheme = crate::CanvasControlScheme::Krita;
        settings.krita_canvas_mode = true;
        settings.shortcut_overrides = ui.shortcut_overrides.clone();
        settings.checkerboard_style = ui.checkerboard_style;
        settings.checkerboard_size = ui.checkerboard_size;
        settings.default_show_rulers = ui.default_show_rulers;
        settings.default_show_grid = ui.default_show_grid;
        settings.default_pixel_grid = ui.default_pixel_grid;
        settings.default_snap_enabled = ui.default_snap_enabled;
        settings.max_history_steps = ui.max_history_steps;
        settings.autosave_enabled = ui.autosave_enabled;
        settings.autosave_interval_secs = ui.autosave_interval_secs;
        settings.ai_warmup_policy = ui.ai_warmup_policy;
        Self { settings, restart_note: ui.tr("ui.settings.restart_note") }
    }
}

#[derive(Deserialize)]
struct SettingsApplyParams {
    viewer_backend: Option<String>,
    startup_fit: Option<String>,
    theme: Option<UiThemeMode>,
    ui_font: Option<String>,
    font_size: Option<String>,
    icon_size: Option<String>,
    ui_scale: Option<String>,
    locale: Option<Locale>,
    auto_hide_toolbar: Option<bool>,
    show_viewer_controls: Option<bool>,
    show_status_bar: Option<bool>,
    canvas_control_scheme: Option<String>,
    krita_canvas_mode: Option<bool>,
    checkerboard_style: Option<String>,
    checkerboard_size: Option<String>,
    default_show_rulers: Option<bool>,
    default_show_grid: Option<bool>,
    default_pixel_grid: Option<bool>,
    default_snap_enabled: Option<bool>,
    max_history_steps: Option<f64>,
    autosave_enabled: Option<bool>,
    autosave_interval_secs: Option<f64>,
    ai_warmup_policy: Option<String>,
}

fn parse_opt_enum<T>(raw: Option<&str>, field: &str, parse: fn(&str) -> Option<T>) -> Result<Option<T>> {
    match raw {
        Some(val) => parse(val).map(Some).ok_or_else(|| EngineError::InvalidParams {
            command: "settings.apply".to_string(),
            message: format!("unknown {field} `{val}`"),
        }),
        None => Ok(None),
    }
}

struct ParsedEnums {
    scheme: Option<crate::CanvasControlScheme>,
    checker_style: Option<CheckerboardStyle>,
    checker_size: Option<CheckerboardSize>,
    warmup: Option<AiWarmupSetting>,
}

fn apply_settings_to_ui(
    ui: &mut UiState,
    p: &SettingsApplyParams,
    enums: ParsedEnums,
    shortcuts: BTreeMap<String, String>,
) {
    if let Some(t) = p.theme {
        ui.theme = t;
    }
    if let Some(raw) = p.ui_font.as_deref().and_then(UiFontFamily::from_id) {
        ui.appearance.font_family = raw;
    }
    if let Some(raw) = p.font_size.as_deref().and_then(UiFontSize::from_id) {
        ui.appearance.font_size = raw;
    }
    if let Some(raw) = p.icon_size.as_deref().and_then(UiIconSize::from_id) {
        ui.appearance.icon_size = raw;
    }
    if let Some(raw) = p.ui_scale.as_deref().and_then(UiScalePreference::from_id) {
        ui.appearance.ui_scale = raw;
    }
    if let Some(l) = p.locale {
        ui.locale = l;
    }
    if let Some(v) = p.auto_hide_toolbar {
        ui.auto_hide_toolbar = v;
    }
    if let Some(v) = p.show_viewer_controls {
        ui.show_viewer_controls = v;
    }
    if let Some(v) = p.show_status_bar {
        ui.show_status_bar = v;
    }
    if enums.scheme.is_some() {
        ui.canvas_control_scheme = crate::CanvasControlScheme::Krita;
        ui.krita_canvas_mode = true;
    }
    if let Some(v) = enums.checker_style {
        ui.checkerboard_style = v;
    }
    if let Some(v) = enums.checker_size {
        ui.checkerboard_size = v;
    }
    if let Some(v) = p.default_show_rulers {
        ui.default_show_rulers = v;
    }
    if let Some(v) = p.default_show_grid {
        ui.default_show_grid = v;
    }
    if let Some(v) = p.default_pixel_grid {
        ui.default_pixel_grid = v;
    }
    if let Some(v) = p.default_snap_enabled {
        ui.default_snap_enabled = v;
    }
    if let Some(v) = p.max_history_steps {
        ui.max_history_steps =
            (v.round() as isize).clamp(MIN_HISTORY_STEPS as isize, MAX_HISTORY_STEPS as isize) as usize;
    }
    if let Some(v) = p.autosave_enabled {
        ui.autosave_enabled = v;
    }
    if let Some(v) = p.autosave_interval_secs {
        ui.autosave_interval_secs =
            (v.round() as i64).clamp(i64::from(MIN_AUTOSAVE_SECS), i64::from(MAX_AUTOSAVE_SECS)) as u32;
    }
    if let Some(v) = enums.warmup {
        ui.ai_warmup_policy = v;
    }
    ui.shortcut_overrides = shortcuts;
    ui.bump_revision();
}

fn cmd_settings_apply(s: &mut Session, params: &Value) -> Result<Value> {
    let p: SettingsApplyParams = parse_params("settings.apply", params)?;

    let parsed_scheme = match parse_opt_enum(
        p.canvas_control_scheme.as_deref(),
        "canvas_control_scheme",
        crate::CanvasControlScheme::from_id,
    )? {
        Some(_) => Some(crate::CanvasControlScheme::Krita),
        None => p.krita_canvas_mode.map(|_| crate::CanvasControlScheme::Krita),
    };
    let enums = ParsedEnums {
        scheme: parsed_scheme,
        checker_style: parse_opt_enum(
            p.checkerboard_style.as_deref(),
            "checkerboard_style",
            CheckerboardStyle::from_id,
        )?,
        checker_size: parse_opt_enum(p.checkerboard_size.as_deref(), "checkerboard_size", CheckerboardSize::from_id)?,
        warmup: parse_opt_enum(p.ai_warmup_policy.as_deref(), "ai_warmup_policy", AiWarmupSetting::from_id)?,
    };

    let (prev_backend, boot_backend, prev_startup_fit, mut next_shortcuts) = {
        let slot = s.slot::<SettingsSlot>()?;
        (
            slot.settings.viewer_backend,
            slot.boot_backend,
            slot.settings.startup_fit,
            slot.settings.shortcut_overrides.clone(),
        )
    };
    let next_backend =
        parse_opt_enum(p.viewer_backend.as_deref(), "viewer_backend", ViewerBackend::from_id)?.unwrap_or(prev_backend);
    let next_startup_fit =
        parse_opt_enum(p.startup_fit.as_deref(), "startup_fit", StartupWindowFit::from_id)?.unwrap_or(prev_startup_fit);

    if let Some(obj) = params.as_object() {
        for sc in crate::CUSTOMIZABLE_PAINTER_SHORTCUTS {
            if let Some(raw) = obj.get(sc.action_id).and_then(Value::as_str) {
                apply_shortcut_override_entry(&mut next_shortcuts, sc, raw);
            }
        }
    }

    let snapshot = {
        let ui = s.slot_mut::<UiState>()?;
        apply_settings_to_ui(ui, &p, enums, next_shortcuts);
        SettingsSlotSnapshot::from_slot(&SettingsSlot::default(), ui).settings
    };
    s.set_max_history(snapshot.max_history_steps);

    let restart_required = boot_backend.map_or(next_backend != prev_backend, |b| b != next_backend);
    {
        let slot = s.slot_mut::<SettingsSlot>()?;
        slot.settings = snapshot;
        slot.settings.viewer_backend = next_backend;
        slot.settings.startup_fit = next_startup_fit;
        slot.pending_restart_backend = restart_required.then_some(next_backend);
    }
    persist_if_attached(s)?;

    let notice_msg = if restart_required {
        let tpl = s.slot::<UiState>()?.tr("ui.settings.saved_restart");
        tpl.replace("{backend}", next_backend.as_str())
    } else {
        s.slot::<UiState>()?.tr("ui.settings.saved")
    };
    let _ = s.execute(CommandInvocation::new("ui.notice.push", json!({ "message": notice_msg })));

    let slot = s.slot::<SettingsSlot>()?;
    Ok(json!({
        "settings": slot.settings,
        "restart_required": restart_required,
    }))
}

fn cmd_settings_preview(s: &mut Session, params: &Value) -> Result<Value> {
    #[derive(Deserialize)]
    struct P {
        theme: Option<UiThemeMode>,
        ui_font: Option<String>,
        font_size: Option<String>,
        icon_size: Option<String>,
        ui_scale: Option<String>,
        locale: Option<Locale>,
        auto_hide_toolbar: Option<bool>,
        show_viewer_controls: Option<bool>,
        show_status_bar: Option<bool>,
        canvas_control_scheme: Option<String>,
        krita_canvas_mode: Option<bool>,
        checkerboard_style: Option<String>,
        checkerboard_size: Option<String>,
    }
    let p: P = parse_params("settings.preview", params)?;
    let ui = s.slot_mut::<UiState>()?;
    if let Some(t) = p.theme {
        ui.theme = t;
    }
    if let Some(raw) = p.ui_font.as_deref().and_then(UiFontFamily::from_id) {
        ui.appearance.font_family = raw;
    }
    if let Some(raw) = p.font_size.as_deref().and_then(UiFontSize::from_id) {
        ui.appearance.font_size = raw;
    }
    if let Some(raw) = p.icon_size.as_deref().and_then(UiIconSize::from_id) {
        ui.appearance.icon_size = raw;
    }
    if let Some(raw) = p.ui_scale.as_deref().and_then(UiScalePreference::from_id) {
        ui.appearance.ui_scale = raw;
    }
    if let Some(l) = p.locale {
        ui.locale = l;
    }
    if let Some(v) = p.auto_hide_toolbar {
        ui.auto_hide_toolbar = v;
    }
    if let Some(v) = p.show_viewer_controls {
        ui.show_viewer_controls = v;
    }
    if let Some(v) = p.show_status_bar {
        ui.show_status_bar = v;
    }
    if p.canvas_control_scheme.as_deref().and_then(crate::CanvasControlScheme::from_id).is_some()
        || p.krita_canvas_mode.is_some()
    {
        ui.canvas_control_scheme = crate::CanvasControlScheme::Krita;
        ui.krita_canvas_mode = true;
    }
    if let Some(v) = p.checkerboard_style.as_deref().and_then(CheckerboardStyle::from_id) {
        ui.checkerboard_style = v;
    }
    if let Some(v) = p.checkerboard_size.as_deref().and_then(CheckerboardSize::from_id) {
        ui.checkerboard_size = v;
    }
    let note = ui.tr("ui.settings.restart_note");
    if let Some(d) = ui.dialogs.iter_mut().rev().find(|d| d.kind == "app_settings")
        && d.fields.contains_key("restart_note")
    {
        d.fields.insert("restart_note".to_string(), json!(note));
    }
    ui.bump_revision();
    Ok(json!({ "theme": ui.theme, "locale": ui.locale, "revision": ui.revision }))
}

fn cmd_settings_cancel(s: &mut Session, _: &Value) -> Result<Value> {
    let saved = s.slot::<SettingsSlot>()?.settings.clone();
    let ui = s.slot_mut::<UiState>()?;
    ui.theme = saved.theme;
    ui.appearance = saved.appearance;
    ui.locale = saved.locale;
    ui.auto_hide_toolbar = saved.auto_hide_toolbar;
    ui.show_viewer_controls = saved.show_viewer_controls;
    ui.show_status_bar = saved.show_status_bar;
    ui.canvas_control_scheme = crate::CanvasControlScheme::Krita;
    ui.krita_canvas_mode = true;
    ui.shortcut_overrides = saved.shortcut_overrides;
    ui.checkerboard_style = saved.checkerboard_style;
    ui.checkerboard_size = saved.checkerboard_size;
    ui.default_show_rulers = saved.default_show_rulers;
    ui.default_show_grid = saved.default_show_grid;
    ui.default_pixel_grid = saved.default_pixel_grid;
    ui.default_snap_enabled = saved.default_snap_enabled;
    ui.max_history_steps = saved.max_history_steps;
    ui.autosave_enabled = saved.autosave_enabled;
    ui.autosave_interval_secs = saved.autosave_interval_secs;
    ui.ai_warmup_policy = saved.ai_warmup_policy;
    ui.bump_revision();
    Ok(json!({ "restored": true, "theme": ui.theme, "locale": ui.locale }))
}

fn apply_shortcut_override_entry(
    overrides: &mut BTreeMap<String, String>,
    sc: &crate::CustomizableShortcut,
    raw: &str,
) {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        overrides.remove(sc.action_id);
        return;
    }
    if let Some(parsed) = crate::ShortcutChord::parse(trimmed) {
        let canonical = parsed.format_canonical();
        if canonical.eq_ignore_ascii_case(sc.default_chord) {
            overrides.remove(sc.action_id);
        } else {
            overrides.insert(sc.action_id.to_string(), canonical);
        }
    }
}

fn cmd_shortcuts_list(s: &mut Session, _: &Value) -> Result<Value> {
    let overrides = s.slot::<SettingsSlot>()?.settings.shortcut_overrides.clone();
    let entries: Vec<Value> = crate::CUSTOMIZABLE_PAINTER_SHORTCUTS
        .iter()
        .map(|sc| {
            let custom = overrides.get(sc.action_id).cloned();
            let active = custom.as_deref().unwrap_or(sc.default_chord);
            json!({
                "action": sc.action_id,
                "command": sc.command_id,
                "default": sc.default_chord,
                "override": custom,
                "active": active,
            })
        })
        .collect();
    Ok(json!({ "shortcuts": entries, "overrides": overrides }))
}

fn cmd_shortcuts_set(s: &mut Session, params: &Value) -> Result<Value> {
    #[derive(Deserialize)]
    struct P {
        action: String,
        chord: String,
    }
    let p: P = parse_params("settings.shortcuts.set", params)?;
    let spec = crate::find_customizable_shortcut(&p.action).ok_or_else(|| EngineError::InvalidParams {
        command: "settings.shortcuts.set".to_string(),
        message: format!("unknown shortcut action `{}`", p.action),
    })?;
    let trimmed = p.chord.trim();
    if !trimmed.is_empty() && crate::ShortcutChord::parse(trimmed).is_none() {
        return Err(EngineError::InvalidParams {
            command: "settings.shortcuts.set".to_string(),
            message: format!("invalid shortcut chord `{}`", p.chord),
        });
    }
    let next_overrides = {
        let slot = s.slot_mut::<SettingsSlot>()?;
        apply_shortcut_override_entry(&mut slot.settings.shortcut_overrides, spec, trimmed);
        slot.settings.shortcut_overrides.clone()
    };
    if let Ok(ui) = s.slot_mut::<UiState>() {
        ui.shortcut_overrides = next_overrides.clone();
        ui.bump_revision();
    }
    persist_if_attached(s)?;
    Ok(json!({
        "action": spec.action_id,
        "active": next_overrides.get(spec.action_id).map_or(spec.default_chord, String::as_str),
        "overrides": next_overrides,
    }))
}

fn cmd_shortcuts_reset(s: &mut Session, params: &Value) -> Result<Value> {
    let action = params.get("action").and_then(Value::as_str);
    let next_overrides = {
        let slot = s.slot_mut::<SettingsSlot>()?;
        if let Some(id) = action {
            slot.settings.shortcut_overrides.remove(id);
        } else {
            slot.settings.shortcut_overrides.clear();
        }
        slot.settings.shortcut_overrides.clone()
    };
    if let Ok(ui) = s.slot_mut::<UiState>() {
        ui.shortcut_overrides = next_overrides.clone();
        ui.bump_revision();
    }
    persist_if_attached(s)?;
    Ok(json!({ "overrides": next_overrides }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_round_trip_and_backend_lookup() -> std::result::Result<(), Box<dyn std::error::Error>> {
        let dir = std::env::temp_dir().join(format!("photon_painter_settings_test_{}", std::process::id()));
        let path = dir.join("settings.json");

        let cfg = AppSettings {
            viewer_backend: ViewerBackend::EguiGlow,
            startup_fit: StartupWindowFit::AutoFit,
            theme: UiThemeMode::Light,
            appearance: UiAppearance {
                font_family: UiFontFamily::AdwaitaSans,
                font_size: UiFontSize::Large,
                icon_size: UiIconSize::Compact,
                ui_scale: UiScalePreference::Scale125,
            },
            locale: Locale::Vi,
            auto_hide_toolbar: false,
            show_viewer_controls: true,
            show_status_bar: false,
            canvas_control_scheme: crate::CanvasControlScheme::Krita,
            krita_canvas_mode: true,
            shortcut_overrides: BTreeMap::from([("shortcut.tool.brush".to_string(), "Alt+B".to_string())]),
            checkerboard_style: CheckerboardStyle::Light,
            checkerboard_size: CheckerboardSize::Large,
            default_show_rulers: true,
            default_show_grid: true,
            default_pixel_grid: true,
            default_snap_enabled: false,
            max_history_steps: 200,
            autosave_enabled: false,
            autosave_interval_secs: 180,
            ai_warmup_policy: AiWarmupSetting::OnDemand,
        };
        cfg.save_to(&path)?;
        let loaded = AppSettings::load_from(&path);
        assert_eq!(loaded, cfg);
        assert!(!AppSettings::default().show_status_bar);
        assert_eq!(ViewerBackend::from_id("egui-glow"), Some(ViewerBackend::EguiGlow));
        assert_eq!(AppSettings::default().viewer_backend, ViewerBackend::EguiGlow);
        assert_eq!(ViewerBackend::EguiGlow.viewer_executable(), "photoncz-viewer-egui-glow");
        assert_eq!(ViewerBackend::IcedWgpu.viewer_executable(), "photoncz-viewer-iced-wgpu");

        let _ = fs::remove_dir_all(&dir);
        Ok(())
    }

    #[test]
    fn painter_settings_scope_omits_viewer_backend_and_preserves_saved_viewer_prefs()
    -> std::result::Result<(), Box<dyn std::error::Error>> {
        let mut install = photon_painter_engine_core::registry::Install::new();
        crate::register(&mut install);
        let mut session = Session::from_install(install);
        session.slot_mut::<SettingsSlot>()?.settings.viewer_backend = ViewerBackend::EguiGlow;
        set_settings_scope(&mut session, SettingsScope::Painter)?;

        let out = session.execute(CommandInvocation::new("settings.open", json!({})))?;
        let specs = out.data.get("field_specs").and_then(Value::as_array).ok_or("missing field_specs")?;
        let keys: Vec<&str> = specs.iter().filter_map(|f| f.get("key").and_then(Value::as_str)).collect();
        assert!(!keys.contains(&"viewer_backend"));
        assert!(!keys.contains(&"canvas_control_scheme"));
        assert!(keys.contains(&"shortcut.tool.brush"));
        assert!(keys.contains(&"shortcut.layer.inherit_alpha"));
        assert!(keys.contains(&"checkerboard_style"));
        assert!(keys.contains(&"max_history_steps"));
        assert!(keys.contains(&"ai_warmup_policy"));
        assert!(keys.contains(&"debug_ime_input"));
        assert!(keys.contains(&"debug_config_path"));
        assert_eq!(out.data.get("tab_placement").and_then(Value::as_str), Some("left"));
        assert_eq!(out.data.get("preferred_width").and_then(Value::as_f64), Some(680.0));

        // Applying Painter settings must not clobber Viewer's saved backend
        let _ = session.execute(CommandInvocation::new(
            "settings.apply",
            json!({
                "theme": "light",
                "locale": "vi",
                "checkerboard_style": "medium",
                "max_history_steps": 160,
                "ai_warmup_policy": "idle_after_startup"
            }),
        ))?;
        let slot = session.slot::<SettingsSlot>()?;
        assert_eq!(slot.settings.viewer_backend, ViewerBackend::EguiGlow);
        assert_eq!(slot.settings.theme, UiThemeMode::Light);
        assert_eq!(slot.settings.locale, Locale::Vi);
        assert_eq!(slot.settings.checkerboard_style, CheckerboardStyle::Medium);
        assert_eq!(slot.settings.max_history_steps, 160);
        assert_eq!(session.max_history(), 160);
        assert_eq!(slot.settings.ai_warmup_policy, AiWarmupSetting::IdleAfterStartup);
        assert!(
            session.execute(CommandInvocation::new("settings.apply", json!({ "checkerboard_style": "neon" }))).is_err()
        );
        Ok(())
    }

    #[test]
    fn legacy_canvas_control_scheme_normalizes_to_krita() -> std::result::Result<(), Box<dyn std::error::Error>> {
        let dir = std::env::temp_dir().join(format!("photon_painter_legacy_scheme_{}", std::process::id()));
        fs::create_dir_all(&dir)?;
        let path = dir.join("settings.json");

        for legacy in ["photoshop", "hybrid"] {
            fs::write(&path, format!(r#"{{ "canvas_control_scheme": "{legacy}", "krita_canvas_mode": false }}"#))?;
            let loaded = AppSettings::load_from(&path);
            assert_eq!(loaded.canvas_control_scheme, crate::CanvasControlScheme::Krita);
            assert!(loaded.krita_canvas_mode);
        }

        let mut install = photon_painter_engine_core::registry::Install::new();
        crate::register(&mut install);
        let mut session = Session::from_install(install);

        let _ = session.execute(CommandInvocation::new(
            "settings.apply",
            json!({ "canvas_control_scheme": "photoshop", "krita_canvas_mode": false }),
        ))?;
        assert_eq!(session.slot::<UiState>()?.canvas_control_scheme, crate::CanvasControlScheme::Krita);
        assert!(session.slot::<UiState>()?.krita_canvas_mode);
        assert_eq!(session.slot::<SettingsSlot>()?.settings.canvas_control_scheme, crate::CanvasControlScheme::Krita);

        let _ =
            session.execute(CommandInvocation::new("settings.apply", json!({ "canvas_control_scheme": "hybrid" })))?;
        assert_eq!(session.slot::<UiState>()?.canvas_control_scheme, crate::CanvasControlScheme::Krita);

        assert!(
            session
                .execute(CommandInvocation::new("settings.apply", json!({ "canvas_control_scheme": "invalid_scheme" })))
                .is_err()
        );

        let _ = fs::remove_dir_all(&dir);
        Ok(())
    }
}
