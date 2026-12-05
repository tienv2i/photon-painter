use std::marker::PhantomData;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use fw_ipc::server::{IpcServerControl, bind_socket, serve_with_control};
use fw_observe::{DebugRouter, DiagnosticsReport, InstanceStatusReport, MilestoneTracker};
use fw_runtime::{CoreHandle, CoreRuntime, RuntimeOptions};
use fw_shell::{
    InstanceRecord, InstanceRegistrationGuard, LaunchLock, acquire_launch_lock, register_instance,
};
use fw_storage::{AppBranding, AppIdentity, AppPaths, Profile};
use painter_core::PainterCore;
use painter_protocol::{
    APP_DISPLAY_NAME, APP_ENV_PREFIX, APP_ID_BASE, APP_SLUG, AppCommand, AppEvent, AppQuery,
};
use tokio::sync::watch;

pub struct StartedHost {
    pub identity: AppIdentity,
    pub paths: AppPaths,
    pub core: CoreHandle<PainterCore>,
    pub milestones: Arc<MilestoneTracker>,
    pub quit_tx: watch::Sender<bool>,
    pub quit_rx: watch::Receiver<bool>,
    _lock: LaunchLock,
    _reg: InstanceRegistrationGuard,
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
    paths.ensure_runtime_dirs().map_err(|e| e.to_string())?;
    let lock = acquire_launch_lock(&paths.socket_path, Duration::from_secs(2))
        .map_err(|e| e.to_string())?;
    let core = CoreRuntime::spawn_on(rt, PainterCore::default(), RuntimeOptions::default());
    let milestones = Arc::new(MilestoneTracker::new());
    milestones.mark_core_ready();
    let rec = InstanceRecord::for_identity(&identity, &paths, mode);
    let reg = register_instance(&paths, &rec).map_err(|e| e.to_string())?;
    let (quit_tx, quit_rx) = watch::channel(false);
    let listener = rt
        .block_on(bind_socket(&paths.socket_path))
        .map_err(|e| e.to_string())?;
    milestones.mark_control_ready();

    let id_clone = identity.clone();
    let mode_s = mode.to_owned();
    let core_c = core.clone();
    let caps = debug_router.capabilities().clone();
    let ms = milestones.clone();
    let paths_c = paths.clone();
    let build_status = Arc::new(move || InstanceStatusReport {
        app_id: id_clone.app_id.clone(),
        display_name: id_clone.display_name.clone(),
        profile: id_clone.profile.as_str().to_owned(),
        instance_id: id_clone.instance_id.clone(),
        mode: mode_s.clone(),
        pid: std::process::id(),
        version: id_clone.version.clone(),
        protocol_version: 1,
        boot_id: "boot-1".to_owned(),
        revision: core_c.latest_snapshot().revision,
        content_generation: 0,
        shutting_down: false,
        readiness: ms.snapshot(),
        capabilities: caps.clone(),
    });
    let st_fn = build_status.clone();
    let ctl = IpcServerControl::<PainterCore> {
        core: core.clone(),
        debug_router,
        build_status,
        build_diagnostics: Arc::new(move || DiagnosticsReport {
            status: st_fn(),
            recent_errors: Vec::new(),
            journal_path: None,
            log_dir: paths_c.log_dir.to_string_lossy().into_owned(),
            screenshot_dir: paths_c.screenshot_dir.to_string_lossy().into_owned(),
        }),
        on_dispatch_done: None,
        export_journal: Arc::new(|| Ok(Vec::new())),
        quit_tx: quit_tx.clone(),
    };
    let _: tokio::task::JoinHandle<std::io::Result<()>> =
        rt.spawn(serve_with_control::<PainterCore>(listener, ctl));
    let _ = PhantomData::<(AppCommand, AppEvent, AppQuery)>;
    Ok(StartedHost {
        identity,
        paths,
        core,
        milestones,
        quit_tx,
        quit_rx,
        _lock: lock,
        _reg: reg,
    })
}
