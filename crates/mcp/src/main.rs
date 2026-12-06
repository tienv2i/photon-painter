//! Code Mode MCP Gateway (`photon-painter-mcp`) backed by an isolated Rhai sandbox.
//!
//! Exposes 3 fixed MCP tools (`painter_search`, `painter_execute`, `painter_screenshot`)
//! over JSON-RPC 2.0 stdio (`2024-11-05`), dispatching typed IPC requests to a live
//! `photon-painter` or `photon-painter-headless` instance.

use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::Duration;

use clap::Parser;
use fw_cli::{McpServerConfig, McpToolDef, mcp_text_result, next_req_id, serve_mcp_stdio};
use fw_ipc::{IpcRequest, IpcResponse, send_once};
use fw_observe::{
    DebugRequest, GuiActionRequest, ResizeUnit, ScreenshotRequest, WindowControlAction,
    WindowControlRequest, WindowResizeRequest, read_log_entries,
};
use fw_protocol::{ClientKind, Envelope};
use fw_storage::{AppBranding, AppIdentity, AppPaths, Profile};
use painter_protocol::{
    APP_DISPLAY_NAME, APP_ENV_PREFIX, APP_ID_BASE, APP_SLUG, AppCommand, AppEvent, AppQuery,
    protocol_schema_json,
};
use rhai::{Dynamic, Engine, Map, Scope};
use serde_json::{Value, json};
use tokio::runtime::Handle;

const MAX_RHAI_OPERATIONS: u64 = 10_000;

#[derive(Parser)]
struct Cli {
    #[arg(long)]
    profile: Option<String>,
    #[arg(long)]
    sandbox_dir: Option<PathBuf>,
    #[arg(long)]
    instance: Option<String>,
}

fn code_mode_tools() -> Vec<McpToolDef> {
    vec![
        McpToolDef {
            name: "painter_search".to_owned(),
            description: "Search available Photon Painter commands, queries, and state JSON schemas."
                .to_owned(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "query": {
                        "type": "string",
                        "description": "Optional keyword filter (e.g. 'tool', 'layer', 'preferences', 'zoom')."
                    }
                }
            }),
        },
        McpToolDef {
            name: "painter_execute".to_owned(),
            description: concat!(
                "Execute a Rhai script inside a bounded sandbox with IPC bindings to Photon Painter. ",
                "Available functions: status(), inspect(), query(name), sample_pixel(x, y), dispatch(cmd_name), dispatch(cmd_name, args_map), ",
                "ui_tree(), gui_action(target_id, action), resize_window(w, h), window_control(action), logs(last), sleep_ms(ms)."
            )
            .to_owned(),
            input_schema: json!({
                "type": "object",
                "required": ["code"],
                "properties": {
                    "code": {
                        "type": "string",
                        "description": "Rhai script to run, e.g. `dispatch(\"select_tool\", #{ tool: \"pen\" }); query(\"state\")`"
                    }
                }
            }),
        },
        McpToolDef {
            name: "painter_screenshot".to_owned(),
            description: "Capture a PNG screenshot of the running Photon Painter GUI window."
                .to_owned(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "output_path": {
                        "type": "string",
                        "description": "Optional output file path for the PNG screenshot."
                    }
                }
            }),
        },
    ]
}

fn dynamic_to_json(val: Dynamic) -> Value {
    rhai::serde::from_dynamic::<Value>(&val).unwrap_or(Value::Null)
}

fn json_to_dynamic(val: &Value) -> Dynamic {
    rhai::serde::to_dynamic(val).unwrap_or(Dynamic::UNIT)
}

fn send_ipc_blocking(
    rt: &Handle,
    socket: &Path,
    req: IpcRequest<AppCommand, AppQuery>,
) -> Result<Value, String> {
    let sock = socket.to_path_buf();
    let resp: IpcResponse<AppEvent> =
        tokio::task::block_in_place(|| rt.block_on(send_once(&sock, &req)))?;
    serde_json::to_value(resp).map_err(|e| e.to_string())
}

fn execute_rhai(
    rt: Handle,
    socket: PathBuf,
    log_dir: PathBuf,
    code: &str,
) -> Result<Value, String> {
    let mut engine = Engine::new();
    engine.set_max_operations(MAX_RHAI_OPERATIONS);
    engine.set_max_call_levels(16);
    engine.set_max_expr_depths(32, 16);

    {
        let rt = rt.clone();
        let sock = socket.clone();
        engine.register_fn(
            "status",
            move || -> Result<Dynamic, Box<rhai::EvalAltResult>> {
                let v = send_ipc_blocking(&rt, &sock, IpcRequest::Status).map_err(|e| {
                    Box::new(rhai::EvalAltResult::ErrorRuntime(
                        e.into(),
                        rhai::Position::NONE,
                    ))
                })?;
                Ok(json_to_dynamic(&v))
            },
        );
    }

    {
        let rt = rt.clone();
        let sock = socket.clone();
        engine.register_fn(
            "query",
            move |name: &str| -> Result<Dynamic, Box<rhai::EvalAltResult>> {
                let q = match name {
                    "state" => AppQuery::State,
                    "preferences" => AppQuery::Preferences,
                    "active_document" => AppQuery::ActiveDocument,
                    "schema" => AppQuery::Schema,
                    "selection_info" => AppQuery::SelectionInfo { doc_id: None },
                    "vector_items" => AppQuery::VectorItems {
                        doc_id: None,
                        layer_id: None,
                    },
                    "history" => AppQuery::History { doc_id: None },
                    "histogram" => AppQuery::Histogram { doc_id: None },
                    other => {
                        return Err(Box::new(rhai::EvalAltResult::ErrorRuntime(
                            format!("unknown query '{other}'").into(),
                            rhai::Position::NONE,
                        )));
                    }
                };
                let v =
                    send_ipc_blocking(&rt, &sock, IpcRequest::Query { query: q }).map_err(|e| {
                        Box::new(rhai::EvalAltResult::ErrorRuntime(
                            e.into(),
                            rhai::Position::NONE,
                        ))
                    })?;
                Ok(json_to_dynamic(&v))
            },
        );
    }

    {
        let rt = rt.clone();
        let sock = socket.clone();
        engine.register_fn(
            "sample_pixel",
            move |x: i64, y: i64| -> Result<Dynamic, Box<rhai::EvalAltResult>> {
                let q = AppQuery::SamplePixel {
                    doc_id: None,
                    x: x.max(0) as u32,
                    y: y.max(0) as u32,
                    merged: true,
                };
                let v =
                    send_ipc_blocking(&rt, &sock, IpcRequest::Query { query: q }).map_err(|e| {
                        Box::new(rhai::EvalAltResult::ErrorRuntime(
                            e.into(),
                            rhai::Position::NONE,
                        ))
                    })?;
                Ok(json_to_dynamic(&v))
            },
        );
    }

    {
        let rt = rt.clone();
        let sock = socket.clone();
        engine.register_fn(
            "dispatch",
            move |cmd_name: &str| -> Result<Dynamic, Box<rhai::EvalAltResult>> {
                let cmd_val = json!({ "cmd": cmd_name });
                let cmd: AppCommand = serde_json::from_value(cmd_val).map_err(|e| {
                    Box::new(rhai::EvalAltResult::ErrorRuntime(
                        e.to_string().into(),
                        rhai::Position::NONE,
                    ))
                })?;
                let req = IpcRequest::Dispatch {
                    envelope: Envelope::new(next_req_id("mcp"), ClientKind::Mcp, cmd),
                };
                let v = send_ipc_blocking(&rt, &sock, req).map_err(|e| {
                    Box::new(rhai::EvalAltResult::ErrorRuntime(
                        e.into(),
                        rhai::Position::NONE,
                    ))
                })?;
                Ok(json_to_dynamic(&v))
            },
        );
    }

    {
        let rt = rt.clone();
        let sock = socket.clone();
        engine.register_fn(
            "dispatch",
            move |cmd_name: &str, args: Map| -> Result<Dynamic, Box<rhai::EvalAltResult>> {
                let mut obj = match dynamic_to_json(Dynamic::from_map(args)) {
                    Value::Object(map) => map,
                    _ => serde_json::Map::new(),
                };
                obj.insert("cmd".to_owned(), Value::String(cmd_name.to_owned()));
                let cmd: AppCommand = serde_json::from_value(Value::Object(obj)).map_err(|e| {
                    Box::new(rhai::EvalAltResult::ErrorRuntime(
                        e.to_string().into(),
                        rhai::Position::NONE,
                    ))
                })?;
                let req = IpcRequest::Dispatch {
                    envelope: Envelope::new(next_req_id("mcp"), ClientKind::Mcp, cmd),
                };
                let v = send_ipc_blocking(&rt, &sock, req).map_err(|e| {
                    Box::new(rhai::EvalAltResult::ErrorRuntime(
                        e.into(),
                        rhai::Position::NONE,
                    ))
                })?;
                Ok(json_to_dynamic(&v))
            },
        );
    }

    {
        let rt = rt.clone();
        let sock = socket.clone();
        engine.register_fn(
            "ui_tree",
            move || -> Result<Dynamic, Box<rhai::EvalAltResult>> {
                let req = IpcRequest::Debug {
                    request: DebugRequest::UiTree { timeout_ms: 3000 },
                };
                let v = send_ipc_blocking(&rt, &sock, req).map_err(|e| {
                    Box::new(rhai::EvalAltResult::ErrorRuntime(
                        e.into(),
                        rhai::Position::NONE,
                    ))
                })?;
                Ok(json_to_dynamic(&v))
            },
        );
    }

    {
        let rt = rt.clone();
        let sock = socket.clone();
        engine.register_fn(
            "resize_window",
            move |w: i64, h: i64| -> Result<Dynamic, Box<rhai::EvalAltResult>> {
                let req = IpcRequest::Debug {
                    request: DebugRequest::ResizeWindow(WindowResizeRequest {
                        request_id: next_req_id("resize"),
                        width: w.max(200) as u32,
                        height: h.max(200) as u32,
                        unit: ResizeUnit::Px,
                        unmaximize: true,
                        allow_below_min: false,
                        timeout_ms: 3000,
                    }),
                };
                let v = send_ipc_blocking(&rt, &sock, req).map_err(|e| {
                    Box::new(rhai::EvalAltResult::ErrorRuntime(
                        e.into(),
                        rhai::Position::NONE,
                    ))
                })?;
                Ok(json_to_dynamic(&v))
            },
        );
    }

    {
        let rt = rt.clone();
        let sock = socket.clone();
        engine.register_fn(
            "window_control",
            move |action: &str| -> Result<Dynamic, Box<rhai::EvalAltResult>> {
                let act = match action {
                    "wake_up" => WindowControlAction::WakeUp,
                    "restore" => WindowControlAction::Restore,
                    "unmaximize" => WindowControlAction::Unmaximize,
                    "maximize" => WindowControlAction::Maximize,
                    "minimize" => WindowControlAction::Minimize,
                    other => {
                        return Err(Box::new(rhai::EvalAltResult::ErrorRuntime(
                            format!("unknown window action '{other}'").into(),
                            rhai::Position::NONE,
                        )));
                    }
                };
                let req = IpcRequest::Debug {
                    request: DebugRequest::WindowControl(WindowControlRequest {
                        request_id: next_req_id("wctl"),
                        action: act,
                        activation_token: None,
                        timeout_ms: 3000,
                    }),
                };
                let v = send_ipc_blocking(&rt, &sock, req).map_err(|e| {
                    Box::new(rhai::EvalAltResult::ErrorRuntime(
                        e.into(),
                        rhai::Position::NONE,
                    ))
                })?;
                Ok(json_to_dynamic(&v))
            },
        );
    }

    {
        let rt = rt.clone();
        let sock = socket.clone();
        engine.register_fn(
            "inspect",
            move || -> Result<Dynamic, Box<rhai::EvalAltResult>> {
                let req = IpcRequest::Debug {
                    request: DebugRequest::Inspect,
                };
                let v = send_ipc_blocking(&rt, &sock, req).map_err(|e| {
                    Box::new(rhai::EvalAltResult::ErrorRuntime(
                        e.into(),
                        rhai::Position::NONE,
                    ))
                })?;
                Ok(json_to_dynamic(&v))
            },
        );
    }

    {
        let rt = rt.clone();
        let sock = socket.clone();
        engine.register_fn(
            "gui_action",
            move |target_id: &str, action: &str| -> Result<Dynamic, Box<rhai::EvalAltResult>> {
                let req = IpcRequest::Debug {
                    request: DebugRequest::GuiAction(GuiActionRequest {
                        request_id: next_req_id("act"),
                        target_id: target_id.to_owned(),
                        action: action.to_owned(),
                        timeout_ms: 3000,
                    }),
                };
                let v = send_ipc_blocking(&rt, &sock, req).map_err(|e| {
                    Box::new(rhai::EvalAltResult::ErrorRuntime(
                        e.into(),
                        rhai::Position::NONE,
                    ))
                })?;
                Ok(json_to_dynamic(&v))
            },
        );
    }

    {
        let log_dir_c = log_dir.clone();
        engine.register_fn(
            "logs",
            move |last: i64| -> Result<Dynamic, Box<rhai::EvalAltResult>> {
                let limit = last.clamp(1, 500) as usize;
                let entries =
                    read_log_entries(&log_dir_c, APP_SLUG, Some(limit), None).unwrap_or_default();
                Ok(json_to_dynamic(&Value::Array(entries)))
            },
        );
    }

    engine.register_fn("sleep_ms", |ms: i64| {
        let clamped = ms.clamp(0, 5_000) as u64;
        std::thread::sleep(Duration::from_millis(clamped));
    });

    let mut scope = Scope::new();
    let res = engine
        .eval_with_scope::<Dynamic>(&mut scope, code)
        .map_err(|e| e.to_string())?;
    Ok(dynamic_to_json(res))
}

fn search_schema(query: Option<&str>) -> Value {
    let schema = protocol_schema_json();
    let Some(q) = query
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| !s.is_empty())
    else {
        return schema;
    };
    let text = serde_json::to_string_pretty(&schema).unwrap_or_default();
    let matched_lines: Vec<&str> = text
        .lines()
        .filter(|line| line.to_ascii_lowercase().contains(&q))
        .take(80)
        .collect();
    json!({
        "query": q,
        "matched_lines": matched_lines,
        "hint": "Call painter_search without query for full JSON schema."
    })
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

    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .expect("tokio runtime");

    let cfg = McpServerConfig {
        server_name: "photon-painter-mcp".to_owned(),
        server_version: env!("CARGO_PKG_VERSION").to_owned(),
    };
    let tools = code_mode_tools();
    let handle = rt.handle().clone();
    let socket_path = paths.socket_path.clone();
    let log_dir = paths.log_dir.clone();

    let res = rt.block_on(serve_mcp_stdio(cfg, tools, move |tool_name, args| {
        let rt_h = handle.clone();
        let sock = socket_path.clone();
        let ldir = log_dir.clone();
        async move {
            match tool_name.as_str() {
                "painter_search" => {
                    let q = args.get("query").and_then(Value::as_str);
                    let out = search_schema(q);
                    mcp_text_result(
                        serde_json::to_string_pretty(&out).unwrap_or_default(),
                        false,
                    )
                }
                "painter_execute" => {
                    let code = args.get("code").and_then(Value::as_str).unwrap_or("");
                    match execute_rhai(rt_h, sock, ldir, code) {
                        Ok(val) => mcp_text_result(
                            serde_json::to_string_pretty(&val).unwrap_or_default(),
                            false,
                        ),
                        Err(err) => mcp_text_result(err, true),
                    }
                }
                "painter_screenshot" => {
                    let req = IpcRequest::Debug {
                        request: DebugRequest::Screenshot(ScreenshotRequest {
                            request_id: next_req_id("shot"),
                            target_window: None,
                            min_revision: None,
                            min_generation: None,
                            timeout_ms: 5000,
                        }),
                    };
                    match send_ipc_blocking(&rt_h, &sock, req) {
                        Ok(val) => mcp_text_result(
                            serde_json::to_string_pretty(&val).unwrap_or_default(),
                            false,
                        ),
                        Err(err) => mcp_text_result(err, true),
                    }
                }
                other => mcp_text_result(format!("unknown MCP tool: {other}"), true),
            }
        }
    }));

    match res {
        Ok(()) => ExitCode::SUCCESS,
        Err(_) => ExitCode::FAILURE,
    }
}
