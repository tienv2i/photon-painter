//! GUI shell wiring for external plugins. Document writes stay in the painter history.
use super::*;
use painter_core::engine::history::AddedLayerContent;
use painter_plugin_api::{
    Action, DialogLayout, InputKind, JobProgress, MODEL_CACHE_DIR_SETTING, MODEL_OPERATION_DELETE,
    MODEL_OPERATION_SETTING, OutputKind, SettingKind, Settings, SettingsDialog, SettingsLayout,
    TOOLBAR_ACTION_SETTING, pixel_count,
};
use painter_plugin_runtime::{
    CachedModel, RasterInput, RasterOutput, Registry, Runtime, StagedPackage,
};
use painter_ui_components::plugin_canvas::{PluginCanvasState, show_plugin_canvas_dialog};
use painter_ui_components::plugin_ui::{
    ManagerOutcome, ModelAction, ModelRow, PluginDialogOutcome, PluginDialogState,
    PluginDialogView, PluginLabels, PluginManagerState, PluginRow, PluginSettingsState,
    PluginSettingsView, PluginSidebarView, show_plugin_dialog, show_plugin_manager,
    show_plugin_settings,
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
    /// Model-manager settings (Advanced mode): mask and params still live in the canvas.
    settings: Option<SettingsDialog>,
    source: Source,
    job: Option<Job<RasterOutput>>,
    apply_pending: bool,
    output: Option<RasterOutput>,
    preview_rgba: Option<Vec<u8>>,
    canvas: Option<PluginCanvasState>,
}

struct Session {
    plugin: String,
    ui: PluginDialogState,
    settings: Option<PluginSettingsState>,
    model_list: Option<Job<Vec<CachedModel>>>,
    model_models: Vec<ModelRow>,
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

    /// Screen rect covered by the canvas studio window; the workspace canvas is hidden under it.
    pub(super) fn occlusion_rect(&self) -> Option<egui::Rect> {
        let invocation = self.session.as_ref()?.invocation.as_ref()?;
        let canvas = invocation.canvas.as_ref()?;
        let rect = canvas.window_rect();
        rect.is_positive().then_some(rect)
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
        if invocation.canvas.is_some()
            || invocation.settings.is_some()
            || !session.ui.show_preview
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

    pub(super) fn plugin_menubar_groups(
        &self,
        state: &AppState,
    ) -> Vec<painter_ui_components::MenuBarPluginGroup> {
        let vi = map_locale(state.preferences.locale) == UiLocale::Vi;
        let target = state.active_document().and_then(|doc| {
            let layer = Self::plugin_source_layer(doc, doc.active_layer_id)?;
            pixel_count(doc.width, doc.height)?;
            self.layer_pixels.contains_key(&layer.id).then_some(doc)
        });
        let mut out = Vec::new();
        for package in self
            .plugins
            .registry
            .packages()
            .filter(|p| self.plugins.registry.is_enabled(&p.manifest.id))
        {
            let mut actions = Vec::new();
            for action in &package.manifest.actions {
                let enabled = match &action.input {
                    InputKind::ActiveRasterLayer => target.is_some(),
                    InputKind::RawFile { .. } => true,
                };
                actions.push(painter_ui_components::MenuBarPluginAction {
                    plugin_id: package.manifest.id.clone(),
                    action_id: action.id.clone(),
                    label: action.label.localized(vi).to_owned(),
                    group: action.group.as_ref().map(|g| g.localized(vi).to_owned()),
                    enabled,
                });
            }
            if !actions.is_empty() {
                out.push(painter_ui_components::MenuBarPluginGroup {
                    plugin_id: package.manifest.id.clone(),
                    plugin_name: package.manifest.name.localized(vi).to_owned(),
                    actions,
                });
            }
        }
        out
    }

    pub(super) fn open_plugin_manager(&mut self) {
        self.plugins
            .manager
            .get_or_insert_with(PluginManagerState::default);
    }

    pub(super) fn trigger_plugin_action(
        &mut self,
        ctx: &Context,
        state: &AppState,
        plugin_id: &str,
        action_id: &str,
    ) {
        let Some(action) = self
            .plugins
            .registry
            .get(plugin_id)
            .and_then(|pkg| pkg.manifest.actions.iter().find(|a| a.id == action_id))
            .cloned()
        else {
            return;
        };
        let plugin = plugin_id.to_owned();
        if let Some(doc) = state.active_document()
            && let Some((width, height, rgba)) = self.layer_pixels.get(&doc.active_layer_id)
            && (*width, *height) == (doc.width, doc.height)
        {
            let auto_apply = action.dialog.is_none();
            let values = self.plugins.registry.settings(&plugin).unwrap_or_default();
            let canvas = action
                .dialog
                .as_ref()
                .is_some_and(|dialog| dialog.layout == DialogLayout::CanvasStudio)
                .then(|| {
                    let mut canvas = PluginCanvasState::new(values.clone(), *width, *height);
                    canvas.window.request_auto_fit();
                    canvas
                });
            let settings = self
                .plugins
                .registry
                .get(&plugin)
                .and_then(|package| package.manifest.settings_dialog.clone())
                .filter(|settings| {
                    settings.layout == SettingsLayout::ModelManager
                        && action
                            .dialog
                            .as_ref()
                            .is_some_and(|dialog| dialog.layout == DialogLayout::CanvasStudio)
                })
                .map(|mut settings| {
                    if let Some(dialog) = action.dialog.as_ref() {
                        settings.fields = dialog.fields.clone();
                    }
                    settings
                });
            let mut session = Session {
                plugin,
                ui: PluginDialogState::new(values),
                settings: None,
                model_list: None,
                model_models: Vec::new(),
                error: None,
                invocation: Some(Invocation {
                    action,
                    settings,
                    source: Source {
                        doc_id: doc.id,
                        layer_id: doc.active_layer_id,
                        width: *width,
                        height: *height,
                        rgba: Arc::from(rgba.as_slice()),
                    },
                    job: None,
                    apply_pending: false,
                    output: None,
                    preview_rgba: None,
                    canvas,
                }),
            };
            self.plugins.manager = None;
            if auto_apply {
                self.start_plugin_job(ctx, &mut session, true);
            }
            if session
                .invocation
                .as_ref()
                .is_some_and(|invocation| invocation.settings.is_some())
            {
                self.refresh_model_list(ctx, &mut session);
            }
            self.plugins.session = Some(session);
        }
    }

    #[allow(dead_code)]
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
                // Actions with a `group` are folded into `Plugin name > Group > actions…`;
                // ungrouped actions stay flat under the plugin name.
                let mut groups: Vec<(&str, Vec<&Action>)> = Vec::new();
                let mut flat: Vec<&Action> = Vec::new();
                for action in &package.manifest.actions {
                    match action.group.as_ref() {
                        Some(group) => {
                            let label = group.localized(vi);
                            match groups.iter_mut().find(|(id, _)| *id == label) {
                                Some((_, actions)) => actions.push(action),
                                None => groups.push((label, vec![action])),
                            }
                        }
                        None => flat.push(action),
                    }
                }
                let mut add_action = |ui: &mut Ui, action: &Action| {
                    let enabled = match &action.input {
                        InputKind::ActiveRasterLayer => target.is_some(),
                        InputKind::RawFile { .. } => true,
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
                };
                if !flat.is_empty() {
                    let plugin_label = package.manifest.name.localized(vi);
                    ui.menu_button(plugin_label, |ui| {
                        for action in &flat {
                            add_action(ui, action);
                        }
                    });
                }
                if !groups.is_empty() {
                    let plugin_label = package.manifest.name.localized(vi);
                    ui.menu_button(plugin_label, |ui| {
                        for (group, actions) in &groups {
                            ui.menu_button(*group, |ui| {
                                for action in actions {
                                    add_action(ui, action);
                                }
                            });
                        }
                    });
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
            let canvas = action
                .dialog
                .as_ref()
                .is_some_and(|dialog| dialog.layout == DialogLayout::CanvasStudio)
                .then(|| {
                    let mut canvas = PluginCanvasState::new(values.clone(), *width, *height);
                    canvas.window.request_auto_fit();
                    canvas
                });
            let settings = self
                .plugins
                .registry
                .get(&plugin)
                .and_then(|package| package.manifest.settings_dialog.clone())
                .filter(|settings| {
                    settings.layout == SettingsLayout::ModelManager
                        && action
                            .dialog
                            .as_ref()
                            .is_some_and(|dialog| dialog.layout == DialogLayout::CanvasStudio)
                })
                .map(|mut settings| {
                    // Advanced studio only shows the model picker; image params live in the sidebar.
                    if let Some(dialog) = action.dialog.as_ref() {
                        settings.fields = dialog.fields.clone();
                    }
                    settings
                });
            let mut session = Session {
                plugin,
                ui: PluginDialogState::new(values),
                settings: None,
                model_list: None,
                model_models: Vec::new(),
                error: None,
                invocation: Some(Invocation {
                    action,
                    settings,
                    source: Source {
                        doc_id: doc.id,
                        layer_id: doc.active_layer_id,
                        width: *width,
                        height: *height,
                        rgba: Arc::from(rgba.as_slice()),
                    },
                    job: None,
                    apply_pending: false,
                    output: None,
                    preview_rgba: None,
                    canvas,
                }),
            };
            self.plugins.manager = None;
            if auto_apply {
                self.start_plugin_job(ui.ctx(), &mut session, true);
            }
            if session
                .invocation
                .as_ref()
                .is_some_and(|invocation| invocation.settings.is_some())
            {
                self.refresh_model_list(ui.ctx(), &mut session);
            }
            self.plugins.session = Some(session);
        }
    }

    fn start_plugin_job(&mut self, ctx: &Context, session: &mut Session, apply: bool) {
        self.start_plugin_job_with_action(ctx, session, apply, None);
    }

    fn start_plugin_job_with_action(
        &mut self,
        ctx: &Context,
        session: &mut Session,
        apply: bool,
        toolbar_action: Option<String>,
    ) {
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
        let mut settings = package.manifest.normalize(&session.ui.values);
        settings.insert(
            MODEL_CACHE_DIR_SETTING.into(),
            self.plugins
                .registry
                .cache_dir()
                .to_string_lossy()
                .into_owned()
                .into(),
        );
        if let Some(action_id) = toolbar_action {
            settings.insert(TOOLBAR_ACTION_SETTING.into(), action_id.into());
        }
        let action = invocation.action.id.clone();
        let output_kind = invocation.action.output;
        let mask = invocation
            .canvas
            .as_ref()
            .and_then(|canvas| canvas.mask_for_plugin())
            .map(<[u8]>::to_vec);
        invocation.apply_pending = apply;
        invocation.job = Some(Job::tracked(&self.rt, ctx, move |progress| async move {
            let input = RasterInput {
                width,
                height,
                rgba: source.to_vec(),
            };
            runtime
                .invoke_with_mask(
                    &package,
                    action,
                    settings,
                    input,
                    mask,
                    output_kind,
                    &*progress,
                )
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
                            let installed = self
                                .plugins
                                .registry
                                .reinstall(package)
                                .map_err(|error| error.to_string())?;
                            if !installed {
                                return Err("Plugin is not installed".to_owned());
                            }
                            Ok(())
                        }) {
                            Ok(()) => {}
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
                    configurable: package.manifest.settings_dialog.is_some(),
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
                // The button only appears for plugins that declare a `settings_dialog`.
                let declared = self
                    .plugins
                    .registry
                    .get(&id)
                    .and_then(|package| package.manifest.settings_dialog.clone());
                if let (Some(declared), Some(values)) =
                    (declared, self.plugins.registry.settings(&id))
                {
                    let mut session = Session {
                        plugin: id,
                        ui: PluginDialogState::new(values.clone()),
                        settings: Some(PluginSettingsState::new(values)),
                        model_list: None,
                        model_models: Vec::new(),
                        invocation: None,
                        error: None,
                    };
                    if declared.layout == SettingsLayout::ModelManager {
                        self.refresh_model_list(ctx, &mut session);
                    }
                    self.plugins.session = Some(session);
                }
            }
            ManagerOutcome::Prepare(id) => {
                if let (Some(package), Some(mut settings)) = (
                    self.plugins.registry.get(&id).cloned(),
                    self.plugins.registry.settings(&id),
                ) {
                    settings.insert(
                        MODEL_CACHE_DIR_SETTING.into(),
                        self.plugins
                            .registry
                            .cache_dir()
                            .to_string_lossy()
                            .into_owned()
                            .into(),
                    );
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
                Ok(output) => {
                    self.plugins.ready.insert(session.plugin.clone());
                    if !invocation.apply_pending {
                        invocation.preview_rgba = Some(output_to_preview(&output));
                    }
                    invocation.output = Some(output);
                }
                Err(error) => {
                    self.plugins.ready.remove(&session.plugin);
                    session.error = Some(error.to_string());
                    invocation.output = None;
                    invocation.preview_rgba = None;
                }
            }
        }
        if let Some(result) = session.model_list.as_ref().and_then(Job::poll) {
            session.model_list = None;
            match result {
                Ok(models) => {
                    session.model_models = self.model_rows(session, &models, vi);
                    session.error = None;
                }
                Err(error) => session.error = Some(error),
            }
        }
        let Some(package) = self.plugins.registry.get(&session.plugin) else {
            return false;
        };
        let settings_dialog = package.manifest.settings_dialog.clone();
        let manifest_settings = package.manifest.settings.clone();
        let invocation = session.invocation.as_mut();
        let studio = invocation
            .as_ref()
            .is_some_and(|invocation| invocation.canvas.is_some());
        if invocation.is_none()
            || invocation
                .as_ref()
                .is_some_and(|invocation| invocation.settings.is_some() && !studio)
        {
            // Plugin-declared settings dialog (manager Settings button or a model-manager action).
            let Some(mut settings_state) = session.settings.take() else {
                return false;
            };
            let Some(dialog) = invocation
                .as_ref()
                .and_then(|invocation| invocation.settings.clone())
                .or(settings_dialog.clone())
            else {
                return false;
            };
            let action = invocation.is_some();
            let fields: Vec<_> = if dialog.fields.is_empty() {
                manifest_settings
            } else {
                manifest_settings
                    .iter()
                    .filter(|field| dialog.fields.contains(&field.id))
                    .cloned()
                    .collect()
            };
            let title = dialog.title.localized(vi).to_owned();
            let description = dialog
                .description
                .as_ref()
                .map(|text| text.localized(vi).to_owned());
            let busy = session.model_list.is_some();
            let progress = session
                .model_list
                .as_ref()
                .and_then(Job::progress)
                .unwrap_or(JobProgress::Downloading {
                    received: 0,
                    total: None,
                });
            let outcome = show_plugin_settings(
                ctx,
                &mut settings_state,
                PluginSettingsView {
                    title: &title,
                    description: description.as_deref(),
                    fields: &fields,
                    models: dialog
                        .download
                        .as_ref()
                        .map(|_| session.model_models.as_slice()),
                    busy: busy.then_some(progress),
                    status: None,
                    error: session.error.as_deref(),
                    vi,
                },
                l,
            );
            if !busy {
                session.ui.values = settings_state.values.clone();
            }
            let closed = outcome.accept || outcome.cancel;
            if let Some((kind, model)) = outcome.model_action {
                let mut values = session.ui.values.clone();
                if let Some(field) = dialog.download.as_ref().map(|download| &download.field) {
                    values.insert(field.clone(), model.into());
                }
                self.start_model_job(ctx, session, kind, values);
            } else if outcome.refresh {
                self.refresh_model_list(ctx, session);
            }
            if closed {
                let values = session.ui.values.clone();
                match self.plugins.registry.set_settings(&session.plugin, &values) {
                    Ok(()) => {
                        if action && let Some(invocation) = session.invocation.as_mut() {
                            invocation.settings = None;
                            if let Some(dialog) = settings_dialog.clone() {
                                invocation.settings = Some(dialog);
                            }
                            if let Some(canvas) = invocation.canvas.as_mut() {
                                canvas.content.values = values;
                                // Params changed in the model manager: refresh the preview.
                                canvas.invalidate_result();
                            }
                            session.settings = Some(settings_state);
                            return true;
                        }
                        self.plugins.stop(&session.plugin);
                        return false;
                    }
                    Err(error) => {
                        session.error = Some(error.to_string());
                        session.settings = Some(settings_state);
                        return true;
                    }
                }
            }
            session.settings = Some(settings_state);
            return true;
        }
        let Some(invocation) = invocation else {
            return false;
        };
        let (title, fields, left_title, left_width, left_fields, toolbar_actions) =
            match &invocation.action.dialog {
                Some(dialog) => {
                    let left_ids: Vec<&str> = dialog
                        .left_sidebar
                        .as_ref()
                        .map(|ls| ls.fields.iter().map(String::as_str).collect())
                        .unwrap_or_default();
                    let left_fields: Vec<_> = left_ids
                        .iter()
                        .filter_map(|id| {
                            package
                                .manifest
                                .settings
                                .iter()
                                .find(|field| field.id == *id)
                        })
                        .cloned()
                        .collect();
                    let right_fields: Vec<_> = dialog
                        .fields
                        .iter()
                        .filter(|id| !left_ids.contains(&id.as_str()))
                        .filter_map(|id| {
                            package
                                .manifest
                                .settings
                                .iter()
                                .find(|field| field.id == *id)
                        })
                        .cloned()
                        .collect();
                    let left_title = dialog
                        .left_sidebar
                        .as_ref()
                        .and_then(|ls| ls.title.as_ref().map(|t| t.localized(vi).to_owned()));
                    let left_width = dialog
                        .left_sidebar
                        .as_ref()
                        .map(|ls| ls.width.unwrap_or(180) as f32);
                    (
                        dialog.title.localized(vi).to_owned(),
                        right_fields,
                        left_title,
                        left_width,
                        left_fields,
                        dialog.toolbar_actions.clone(),
                    )
                }
                None => (
                    invocation.action.label.localized(vi).to_owned(),
                    Vec::new(),
                    None,
                    None,
                    Vec::new(),
                    Vec::new(),
                ),
            };
        let defaults = package.manifest.normalize(&Settings::new());
        let busy = invocation.job.is_some();
        let status = if busy { Some(l.running) } else { None };
        let left_sidebar = left_width.map(|width| PluginSidebarView {
            title: left_title.as_deref(),
            width,
            fields: &left_fields,
        });
        let view = PluginDialogView {
            title: &title,
            width: invocation.source.width,
            height: invocation.source.height,
            fields: &fields,
            left_sidebar,
            toolbar_actions: &toolbar_actions,
            overlays: &[],
            histogram: None,
            action: true,
            busy,
            status,
            progress: invocation.job.as_ref().and_then(Job::progress),
            vi,
        };
        let mut toolbar_action = None;
        let outcome = if studio {
            let Some(mut canvas) = invocation.canvas.take() else {
                return false;
            };
            canvas.ensure_size(invocation.source.width, invocation.source.height);
            let result_pixels = if invocation.action.output == OutputKind::Rgba {
                invocation.preview_rgba.as_deref()
            } else {
                None
            };
            let outcome = show_plugin_canvas_dialog(
                ctx,
                &mut canvas,
                view,
                &invocation.source.rgba,
                result_pixels,
                l,
            );
            if outcome.reset {
                canvas.content.values = defaults;
            }
            session.ui.values = canvas.content.values.clone();
            toolbar_action = outcome.toolbar_action;
            invocation.canvas = Some(canvas);
            PluginDialogOutcome {
                accept: outcome.accept,
                cancel: outcome.cancel,
                preview: outcome.preview,
                changed: outcome.changed,
            }
        } else {
            show_plugin_dialog(ctx, &mut session.ui, view, l)
        };
        if outcome.cancel {
            if busy {
                self.plugins.stop(&session.plugin);
            }
            return false;
        }
        let apply_now = invocation.apply_pending && invocation.output.is_some();
        if apply_now {
            invocation.apply_pending = false;
        }
        if outcome.changed {
            invocation.output = None;
            invocation.preview_rgba = None;
        }
        if (outcome.accept || apply_now)
            && let Some(output) = &invocation.output
        {
            match self.apply_plugin_output(&invocation.source, &invocation.action, output, vi) {
                Ok(()) => return false,
                Err(error) => session.error = Some(error),
            }
        } else if outcome.preview || outcome.accept || toolbar_action.is_some() {
            self.start_plugin_job_with_action(ctx, session, outcome.accept, toolbar_action);
        }
        true
    }

    fn model_rows(&self, session: &Session, models: &[CachedModel], vi: bool) -> Vec<ModelRow> {
        let Some(package) = self.plugins.registry.get(&session.plugin) else {
            return Vec::new();
        };
        let Some(field_id) = package
            .manifest
            .settings_dialog
            .as_ref()
            .and_then(|dialog| dialog.download.as_ref())
            .map(|download| &download.field)
        else {
            return Vec::new();
        };
        let Some(field) = package
            .manifest
            .settings
            .iter()
            .find(|field| field.id == *field_id)
        else {
            return Vec::new();
        };
        let SettingKind::Choice { values, .. } = &field.kind else {
            return Vec::new();
        };
        values
            .iter()
            .map(|choice| {
                let cached = models.iter().find(|model| model.model == choice.value);
                ModelRow {
                    id: choice.value.clone(),
                    label: choice.label.localized(vi).to_owned(),
                    installed: cached.is_some_and(|model| model.installed),
                    bytes: cached.map_or(0, |model| model.bytes),
                }
            })
            .collect()
    }

    /// Ask the worker which models it already has cached.
    fn refresh_model_list(&mut self, ctx: &Context, session: &mut Session) {
        let Some(package) = self.plugins.registry.get(&session.plugin).cloned() else {
            return;
        };
        let Some(download) = package
            .manifest
            .settings_dialog
            .as_ref()
            .and_then(|dialog| dialog.download.clone())
        else {
            return;
        };
        let settings = package.manifest.normalize(&session.ui.values);
        let runtime = self.plugins.runtime.clone();
        let cache_dir = self.plugins.registry.cache_dir();
        session.model_list = Some(Job::start(&self.rt, ctx, async move {
            runtime
                .model_status(&package, &download.status, &cache_dir, settings)
                .await
                .map_err(|error| error.to_string())
        }));
    }

    /// Download or delete one cached model through the plugin's built-in model action.
    fn start_model_job(
        &mut self,
        ctx: &Context,
        session: &mut Session,
        kind: ModelAction,
        mut settings: Settings,
    ) {
        let Some(package) = self.plugins.registry.get(&session.plugin).cloned() else {
            return;
        };
        let Some(download) = package
            .manifest
            .settings_dialog
            .as_ref()
            .and_then(|dialog| dialog.download.clone())
        else {
            return;
        };
        let runtime = self.plugins.runtime.clone();
        let cache_dir = self.plugins.registry.cache_dir();
        settings.insert(
            MODEL_CACHE_DIR_SETTING.into(),
            cache_dir.to_string_lossy().into_owned().into(),
        );
        session.model_list = Some(Job::tracked(&self.rt, ctx, move |progress| async move {
            let status_settings = settings.clone();
            if kind == ModelAction::Delete {
                settings.insert(
                    MODEL_OPERATION_SETTING.into(),
                    serde_json::Value::String(MODEL_OPERATION_DELETE.into()),
                );
            }
            let raster = RasterInput {
                width: 1,
                height: 1,
                rgba: vec![0; 4],
            };
            runtime
                .invoke(
                    &package,
                    "download-model".into(),
                    settings,
                    raster,
                    OutputKind::AlphaMask,
                    &*progress,
                )
                .await
                .map_err(|error| error.to_string())?;
            runtime
                .model_status(&package, &download.status, &cache_dir, status_settings)
                .await
                .map_err(|error| error.to_string())
        }));
    }

    fn apply_plugin_output(
        &mut self,
        source: &Source,
        action: &Action,
        output: &RasterOutput,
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
        let source_pixels = self
            .layer_pixels
            .get(&source.layer_id)
            .filter(|(w, h, rgba)| {
                (*w, *h) == (source.width, source.height) && rgba.as_slice() == source.rgba.as_ref()
            })
            .ok_or("The source layer changed. Reopen the action to use the current pixels.")?;
        let label = action.label.localized(vi).trim_end_matches('…').to_owned();
        match (action.output, output) {
            (OutputKind::AlphaMask, RasterOutput::AlphaMask(mask)) => {
                if mask.len() != expected {
                    return Err("Plugin returned an invalid alpha mask".into());
                }
                self.dispatch(AppCommand::AddLayerOfKind {
                    kind: LayerNodeKind::TransparencyMask,
                    name: Some(label.clone()),
                    parent_id: Some(source.layer_id),
                });
                let next = self.host.core.latest_snapshot();
                let next = next
                    .active_document()
                    .filter(|next| next.id == doc.id)
                    .ok_or("Document is no longer active")?;
                let kind = LayerNodeKind::TransparencyMask;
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
                    label,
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
            }
            (OutputKind::Rgba, RasterOutput::Rgba(after)) => {
                if after.len() != expected * 4 {
                    return Err("Plugin returned invalid RGBA pixels".into());
                }
                let rect = PixelRect {
                    x0: 0,
                    y0: 0,
                    x1: source.width,
                    y1: source.height,
                };
                let before = extract_rgba_patch(&source_pixels.2, source.width, rect);
                let entry = PixelPatchUndo {
                    doc_id: doc.id,
                    layer_id: source.layer_id,
                    rect,
                    before,
                    after: after.clone(),
                };
                if let Some((_, _, rgba)) = self.layer_pixels.get_mut(&source.layer_id) {
                    rgba.copy_from_slice(after);
                }
                self.update_layer_texture_partial(source.layer_id, rect);
                self.push_history(HistoryTransaction {
                    doc_id: doc.id,
                    label,
                    deltas: vec![UndoDelta::PixelPatch(entry)],
                });
                self.dispatch(AppCommand::MarkDirty { id: doc.id });
            }
            (OutputKind::AlphaMask, RasterOutput::Rgba(_))
            | (OutputKind::Rgba, RasterOutput::AlphaMask(_)) => {
                return Err("Plugin output does not match its manifest".into());
            }
        }
        Ok(())
    }
}

fn output_to_preview(output: &RasterOutput) -> Vec<u8> {
    match output {
        RasterOutput::AlphaMask(mask) => mask_to_rgba(mask),
        RasterOutput::Rgba(rgba) => rgba.clone(),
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
            pixel_format: Default::default(),
            supports_presets: false,
            dialog: None,
            group: None,
        };
        app.layer_pixels.insert(source.layer_id, (2, 1, vec![0; 8]));
        assert!(
            app.apply_plugin_output(
                &source,
                &action,
                &RasterOutput::AlphaMask(vec![255, 0]),
                false
            )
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
        app.apply_plugin_output(
            &source,
            &action,
            &RasterOutput::AlphaMask(vec![255, 0]),
            false,
        )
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
