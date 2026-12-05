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

use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::{Arc, Mutex};

use clap::Parser;
use fw_observe::DebugRouter;
use painter_host::{default_identity, start_host_with_wake};
use painter_protocol::APP_DISPLAY_NAME;
use painter_ui_components::rasterize_svg_rgba;

const APP_ICON_PROD_SVG: &str =
    include_str!("../../../packaging/linux/io.github.tienv2i.Photon.Painter.svg");
const APP_ICON_DEV_SVG: &str =
    include_str!("../../../packaging/linux/io.github.tienv2i.Photon.Painter.Dev.svg");

#[derive(Parser)]
struct Cli {
    #[arg(long)]
    profile: Option<String>,
    #[arg(long)]
    sandbox_dir: Option<PathBuf>,
    #[arg(long)]
    instance: Option<String>,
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
