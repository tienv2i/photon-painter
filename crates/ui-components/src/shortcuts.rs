//! Centralized Shortcut Registry (Single Source of Truth) supporting **Photoshop** (default)
//! and **Krita** presets, shared across the GUI key handler, Menu Bar labels, Tooltips, and the
//! `Keyboard Shortcuts (F1)` dialog.

use egui::{Context, InputState, Key};

use crate::dialog::SharpDialogState;
use crate::i18n::Strings;

/// User-selectable keyboard shortcut preset.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum UiShortcutPreset {
    #[default]
    Photoshop,
    Krita,
}

impl UiShortcutPreset {
    pub const ALL: [Self; 2] = [Self::Photoshop, Self::Krita];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Photoshop => "Photoshop",
            Self::Krita => "Krita",
        }
    }
}

/// Active input context used to scope shortcuts cleanly and prevent cross-mode collisions.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ShortcutContext {
    Global,
    FreeTransform,
    Crop,
    PenDraft,
    TextEdit,
}

/// Canonical actions tracked by the Shortcut Registry.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ShortcutAction {
    // Tools
    ToolMove,
    ToolMarquee,
    ToolLasso,
    ToolMagicWand,
    ToolCrop,
    ToolEyedropper,
    ToolBrush,
    ToolEraser,
    ToolFill,
    ToolGradient,
    ToolClone,
    ToolBlur,
    ToolDodge,
    ToolSelectShape,
    ToolPen,
    ToolText,
    ToolShape,
    ToolHand,
    ToolRotateView,
    ToolZoom,
    // View
    ViewMirror,
    ViewZoom100,
    ViewZoomFit,
    ViewZoomFill,
    ViewRotateLeft,
    ViewRotateReset,
    ViewRotateRight,
    // Layer
    LayerMoveDown,
    LayerMoveUp,
    LayerMergeDown,
    LayerMergeVisible,
    LayerStampVisible,
    LayerSelectBelow,
    LayerSelectAbove,
    // Transform (FreeTransform context)
    TransformModeFree,
    TransformModeSkew,
    TransformModeDistort,
    TransformModePerspective,
    TransformModeWarp,
    TransformFlipH,
    TransformFlipV,
    TransformRotate90Cw,
    // Selection / Edit
    SelectDeselect,
    TransformAgain,
}

/// Single keybinding entry in the registry.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ShortcutBinding {
    pub action: ShortcutAction,
    pub context: ShortcutContext,
    pub label: &'static str,
    pub key: Key,
    pub ctrl: bool,
    pub shift: bool,
    pub alt: bool,
}

const fn bind(
    action: ShortcutAction,
    context: ShortcutContext,
    label: &'static str,
    key: Key,
    ctrl: bool,
    shift: bool,
    alt: bool,
) -> ShortcutBinding {
    ShortcutBinding {
        action,
        context,
        label,
        key,
        ctrl,
        shift,
        alt,
    }
}

const PHOTOSHOP_BINDINGS: &[ShortcutBinding] = &[
    // Global tools
    bind(
        ShortcutAction::ToolMove,
        ShortcutContext::Global,
        "V",
        Key::V,
        false,
        false,
        false,
    ),
    bind(
        ShortcutAction::ToolMarquee,
        ShortcutContext::Global,
        "M",
        Key::M,
        false,
        false,
        false,
    ),
    bind(
        ShortcutAction::ToolLasso,
        ShortcutContext::Global,
        "L",
        Key::L,
        false,
        false,
        false,
    ),
    bind(
        ShortcutAction::ToolMagicWand,
        ShortcutContext::Global,
        "W",
        Key::W,
        false,
        false,
        false,
    ),
    bind(
        ShortcutAction::ToolCrop,
        ShortcutContext::Global,
        "C",
        Key::C,
        false,
        false,
        false,
    ),
    bind(
        ShortcutAction::ToolEyedropper,
        ShortcutContext::Global,
        "I",
        Key::I,
        false,
        false,
        false,
    ),
    bind(
        ShortcutAction::ToolBrush,
        ShortcutContext::Global,
        "B",
        Key::B,
        false,
        false,
        false,
    ),
    bind(
        ShortcutAction::ToolEraser,
        ShortcutContext::Global,
        "E",
        Key::E,
        false,
        false,
        false,
    ),
    bind(
        ShortcutAction::ToolFill,
        ShortcutContext::Global,
        "G",
        Key::G,
        false,
        false,
        false,
    ),
    bind(
        ShortcutAction::ToolGradient,
        ShortcutContext::Global,
        "Shift+G",
        Key::G,
        false,
        true,
        false,
    ),
    bind(
        ShortcutAction::ToolClone,
        ShortcutContext::Global,
        "S",
        Key::S,
        false,
        false,
        false,
    ),
    bind(
        ShortcutAction::ToolBlur,
        ShortcutContext::Global,
        "Shift+R",
        Key::R,
        false,
        true,
        false,
    ),
    bind(
        ShortcutAction::ToolDodge,
        ShortcutContext::Global,
        "O",
        Key::O,
        false,
        false,
        false,
    ),
    bind(
        ShortcutAction::ToolSelectShape,
        ShortcutContext::Global,
        "A",
        Key::A,
        false,
        false,
        false,
    ),
    bind(
        ShortcutAction::ToolPen,
        ShortcutContext::Global,
        "P",
        Key::P,
        false,
        false,
        false,
    ),
    bind(
        ShortcutAction::ToolText,
        ShortcutContext::Global,
        "T",
        Key::T,
        false,
        false,
        false,
    ),
    bind(
        ShortcutAction::ToolShape,
        ShortcutContext::Global,
        "U",
        Key::U,
        false,
        false,
        false,
    ),
    bind(
        ShortcutAction::ToolHand,
        ShortcutContext::Global,
        "H",
        Key::H,
        false,
        false,
        false,
    ),
    bind(
        ShortcutAction::ToolRotateView,
        ShortcutContext::Global,
        "R",
        Key::R,
        false,
        false,
        false,
    ),
    bind(
        ShortcutAction::ToolZoom,
        ShortcutContext::Global,
        "Z",
        Key::Z,
        false,
        false,
        false,
    ),
    // View (no collision with M = Marquee or 1..5 Transform modes)
    bind(
        ShortcutAction::ViewMirror,
        ShortcutContext::Global,
        "Shift+M",
        Key::M,
        false,
        true,
        false,
    ),
    bind(
        ShortcutAction::ViewZoom100,
        ShortcutContext::Global,
        "Ctrl+1",
        Key::Num1,
        true,
        false,
        false,
    ),
    bind(
        ShortcutAction::ViewZoomFit,
        ShortcutContext::Global,
        "Ctrl+0",
        Key::Num0,
        true,
        false,
        false,
    ),
    bind(
        ShortcutAction::ViewZoomFill,
        ShortcutContext::Global,
        "Ctrl+Alt+0",
        Key::Num0,
        true,
        false,
        true,
    ),
    bind(
        ShortcutAction::ViewRotateLeft,
        ShortcutContext::Global,
        "Shift+4",
        Key::Num4,
        false,
        true,
        false,
    ),
    bind(
        ShortcutAction::ViewRotateReset,
        ShortcutContext::Global,
        "Shift+5",
        Key::Num5,
        false,
        true,
        false,
    ),
    bind(
        ShortcutAction::ViewRotateRight,
        ShortcutContext::Global,
        "Shift+6",
        Key::Num6,
        false,
        true,
        false,
    ),
    // Layer
    bind(
        ShortcutAction::LayerMoveDown,
        ShortcutContext::Global,
        "Ctrl+[",
        Key::OpenBracket,
        true,
        false,
        false,
    ),
    bind(
        ShortcutAction::LayerMoveUp,
        ShortcutContext::Global,
        "Ctrl+]",
        Key::CloseBracket,
        true,
        false,
        false,
    ),
    bind(
        ShortcutAction::LayerMergeDown,
        ShortcutContext::Global,
        "Ctrl+E",
        Key::E,
        true,
        false,
        false,
    ),
    bind(
        ShortcutAction::LayerMergeVisible,
        ShortcutContext::Global,
        "Ctrl+Shift+E",
        Key::E,
        true,
        true,
        false,
    ),
    bind(
        ShortcutAction::LayerStampVisible,
        ShortcutContext::Global,
        "Ctrl+Alt+E",
        Key::E,
        true,
        false,
        true,
    ),
    bind(
        ShortcutAction::LayerSelectBelow,
        ShortcutContext::Global,
        "Alt+[",
        Key::OpenBracket,
        false,
        false,
        true,
    ),
    bind(
        ShortcutAction::LayerSelectAbove,
        ShortcutContext::Global,
        "Alt+]",
        Key::CloseBracket,
        false,
        false,
        true,
    ),
    // Selection / Edit
    bind(
        ShortcutAction::SelectDeselect,
        ShortcutContext::Global,
        "Ctrl+D",
        Key::D,
        true,
        false,
        false,
    ),
    bind(
        ShortcutAction::TransformAgain,
        ShortcutContext::Global,
        "Ctrl+Shift+T",
        Key::T,
        true,
        true,
        false,
    ),
    // FreeTransform-scoped keys
    bind(
        ShortcutAction::TransformModeFree,
        ShortcutContext::FreeTransform,
        "1",
        Key::Num1,
        false,
        false,
        false,
    ),
    bind(
        ShortcutAction::TransformModeSkew,
        ShortcutContext::FreeTransform,
        "2",
        Key::Num2,
        false,
        false,
        false,
    ),
    bind(
        ShortcutAction::TransformModeDistort,
        ShortcutContext::FreeTransform,
        "3",
        Key::Num3,
        false,
        false,
        false,
    ),
    bind(
        ShortcutAction::TransformModePerspective,
        ShortcutContext::FreeTransform,
        "4",
        Key::Num4,
        false,
        false,
        false,
    ),
    bind(
        ShortcutAction::TransformModeWarp,
        ShortcutContext::FreeTransform,
        "5",
        Key::Num5,
        false,
        false,
        false,
    ),
    bind(
        ShortcutAction::TransformFlipH,
        ShortcutContext::FreeTransform,
        "Alt+H",
        Key::H,
        false,
        false,
        true,
    ),
    bind(
        ShortcutAction::TransformFlipV,
        ShortcutContext::FreeTransform,
        "Alt+V",
        Key::V,
        false,
        false,
        true,
    ),
    bind(
        ShortcutAction::TransformRotate90Cw,
        ShortcutContext::FreeTransform,
        "Alt+R",
        Key::R,
        false,
        false,
        true,
    ),
];

const KRITA_BINDINGS: &[ShortcutBinding] = &[
    // Global tools
    bind(
        ShortcutAction::ToolMove,
        ShortcutContext::Global,
        "V",
        Key::V,
        false,
        false,
        false,
    ),
    bind(
        ShortcutAction::ToolMarquee,
        ShortcutContext::Global,
        "Shift+M",
        Key::M,
        false,
        true,
        false,
    ),
    bind(
        ShortcutAction::ToolLasso,
        ShortcutContext::Global,
        "L",
        Key::L,
        false,
        false,
        false,
    ),
    bind(
        ShortcutAction::ToolMagicWand,
        ShortcutContext::Global,
        "W",
        Key::W,
        false,
        false,
        false,
    ),
    bind(
        ShortcutAction::ToolCrop,
        ShortcutContext::Global,
        "C",
        Key::C,
        false,
        false,
        false,
    ),
    bind(
        ShortcutAction::ToolEyedropper,
        ShortcutContext::Global,
        "I",
        Key::I,
        false,
        false,
        false,
    ),
    bind(
        ShortcutAction::ToolBrush,
        ShortcutContext::Global,
        "B",
        Key::B,
        false,
        false,
        false,
    ),
    bind(
        ShortcutAction::ToolEraser,
        ShortcutContext::Global,
        "E",
        Key::E,
        false,
        false,
        false,
    ),
    bind(
        ShortcutAction::ToolFill,
        ShortcutContext::Global,
        "G",
        Key::G,
        false,
        false,
        false,
    ),
    bind(
        ShortcutAction::ToolGradient,
        ShortcutContext::Global,
        "Shift+G",
        Key::G,
        false,
        true,
        false,
    ),
    bind(
        ShortcutAction::ToolClone,
        ShortcutContext::Global,
        "S",
        Key::S,
        false,
        false,
        false,
    ),
    bind(
        ShortcutAction::ToolBlur,
        ShortcutContext::Global,
        "Shift+R",
        Key::R,
        false,
        true,
        false,
    ),
    bind(
        ShortcutAction::ToolDodge,
        ShortcutContext::Global,
        "O",
        Key::O,
        false,
        false,
        false,
    ),
    bind(
        ShortcutAction::ToolSelectShape,
        ShortcutContext::Global,
        "A",
        Key::A,
        false,
        false,
        false,
    ),
    bind(
        ShortcutAction::ToolPen,
        ShortcutContext::Global,
        "P",
        Key::P,
        false,
        false,
        false,
    ),
    bind(
        ShortcutAction::ToolText,
        ShortcutContext::Global,
        "T",
        Key::T,
        false,
        false,
        false,
    ),
    bind(
        ShortcutAction::ToolShape,
        ShortcutContext::Global,
        "U",
        Key::U,
        false,
        false,
        false,
    ),
    bind(
        ShortcutAction::ToolHand,
        ShortcutContext::Global,
        "H",
        Key::H,
        false,
        false,
        false,
    ),
    bind(
        ShortcutAction::ToolRotateView,
        ShortcutContext::Global,
        "R",
        Key::R,
        false,
        false,
        false,
    ),
    bind(
        ShortcutAction::ToolZoom,
        ShortcutContext::Global,
        "Z",
        Key::Z,
        false,
        false,
        false,
    ),
    // Krita single-key canvas view nav
    bind(
        ShortcutAction::ViewMirror,
        ShortcutContext::Global,
        "M",
        Key::M,
        false,
        false,
        false,
    ),
    bind(
        ShortcutAction::ViewZoom100,
        ShortcutContext::Global,
        "1",
        Key::Num1,
        false,
        false,
        false,
    ),
    bind(
        ShortcutAction::ViewZoomFit,
        ShortcutContext::Global,
        "2",
        Key::Num2,
        false,
        false,
        false,
    ),
    bind(
        ShortcutAction::ViewZoomFill,
        ShortcutContext::Global,
        "3",
        Key::Num3,
        false,
        false,
        false,
    ),
    bind(
        ShortcutAction::ViewRotateLeft,
        ShortcutContext::Global,
        "4",
        Key::Num4,
        false,
        false,
        false,
    ),
    bind(
        ShortcutAction::ViewRotateReset,
        ShortcutContext::Global,
        "5",
        Key::Num5,
        false,
        false,
        false,
    ),
    bind(
        ShortcutAction::ViewRotateRight,
        ShortcutContext::Global,
        "6",
        Key::Num6,
        false,
        false,
        false,
    ),
    // Layer
    bind(
        ShortcutAction::LayerMoveDown,
        ShortcutContext::Global,
        "Ctrl+[",
        Key::OpenBracket,
        true,
        false,
        false,
    ),
    bind(
        ShortcutAction::LayerMoveUp,
        ShortcutContext::Global,
        "Ctrl+]",
        Key::CloseBracket,
        true,
        false,
        false,
    ),
    bind(
        ShortcutAction::LayerMergeDown,
        ShortcutContext::Global,
        "Ctrl+E",
        Key::E,
        true,
        false,
        false,
    ),
    bind(
        ShortcutAction::LayerMergeVisible,
        ShortcutContext::Global,
        "Ctrl+Shift+E",
        Key::E,
        true,
        true,
        false,
    ),
    bind(
        ShortcutAction::LayerStampVisible,
        ShortcutContext::Global,
        "Ctrl+Alt+E",
        Key::E,
        true,
        false,
        true,
    ),
    bind(
        ShortcutAction::LayerSelectBelow,
        ShortcutContext::Global,
        "Alt+[",
        Key::OpenBracket,
        false,
        false,
        true,
    ),
    bind(
        ShortcutAction::LayerSelectAbove,
        ShortcutContext::Global,
        "Alt+]",
        Key::CloseBracket,
        false,
        false,
        true,
    ),
    // Selection / Edit
    bind(
        ShortcutAction::SelectDeselect,
        ShortcutContext::Global,
        "Ctrl+D",
        Key::D,
        true,
        false,
        false,
    ),
    bind(
        ShortcutAction::TransformAgain,
        ShortcutContext::Global,
        "Ctrl+Shift+T",
        Key::T,
        true,
        true,
        false,
    ),
    // FreeTransform-scoped keys (separate context from Global 1..6!)
    bind(
        ShortcutAction::TransformModeFree,
        ShortcutContext::FreeTransform,
        "1",
        Key::Num1,
        false,
        false,
        false,
    ),
    bind(
        ShortcutAction::TransformModeSkew,
        ShortcutContext::FreeTransform,
        "2",
        Key::Num2,
        false,
        false,
        false,
    ),
    bind(
        ShortcutAction::TransformModeDistort,
        ShortcutContext::FreeTransform,
        "3",
        Key::Num3,
        false,
        false,
        false,
    ),
    bind(
        ShortcutAction::TransformModePerspective,
        ShortcutContext::FreeTransform,
        "4",
        Key::Num4,
        false,
        false,
        false,
    ),
    bind(
        ShortcutAction::TransformModeWarp,
        ShortcutContext::FreeTransform,
        "5",
        Key::Num5,
        false,
        false,
        false,
    ),
    bind(
        ShortcutAction::TransformFlipH,
        ShortcutContext::FreeTransform,
        "Alt+H",
        Key::H,
        false,
        false,
        true,
    ),
    bind(
        ShortcutAction::TransformFlipV,
        ShortcutContext::FreeTransform,
        "Alt+V",
        Key::V,
        false,
        false,
        true,
    ),
    bind(
        ShortcutAction::TransformRotate90Cw,
        ShortcutContext::FreeTransform,
        "Alt+R",
        Key::R,
        false,
        false,
        true,
    ),
];

/// Return the full binding table for `preset`.
pub fn shortcut_table(preset: UiShortcutPreset) -> &'static [ShortcutBinding] {
    match preset {
        UiShortcutPreset::Photoshop => PHOTOSHOP_BINDINGS,
        UiShortcutPreset::Krita => KRITA_BINDINGS,
    }
}

/// Look up the display shortcut label for `action` under `preset`.
pub fn shortcut_label(preset: UiShortcutPreset, action: ShortcutAction) -> &'static str {
    shortcut_table(preset)
        .iter()
        .find(|b| b.action == action)
        .map_or("", |b| b.label)
}

/// Return `true` when `input` matches the exact key + modifier combination for `action` in `context`.
pub fn shortcut_triggered(
    preset: UiShortcutPreset,
    context: ShortcutContext,
    action: ShortcutAction,
    input: &InputState,
) -> bool {
    let ctrl = input.modifiers.ctrl || input.modifiers.command;
    let shift = input.modifiers.shift;
    let alt = input.modifiers.alt;
    shortcut_table(preset).iter().any(|b| {
        b.action == action
            && b.context == context
            && b.ctrl == ctrl
            && b.shift == shift
            && b.alt == alt
            && input.key_pressed(b.key)
    })
}

/// Build the categorized keyboard shortcut reference table for `preset` using localized labels from `s`.
pub fn shortcut_reference_groups(
    preset: UiShortcutPreset,
    s: &Strings,
) -> Vec<(&'static str, Vec<(&'static str, &'static str)>)> {
    let mirror_key = shortcut_label(preset, ShortcutAction::ViewMirror);
    let marquee_key = shortcut_label(preset, ShortcutAction::ToolMarquee);
    let view_rot_label = match preset {
        UiShortcutPreset::Photoshop => "Shift+4 / Shift+5 / Shift+6",
        UiShortcutPreset::Krita => "4 / 5 / 6",
    };
    let view_zoom_label = match preset {
        UiShortcutPreset::Photoshop => "Ctrl+1 / Ctrl+0 / Ctrl+Alt+0",
        UiShortcutPreset::Krita => "1 / 2 / 3 / Ctrl+Alt+0",
    };
    vec![
        (
            s.menu_file,
            vec![
                ("Ctrl+N", s.new_document),
                ("Ctrl+Alt+N", s.menu_new_from_clipboard),
                ("Ctrl+O", s.open_file),
                ("Ctrl+S / Ctrl+Shift+S", s.save),
                ("Ctrl+Shift+E", s.export),
                ("Ctrl+W / Ctrl+Alt+W", s.close_tab),
                ("Ctrl+Q", s.quit),
            ],
        ),
        (
            s.menu_edit,
            vec![
                ("Ctrl+Z / Ctrl+Y", s.undo),
                ("Ctrl+X / Ctrl+C / Ctrl+V", s.menu_paste),
                ("Ctrl+Shift+C", s.menu_copy_merged),
                ("Ctrl+Shift+V", s.menu_paste_into_selection),
                (
                    "Alt+Bksp / Ctrl+Bksp / Shift+F5",
                    "Fill FG / BG / Fill Dialog",
                ),
                ("Ctrl+T", s.menu_free_transform),
                (
                    "1-5 / Alt+H,V,R / Enter / Esc",
                    "Transform Mode / Flip / Commit",
                ),
                ("Del", s.menu_clear),
                ("Ctrl+K", s.preferences),
            ],
        ),
        (
            s.menu_layer,
            vec![
                ("Ctrl+Shift+N", s.new_layer),
                ("Ctrl+J / Ctrl+G", s.menu_duplicate_layer),
                ("Ctrl+E / Ctrl+Alt+E", s.menu_merge_down),
                ("Alt+[ / Alt+]", "Select Layer Below / Above"),
                ("/", s.menu_toggle_alpha_lock),
                ("F2", s.menu_rename_layer),
            ],
        ),
        (
            s.menu_select,
            vec![
                ("Ctrl+A / Ctrl+D", s.sel_select_all),
                ("Ctrl+Shift+D / Ctrl+Shift+I", s.menu_reselect),
                ("Ctrl+Alt+J", s.menu_sel_to_new_layer),
                ("Shift+F6", s.menu_sel_feather),
                ("Ctrl+H / Q", s.menu_sel_show_edges),
                ("Arrows / Shift+Arrows", "Nudge 1px / 10px"),
            ],
        ),
        (
            s.menu_filter,
            vec![
                ("Ctrl+U / Ctrl+L / Ctrl+M", s.menu_hsl),
                ("Ctrl+I / Ctrl+Shift+U", s.menu_invert),
                ("Ctrl+Shift+X", s.menu_liquify),
            ],
        ),
        (
            s.menu_view,
            vec![
                ("+ / - / Ctrl+0 / Ctrl+1", s.zoom_in),
                (view_zoom_label, s.fit_canvas),
                (view_rot_label, s.tool_rotate_view),
                (mirror_key, s.menu_mirror_view),
                ("Ctrl+R / Ctrl+' / Ctrl+;", s.show_rulers),
                ("Ctrl+Shift+; / Ctrl+Alt+;", "Snap / Lock Guides"),
                ("Ctrl+Shift+H", s.show_extras),
                ("Space+Drag / Tab / F11", s.menu_canvas_only),
            ],
        ),
        (
            "Tools",
            vec![
                ("V / L / W / C", s.tool_move),
                (marquee_key, s.tool_marquee_rect),
                ("I / B / E / G / Shift+G", s.tool_brush),
                ("S / Shift+R / O", s.tool_clone),
                ("A / P / T / U", s.tool_select_shape),
                ("H / R / Z", s.tool_hand),
                ("[ / ] / Shift+[ / Shift+]", "Brush Size / Hardness"),
                ("X / D", "Swap / Reset FG & BG Colors"),
            ],
        ),
    ]
}

/// Render the Keyboard Shortcuts reference dialog (`F1`) for `preset`. Returns `true` when closed.
pub fn show_shortcuts_dialog_for_preset(
    ctx: &Context,
    state: &mut SharpDialogState,
    preset: UiShortcutPreset,
    s: &Strings,
) -> bool {
    let owned = shortcut_reference_groups(preset, s);
    let groups: Vec<(&str, &[(&str, &str)])> = owned
        .iter()
        .map(|(title, rows)| (*title, rows.as_slice()))
        .collect();
    crate::studio_dialogs::show_shortcuts_dialog(ctx, state, &groups, s)
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use crate::i18n::UiLocale;

    use super::*;

    #[test]
    fn no_shortcut_conflicts_per_context_in_either_preset() {
        for preset in UiShortcutPreset::ALL {
            let mut seen = HashSet::new();
            for b in shortcut_table(preset) {
                let chord = (b.context, b.key, b.ctrl, b.shift, b.alt);
                assert!(
                    seen.insert(chord),
                    "Duplicate shortcut in preset {preset:?}: {:?} ({})",
                    b.action,
                    b.label
                );
            }
        }
    }

    #[test]
    fn photoshop_and_krita_presets_resolve_m_and_view_keys_cleanly() {
        assert_eq!(
            shortcut_label(UiShortcutPreset::Photoshop, ShortcutAction::ToolMarquee),
            "M"
        );
        assert_eq!(
            shortcut_label(UiShortcutPreset::Photoshop, ShortcutAction::ViewMirror),
            "Shift+M"
        );
        assert_eq!(
            shortcut_label(UiShortcutPreset::Krita, ShortcutAction::ViewMirror),
            "M"
        );
        assert_eq!(
            shortcut_label(UiShortcutPreset::Krita, ShortcutAction::ToolMarquee),
            "Shift+M"
        );
        assert_eq!(
            shortcut_label(UiShortcutPreset::Krita, ShortcutAction::ViewZoom100),
            "1"
        );
        assert_eq!(
            shortcut_label(UiShortcutPreset::Photoshop, ShortcutAction::ViewZoom100),
            "Ctrl+1"
        );
    }

    #[test]
    fn shortcut_reference_groups_cover_all_groups_for_presets_and_locales() {
        for locale in UiLocale::ALL {
            let s = Strings::for_locale(locale);
            let expected_titles = [
                s.menu_file,
                s.menu_edit,
                s.menu_layer,
                s.menu_select,
                s.menu_filter,
                s.menu_view,
                "Tools",
            ];
            for preset in UiShortcutPreset::ALL {
                let groups = shortcut_reference_groups(preset, &s);
                let titles: Vec<&str> = groups.iter().map(|(title, _)| *title).collect();
                assert_eq!(titles, expected_titles);
                for (title, rows) in &groups {
                    assert!(!title.is_empty());
                    assert!(!rows.is_empty());
                    for (key, desc) in rows {
                        assert!(!key.is_empty(), "empty key in group {title}");
                        assert!(!desc.is_empty(), "empty desc in group {title} ({key})");
                    }
                }

                let view_rows = &groups[5].1;
                let tools_rows = &groups[6].1;
                match preset {
                    UiShortcutPreset::Photoshop => {
                        assert_eq!(view_rows[1].0, "Ctrl+1 / Ctrl+0 / Ctrl+Alt+0");
                        assert_eq!(view_rows[2].0, "Shift+4 / Shift+5 / Shift+6");
                        assert_eq!(view_rows[3].0, "Shift+M");
                        assert_eq!(tools_rows[1].0, "M");
                    }
                    UiShortcutPreset::Krita => {
                        assert_eq!(view_rows[1].0, "1 / 2 / 3 / Ctrl+Alt+0");
                        assert_eq!(view_rows[2].0, "4 / 5 / 6");
                        assert_eq!(view_rows[3].0, "M");
                        assert_eq!(tools_rows[1].0, "Shift+M");
                    }
                }
            }
        }
    }

    #[test]
    fn show_shortcuts_dialog_for_preset_renders_cleanly_in_en_and_vi() {
        let ctx = Context::default();
        for locale in UiLocale::ALL {
            let s = Strings::for_locale(locale);
            for preset in UiShortcutPreset::ALL {
                let mut state = SharpDialogState::default();
                let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
                    let closed = show_shortcuts_dialog_for_preset(ui.ctx(), &mut state, preset, &s);
                    assert!(!closed);
                });
                out.textures_delta.clear();
            }
        }
    }
}
