//! Standalone Photon Viewer desktop application.
use std::time::Instant;
fn main() -> Result<(), Box<dyn std::error::Error>> {
    photon_painter_ui_iced_painter::run_viewer_gui(Instant::now())?;
    Ok(())
}
