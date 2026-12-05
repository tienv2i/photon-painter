//! Non-blocking OS Screen Color Picker via XDG Desktop Portal (`org.freedesktop.portal.Screenshot.PickColor`),
//! matching Patchy's `portal_color_pick.cpp` across GNOME Wayland, KDE Plasma Wayland, Hyprland, and X11.

use std::process::Command;
use std::sync::mpsc::{self, Receiver};

use egui::Context;

/// Result of an asynchronous screen color pick.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ScreenColorPickResult {
    pub rgb: Option<[u8; 3]>,
    pub for_background: bool,
}

/// Non-blocking handle for an in-flight OS screen color pick request.
#[derive(Default)]
pub struct PendingScreenColorPick {
    rx: Option<Receiver<ScreenColorPickResult>>,
}

impl PendingScreenColorPick {
    pub fn new() -> Self {
        Self { rx: None }
    }

    pub fn is_busy(&self) -> bool {
        self.rx.is_some()
    }

    /// Launch the OS screen eyedropper on a background thread and wake `ctx` when done.
    pub fn trigger(&mut self, ctx: &Context, for_background: bool) {
        if self.rx.is_some() {
            return;
        }
        let (tx, rx) = mpsc::channel();
        self.rx = Some(rx);
        let ctx_clone = ctx.clone();
        std::thread::spawn(move || {
            let rgb = pick_screen_color_blocking();
            let _ = tx.send(ScreenColorPickResult {
                rgb,
                for_background,
            });
            ctx_clone.request_repaint();
        });
    }

    /// Poll for completion without blocking the UI thread.
    pub fn poll(&mut self) -> Option<ScreenColorPickResult> {
        let rx = self.rx.as_ref()?;
        match rx.try_recv() {
            Ok(res) => {
                self.rx = None;
                Some(res)
            }
            Err(mpsc::TryRecvError::Empty) => None,
            Err(mpsc::TryRecvError::Disconnected) => {
                self.rx = None;
                None
            }
        }
    }
}

/// Call `org.freedesktop.portal.Screenshot.PickColor` via GLib/Gio D-Bus (matching Patchy's portal flow),
/// with fallback to `hyprpicker` / `kdialog` on minimal setups.
fn pick_screen_color_blocking() -> Option<[u8; 3]> {
    if let Some(rgb) = pick_via_xdg_portal_gio() {
        return Some(rgb);
    }
    if let Some(rgb) = pick_via_hyprpicker() {
        return Some(rgb);
    }
    None
}

fn pick_via_xdg_portal_gio() -> Option<[u8; 3]> {
    const SCRIPT: &str = r#"
import random, sys
from gi.repository import Gio, GLib

bus = Gio.bus_get_sync(Gio.BusType.SESSION, None)
token = f"photon_pick_{random.randint(100000, 999999)}"
sender = bus.get_unique_name().lstrip(":").replace(".", "_")
req_path = f"/org/freedesktop/portal/desktop/request/{sender}/{token}"
loop = GLib.MainLoop()
result = [None]

def on_response(_conn, _sender, _path, _iface, _signal, params):
    code, vardict = params.unpack()
    if code == 0 and "color" in vardict:
        r, g, b = vardict["color"]
        ri = max(0, min(255, round(float(r) * 255.0)))
        gi = max(0, min(255, round(float(g) * 255.0)))
        bi = max(0, min(255, round(float(b) * 255.0)))
        result[0] = f"{ri},{gi},{bi}"
    loop.quit()

sub_id = bus.signal_subscribe(
    "org.freedesktop.portal.Desktop",
    "org.freedesktop.portal.Request",
    "Response",
    req_path,
    None,
    Gio.DBusSignalFlags.NONE,
    on_response,
)
try:
    bus.call_sync(
        "org.freedesktop.portal.Desktop",
        "/org/freedesktop/portal/desktop",
        "org.freedesktop.portal.Screenshot",
        "PickColor",
        GLib.Variant("(sa{sv})", ("", {"handle_token": GLib.Variant("s", token)})),
        None,
        Gio.DBusCallFlags.NONE,
        -1,
        None,
    )
    GLib.timeout_add_seconds(60, lambda: (loop.quit(), False)[1])
    loop.run()
finally:
    bus.signal_unsubscribe(sub_id)

if result[0]:
    print(result[0], flush=True)
"#;

    let output = Command::new("python3")
        .arg("-c")
        .arg(SCRIPT)
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let text = String::from_utf8(output.stdout).ok()?;
    parse_rgb_csv(text.trim())
}

fn pick_via_hyprpicker() -> Option<[u8; 3]> {
    let output = Command::new("hyprpicker")
        .args(["-n", "-f", "hex"])
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let text = String::from_utf8(output.stdout).ok()?;
    let hex = text.trim().trim_start_matches('#');
    if hex.len() != 6 {
        return None;
    }
    let r = u8::from_str_radix(&hex[0..2], 16).ok()?;
    let g = u8::from_str_radix(&hex[2..4], 16).ok()?;
    let b = u8::from_str_radix(&hex[4..6], 16).ok()?;
    Some([r, g, b])
}

fn parse_rgb_csv(s: &str) -> Option<[u8; 3]> {
    let mut parts = s.split(',');
    let r: u8 = parts.next()?.trim().parse().ok()?;
    let g: u8 = parts.next()?.trim().parse().ok()?;
    let b: u8 = parts.next()?.trim().parse().ok()?;
    Some([r, g, b])
}
