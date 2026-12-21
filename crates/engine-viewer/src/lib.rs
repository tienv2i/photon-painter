//! Viewer-specific commands and translations. No painter slots are installed.
use photon_painter_engine_core::{
    CommandInvocation, Result, Session,
    registry::{CommandSpec, Install, always_enabled},
};
use photon_painter_engine_ui::UiState;
use serde_json::{Value, json};

pub fn register(install: &mut Install) {
    install.add_init(|s| {
        let ui = s.slot_mut::<UiState>()?;
        ui.i18n.insert_batch(&[
            ("viewer.app", "Photon Viewer", "Photon Viewer"),
            ("viewer.ready", "Ready", "Sẵn sàng"),
            ("viewer.menu", "Main menu", "Menu chính"),
            ("viewer.about", "About Photon Viewer", "Giới thiệu Photon Viewer"),
            ("viewer.version", "Version", "Phiên bản"),
            ("viewer.dark", "Dark theme", "Giao diện tối"),
            ("viewer.light", "Light theme", "Giao diện sáng"),
            ("viewer.locale", "Tiếng Việt", "English"),
            ("viewer.quit", "Quit", "Thoát"),
        ]);
        ui.active_view = "viewer".into();
        Ok(())
    });
    install.add_table(("viewer", || {
        vec![
            CommandSpec {
                id: "viewer.app.info",
                label: "Viewer information",
                summary: "Get Photon Viewer version and empty workspace status",
                params_schema: json!({"type":"object","additionalProperties":false}),
                enabled: always_enabled,
                run: |s, _| {
                    Ok(json!({"version":env!("CARGO_PKG_VERSION"),"status":s.slot::<UiState>()?.tr("viewer.ready")}))
                },
                journal: false,
                undoable: false,
            },
            CommandSpec {
                id: "viewer.dialog.about",
                label: "About Photon Viewer",
                summary: "Open the Viewer version dialog",
                params_schema: json!({"type":"object","additionalProperties":false}),
                enabled: always_enabled,
                run: about,
                journal: true,
                undoable: false,
            },
        ]
    }));
}

fn about(s: &mut Session, _: &Value) -> Result<Value> {
    let out=s.execute(CommandInvocation::new("ui.dialog.open",json!({
        "kind":"viewer.about","title_key":"viewer.about","title":"Photon Viewer","confirm_command":"ui.dialog.cancel",
        "fields":{"version":env!("CARGO_PKG_VERSION")},
        "field_specs":[{"key":"version","label":"Version","label_key":"viewer.version","kind":{"kind":"info"},"disabled":false}]
    })))?;
    Ok(out.data)
}
