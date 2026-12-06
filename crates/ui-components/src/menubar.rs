//! Pure Tier 2 Connected Menu Bar Component (`MenuBarProps -> Vec<UiIntent>`).
//!
//! 0% `painter-core`, 0% `fw-*`, 0% OS/file-system mutation.

use std::path::PathBuf;

use egui::Ui;

use crate::chrome::{
    QuickBrushPresetItem, menubar_strip, sharp_menu, sharp_menu_item, sharp_menu_item_response,
    sharp_menu_selectable_item, sharp_menu_selectable_item_shortcut, sharp_menu_separator,
    show_quick_brush_popover_contents,
};
use crate::i18n::{Strings, UiLocale};
use crate::intent::{
    UiBlendPathOp, UiDocTransform, UiFilterKind, UiIntent, UiMaskKind, UiOneClickFilter,
    UiPanelKind, UiPathBooleanOp, UiPathMutation, UiPathOrderOp, UiSelectionModifyKind,
    UiThemeChoice, UiTransformMode,
};
use crate::plugin_ui::PluginLabels;
use crate::theme::sharp_palette;

#[derive(Debug, Clone)]
pub struct MenuBarDocItem {
    pub id: u64,
    pub title: String,
    pub active: bool,
}

#[derive(Debug, Clone)]
pub struct MenuBarPluginAction {
    pub plugin_id: String,
    pub action_id: String,
    pub label: String,
    pub group: Option<String>,
    pub enabled: bool,
}

#[derive(Debug, Clone)]
pub struct MenuBarPluginGroup {
    pub plugin_id: String,
    pub plugin_name: String,
    pub actions: Vec<MenuBarPluginAction>,
}

#[derive(Debug, Clone)]
pub struct MenuBarProps<'a> {
    pub has_active_doc: bool,
    pub active_doc_has_disk_path: bool,
    pub active_doc_file_path: Option<&'a str>,
    pub active_doc_import_path: Option<&'a str>,
    pub recent_files: &'a [PathBuf],
    pub documents: &'a [MenuBarDocItem],

    pub can_undo: bool,
    pub can_redo: bool,
    pub has_selection: bool,
    pub has_last_deselected: bool,
    pub can_transform_again: bool,

    pub layer_count: usize,
    pub selected_layer_count: usize,
    pub has_active_layer: bool,
    pub active_layer_visible: bool,
    pub active_layer_locked: bool,
    pub active_layer_alpha_locked: bool,
    pub can_rasterize_layer: bool,
    pub can_crop_layer: bool,
    pub can_rasterize_text: bool,

    pub has_active_path: bool,
    pub has_closed_path_pair: bool,
    pub has_selected_text: bool,

    pub show_selection_edges: bool,
    pub quick_mask: bool,
    pub mirrored_view: bool,
    pub mirror_shortcut: &'a str,
    pub is_fullscreen: bool,
    pub show_extras: bool,
    pub show_rulers: bool,
    pub show_grid: bool,
    pub show_guides: bool,
    pub show_pixel_grid: bool,
    pub snap_enabled: bool,
    pub smart_guides_enabled: bool,
    pub guides_locked: bool,
    pub has_guides: bool,

    pub theme: UiThemeChoice,
    pub locale: UiLocale,
    pub canvas_only_mode: bool,
    pub show_tool_rail: bool,
    pub show_toolbar: bool,
    pub show_right_sidebar: bool,
    pub show_statusbar: bool,
    pub tool_rail_two_columns: bool,
    pub show_panel_titles: bool,

    pub plugin_groups: &'a [MenuBarPluginGroup],
}

/// Render the top Studio Menu Bar as a pure Tier 2 component and collect emitted [`UiIntent`]s.
pub fn render_studio_menubar(ui: &mut Ui, props: &MenuBarProps<'_>, s: &Strings) -> Vec<UiIntent> {
    let mut intents = Vec::new();
    menubar_strip(ui, |ui| {
        render_file_menu(ui, props, s, &mut intents);
        render_edit_menu(ui, props, s, &mut intents);
        render_image_menu(ui, props, s, &mut intents);
        render_layer_menu(ui, props, s, &mut intents);
        render_select_menu(ui, props, s, &mut intents);
        render_path_menu(ui, props, s, &mut intents);
        render_filter_menu(ui, s, &mut intents);
        render_view_menu(ui, props, s, &mut intents);
        render_window_menu(ui, props, s, &mut intents);
        render_plugins_menu(ui, props, &mut intents);
        render_help_menu(ui, s, &mut intents);
    });
    intents
}

fn render_file_menu(ui: &mut Ui, props: &MenuBarProps<'_>, s: &Strings, out: &mut Vec<UiIntent>) {
    sharp_menu(ui, s.menu_file, |ui| {
        if sharp_menu_item(ui, s.new_document, Some("Ctrl+N")) {
            out.push(UiIntent::OpenNewDocumentDialog);
            ui.close();
        }
        if sharp_menu_item(ui, s.menu_new_from_clipboard, Some("Ctrl+Alt+N")) {
            out.push(UiIntent::NewDocumentFromClipboard);
            ui.close();
        }
        if sharp_menu_item(ui, s.open_file, Some("Ctrl+O")) {
            out.push(UiIntent::TriggerOpenFileDialog);
            ui.close();
        }
        ui.add_enabled_ui(props.has_active_doc, |ui| {
            if sharp_menu_item(ui, s.menu_file_place_image, None) {
                out.push(UiIntent::TriggerPlaceImageDialog);
                ui.close();
            }
            if sharp_menu_item(ui, s.menu_file_import_svg, None) {
                out.push(UiIntent::TriggerImportSvgDialog);
                ui.close();
            }
        });
        sharp_menu(ui, s.menu_open_recent, |ui| {
            if props.recent_files.is_empty() {
                ui.add_enabled_ui(false, |ui| {
                    let _ = sharp_menu_item(ui, s.recent_empty, None);
                });
            } else {
                for path in props.recent_files {
                    let name = path
                        .file_name()
                        .unwrap_or(path.as_os_str())
                        .to_string_lossy();
                    if sharp_menu_item_response(ui, &name, None)
                        .on_hover_text(path.to_string_lossy())
                        .clicked()
                    {
                        out.push(UiIntent::OpenRecentFile(path.clone()));
                        ui.close();
                    }
                }
                sharp_menu_separator(ui);
                if sharp_menu_item(ui, s.menu_clear_recent, None) {
                    out.push(UiIntent::ClearRecentFiles);
                    ui.close();
                }
            }
        });
        sharp_menu_separator(ui);
        ui.add_enabled_ui(props.active_doc_has_disk_path, |ui| {
            if sharp_menu_item(ui, s.menu_revert, None) {
                out.push(UiIntent::RevertActiveDocument);
                ui.close();
            }
        });
        let active_id = props.documents.iter().find(|d| d.active).map(|d| d.id);
        if sharp_menu_item(ui, s.close_tab, Some("Ctrl+W")) {
            if let Some(id) = active_id {
                out.push(UiIntent::RequestCloseDocument(id));
            }
            ui.close();
        }
        if sharp_menu_item(ui, s.menu_close_all, Some("Ctrl+Alt+W")) {
            out.push(UiIntent::RequestCloseAllDocuments);
            ui.close();
        }
        sharp_menu_separator(ui);
        if sharp_menu_item(ui, s.save, Some("Ctrl+S")) {
            if props.active_doc_file_path.is_some() {
                out.push(UiIntent::SaveActiveDocument);
            } else if props.has_active_doc {
                out.push(UiIntent::TriggerSaveAsDialog);
            }
            ui.close();
        }
        if sharp_menu_item(ui, s.save_as, Some("Ctrl+Shift+S")) {
            if props.has_active_doc {
                out.push(UiIntent::TriggerSaveAsDialog);
            }
            ui.close();
        }
        if let Some(imp) = props.active_doc_import_path {
            let fname = std::path::Path::new(imp)
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("file");
            let lbl = format!("{} {fname}", s.overwrite_file);
            if sharp_menu_item(ui, &lbl, None) {
                out.push(UiIntent::OverwriteImportedRaster);
                ui.close();
            }
        }
        if sharp_menu_item(ui, s.export, Some("Ctrl+Shift+E")) {
            if props.has_active_doc {
                out.push(UiIntent::TriggerExportDialog);
            }
            ui.close();
        }
        sharp_menu_separator(ui);
        if sharp_menu_item(ui, s.quit, Some("Ctrl+Q")) {
            out.push(UiIntent::RequestQuit);
            ui.close();
        }
    });
}

fn render_edit_menu(ui: &mut Ui, props: &MenuBarProps<'_>, s: &Strings, out: &mut Vec<UiIntent>) {
    sharp_menu(ui, s.menu_edit, |ui| {
        ui.add_enabled_ui(props.can_undo, |ui| {
            if sharp_menu_item(ui, s.undo, Some("Ctrl+Z")) {
                out.push(UiIntent::Undo);
                ui.close();
            }
        });
        ui.add_enabled_ui(props.can_redo, |ui| {
            if sharp_menu_item(ui, s.redo, Some("Ctrl+Y")) {
                out.push(UiIntent::Redo);
                ui.close();
            }
        });
        sharp_menu_separator(ui);
        if sharp_menu_item(ui, s.menu_cut, Some("Ctrl+X")) {
            out.push(UiIntent::Cut);
            ui.close();
        }
        if sharp_menu_item(ui, s.menu_copy, Some("Ctrl+C")) {
            out.push(UiIntent::Copy);
            ui.close();
        }
        if sharp_menu_item(ui, s.menu_copy_merged, Some("Ctrl+Shift+C")) {
            out.push(UiIntent::CopyMerged);
            ui.close();
        }
        if sharp_menu_item(ui, s.menu_paste, Some("Ctrl+V")) {
            out.push(UiIntent::Paste);
            ui.close();
        }
        if sharp_menu_item(ui, s.menu_paste_in_place, Some("Ctrl+Shift+Alt+V")) {
            out.push(UiIntent::PasteInPlace);
            ui.close();
        }
        ui.add_enabled_ui(props.has_selection, |ui| {
            if sharp_menu_item(ui, s.menu_paste_into_selection, Some("Ctrl+Shift+V")) {
                out.push(UiIntent::PasteIntoSelection);
                ui.close();
            }
        });
        sharp_menu_separator(ui);
        if sharp_menu_item(ui, s.menu_clear, Some("Del")) {
            out.push(UiIntent::ClearActiveLayer);
            ui.close();
        }
        if sharp_menu_item(ui, s.menu_edit_fill, Some("Shift+F5")) {
            out.push(UiIntent::OpenEditFillDialog);
            ui.close();
        }
        ui.add_enabled_ui(props.has_selection, |ui| {
            if sharp_menu_item(ui, s.menu_stroke_selection, None) {
                out.push(UiIntent::OpenStrokeSelectionDialog);
                ui.close();
            }
        });
        if sharp_menu_item(ui, s.menu_fill_fg, Some("Alt+Bksp")) {
            out.push(UiIntent::FillWithForeground);
            ui.close();
        }
        if sharp_menu_item(ui, s.menu_fill_bg, Some("Ctrl+Bksp")) {
            out.push(UiIntent::FillWithBackground);
            ui.close();
        }
        if sharp_menu_item(ui, s.menu_define_pattern, None) {
            out.push(UiIntent::OpenDefinePatternDialog);
            ui.close();
        }
        sharp_menu_separator(ui);
        if sharp_menu_item(ui, s.menu_free_transform, Some("Ctrl+T")) {
            out.push(UiIntent::BeginFreeTransform);
            ui.close();
        }
        if sharp_menu_item(ui, s.menu_transform_each, Some("Ctrl+Alt+Shift+D")) {
            out.push(UiIntent::OpenTransformEachDialog);
            ui.close();
        }
        ui.add_enabled_ui(props.can_transform_again, |ui| {
            if sharp_menu_item(ui, s.menu_transform_again, Some("Ctrl+Shift+T")) {
                out.push(UiIntent::ApplyTransformAgain);
                ui.close();
            }
        });
        sharp_menu_separator(ui);
        if sharp_menu_item(ui, s.preferences, Some("Ctrl+K")) {
            out.push(UiIntent::OpenPreferencesDialog);
            ui.close();
        }
    });
}

fn render_image_menu(ui: &mut Ui, props: &MenuBarProps<'_>, s: &Strings, out: &mut Vec<UiIntent>) {
    sharp_menu(ui, s.menu_image, |ui| {
        if sharp_menu_item(ui, s.menu_image_size, Some("Ctrl+Alt+I")) {
            out.push(UiIntent::OpenImageSizeDialog);
            ui.close();
        }
        if sharp_menu_item(ui, s.menu_canvas_size, Some("Ctrl+Alt+C")) {
            out.push(UiIntent::OpenCanvasSizeDialog);
            ui.close();
        }
        sharp_menu_separator(ui);
        ui.add_enabled_ui(props.has_selection, |ui| {
            if sharp_menu_item(ui, s.menu_crop_to_selection, None) {
                out.push(UiIntent::CropToSelection);
                ui.close();
            }
        });
        if sharp_menu_item(ui, s.menu_trim_transparent, None) {
            out.push(UiIntent::TrimTransparentPixels);
            ui.close();
        }
        if sharp_menu_item(ui, s.menu_duplicate_image, None) {
            out.push(UiIntent::DuplicateActiveDocument);
            ui.close();
        }
        sharp_menu_separator(ui);
        sharp_menu(ui, s.menu_image_rotation, |ui| {
            for (lbl, op) in [
                (s.menu_rotate_90_cw, UiDocTransform::Rotate90Cw),
                (s.menu_rotate_90_ccw, UiDocTransform::Rotate90Ccw),
                (s.menu_rotate_180, UiDocTransform::Rotate180),
            ] {
                if sharp_menu_item(ui, lbl, None) {
                    out.push(UiIntent::TransformDocument(op));
                    ui.close();
                }
            }
            sharp_menu_separator(ui);
            for (lbl, op) in [
                (s.menu_flip_horizontal, UiDocTransform::FlipHorizontal),
                (s.menu_flip_vertical, UiDocTransform::FlipVertical),
            ] {
                if sharp_menu_item(ui, lbl, None) {
                    out.push(UiIntent::TransformDocument(op));
                    ui.close();
                }
            }
        });
    });
}

fn render_layer_menu(ui: &mut Ui, props: &MenuBarProps<'_>, s: &Strings, out: &mut Vec<UiIntent>) {
    sharp_menu(ui, s.menu_layer, |ui| {
        if sharp_menu_item(ui, s.new_layer, Some("Ctrl+Shift+N")) {
            out.push(UiIntent::AddPaintLayer);
            ui.close();
        }
        if sharp_menu_item(ui, s.menu_new_vector_layer, None) {
            out.push(UiIntent::AddVectorLayer);
            ui.close();
        }
        if sharp_menu_item(ui, s.menu_new_fill_layer, None) {
            out.push(UiIntent::AddFillLayer);
            ui.close();
        }
        if sharp_menu_item(ui, s.menu_new_group, Some("Ctrl+G")) {
            out.push(UiIntent::GroupSelectedLayer);
            ui.close();
        }
        sharp_menu_separator(ui);
        ui.add_enabled_ui(props.has_active_layer, |ui| {
            for (lbl, kind) in [
                (s.menu_add_transparency_mask, UiMaskKind::Transparency),
                (s.menu_add_filter_mask, UiMaskKind::Filter),
                (s.menu_add_transform_mask, UiMaskKind::Transform),
            ] {
                if sharp_menu_item(ui, lbl, None) {
                    out.push(UiIntent::AddMaskToActiveLayer(kind));
                    ui.close();
                }
            }
        });
        sharp_menu_separator(ui);
        ui.add_enabled_ui(props.layer_count > 1, |ui| {
            if sharp_menu_item(ui, s.menu_layer_move_up, None) {
                out.push(UiIntent::MoveActiveLayerOrder { up: true });
                ui.close();
            }
            if sharp_menu_item(ui, s.menu_layer_move_down, None) {
                out.push(UiIntent::MoveActiveLayerOrder { up: false });
                ui.close();
            }
        });
        sharp_menu_separator(ui);
        if sharp_menu_item(ui, s.ls_blending_options, None) {
            out.push(UiIntent::OpenActiveLayerStyleDialog);
            ui.close();
        }
        sharp_menu_separator(ui);
        if sharp_menu_item(ui, s.menu_duplicate_layer, Some("Ctrl+J")) {
            out.push(UiIntent::DuplicateActiveLayer);
            ui.close();
        }
        if sharp_menu_item(ui, s.menu_rename_layer, Some("F2")) {
            out.push(UiIntent::PromptRenameActiveLayer);
            ui.close();
        }
        let can_delete_layer = props.layer_count > 1;
        ui.add_enabled_ui(can_delete_layer, |ui| {
            if sharp_menu_item(ui, s.delete_layer, None) {
                out.push(UiIntent::RemoveActiveLayer);
                ui.close();
            }
        });
        sharp_menu_separator(ui);
        ui.add_enabled_ui(props.selected_layer_count >= 2, |ui| {
            if sharp_menu_item(ui, s.menu_merge_layers, Some("Ctrl+E")) {
                out.push(UiIntent::MergeSelectedLayers);
                ui.close();
            }
        });
        ui.add_enabled_ui(can_delete_layer, |ui| {
            if sharp_menu_item(
                ui,
                s.menu_merge_down,
                if props.selected_layer_count < 2 {
                    Some("Ctrl+E")
                } else {
                    None
                },
            ) {
                out.push(UiIntent::MergeDownActiveLayer);
                ui.close();
            }
        });
        if sharp_menu_item(ui, s.menu_merge_visible, Some("Ctrl+Alt+E")) {
            out.push(UiIntent::MergeVisibleLayers);
            ui.close();
        }
        ui.add_enabled_ui(props.has_active_doc, |ui| {
            if sharp_menu_item(ui, s.menu_flatten_image, None) {
                out.push(UiIntent::FlattenImage);
                ui.close();
            }
        });
        ui.add_enabled_ui(props.can_rasterize_layer, |ui| {
            if sharp_menu_item(ui, s.menu_rasterize_layer, None) {
                out.push(UiIntent::RasterizeActiveLayer);
                ui.close();
            }
        });
        ui.add_enabled_ui(props.can_crop_layer, |ui| {
            if sharp_menu_item(ui, s.menu_crop_layer_to_canvas, None) {
                out.push(UiIntent::CropActiveLayerToCanvas);
                ui.close();
            }
        });
        ui.add_enabled_ui(props.can_rasterize_text, |ui| {
            if sharp_menu_item(ui, s.menu_rasterize_text, None) {
                out.push(UiIntent::RasterizeSelectedText);
                ui.close();
            }
        });
        sharp_menu_separator(ui);
        if sharp_menu_selectable_item(ui, s.menu_toggle_visibility, props.active_layer_visible) {
            out.push(UiIntent::ToggleActiveLayerVisibility);
            ui.close();
        }
        if sharp_menu_selectable_item(ui, s.menu_toggle_lock, props.active_layer_locked) {
            out.push(UiIntent::ToggleActiveLayerLock);
            ui.close();
        }
        if sharp_menu_selectable_item_shortcut(
            ui,
            s.menu_toggle_alpha_lock,
            props.active_layer_alpha_locked,
            Some("/"),
        ) {
            out.push(UiIntent::ToggleActiveLayerAlphaLock);
            ui.close();
        }
        sharp_menu_separator(ui);
        sharp_menu(ui, s.menu_layer_transform, |ui| {
            for (lbl, op) in [
                (s.menu_flip_horizontal, UiDocTransform::FlipHorizontal),
                (s.menu_flip_vertical, UiDocTransform::FlipVertical),
            ] {
                if sharp_menu_item(ui, lbl, None) {
                    out.push(UiIntent::TransformActiveLayer(op));
                    ui.close();
                }
            }
            sharp_menu_separator(ui);
            for (lbl, op) in [
                (s.menu_rotate_90_cw, UiDocTransform::Rotate90Cw),
                (s.menu_rotate_90_ccw, UiDocTransform::Rotate90Ccw),
                (s.menu_rotate_180, UiDocTransform::Rotate180),
            ] {
                if sharp_menu_item(ui, lbl, None) {
                    out.push(UiIntent::TransformActiveLayer(op));
                    ui.close();
                }
            }
        });
    });
}

fn render_select_menu(ui: &mut Ui, props: &MenuBarProps<'_>, s: &Strings, out: &mut Vec<UiIntent>) {
    sharp_menu(ui, s.menu_select, |ui| {
        if sharp_menu_item(ui, s.sel_select_all, Some("Ctrl+A")) {
            out.push(UiIntent::SelectAll);
            ui.close();
        }
        ui.add_enabled_ui(props.has_selection, |ui| {
            if sharp_menu_item(ui, s.sel_deselect, Some("Ctrl+D")) {
                out.push(UiIntent::Deselect);
                ui.close();
            }
        });
        ui.add_enabled_ui(props.has_last_deselected, |ui| {
            if sharp_menu_item(ui, s.menu_reselect, Some("Ctrl+Shift+D")) {
                out.push(UiIntent::Reselect);
                ui.close();
            }
        });
        if sharp_menu_item(ui, s.sel_invert, Some("Ctrl+Shift+I")) {
            out.push(UiIntent::InvertSelection);
            ui.close();
        }
        sharp_menu_separator(ui);
        if sharp_menu_item(ui, s.menu_sel_from_layer_alpha, None) {
            out.push(UiIntent::SelectFromActiveLayerAlpha);
            ui.close();
        }
        ui.add_enabled_ui(props.has_selection, |ui| {
            if sharp_menu_item(ui, s.menu_sel_to_new_layer, Some("Ctrl+Alt+J")) {
                out.push(UiIntent::SelectionToNewLayer);
                ui.close();
            }
            if sharp_menu_item(ui, s.chan_save_selection, None) {
                out.push(UiIntent::SaveSelectionAsChannel);
                ui.close();
            }
        });
        if sharp_menu_item(ui, s.chan_load_selection, None) {
            out.push(UiIntent::LoadActiveChannelAsSelection);
            ui.close();
        }
        sharp_menu_separator(ui);
        sharp_menu(ui, s.menu_select_modify, |ui| {
            for (lbl, sc, kind) in [
                (
                    s.menu_sel_feather,
                    Some("Shift+F6"),
                    UiSelectionModifyKind::Feather,
                ),
                (s.menu_sel_expand, None, UiSelectionModifyKind::Expand),
                (s.menu_sel_contract, None, UiSelectionModifyKind::Contract),
                (s.menu_sel_border, None, UiSelectionModifyKind::Border),
                (s.menu_sel_smooth, None, UiSelectionModifyKind::Smooth),
            ] {
                if sharp_menu_item(ui, lbl, sc) {
                    out.push(UiIntent::OpenSelectionModifyDialog(kind));
                    ui.close();
                }
            }
        });
        sharp_menu_separator(ui);
        ui.add_enabled_ui(props.has_active_doc, |ui| {
            if sharp_menu_item(ui, s.menu_select_color_range, None) {
                out.push(UiIntent::OpenColorRangeDialog);
                ui.close();
            }
        });
        ui.add_enabled_ui(props.has_selection, |ui| {
            if sharp_menu_item(ui, s.menu_select_transform, None) {
                out.push(UiIntent::BeginSelectionTransform);
                ui.close();
            }
        });
        sharp_menu_separator(ui);
        if sharp_menu_selectable_item_shortcut(
            ui,
            s.menu_sel_show_edges,
            props.show_selection_edges,
            Some("Ctrl+H"),
        ) {
            out.push(UiIntent::ToggleShowSelectionEdges);
            ui.close();
        }
        if sharp_menu_selectable_item_shortcut(ui, s.opt_quick_mask, props.quick_mask, Some("Q")) {
            out.push(UiIntent::ToggleQuickMask);
            ui.close();
        }
    });
}

fn render_path_menu(ui: &mut Ui, props: &MenuBarProps<'_>, s: &Strings, out: &mut Vec<UiIntent>) {
    sharp_menu(ui, s.menu_path, |ui| {
        ui.add_enabled_ui(props.has_active_path, |ui| {
            if sharp_menu_item(ui, s.menu_path_to_selection, None) {
                out.push(UiIntent::PathToSelection);
                ui.close();
            }
        });
        ui.add_enabled_ui(props.has_selection, |ui| {
            if sharp_menu_item(ui, s.menu_selection_to_path, None) {
                out.push(UiIntent::SelectionToPath);
                ui.close();
            }
        });
        sharp_menu_separator(ui);
        ui.add_enabled_ui(props.has_active_path, |ui| {
            if sharp_menu_item(ui, s.menu_fill_path, None) {
                out.push(UiIntent::FillActivePath);
                ui.close();
            }
            if sharp_menu_item(ui, s.menu_stroke_path, None) {
                out.push(UiIntent::StrokeActivePath {
                    use_brush: false,
                    simulate_pressure: false,
                });
                ui.close();
            }
            if sharp_menu_item(ui, s.menu_stroke_path_brush, None) {
                out.push(UiIntent::StrokeActivePath {
                    use_brush: true,
                    simulate_pressure: false,
                });
                ui.close();
            }
            if sharp_menu_item(ui, s.menu_stroke_path_pressure, None) {
                out.push(UiIntent::StrokeActivePath {
                    use_brush: true,
                    simulate_pressure: true,
                });
                ui.close();
            }
            sharp_menu_separator(ui);
            for (lbl, op) in [
                (s.menu_path_close, UiPathMutation::Close),
                (s.menu_path_open, UiPathMutation::Open),
                (s.menu_path_reverse, UiPathMutation::Reverse),
                (s.menu_path_simplify, UiPathMutation::Simplify),
                (s.menu_path_subdivide, UiPathMutation::Subdivide),
                (s.menu_path_smooth_nodes, UiPathMutation::SmoothNodes),
                (s.menu_path_corner_nodes, UiPathMutation::CornerNodes),
            ] {
                if sharp_menu_item(ui, lbl, None) {
                    out.push(UiIntent::MutateActivePath(op));
                    ui.close();
                }
            }
            sharp_menu_separator(ui);
            for (lbl, op) in [
                (s.menu_path_expand_stroke, UiPathMutation::ExpandStroke),
                (s.menu_path_offset_out, UiPathMutation::OffsetOut),
                (s.menu_path_offset_in, UiPathMutation::OffsetIn),
                (s.menu_path_join, UiPathMutation::Join),
                (s.menu_path_cut_node, UiPathMutation::CutAtNode),
            ] {
                if sharp_menu_item(ui, lbl, None) {
                    out.push(UiIntent::MutateActivePath(op));
                    ui.close();
                }
            }
            sharp_menu_separator(ui);
            sharp_menu(ui, "Blend", |ui| {
                if sharp_menu_item(ui, "Make Blend", Some("Ctrl+Alt+B")) {
                    out.push(UiIntent::BlendPathOp(UiBlendPathOp::Make));
                    ui.close();
                }
                if sharp_menu_item(ui, "Blend Options...", None) {
                    out.push(UiIntent::BlendPathOp(UiBlendPathOp::OpenOptions));
                    ui.close();
                }
                sharp_menu_separator(ui);
                for (lbl, op) in [
                    ("Replace Spine", UiBlendPathOp::ReplaceSpine),
                    ("Reverse Spine", UiBlendPathOp::ReverseSpine),
                    ("Reverse Front to Back", UiBlendPathOp::ReverseStack),
                ] {
                    if sharp_menu_item(ui, lbl, None) {
                        out.push(UiIntent::BlendPathOp(op));
                        ui.close();
                    }
                }
                sharp_menu_separator(ui);
                for (lbl, op) in [
                    ("Expand Blend", UiBlendPathOp::Expand),
                    ("Release Blend", UiBlendPathOp::Release),
                ] {
                    if sharp_menu_item(ui, lbl, None) {
                        out.push(UiIntent::BlendPathOp(op));
                        ui.close();
                    }
                }
            });
            sharp_menu_separator(ui);
            ui.add_enabled_ui(props.has_closed_path_pair, |ui| {
                sharp_menu(ui, s.menu_path_boolean, |ui| {
                    for (lbl, op) in [
                        (s.menu_path_union, UiPathBooleanOp::Union),
                        (s.menu_path_subtract, UiPathBooleanOp::Subtract),
                        (s.menu_path_intersect, UiPathBooleanOp::Intersect),
                        (s.menu_path_exclude, UiPathBooleanOp::Exclude),
                    ] {
                        if sharp_menu_item(ui, lbl, None) {
                            out.push(UiIntent::BooleanActivePaths(op));
                            ui.close();
                        }
                    }
                });
            });
            ui.add_enabled_ui(props.has_selected_text, |ui| {
                if sharp_menu_item(ui, s.menu_path_convert_text, None) {
                    out.push(UiIntent::ConvertTextToPath);
                    ui.close();
                }
            });
            sharp_menu_separator(ui);
            sharp_menu(ui, s.menu_path_order, |ui| {
                for (lbl, op) in [
                    (s.menu_path_bring_front, UiPathOrderOp::BringToFront),
                    (s.menu_path_bring_forward, UiPathOrderOp::BringForward),
                    (s.menu_path_send_backward, UiPathOrderOp::SendBackward),
                    (s.menu_path_send_back, UiPathOrderOp::SendToBack),
                ] {
                    if sharp_menu_item(ui, lbl, None) {
                        out.push(UiIntent::ReorderActivePaths(op));
                        ui.close();
                    }
                }
            });
            if sharp_menu_item(ui, s.menu_path_duplicate, None) {
                out.push(UiIntent::DuplicateActivePaths);
                ui.close();
            }
            if sharp_menu_item(ui, s.menu_path_delete, None) {
                out.push(UiIntent::DeleteActivePaths);
                ui.close();
            }
        });
    });
}

fn render_filter_menu(ui: &mut Ui, s: &Strings, out: &mut Vec<UiIntent>) {
    sharp_menu(ui, s.menu_filter, |ui| {
        sharp_menu(ui, s.menu_adjust, |ui| {
            for (lbl, f) in [
                (s.menu_auto_contrast, UiOneClickFilter::AutoContrast),
                (s.menu_auto_levels, UiOneClickFilter::AutoLevels),
                (s.menu_auto_color, UiOneClickFilter::AutoColor),
            ] {
                if sharp_menu_item(ui, lbl, None) {
                    out.push(UiIntent::ApplyOneClickFilter(f));
                    ui.close();
                }
            }
            sharp_menu_separator(ui);
            for (lbl, sc, kind) in [
                (
                    s.menu_brightness_contrast,
                    None,
                    UiFilterKind::BrightnessContrast,
                ),
                (s.menu_hsl, Some("Ctrl+U"), UiFilterKind::Hsl),
                (s.menu_levels, Some("Ctrl+L"), UiFilterKind::Levels),
                (s.menu_curves, Some("Ctrl+M"), UiFilterKind::Curves),
                (s.menu_color_balance, None, UiFilterKind::ColorBalance),
            ] {
                if sharp_menu_item(ui, lbl, sc) {
                    out.push(UiIntent::OpenFilterDialog(kind));
                    ui.close();
                }
            }
            sharp_menu_separator(ui);
            for (lbl, kind) in [
                (s.menu_threshold, UiFilterKind::Threshold),
                (s.menu_posterize, UiFilterKind::Posterize),
                (s.menu_gradient_map, UiFilterKind::GradientMap),
            ] {
                if sharp_menu_item(ui, lbl, None) {
                    out.push(UiIntent::OpenFilterDialog(kind));
                    ui.close();
                }
            }
            sharp_menu_separator(ui);
            if sharp_menu_item(ui, s.menu_invert, Some("Ctrl+I")) {
                out.push(UiIntent::ApplyOneClickFilter(UiOneClickFilter::Invert));
                ui.close();
            }
            if sharp_menu_item(ui, s.menu_desaturate, Some("Ctrl+Shift+U")) {
                out.push(UiIntent::ApplyOneClickFilter(UiOneClickFilter::Desaturate));
                ui.close();
            }
        });
        sharp_menu(ui, s.menu_blur, |ui| {
            for (lbl, kind) in [
                (s.menu_gaussian_blur, UiFilterKind::GaussianBlur),
                (s.menu_motion_blur, UiFilterKind::MotionBlur),
                (s.menu_box_blur, UiFilterKind::BoxBlur),
                (s.menu_surface_blur, UiFilterKind::SurfaceBlur),
            ] {
                if sharp_menu_item(ui, lbl, None) {
                    out.push(UiIntent::OpenFilterDialog(kind));
                    ui.close();
                }
            }
        });
        sharp_menu(ui, s.menu_enhance, |ui| {
            for (lbl, kind) in [
                (s.menu_sharpen, UiFilterKind::Sharpen),
                (s.menu_unsharp_mask, UiFilterKind::UnsharpMask),
                (s.menu_high_pass, UiFilterKind::HighPass),
            ] {
                if sharp_menu_item(ui, lbl, None) {
                    out.push(UiIntent::OpenFilterDialog(kind));
                    ui.close();
                }
            }
            sharp_menu_separator(ui);
            if sharp_menu_item(ui, s.menu_add_noise, None) {
                out.push(UiIntent::OpenFilterDialog(UiFilterKind::AddNoise));
                ui.close();
            }
        });
        sharp_menu_separator(ui);
        if sharp_menu_item(ui, s.menu_liquify, Some("Ctrl+Shift+X")) {
            out.push(UiIntent::OpenLiquifyDialog);
            ui.close();
        }
    });
}

fn render_view_menu(ui: &mut Ui, props: &MenuBarProps<'_>, s: &Strings, out: &mut Vec<UiIntent>) {
    sharp_menu(ui, s.menu_view, |ui| {
        for (lbl, sc, intent) in [
            (s.zoom_in, Some("+"), UiIntent::ZoomIn),
            (s.zoom_out, Some("-"), UiIntent::ZoomOut),
            (s.actual_size, Some("1"), UiIntent::ZoomActual),
            (s.fit_canvas, Some("2"), UiIntent::ZoomFit),
            (s.fill_canvas, Some("3"), UiIntent::ZoomFill),
            (s.menu_reset_view, Some("Ctrl+Alt+0"), UiIntent::ResetView),
        ] {
            if sharp_menu_item(ui, lbl, sc) {
                out.push(intent);
                ui.close();
            }
        }
        sharp_menu_separator(ui);
        if sharp_menu_item(ui, s.rotate_left, Some("4")) {
            out.push(UiIntent::RotateViewByDeg(-15.0));
            ui.close();
        }
        if sharp_menu_item(ui, s.rotate_right, Some("6")) {
            out.push(UiIntent::RotateViewByDeg(15.0));
            ui.close();
        }
        if sharp_menu_item(ui, s.reset_rotation, Some("5")) {
            out.push(UiIntent::ResetViewRotation);
            ui.close();
        }
        if sharp_menu_selectable_item_shortcut(
            ui,
            s.menu_mirror_view,
            props.mirrored_view,
            Some(props.mirror_shortcut),
        ) {
            out.push(UiIntent::ToggleMirrorView);
            ui.close();
        }
        if sharp_menu_selectable_item_shortcut(
            ui,
            s.menu_fullscreen,
            props.is_fullscreen,
            Some("F11"),
        ) {
            out.push(UiIntent::ToggleFullscreen);
            ui.close();
        }
        sharp_menu_separator(ui);
        if sharp_menu_selectable_item_shortcut(
            ui,
            s.show_extras,
            props.show_extras,
            Some("Ctrl+Shift+H"),
        ) {
            out.push(UiIntent::ToggleExtras);
        }
        if sharp_menu_selectable_item_shortcut(ui, s.show_rulers, props.show_rulers, Some("Ctrl+R"))
        {
            out.push(UiIntent::ToggleRulers);
        }
        if sharp_menu_selectable_item_shortcut(ui, s.show_grid, props.show_grid, Some("Ctrl+'")) {
            out.push(UiIntent::ToggleGrid);
        }
        if sharp_menu_selectable_item_shortcut(ui, s.show_guides, props.show_guides, Some("Ctrl+;"))
        {
            out.push(UiIntent::ToggleGuides);
        }
        if sharp_menu_selectable_item(ui, s.show_pixel_grid, props.show_pixel_grid) {
            out.push(UiIntent::TogglePixelGrid);
        }
        sharp_menu_separator(ui);
        if sharp_menu_selectable_item_shortcut(
            ui,
            s.menu_snap,
            props.snap_enabled,
            Some("Ctrl+Shift+;"),
        ) {
            out.push(UiIntent::ToggleSnap);
        }
        if sharp_menu_selectable_item(ui, s.menu_smart_guides, props.smart_guides_enabled) {
            out.push(UiIntent::ToggleSmartGuides);
        }
        if sharp_menu_selectable_item_shortcut(
            ui,
            s.menu_lock_guides,
            props.guides_locked,
            Some("Ctrl+Alt+;"),
        ) {
            out.push(UiIntent::ToggleLockGuides);
        }
        if sharp_menu_item(ui, s.menu_new_guide, None) {
            out.push(UiIntent::OpenNewGuideDialog);
            ui.close();
        }
        if ui
            .add_enabled_ui(props.has_guides, |ui| {
                sharp_menu_item(ui, s.menu_clear_guides, None)
            })
            .inner
        {
            out.push(UiIntent::ClearGuides);
            ui.close();
        }
        if sharp_menu_item(ui, s.menu_grid_snap_settings, None) {
            out.push(UiIntent::OpenGridSnapDialog);
            ui.close();
        }
        sharp_menu_separator(ui);
        sharp_menu(ui, s.theme, |ui| {
            for (mode, lbl) in [
                (UiThemeChoice::System, s.theme_system),
                (UiThemeChoice::Dark, s.theme_dark),
                (UiThemeChoice::Light, s.theme_light),
            ] {
                if sharp_menu_selectable_item(ui, lbl, props.theme == mode) {
                    out.push(UiIntent::SetTheme(mode));
                    ui.close();
                }
            }
        });
        sharp_menu(ui, s.language, |ui| {
            for loc in [UiLocale::En, UiLocale::Vi] {
                let lbl = match loc {
                    UiLocale::En => "English",
                    UiLocale::Vi => "Tiếng Việt",
                };
                if sharp_menu_selectable_item(ui, lbl, props.locale == loc) {
                    out.push(UiIntent::SetLocale(loc));
                    ui.close();
                }
            }
        });
    });
}

fn render_window_menu(ui: &mut Ui, props: &MenuBarProps<'_>, s: &Strings, out: &mut Vec<UiIntent>) {
    sharp_menu(ui, s.menu_window, |ui| {
        if sharp_menu_selectable_item_shortcut(
            ui,
            s.menu_canvas_only,
            props.canvas_only_mode,
            Some("Tab"),
        ) {
            out.push(UiIntent::ToggleCanvasOnly);
            ui.close();
        }
        sharp_menu_separator(ui);
        for (lbl, checked, kind) in [
            (
                s.menu_panel_tool_rail,
                props.show_tool_rail,
                UiPanelKind::ToolRail,
            ),
            (
                s.menu_panel_toolbar,
                props.show_toolbar,
                UiPanelKind::Toolbar,
            ),
            (
                s.menu_panel_sidebar,
                props.show_right_sidebar,
                UiPanelKind::RightSidebar,
            ),
            (
                s.menu_panel_statusbar,
                props.show_statusbar,
                UiPanelKind::Statusbar,
            ),
        ] {
            if sharp_menu_selectable_item(ui, lbl, checked) {
                out.push(UiIntent::TogglePanel(kind));
            }
        }
        sharp_menu_separator(ui);
        if sharp_menu_selectable_item(ui, s.menu_tool_rail_two_cols, props.tool_rail_two_columns) {
            out.push(UiIntent::ToggleToolRailTwoColumns);
        }
        if sharp_menu_selectable_item(ui, s.show_panel_titles, props.show_panel_titles) {
            out.push(UiIntent::ToggleShowPanelTitles);
        }
        sharp_menu_separator(ui);
        if sharp_menu_item(ui, s.reset_workspace, None) {
            out.push(UiIntent::ResetWorkspace);
            ui.close();
        }
        if !props.documents.is_empty() {
            sharp_menu_separator(ui);
            for doc in props.documents {
                if sharp_menu_selectable_item(ui, &doc.title, doc.active) {
                    out.push(UiIntent::SelectDocument(doc.id));
                    ui.close();
                }
            }
        }
    });
}

fn render_plugins_menu(ui: &mut Ui, props: &MenuBarProps<'_>, out: &mut Vec<UiIntent>) {
    let labels = PluginLabels::for_locale(props.locale == UiLocale::Vi);
    sharp_menu(ui, labels.menu, |ui| {
        if sharp_menu_item(ui, labels.manager, None) {
            out.push(UiIntent::OpenPluginManager);
            ui.close();
        }
        if !props.plugin_groups.is_empty() {
            sharp_menu_separator(ui);
            for plugin in props.plugin_groups {
                let mut groups: Vec<(&str, Vec<&MenuBarPluginAction>)> = Vec::new();
                let mut flat: Vec<&MenuBarPluginAction> = Vec::new();
                for action in &plugin.actions {
                    match action.group.as_deref() {
                        Some(group) => match groups.iter_mut().find(|(g, _)| *g == group) {
                            Some((_, list)) => list.push(action),
                            None => groups.push((group, vec![action])),
                        },
                        None => flat.push(action),
                    }
                }
                let emit_action =
                    |ui: &mut Ui, act: &MenuBarPluginAction, out: &mut Vec<UiIntent>| {
                        let clicked = ui
                            .add_enabled_ui(act.enabled, |ui| sharp_menu_item(ui, &act.label, None))
                            .inner;
                        if clicked {
                            out.push(UiIntent::TriggerPluginAction {
                                plugin_id: act.plugin_id.clone(),
                                action_id: act.action_id.clone(),
                            });
                            ui.close();
                        }
                    };
                if !flat.is_empty() || !groups.is_empty() {
                    sharp_menu(ui, &plugin.plugin_name, |ui| {
                        for act in &flat {
                            emit_action(ui, act, out);
                        }
                        for (gname, actions) in &groups {
                            sharp_menu(ui, gname, |ui| {
                                for act in actions {
                                    emit_action(ui, act, out);
                                }
                            });
                        }
                    });
                }
            }
        }
    });
}

fn render_help_menu(ui: &mut Ui, s: &Strings, out: &mut Vec<UiIntent>) {
    sharp_menu(ui, s.menu_help, |ui| {
        if sharp_menu_item(ui, s.menu_shortcuts, Some("F1")) {
            out.push(UiIntent::OpenShortcutsDialog);
            ui.close();
        }
        if sharp_menu_item(ui, s.menu_crash_log, None) {
            out.push(UiIntent::OpenCrashLogDialog);
            ui.close();
        }
        sharp_menu_separator(ui);
        if sharp_menu_item(ui, s.about, None) {
            out.push(UiIntent::OpenAboutDialog);
            ui.close();
        }
    });
}

// ── Pure Tier 2 Canvas Context Menu ─────────────────────────────────────────

/// Guide orientation for the pure Tier 2 canvas context menu.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum UiGuideOrientation {
    Vertical,
    Horizontal,
}

/// Layer/object hit item shown at the top of the Move tool context menu.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CanvasContextMoveHitItem {
    pub label: String,
    pub selected: bool,
}

/// Active mode of the unified 5-tier Canvas Context Menu.
#[derive(Debug, Clone)]
pub enum CanvasContextMenuKind {
    // Tier 1: Active Modal Sessions
    FreeTransform,
    SelectionTransform,
    Crop,
    GradientPreview,
    TextEdit,
    PenDraft,
    PolyLassoDraft,

    // Tier 2: Guides & Rulers
    Guide {
        guide_id: u64,
        orientation: UiGuideOrientation,
        pos_px: f32,
    },
    Ruler {
        orientation: UiGuideOrientation,
    },

    // Tier 3: Paint & Retouch Quick Brush Popover
    QuickBrush,

    // Tier 4: Selection Tools
    Selection {
        has_selection: bool,
    },

    // Tier 5: Layout, Vector & View
    Move {
        hits: Vec<CanvasContextMoveHitItem>,
    },
    SelectShape {
        has_hit_text_item: bool,
        selected_count: usize,
        has_two_closed: bool,
    },
    DirectSelectNode {
        item_idx: usize,
        node_idx: usize,
        can_delete: bool,
    },
    DirectSelectSegment {
        item_idx: usize,
        seg_idx: usize,
        is_closed: bool,
        click_doc: [f32; 2],
    },
    DirectSelectCorner {
        item_id: u64,
        corner_idx: usize,
        current_radius: f32,
    },
    Eyedropper {
        sampled_hex: String,
    },
    ViewNav,
}

/// Immutable display & state props for [`render_canvas_context_menu`].
#[derive(Clone, Copy)]
pub struct CanvasContextMenuProps<'a> {
    pub kind: &'a CanvasContextMenuKind,
    pub free_transform_mode: UiTransformMode,
    pub pen_draft_node_count: usize,
    pub poly_lasso_point_count: usize,
    pub show_guides: bool,
    pub guides_locked: bool,
    pub has_guides: bool,
    pub brush_size_px: f32,
    pub brush_hardness_pct: f32,
    pub brush_opacity_pct: f32,
    pub brush_flow_pct: f32,
    pub brush_presets: &'a [QuickBrushPresetItem<'a>],
    pub can_reselect: bool,
    pub has_copied_layer_style: bool,
    pub can_delete_active_layer: bool,
    pub has_last_transform_each: bool,
    pub eyedropper_sample_radius: u32,
    pub eyedropper_sample_all_layers: bool,
    pub view_mirrored: bool,
}

/// Pure UI action emitted by [`render_canvas_context_menu`].
#[derive(Debug, Clone, PartialEq)]
pub enum CanvasContextMenuAction {
    // Free Transform
    SetFreeTransformMode(UiTransformMode),
    FreeTransformRotate90Cw,
    FreeTransformRotate90Ccw,
    FreeTransformRotate180,
    FreeTransformFlipHorizontal,
    FreeTransformFlipVertical,
    FreeTransformResetPivot,
    FreeTransformCommit,
    FreeTransformCancel,

    // Selection Transform
    SelectionTransformRotate90Cw,
    SelectionTransformRotate90Ccw,
    SelectionTransformFlipHorizontal,
    SelectionTransformFlipVertical,
    SelectionTransformCommit,
    SelectionTransformCancel,

    // Crop
    CropCommit,
    CropSwapWidthHeight,
    CropReset,
    CropCancel,

    // Gradient Preview
    GradientReverse,
    GradientSwapEndpoints,
    GradientCommit,
    GradientCancel,

    // Text Edit
    TextCommit,
    TextCancel,

    // Pen Draft
    PenDraftCloseAndFinish,
    PenDraftFinishOpen,
    PenDraftUndoLastPoint,
    PenDraftCancel,

    // Polygonal Lasso Draft
    PolyLassoCommit,
    PolyLassoUndoLastPoint,
    PolyLassoCancel,

    // Guides & Rulers
    GuideCenter {
        guide_id: u64,
        orientation: UiGuideOrientation,
    },
    GuideFlip {
        guide_id: u64,
        orientation: UiGuideOrientation,
        pos_px: f32,
    },
    GuideDelete {
        guide_id: u64,
    },
    ToggleLockGuides,
    ToggleGuides,
    ClearGuides,
    OpenNewGuideDialog,
    ToggleRulers,

    // Quick Brush
    SetBrushOptions {
        size_px: Option<f32>,
        hardness_pct: Option<f32>,
        opacity_pct: Option<f32>,
        flow_pct: Option<f32>,
    },
    SelectBrushPreset(String),

    // Selection
    SelectionDeselect,
    SelectionInvert,
    SelectionModify(UiSelectionModifyKind),
    SelectionBeginTransform,
    SelectionToPath,
    SelectionOpenFillDialog,
    SelectionOpenStrokeDialog,
    SelectionToNewLayer,
    SelectionClearPixels,
    SelectionSelectAll,
    SelectionReselect,
    SelectionOpenColorRangeDialog,
    SelectionFromLayerAlpha,

    // Move
    MoveSelectHit(usize),
    MoveSelectAllHits,
    MoveBeginFreeTransform,
    OpenTransformEachDialog,
    MoveDuplicateActiveLayer,
    MoveOpenLayerStyleDialog,
    MoveCopyLayerStyle,
    MovePasteLayerStyle,
    MoveDeleteActiveLayer,

    // SelectShape
    SelectShapeConvertTextToPath,
    SelectShapeRasterizeText,
    SelectShapeTransformAgain,
    SelectShapeBoolean(UiPathBooleanOp),
    SelectShapeExpandStroke,
    SelectShapeOffsetOut,
    SelectShapeJoin,
    SelectShapeBlendOp(UiBlendPathOp),
    SelectShapeToSelection,
    SelectShapeDuplicate,
    SelectShapeDelete,

    // Direct Selection: Node
    DirectNodeToggleSmooth {
        item_idx: usize,
        node_idx: usize,
    },
    DirectNodeCusp {
        item_idx: usize,
        node_idx: usize,
    },
    DirectNodeSplitSegment {
        item_idx: usize,
        node_idx: usize,
    },
    DirectNodeCutPath {
        item_idx: usize,
        node_idx: usize,
    },
    DirectNodeDelete {
        item_idx: usize,
        node_idx: usize,
    },

    // Direct Selection: Segment
    DirectSegmentSplit {
        item_idx: usize,
        seg_idx: usize,
        click_doc: [f32; 2],
    },
    DirectSegmentToLine {
        item_idx: usize,
        seg_idx: usize,
    },
    DirectSegmentToCurve {
        item_idx: usize,
        seg_idx: usize,
    },
    DirectSegmentDetach {
        item_idx: usize,
        seg_idx: usize,
    },
    DirectSegmentBreak {
        item_idx: usize,
        seg_idx: usize,
    },
    DirectSegmentToggleClosed {
        item_idx: usize,
    },

    // Direct Selection: Corner
    DirectCornerReset {
        item_id: u64,
        corner_idx: usize,
    },
    DirectCornerApplyAll {
        item_id: u64,
        current_radius: f32,
    },

    // Eyedropper
    EyedropperCopyHex(String),
    EyedropperSetSampleRadius(u32),
    EyedropperToggleSampleAllLayers,

    // View Navigation
    ViewFitCanvas,
    ViewActualSize,
    ViewZoom200,
    ViewResetRotation,
    ViewToggleMirror,
}

/// Outcome returned by [`render_canvas_context_menu`].
#[derive(Debug, Clone, Default)]
pub struct CanvasContextMenuOutcome {
    pub actions: Vec<CanvasContextMenuAction>,
    pub close_menu: bool,
}

/// Render the active unified 5-tier Canvas Context Menu body as a pure Tier 2 component.
pub fn render_canvas_context_menu(
    ui: &mut Ui,
    props: &CanvasContextMenuProps<'_>,
    s: &Strings,
) -> CanvasContextMenuOutcome {
    let mut out = CanvasContextMenuOutcome::default();
    match props.kind {
        CanvasContextMenuKind::FreeTransform => {
            render_ctx_free_transform(ui, props.free_transform_mode, s, &mut out);
        }
        CanvasContextMenuKind::SelectionTransform => {
            render_ctx_selection_transform(ui, s, &mut out);
        }
        CanvasContextMenuKind::Crop => {
            render_ctx_crop(ui, s, &mut out);
        }
        CanvasContextMenuKind::GradientPreview => {
            render_ctx_gradient_preview(ui, s, &mut out);
        }
        CanvasContextMenuKind::TextEdit => {
            render_ctx_text_edit(ui, s, &mut out);
        }
        CanvasContextMenuKind::PenDraft => {
            render_ctx_pen_draft(ui, props.pen_draft_node_count, s, &mut out);
        }
        CanvasContextMenuKind::PolyLassoDraft => {
            render_ctx_poly_lasso_draft(ui, props.poly_lasso_point_count, s, &mut out);
        }
        CanvasContextMenuKind::Guide {
            guide_id,
            orientation,
            pos_px,
        } => {
            render_ctx_guide(ui, props, s, *guide_id, *orientation, *pos_px, &mut out);
        }
        CanvasContextMenuKind::Ruler { .. } => {
            render_ctx_ruler(ui, props, s, &mut out);
        }
        CanvasContextMenuKind::QuickBrush => {
            render_ctx_quick_brush(ui, props, s, &mut out);
        }
        CanvasContextMenuKind::Selection { has_selection } => {
            render_ctx_selection(ui, *has_selection, props.can_reselect, s, &mut out);
        }
        CanvasContextMenuKind::Move { hits } => {
            render_ctx_move(ui, props, hits, s, &mut out);
        }
        CanvasContextMenuKind::SelectShape {
            has_hit_text_item,
            selected_count,
            has_two_closed,
        } => {
            render_ctx_select_shape(
                ui,
                props.has_last_transform_each,
                *has_hit_text_item,
                *selected_count,
                *has_two_closed,
                s,
                &mut out,
            );
        }
        CanvasContextMenuKind::DirectSelectNode {
            item_idx,
            node_idx,
            can_delete,
        } => {
            render_ctx_direct_node(ui, *item_idx, *node_idx, *can_delete, s, &mut out);
        }
        CanvasContextMenuKind::DirectSelectSegment {
            item_idx,
            seg_idx,
            is_closed: _,
            click_doc,
        } => {
            render_ctx_direct_segment(ui, *item_idx, *seg_idx, *click_doc, s, &mut out);
        }
        CanvasContextMenuKind::DirectSelectCorner {
            item_id,
            corner_idx,
            current_radius,
        } => {
            render_ctx_direct_corner(ui, *item_id, *corner_idx, *current_radius, s, &mut out);
        }
        CanvasContextMenuKind::Eyedropper { sampled_hex } => {
            render_ctx_eyedropper(ui, props, sampled_hex, s, &mut out);
        }
        CanvasContextMenuKind::ViewNav => {
            render_ctx_view_nav(ui, props.view_mirrored, s, &mut out);
        }
    }
    out
}

fn push_ctx_action(out: &mut CanvasContextMenuOutcome, action: CanvasContextMenuAction) {
    out.actions.push(action);
    out.close_menu = true;
}

fn render_ctx_free_transform(
    ui: &mut Ui,
    cur_mode: UiTransformMode,
    s: &Strings,
    out: &mut CanvasContextMenuOutcome,
) {
    ui.set_width(196.0);
    for (mode, lbl) in [
        (UiTransformMode::Free, s.menu_free_transform),
        (UiTransformMode::Skew, "Skew"),
        (UiTransformMode::Distort, "Distort"),
        (UiTransformMode::Perspective, "Perspective"),
        (UiTransformMode::Warp, "Warp"),
    ] {
        if sharp_menu_selectable_item(ui, lbl, cur_mode == mode) {
            push_ctx_action(out, CanvasContextMenuAction::SetFreeTransformMode(mode));
        }
    }
    sharp_menu_separator(ui);
    for (label, shortcut, action) in [
        (
            s.menu_rotate_90_cw,
            None,
            CanvasContextMenuAction::FreeTransformRotate90Cw,
        ),
        (
            s.menu_rotate_90_ccw,
            None,
            CanvasContextMenuAction::FreeTransformRotate90Ccw,
        ),
        (
            s.menu_rotate_180,
            None,
            CanvasContextMenuAction::FreeTransformRotate180,
        ),
        (
            s.menu_flip_horizontal,
            Some("Alt+H"),
            CanvasContextMenuAction::FreeTransformFlipHorizontal,
        ),
        (
            s.menu_flip_vertical,
            Some("Alt+V"),
            CanvasContextMenuAction::FreeTransformFlipVertical,
        ),
        (
            s.ctx_reset_pivot,
            None,
            CanvasContextMenuAction::FreeTransformResetPivot,
        ),
    ] {
        if sharp_menu_item(ui, label, shortcut) {
            push_ctx_action(out, action);
        }
    }
    sharp_menu_separator(ui);
    if sharp_menu_item(ui, s.dialog_ok, Some("Enter")) {
        push_ctx_action(out, CanvasContextMenuAction::FreeTransformCommit);
    }
    if sharp_menu_item(ui, s.dialog_cancel, Some("Esc")) {
        push_ctx_action(out, CanvasContextMenuAction::FreeTransformCancel);
    }
}

fn render_ctx_selection_transform(ui: &mut Ui, s: &Strings, out: &mut CanvasContextMenuOutcome) {
    ui.set_width(184.0);
    for (label, action) in [
        (
            s.menu_rotate_90_cw,
            CanvasContextMenuAction::SelectionTransformRotate90Cw,
        ),
        (
            s.menu_rotate_90_ccw,
            CanvasContextMenuAction::SelectionTransformRotate90Ccw,
        ),
        (
            s.menu_flip_horizontal,
            CanvasContextMenuAction::SelectionTransformFlipHorizontal,
        ),
        (
            s.menu_flip_vertical,
            CanvasContextMenuAction::SelectionTransformFlipVertical,
        ),
    ] {
        if sharp_menu_item(ui, label, None) {
            push_ctx_action(out, action);
        }
    }
    sharp_menu_separator(ui);
    if sharp_menu_item(ui, s.dialog_ok, Some("Enter")) {
        push_ctx_action(out, CanvasContextMenuAction::SelectionTransformCommit);
    }
    if sharp_menu_item(ui, s.dialog_cancel, Some("Esc")) {
        push_ctx_action(out, CanvasContextMenuAction::SelectionTransformCancel);
    }
}

fn render_ctx_crop(ui: &mut Ui, s: &Strings, out: &mut CanvasContextMenuOutcome) {
    ui.set_width(184.0);
    if sharp_menu_item(ui, s.dialog_ok, Some("Enter")) {
        push_ctx_action(out, CanvasContextMenuAction::CropCommit);
    }
    if sharp_menu_item(ui, s.ctx_swap_wh, None) {
        push_ctx_action(out, CanvasContextMenuAction::CropSwapWidthHeight);
    }
    if sharp_menu_item(ui, s.ctx_reset_crop, None) {
        push_ctx_action(out, CanvasContextMenuAction::CropReset);
    }
    sharp_menu_separator(ui);
    if sharp_menu_item(ui, s.dialog_cancel, Some("Esc")) {
        push_ctx_action(out, CanvasContextMenuAction::CropCancel);
    }
}

fn render_ctx_gradient_preview(ui: &mut Ui, s: &Strings, out: &mut CanvasContextMenuOutcome) {
    ui.set_width(192.0);
    if sharp_menu_item(ui, s.ctx_reverse_gradient, None) {
        push_ctx_action(out, CanvasContextMenuAction::GradientReverse);
    }
    if sharp_menu_item(ui, s.ctx_swap_endpoints, None) {
        push_ctx_action(out, CanvasContextMenuAction::GradientSwapEndpoints);
    }
    sharp_menu_separator(ui);
    if sharp_menu_item(ui, s.dialog_ok, Some("Enter")) {
        push_ctx_action(out, CanvasContextMenuAction::GradientCommit);
    }
    if sharp_menu_item(ui, s.dialog_cancel, Some("Esc")) {
        push_ctx_action(out, CanvasContextMenuAction::GradientCancel);
    }
}

fn render_ctx_text_edit(ui: &mut Ui, s: &Strings, out: &mut CanvasContextMenuOutcome) {
    ui.set_width(196.0);
    if sharp_menu_item(ui, s.dialog_ok, Some("Ctrl+Enter")) {
        push_ctx_action(out, CanvasContextMenuAction::TextCommit);
    }
    if sharp_menu_item(ui, s.dialog_cancel, Some("Esc")) {
        push_ctx_action(out, CanvasContextMenuAction::TextCancel);
    }
}

fn render_ctx_pen_draft(
    ui: &mut Ui,
    node_count: usize,
    s: &Strings,
    out: &mut CanvasContextMenuOutcome,
) {
    ui.set_width(196.0);
    if node_count >= 3 && sharp_menu_item(ui, s.ctx_close_finish_path, None) {
        push_ctx_action(out, CanvasContextMenuAction::PenDraftCloseAndFinish);
    }
    if node_count >= 2 && sharp_menu_item(ui, s.ctx_finish_open_path, Some("Enter")) {
        push_ctx_action(out, CanvasContextMenuAction::PenDraftFinishOpen);
    }
    if sharp_menu_item(ui, s.ctx_undo_last_point, Some("Backspace")) {
        push_ctx_action(out, CanvasContextMenuAction::PenDraftUndoLastPoint);
    }
    sharp_menu_separator(ui);
    if sharp_menu_item(ui, s.ctx_cancel_draft, Some("Esc")) {
        push_ctx_action(out, CanvasContextMenuAction::PenDraftCancel);
    }
}

fn render_ctx_poly_lasso_draft(
    ui: &mut Ui,
    point_count: usize,
    s: &Strings,
    out: &mut CanvasContextMenuOutcome,
) {
    ui.set_width(196.0);
    if point_count >= 3 && sharp_menu_item(ui, s.ctx_close_finish_path, Some("Enter")) {
        push_ctx_action(out, CanvasContextMenuAction::PolyLassoCommit);
    }
    if sharp_menu_item(ui, s.ctx_undo_last_point, Some("Backspace")) {
        push_ctx_action(out, CanvasContextMenuAction::PolyLassoUndoLastPoint);
    }
    sharp_menu_separator(ui);
    if sharp_menu_item(ui, s.ctx_cancel_draft, Some("Esc")) {
        push_ctx_action(out, CanvasContextMenuAction::PolyLassoCancel);
    }
}

fn render_ctx_guide(
    ui: &mut Ui,
    props: &CanvasContextMenuProps<'_>,
    s: &Strings,
    guide_id: u64,
    orientation: UiGuideOrientation,
    pos_px: f32,
    out: &mut CanvasContextMenuOutcome,
) {
    let p = sharp_palette(ui.ctx());
    ui.set_width(204.0);
    let orient_lbl = match orientation {
        UiGuideOrientation::Vertical => s.ctx_guide_vertical,
        UiGuideOrientation::Horizontal => s.ctx_guide_horizontal,
    };
    ui.horizontal(|ui| {
        ui.add_space(6.0);
        ui.label(
            egui::RichText::new(format!("{orient_lbl} — {:.0} px", pos_px))
                .small()
                .strong()
                .color(p.text_secondary),
        );
    });
    ui.add_space(2.0);
    sharp_menu_separator(ui);

    let locked = props.guides_locked;
    if ui
        .add_enabled_ui(!locked, |ui| sharp_menu_item(ui, s.ctx_guide_center, None))
        .inner
    {
        push_ctx_action(
            out,
            CanvasContextMenuAction::GuideCenter {
                guide_id,
                orientation,
            },
        );
    }
    if ui
        .add_enabled_ui(!locked, |ui| sharp_menu_item(ui, s.ctx_guide_flip, None))
        .inner
    {
        push_ctx_action(
            out,
            CanvasContextMenuAction::GuideFlip {
                guide_id,
                orientation,
                pos_px,
            },
        );
    }
    sharp_menu_separator(ui);
    let lock_lbl = if locked {
        s.ctx_unlock_guides
    } else {
        s.ctx_lock_guides
    };
    if sharp_menu_item(ui, lock_lbl, Some("Ctrl+Alt+;")) {
        push_ctx_action(out, CanvasContextMenuAction::ToggleLockGuides);
    }
    if sharp_menu_item(ui, s.ctx_hide_guides, Some("Ctrl+;")) {
        push_ctx_action(out, CanvasContextMenuAction::ToggleGuides);
    }
    sharp_menu_separator(ui);
    if ui
        .add_enabled_ui(!locked, |ui| sharp_menu_item(ui, s.ctx_guide_delete, None))
        .inner
    {
        push_ctx_action(out, CanvasContextMenuAction::GuideDelete { guide_id });
    }
    if props.has_guides && sharp_menu_item(ui, s.menu_clear_guides, None) {
        push_ctx_action(out, CanvasContextMenuAction::ClearGuides);
    }
}

fn render_ctx_ruler(
    ui: &mut Ui,
    props: &CanvasContextMenuProps<'_>,
    s: &Strings,
    out: &mut CanvasContextMenuOutcome,
) {
    ui.set_width(196.0);
    if sharp_menu_item(ui, s.menu_new_guide, None) {
        push_ctx_action(out, CanvasContextMenuAction::OpenNewGuideDialog);
    }
    if sharp_menu_selectable_item_shortcut(ui, s.show_guides, props.show_guides, Some("Ctrl+;")) {
        push_ctx_action(out, CanvasContextMenuAction::ToggleGuides);
    }
    if sharp_menu_selectable_item_shortcut(
        ui,
        s.menu_lock_guides,
        props.guides_locked,
        Some("Ctrl+Alt+;"),
    ) {
        push_ctx_action(out, CanvasContextMenuAction::ToggleLockGuides);
    }
    if props.has_guides && sharp_menu_item(ui, s.menu_clear_guides, None) {
        push_ctx_action(out, CanvasContextMenuAction::ClearGuides);
    }
    sharp_menu_separator(ui);
    if sharp_menu_item(ui, s.ctx_hide_rulers, Some("Ctrl+R")) {
        push_ctx_action(out, CanvasContextMenuAction::ToggleRulers);
    }
}

fn render_ctx_quick_brush(
    ui: &mut Ui,
    props: &CanvasContextMenuProps<'_>,
    s: &Strings,
    out: &mut CanvasContextMenuOutcome,
) {
    let mut size_px = props.brush_size_px;
    let mut hardness_pct = props.brush_hardness_pct;
    let mut opacity_pct = props.brush_opacity_pct;
    let mut flow_pct = props.brush_flow_pct;
    let pop_out = show_quick_brush_popover_contents(
        ui,
        s.ctx_quick_brush,
        &mut size_px,
        &mut hardness_pct,
        &mut opacity_pct,
        &mut flow_pct,
        props.brush_presets,
        s,
    );
    if pop_out.size_changed
        || pop_out.hardness_changed
        || pop_out.opacity_changed
        || pop_out.flow_changed
    {
        out.actions.push(CanvasContextMenuAction::SetBrushOptions {
            size_px: pop_out.size_changed.then_some(size_px),
            hardness_pct: pop_out.hardness_changed.then_some(hardness_pct),
            opacity_pct: pop_out.opacity_changed.then_some(opacity_pct),
            flow_pct: pop_out.flow_changed.then_some(flow_pct),
        });
    }
    if let Some(pid) = pop_out.selected_preset {
        push_ctx_action(out, CanvasContextMenuAction::SelectBrushPreset(pid));
    }
}

fn render_ctx_selection(
    ui: &mut Ui,
    has_selection: bool,
    can_reselect: bool,
    s: &Strings,
    out: &mut CanvasContextMenuOutcome,
) {
    ui.set_width(210.0);
    if has_selection {
        if sharp_menu_item(ui, s.sel_deselect, Some("Ctrl+D")) {
            push_ctx_action(out, CanvasContextMenuAction::SelectionDeselect);
        }
        if sharp_menu_item(ui, s.sel_invert, Some("Ctrl+Shift+I")) {
            push_ctx_action(out, CanvasContextMenuAction::SelectionInvert);
        }
        sharp_menu_separator(ui);
        for (label, shortcut, action) in [
            (
                s.menu_sel_feather,
                Some("Shift+F6"),
                CanvasContextMenuAction::SelectionModify(UiSelectionModifyKind::Feather),
            ),
            (
                s.menu_sel_expand,
                None,
                CanvasContextMenuAction::SelectionModify(UiSelectionModifyKind::Expand),
            ),
            (
                s.menu_sel_contract,
                None,
                CanvasContextMenuAction::SelectionModify(UiSelectionModifyKind::Contract),
            ),
            (
                s.menu_select_transform,
                None,
                CanvasContextMenuAction::SelectionBeginTransform,
            ),
            (
                s.menu_selection_to_path,
                None,
                CanvasContextMenuAction::SelectionToPath,
            ),
        ] {
            if sharp_menu_item(ui, label, shortcut) {
                push_ctx_action(out, action);
            }
        }
        sharp_menu_separator(ui);
        for (label, shortcut, action) in [
            (
                s.menu_edit_fill,
                Some("Shift+F5"),
                CanvasContextMenuAction::SelectionOpenFillDialog,
            ),
            (
                s.menu_stroke_selection,
                None,
                CanvasContextMenuAction::SelectionOpenStrokeDialog,
            ),
            (
                s.menu_sel_to_new_layer,
                Some("Ctrl+J"),
                CanvasContextMenuAction::SelectionToNewLayer,
            ),
            (
                s.menu_clear,
                Some("Del"),
                CanvasContextMenuAction::SelectionClearPixels,
            ),
        ] {
            if sharp_menu_item(ui, label, shortcut) {
                push_ctx_action(out, action);
            }
        }
    } else {
        if sharp_menu_item(ui, s.sel_select_all, Some("Ctrl+A")) {
            push_ctx_action(out, CanvasContextMenuAction::SelectionSelectAll);
        }
        if ui
            .add_enabled_ui(can_reselect, |ui| {
                sharp_menu_item(ui, s.menu_reselect, Some("Ctrl+Shift+D"))
            })
            .inner
        {
            push_ctx_action(out, CanvasContextMenuAction::SelectionReselect);
        }
        if sharp_menu_item(ui, s.menu_select_color_range, None) {
            push_ctx_action(out, CanvasContextMenuAction::SelectionOpenColorRangeDialog);
        }
        if sharp_menu_item(ui, s.menu_sel_from_layer_alpha, None) {
            push_ctx_action(out, CanvasContextMenuAction::SelectionFromLayerAlpha);
        }
    }
}

fn render_ctx_move(
    ui: &mut Ui,
    props: &CanvasContextMenuProps<'_>,
    hits: &[CanvasContextMoveHitItem],
    s: &Strings,
    out: &mut CanvasContextMenuOutcome,
) {
    ui.set_width(214.0);
    if !hits.is_empty() {
        for (idx, hit) in hits.iter().enumerate() {
            if sharp_menu_selectable_item(ui, &hit.label, hit.selected) {
                push_ctx_action(out, CanvasContextMenuAction::MoveSelectHit(idx));
            }
        }
        if hits.len() >= 2 && sharp_menu_item(ui, s.ctx_select_all_objects_here, None) {
            push_ctx_action(out, CanvasContextMenuAction::MoveSelectAllHits);
        }
        sharp_menu_separator(ui);
    }
    for (label, shortcut, action) in [
        (
            s.menu_free_transform,
            Some("Ctrl+T"),
            CanvasContextMenuAction::MoveBeginFreeTransform,
        ),
        (
            s.menu_transform_each,
            Some("Ctrl+Alt+Shift+D"),
            CanvasContextMenuAction::OpenTransformEachDialog,
        ),
        (
            s.layer_ctx_duplicate,
            Some("Ctrl+J"),
            CanvasContextMenuAction::MoveDuplicateActiveLayer,
        ),
    ] {
        if sharp_menu_item(ui, label, shortcut) {
            push_ctx_action(out, action);
        }
    }
    sharp_menu_separator(ui);
    if sharp_menu_item(ui, s.ls_blending_options, None) {
        push_ctx_action(out, CanvasContextMenuAction::MoveOpenLayerStyleDialog);
    }
    if sharp_menu_item(ui, s.ls_copy_style, None) {
        push_ctx_action(out, CanvasContextMenuAction::MoveCopyLayerStyle);
    }
    if ui
        .add_enabled_ui(props.has_copied_layer_style, |ui| {
            sharp_menu_item(ui, s.ls_paste_style, None)
        })
        .inner
    {
        push_ctx_action(out, CanvasContextMenuAction::MovePasteLayerStyle);
    }
    if props.can_delete_active_layer && sharp_menu_item(ui, s.delete_layer, None) {
        push_ctx_action(out, CanvasContextMenuAction::MoveDeleteActiveLayer);
    }
}

fn render_ctx_select_shape(
    ui: &mut Ui,
    has_last_transform_each: bool,
    has_hit_text_item: bool,
    selected_count: usize,
    has_two_closed: bool,
    s: &Strings,
    out: &mut CanvasContextMenuOutcome,
) {
    ui.set_width(216.0);
    if has_hit_text_item {
        if sharp_menu_item(ui, s.menu_path_convert_text, None) {
            push_ctx_action(out, CanvasContextMenuAction::SelectShapeConvertTextToPath);
        }
        if sharp_menu_item(ui, s.ctx_rasterize_text, None) {
            push_ctx_action(out, CanvasContextMenuAction::SelectShapeRasterizeText);
        }
        sharp_menu_separator(ui);
    }
    if sharp_menu_item(ui, s.menu_transform_each, Some("Ctrl+Alt+Shift+D")) {
        push_ctx_action(out, CanvasContextMenuAction::OpenTransformEachDialog);
    }
    if has_last_transform_each && sharp_menu_item(ui, s.menu_transform_again, Some("Ctrl+Shift+T"))
    {
        push_ctx_action(out, CanvasContextMenuAction::SelectShapeTransformAgain);
    }
    if selected_count > 0 {
        sharp_menu_separator(ui);
        if has_two_closed {
            for (label, op) in [
                (s.menu_path_union, UiPathBooleanOp::Union),
                (s.menu_path_subtract, UiPathBooleanOp::Subtract),
                (s.menu_path_intersect, UiPathBooleanOp::Intersect),
                (s.menu_path_exclude, UiPathBooleanOp::Exclude),
            ] {
                if sharp_menu_item(ui, label, None) {
                    push_ctx_action(out, CanvasContextMenuAction::SelectShapeBoolean(op));
                }
            }
            sharp_menu_separator(ui);
        }
        for (label, action) in [
            (
                s.menu_path_expand_stroke,
                CanvasContextMenuAction::SelectShapeExpandStroke,
            ),
            (
                s.menu_path_offset_out,
                CanvasContextMenuAction::SelectShapeOffsetOut,
            ),
            (s.menu_path_join, CanvasContextMenuAction::SelectShapeJoin),
        ] {
            if sharp_menu_item(ui, label, None) {
                push_ctx_action(out, action);
            }
        }
        sharp_menu(ui, "Blend", |ui| {
            for (label, shortcut, op) in [
                ("Make Blend", Some("Ctrl+Alt+B"), UiBlendPathOp::Make),
                ("Blend Options...", None, UiBlendPathOp::OpenOptions),
            ] {
                if sharp_menu_item(ui, label, shortcut) {
                    push_ctx_action(out, CanvasContextMenuAction::SelectShapeBlendOp(op));
                }
            }
            sharp_menu_separator(ui);
            for (label, op) in [
                ("Replace Spine", UiBlendPathOp::ReplaceSpine),
                ("Reverse Spine", UiBlendPathOp::ReverseSpine),
                ("Reverse Front to Back", UiBlendPathOp::ReverseStack),
            ] {
                if sharp_menu_item(ui, label, None) {
                    push_ctx_action(out, CanvasContextMenuAction::SelectShapeBlendOp(op));
                }
            }
            sharp_menu_separator(ui);
            for (label, op) in [
                ("Expand Blend", UiBlendPathOp::Expand),
                ("Release Blend", UiBlendPathOp::Release),
            ] {
                if sharp_menu_item(ui, label, None) {
                    push_ctx_action(out, CanvasContextMenuAction::SelectShapeBlendOp(op));
                }
            }
        });
        if sharp_menu_item(ui, s.menu_path_to_selection, None) {
            push_ctx_action(out, CanvasContextMenuAction::SelectShapeToSelection);
        }
        sharp_menu_separator(ui);
        if sharp_menu_item(ui, s.menu_path_duplicate, Some("Ctrl+D")) {
            push_ctx_action(out, CanvasContextMenuAction::SelectShapeDuplicate);
        }
        if sharp_menu_item(ui, s.menu_path_delete, Some("Del")) {
            push_ctx_action(out, CanvasContextMenuAction::SelectShapeDelete);
        }
    }
}

fn render_ctx_direct_node(
    ui: &mut Ui,
    item_idx: usize,
    node_idx: usize,
    can_delete: bool,
    s: &Strings,
    out: &mut CanvasContextMenuOutcome,
) {
    ui.set_width(196.0);
    for (label, action) in [
        (
            s.ctx_toggle_smooth_node,
            CanvasContextMenuAction::DirectNodeToggleSmooth { item_idx, node_idx },
        ),
        (
            s.ctx_cusp_node,
            CanvasContextMenuAction::DirectNodeCusp { item_idx, node_idx },
        ),
        (
            s.ctx_split_segment,
            CanvasContextMenuAction::DirectNodeSplitSegment { item_idx, node_idx },
        ),
        (
            s.menu_path_cut_node,
            CanvasContextMenuAction::DirectNodeCutPath { item_idx, node_idx },
        ),
    ] {
        if sharp_menu_item(ui, label, None) {
            push_ctx_action(out, action);
        }
    }
    sharp_menu_separator(ui);
    if ui
        .add_enabled_ui(can_delete, |ui| {
            sharp_menu_item(ui, s.ctx_delete_node, Some("Del"))
        })
        .inner
    {
        push_ctx_action(
            out,
            CanvasContextMenuAction::DirectNodeDelete { item_idx, node_idx },
        );
    }
}

fn render_ctx_direct_segment(
    ui: &mut Ui,
    item_idx: usize,
    seg_idx: usize,
    click_doc: [f32; 2],
    s: &Strings,
    out: &mut CanvasContextMenuOutcome,
) {
    ui.set_width(210.0);
    for (label, action) in [
        (
            s.ctx_split_segment,
            CanvasContextMenuAction::DirectSegmentSplit {
                item_idx,
                seg_idx,
                click_doc,
            },
        ),
        (
            "Convert Segment to Line",
            CanvasContextMenuAction::DirectSegmentToLine { item_idx, seg_idx },
        ),
        (
            "Convert Segment to Curve",
            CanvasContextMenuAction::DirectSegmentToCurve { item_idx, seg_idx },
        ),
    ] {
        if sharp_menu_item(ui, label, None) {
            push_ctx_action(out, action);
        }
    }
    sharp_menu_separator(ui);
    if sharp_menu_item(ui, "Detach Segment", None) {
        push_ctx_action(
            out,
            CanvasContextMenuAction::DirectSegmentDetach { item_idx, seg_idx },
        );
    }
    if sharp_menu_item(ui, "Break / Delete Segment", Some("Del")) {
        push_ctx_action(
            out,
            CanvasContextMenuAction::DirectSegmentBreak { item_idx, seg_idx },
        );
    }
    sharp_menu_separator(ui);
    if sharp_menu_item(ui, s.ctx_toggle_closed_path, None) {
        push_ctx_action(
            out,
            CanvasContextMenuAction::DirectSegmentToggleClosed { item_idx },
        );
    }
}

fn render_ctx_direct_corner(
    ui: &mut Ui,
    item_id: u64,
    corner_idx: usize,
    current_radius: f32,
    s: &Strings,
    out: &mut CanvasContextMenuOutcome,
) {
    ui.set_width(216.0);
    if sharp_menu_item(ui, s.ctx_corner_reset, None) {
        push_ctx_action(
            out,
            CanvasContextMenuAction::DirectCornerReset {
                item_id,
                corner_idx,
            },
        );
    }
    if sharp_menu_item(ui, s.ctx_corner_apply_all, None) {
        push_ctx_action(
            out,
            CanvasContextMenuAction::DirectCornerApplyAll {
                item_id,
                current_radius,
            },
        );
    }
}

fn render_ctx_eyedropper(
    ui: &mut Ui,
    props: &CanvasContextMenuProps<'_>,
    sampled_hex: &str,
    s: &Strings,
    out: &mut CanvasContextMenuOutcome,
) {
    ui.set_width(204.0);
    let copy_lbl = format!("{} ({})", s.ctx_copy_hex, sampled_hex);
    if sharp_menu_item(ui, &copy_lbl, None) {
        push_ctx_action(
            out,
            CanvasContextMenuAction::EyedropperCopyHex(sampled_hex.to_owned()),
        );
    }
    sharp_menu_separator(ui);
    for (radius, lbl) in [
        (0u32, "1×1 Point"),
        (1u32, "3×3 Average"),
        (2u32, "5×5 Average"),
    ] {
        if sharp_menu_selectable_item(ui, lbl, props.eyedropper_sample_radius == radius) {
            push_ctx_action(
                out,
                CanvasContextMenuAction::EyedropperSetSampleRadius(radius),
            );
        }
    }
    sharp_menu_separator(ui);
    if sharp_menu_selectable_item(
        ui,
        s.ctx_sample_all_layers,
        props.eyedropper_sample_all_layers,
    ) {
        push_ctx_action(
            out,
            CanvasContextMenuAction::EyedropperToggleSampleAllLayers,
        );
    }
}

fn render_ctx_view_nav(
    ui: &mut Ui,
    view_mirrored: bool,
    s: &Strings,
    out: &mut CanvasContextMenuOutcome,
) {
    ui.set_width(196.0);
    for (label, shortcut, action) in [
        (
            s.fit_canvas,
            Some("Ctrl+0"),
            CanvasContextMenuAction::ViewFitCanvas,
        ),
        (
            s.actual_size,
            Some("Ctrl+1"),
            CanvasContextMenuAction::ViewActualSize,
        ),
        ("200%", None, CanvasContextMenuAction::ViewZoom200),
    ] {
        if sharp_menu_item(ui, label, shortcut) {
            push_ctx_action(out, action);
        }
    }
    sharp_menu_separator(ui);
    if sharp_menu_item(ui, s.reset_rotation, Some("Ctrl+Shift+0")) {
        push_ctx_action(out, CanvasContextMenuAction::ViewResetRotation);
    }
    if sharp_menu_selectable_item(ui, s.menu_mirror_view, view_mirrored) {
        push_ctx_action(out, CanvasContextMenuAction::ViewToggleMirror);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn studio_menubar_renders_cleanly_in_en_and_vi_without_panicking() {
        let ctx = egui::Context::default();
        let docs = [MenuBarDocItem {
            id: 1,
            title: "Canvas.ora".to_owned(),
            active: true,
        }];
        let plugins = [MenuBarPluginGroup {
            plugin_id: "rembg".to_owned(),
            plugin_name: "Remove Background".to_owned(),
            actions: vec![MenuBarPluginAction {
                plugin_id: "rembg".to_owned(),
                action_id: "run".to_owned(),
                label: "Remove Background...".to_owned(),
                group: None,
                enabled: true,
            }],
        }];
        let props = MenuBarProps {
            has_active_doc: true,
            active_doc_has_disk_path: true,
            active_doc_file_path: Some("/tmp/Canvas.ora"),
            active_doc_import_path: None,
            recent_files: &[],
            documents: &docs,
            can_undo: true,
            can_redo: false,
            has_selection: true,
            has_last_deselected: false,
            can_transform_again: false,
            layer_count: 2,
            selected_layer_count: 1,
            has_active_layer: true,
            active_layer_visible: true,
            active_layer_locked: false,
            active_layer_alpha_locked: false,
            can_rasterize_layer: true,
            can_crop_layer: true,
            can_rasterize_text: false,
            has_active_path: true,
            has_closed_path_pair: false,
            has_selected_text: false,
            show_selection_edges: true,
            quick_mask: false,
            mirrored_view: false,
            mirror_shortcut: "M",
            is_fullscreen: false,
            show_extras: true,
            show_rulers: true,
            show_grid: false,
            show_guides: true,
            show_pixel_grid: true,
            snap_enabled: true,
            smart_guides_enabled: true,
            guides_locked: false,
            has_guides: false,
            theme: UiThemeChoice::Dark,
            locale: UiLocale::En,
            canvas_only_mode: false,
            show_tool_rail: true,
            show_toolbar: true,
            show_right_sidebar: true,
            show_statusbar: true,
            tool_rail_two_columns: false,
            show_panel_titles: true,
            plugin_groups: &plugins,
        };

        for loc in [UiLocale::En, UiLocale::Vi] {
            let s = Strings::for_locale(loc);
            let mut intents = Vec::new();
            let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
                intents = render_studio_menubar(ui, &props, &s);
            });
            out.textures_delta.clear();
            assert!(intents.is_empty());
        }
    }

    #[test]
    fn canvas_context_menu_variants_render_cleanly_without_panicking() {
        let ctx = egui::Context::default();
        let presets = [QuickBrushPresetItem {
            id: "round_hard",
            name: "Hard Round",
            active: true,
        }];
        let kinds = [
            CanvasContextMenuKind::FreeTransform,
            CanvasContextMenuKind::SelectionTransform,
            CanvasContextMenuKind::Crop,
            CanvasContextMenuKind::GradientPreview,
            CanvasContextMenuKind::TextEdit,
            CanvasContextMenuKind::PenDraft,
            CanvasContextMenuKind::PolyLassoDraft,
            CanvasContextMenuKind::Guide {
                guide_id: 7,
                orientation: UiGuideOrientation::Vertical,
                pos_px: 120.0,
            },
            CanvasContextMenuKind::Ruler {
                orientation: UiGuideOrientation::Horizontal,
            },
            CanvasContextMenuKind::QuickBrush,
            CanvasContextMenuKind::Selection {
                has_selection: true,
            },
            CanvasContextMenuKind::Selection {
                has_selection: false,
            },
            CanvasContextMenuKind::Move {
                hits: vec![
                    CanvasContextMoveHitItem {
                        label: "Layer 1".to_owned(),
                        selected: true,
                    },
                    CanvasContextMoveHitItem {
                        label: "Shape 1".to_owned(),
                        selected: false,
                    },
                ],
            },
            CanvasContextMenuKind::SelectShape {
                has_hit_text_item: true,
                selected_count: 2,
                has_two_closed: true,
            },
            CanvasContextMenuKind::DirectSelectNode {
                item_idx: 0,
                node_idx: 1,
                can_delete: true,
            },
            CanvasContextMenuKind::DirectSelectSegment {
                item_idx: 0,
                seg_idx: 0,
                is_closed: true,
                click_doc: [32.0, 48.0],
            },
            CanvasContextMenuKind::DirectSelectCorner {
                item_id: 3,
                corner_idx: 0,
                current_radius: 12.0,
            },
            CanvasContextMenuKind::Eyedropper {
                sampled_hex: "#FF8800".to_owned(),
            },
            CanvasContextMenuKind::ViewNav,
        ];

        for loc in [UiLocale::En, UiLocale::Vi] {
            let s = Strings::for_locale(loc);
            for kind in &kinds {
                let props = CanvasContextMenuProps {
                    kind,
                    free_transform_mode: UiTransformMode::Free,
                    pen_draft_node_count: 3,
                    poly_lasso_point_count: 3,
                    show_guides: true,
                    guides_locked: false,
                    has_guides: true,
                    brush_size_px: 24.0,
                    brush_hardness_pct: 80.0,
                    brush_opacity_pct: 100.0,
                    brush_flow_pct: 100.0,
                    brush_presets: &presets,
                    can_reselect: true,
                    has_copied_layer_style: true,
                    can_delete_active_layer: true,
                    has_last_transform_each: true,
                    eyedropper_sample_radius: 1,
                    eyedropper_sample_all_layers: false,
                    view_mirrored: false,
                };
                let mut outcome = CanvasContextMenuOutcome::default();
                let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
                    outcome = render_canvas_context_menu(ui, &props, &s);
                });
                out.textures_delta.clear();
                assert!(outcome.actions.is_empty());
                assert!(!outcome.close_menu);
            }
        }
    }
}
