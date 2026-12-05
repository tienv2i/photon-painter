//! GUI shell wiring for external plugins. Document writes stay in the painter history.
use super::*;
use painter_core::engine::history::AddedLayerContent;
use painter_plugin_api::{Action, InputKind, JobProgress, OutputKind, pixel_count};
use painter_plugin_runtime::{RasterInput, Registry, Runtime, StagedPackage};
use painter_ui_components::plugin_ui::{
    ManagerOutcome, PluginDialogState, PluginDialogView, PluginLabels, PluginManagerState,
    PluginRow, show_plugin_dialog, show_plugin_manager,
};
use std::{
    future::Future,
    sync::{Arc, Mutex, mpsc},
};

struct Job<T> {
    task: tokio::task::JoinHandle<()>,
    receiver: mpsc::Receiver<Result<T, String>>,
    progress: Arc<Mutex<Option<JobProgress>>>,
}

impl<T: Send + 'static> Job<T> {
    fn start(
        rt: &tokio::runtime::Handle,
        ctx: &Context,
        work: impl Future<Output = Result<T, String>> + Send + 'static,
    ) -> Self {
        Self::tracked(rt, ctx, move |_| work)
    }

    fn tracked<F, Fut>(rt: &tokio::runtime::Handle, ctx: &Context, work: F) -> Self
    where
        F: FnOnce(Arc<dyn Fn(JobProgress) + Send + Sync>) -> Fut + Send + 'static,
        Fut: Future<Output = Result<T, String>> + Send + 'static,
    {
        let (sender, receiver) = mpsc::channel();
        let ctx = ctx.clone();
        let progress = Arc::new(Mutex::new(None));
        let report = {
            let progress = progress.clone();
            let ctx = ctx.clone();
            Arc::new(move |event| {
                *progress.lock().expect("plugin progress lock") = Some(event);
                ctx.request_repaint();
            })
        };
        ctx.request_repaint();
        let task = rt.spawn(async move {
            let _ = sender.send(work(report).await);
            ctx.request_repaint();
        });
        Self {
            task,
            receiver,
            progress,
        }
    }

    fn progress(&self) -> Option<JobProgress> {
        *self.progress.lock().expect("plugin progress lock")
    }

    fn poll(&self) -> Option<Result<T, String>> {
        match self.receiver.try_recv() {
            Ok(result) => Some(result),
            Err(mpsc::TryRecvError::Empty) => None,
            Err(mpsc::TryRecvError::Disconnected) => Some(Err("Plugin task stopped".into())),
        }
    }
}

impl<T> Drop for Job<T> {
    fn drop(&mut self) {
        self.task.abort();
    }
}

struct Source {
    doc_id: u64,
    layer_id: u64,
    width: u32,
    height: u32,
    rgba: Arc<[u8]>,
}

struct Invocation {
    action: Action,
    source: Source,
    job: Option<Job<Vec<u8>>>,
    apply_pending: bool,
    mask: Option<Vec<u8>>,
    preview_rgba: Option<Vec<u8>>,
}

struct Session {
    plugin: String,
    ui: PluginDialogState,
    invocation: Option<Invocation>,
    error: Option<String>,
}

pub(super) struct PluginBridge {
    registry: Registry,
    runtime: Runtime,
    manager: Option<PluginManagerState>,
    install_dialog: PendingDialog<Vec<PathBuf>>,
    installing: Option<Job<Vec<Result<StagedPackage, String>>>>,
    session: Option<Session>,
    prepare: HashMap<String, Job<()>>,
    ready: std::collections::HashSet<String>,
    error: Option<String>,
}

impl PluginBridge {
    pub(super) fn new(config: PathBuf) -> Self {
        let registry = Registry::open(config.join("plugins"));
        let error = registry.errors.first().cloned();
        Self {
            registry,
            runtime: Runtime::default(),
            manager: None,
            install_dialog: PendingDialog::new(),
            installing: None,
            session: None,
            prepare: HashMap::new(),
            ready: Default::default(),
            error,
        }
    }

    pub(super) fn open(&self) -> bool {
        self.manager.is_some() || self.session.is_some()
    }

    pub(super) fn workspace_locked(&self) -> bool {
        !self.prepare.is_empty()
            || self
                .session
                .as_ref()
                .and_then(|session| session.invocation.as_ref())
                .is_some_and(|invocation| invocation.job.is_some())
    }

    pub(super) fn preview(&self, doc: &DocumentTab) -> Option<(u64, &[u8])> {
        let session = self.session.as_ref()?;
        let invocation = session.invocation.as_ref()?;
        let source = &invocation.source;
        if !session.ui.show_preview
            || source.doc_id != doc.id
            || (source.width, source.height) != (doc.width, doc.height)
            || !doc.layers.iter().any(|layer| layer.id == source.layer_id)
        {
            return None;
        }
        Some((source.layer_id, invocation.preview_rgba.as_deref()?))
    }

    fn stop(&mut self, id: &str) {
        self.prepare.remove(id);
        self.ready.remove(id);
        self.runtime.stop(id);
    }
}

impl PainterGuiApp {
    fn plugin_source_layer(doc: &DocumentTab, layer_id: u64) -> Option<&LayerItem> {
        doc.layers.iter().find(|layer| {
            layer.id == layer_id
                && layer.kind == LayerNodeKind::Paint
                && !Self::is_layer_effectively_locked_in(&doc.layers, layer)
                && is_layer_effectively_visible(&doc.layers, layer)
        })
    }

    pub(super) fn render_plugin_menu(&mut self, ui: &mut Ui, state: &AppState) {
        let vi = map_locale(state.preferences.locale) == UiLocale::Vi;
        let labels = PluginLabels::for_locale(vi);
        let mut invoke = None;
        sharp_menu(ui, labels.menu, |ui| {
            if sharp_menu_item(ui, labels.manager, None) {
                self.plugins
                    .manager
                    .get_or_insert_with(PluginManagerState::default);
                ui.close();
            }
            let mut separator = false;
            let target = state.active_document().and_then(|doc| {
                let layer = Self::plugin_source_layer(doc, doc.active_layer_id)?;
                pixel_count(doc.width, doc.height)?;
                self.layer_pixels.contains_key(&layer.id).then_some(doc)
            });
            for package in self
                .plugins
                .registry
                .packages()
                .filter(|p| self.plugins.registry.is_enabled(&p.manifest.id))
            {
                if !separator {
                    sharp_menu_separator(ui);
                    separator = true;
                }
                for action in &package.manifest.actions {
                    let enabled = match action.input {
                        InputKind::ActiveRasterLayer => target.is_some(),
                    };
                    let clicked = ui
                        .add_enabled_ui(enabled, |ui| {
                            sharp_menu_item(ui, action.label.localized(vi), None)
                        })
                        .inner;
                    if clicked {
                        invoke = Some((package.manifest.id.clone(), action.clone()));
                        ui.close();
                    }
                }
            }
        });
        if let Some((plugin, action)) = invoke
            && let Some(doc) = state.active_document()
            && let Some((width, height, rgba)) = self.layer_pixels.get(&doc.active_layer_id)
            && (*width, *height) == (doc.width, doc.height)
        {
            let auto_apply = action.dialog.is_none();
            let values = self.plugins.registry.settings(&plugin).unwrap_or_default();
            let mut session = Session {
                plugin,
                ui: PluginDialogState::new(values),
                error: None,
                invocation: Some(Invocation {
                    action,
                    source: Source {
                        doc_id: doc.id,
                        layer_id: doc.active_layer_id,
                        width: *width,
                        height: *height,
                        rgba: Arc::from(rgba.as_slice()),
                    },
                    job: None,
                    apply_pending: false,
                    mask: None,
                    preview_rgba: None,
                }),
            };
            self.plugins.manager = None;
            if auto_apply {
                self.start_plugin_job(ui.ctx(), &mut session, true);
            }
            self.plugins.session = Some(session);
        }
    }

    fn start_plugin_job(&mut self, ctx: &Context, session: &mut Session, apply: bool) {
        let Some(invocation) = session.invocation.as_mut() else {
            return;
        };
        let Some(package) = self.plugins.registry.get(&session.plugin).cloned() else {
            return;
        };
        if invocation.job.is_some() {
            return;
        }
        let runtime = self.plugins.runtime.clone();
        let source = invocation.source.rgba.clone();
        let (width, height) = (invocation.source.width, invocation.source.height);
        let settings = package.manifest.normalize(&session.ui.values);
        let action = invocation.action.id.clone();
        invocation.apply_pending = apply;
        invocation.job = Some(Job::tracked(&self.rt, ctx, move |progress| async move {
            let input = RasterInput {
                width,
                height,
                rgba: source.to_vec(),
            };
            runtime
                .invoke(&package, action, settings, input, &*progress)
                .await
                .map_err(|err| err.to_string())
        }));
        session.error = None;
    }

    pub(super) fn render_plugin_dialogs(&mut self, ctx: &Context, state: &AppState) {
        let vi = map_locale(state.preferences.locale) == UiLocale::Vi;
        let l = PluginLabels::for_locale(vi);
        if let Some(paths) = self.plugins.install_dialog.poll()
            && !paths.is_empty()
            && self.plugins.installing.is_none()
        {
            let root = self.plugins.registry.packages_path();
            self.plugins.installing = Some(Job::start(&self.rt, ctx, async move {
                tokio::task::spawn_blocking(move || {
                    paths
                        .iter()
                        .map(|path| {
                            Registry::stage_package(&root, path).map_err(|error| error.to_string())
                        })
                        .collect()
                })
                .await
                .map_err(|error| error.to_string())
            }));
        }
        if let Some(result) = self.plugins.installing.as_ref().and_then(Job::poll) {
            self.plugins.installing = None;
            match result {
                Ok(packages) => {
                    self.plugins.error = None;
                    for package in packages {
                        match package.and_then(|package| {
                            self.plugins
                                .registry
                                .install(package)
                                .map_err(|error| error.to_string())
                        }) {
                            Ok(_) => {}
                            Err(error) => self.plugins.error = Some(error),
                        }
                    }
                }
                Err(error) => self.plugins.error = Some(error),
            }
        }
        self.plugins.prepare.retain(|id, job| match job.poll() {
            None => true,
            Some(Ok(())) => {
                self.plugins.ready.insert(id.clone());
                false
            }
            Some(Err(err)) => {
                self.plugins.error = Some(err);
                false
            }
        });
        if let Some(mut session) = self.plugins.session.take() {
            if self.render_plugin_session(ctx, &mut session, vi, &l) {
                self.plugins.session = Some(session);
            }
            return;
        }
        let Some(mut manager) = self.plugins.manager.take() else {
            return;
        };
        let rows: Vec<_> = self
            .plugins
            .registry
            .packages()
            .map(|package| {
                let id = &package.manifest.id;
                let enabled = self.plugins.registry.is_enabled(id);
                let preparing = self.plugins.prepare.contains_key(id);
                PluginRow {
                    id,
                    name: package.manifest.name.localized(vi),
                    description: package
                        .manifest
                        .description
                        .as_ref()
                        .map(|text| text.localized(vi)),
                    enabled,
                    configurable: !package.manifest.settings.is_empty(),
                    can_prepare: enabled && package.manifest.warm_up && !preparing,
                    status: if preparing {
                        Some(l.preparing)
                    } else if self.plugins.ready.contains(id) {
                        Some(l.ready)
                    } else {
                        None
                    },
                }
            })
            .collect();
        let preparing = self.plugins.prepare.values().next();
        let result = show_plugin_manager(
            ctx,
            &mut manager,
            &rows,
            self.plugins.error.as_deref(),
            self.plugins.installing.is_some(),
            preparing.map(|job| job.progress().unwrap_or(JobProgress::Loading)),
            &l,
        );
        let action_taken = !matches!(result, ManagerOutcome::None);
        let mut error = None;
        match result {
            ManagerOutcome::Close => {
                if let Some(id) = self.plugins.prepare.keys().next().cloned() {
                    self.plugins.stop(&id);
                }
                return;
            }
            ManagerOutcome::None => {}
            ManagerOutcome::Install => {
                self.plugins.install_dialog.open_files(
                    ctx,
                    l.install,
                    None,
                    vec![FileFilterSpec::new(
                        "Photon Plugin",
                        &["photon-plugin", "zip"],
                    )],
                );
            }
            ManagerOutcome::Enable(id, enabled) => {
                error = self
                    .plugins
                    .registry
                    .set_enabled(&id, enabled)
                    .err()
                    .map(|err| err.to_string());
                if !enabled {
                    self.plugins.stop(&id);
                }
            }
            ManagerOutcome::Remove(id) => {
                self.plugins.stop(&id);
                error = self
                    .plugins
                    .registry
                    .remove(&id)
                    .err()
                    .map(|err| err.to_string());
            }
            ManagerOutcome::Settings(id) => {
                if let Some(values) = self.plugins.registry.settings(&id) {
                    self.plugins.session = Some(Session {
                        plugin: id,
                        ui: PluginDialogState::new(values),
                        invocation: None,
                        error: None,
                    });
                }
            }
            ManagerOutcome::Prepare(id) => {
                if let (Some(package), Some(settings)) = (
                    self.plugins.registry.get(&id).cloned(),
                    self.plugins.registry.settings(&id),
                ) {
                    let runtime = self.plugins.runtime.clone();
                    self.plugins.prepare.insert(
                        id,
                        Job::tracked(&self.rt, ctx, move |progress| async move {
                            runtime
                                .prepare(&package, settings, &*progress)
                                .await
                                .map_err(|err| err.to_string())
                        }),
                    );
                }
            }
        }
        if error.is_some() || action_taken {
            self.plugins.error = error;
        }
        self.plugins.manager = Some(manager);
    }

    fn render_plugin_session(
        &mut self,
        ctx: &Context,
        session: &mut Session,
        vi: bool,
        l: &PluginLabels,
    ) -> bool {
        if let Some(invocation) = &mut session.invocation
            && let Some(result) = invocation.job.as_ref().and_then(Job::poll)
        {
            invocation.job = None;
            match result {
                Ok(mask) => {
                    self.plugins.ready.insert(session.plugin.clone());
                    if !invocation.apply_pending {
                        invocation.preview_rgba = Some(mask_to_rgba(&mask));
                    }
                    invocation.mask = Some(mask);
                }
                Err(error) => {
                    self.plugins.ready.remove(&session.plugin);
                    session.error = Some(error);
                }
            }
        }
        let Some(package) = self.plugins.registry.get(&session.plugin) else {
            return false;
        };
        let settings_title = format!("{} · {}", package.manifest.name.localized(vi), l.settings);
        let (title, fields): (&str, Vec<_>) = match session.invocation.as_ref() {
            Some(invocation) => match &invocation.action.dialog {
                Some(dialog) => (
                    dialog.title.localized(vi),
                    dialog
                        .fields
                        .iter()
                        .filter_map(|id| {
                            package
                                .manifest
                                .settings
                                .iter()
                                .find(|field| field.id == *id)
                        })
                        .cloned()
                        .collect(),
                ),
                None => (invocation.action.label.localized(vi), Vec::new()),
            },
            None => (settings_title.as_str(), package.manifest.settings.clone()),
        };
        let busy = session
            .invocation
            .as_ref()
            .is_some_and(|invocation| invocation.job.is_some());
        let status = if busy {
            Some(l.running)
        } else {
            session.error.as_deref()
        };
        let view = PluginDialogView {
            title,
            fields: &fields,
            action: session.invocation.is_some(),
            busy,
            status,
            progress: session
                .invocation
                .as_ref()
                .and_then(|invocation| invocation.job.as_ref())
                .and_then(Job::progress),
            vi,
        };
        let outcome = show_plugin_dialog(ctx, &mut session.ui, view, l);
        if outcome.cancel {
            if busy {
                self.plugins.stop(&session.plugin);
            }
            return false;
        }
        if let Some(invocation) = &mut session.invocation {
            let apply_now = invocation.apply_pending && invocation.mask.is_some();
            if apply_now {
                invocation.apply_pending = false;
            }
            if outcome.changed {
                invocation.mask = None;
                invocation.preview_rgba = None;
            }
            if (outcome.accept || apply_now)
                && let Some(mask) = &invocation.mask
            {
                match self.apply_plugin_mask(&invocation.source, &invocation.action, mask, vi) {
                    Ok(()) => return false,
                    Err(error) => session.error = Some(error),
                }
            } else if outcome.preview || outcome.accept {
                self.start_plugin_job(ctx, session, outcome.accept);
            }
        } else if outcome.accept {
            match self
                .plugins
                .registry
                .set_settings(&session.plugin, &session.ui.values)
            {
                Ok(()) => {
                    self.plugins.stop(&session.plugin);
                    return false;
                }
                Err(error) => session.error = Some(error.to_string()),
            }
        }
        true
    }

    fn apply_plugin_mask(
        &mut self,
        source: &Source,
        action: &Action,
        mask: &[u8],
        vi: bool,
    ) -> Result<(), String> {
        let state = self.host.core.latest_snapshot();
        let doc = state
            .active_document()
            .filter(|doc| {
                doc.id == source.doc_id
                    && (doc.width, doc.height) == (source.width, source.height)
                    && Self::plugin_source_layer(doc, source.layer_id).is_some()
            })
            .ok_or("The target layer is no longer editable")?;
        let expected =
            pixel_count(source.width, source.height).ok_or("Unsupported image dimensions")?;
        if mask.len() != expected
            || !self
                .layer_pixels
                .get(&source.layer_id)
                .is_some_and(|(w, h, rgba)| {
                    (*w, *h) == (source.width, source.height)
                        && rgba.as_slice() == source.rgba.as_ref()
                })
        {
            return Err(
                "The source layer changed. Reopen the action to use the current pixels.".into(),
            );
        }
        let label = action.label.localized(vi).trim_end_matches('…');
        let kind = match action.output {
            OutputKind::AlphaMask => LayerNodeKind::TransparencyMask,
        };
        self.dispatch(AppCommand::AddLayerOfKind {
            kind,
            name: Some(label.to_owned()),
            parent_id: Some(source.layer_id),
        });
        let next = self.host.core.latest_snapshot();
        let next = next
            .active_document()
            .filter(|next| next.id == doc.id)
            .ok_or("Document is no longer active")?;
        let index = next
            .layers
            .iter()
            .position(|layer| {
                layer.id == next.active_layer_id
                    && layer.kind == kind
                    && layer.parent_id == Some(source.layer_id)
                    && !doc.layers.iter().any(|old| old.id == layer.id)
            })
            .ok_or("Could not create the plugin mask")?;
        let layer = next.layers[index].clone();
        let pixels = (source.width, source.height, mask_to_rgba(mask));
        self.layer_pixels.insert(layer.id, pixels.clone());
        self.push_history(HistoryTransaction {
            doc_id: doc.id,
            label: label.to_owned(),
            deltas: vec![UndoDelta::AddedLayerSubtree {
                doc_id: doc.id,
                index,
                root_id: layer.id,
                previous_active_id: doc.active_layer_id,
                content: vec![AddedLayerContent {
                    layer,
                    pixels: Some(pixels),
                    vector_items: None,
                }],
            }],
        });
        Ok(())
    }
}

fn mask_to_rgba(mask: &[u8]) -> Vec<u8> {
    mask.iter()
        .flat_map(|&gray| [gray, gray, gray, 255])
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use fw_observe::DebugRouter;
    use painter_host::{default_identity, start_host};
    use painter_plugin_api::Text;

    #[test]
    fn plugin_mask_is_non_destructive_and_survives_history_and_ora() {
        let rt = tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build()
            .unwrap();
        let temp = std::env::temp_dir().join(format!("photon-plugin-mask-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&temp);
        let (identity, paths) =
            default_identity(Some("sandbox"), Some(temp.clone()), Some("plugins")).unwrap();
        let host =
            start_host(rt.handle(), identity, paths, "gui", DebugRouter::headless()).unwrap();
        let ctx = Context::default();
        let mut app = PainterGuiApp::from_ctx(&ctx, rt.handle().clone(), host, true);
        app.dispatch(AppCommand::OpenDocument {
            title: "Plugin test".into(),
            width: 2,
            height: 1,
            dpi: 72,
            file_path: None,
            import_path: None,
            background_rgba: Some([0; 4]),
            layers: vec![],
        });
        let initial = app.host.core.latest_snapshot();
        let doc = initial.active_document().unwrap();
        let source = Source {
            doc_id: doc.id,
            layer_id: doc.active_layer_id,
            width: 2,
            height: 1,
            rgba: Arc::from([255, 0, 0, 255, 0, 255, 0, 255]),
        };
        let action = Action {
            id: "mask".into(),
            label: Text {
                en: "Mask".into(),
                vi: None,
            },
            input: InputKind::ActiveRasterLayer,
            output: OutputKind::AlphaMask,
            dialog: None,
        };
        app.layer_pixels.insert(source.layer_id, (2, 1, vec![0; 8]));
        assert!(
            app.apply_plugin_mask(&source, &action, &[255, 0], false)
                .is_err()
        );
        assert_eq!(
            app.host
                .core
                .latest_snapshot()
                .active_document()
                .unwrap()
                .layers
                .len(),
            1
        );
        app.layer_pixels
            .insert(source.layer_id, (2, 1, source.rgba.to_vec()));
        app.apply_plugin_mask(&source, &action, &[255, 0], false)
            .unwrap();
        let applied = app.host.core.latest_snapshot();
        let doc = applied.active_document().unwrap();
        assert_eq!(doc.layers[1].kind, LayerNodeKind::TransparencyMask);
        assert!(doc.layers[0].has_mask);
        assert_eq!(app.composite_doc_buffer(doc), [255, 0, 0, 255, 0, 0, 0, 0]);
        assert_eq!(
            app.layer_pixels[&source.layer_id].2.as_slice(),
            source.rgba.as_ref()
        );
        app.undo_active_doc(&applied);
        let undone = app.host.core.latest_snapshot();
        let doc = undone.active_document().unwrap();
        assert!(!doc.layers[0].has_mask);
        assert_eq!(
            app.composite_doc_buffer(doc).as_slice(),
            source.rgba.as_ref()
        );
        app.redo_active_doc(&undone);
        let redone = app.host.core.latest_snapshot();
        let doc = redone.active_document().unwrap();
        assert!(doc.layers[0].has_mask);
        assert_eq!(app.composite_doc_buffer(doc), [255, 0, 0, 255, 0, 0, 0, 0]);

        let path = temp.join("plugin-mask.ora");
        app.save_document_to_ora(doc, &path);
        app.open_path_into_workspace(&path);
        let reopened = app.host.core.latest_snapshot();
        let doc = reopened.active_document().unwrap();
        assert_eq!(doc.layers[1].parent_id, Some(doc.layers[0].id));
        assert_eq!(app.composite_doc_buffer(doc), [255, 0, 0, 255, 0, 0, 0, 0]);
        drop(app);
        let _ = std::fs::remove_dir_all(temp);
    }
}
