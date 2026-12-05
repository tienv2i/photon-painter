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
    pub input: InputKind,
    pub output: OutputKind,
    pub dialog: Option<Dialog>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Dialog {
    pub title: Text,
    #[serde(default)]
    pub fields: Vec<String>,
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
