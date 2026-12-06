//! Package registry and asynchronous supervision for trusted external plugin executables.
mod session;
pub use session::{
    DirtyFramePatch, InteractiveSession, SessionFrameUpdate, apply_settings_patch,
    coalesce_canvas_events,
};

/// User-saved preset for a Level 3 plugin action (`supports_presets: true`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PluginPreset {
    pub name: String,
    pub action_id: String,
    #[serde(default)]
    pub settings: Settings,
}

use painter_plugin_api::{
    API_VERSION, JobProgress, MANIFEST_FILE, MAX_MESSAGE, MODEL_CACHE_DIR_SETTING,
    MODEL_STATUS_ACTION, MODEL_STATUS_PATH_SETTING, Manifest, Request, Response, Settings,
    pixel_count,
};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    fs,
    io::{Read, Write},
    path::{Component, Path, PathBuf},
    process::Stdio,
    sync::{Arc, Mutex},
    time::Duration,
};
use tokio::{
    io::{AsyncBufReadExt, AsyncWriteExt, BufReader},
    process::{Child, ChildStdin, ChildStdout, Command},
    sync::Mutex as AsyncMutex,
};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;
type ProgressCallback<'a> = &'a (dyn Fn(JobProgress) + Sync);
type WorkerSlot = Arc<AsyncMutex<Option<Worker>>>;

#[derive(Clone)]
pub struct Package {
    pub root: PathBuf,
    pub manifest: Manifest,
}

pub struct StagedPackage {
    temporary: tempfile::TempDir,
    package: Package,
}

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
struct Preferences {
    enabled: bool,
    values: Settings,
}

pub struct Registry {
    root: PathBuf,
    packages: BTreeMap<String, Package>,
    preferences: BTreeMap<String, Preferences>,
    pub errors: Vec<String>,
}

impl Registry {
    pub fn open(root: PathBuf) -> Self {
        let (preferences, warning) = match fs::read(root.join("preferences.json")) {
            Ok(bytes) => match serde_json::from_slice(&bytes) {
                Ok(values) => (values, None),
                Err(error) => (BTreeMap::new(), Some(error.to_string())),
            },
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => (BTreeMap::new(), None),
            Err(error) => (BTreeMap::new(), Some(error.to_string())),
        };
        let mut registry = Self {
            root,
            packages: BTreeMap::new(),
            preferences,
            errors: warning.into_iter().collect(),
        };
        let packages_path = registry.root.join("packages");
        match fs::read_dir(packages_path) {
            Ok(entries) => {
                for entry in entries {
                    let result: Result<Option<Package>> =
                        entry.map_err(Into::into).and_then(|entry| {
                            let kind = entry.file_type()?;
                            if !(kind.is_dir() || kind.is_symlink())
                                || entry.file_name().to_string_lossy().starts_with('.')
                            {
                                return Ok(None);
                            }
                            let package = read_package(entry.path())?;
                            if entry.file_name().to_str() != Some(&package.manifest.id) {
                                return Err(format!(
                                    "Package folder does not match plugin ID: {}",
                                    entry.path().display()
                                )
                                .into());
                            }
                            Ok(Some(package))
                        });
                    match result {
                        Ok(Some(package)) => {
                            registry
                                .packages
                                .insert(package.manifest.id.clone(), package);
                        }
                        Ok(None) => {}
                        Err(error) => registry.errors.push(error.to_string()),
                    }
                }
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => registry.errors.push(error.to_string()),
        }
        registry
    }

    pub fn packages(&self) -> impl Iterator<Item = &Package> {
        self.packages.values()
    }

    pub fn get(&self, id: &str) -> Option<&Package> {
        self.packages.get(id)
    }

    pub fn is_enabled(&self, id: &str) -> bool {
        self.get(id).is_some() && self.preferences.get(id).is_some_and(|state| state.enabled)
    }

    /// Absolute directory shared by all plugin workers of this profile for large assets.
    pub fn cache_dir(&self) -> PathBuf {
        self.root.join("cache")
    }

    /// Return all enabled plugins & actions registered to open RAW files (`InputKind::RawFile`).
    /// Each tuple is `(plugin_id, action_id, lowercase_extensions)`.
    pub fn raw_file_handlers(&self) -> Vec<(String, String, Vec<String>)> {
        let mut out = Vec::new();
        for package in self.packages.values() {
            if !self.is_enabled(&package.manifest.id) {
                continue;
            }
            for action in &package.manifest.actions {
                if let painter_plugin_api::InputKind::RawFile { extensions } = &action.input {
                    let exts: Vec<String> = extensions
                        .iter()
                        .map(|e| e.trim().trim_start_matches('.').to_ascii_lowercase())
                        .filter(|e| !e.is_empty())
                        .collect();
                    if !exts.is_empty() {
                        out.push((package.manifest.id.clone(), action.id.clone(), exts));
                    }
                }
            }
        }
        out
    }

    fn presets_file_path(&self, plugin_id: &str) -> PathBuf {
        self.root.join("presets").join(format!("{plugin_id}.json"))
    }

    /// Load host-managed user presets for `plugin_id` (`supports_presets: true`).
    pub fn presets(&self, plugin_id: &str) -> Vec<PluginPreset> {
        match fs::read(self.presets_file_path(plugin_id)) {
            Ok(bytes) => serde_json::from_slice(&bytes).unwrap_or_default(),
            Err(_) => Vec::new(),
        }
    }

    /// Atomically save or overwrite a named preset for `plugin_id`.
    pub fn save_preset(&self, plugin_id: &str, preset: PluginPreset) -> Result<()> {
        let dir = self.root.join("presets");
        fs::create_dir_all(&dir)?;
        let mut list = self.presets(plugin_id);
        if let Some(existing) = list
            .iter_mut()
            .find(|p| p.action_id == preset.action_id && p.name == preset.name)
        {
            *existing = preset;
        } else {
            list.push(preset);
        }
        let mut tmp = tempfile::NamedTempFile::new_in(&dir)?;
        serde_json::to_writer_pretty(&mut tmp, &list)?;
        tmp.flush()?;
        tmp.persist(self.presets_file_path(plugin_id))?;
        Ok(())
    }

    /// Atomically delete a named preset for `plugin_id`.
    pub fn delete_preset(&self, plugin_id: &str, action_id: &str, name: &str) -> Result<bool> {
        let dir = self.root.join("presets");
        let mut list = self.presets(plugin_id);
        let before = list.len();
        list.retain(|p| !(p.action_id == action_id && p.name == name));
        if list.len() == before {
            return Ok(false);
        }
        fs::create_dir_all(&dir)?;
        let mut tmp = tempfile::NamedTempFile::new_in(&dir)?;
        serde_json::to_writer_pretty(&mut tmp, &list)?;
        tmp.flush()?;
        tmp.persist(self.presets_file_path(plugin_id))?;
        Ok(true)
    }

    pub fn settings(&self, id: &str) -> Option<Settings> {
        let manifest = &self.get(id)?.manifest;
        Some(match self.preferences.get(id) {
            Some(state) => manifest.normalize(&state.values),
            None => manifest.normalize(&Settings::new()),
        })
    }

    pub fn set_enabled(&mut self, id: &str, enabled: bool) -> Result<()> {
        self.get(id).ok_or("Plugin is not installed")?;
        let mut next = self.preferences.clone();
        next.entry(id.to_owned()).or_default().enabled = enabled;
        self.persist(next)
    }

    pub fn set_settings(&mut self, id: &str, settings: &Settings) -> Result<()> {
        let manifest = &self.get(id).ok_or("Plugin is not installed")?.manifest;
        let mut next = self.preferences.clone();
        next.entry(id.to_owned()).or_default().values = manifest.normalize(settings);
        self.persist(next)
    }

    fn persist(&mut self, next: BTreeMap<String, Preferences>) -> Result<()> {
        fs::create_dir_all(&self.root)?;
        let mut temporary = tempfile::NamedTempFile::new_in(&self.root)?;
        serde_json::to_writer_pretty(&mut temporary, &next)?;
        temporary.flush()?;
        temporary.persist(self.root.join("preferences.json"))?;
        self.preferences = next;
        Ok(())
    }

    pub fn packages_path(&self) -> PathBuf {
        self.root.join("packages")
    }

    /// Path of a file a worker reports to, inside its package root.
    pub fn package_file(package: &Package, relative: &str) -> Result<PathBuf> {
        if !relative_path(Path::new(relative)) {
            return Err("Plugin file path must be relative".into());
        }
        Ok(package.root.join(relative))
    }

    pub fn stage_package(root: &Path, archive: &Path) -> Result<StagedPackage> {
        fs::create_dir_all(root)?;
        let temporary = tempfile::Builder::new()
            .prefix(".install-")
            .tempdir_in(root)?;
        let mut zip = zip::ZipArchive::new(fs::File::open(archive)?)?;
        if zip.len() > 1024 {
            return Err("Package contains too many entries".into());
        }
        let mut total = 0u64;
        for index in 0..zip.len() {
            let mut entry = zip.by_index(index)?;
            let relative = entry
                .enclosed_name()
                .filter(|path| relative_path(path))
                .ok_or("Invalid package path")?;
            if entry.is_symlink() {
                return Err("Package contains a symlink".into());
            }
            total = total
                .checked_add(entry.size())
                .filter(|total| *total <= 512 * 1024 * 1024)
                .ok_or("Plugin package exceeds the size limit")?;
            let target = temporary.path().join(relative);
            if entry.is_dir() {
                fs::create_dir_all(target)?;
            } else {
                if let Some(parent) = target.parent() {
                    fs::create_dir_all(parent)?;
                }
                let mut file = fs::File::options()
                    .write(true)
                    .create_new(true)
                    .open(target)?;
                let declared = entry.size();
                if std::io::copy(&mut (&mut entry).take(declared + 1), &mut file)? != declared {
                    return Err("Invalid package entry length".into());
                }
            }
        }
        let package = read_package(temporary.path().to_owned())?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(
                package.root.join(&package.manifest.executable),
                fs::Permissions::from_mode(0o700),
            )?;
        }
        Ok(StagedPackage { temporary, package })
    }

    pub fn install(&mut self, staged: StagedPackage) -> Result<String> {
        let StagedPackage {
            temporary,
            mut package,
        } = staged;
        let id = package.manifest.id.clone();
        let root = self.packages_path().canonicalize()?;
        if temporary.path().canonicalize()?.parent() != Some(root.as_path()) {
            return Err("Plugin package was staged in another profile".into());
        }
        let destination = root.join(&id);
        if self.packages.contains_key(&id) || destination.exists() {
            return Err(format!("Plugin is already installed: {id}").into());
        }
        fs::rename(temporary.path(), &destination)?;
        package.root = destination;
        self.packages.insert(id.clone(), package);
        Ok(id)
    }

    /// Replace an installed package in place (used when a linked dev plugin is rebuilt).
    /// Returns `false` when the package id is not installed.
    pub fn reinstall(&mut self, staged: StagedPackage) -> Result<bool> {
        let id = staged.package.manifest.id.clone();
        if !self.packages.contains_key(&id) {
            return Ok(false);
        }
        self.remove(&id)?;
        self.install(staged)?;
        Ok(true)
    }

    pub fn remove(&mut self, id: &str) -> Result<()> {
        let path = self.get(id).ok_or("Plugin is not installed")?.root.clone();
        self.set_enabled(id, false)?;
        // Move first so an interrupted cleanup cannot expose a partially removed package.
        let stage = tempfile::Builder::new()
            .prefix(".removed-")
            .tempdir_in(path.parent().ok_or("Missing package root")?)?;
        fs::rename(&path, stage.path().join("package"))?;
        self.packages.remove(id);
        Ok(())
    }
}

fn relative_path(path: &Path) -> bool {
    !path.as_os_str().is_empty()
        && path
            .components()
            .all(|part| matches!(part, Component::Normal(_)))
}

fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 100
        && id.as_bytes()[0].is_ascii_alphanumeric()
        && id
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'.' | b'-' | b'_'))
}

fn read_package(root: PathBuf) -> Result<Package> {
    let file = fs::File::open(root.join(MANIFEST_FILE))?;
    if file.metadata()?.len() > MAX_MESSAGE as u64 {
        return Err("Manifest is too large".into());
    }
    let manifest: Manifest = serde_json::from_reader(file)?;
    if !valid_id(&manifest.id)
        || manifest.api_version != API_VERSION
        || manifest.actions.is_empty()
        || !relative_path(&manifest.executable)
        || !root.join(&manifest.executable).is_file()
    {
        return Err(format!("Invalid or incompatible plugin: {}", root.display()).into());
    }
    // Retain the registry path so removing a linked package unlinks the entry.
    let root = std::path::absolute(root)?;
    if !root
        .join(&manifest.executable)
        .canonicalize()?
        .starts_with(root.canonicalize()?)
    {
        return Err("Worker executable must be inside the package".into());
    }
    let mut fields = BTreeSet::new();
    for field in &manifest.settings {
        if !valid_id(&field.id)
            || !fields.insert(&field.id)
            || !field.kind.accepts(&field.kind.default_value())
        {
            return Err(format!("Invalid setting in {}", manifest.id).into());
        }
    }
    let mut actions = BTreeSet::new();
    for action in &manifest.actions {
        if !valid_id(&action.id)
            || !actions.insert(&action.id)
            || action
                .dialog
                .as_ref()
                .is_some_and(|dialog| dialog.fields.iter().any(|id| !fields.contains(id)))
        {
            return Err(format!("Invalid action in {}", manifest.id).into());
        }
    }
    Ok(Package { root, manifest })
}

#[derive(Default, Clone)]
pub struct Runtime {
    workers: Arc<Mutex<HashMap<String, WorkerSlot>>>,
}

pub struct RasterInput {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

#[derive(Debug, PartialEq, Eq)]
pub enum RasterOutput {
    AlphaMask(Vec<u8>),
    Rgba(Vec<u8>),
}

impl Runtime {
    pub fn stop(&self, id: &str) {
        self.workers
            .lock()
            .expect("plugin registry lock")
            .remove(id);
    }

    async fn run(
        &self,
        package: &Package,
        request: Request,
        progress: ProgressCallback<'_>,
    ) -> Result<Response> {
        let slot = self
            .workers
            .lock()
            .expect("plugin registry lock")
            .entry(package.manifest.id.clone())
            .or_default()
            .clone();
        let mut guard = slot.lock().await;
        // An interrupted future drops the worker and its partially consumed stdio exchange.
        let exchange = async {
            let mut worker = match guard.take() {
                Some(worker) => worker,
                None => Worker::start(package).await?,
            };
            let result = worker.exchange(request, progress).await?;
            *guard = Some(worker);
            Ok(result)
        };
        tokio::time::timeout(Duration::from_secs(600), exchange)
            .await
            .map_err(|_| "Plugin worker timed out")?
    }

    pub async fn prepare(
        &self,
        package: &Package,
        settings: Settings,
        progress: ProgressCallback<'_>,
    ) -> Result<()> {
        match self
            .run(package, Request::Prepare { settings }, progress)
            .await?
        {
            Response::Ready => Ok(()),
            _ => Err("Unexpected plugin warm-up response".into()),
        }
    }

    pub async fn invoke(
        &self,
        package: &Package,
        action: String,
        settings: Settings,
        raster: RasterInput,
        output: painter_plugin_api::OutputKind,
        progress: ProgressCallback<'_>,
    ) -> Result<RasterOutput> {
        self.invoke_with_mask(package, action, settings, raster, None, output, progress)
            .await
    }

    /// Invoke a plugin with an optional user-drawn mask (tightly packed Gray8, `count` bytes).
    /// The mask is written to `mask.gray` next to `source.rgba`; interpreting it is up to the plugin.
    #[allow(clippy::too_many_arguments)]
    pub async fn invoke_with_mask(
        &self,
        package: &Package,
        action: String,
        settings: Settings,
        raster: RasterInput,
        mask: Option<Vec<u8>>,
        output: painter_plugin_api::OutputKind,
        progress: ProgressCallback<'_>,
    ) -> Result<RasterOutput> {
        let count =
            pixel_count(raster.width, raster.height).ok_or("Unsupported image dimensions")?;
        if raster.rgba.len() != count * 4 {
            return Err("Invalid raster buffer".into());
        }
        if mask.as_ref().is_some_and(|mask| mask.len() != count) {
            return Err("Invalid mask buffer".into());
        }
        let job = tempfile::tempdir()?;
        let input = job.path().join("source.rgba");
        let output_path = job.path().join(match output {
            painter_plugin_api::OutputKind::AlphaMask => "result.gray",
            painter_plugin_api::OutputKind::Rgba => "result.rgba",
        });
        tokio::fs::write(&input, raster.rgba).await?;
        let mask_path = match mask {
            Some(mask) => {
                let path = job.path().join("mask.gray");
                tokio::fs::write(&path, mask).await?;
                Some(path)
            }
            None => None,
        };
        let request = Request::Invoke {
            action,
            settings,
            width: raster.width,
            height: raster.height,
            input,
            output: output_path.clone(),
            mask: mask_path,
        };
        if !matches!(
            self.run(package, request, progress).await?,
            Response::Complete
        ) {
            return Err("Unexpected plugin job response".into());
        }
        let expected = match output {
            painter_plugin_api::OutputKind::AlphaMask => count,
            painter_plugin_api::OutputKind::Rgba => count * 4,
        };
        let file = tokio::fs::File::open(output_path).await?;
        if file.metadata().await?.len() != expected as u64 {
            return Err(match output {
                painter_plugin_api::OutputKind::AlphaMask => {
                    "Plugin returned a mask with incorrect dimensions"
                }
                painter_plugin_api::OutputKind::Rgba => {
                    "Plugin returned RGBA pixels with incorrect dimensions"
                }
            }
            .into());
        }
        use tokio::io::AsyncReadExt;
        let mut pixels = Vec::with_capacity(expected);
        file.take(expected as u64 + 1)
            .read_to_end(&mut pixels)
            .await?;
        if pixels.len() != expected {
            return Err("Plugin returned an incomplete raster output".into());
        }
        Ok(match output {
            painter_plugin_api::OutputKind::AlphaMask => RasterOutput::AlphaMask(pixels),
            painter_plugin_api::OutputKind::Rgba => RasterOutput::Rgba(pixels),
        })
    }
}

impl Runtime {
    /// Ask the worker for cached-model state. The worker writes a JSON-lines report to
    /// `package/status`; `cache_dir` is passed as `__photon_model_cache_dir`.
    pub async fn model_status(
        &self,
        package: &Package,
        status: &str,
        cache_dir: &Path,
        settings: Settings,
    ) -> Result<Vec<CachedModel>> {
        let path = Registry::package_file(package, status)?;
        let _ = tokio::fs::remove_file(&path).await;
        let mut settings = settings;
        settings.insert(
            MODEL_CACHE_DIR_SETTING.into(),
            serde_json::Value::String(cache_dir.display().to_string()),
        );
        settings.insert(
            MODEL_STATUS_PATH_SETTING.into(),
            serde_json::Value::String(status.to_owned()),
        );
        // The worker reports through the status file instead of the raster output.
        let job = tempfile::tempdir()?;
        let input = job.path().join("source.rgba");
        let output = job.path().join("result.rgba");
        tokio::fs::write(&input, [0u8; 4]).await?;
        let request = Request::Invoke {
            action: MODEL_STATUS_ACTION.into(),
            settings,
            width: 1,
            height: 1,
            input,
            output,
            mask: None,
        };
        match self.run(package, request, &|_| {}).await? {
            Response::Complete => {}
            _ => return Err("Unexpected model status response".into()),
        }
        // A worker that ignores the report contract leaves no file: treat it as "no models".
        let bytes = match tokio::fs::read(&path).await {
            Ok(bytes) => bytes,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Vec::new(),
            Err(error) => return Err(error.into()),
        };
        let mut models = Vec::new();
        for line in String::from_utf8_lossy(&bytes).lines() {
            if line.trim().is_empty() {
                continue;
            }
            models.push(serde_json::from_str(line)?);
        }
        Ok(models)
    }
}

/// One line of a plugin's model status report.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct CachedModel {
    pub model: String,
    #[serde(default)]
    pub installed: bool,
    #[serde(default)]
    pub bytes: u64,
}

struct Worker {
    _child: Child,
    input: ChildStdin,
    output: BufReader<ChildStdout>,
}

impl Worker {
    async fn start(package: &Package) -> Result<Self> {
        let mut child = Command::new(package.root.join(&package.manifest.executable))
            .current_dir(&package.root)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit())
            .kill_on_drop(true)
            .spawn()?;
        let input = child.stdin.take().ok_or("Missing worker stdin")?;
        let output = BufReader::new(child.stdout.take().ok_or("Missing worker stdout")?);
        let mut worker = Self {
            _child: child,
            input,
            output,
        };
        match worker.exchange(Request::Hello, &|_| {}).await? {
            Response::Hello {
                api_version: API_VERSION,
            } => Ok(worker),
            _ => Err("Incompatible plugin worker protocol".into()),
        }
    }

    async fn exchange(
        &mut self,
        request: Request,
        progress: ProgressCallback<'_>,
    ) -> Result<Response> {
        let mut message = serde_json::to_vec(&request)?;
        message.push(b'\n');
        if message.len() > MAX_MESSAGE {
            return Err("Plugin request too large".into());
        }
        self.input.write_all(&message).await?;
        loop {
            match self.read_response().await? {
                Response::Progress { progress: event } => progress(event),
                Response::Error { message } => return Err(message.into()),
                response => return Ok(response),
            }
        }
    }

    async fn read_response(&mut self) -> Result<Response> {
        let mut response = Vec::new();
        loop {
            let chunk = self.output.fill_buf().await?;
            if chunk.is_empty() {
                return Err("Plugin exited without a response".into());
            }
            let end = chunk.iter().position(|byte| *byte == b'\n');
            let length = end.map_or(chunk.len(), |index| index + 1);
            if response.len() + length > MAX_MESSAGE {
                return Err("Plugin response too large".into());
            }
            response.extend_from_slice(&chunk[..length]);
            self.output.consume(length);
            if end.is_some() {
                break;
            }
        }
        Ok(serde_json::from_slice(&response)?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(unix)]
    #[tokio::test]
    async fn installed_worker_reuses_session_and_persists_normalized_settings() {
        let directory = tempfile::tempdir().unwrap();
        let archive = directory.path().join("worker.photon-plugin");
        let mut zip = zip::ZipWriter::new(fs::File::create(&archive).unwrap());
        let options = zip::write::SimpleFileOptions::default();
        zip.start_file(MANIFEST_FILE, options).unwrap();
        zip.write_all(br#"{
            "id":"test.mask","version":"1","api_version":1,"name":{"en":"Fixture"},
            "executable":"worker","warm_up":true,
            "settings":[{"id":"level","label":{"en":"Level"},"type":"integer","min":0,"max":100,"default":40}],
            "actions":[{"id":"mask","label":{"en":"Mask"},"input":"active_raster_layer","output":"alpha_mask"}]
        }"#).unwrap();
        zip.start_file("worker", options).unwrap();
        zip.write_all(
            br#"#!/bin/sh
ready=no
while IFS= read -r line; do
 case "$line" in
  *'"method":"hello"'*) printf '%s\n' '{"status":"hello","api_version":1}' ;;
  *'"method":"prepare"'*) ready=yes; printf '%s\n' '{"status":"progress","progress":{"phase":"loading"}}' '{"status":"ready"}' ;;
  *'"method":"invoke"'*)
      output=${line#*\"output\":\"}; output=${output%%\"*}
      if [ "$ready" = yes ]; then
          printf '\377\000' > "$output"
          printf '%s\n' '{"status":"complete"}'
      else
          printf '%s\n' '{"status":"error","message":"worker was not warmed"}'
      fi ;;
 esac
done
"#,
        )
        .unwrap();
        zip.finish().unwrap();

        let config = directory.path().join("profile");
        let mut registry = Registry::open(config.clone());
        let loaded = Registry::stage_package(&registry.packages_path(), &archive).unwrap();
        let id = registry.install(loaded).unwrap();
        assert!(!registry.is_enabled(&id));
        registry.set_enabled(&id, true).unwrap();
        registry
            .set_settings(&id, &Settings::from([("level".into(), 200.into())]))
            .unwrap();
        let mut registry = Registry::open(config);
        assert!(registry.is_enabled(&id));
        let settings = registry.settings(&id).unwrap();
        assert_eq!(settings["level"], 40);
        let package = registry.get(&id).unwrap().clone();
        let runtime = Runtime::default();
        let event = Mutex::new(None);
        runtime
            .prepare(&package, settings.clone(), &|progress| {
                *event.lock().unwrap() = Some(progress)
            })
            .await
            .unwrap();
        assert_eq!(*event.lock().unwrap(), Some(JobProgress::Loading));
        for _ in 0..2 {
            let mask = runtime
                .invoke(
                    &package,
                    "mask".into(),
                    settings.clone(),
                    RasterInput {
                        width: 2,
                        height: 1,
                        rgba: vec![255; 8],
                    },
                    painter_plugin_api::OutputKind::AlphaMask,
                    &|_| {},
                )
                .await
                .unwrap();
            assert_eq!(mask, RasterOutput::AlphaMask(vec![255, 0]));
        }
        runtime.stop(&id);
        registry.remove(&id).unwrap();
        assert!(registry.get(&id).is_none());
        assert!(!package.root.exists());
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn mask_is_written_next_to_the_source_and_optional() {
        let directory = tempfile::tempdir().unwrap();
        let archive = directory.path().join("worker.photon-plugin");
        let mut zip = zip::ZipWriter::new(fs::File::create(&archive).unwrap());
        let options = zip::write::SimpleFileOptions::default();
        zip.start_file(MANIFEST_FILE, options).unwrap();
        zip.write_all(br#"{
            "id":"test.maskpass","version":"1","api_version":1,"name":{"en":"Fixture"},
            "executable":"worker",
            "actions":[{"id":"mask","label":{"en":"Mask"},"input":"active_raster_layer","output":"alpha_mask"}]
        }"#).unwrap();
        zip.start_file("worker", options).unwrap();
        zip.write_all(
            br#"#!/bin/sh
while IFS= read -r line; do
 case "$line" in
  *'"method":"hello"'*) printf '%s
' '{"status":"hello","api_version":1}' ;;
  *'"method":"invoke"'*)
      output=${line#*\"output\":\"}; output=${output%%\"*}
      if [ "${line#*\"mask\":\"}" != "$line" ]; then
          mask=${line#*\"mask\":\"}; mask=${mask%%\"*}
          # Echo the first mask byte so the host can verify it was transported.
          head -c 1 "$mask" > "$output"
          printf '\000' >> "$output"
      else
          printf '\377\377' > "$output"
      fi
      printf '%s
' '{"status":"complete"}' ;;
 esac
done
"#,
        )
        .unwrap();
        zip.finish().unwrap();
        let mut registry = Registry::open(directory.path().join("profile"));
        let staged = Registry::stage_package(&registry.packages_path(), &archive).unwrap();
        let id = registry.install(staged).unwrap();
        let package = registry.get(&id).unwrap().clone();
        let runtime = Runtime::default();
        let raster = || RasterInput {
            width: 2,
            height: 1,
            rgba: vec![255; 8],
        };
        let masked = runtime
            .invoke_with_mask(
                &package,
                "mask".into(),
                Settings::new(),
                raster(),
                Some(vec![7, 0]),
                painter_plugin_api::OutputKind::AlphaMask,
                &|_| {},
            )
            .await
            .unwrap();
        assert_eq!(masked, RasterOutput::AlphaMask(vec![7, 0]));
        let plain = runtime
            .invoke_with_mask(
                &package,
                "mask".into(),
                Settings::new(),
                raster(),
                None,
                painter_plugin_api::OutputKind::AlphaMask,
                &|_| {},
            )
            .await
            .unwrap();
        assert_eq!(plain, RasterOutput::AlphaMask(vec![255, 255]));
        let wrong = runtime
            .invoke_with_mask(
                &package,
                "mask".into(),
                Settings::new(),
                raster(),
                Some(vec![1]),
                painter_plugin_api::OutputKind::AlphaMask,
                &|_| {},
            )
            .await;
        assert!(wrong.is_err());
        runtime.stop(&id);
    }

    #[cfg(unix)]
    #[test]
    fn removing_a_linked_plugin_leaves_the_source_package() {
        let directory = tempfile::tempdir().unwrap();
        let source = directory.path().join("source");
        fs::create_dir(&source).unwrap();
        fs::write(source.join("worker"), "").unwrap();
        fs::write(source.join(MANIFEST_FILE), br#"{
            "id":"test.link","version":"1","api_version":1,"name":{"en":"Linked"},
            "executable":"worker",
            "actions":[{"id":"mask","label":{"en":"Mask"},"input":"active_raster_layer","output":"alpha_mask"}]
        }"#).unwrap();
        let profile = directory.path().join("profile");
        let packages = profile.join("packages");
        fs::create_dir_all(&packages).unwrap();
        let link = packages.join("test.link");
        std::os::unix::fs::symlink(&source, &link).unwrap();
        let mut registry = Registry::open(profile);
        assert_eq!(registry.get("test.link").unwrap().root, link);
        registry.remove("test.link").unwrap();
        assert!(!link.is_symlink());
        assert!(source.join(MANIFEST_FILE).is_file());
        assert!(source.join("worker").is_file());
    }

    #[tokio::test]
    #[ignore = "Set PHOTON_TEST_PLUGIN and PHOTON_TEST_RGBA to use a packaged worker and a 320×320 RGBA fixture"]
    async fn packaged_worker_runs_through_runtime() {
        let archive = PathBuf::from(std::env::var_os("PHOTON_TEST_PLUGIN").expect("package path"));
        let source =
            fs::read(std::env::var_os("PHOTON_TEST_RGBA").expect("RGBA fixture path")).unwrap();
        let directory = tempfile::tempdir().unwrap();
        let mut registry = Registry::open(directory.path().join("profile"));
        let staged = Registry::stage_package(&registry.packages_path(), &archive).unwrap();
        let id = registry.install(staged).unwrap();
        registry.set_enabled(&id, true).unwrap();
        let package = registry.get(&id).unwrap();
        let settings = registry.settings(&id).unwrap();
        let runtime = Runtime::default();
        runtime
            .prepare(package, settings.clone(), &|_| {})
            .await
            .unwrap();
        let mask = runtime
            .invoke(
                package,
                package.manifest.actions[0].id.clone(),
                settings,
                RasterInput {
                    width: 320,
                    height: 320,
                    rgba: source,
                },
                painter_plugin_api::OutputKind::AlphaMask,
                &|_| {},
            )
            .await
            .unwrap();
        let RasterOutput::AlphaMask(mask) = mask else {
            panic!("expected mask");
        };
        assert_eq!(mask.len(), 320 * 320);
        assert!(mask.iter().any(|&alpha| alpha > 240) && mask.iter().any(|&alpha| alpha < 10));
    }

    #[test]
    fn plugin_presets_persist_atomically_and_delete() {
        let dir = tempfile::tempdir().unwrap();
        let registry = Registry::open(dir.path().join("profile"));
        let mut settings = Settings::new();
        settings.insert("exposure".into(), 1.25.into());
        registry
            .save_preset(
                "com.example.raw",
                PluginPreset {
                    name: "Golden Hour".into(),
                    action_id: "develop".into(),
                    settings: settings.clone(),
                },
            )
            .unwrap();
        let loaded = registry.presets("com.example.raw");
        assert_eq!(loaded.len(), 1);
        assert_eq!(loaded[0].name, "Golden Hour");
        assert_eq!(loaded[0].settings, settings);

        assert!(
            registry
                .delete_preset("com.example.raw", "develop", "Golden Hour")
                .unwrap()
        );
        assert!(registry.presets("com.example.raw").is_empty());
    }
}
