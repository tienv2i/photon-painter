//! Crash protection & persistent crash logging (`crash.log`).
//!
//! - Installs a global `std::panic::set_hook` capturing panic message, source location,
//!   thread name, timestamp, app version, and full `std::backtrace::Backtrace::force_capture()`.
//! - Appends every crash entry to `<config_dir>/logs/crash.log` and records the most recent
//!   summary so `PainterGuiApp` can recover via `catch_unwind` without losing open documents.

use std::backtrace::Backtrace;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};

static CRASH_STATE: OnceLock<Arc<Mutex<CrashRecord>>> = OnceLock::new();

#[derive(Debug, Default, Clone)]
pub struct CrashRecord {
    pub log_path: PathBuf,
    pub last_summary: Option<String>,
    pub crash_count: u32,
}

fn state_cell() -> &'static Arc<Mutex<CrashRecord>> {
    CRASH_STATE.get_or_init(|| Arc::new(Mutex::new(CrashRecord::default())))
}

/// Install the global panic hook that logs full backtraces to `<log_dir>/crash.log`.
pub fn install_crash_hook(log_dir: &Path) -> PathBuf {
    let _ = fs::create_dir_all(log_dir);
    let log_path = log_dir.join("crash.log");
    if let Ok(mut guard) = state_cell().lock() {
        guard.log_path = log_path.clone();
    }

    let path_for_hook = log_path.clone();
    std::panic::set_hook(Box::new(move |info| {
        let ts = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let thread = std::thread::current()
            .name()
            .unwrap_or("unnamed")
            .to_owned();
        let location = info
            .location()
            .map(|l| format!("{}:{}:{}", l.file(), l.line(), l.column()))
            .unwrap_or_else(|| "unknown".to_owned());
        let payload = if let Some(s) = info.payload().downcast_ref::<&str>() {
            (*s).to_owned()
        } else if let Some(s) = info.payload().downcast_ref::<String>() {
            s.clone()
        } else {
            "non-string panic payload".to_owned()
        };
        let bt = Backtrace::force_capture();
        let summary = format!("{payload} ({location})");

        let report = format!(
            "============================================================\n\
             Photon Painter v{} — PANIC at unix={ts} thread={thread}\n\
             Location: {location}\n\
             Message : {payload}\n\
             Backtrace:\n\
             {bt}\n",
            env!("CARGO_PKG_VERSION"),
        );

        let _ = append_report(&path_for_hook, &report);
        eprintln!("[photon-painter] PANIC caught: {summary}");
        eprintln!(
            "[photon-painter] Crash log written to: {}",
            path_for_hook.display()
        );

        if let Ok(mut guard) = state_cell().lock() {
            guard.last_summary = Some(summary);
            guard.crash_count = guard.crash_count.saturating_add(1);
        }
    }));

    log_path
}

fn append_report(path: &Path, report: &str) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let mut f = OpenOptions::new().create(true).append(true).open(path)?;
    f.write_all(report.as_bytes())?;
    f.flush()
}

/// Path to the persistent `crash.log` file.
pub fn crash_log_path() -> PathBuf {
    state_cell()
        .lock()
        .map(|g| g.log_path.clone())
        .unwrap_or_default()
}

/// Most recent panic summary captured by the panic hook.
pub fn last_crash_summary() -> Option<String> {
    state_cell()
        .lock()
        .ok()
        .and_then(|g| g.last_summary.clone())
}

/// Read the tail of `crash.log` (up to `max_bytes`) for display in the in-app Crash Log viewer.
pub fn read_crash_log_tail(max_bytes: usize) -> String {
    let path = crash_log_path();
    if path.as_os_str().is_empty() {
        return String::new();
    }
    match fs::read_to_string(&path) {
        Ok(content) => {
            if content.len() <= max_bytes {
                content
            } else {
                let start = content.len() - max_bytes;
                let safe_start = content.ceil_char_boundary(start);
                format!("… (truncated)\n{}", &content[safe_start..])
            }
        }
        Err(_) => String::new(),
    }
}

/// Clear `crash.log` on disk.
pub fn clear_crash_log() {
    let path = crash_log_path();
    if !path.as_os_str().is_empty() {
        let _ = fs::write(&path, "");
    }
}
