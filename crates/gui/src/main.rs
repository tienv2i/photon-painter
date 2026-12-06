mod app;
mod brush_bridge;
mod clipboard_io;
mod crash;
mod debug_hooks;
mod drawing_tools;
mod filters;
mod io;
mod liquify_dialog;
mod move_tool;
mod retouch_text_tools;
mod screen_picker;
mod selection_ui;
mod size_dialogs;

use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use clap::Parser;
use fw_ipc::{IpcRequest, IpcResponse, send_once_timeout};
use fw_observe::DebugRouter;
use fw_protocol::{ClientKind, Envelope};
use fw_shell::read_live_instance;
use painter_host::{default_identity, start_host_with_wake};
use painter_protocol::{APP_DISPLAY_NAME, AppCommand, AppEvent, AppQuery};
use painter_ui_components::rasterize_svg_rgba;

const APP_ICON_PROD_SVG: &str =
    include_str!("../../../packaging/linux/io.github.tienv2i.Photon.Painter.svg");
const APP_ICON_DEV_SVG: &str =
    include_str!("../../../packaging/linux/io.github.tienv2i.Photon.Painter.Dev.svg");

#[derive(Parser)]
struct Cli {
    /// Optional image or `.ora` files to open on startup.
    #[arg(value_name = "FILE")]
    files: Vec<PathBuf>,
    #[arg(long)]
    profile: Option<String>,
    #[arg(long)]
    sandbox_dir: Option<PathBuf>,
    #[arg(long)]
    instance: Option<String>,
}

/// Resolve a file-manager argument into an existing absolute path.
///
/// Desktop launchers expand `%F` into plain paths, but some shells/launchers hand us `file://`
/// URIs or relative paths. Anything that does not resolve to a readable file is dropped.
fn normalize_open_paths(raw: &[PathBuf]) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = Vec::new();
    for item in raw {
        let text = item.to_string_lossy();
        let path = if let Some(rest) = text.strip_prefix("file://") {
            PathBuf::from(rest)
        } else {
            item.clone()
        };
        let abs = if path.is_absolute() {
            path
        } else {
            std::env::current_dir()
                .map(|cwd| cwd.join(&path))
                .unwrap_or(path)
        };
        if abs.is_file() && !out.contains(&abs) {
            out.push(abs);
        }
    }
    out
}

/// Hand the requested files to an already running instance of this profile/instance.
///
/// Returns `true` when a live instance accepted every path, meaning this process can exit.
fn forward_to_running_instance(
    rt: &tokio::runtime::Handle,
    socket_path: &Path,
    files: &[PathBuf],
) -> bool {
    if files.is_empty() {
        return false;
    }
    for (idx, file) in files.iter().enumerate() {
        let request = IpcRequest::<AppCommand, AppQuery>::Dispatch {
            envelope: Envelope::new(
                format!("open-{}-{idx}", std::process::id()),
                ClientKind::Cli,
                AppCommand::OpenExternalFile {
                    path: file.to_string_lossy().into_owned(),
                },
            ),
        };
        let result = rt.block_on(send_once_timeout::<AppCommand, AppQuery, AppEvent>(
            socket_path,
            &request,
            Duration::from_millis(750),
            Duration::from_secs(3),
        ));
        let accepted = matches!(result, Ok(IpcResponse::Command { response }) if response.ok);
        if !accepted {
            return false;
        }
    }
    true
}

fn load_window_icon(is_dev: bool) -> Option<Arc<egui::IconData>> {
    let svg = if is_dev {
        APP_ICON_DEV_SVG
    } else {
        APP_ICON_PROD_SVG
    };
    let (rgba, width, height) = rasterize_svg_rgba(svg, 64)?;
    Some(Arc::new(egui::IconData {
        rgba,
        width,
        height,
    }))
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    let open_files = normalize_open_paths(&cli.files);
    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .expect("tokio runtime");
    let (identity, paths) = default_identity(
        cli.profile.as_deref(),
        cli.sandbox_dir,
        cli.instance.as_deref(),
    )
    .expect("resolve app identity");
    let _crash_log = crash::install_crash_hook(&paths.log_dir);

    // Opening from a file manager while Photon Painter already runs must not start a second
    // window (the launch lock would make it exit). Forward the files to the live instance.
    if !open_files.is_empty()
        && read_live_instance(&paths).is_some()
        && forward_to_running_instance(rt.handle(), &paths.socket_path, &open_files)
    {
        return ExitCode::SUCCESS;
    }

    let is_dev = identity.profile.as_str() == "dev";
    let window_title = if is_dev {
        format!("{APP_DISPLAY_NAME} (Dev)")
    } else {
        APP_DISPLAY_NAME.to_owned()
    };
    let app_id = identity.app_id.clone();

    let wake_ctx: Arc<Mutex<Option<egui::Context>>> = Arc::new(Mutex::new(None));
    let wake_ctx_cb = wake_ctx.clone();
    let wake_fn: Arc<dyn Fn() + Send + Sync> = Arc::new(move || {
        if let Ok(guard) = wake_ctx_cb.lock()
            && let Some(ctx) = guard.as_ref()
        {
            ctx.request_repaint();
        }
    });
    let (debug_router, debug_rx) = DebugRouter::with_gui_channel(16, Some(wake_fn.clone()));
    let host = start_host_with_wake(
        rt.handle(),
        identity,
        paths,
        "gui",
        debug_router,
        Some(wake_fn),
    )
    .expect("start photon-painter host");

    let mut viewport = egui::ViewportBuilder::default()
        .with_title(window_title)
        .with_app_id(app_id)
        .with_inner_size([1320.0, 820.0])
        .with_min_inner_size([760.0, 520.0])
        .with_maximized(true);
    if let Some(icon) = load_window_icon(is_dev) {
        viewport = viewport.with_icon(icon);
    }

    let native_options = eframe::NativeOptions {
        renderer: eframe::Renderer::Glow,
        viewport,
        ..Default::default()
    };

    let rt_handle = rt.handle().clone();
    let mut debug_rx_opt = Some(debug_rx);
    let startup_files = open_files;
    let run_res = eframe::run_native(
        APP_DISPLAY_NAME,
        native_options,
        Box::new(move |cc| {
            if let Ok(mut guard) = wake_ctx.lock() {
                *guard = Some(cc.egui_ctx.clone());
            }
            Ok(Box::new(app::PainterGuiApp::new(
                cc,
                rt_handle,
                host,
                is_dev,
                debug_rx_opt.take(),
                startup_files.clone(),
            )))
        }),
    );

    match run_res {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("photon-painter gui error: {err}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cli_accepts_positional_files_before_and_after_flags() {
        let dir = std::env::temp_dir().join(format!("photon-cli-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("temp dir");
        let png = dir.join("sample.png");
        std::fs::write(&png, b"\x89PNG\r\n\x1a\n").expect("write png");
        let ora = dir.join("sample.ora");
        std::fs::write(&ora, b"PK\x03\x04").expect("write ora");

        let cli = Cli::try_parse_from([
            "photon-painter",
            png.to_str().unwrap(),
            "--profile",
            "dev",
            ora.to_str().unwrap(),
        ])
        .expect("positional files must not be rejected by clap");
        let normalized = normalize_open_paths(&cli.files);
        assert_eq!(normalized, vec![png.clone(), ora.clone()]);
        assert_eq!(cli.profile.as_deref(), Some("dev"));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn normalize_drops_missing_and_duplicate_paths() {
        let dir = std::env::temp_dir().join(format!("photon-cli-norm-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("temp dir");
        let file = dir.join("a.png");
        std::fs::write(&file, b"x").expect("write");

        let raw = vec![file.clone(), file.clone(), dir.join("missing.png")];
        assert_eq!(normalize_open_paths(&raw), vec![file.clone()]);

        let _ = std::fs::remove_dir_all(&dir);
    }
}
