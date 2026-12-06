use std::marker::PhantomData;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use fw_ipc::server::{IpcServerControl, bind_socket, serve_with_control};
use fw_observe::{
    DebugRouter, DiagnosticsReport, InstanceStatusReport, LoggingGuard, MilestoneTracker,
    init_jsonl_logging,
};
use fw_protocol::{CommandResponse, Envelope};
use fw_runtime::{CoreHandle, CoreRuntime, RuntimeOptions};
use fw_shell::{
    InstanceRecord, InstanceRegistrationGuard, LaunchLock, acquire_launch_lock, register_instance,
};
use fw_storage::{AppBranding, AppIdentity, AppPaths, Journal, Profile, now_ms};
use painter_core::PainterCore;
use painter_protocol::{
    APP_DISPLAY_NAME, APP_ENV_PREFIX, APP_ID_BASE, APP_SLUG, AppCommand, AppEvent, AppQuery,
};
use tokio::sync::watch;

const MAX_RECENT_ERRORS: usize = 64;

pub struct StartedHost {
    pub identity: AppIdentity,
    pub paths: AppPaths,
    pub boot_id: String,
    pub core: CoreHandle<PainterCore>,
    pub milestones: Arc<MilestoneTracker>,
    pub debug_router: DebugRouter,
    pub journal: Arc<Journal>,
    recent_errors: Arc<Mutex<Vec<String>>>,
    pending_open_paths: Arc<Mutex<Vec<PathBuf>>>,
    pub quit_tx: watch::Sender<bool>,
    pub quit_rx: watch::Receiver<bool>,
    _logging_guard: Option<LoggingGuard>,
    _lock: LaunchLock,
    _reg: InstanceRegistrationGuard,
}

impl StartedHost {
    /// Take the next file the OS asked us to open (queued from a forwarded IPC command).
    pub fn take_pending_open_path(&self) -> Option<PathBuf> {
        let mut queue = self.pending_open_paths.lock().ok()?;
        if queue.is_empty() {
            None
        } else {
            Some(queue.remove(0))
        }
    }

    /// Record an error or recovered panic into the diagnostics ring buffer (returned by `Inspect`).
    pub fn record_error(&self, message: impl Into<String>) {
        if let Ok(mut errs) = self.recent_errors.lock() {
            errs.push(message.into());
            if errs.len() > MAX_RECENT_ERRORS {
                let overflow = errs.len() - MAX_RECENT_ERRORS;
                errs.drain(0..overflow);
            }
        }
    }

    /// Record a locally-dispatched command into `commands.jsonl` for replay & agent auditability.
    pub fn record_dispatch(&self, envelope: &Envelope<AppCommand>, response: &CommandResponse) {
        if let Err(err) = self.journal.record_dispatch(envelope, response) {
            self.record_error(format!("journal write failed: {err}"));
        }
        if !response.ok
            && let Some(err) = &response.error
        {
            self.record_error(format!("{}: {}", err.code, err.message));
        }
    }
}

pub fn default_identity(
    profile: Option<&str>,
    sandbox_dir: Option<PathBuf>,
    instance: Option<&str>,
) -> Result<(AppIdentity, AppPaths), String> {
    let branding = AppBranding::simple(APP_SLUG, APP_ID_BASE, APP_DISPLAY_NAME, APP_ENV_PREFIX);
    let prof = Profile::resolve(profile, sandbox_dir, &branding.env_prefix)?;
    let id = AppIdentity::new(branding, prof, instance, env!("CARGO_PKG_VERSION"), 1)?;
    let paths = AppPaths::for_identity(&id);
    Ok((id, paths))
}

pub fn start_host(
    rt: &tokio::runtime::Handle,
    identity: AppIdentity,
    paths: AppPaths,
    mode: &str,
    debug_router: DebugRouter,
) -> Result<StartedHost, String> {
    start_host_with_wake(rt, identity, paths, mode, debug_router, None)
}

pub fn start_host_with_wake(
    rt: &tokio::runtime::Handle,
    identity: AppIdentity,
    paths: AppPaths,
    mode: &str,
    debug_router: DebugRouter,
    on_ipc_wake: Option<Arc<dyn Fn() + Send + Sync>>,
) -> Result<StartedHost, String> {
    paths.ensure_runtime_dirs().map_err(|e| e.to_string())?;
    let logging_guard =
        init_jsonl_logging(&paths, APP_SLUG, "info,painter=debug", mode == "gui").unwrap_or(None);

    let lock = acquire_launch_lock(&paths.socket_path, Duration::from_secs(2))
        .map_err(|e| e.to_string())?;
    let core = CoreRuntime::spawn_on(rt, PainterCore::default(), RuntimeOptions::default());
    let milestones = Arc::new(MilestoneTracker::new());
    milestones.mark_core_ready();
    let boot_id = format!("boot-{}-{}", now_ms(), std::process::id());
    let journal = Arc::new(
        Journal::new(
            &paths.journal_dir,
            &boot_id,
            &identity.app_id,
            &identity.instance_id,
        )
        .unwrap_or_else(|_| Journal::disabled()),
    );
    let recent_errors: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
    let pending_open_paths: Arc<Mutex<Vec<PathBuf>>> = Arc::new(Mutex::new(Vec::new()));

    let rec = InstanceRecord::for_identity(&identity, &paths, mode);
    let reg = register_instance(&paths, &rec).map_err(|e| e.to_string())?;
    let (quit_tx, quit_rx) = watch::channel(false);
    let listener = rt
        .block_on(bind_socket(&paths.socket_path))
        .map_err(|e| e.to_string())?;
    milestones.mark_control_ready();

    let id_clone = identity.clone();
    let mode_s = mode.to_owned();
    let boot_s = boot_id.clone();
    let core_c = core.clone();
    let caps = debug_router.capabilities().clone();
    let ms = milestones.clone();
    let paths_c = paths.clone();
    let quit_rx_status = quit_rx.clone();
    let build_status = Arc::new(move || InstanceStatusReport {
        app_id: id_clone.app_id.clone(),
        display_name: id_clone.display_name.clone(),
        profile: id_clone.profile.as_str().to_owned(),
        instance_id: id_clone.instance_id.clone(),
        mode: mode_s.clone(),
        pid: std::process::id(),
        version: id_clone.version.clone(),
        protocol_version: 1,
        boot_id: boot_s.clone(),
        revision: core_c.latest_snapshot().revision,
        content_generation: 0,
        shutting_down: *quit_rx_status.borrow(),
        readiness: ms.snapshot(),
        capabilities: caps.clone(),
    });
    let st_fn = build_status.clone();
    let errs_diag = recent_errors.clone();
    let journal_path_str = journal.path().map(|p| p.to_string_lossy().into_owned());

    let journal_hook = journal.clone();
    let errs_hook = recent_errors.clone();
    let open_hook = pending_open_paths.clone();
    let on_dispatch_done: fw_ipc::server::DispatchHook<AppCommand> = Arc::new(move |env, resp| {
        if let Err(err) = journal_hook.record_dispatch(env, resp)
            && let Ok(mut errs) = errs_hook.lock()
        {
            errs.push(format!("journal write failed: {err}"));
        }
        if !resp.ok
            && let Some(err) = &resp.error
            && let Ok(mut errs) = errs_hook.lock()
        {
            errs.push(format!("{}: {}", err.code, err.message));
            if errs.len() > MAX_RECENT_ERRORS {
                let overflow = errs.len() - MAX_RECENT_ERRORS;
                errs.drain(0..overflow);
            }
        }
        if let AppCommand::OpenExternalFile { path } = &env.command {
            let path = PathBuf::from(path);
            if path.is_file()
                && let Ok(mut queue) = open_hook.lock()
                && !queue.contains(&path)
            {
                queue.push(path);
            }
        }
        if let Some(wake) = &on_ipc_wake {
            wake();
        }
    });

    let journal_export_path = journal.path().map(PathBuf::from);
    let export_journal: fw_ipc::server::JournalExporter = Arc::new(move || {
        let Some(path) = &journal_export_path else {
            return Ok(Vec::new());
        };
        let records: Vec<fw_storage::JournalRecord<AppCommand>> =
            Journal::read_records(path, None).map_err(|e| e.to_string())?;
        records
            .into_iter()
            .map(|r| serde_json::to_value(r).map_err(|e| e.to_string()))
            .collect()
    });

    let ctl = IpcServerControl::<PainterCore> {
        core: core.clone(),
        debug_router: debug_router.clone(),
        build_status,
        build_diagnostics: Arc::new(move || DiagnosticsReport {
            status: st_fn(),
            recent_errors: errs_diag.lock().map(|g| g.clone()).unwrap_or_default(),
            journal_path: journal_path_str.clone(),
            log_dir: paths_c.log_dir.to_string_lossy().into_owned(),
            screenshot_dir: paths_c.screenshot_dir.to_string_lossy().into_owned(),
        }),
        on_dispatch_done: Some(on_dispatch_done),
        export_journal,
        quit_tx: quit_tx.clone(),
    };
    let _: tokio::task::JoinHandle<std::io::Result<()>> =
        rt.spawn(serve_with_control::<PainterCore>(listener, ctl));
    let _ = PhantomData::<(AppCommand, AppEvent, AppQuery)>;
    Ok(StartedHost {
        identity,
        paths,
        boot_id,
        core,
        milestones,
        debug_router,
        journal,
        recent_errors,
        pending_open_paths,
        quit_tx,
        quit_rx,
        _logging_guard: logging_guard,
        _lock: lock,
        _reg: reg,
    })
}
