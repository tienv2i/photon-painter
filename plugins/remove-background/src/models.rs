use crate::Result;
use painter_plugin_api::{JobProgress, MODEL_CACHE_DIR_SETTING, Settings};
use sha2::{Digest, Sha256};
use std::{
    env, fs,
    io::{Read, Write},
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

const RELEASE: &str = "https://github.com/danielgatis/rembg/releases/download/v0.0.0";

#[derive(Clone, Copy)]
pub struct Model {
    pub id: &'static str,
    /// Direct URL; when `None` the file is fetched from the rembg release assets.
    url: Option<&'static str>,
    asset: Option<&'static str>,
    pub family: Family,
    bytes: u64,
    /// `None` when upstream does not publish a checksum: the downloaded file is then
    /// verified by loading it with the runtime.
    sha256: Option<&'static str>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Family {
    U2Net,
    IsNetAnime,
    IsNetGeneral,
    BiRefNet,
    VitMatte,
}

impl Family {
    pub fn input(self) -> (u32, [f32; 3], [f32; 3]) {
        let imagenet_mean = [0.485, 0.456, 0.406];
        let imagenet_std = [0.229, 0.224, 0.225];
        match self {
            Self::U2Net => (320, imagenet_mean, imagenet_std),
            Self::IsNetAnime => (1024, imagenet_mean, [1.0; 3]),
            Self::IsNetGeneral => (1024, [0.5; 3], [1.0; 3]),
            Self::BiRefNet => (1024, imagenet_mean, imagenet_std),
            Self::VitMatte => (0, [0.0; 3], [1.0; 3]),
        }
    }

    pub fn score(self, value: f32) -> f32 {
        match self {
            Self::BiRefNet => 1.0 / (1.0 + (-value).exp()),
            _ => value,
        }
    }
}

const MODELS: &[Model] = &[
    Model {
        id: "u2netp",
        url: None,
        asset: None,
        family: Family::U2Net,
        bytes: 4_574_861,
        sha256: Some("309c8469258dda742793dce0ebea8e6dd393174f89934733ecc8b14c76f4ddd8"),
    },
    Model {
        id: "u2net",
        url: None,
        asset: None,
        family: Family::U2Net,
        bytes: 175_997_641,
        sha256: Some("8d10d2f3bb75ae3b6d527c77944fc5e7dcd94b29809d47a739a7a728a912b491"),
    },
    Model {
        id: "u2net_human_seg",
        url: None,
        asset: None,
        family: Family::U2Net,
        bytes: 175_997_641,
        sha256: Some("01eb6a29a5c4d8edb30b56adad9bb3a2a0535338e480724a213e0acfd2d1c73c"),
    },
    Model {
        id: "silueta",
        url: None,
        asset: None,
        family: Family::U2Net,
        bytes: 44_173_029,
        sha256: Some("75da6c8d2f8096ec743d071951be73b4a8bc7b3e51d9a6625d63644f90ffeedb"),
    },
    Model {
        id: "isnet-anime",
        url: None,
        asset: None,
        family: Family::IsNetAnime,
        bytes: 176_069_933,
        sha256: Some("f15622d853e8260172812b657053460e20806f04b9e05147d49af7bed31a6e99"),
    },
    Model {
        id: "isnet-general-use",
        url: None,
        asset: None,
        family: Family::IsNetGeneral,
        bytes: 178_648_008,
        sha256: Some("60920e99c45464f2ba57bee2ad08c919a52bbf852739e96947fbb4358c0d964a"),
    },
    Model {
        id: "birefnet-portrait",
        url: None,
        asset: Some("BiRefNet-portrait-epoch_150"),
        family: Family::BiRefNet,
        bytes: 972_666_916,
        sha256: Some("1ba1c8ff5a7bbfadc8d8d13fb11d7be793f91f23d9d466549e37a854f6668f99"),
    },
    Model {
        id: "birefnet-general-lite",
        url: None,
        asset: Some("BiRefNet-general-bb_swin_v1_tiny-epoch_232"),
        family: Family::BiRefNet,
        bytes: 224_005_088,
        sha256: Some("5600024376f572a557870a5eb0afb1e5961636bef4e1e22132025467d0f03333"),
    },
    Model {
        id: "vitmatte-base-composition-1k",
        // ONNX export (fp32) of hustvl/vitmatte-base-composition-1k.
        url: Some(concat!(
            "https://huggingface.co/Xenova/vitmatte-base-composition-1k/resolve/main/",
            "onnx/model.onnx"
        )),
        asset: None,
        family: Family::VitMatte,
        bytes: 387_371_620,
        sha256: None,
    },
    Model {
        id: "vitmatte-small-composition-1k",
        // ONNX export (fp32) of hustvl/vitmatte-small-composition-1k.
        url: Some(concat!(
            "https://huggingface.co/Xenova/vitmatte-small-composition-1k/resolve/main/",
            "onnx/model.onnx"
        )),
        asset: None,
        family: Family::VitMatte,
        bytes: 103_885_865,
        sha256: None,
    },
];

/// JSON-lines report for the host model manager: one line per known model.
pub fn status_report(settings: &Settings) -> Vec<String> {
    MODELS
        .iter()
        .map(|model| {
            // "bytes" is the model's download size so the manager can show it before the
            // first install. Installed state is a checksum check (real files only).
            serde_json::json!({
                "model": model.id,
                "installed": model.installed(settings),
                "bytes": model.bytes,
            })
            .to_string()
        })
        .collect()
}

pub fn selected(settings: &Settings) -> Result<Model> {
    let id = settings
        .get("model")
        .and_then(|value| value.as_str())
        .unwrap_or("u2netp");
    MODELS
        .iter()
        .copied()
        .find(|model| model.id == id)
        .ok_or_else(|| format!("Unsupported Remove Background model: {id}").into())
}

pub fn all() -> &'static [Model] {
    MODELS
}

/// Cache directory: the host-provided profile cache when present, otherwise the legacy
/// `photon-painter/remove-background` folder (shared by prod and dev installs).
pub fn cache_dir(settings: &Settings) -> Result<PathBuf> {
    let base = env::var_os("XDG_CACHE_HOME")
        .map(PathBuf::from)
        .or_else(|| env::var_os("LOCALAPPDATA").map(PathBuf::from))
        .or_else(|| env::var_os("HOME").map(|home| PathBuf::from(home).join(".cache")));
    let legacy = base
        .as_ref()
        .map(|base| base.join("photon-painter/remove-background"));
    let Some(path) = settings
        .get(MODEL_CACHE_DIR_SETTING)
        .and_then(|value| value.as_str())
        .filter(|path| !path.is_empty())
        .map(PathBuf::from)
    else {
        if let Some(path) = env::var_os("PHOTON_REMBG_CACHE_DIR") {
            return Ok(path.into());
        }
        return legacy.ok_or_else(|| "Cannot locate model cache".into());
    };
    let current = path.join("remove-background");
    // Earlier builds cached beside the user cache; keep those downloads instead of
    // reporting every model as "not installed". Best effort: a failed migration only
    // means the model is fetched again.
    if let Some(legacy) = legacy.filter(|legacy| *legacy != current && legacy.is_dir())
        && fs::create_dir_all(&current).is_ok()
        && fs::File::create_new(current.join(".legacy-imported")).is_ok()
    {
        for entry in fs::read_dir(&legacy).into_iter().flatten().flatten() {
            let name = entry.file_name();
            if name.to_string_lossy().ends_with(".lock") {
                continue;
            }
            let target = current.join(&name);
            if !target.exists() {
                let _ = fs::hard_link(entry.path(), &target)
                    .or_else(|_| fs::copy(entry.path(), &target).map(|_| ()));
            }
        }
    }
    Ok(current)
}

impl Model {
    /// Where this model is cached for the given settings (absolute path).
    pub fn path(self, settings: &Settings) -> Result<PathBuf> {
        Ok(self.file_stem(&cache_dir(settings)?))
    }

    fn file_stem(self, cache: &Path) -> PathBuf {
        cache.join(format!("{}.onnx", self.id))
    }

    /// Whether a complete, checksum-valid copy exists locally.
    pub fn installed(self, settings: &Settings) -> bool {
        let Ok(path) = self.path(settings) else {
            return false;
        };
        let Ok(mut file) = fs::File::open(&path) else {
            return false;
        };
        match file.metadata() {
            Ok(metadata) if metadata.len() == self.bytes => match self.sha256 {
                Some(expected) => hash_matches(&mut file, expected).unwrap_or(false),
                None => true,
            },
            _ => false,
        }
    }

    pub fn local_weights(
        self,
        settings: &Settings,
        progress: &mut impl FnMut(JobProgress) -> Result<()>,
    ) -> Result<PathBuf> {
        let cache = cache_dir(settings)?;
        fs::create_dir_all(&cache)?;
        let target = self.file_stem(&cache);
        // Never treat a leftover file of the wrong size as this model.
        if target.exists() && fs::metadata(&target)?.len() != self.bytes {
            let _ = fs::remove_file(&target);
        }
        // Prod and dev share the cache. Competing workers serialize this model's download.
        let lock = fs::File::options()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(cache.join(format!("{}.lock", self.id)))?;
        lock.lock()?;
        if let Ok(mut file) = fs::File::open(&target)
            && file.metadata()?.len() == self.bytes
            && match self.sha256 {
                Some(expected) => hash_matches(&mut file, expected)?,
                None => true,
            }
        {
            return Ok(target);
        }
        progress(JobProgress::Downloading {
            received: 0,
            total: Some(self.bytes),
        })?;
        let partial = cache.join(format!("{}.partial", self.id));
        let result = self.download(&partial, progress);
        if let Err(error) = result {
            let _ = fs::remove_file(&partial);
            return Err(error);
        }
        fs::rename(partial, &target)?;
        Ok(target)
    }

    /// Remove this model (and any partial/lock leftovers) from the cache.
    /// Returns `Ok(false)` when no model file was cached.
    pub fn delete(self, settings: &Settings) -> Result<bool> {
        let path = self.path(settings)?;
        let removed = match fs::remove_file(&path) {
            Ok(()) => true,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => false,
            Err(error) => return Err(error.into()),
        };
        for leftover in [path.with_extension("partial"), path.with_extension("lock")] {
            match fs::remove_file(&leftover) {
                Ok(()) => {}
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                Err(error) => return Err(error.into()),
            }
        }
        Ok(removed)
    }

    pub fn url(self) -> String {
        match self.url {
            Some(url) => url.to_owned(),
            None => format!("{RELEASE}/{}.onnx", self.asset.unwrap_or(self.id)),
        }
    }

    fn download(
        self,
        path: &Path,
        progress: &mut impl FnMut(JobProgress) -> Result<()>,
    ) -> Result<()> {
        let agent: ureq::Agent = ureq::Agent::config_builder()
            .timeout_global(Some(Duration::from_secs(540)))
            .timeout_connect(Some(Duration::from_secs(15)))
            .build()
            .into();
        let mut response = agent.get(&self.url()).call()?;
        let mut input = response.body_mut().as_reader();
        let mut file = fs::File::create(path)?;
        let mut hash = Sha256::new();
        let mut received = 0u64;
        let mut last_message = Instant::now();
        let mut buffer = vec![0u8; 128 * 1024];
        loop {
            let count = input.read(&mut buffer)?;
            if count == 0 {
                break;
            }
            received += count as u64;
            if received > self.bytes {
                return Err("Model download exceeded its expected size".into());
            }
            file.write_all(&buffer[..count])?;
            hash.update(&buffer[..count]);
            if last_message.elapsed() >= Duration::from_millis(120) || received == self.bytes {
                progress(JobProgress::Downloading {
                    received,
                    total: Some(self.bytes),
                })?;
                last_message = Instant::now();
            }
        }
        if received != self.bytes {
            return Err(format!(
                "Model download has an unexpected size: {} ({received} bytes)",
                self.id
            )
            .into());
        }
        if let Some(expected) = self.sha256
            && format!("{:x}", hash.finalize()) != expected
        {
            return Err(format!("Model download failed checksum verification: {}", self.id).into());
        }
        file.sync_all()?;
        Ok(())
    }
}

fn hash_matches(file: &mut fs::File, expected: &str) -> Result<bool> {
    let mut digest = Sha256::new();
    io_copy_to_hash(file, &mut digest)?;
    Ok(format!("{:x}", digest.finalize()) == expected)
}

fn io_copy_to_hash(file: &mut fs::File, hash: &mut Sha256) -> Result<()> {
    let mut buffer = [0u8; 64 * 1024];
    loop {
        let count = file.read(&mut buffer)?;
        if count == 0 {
            return Ok(());
        }
        hash.update(&buffer[..count]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use painter_plugin_api::{Manifest, SettingKind};

    #[test]
    fn all_supported_models_are_selectable_in_settings_and_action_dialog() {
        let manifest: Manifest = serde_json::from_str(include_str!("../plugin.json")).unwrap();
        let model = manifest
            .settings
            .iter()
            .find(|setting| setting.id == "model")
            .unwrap();
        let SettingKind::Choice { values, default } = &model.kind else {
            panic!("model must be a dropdown");
        };
        assert_eq!(values.len(), MODELS.len());
        assert!(model.kind.accepts(&default.clone().into()));
        for supported in MODELS {
            assert_eq!(
                values
                    .iter()
                    .filter(|value| value.value == supported.id)
                    .count(),
                1
            );
        }
        assert!(manifest.actions.iter().all(|action| {
            action
                .dialog
                .as_ref()
                .is_some_and(|dialog| dialog.fields.iter().any(|field| field == "model"))
        }));
        let settings = manifest.settings_dialog.as_ref().unwrap();
        let download = settings.download.as_ref().unwrap();
        assert_eq!(download.field, "model");
        assert!(manifest.actions.iter().all(|action| {
            action
                .dialog
                .as_ref()
                .is_some_and(|dialog| dialog.fields.iter().any(|field| field == "alpha_matting"))
        }));
    }

    #[test]
    fn delete_removes_cached_file_and_reports_nothing_left() {
        // Unique per test thread: `cargo test` truncates thread ids in some environments.
        let sandbox = std::env::temp_dir().join(format!(
            "photon-rembg-delete-{}-{:p}",
            std::process::id(),
            &NEXT_MARKER
        ));
        let _ = fs::remove_dir_all(&sandbox);
        let settings: Settings = serde_json::from_value(serde_json::json!({
            MODEL_CACHE_DIR_SETTING: sandbox.join("host-cache")
        }))
        .unwrap();
        let model = *MODELS.first().unwrap();
        let path = model.path(&settings).unwrap();
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        // Sparse file of the expected size: no need to write the real megabytes.
        fs::File::create(&path)
            .unwrap()
            .set_len(model.bytes)
            .unwrap();
        assert!(path.exists());
        assert!(model.delete(&settings).unwrap());
        assert!(!path.exists());
        // Deleting an absent model is a no-op, not an error.
        assert!(!model.delete(&settings).unwrap());
        let _ = fs::remove_dir_all(&sandbox);
    }

    static NEXT_MARKER: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

    #[test]
    fn status_report_lists_every_model_and_cache_dir_override_is_used() {
        let sandbox =
            std::env::temp_dir().join(format!("photon-rembg-test-{}", std::process::id()));
        let _ = fs::create_dir_all(&sandbox);
        let settings: Settings = serde_json::from_value(serde_json::json!({
            MODEL_CACHE_DIR_SETTING: sandbox.join("host-cache")
        }))
        .unwrap();
        assert_eq!(
            cache_dir(&settings).unwrap(),
            sandbox.join("host-cache/remove-background")
        );
        let _ = fs::remove_dir_all(&sandbox);
        let status = status_report(&settings);
        assert_eq!(status.len(), MODELS.len());
        assert!(status.iter().all(|line| !line.contains('\n')));
    }
}
