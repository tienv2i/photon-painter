use std::path::PathBuf;
use std::process::ExitCode;

use clap::{Parser, Subcommand};
use fw_cli::{next_req_id, print_ipc_response, print_json};
use fw_ipc::{IpcRequest, send_once};
use fw_observe::{
    DebugRequest, ResizeUnit, WindowControlAction, WindowControlRequest, WindowResizeRequest,
};
use fw_protocol::{ClientKind, Envelope};
use fw_storage::{AppBranding, AppIdentity, AppPaths, Profile};
use painter_protocol::{
    APP_DISPLAY_NAME, APP_ENV_PREFIX, APP_ID_BASE, APP_SLUG, AppCommand, AppEvent, AppQuery,
};

#[derive(Parser)]
struct Cli {
    #[arg(long)]
    profile: Option<String>,
    #[arg(long)]
    sandbox_dir: Option<PathBuf>,
    #[arg(long)]
    instance: Option<String>,
    #[arg(long)]
    pretty: bool,
    #[command(subcommand)]
    cmd: SubCmd,
}

#[derive(Subcommand)]
enum SubCmd {
    Status,
    State,
    Schema,
    Dispatch {
        /// JSON object representing an AppCommand (e.g. `{"cmd":"select_tool","tool":"pen"}`).
        json: String,
    },
    Resize {
        #[arg(long)]
        width: u32,
        #[arg(long)]
        height: u32,
    },
    WakeUp,
    Restore,
    Quit,
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    let branding = AppBranding::simple(APP_SLUG, APP_ID_BASE, APP_DISPLAY_NAME, APP_ENV_PREFIX);
    let prof = Profile::resolve(
        cli.profile.as_deref(),
        cli.sandbox_dir,
        &branding.env_prefix,
    )
    .expect("profile");
    let id = AppIdentity::new(
        branding,
        prof,
        cli.instance.as_deref(),
        env!("CARGO_PKG_VERSION"),
        1,
    )
    .expect("identity");
    let paths = AppPaths::for_identity(&id);
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("tokio");
    let req: IpcRequest<AppCommand, AppQuery> = match cli.cmd {
        SubCmd::Status => IpcRequest::Status,
        SubCmd::State => IpcRequest::Query {
            query: AppQuery::State,
        },
        SubCmd::Schema => IpcRequest::Query {
            query: AppQuery::Schema,
        },
        SubCmd::Dispatch { json } => match serde_json::from_str::<AppCommand>(&json) {
            Ok(command) => IpcRequest::Dispatch {
                envelope: Envelope::new(next_req_id("cli"), ClientKind::Cli, command),
            },
            Err(err) => {
                print_json(
                    &serde_json::json!({ "ok": false, "error": err.to_string() }),
                    cli.pretty,
                );
                return ExitCode::FAILURE;
            }
        },
        SubCmd::Resize { width, height } => IpcRequest::Debug {
            request: DebugRequest::ResizeWindow(WindowResizeRequest {
                request_id: next_req_id("resize"),
                width,
                height,
                unit: ResizeUnit::Px,
                unmaximize: true,
                allow_below_min: false,
                timeout_ms: 3000,
            }),
        },
        SubCmd::WakeUp => IpcRequest::Debug {
            request: DebugRequest::WindowControl(WindowControlRequest {
                request_id: next_req_id("wake"),
                action: WindowControlAction::WakeUp,
                activation_token: None,
                timeout_ms: 3000,
            }),
        },
        SubCmd::Restore => IpcRequest::Debug {
            request: DebugRequest::WindowControl(WindowControlRequest {
                request_id: next_req_id("restore"),
                action: WindowControlAction::Restore,
                activation_token: None,
                timeout_ms: 3000,
            }),
        },
        SubCmd::Quit => IpcRequest::Quit,
    };
    match rt.block_on(send_once::<AppCommand, AppQuery, AppEvent>(
        &paths.socket_path,
        &req,
    )) {
        Ok(resp) => {
            let _ = print_ipc_response(&resp, cli.pretty);
            ExitCode::SUCCESS
        }
        Err(err) => {
            print_json(
                &serde_json::json!({ "ok": false, "error": err }),
                cli.pretty,
            );
            ExitCode::FAILURE
        }
    }
}
