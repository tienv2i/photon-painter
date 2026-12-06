# Photon Painter — Agent & Contributor Instructions

Before modifying or adding any UI, dialog, toolbar, or engine feature in this repository, you **must** follow:

1. **Architecture & 3-Tier Boundaries**: [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md)
   - Tier 1 (`crates/protocol`, `crates/core`): 0% GUI / `egui` dependencies.
   - Tier 2 (`crates/ui-components`): 0% `painter-core` / `fw-*` dependencies; all reusable widgets and complex modal dialogs belong here (`State + Outcome`).
   - Tier 3 (`crates/gui`): thin shell wiring Tier 1 + Tier 2.

2. **UI Component, Layout & Box Model Standards**: [docs/UI_GUIDELINES.md](docs/UI_GUIDELINES.md)
   - **Clean, Refined & Consistent**: keep surfaces tidy, lightweight, and visually cohesive using theme tokens (`sharp_palette(ctx)` colors, subtle consistent borders `1px`, restrained corner radius/elevation defined by Tier 2 theme tokens — avoid arbitrary mismatched rounding or heavy drop shadows) and 100% `PainterIcon` SVG (no Unicode/emoji glyphs).
   - Always use Tier 2 components (`sharp_button`, `sharp_icon_button`, `sharp_dropdown_tipped`, `sharp_scrubber`, `sharp_checkbox`, `sharp_text_input`, `sharp_section_frame`, `sharp_popup_frame`, `sharp_modal_dialog`, `setting_row`, `color_cube_picker`, `gradient_preset_dropdown`). Never fall back to raw `egui::color_edit_button_*`, `ui.button`, `ui.checkbox`, or unpadded `egui::Popup`.
   - Follow the 4 standard layout patterns (Toolbar, Form, Studio 2-Column Editor, Master–Detail Manager), strict `ui.available_width()` width budgeting, explicit `Layout::top_down` inside `horizontal_top` columns, explicit `left_to_right` for multi-widget `setting_row` controls, and `set_clip_rect(inner)` before painting `1px` `Inside` borders so text never collides with or clips borders.
   - **Icon-first, Visual Semantics & Zero Prose Clutter**: keep layouts clean and minimalist; put all usage explanations and shortcuts in `.on_hover_text(...)` tooltips; never place `PainterIcon::Lock` next to an editable input (attach it only to locked items/disabled buttons); never put long localized strings into tiny fixed-width buttons.
   - Protect Built-in presets/resources as strictly **Read-only** (`PainterIcon::Lock`, disable `Update`/`Rename`/`Delete`, allow only `Use` & `Duplicate`/`Save As`).

3. **Verification**: Always run `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`, and `cargo test --workspace` before finishing.
