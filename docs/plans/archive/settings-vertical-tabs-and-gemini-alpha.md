# Vertical-Tab Settings, New Preferences & Gemini Alpha Transparency

## Goal
1. Upgrade the shared `Settings` modal dialog to a vertical-tab layout (`tab_placement: "left"`) with comfortable width, active-tab accent indicator, compact fallback on narrow windows, and accurate `params_schema`.
2. Add grounded, persisted user settings across `Canvas / Display`, `Performance`, `AI & Models`, and `Debug` (plus `show_status_bar` parity and `shortcut.*` schema).
3. Upgrade Gemini Dewatermark with exact Porter-Duff reverse alpha un-blending, alpha-aware detection, AI Studio checkerboard transparency previews, and CLI/MCP schema parity.

## Waves
- **Wave 1 (`L0`/`L1`/`L4`/`L5`)**:
  - `engine-core`: `Session::max_history()` / `Session::set_max_history(usize)`.
  - `engine-ui`: `CheckerboardStyle`, `CheckerboardSize`, `AiWarmupSetting`, `preferred_width` on `DialogState`, new fields on `AppSettings`/`UiState`, vertical-tab `settings.open` schema with tabs `General`, `Appearance`, `Canvas`, `Performance`, `AI`, `Shortcuts`, `Debug`, fixed `params_schema`, En+Vi i18n.
  - `ui-kit`: `DialogViewModel::preferred_width` and balanced `left_tab_width`.
  - `ui-iced-kit`: active left accent bar in `dialog_navigation::side`, honor `preferred_width` in `dialog_model_overlay`, shared checkerboard helper.
- **Wave 2 (`L2`/`L6`)**:
  - Wire `max_history_steps`, `autosave_enabled`, `autosave_interval_secs`, `checkerboard_style`/`checkerboard_size`, canvas defaults (`rulers`, `grid`, `pixel_grid`, `snap`), and `ai_warmup_policy` sync into `engine-painter` and `ui-iced-painter`.
- **Wave 3 (`L2`/`L6`)**:
  - `gemini_dewatermark.rs`: `GeminiAlphaMode` (`Uncomposite`, `RgbOnly`, `SkipTransparent`), exact reverse Porter-Duff alpha un-blending, alpha-aware detector, `ai_tools/gemini.rs` controls, i18n, and `painter.ai.geminiDewatermark` schema parity.
  - `studio_dialog_cache.rs` + `ai_studio_dialog.rs`: render transparent previews over configured checkerboard.

## Verification
- Unit tests for every new option, vertical-tab sizing/fallback, reverse Porter-Duff math, transparent PNG detection, and schema validation.
- Pass `cargo xtask ci` after each wave and commit atomically.
