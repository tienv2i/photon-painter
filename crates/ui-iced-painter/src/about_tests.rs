//! Exercise the About projection from a real painter session without a window.
use photon_painter_engine::{CommandInvocation, Session, UiState};
use photon_painter_ui_kit::DialogViewModel;
use serde_json::json;

#[test]
fn about_has_localized_credits_and_the_workspace_version() -> Result<(), Box<dyn std::error::Error>> {
    let mut session = Session::painter();
    session.execute(CommandInvocation::new("painter.dialog.about", json!({})))?;
    for (locale, title, credit, description) in
        [("en", "About", "Inspired by", "Digital painting"), ("vi", "Giới thiệu", "Lấy cảm hứng từ", "Vẽ kỹ thuật số")]
    {
        session.execute(CommandInvocation::new("ui.locale.set", json!({"locale":locale})))?;
        let model = DialogViewModel::from_active(session.slot::<UiState>()?).ok_or("missing dialog")?;
        assert_eq!(model.title, title);
        let about = model.about.ok_or("missing product details")?;
        assert_eq!(about.name, "Photon Painter");
        assert_eq!(about.version, env!("CARGO_PKG_VERSION"));
        assert!(about.description.contains(description));
        assert!(about.details.iter().any(|(key, value)| key == credit && value == "PhotoCraft & Krita"));
        assert!(about.details.iter().any(|(_, value)| value == env!("CARGO_PKG_LICENSE")));
        assert!(about.details.iter().all(|(key, _)| !key.is_empty() && !key.starts_with("painter.")));
    }
    session.execute(CommandInvocation::new("ui.dialog.confirm", json!({})))?;
    assert!(session.slot::<UiState>()?.dialogs.is_empty());
    Ok(())
}
