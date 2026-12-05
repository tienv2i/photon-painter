use crate::Result;
use painter_plugin_api::{JobProgress, Settings};
use sha2::{Digest, Sha256};
use std::{
    env, fs,
    io::{Read, Write},
    path::PathBuf,
    time::{Duration, Instant},
};

const RELEASE: &str = "https://github.com/danielgatis/rembg/releases/download/v0.0.0";

#[derive(Clone, Copy)]
pub struct Model {
    pub id: &'static str,
    asset: Option<&'static str>,
    pub family: Family,
    bytes: u64,
    sha256: &'static str,
}

#[derive(Clone, Copy)]
pub enum Family {
    U2Net,
    IsNetAnime,
    IsNetGeneral,
    BiRefNet,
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
        asset: None,
        family: Family::U2Net,
        bytes: 4_574_861,
        sha256: "309c8469258dda742793dce0ebea8e6dd393174f89934733ecc8b14c76f4ddd8",
    },
    Model {
        id: "u2net",
        asset: None,
        family: Family::U2Net,
        bytes: 175_997_641,
        sha256: "8d10d2f3bb75ae3b6d527c77944fc5e7dcd94b29809d47a739a7a728a912b491",
    },
    Model {
        id: "u2net_human_seg",
        asset: None,
        family: Family::U2Net,
        bytes: 175_997_641,
        sha256: "01eb6a29a5c4d8edb30b56adad9bb3a2a0535338e480724a213e0acfd2d1c73c",
    },
    Model {
        id: "silueta",
        asset: None,
        family: Family::U2Net,
        bytes: 44_173_029,
        sha256: "75da6c8d2f8096ec743d071951be73b4a8bc7b3e51d9a6625d63644f90ffeedb",
    },
    Model {
        id: "isnet-anime",
        asset: None,
        family: Family::IsNetAnime,
        bytes: 176_069_933,
        sha256: "f15622d853e8260172812b657053460e20806f04b9e05147d49af7bed31a6e99",
    },
    Model {
        id: "isnet-general-use",
        asset: None,
        family: Family::IsNetGeneral,
        bytes: 178_648_008,
        sha256: "60920e99c45464f2ba57bee2ad08c919a52bbf852739e96947fbb4358c0d964a",
    },
    Model {
        id: "birefnet-portrait",
        asset: Some("BiRefNet-portrait-epoch_150"),
        family: Family::BiRefNet,
        bytes: 972_666_916,
        sha256: "1ba1c8ff5a7bbfadc8d8d13fb11d7be793f91f23d9d466549e37a854f6668f99",
    },
    Model {
        id: "birefnet-general-lite",
        asset: Some("BiRefNet-general-bb_swin_v1_tiny-epoch_232"),
        family: Family::BiRefNet,
        bytes: 224_005_088,
        sha256: "5600024376f572a557870a5eb0afb1e5961636bef4e1e22132025467d0f03333",
    },
];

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

fn cache_dir() -> Result<PathBuf> {
    if let Some(path) = env::var_os("PHOTON_REMBG_CACHE_DIR") {
        return Ok(path.into());
    }
    let base = env::var_os("XDG_CACHE_HOME")
        .map(PathBuf::from)
        .or_else(|| env::var_os("LOCALAPPDATA").map(PathBuf::from))
        .or_else(|| env::var_os("HOME").map(|home| PathBuf::from(home).join(".cache")));
    Ok(base
        .ok_or("Cannot locate model cache")?
        .join("photon-painter/remove-background"))
}

impl Model {
    pub fn local_weights(
        self,
        progress: &mut impl FnMut(JobProgress) -> Result<()>,
    ) -> Result<PathBuf> {
        let cache = cache_dir()?;
        fs::create_dir_all(&cache)?;
        let target = cache.join(format!("{}.onnx", self.id));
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
            && hash_matches(&mut file, self.sha256)?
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

    fn download(
        self,
        path: &std::path::Path,
        progress: &mut impl FnMut(JobProgress) -> Result<()>,
    ) -> Result<()> {
        let agent: ureq::Agent = ureq::Agent::config_builder()
            .timeout_global(Some(Duration::from_secs(540)))
            .timeout_connect(Some(Duration::from_secs(15)))
            .build()
            .into();
        let url = format!("{RELEASE}/{}.onnx", self.asset.unwrap_or(self.id));
        let mut response = agent.get(&url).call()?;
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
        if received != self.bytes || format!("{:x}", hash.finalize()) != self.sha256 {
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
    }
}
