use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use comp_egui_kit::{
    AntiAliasingMode, DpiController, FileFilterSpec, PendingDialog, ThemeMode, paint_drop_overlay,
    poll_file_drop,
};
use egui::{
    CentralPanel, Color32, ColorImage, Context, CornerRadius, Frame, Key, Margin, Pos2, Rect,
    Sense, Stroke, StrokeKind, TextureHandle, TextureOptions, Ui, Vec2,
};
use fw_protocol::{ClientKind, Envelope};
use painter_core::engine::{
    ApplyOptions, ApplyTarget, AutoColorFilter, AutoContrastFilter, AutoLevelsFilter,
    BUILTIN_BRUSH_PRESETS, BezierNode, BrushMaskStrokeSession, BrushStrokeParams,
    BrushStrokeSession, DesaturateFilter, EditBlockReason, FillParams, FilterPreviewSession,
    FloatingTransformSession, Histogram256, HistoryTransaction, InvertFilter, OperationKind,
    PixelFilter, PixelPatchUndo, PixelRect, QuickTransformKind, SelectionMask, UndoDelta,
    VectorShapeItem, apply_quick_transform_to_layer, apply_rgba_patch, canvas_anchor_offset,
    clear_surface_pixels, compute_histogram_mask, compute_histogram_rgba, crop_mask, crop_rgba,
    default_apply_options, extract_rgba_patch, find_builtin_preset, flood_fill_rgba,
    proportional_brush_size, push_history_transaction, quick_transform_mask, quick_transform_rgba,
    rasterize_vector_item_rgba, render_gradient_mask, render_gradient_rgba,
    render_vector_layer_rgba, resize_canvas_mask, resize_canvas_rgba, resize_image_mask,
    resize_image_rgba, resolve_apply_targets, sample_color_average, split_segment_at_midpoint,
};
use painter_host::StartedHost;
use painter_protocol::{
    AntiAliasingPref, AppCommand, AppState, BackgroundMode, BitDepth, BlendMode,
    BrushSmoothingMode, BrushTipShape, ColorModel, ColorProfile, DocumentTab, FontPreset,
    LayerColorLabel, LayerItem, LayerNodeKind, Locale, MeasurementUnit, PreferencesState,
    ResampleFilter, SelectionOp, ShapeKind, ThemePref, ToolId,
};

use crate::drawing_tools::{
    EyedropperToolState, FillToolState, GradientToolState, PenNodeDragTarget, PenToolMode,
    PenToolState, ShapeToolState, compute_quick_brush_size, hit_test_vector_item,
    hit_test_vector_node_or_handle, is_brush_resize_tool, is_quick_sampler_host_tool,
    move_vector_node_or_handle, paint_gradient_drag_preview, paint_pen_draft_overlay,
    paint_vector_edit_overlay, paint_vector_item_preview, render_eyedropper_options,
    render_fill_options, render_gradient_options, render_pen_options, render_shape_options,
    shape_kind_label, snap_angle_15_deg, toggle_node_smooth,
};

use crate::filters::{
    ActiveFilterDialog, FilterDialogKind, block_reason_message, format_target_summary,
    render_filter_dialog_body, with_borrowed_layer_buffers,
};
use crate::io::{
    OraLayerExport, composite_flat_rgba8, export_raster_atomic, open_document_path, save_ora_atomic,
};
use crate::screen_picker::PendingScreenColorPick;
use crate::selection_ui::{
    SelectionModifyDialog, SelectionModifyKind, TOOL_RAIL_GROUPS, compute_marquee_rect,
    paint_ellipse_preview, paint_polygonal_lasso_preview, tool_display_name,
};
use crate::size_dialogs::{
    CanvasSizeDialog, CropAspectMode, CropHandle, CropToolState, FreeTransformState,
    ImageResizeMode, ImageSizeDialog, MoveToolDragState, SizeDialogColorTarget, TransformDragMode,
    apply_crop_handle_drag, apply_transform_drag, cursor_for_crop_handle,
    cursor_for_transform_mode, hit_test_crop_handle, hit_test_transform_handle,
    paint_canvas_size_preview, paint_image_size_preview, rect_from_new_crop_drag,
};
use painter_ui_components::{
    BrushPresetUiItem, ButtonVariant, CanvasViewState, ColorPickTarget, ColorPickerDialogState,
    DocBgMode, DocBitDepth, DocColorModel, DocColorProfile, DocTabItem, DocUnit, EmbeddedFont,
    EmbeddedFontManager, KritaLayerRowSpec, NewDocumentDialogState, NewDocumentDraft,
    NewDocumentPersistence, PainterIcon, PanelTabSpec, SharpDialogSpec, SharpDialogState,
    SharpThemeController, Strings, UiAnchor3x3, UiLocale, ZOOM_CLICK_SLOP_PX,
    ZOOM_DRAG_FACTOR_PER_PX, background_layer_row, brush_preset_picker, color_channel_slider,
    color_cube_picker, display_texture_filter, dock_panel, dock_panel_flex,
    dock_panel_with_header_action, dock_sidebar_right, dock_tool_rail_left_with_toggle,
    document_tab_bar, enable_svg_icons, fg_bg_swatch_pair, format_bytes_human, hsv_to_rgb,
    krita_layer_row, layer_row_tinted, menubar_strip, next_zoom_ladder_step,
    paint_brush_cursor_outline, paint_brush_size_hud, paint_compass_hud, paint_crop_overlay,
    paint_doc_quad, paint_dynamic_rulers, paint_eyedropper_ring, paint_pixel_grid,
    paint_selection_marching_ants, paint_svg_icon, paint_transform_overlay, rgb_to_hsv,
    setting_row, sharp_button, sharp_checkbox, sharp_dropdown, sharp_icon_button,
    sharp_inline_slider_row, sharp_menu, sharp_menu_item, sharp_menu_selectable_item,
    sharp_menu_separator, sharp_modal_dialog, sharp_palette, sharp_scrubber,
    sharp_segmented_control, sharp_tool_button_flyout, sharp_value_toggle_button,
    show_color_picker_dialog, show_new_document_dialog, status_bar_strip, status_zoom_control,
    tool_rail_group_divider, toolbar_divider, toolbar_strip, vertical_spring_reserved,
};

static REQ_SEQ: AtomicU64 = AtomicU64::new(1);

const PRESET_SWATCHES: [[u8; 3]; 16] = [
    [0x00, 0x00, 0x00],
    [0x40, 0x40, 0x40],
    [0x80, 0x80, 0x80],
    [0xc0, 0xc0, 0xc0],
    [0xff, 0xff, 0xff],
    [0xef, 0x44, 0x44],
    [0xf9, 0x73, 0x16],
    [0xf5, 0x9e, 0x0b],
    [0xea, 0xb3, 0x08],
    [0x22, 0xc5, 0x5e],
    [0x14, 0xb8, 0xa6],
    [0x06, 0xb6, 0xd4],
    [0x3b, 0x82, 0xf6],
    [0x63, 0x66, 0xf1],
    [0xa8, 0x55, 0xf7],
    [0xec, 0x48, 0x99],
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PrefTab {
    Appearance,
    Workspace,
}

struct PathItem {
    id: u64,
    name: String,
    visible: bool,
    locked: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum LayerSliderDrawer {
    None,
    Opacity,
    Fill,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ColorPanelView {
    HueCube,
    RgbSliders,
    HsbSliders,
    CmykSliders,
}

pub struct PainterGuiApp {
    rt: tokio::runtime::Handle,
    host: StartedHost,
    is_dev: bool,
    dpi: DpiController,
    fonts: EmbeddedFontManager,
    theme: SharpThemeController,

    // Right sidebar panel UI state (Patchy 3-section stack)
    color_panel_tab: usize,
    color_panel_collapsed: bool,
    color_panel_view: ColorPanelView,
    custom_swatches: Vec<[u8; 3]>,
    layers_group_tab: usize,
    layers_panel_collapsed: bool,
    layer_slider_drawer: LayerSliderDrawer,
    channel_visible: [bool; 4],
    channel_locked: [bool; 4],
    active_channel_idx: usize,
    paths_list: Vec<PathItem>,
    next_path_id: u64,
    active_path_idx: usize,
    bottom_panel_tab: usize,
    bottom_panel_collapsed: bool,
    layer_filter: String,
    renaming_layer_id: Option<u64>,
    renaming_layer_buf: String,
    hex_input: String,
    bg_hex_input: String,
    last_fg_for_hex: [u8; 3],

    // Canvas interaction, live Tier 1 BrushStrokeSession, SelectionMask & Patch Undo
    views_by_doc: HashMap<u64, CanvasViewState>,
    selections_by_doc: HashMap<u64, SelectionMask>,
    last_viewport_rect: Rect,
    cursor_canvas_pos: Option<Pos2>,
    active_brush_session: Option<BrushStrokeSession>,
    active_mask_stroke: Option<BrushMaskStrokeSession>,
    last_brush_end_pt: Option<(u64, Pos2)>,
    brush_preset_filter: String,
    marquee_drag: Option<(Pos2, Pos2, Pos2)>,
    marquee_drag_op: SelectionOp,
    lasso_points: Vec<Pos2>,
    lasso_drag_op: SelectionOp,
    marquee_ellipse_mode: bool,
    lasso_polygonal_mode: bool,
    polygonal_lasso_points: Vec<(f32, f32)>,
    polygonal_lasso_op: SelectionOp,
    selection_anti_alias: bool,
    selection_feather_px: f32,
    wand_contiguous: bool,
    wand_sample_all_layers: bool,
    show_selection_edges: bool,
    last_deselected_by_doc: HashMap<u64, Vec<u8>>,
    active_selection_modify_dialog: Option<SelectionModifyDialog>,
    undo_stack: Vec<HistoryTransaction>,
    redo_stack: Vec<HistoryTransaction>,
    zoom_drag_start: Option<Pos2>,
    zoom_drag_current: Option<Pos2>,
    zoom_scrub_active: bool,
    krita_zoom_anchor: Option<Pos2>,
    brush_resize_anchor: Option<(Pos2, f32)>,
    rotate_drag_active: bool,
    rotate_start_pointer_angle: f64,
    rotate_start_view_angle: f64,

    // Preferences dialog state
    pref_open: bool,
    pref_tab: PrefTab,
    pref_draft: PreferencesState,
    pref_live_preview: bool,
    pref_dialog_state: SharpDialogState,

    // About dialog state
    about_open: bool,
    about_dialog_state: SharpDialogState,

    // New Document dialog (Patchy + Krita)
    new_doc_open: bool,
    new_doc_state: NewDocumentDialogState,
    new_doc_persistence: NewDocumentPersistence,

    // Patchy Color Picker dialog (Foreground / Background) + OS Screen Color Picker
    color_picker_open: bool,
    color_picker_target: ColorPickTarget,
    color_picker_state: ColorPickerDialogState,
    custom_color_target: Option<SizeDialogColorTarget>,
    screen_color_pick: PendingScreenColorPick,

    // Native OS File Dialogs & Layer Pixel Buffers
    open_dialog: PendingDialog<Vec<PathBuf>>,
    save_ora_dialog: PendingDialog<Option<PathBuf>>,
    export_dialog: PendingDialog<Option<PathBuf>>,
    layer_pixels: HashMap<u64, (u32, u32, Vec<u8>)>,
    layer_textures: HashMap<u64, TextureHandle>,
    quick_mask_textures: HashMap<u64, TextureHandle>,
    active_filter_dialog: Option<ActiveFilterDialog>,
    active_canvas_size_dialog: Option<CanvasSizeDialog>,
    active_image_size_dialog: Option<ImageSizeDialog>,
    crop_tool: CropToolState,
    free_transform: Option<FreeTransformState>,
    move_drag: Option<MoveToolDragState>,
    vector_layers: HashMap<u64, Vec<VectorShapeItem>>,
    next_vector_item_id: u64,
    eyedropper_tool: EyedropperToolState,
    fill_tool: FillToolState,
    gradient_tool: GradientToolState,
    shape_tool: ShapeToolState,
    pen_tool: PenToolState,
    status_notice: Option<String>,
}

impl PainterGuiApp {
    pub fn new(
        cc: &eframe::CreationContext<'_>,
        rt: tokio::runtime::Handle,
        host: StartedHost,
        is_dev: bool,
    ) -> Self {
        Self::from_ctx(&cc.egui_ctx, rt, host, is_dev)
    }

    pub fn from_ctx(
        egui_ctx: &Context,
        rt: tokio::runtime::Handle,
        host: StartedHost,
        is_dev: bool,
    ) -> Self {
        enable_svg_icons(egui_ctx);
        let initial = host.core.latest_snapshot();
        let hex_input = format!(
            "{:02X}{:02X}{:02X}",
            initial.fg_color[0], initial.fg_color[1], initial.fg_color[2]
        );
        let new_doc_persistence = load_new_doc_persistence(&host.paths.config_dir);
        Self {
            rt,
            host,
            is_dev,
            dpi: DpiController::detect_host(),
            fonts: EmbeddedFontManager::new(),
            theme: SharpThemeController::new(),
            color_panel_tab: 0,
            color_panel_collapsed: false,
            color_panel_view: ColorPanelView::HueCube,
            custom_swatches: PRESET_SWATCHES.to_vec(),
            layers_group_tab: 0,
            layers_panel_collapsed: false,
            layer_slider_drawer: LayerSliderDrawer::None,
            channel_visible: [true; 4],
            channel_locked: [false; 4],
            active_channel_idx: 0,
            paths_list: vec![PathItem {
                id: 1,
                name: "Work Path".to_owned(),
                visible: true,
                locked: false,
            }],
            next_path_id: 2,
            active_path_idx: 0,
            bottom_panel_tab: 0,
            bottom_panel_collapsed: true,
            layer_filter: String::new(),
            renaming_layer_id: None,
            renaming_layer_buf: String::new(),
            hex_input,
            bg_hex_input: "FFFFFF".to_owned(),
            last_fg_for_hex: initial.fg_color,
            views_by_doc: HashMap::new(),
            selections_by_doc: HashMap::new(),
            last_viewport_rect: Rect::from_min_size(Pos2::ZERO, Vec2::new(900.0, 650.0)),
            cursor_canvas_pos: None,
            active_brush_session: None,
            active_mask_stroke: None,
            last_brush_end_pt: None,
            brush_preset_filter: String::new(),
            marquee_drag: None,
            marquee_drag_op: SelectionOp::Replace,
            lasso_points: Vec::new(),
            lasso_drag_op: SelectionOp::Replace,
            marquee_ellipse_mode: false,
            lasso_polygonal_mode: false,
            polygonal_lasso_points: Vec::new(),
            polygonal_lasso_op: SelectionOp::Replace,
            selection_anti_alias: true,
            selection_feather_px: 0.0,
            wand_contiguous: true,
            wand_sample_all_layers: false,
            show_selection_edges: true,
            last_deselected_by_doc: HashMap::new(),
            active_selection_modify_dialog: None,
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
            zoom_drag_start: None,
            zoom_drag_current: None,
            zoom_scrub_active: false,
            krita_zoom_anchor: None,
            brush_resize_anchor: None,
            rotate_drag_active: false,
            rotate_start_pointer_angle: 0.0,
            rotate_start_view_angle: 0.0,
            pref_open: false,
            pref_tab: PrefTab::Appearance,
            pref_draft: initial.preferences.clone(),
            pref_live_preview: initial.preferences.live_preview_default,
            pref_dialog_state: SharpDialogState::new(
                Vec2::new(560.0, 380.0),
                Vec2::new(430.0, 260.0),
            ),
            about_open: false,
            about_dialog_state: SharpDialogState::new(
                Vec2::new(440.0, 240.0),
                Vec2::new(340.0, 200.0),
            ),
            new_doc_open: false,
            new_doc_state: NewDocumentDialogState::default(),
            new_doc_persistence,
            color_picker_open: false,
            color_picker_target: ColorPickTarget::Foreground,
            color_picker_state: ColorPickerDialogState::default(),
            custom_color_target: None,
            screen_color_pick: PendingScreenColorPick::new(),
            open_dialog: PendingDialog::new(),
            save_ora_dialog: PendingDialog::new(),
            export_dialog: PendingDialog::new(),
            layer_pixels: HashMap::new(),
            layer_textures: HashMap::new(),
            quick_mask_textures: HashMap::new(),
            active_filter_dialog: None,
            active_canvas_size_dialog: None,
            active_image_size_dialog: None,
            crop_tool: CropToolState::default(),
            free_transform: None,
            move_drag: None,
            vector_layers: HashMap::new(),
            next_vector_item_id: 1,
            eyedropper_tool: EyedropperToolState::default(),
            fill_tool: FillToolState::default(),
            gradient_tool: GradientToolState::new(initial.fg_color, initial.bg_color),
            shape_tool: ShapeToolState::default(),
            pen_tool: PenToolState::default(),
            status_notice: None,
        }
    }

    fn dispatch(&self, cmd: AppCommand) {
        let req_id = format!("gui-{}", REQ_SEQ.fetch_add(1, Ordering::Relaxed));
        let env = Envelope::new(req_id, ClientKind::Gui, cmd);
        let core = self.host.core.clone();
        let _ = self.rt.block_on(core.dispatch(env));
    }

    fn open_preferences(&mut self, state: &AppState) {
        self.pref_draft = state.preferences.clone();
        self.pref_live_preview = state.preferences.live_preview_default;
        self.pref_dialog_state.request_auto_fit();
        self.pref_open = true;
    }

    fn open_new_document(&mut self, state: &AppState) {
        let next_n = state.documents.len() + 1;
        self.new_doc_state
            .open(format!("Untitled-{next_n}"), &self.new_doc_persistence);
        self.new_doc_open = true;
    }

    fn open_color_picker(&mut self, target: ColorPickTarget, state: &AppState) {
        let initial = match target {
            ColorPickTarget::Foreground => state.fg_color,
            ColorPickTarget::Background => state.bg_color,
        };
        self.custom_color_target = None;
        self.color_picker_target = target;
        self.color_picker_state
            .open(initial, target == ColorPickTarget::Foreground);
        self.color_picker_open = true;
    }

    fn open_size_dialog_color_picker(
        &mut self,
        target: SizeDialogColorTarget,
        initial_rgb: [u8; 3],
    ) {
        self.custom_color_target = Some(target);
        self.color_picker_state.open(initial_rgb, true);
        self.color_picker_open = true;
    }

    fn dispatch_new_document_draft(&self, draft: &NewDocumentDraft) {
        self.dispatch(AppCommand::NewDocument {
            title: Some(draft.name.clone()),
            width: Some(draft.width_px),
            height: Some(draft.height_px),
            dpi: Some(draft.ppi),
            unit: Some(map_doc_unit(draft.unit)),
            color_model: Some(map_color_model(draft.color_model)),
            bit_depth: Some(map_bit_depth(draft.bit_depth)),
            color_profile: Some(map_color_profile(draft.color_profile)),
            background_mode: Some(map_bg_mode(draft.bg_mode)),
            background_rgba: Some(draft.bg_preset.rgba()),
            add_empty_layer: Some(draft.add_empty_layer),
        });
    }

    fn trigger_open_dialog(&self, ctx: &Context) {
        let filters = vec![
            FileFilterSpec::new(
                "All Supported Images & OpenRaster",
                &[
                    "ora", "png", "jpg", "jpeg", "webp", "bmp", "tif", "tiff", "gif", "qoi", "tga",
                    "ico", "psd", "jxl", "avif", "heic", "heif", "svg",
                ],
            ),
            FileFilterSpec::new("OpenRaster Project (.ora)", &["ora"]),
            FileFilterSpec::new(
                "Raster Images",
                &[
                    "png", "jpg", "jpeg", "webp", "bmp", "tif", "tiff", "gif", "qoi",
                ],
            ),
        ];
        self.open_dialog
            .open_files(ctx, "Open Image / OpenRaster", None, filters);
    }

    fn trigger_save_ora_dialog(&self, ctx: &Context, doc: &DocumentTab) {
        let default_name = format!("{}.ora", doc.title);
        let starting_dir = doc
            .file_path
            .as_deref()
            .or(doc.import_path.as_deref())
            .and_then(|p| Path::new(p).parent().map(Path::to_path_buf));
        let filters = vec![FileFilterSpec::new("OpenRaster Project (.ora)", &["ora"])];
        self.save_ora_dialog.save_file(
            ctx,
            "Save As OpenRaster (.ora)",
            starting_dir,
            Some(default_name),
            filters,
        );
    }

    fn trigger_export_dialog(&self, ctx: &Context, doc: &DocumentTab) {
        let default_name = format!("{}.png", doc.title);
        let starting_dir = doc
            .import_path
            .as_deref()
            .or(doc.file_path.as_deref())
            .and_then(|p| Path::new(p).parent().map(Path::to_path_buf));
        let filters = vec![
            FileFilterSpec::new("PNG Image (.png)", &["png"]),
            FileFilterSpec::new("JPEG Image (.jpg, .jpeg)", &["jpg", "jpeg"]),
            FileFilterSpec::new("WebP Image (.webp)", &["webp"]),
            FileFilterSpec::new("TIFF Image (.tiff)", &["tiff", "tif"]),
            FileFilterSpec::new("BMP Image (.bmp)", &["bmp"]),
            FileFilterSpec::new("QOI Image (.qoi)", &["qoi"]),
        ];
        self.export_dialog.save_file(
            ctx,
            "Export Image",
            starting_dir,
            Some(default_name),
            filters,
        );
    }

    fn open_path_into_workspace(&mut self, path: &Path) {
        match open_document_path(path) {
            Ok(loaded) => {
                let path_str = loaded.source_path.to_string_lossy().into_owned();
                let (file_path, import_path) = if loaded.is_ora {
                    (Some(path_str.clone()), None)
                } else {
                    (None, Some(path_str.clone()))
                };
                let layer_items: Vec<LayerItem> = loaded
                    .layers
                    .iter()
                    .map(|l| {
                        let mut item =
                            LayerItem::new_of_kind(0, LayerNodeKind::Paint, l.name.clone(), None);
                        item.visible = l.visible;
                        item.opacity_pct = l.opacity_pct;
                        item.blend_mode = l.blend_mode;
                        item
                    })
                    .collect();
                self.dispatch(AppCommand::OpenDocument {
                    title: loaded.title.clone(),
                    width: loaded.width,
                    height: loaded.height,
                    dpi: loaded.dpi,
                    file_path,
                    import_path,
                    background_rgba: Some(loaded.background_rgba),
                    layers: layer_items,
                });
                // Associate decoded RGBA8 pixel buffers with the newly assigned core layer IDs
                let next_state = self.host.core.latest_snapshot();
                if let Some(doc) = next_state.active_document() {
                    for (item, pix) in doc.layers.iter().zip(loaded.layers) {
                        self.layer_pixels
                            .insert(item.id, (pix.width, pix.height, pix.rgba8));
                        self.layer_textures.remove(&item.id);
                    }
                }
                self.status_notice = Some(format!("Opened {}", loaded.title));
            }
            Err(err) => {
                self.status_notice = Some(format!("Open failed: {err}"));
            }
        }
    }

    fn build_doc_layer_buffers(
        &self,
        doc: &DocumentTab,
    ) -> Vec<(String, bool, u8, BlendMode, Vec<u8>)> {
        let byte_len = (doc.width as usize) * (doc.height as usize) * 4;
        let mut result = Vec::with_capacity(doc.layers.len());
        for layer in &doc.layers {
            if layer.kind.is_group() || layer.kind.is_mask() {
                continue;
            }
            let pixel_src_id = if layer.kind == LayerNodeKind::Clone {
                layer.clone_source_id.unwrap_or(layer.id)
            } else {
                layer.id
            };
            let buf = if layer.kind == LayerNodeKind::Fill
                && let Some(fill) = layer.fill_rgba
            {
                let mut b = vec![0u8; byte_len];
                for px in b.as_chunks_mut::<4>().0 {
                    *px = fill;
                }
                b
            } else if let Some((w, h, pixels)) = self.layer_pixels.get(&pixel_src_id)
                && *w == doc.width
                && *h == doc.height
            {
                pixels.clone()
            } else {
                vec![0u8; byte_len]
            };

            result.push((
                layer.name.clone(),
                is_layer_effectively_visible(&doc.layers, layer),
                layer.opacity_pct,
                layer.blend_mode,
                buf,
            ));
        }
        result
    }

    fn alloc_vector_item_id(&mut self) -> u64 {
        let id = self.next_vector_item_id;
        self.next_vector_item_id = self.next_vector_item_id.saturating_add(1);
        id
    }

    fn composite_doc_buffer(&self, doc: &DocumentTab) -> Vec<u8> {
        let owned_layers = self.build_doc_layer_buffers(doc);
        let exports: Vec<OraLayerExport<'_>> = owned_layers
            .iter()
            .map(|(name, vis, op, bm, buf)| OraLayerExport {
                name,
                visible: *vis,
                opacity_pct: *op,
                blend_mode: *bm,
                rgba8: buf,
            })
            .collect();
        composite_flat_rgba8(doc.width, doc.height, doc.background_rgba, &exports)
    }

    fn sample_canvas_color(
        &mut self,
        doc: &DocumentTab,
        doc_pt: Pos2,
        use_cache: bool,
    ) -> Option<[u8; 3]> {
        let sx = doc_pt.x.floor() as i32;
        let sy = doc_pt.y.floor() as i32;
        if sx < 0 || sy < 0 || (sx as u32) >= doc.width || (sy as u32) >= doc.height {
            return None;
        }
        let radius = self.eyedropper_tool.sample_radius;
        if self.eyedropper_tool.sample_all_layers {
            if use_cache {
                let needs_build = self
                    .eyedropper_tool
                    .cached_composite
                    .as_ref()
                    .is_none_or(|(did, _)| *did != doc.id);
                if needs_build {
                    let comp = self.composite_doc_buffer(doc);
                    self.eyedropper_tool.cached_composite = Some((doc.id, comp));
                }
                if let Some((_, comp)) = self.eyedropper_tool.cached_composite.as_ref() {
                    return Some(sample_color_average(
                        comp, doc.width, doc.height, sx as u32, sy as u32, radius,
                    ));
                }
            }
            let comp = self.composite_doc_buffer(doc);
            return Some(sample_color_average(
                &comp, doc.width, doc.height, sx as u32, sy as u32, radius,
            ));
        }

        let active_is_paint = doc
            .layers
            .iter()
            .find(|l| l.id == doc.active_layer_id)
            .is_some_and(|l| l.kind == LayerNodeKind::Paint);
        if active_is_paint
            && let Some((w, h, pixels)) = self.layer_pixels.get(&doc.active_layer_id)
            && *w == doc.width
            && *h == doc.height
        {
            let off = ((sy as usize) * (doc.width as usize) + (sx as usize)) * 4;
            if pixels.get(off + 3).copied().unwrap_or(0) > 0 {
                return Some(sample_color_average(
                    pixels, doc.width, doc.height, sx as u32, sy as u32, radius,
                ));
            }
        }
        let [br, bg, bb, _] = doc.background_rgba;
        Some([br, bg, bb])
    }

    fn check_shape_or_pen_target(
        &self,
        doc: &DocumentTab,
    ) -> Result<LayerNodeKind, EditBlockReason> {
        let Some(layer) = doc.layers.iter().find(|l| l.id == doc.active_layer_id) else {
            return Err(EditBlockReason::NoActiveLayer);
        };
        if !is_layer_effectively_visible(&doc.layers, layer) {
            return Err(EditBlockReason::LayerHidden);
        }
        if layer.locked {
            return Err(EditBlockReason::LayerLocked);
        }
        match layer.kind {
            LayerNodeKind::Paint | LayerNodeKind::Vector => Ok(layer.kind),
            kind if kind.is_group() => Err(EditBlockReason::GroupNotPaintable),
            _ => Err(EditBlockReason::NonRasterLayer),
        }
    }

    fn check_vector_edit_target(&self, doc: &DocumentTab) -> Result<u64, EditBlockReason> {
        let Some(layer) = doc.layers.iter().find(|l| l.id == doc.active_layer_id) else {
            return Err(EditBlockReason::NoActiveLayer);
        };
        if !is_layer_effectively_visible(&doc.layers, layer) {
            return Err(EditBlockReason::LayerHidden);
        }
        if layer.locked {
            return Err(EditBlockReason::LayerLocked);
        }
        if layer.kind == LayerNodeKind::Vector {
            Ok(layer.id)
        } else if layer.kind.is_group() {
            Err(EditBlockReason::GroupNotPaintable)
        } else {
            Err(EditBlockReason::NonRasterLayer)
        }
    }

    fn snapshot_layer_pixels(&self, doc: &DocumentTab, layer_id: u64) -> Vec<u8> {
        let byte_len = (doc.width as usize) * (doc.height as usize) * 4;
        self.layer_pixels
            .get(&layer_id)
            .filter(|(w, h, _)| *w == doc.width && *h == doc.height)
            .map(|(_, _, p)| p.clone())
            .unwrap_or_else(|| vec![0u8; byte_len])
    }

    fn rerender_vector_layer(
        &mut self,
        doc: &DocumentTab,
        layer_id: u64,
        before_pixels: Option<Vec<u8>>,
        undo_label: Option<&str>,
    ) {
        let items = self
            .vector_layers
            .get(&layer_id)
            .map(Vec::as_slice)
            .unwrap_or(&[]);
        let rendered = render_vector_layer_rgba(items, doc.width, doc.height);
        self.layer_pixels
            .insert(layer_id, (doc.width, doc.height, rendered.clone()));
        self.reupload_layer_texture_full(layer_id);

        if let (Some(before), Some(label)) = (before_pixels, undo_label)
            && before != rendered
        {
            let rect = PixelRect {
                x0: 0,
                y0: 0,
                x1: doc.width,
                y1: doc.height,
            };
            self.push_pixel_undo(
                label,
                PixelPatchUndo {
                    doc_id: doc.id,
                    layer_id,
                    rect,
                    before,
                    after: rendered,
                },
            );
            self.dispatch(AppCommand::MarkDirty { id: doc.id });
        }
    }

    fn commit_vector_or_paint_item(
        &mut self,
        doc: &DocumentTab,
        item: VectorShapeItem,
        label: &str,
        s: &Strings,
    ) {
        match self.check_shape_or_pen_target(doc) {
            Err(reason) => {
                self.status_notice = Some(block_reason_message(s, reason).to_owned());
            }
            Ok(LayerNodeKind::Vector) => {
                let lid = doc.active_layer_id;
                let before = self.snapshot_layer_pixels(doc, lid);
                let items = self.vector_layers.entry(lid).or_default();
                items.push(item);
                let new_idx = items.len().saturating_sub(1);
                self.pen_tool.selected_item_idx = Some(new_idx);
                self.pen_tool.selected_node_idx = None;
                self.rerender_vector_layer(doc, lid, Some(before), Some(label));
            }
            Ok(LayerNodeKind::Paint) => {
                let lid = doc.active_layer_id;
                let alpha_locked = doc
                    .layers
                    .iter()
                    .find(|l| l.id == lid)
                    .is_some_and(|l| l.alpha_locked);
                let byte_len = (doc.width as usize) * (doc.height as usize) * 4;
                let buf = &mut self
                    .layer_pixels
                    .entry(lid)
                    .or_insert_with(|| (doc.width, doc.height, vec![0u8; byte_len]))
                    .2;
                let sel_ref = self.selections_by_doc.get(&doc.id);
                if let Some(undo) = rasterize_vector_item_rgba(
                    doc.id,
                    lid,
                    &item,
                    buf,
                    doc.width,
                    doc.height,
                    sel_ref,
                    alpha_locked,
                ) {
                    let dirty = undo.rect;
                    self.update_layer_texture_partial(lid, dirty);
                    self.push_pixel_undo(label, undo);
                    self.dispatch(AppCommand::MarkDirty { id: doc.id });
                }
            }
            Ok(_) => {}
        }
    }

    fn commit_pen_draft(&mut self, doc: &DocumentTab, state: &AppState, closed: bool, s: &Strings) {
        let id = self.alloc_vector_item_id();
        if let Some(item) =
            self.pen_tool
                .build_draft_item(id, closed, state.fg_color, state.bg_color)
        {
            self.pen_tool.clear_draft();
            self.commit_vector_or_paint_item(doc, item, "Pen Path", s);
        } else {
            self.pen_tool.clear_draft();
        }
    }

    fn save_document_to_ora(&mut self, doc: &DocumentTab, target: &Path) {
        let mut path = target.to_path_buf();
        if path.extension().is_none() {
            path.set_extension("ora");
        }
        let owned_layers = self.build_doc_layer_buffers(doc);
        let exports: Vec<OraLayerExport<'_>> = owned_layers
            .iter()
            .map(|(name, vis, op, bm, buf)| OraLayerExport {
                name,
                visible: *vis,
                opacity_pct: *op,
                blend_mode: *bm,
                rgba8: buf,
            })
            .collect();
        match save_ora_atomic(
            &path,
            doc.width,
            doc.height,
            doc.dpi,
            doc.background_rgba,
            &exports,
        ) {
            Ok(()) => {
                let title = path.file_stem().and_then(|s| s.to_str()).map(str::to_owned);
                self.dispatch(AppCommand::MarkSaved {
                    id: doc.id,
                    file_path: Some(path.to_string_lossy().into_owned()),
                    title,
                });
                self.status_notice = Some(format!(
                    "Saved {}",
                    path.file_name()
                        .and_then(|s| s.to_str())
                        .unwrap_or("document.ora")
                ));
            }
            Err(err) => {
                self.status_notice = Some(format!("Save failed: {err}"));
            }
        }
    }

    fn export_document_to_raster(&mut self, doc: &DocumentTab, target: &Path, mark_saved: bool) {
        let owned_layers = self.build_doc_layer_buffers(doc);
        let exports: Vec<OraLayerExport<'_>> = owned_layers
            .iter()
            .map(|(name, vis, op, bm, buf)| OraLayerExport {
                name,
                visible: *vis,
                opacity_pct: *op,
                blend_mode: *bm,
                rgba8: buf,
            })
            .collect();
        let flat = composite_flat_rgba8(doc.width, doc.height, doc.background_rgba, &exports);
        match export_raster_atomic(target, doc.width, doc.height, &flat) {
            Ok(()) => {
                if mark_saved {
                    self.dispatch(AppCommand::MarkSaved {
                        id: doc.id,
                        file_path: None,
                        title: None,
                    });
                }
                let action = if mark_saved { "Overwrote" } else { "Exported" };
                self.status_notice = Some(format!(
                    "{action} {}",
                    target
                        .file_name()
                        .and_then(|s| s.to_str())
                        .unwrap_or("image")
                ));
            }
            Err(err) => {
                self.status_notice = Some(format!("Export failed: {err}"));
            }
        }
    }

    fn poll_io_dialogs_and_drops(&mut self, ui: &Ui, state: &AppState) {
        let ctx = ui.ctx();
        if let Some(paths) = self.open_dialog.poll() {
            for p in paths {
                self.open_path_into_workspace(&p);
            }
        }
        if let Some(Some(path)) = self.save_ora_dialog.poll()
            && let Some(doc) = state.active_document()
        {
            self.save_document_to_ora(doc, &path);
        }
        if let Some(Some(path)) = self.export_dialog.poll()
            && let Some(doc) = state.active_document()
        {
            self.export_document_to_raster(doc, &path, false);
        }
        let drop = poll_file_drop(ctx);
        if drop.hovering_count > 0 {
            paint_drop_overlay(
                ui,
                ctx.content_rect(),
                &format!(
                    "Drop {} file(s) to open in Photon Painter",
                    drop.hovering_count
                ),
            );
        }
        for p in drop.dropped_paths {
            self.open_path_into_workspace(&p);
        }
    }

    fn active_doc_size(state: &AppState) -> Option<(u64, Vec2)> {
        state
            .active_document()
            .map(|d| (d.id, Vec2::new(d.width as f32, d.height as f32)))
    }

    fn sync_core_zoom_pct(&self, view_pct: f64) {
        self.dispatch(AppCommand::SetZoom {
            zoom_pct: view_pct.round().clamp(1.0, 12800.0) as u32,
        });
    }

    fn step_active_zoom(&mut self, ctx: &Context, state: &AppState, zoom_in: bool) {
        if let Some((id, doc_size)) = Self::active_doc_size(state) {
            let ppp = ctx.pixels_per_point();
            let vp = self.last_viewport_rect;
            let pct = {
                let view = self.views_by_doc.entry(id).or_default();
                let next = next_zoom_ladder_step(view.view_zoom_pct(ppp), zoom_in);
                view.set_view_zoom_centered(next, ppp, vp, doc_size);
                view.view_zoom_pct(ppp)
            };
            self.sync_core_zoom_pct(pct);
        }
    }

    fn set_active_zoom_pct(&mut self, ctx: &Context, state: &AppState, pct: f64) {
        if let Some((id, doc_size)) = Self::active_doc_size(state) {
            let ppp = ctx.pixels_per_point();
            let vp = self.last_viewport_rect;
            let out_pct = {
                let view = self.views_by_doc.entry(id).or_default();
                view.set_view_zoom_centered(pct, ppp, vp, doc_size);
                view.view_zoom_pct(ppp)
            };
            self.sync_core_zoom_pct(out_pct);
        }
    }

    fn fit_active_doc(&mut self, ctx: &Context, state: &AppState) {
        if let Some((id, doc_size)) = Self::active_doc_size(state) {
            self.fit_doc_to_size(ctx, id, doc_size.x as u32, doc_size.y as u32);
        }
    }

    fn fit_doc_to_size(&mut self, ctx: &Context, doc_id: u64, width: u32, height: u32) {
        let ppp = ctx.pixels_per_point();
        let vp = self.last_viewport_rect;
        let doc_size = Vec2::new(width.max(1) as f32, height.max(1) as f32);
        let pct = {
            let view = self.views_by_doc.entry(doc_id).or_default();
            view.fit_to_view(vp, doc_size, ppp);
            view.view_zoom_pct(ppp)
        };
        self.sync_core_zoom_pct(pct);
    }

    fn fill_active_doc(&mut self, ctx: &Context, state: &AppState) {
        if let Some((id, doc_size)) = Self::active_doc_size(state) {
            let ppp = ctx.pixels_per_point();
            let vp = self.last_viewport_rect;
            let pct = {
                let view = self.views_by_doc.entry(id).or_default();
                view.fill_to_view(vp, doc_size, ppp);
                view.view_zoom_pct(ppp)
            };
            self.sync_core_zoom_pct(pct);
        }
    }

    fn set_active_rotation(&mut self, state: &AppState, angle_deg: f64) {
        if let Some((id, doc_size)) = Self::active_doc_size(state) {
            let vp = self.last_viewport_rect;
            let view = self.views_by_doc.entry(id).or_default();
            view.set_rotation_about_center(angle_deg, vp, doc_size);
        }
    }

    fn rotate_active_by(&mut self, state: &AppState, delta_deg: f64) {
        if let Some((id, doc_size)) = Self::active_doc_size(state) {
            let vp = self.last_viewport_rect;
            let view = self.views_by_doc.entry(id).or_default();
            let next = view.angle_deg + delta_deg;
            view.set_rotation_about_center(next, vp, doc_size);
        }
    }

    fn scroll_active_page(&mut self, state: &AppState, dx: f32, dy: f32) {
        if let Some((id, doc_size)) = Self::active_doc_size(state) {
            let vp = self.last_viewport_rect;
            let view = self.views_by_doc.entry(id).or_default();
            view.scroll_page(dx, dy, vp, doc_size);
        }
    }

    fn toggle_active_mirror_x(&mut self, state: &AppState) {
        if let Some((id, doc_size)) = Self::active_doc_size(state) {
            let vp = self.last_viewport_rect;
            let view = self.views_by_doc.entry(id).or_default();
            view.toggle_mirror_x(vp, doc_size);
        }
    }

    fn pan_active_by(&mut self, state: &AppState, dx: f32, dy: f32) {
        if let Some((id, doc_size)) = Self::active_doc_size(state) {
            let vp = self.last_viewport_rect;
            let view = self.views_by_doc.entry(id).or_default();
            view.pan.x += dx;
            view.pan.y += dy;
            view.constrain_pan(vp, doc_size);
        }
    }

    fn scroll_active_corner(&mut self, state: &AppState, top_left: bool) {
        if let Some((id, doc_size)) = Self::active_doc_size(state) {
            let vp = self.last_viewport_rect;
            let view = self.views_by_doc.entry(id).or_default();
            view.scroll_to_corner(top_left, vp, doc_size);
        }
    }

    fn push_history(&mut self, tx: HistoryTransaction) {
        push_history_transaction(&mut self.undo_stack, &mut self.redo_stack, tx);
    }

    fn push_pixel_undo(&mut self, label: impl Into<String>, entry: PixelPatchUndo) {
        let doc_id = entry.doc_id;
        self.push_history(HistoryTransaction {
            doc_id,
            label: label.into(),
            deltas: vec![UndoDelta::PixelPatch(entry)],
        });
    }

    fn push_selection_undo(
        &mut self,
        doc_id: u64,
        label: impl Into<String>,
        width: u32,
        height: u32,
        before: Option<Vec<u8>>,
        after: Option<Vec<u8>>,
    ) {
        if before == after {
            return;
        }
        self.push_history(HistoryTransaction {
            doc_id,
            label: label.into(),
            deltas: vec![UndoDelta::SelectionPatch {
                doc_id,
                before,
                after,
                width,
                height,
            }],
        });
    }

    fn has_active_selection(&self, doc_id: u64) -> bool {
        self.selections_by_doc
            .get(&doc_id)
            .is_some_and(|s| !s.is_empty())
    }

    fn invalidate_quick_mask_texture(&mut self, doc_id: u64) {
        self.quick_mask_textures.remove(&doc_id);
    }

    fn update_quick_mask_texture_partial(&mut self, doc_id: u64, dirty: PixelRect) {
        if let Some(tex) = self.quick_mask_textures.get_mut(&doc_id)
            && let Some(sel) = self.selections_by_doc.get(&doc_id)
        {
            let w = sel.width() as usize;
            let raw = sel.raw_mask();
            let pw = dirty.width() as usize;
            let ph = dirty.height() as usize;
            let mut rgba = vec![0u8; pw * ph * 4];
            for ly in 0..ph {
                let sy = (dirty.y0 as usize) + ly;
                for lx in 0..pw {
                    let sx = (dirty.x0 as usize) + lx;
                    let m = raw[sy * w + sx];
                    let alpha = (((255u16 - m as u16) * 110) / 255) as u8;
                    let off = (ly * pw + lx) * 4;
                    rgba[off] = 220;
                    rgba[off + 1] = 40;
                    rgba[off + 2] = 40;
                    rgba[off + 3] = alpha;
                }
            }
            let img = ColorImage::from_rgba_unmultiplied([pw, ph], &rgba);
            tex.set_partial(
                [dirty.x0 as usize, dirty.y0 as usize],
                img,
                TextureOptions::LINEAR,
            );
        } else {
            self.quick_mask_textures.remove(&doc_id);
        }
    }

    fn apply_selection_snapshot(
        &mut self,
        doc_id: u64,
        width: u32,
        height: u32,
        raw: Option<&[u8]>,
    ) {
        match raw {
            Some(bytes) if bytes.len() == (width as usize) * (height as usize) => {
                let sel = self
                    .selections_by_doc
                    .entry(doc_id)
                    .or_insert_with(|| SelectionMask::new_empty(width, height));
                if sel.width() != width || sel.height() != height {
                    *sel = SelectionMask::new_empty(width, height);
                }
                sel.raw_mask_mut().copy_from_slice(bytes);
                sel.rebuild_cache();
            }
            _ => {
                self.selections_by_doc.remove(&doc_id);
            }
        }
        self.invalidate_quick_mask_texture(doc_id);
    }

    fn update_layer_texture_partial(&mut self, layer_id: u64, dirty: PixelRect) {
        if let Some(tex) = self.layer_textures.get_mut(&layer_id)
            && let Some((w, _h, rgba)) = self.layer_pixels.get(&layer_id)
        {
            let patch = extract_rgba_patch(rgba, *w, dirty);
            let img = ColorImage::from_rgba_unmultiplied(
                [dirty.width() as usize, dirty.height() as usize],
                &patch,
            );
            tex.set_partial(
                [dirty.x0 as usize, dirty.y0 as usize],
                img,
                TextureOptions::LINEAR,
            );
        }
    }

    fn reupload_layer_texture_full(&mut self, layer_id: u64) {
        if let Some((w, h, rgba)) = self.layer_pixels.get(&layer_id) {
            let dims = [*w as usize, *h as usize];
            if let Some(tex) = self.layer_textures.get_mut(&layer_id) {
                if tex.size() == dims {
                    let img = ColorImage::from_rgba_unmultiplied(dims, rgba);
                    tex.set(img, TextureOptions::LINEAR);
                } else {
                    self.layer_textures.remove(&layer_id);
                }
            }
        }
    }

    fn undo_active_doc(&mut self, state: &AppState) {
        if self.free_transform.is_some() {
            self.cancel_free_transform();
        }
        let Some(doc) = state.active_document() else {
            return;
        };
        if let Some(pos) = self.undo_stack.iter().rposition(|e| e.doc_id == doc.id) {
            let tx = self.undo_stack.remove(pos);
            let mut dirty_layers: Vec<(u64, PixelRect)> = Vec::new();
            let mut sel_restores: Vec<(u64, u32, u32, Option<Vec<u8>>)> = Vec::new();
            for delta in tx.deltas.iter().rev() {
                match delta {
                    UndoDelta::PixelPatch(entry) => {
                        if let Some((w, _h, rgba)) = self.layer_pixels.get_mut(&entry.layer_id) {
                            apply_rgba_patch(rgba, *w, entry.rect, &entry.before);
                            dirty_layers.push((entry.layer_id, entry.rect));
                        }
                    }
                    UndoDelta::SelectionPatch {
                        doc_id,
                        before,
                        width,
                        height,
                        ..
                    } => {
                        sel_restores.push((*doc_id, *width, *height, before.clone()));
                    }
                    UndoDelta::DocumentGeometry {
                        doc_id,
                        before_width,
                        before_height,
                        before_bg_rgba,
                        layers,
                        selection_before,
                        ..
                    } => {
                        self.dispatch(AppCommand::ResizeDocument {
                            width: *before_width,
                            height: *before_height,
                            background_rgba: Some(*before_bg_rgba),
                        });
                        for (lid, before_rgba, _) in layers {
                            self.layer_pixels
                                .insert(*lid, (*before_width, *before_height, before_rgba.clone()));
                            self.layer_textures.remove(lid);
                        }
                        sel_restores.push((
                            *doc_id,
                            *before_width,
                            *before_height,
                            selection_before.clone(),
                        ));
                    }
                }
            }
            let label = tx.label.clone();
            self.redo_stack.push(tx);
            for (lid, rect) in dirty_layers {
                self.update_layer_texture_partial(lid, rect);
            }
            for (did, w, h, snap) in sel_restores {
                self.apply_selection_snapshot(did, w, h, snap.as_deref());
            }
            self.status_notice = Some(format!("Undo: {label}"));
        }
    }

    fn redo_active_doc(&mut self, state: &AppState) {
        if self.free_transform.is_some() {
            self.cancel_free_transform();
        }
        let Some(doc) = state.active_document() else {
            return;
        };
        if let Some(pos) = self.redo_stack.iter().rposition(|e| e.doc_id == doc.id) {
            let tx = self.redo_stack.remove(pos);
            let mut dirty_layers: Vec<(u64, PixelRect)> = Vec::new();
            let mut sel_restores: Vec<(u64, u32, u32, Option<Vec<u8>>)> = Vec::new();
            for delta in &tx.deltas {
                match delta {
                    UndoDelta::PixelPatch(entry) => {
                        if let Some((w, _h, rgba)) = self.layer_pixels.get_mut(&entry.layer_id) {
                            apply_rgba_patch(rgba, *w, entry.rect, &entry.after);
                            dirty_layers.push((entry.layer_id, entry.rect));
                        }
                    }
                    UndoDelta::SelectionPatch {
                        doc_id,
                        after,
                        width,
                        height,
                        ..
                    } => {
                        sel_restores.push((*doc_id, *width, *height, after.clone()));
                    }
                    UndoDelta::DocumentGeometry {
                        doc_id,
                        after_width,
                        after_height,
                        after_bg_rgba,
                        layers,
                        selection_after,
                        ..
                    } => {
                        self.dispatch(AppCommand::ResizeDocument {
                            width: *after_width,
                            height: *after_height,
                            background_rgba: Some(*after_bg_rgba),
                        });
                        for (lid, _, after_rgba) in layers {
                            self.layer_pixels
                                .insert(*lid, (*after_width, *after_height, after_rgba.clone()));
                            self.layer_textures.remove(lid);
                        }
                        sel_restores.push((
                            *doc_id,
                            *after_width,
                            *after_height,
                            selection_after.clone(),
                        ));
                    }
                }
            }
            let label = tx.label.clone();
            self.undo_stack.push(tx);
            for (lid, rect) in dirty_layers {
                self.update_layer_texture_partial(lid, rect);
            }
            for (did, w, h, snap) in sel_restores {
                self.apply_selection_snapshot(did, w, h, snap.as_deref());
            }
            self.status_notice = Some(format!("Redo: {label}"));
        }
    }

    // =========================================================================
    // Wave 1: Image Size, Canvas Size, Crop, Quick Transforms & Free Transform
    // =========================================================================

    fn open_canvas_size_dialog(&mut self, state: &AppState) {
        if self.free_transform.is_some() {
            self.cancel_free_transform();
        }
        self.active_image_size_dialog = None;
        let Some(doc) = state.active_document() else {
            return;
        };
        self.active_canvas_size_dialog = Some(CanvasSizeDialog::new(
            doc.id,
            doc.width,
            doc.height,
            doc.dpi,
            doc.background_rgba,
            state.preferences.live_preview_default,
        ));
    }

    fn open_image_size_dialog(&mut self, state: &AppState) {
        if self.free_transform.is_some() {
            self.cancel_free_transform();
        }
        self.active_canvas_size_dialog = None;
        let Some(doc) = state.active_document() else {
            return;
        };
        self.active_image_size_dialog = Some(ImageSizeDialog::new(
            doc.id,
            doc.width,
            doc.height,
            doc.dpi,
            doc.background_rgba,
            state.preferences.live_preview_default,
        ));
    }

    fn read_or_zero_layer_buf(&self, layer_id: u64, w: u32, h: u32) -> Vec<u8> {
        let expected = (w as usize) * (h as usize) * 4;
        if let Some((lw, lh, buf)) = self.layer_pixels.get(&layer_id)
            && *lw == w
            && *lh == h
            && buf.len() == expected
        {
            buf.clone()
        } else {
            vec![0u8; expected]
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn commit_document_geometry_change(
        &mut self,
        ctx: &Context,
        doc: &DocumentTab,
        label: impl Into<String>,
        after_width: u32,
        after_height: u32,
        after_bg_rgba: [u8; 4],
        layers: Vec<(u64, Vec<u8>, Vec<u8>)>,
        selection_before: Option<Vec<u8>>,
        selection_after: Option<Vec<u8>>,
    ) {
        self.dispatch(AppCommand::ResizeDocument {
            width: after_width,
            height: after_height,
            background_rgba: Some(after_bg_rgba),
        });
        for (lid, _, after_rgba) in &layers {
            self.layer_pixels
                .insert(*lid, (after_width, after_height, after_rgba.clone()));
            self.layer_textures.remove(lid);
        }
        self.apply_selection_snapshot(
            doc.id,
            after_width,
            after_height,
            selection_after.as_deref(),
        );
        self.crop_tool.clear();
        let lbl = label.into();
        self.push_history(HistoryTransaction {
            doc_id: doc.id,
            label: lbl.clone(),
            deltas: vec![UndoDelta::DocumentGeometry {
                doc_id: doc.id,
                before_width: doc.width,
                before_height: doc.height,
                before_bg_rgba: doc.background_rgba,
                after_width,
                after_height,
                after_bg_rgba,
                layers,
                selection_before,
                selection_after,
            }],
        });
        self.fit_doc_to_size(ctx, doc.id, after_width, after_height);
        self.status_notice = Some(format!("{lbl} ({after_width}×{after_height})"));
    }

    fn apply_canvas_size(
        &mut self,
        ctx: &Context,
        state: &AppState,
        dst_w: u32,
        dst_h: u32,
        anchor: UiAnchor3x3,
        after_bg: [u8; 4],
    ) {
        let Some(doc) = state.active_document() else {
            return;
        };
        if dst_w == doc.width && dst_h == doc.height && after_bg == doc.background_rgba {
            return;
        }
        let (ax, ay) = anchor.factors();
        let (ox, oy) = canvas_anchor_offset(doc.width, doc.height, dst_w, dst_h, ax, ay);
        let mut layers_undo = Vec::new();
        for layer in &doc.layers {
            if layer.kind != LayerNodeKind::Paint {
                continue;
            }
            let before = self.read_or_zero_layer_buf(layer.id, doc.width, doc.height);
            let after = resize_canvas_rgba(
                &before,
                doc.width,
                doc.height,
                dst_w,
                dst_h,
                ox,
                oy,
                [0, 0, 0, 0],
            );
            layers_undo.push((layer.id, before, after));
        }
        let sel_before = self
            .selections_by_doc
            .get(&doc.id)
            .filter(|m| !m.is_empty())
            .map(|m| m.raw_mask().to_vec());
        let sel_after = sel_before
            .as_deref()
            .map(|raw| resize_canvas_mask(raw, doc.width, doc.height, dst_w, dst_h, ox, oy));

        self.commit_document_geometry_change(
            ctx,
            doc,
            "Canvas Size",
            dst_w,
            dst_h,
            after_bg,
            layers_undo,
            sel_before,
            sel_after,
        );
    }

    #[allow(clippy::too_many_arguments)]
    fn apply_image_size(
        &mut self,
        ctx: &Context,
        state: &AppState,
        dst_w: u32,
        dst_h: u32,
        filter: ResampleFilter,
        mode: ImageResizeMode,
        pad_bg: [u8; 4],
    ) {
        let Some(doc) = state.active_document() else {
            return;
        };
        let is_pad = mode == ImageResizeMode::PadFill;
        let after_bg = if is_pad { pad_bg } else { doc.background_rgba };
        if dst_w == doc.width && dst_h == doc.height && after_bg == doc.background_rgba {
            return;
        }
        let layer_pad = if is_pad { Some([0, 0, 0, 0]) } else { None };
        let mut layers_undo = Vec::new();
        for layer in &doc.layers {
            if layer.kind != LayerNodeKind::Paint {
                continue;
            }
            let before = self.read_or_zero_layer_buf(layer.id, doc.width, doc.height);
            let after = resize_image_rgba(
                &before, doc.width, doc.height, dst_w, dst_h, filter, layer_pad,
            );
            layers_undo.push((layer.id, before, after));
        }
        let sel_before = self
            .selections_by_doc
            .get(&doc.id)
            .filter(|m| !m.is_empty())
            .map(|m| m.raw_mask().to_vec());
        let sel_after = sel_before
            .as_deref()
            .map(|raw| resize_image_mask(raw, doc.width, doc.height, dst_w, dst_h, filter, is_pad));

        self.commit_document_geometry_change(
            ctx,
            doc,
            "Image Size",
            dst_w,
            dst_h,
            after_bg,
            layers_undo,
            sel_before,
            sel_after,
        );
    }

    fn apply_document_crop(
        &mut self,
        ctx: &Context,
        state: &AppState,
        rect: PixelRect,
        label: &str,
    ) {
        if self.free_transform.is_some() {
            self.cancel_free_transform();
        }
        let Some(doc) = state.active_document() else {
            return;
        };
        let Some(clamped) = PixelRect::from_clamped(
            rect.x0 as i32,
            rect.y0 as i32,
            rect.x1 as i32,
            rect.y1 as i32,
            doc.width,
            doc.height,
        ) else {
            return;
        };
        let new_w = clamped.width();
        let new_h = clamped.height();
        let mut layers_undo = Vec::new();
        for layer in &doc.layers {
            if layer.kind != LayerNodeKind::Paint {
                continue;
            }
            let before = self.read_or_zero_layer_buf(layer.id, doc.width, doc.height);
            let (_, _, after) = crop_rgba(&before, doc.width, doc.height, clamped);
            layers_undo.push((layer.id, before, after));
        }
        let sel_before = self
            .selections_by_doc
            .get(&doc.id)
            .filter(|m| !m.is_empty())
            .map(|m| m.raw_mask().to_vec());
        let sel_after = sel_before
            .as_deref()
            .map(|raw| crop_mask(raw, doc.width, doc.height, clamped).2);

        self.commit_document_geometry_change(
            ctx,
            doc,
            label,
            new_w,
            new_h,
            doc.background_rgba,
            layers_undo,
            sel_before,
            sel_after,
        );
    }

    fn crop_to_selection(&mut self, ctx: &Context, state: &AppState, s: &Strings) {
        let Some(doc) = state.active_document() else {
            return;
        };
        let Some(bounds) = self
            .selections_by_doc
            .get(&doc.id)
            .filter(|m| !m.is_empty())
            .and_then(|m| m.bounds())
        else {
            self.status_notice = Some(s.block_no_active_selection.to_owned());
            return;
        };
        self.apply_document_crop(ctx, state, bounds, s.menu_crop_to_selection);
    }

    fn apply_document_quick_transform(
        &mut self,
        ctx: &Context,
        state: &AppState,
        kind: QuickTransformKind,
    ) {
        if self.free_transform.is_some() {
            self.cancel_free_transform();
        }
        let Some(doc) = state.active_document() else {
            return;
        };
        let (new_w, new_h) = match kind {
            QuickTransformKind::Rotate90Cw | QuickTransformKind::Rotate90Ccw => {
                (doc.height, doc.width)
            }
            QuickTransformKind::Rotate180
            | QuickTransformKind::FlipHorizontal
            | QuickTransformKind::FlipVertical => (doc.width, doc.height),
        };
        let mut layers_undo = Vec::new();
        for layer in &doc.layers {
            if layer.kind != LayerNodeKind::Paint {
                continue;
            }
            let before = self.read_or_zero_layer_buf(layer.id, doc.width, doc.height);
            let (_, _, after) = quick_transform_rgba(&before, doc.width, doc.height, kind);
            layers_undo.push((layer.id, before, after));
        }
        let sel_before = self
            .selections_by_doc
            .get(&doc.id)
            .filter(|m| !m.is_empty())
            .map(|m| m.raw_mask().to_vec());
        let sel_after = sel_before
            .as_deref()
            .map(|raw| quick_transform_mask(raw, doc.width, doc.height, kind).2);

        self.commit_document_geometry_change(
            ctx,
            doc,
            format!("Image {}", kind.label()),
            new_w,
            new_h,
            doc.background_rgba,
            layers_undo,
            sel_before,
            sel_after,
        );
    }

    fn apply_layer_quick_transform(
        &mut self,
        state: &AppState,
        s: &Strings,
        kind: QuickTransformKind,
    ) {
        if self.free_transform.is_some() {
            self.cancel_free_transform();
        }
        let Some(doc) = state.active_document() else {
            return;
        };
        let has_sel = self.has_active_selection(doc.id);
        let opts = ApplyOptions {
            target: ApplyTarget::ActiveLayer,
            clip_to_selection: has_sel,
        };
        if let Err(reason) =
            resolve_apply_targets(doc, opts, OperationKind::PixelPaint, has_sel, false)
        {
            self.status_notice = Some(block_reason_message(s, reason).to_owned());
            return;
        }
        let lid = doc.active_layer_id;
        let byte_len = (doc.width as usize) * (doc.height as usize) * 4;
        let buf = &mut self
            .layer_pixels
            .entry(lid)
            .or_insert_with(|| (doc.width, doc.height, vec![0u8; byte_len]))
            .2;
        let sel_opt = self.selections_by_doc.get_mut(&doc.id);
        let tx =
            apply_quick_transform_to_layer(doc.id, lid, doc.width, doc.height, buf, sel_opt, kind);
        if let Some(tx) = tx {
            self.reupload_layer_texture_full(lid);
            self.invalidate_quick_mask_texture(doc.id);
            let lbl = tx.label.clone();
            self.push_history(tx);
            self.dispatch(AppCommand::MarkDirty { id: doc.id });
            self.status_notice = Some(lbl);
        } else {
            self.status_notice = Some("Nothing to transform on active layer".to_owned());
        }
    }

    fn begin_free_transform(&mut self, state: &AppState, s: &Strings) {
        if self.free_transform.is_some() {
            return;
        }
        let Some(doc) = state.active_document() else {
            return;
        };
        let has_sel = self.has_active_selection(doc.id);
        let opts = ApplyOptions {
            target: ApplyTarget::ActiveLayer,
            clip_to_selection: has_sel,
        };
        if let Err(reason) =
            resolve_apply_targets(doc, opts, OperationKind::PixelPaint, has_sel, false)
        {
            self.status_notice = Some(block_reason_message(s, reason).to_owned());
            return;
        }
        let lid = doc.active_layer_id;
        let byte_len = (doc.width as usize) * (doc.height as usize) * 4;
        let buf = &self
            .layer_pixels
            .entry(lid)
            .or_insert_with(|| (doc.width, doc.height, vec![0u8; byte_len]))
            .2;
        let sel_ref = self.selections_by_doc.get(&doc.id);
        if let Some(sess) =
            FloatingTransformSession::begin(doc.id, lid, doc.width, doc.height, buf, sel_ref)
        {
            self.free_transform = Some(FreeTransformState::new(sess));
            self.status_notice = Some(s.menu_free_transform.to_owned());
        } else {
            self.status_notice = Some("Active layer has no pixels to transform".to_owned());
        }
    }

    fn update_free_transform_preview(&mut self) {
        let Some(ft) = self.free_transform.as_ref() else {
            return;
        };
        let doc_id = ft.session.doc_id();
        let lid = ft.session.layer_id();
        let has_sel = ft.session.has_selection();
        if let Some((_, _, buf)) = self.layer_pixels.get_mut(&lid) {
            let sel = self.selections_by_doc.get_mut(&doc_id);
            let _ = ft.session.render_preview(buf, sel);
        }
        self.reupload_layer_texture_full(lid);
        if has_sel {
            self.invalidate_quick_mask_texture(doc_id);
        }
    }

    fn commit_free_transform(&mut self) {
        let Some(ft) = self.free_transform.take() else {
            return;
        };
        let doc_id = ft.session.doc_id();
        let lid = ft.session.layer_id();
        if let Some((_, _, buf)) = self.layer_pixels.get_mut(&lid) {
            let sel = self.selections_by_doc.get_mut(&doc_id);
            let _ = ft.session.render_preview(buf, sel);
            let sel_ref = self.selections_by_doc.get(&doc_id);
            let tx = ft
                .session
                .commit_transaction("Free Transform", buf, sel_ref);
            if !tx.is_empty() {
                self.push_history(tx);
                self.dispatch(AppCommand::MarkDirty { id: doc_id });
            }
        }
        self.reupload_layer_texture_full(lid);
        if ft.session.has_selection() {
            self.invalidate_quick_mask_texture(doc_id);
        }
        self.status_notice = Some("Free Transform applied".to_owned());
    }

    fn cancel_free_transform(&mut self) {
        let Some(ft) = self.free_transform.take() else {
            return;
        };
        let doc_id = ft.session.doc_id();
        let lid = ft.session.layer_id();
        if let Some((_, _, buf)) = self.layer_pixels.get_mut(&lid) {
            let sel = self.selections_by_doc.get_mut(&doc_id);
            ft.session.restore(buf, sel);
        }
        self.reupload_layer_texture_full(lid);
        if ft.session.has_selection() {
            self.invalidate_quick_mask_texture(doc_id);
        }
        self.status_notice = Some("Free Transform cancelled".to_owned());
    }

    fn render_canvas_size_dialog(&mut self, ctx: &Context, state: &AppState, s: &Strings) {
        let Some(mut dlg) = self.active_canvas_size_dialog.take() else {
            return;
        };
        let spec = SharpDialogSpec {
            id: "canvas_size_dialog",
            title: s.menu_canvas_size,
            ok_label: s.dialog_ok,
            cancel_label: s.dialog_cancel,
            reset_label: Some(s.dialog_reset),
            live_preview_label: Some(s.dialog_live_preview),
            dim_backdrop: false,
        };
        let mut open_picker = false;
        let mut dialog_state = std::mem::replace(
            &mut dlg.dialog_state,
            SharpDialogState::new(Vec2::ZERO, Vec2::ZERO),
        );
        let mut live_preview = dlg.live_preview;
        let out = sharp_modal_dialog(
            ctx,
            &mut dialog_state,
            &spec,
            Some(&mut live_preview),
            |ui| {
                open_picker = dlg.render_body(ui, s);
            },
        );
        dlg.dialog_state = dialog_state;
        dlg.live_preview = live_preview;
        if open_picker {
            let rgb = dlg.custom_rgb;
            self.active_canvas_size_dialog = Some(dlg);
            self.open_size_dialog_color_picker(SizeDialogColorTarget::CanvasSize, rgb);
            return;
        }
        if out.reset {
            dlg.reset();
            self.active_canvas_size_dialog = Some(dlg);
            return;
        }
        if out.ok {
            let [dst_w, dst_h] = dlg.binding.pixel_size();
            let anchor = dlg.anchor;
            let bg = dlg.target_bg_rgba();
            self.apply_canvas_size(ctx, state, dst_w, dst_h, anchor, bg);
            return;
        }
        if out.cancel {
            return;
        }
        self.active_canvas_size_dialog = Some(dlg);
    }

    fn render_image_size_dialog(&mut self, ctx: &Context, state: &AppState, s: &Strings) {
        let Some(mut dlg) = self.active_image_size_dialog.take() else {
            return;
        };
        let spec = SharpDialogSpec {
            id: "image_size_dialog",
            title: s.menu_image_size,
            ok_label: s.dialog_ok,
            cancel_label: s.dialog_cancel,
            reset_label: Some(s.dialog_reset),
            live_preview_label: Some(s.dialog_live_preview),
            dim_backdrop: false,
        };
        let mut open_picker = false;
        let mut dialog_state = std::mem::replace(
            &mut dlg.dialog_state,
            SharpDialogState::new(Vec2::ZERO, Vec2::ZERO),
        );
        let mut live_preview = dlg.live_preview;
        let out = sharp_modal_dialog(
            ctx,
            &mut dialog_state,
            &spec,
            Some(&mut live_preview),
            |ui| {
                open_picker = dlg.render_body(ui, s);
            },
        );
        dlg.dialog_state = dialog_state;
        dlg.live_preview = live_preview;
        if open_picker {
            let rgb = dlg.custom_rgb;
            self.active_image_size_dialog = Some(dlg);
            self.open_size_dialog_color_picker(SizeDialogColorTarget::ImageSize, rgb);
            return;
        }
        if out.reset {
            dlg.reset();
            self.active_image_size_dialog = Some(dlg);
            return;
        }
        if out.ok {
            let [dst_w, dst_h] = dlg.binding.pixel_size();
            let filter = dlg.filter;
            let mode = dlg.mode;
            let bg = dlg.target_bg_rgba();
            self.apply_image_size(ctx, state, dst_w, dst_h, filter, mode, bg);
            return;
        }
        if out.cancel {
            return;
        }
        self.active_image_size_dialog = Some(dlg);
    }

    fn select_all_active(&mut self, state: &AppState) {
        if let Some(doc) = state.active_document() {
            let before = self
                .selections_by_doc
                .get(&doc.id)
                .map(|s| s.raw_mask().to_vec());
            let sel = self
                .selections_by_doc
                .entry(doc.id)
                .or_insert_with(|| SelectionMask::new_empty(doc.width, doc.height));
            sel.select_all();
            let after = Some(sel.raw_mask().to_vec());
            self.invalidate_quick_mask_texture(doc.id);
            self.push_selection_undo(doc.id, "Select All", doc.width, doc.height, before, after);
        }
    }

    fn deselect_active(&mut self, state: &AppState) {
        if let Some(doc) = state.active_document() {
            let before = self
                .selections_by_doc
                .get(&doc.id)
                .filter(|s| !s.is_empty())
                .map(|s| s.raw_mask().to_vec());
            if let Some(ref bytes) = before {
                self.last_deselected_by_doc.insert(doc.id, bytes.clone());
            }
            if let Some(sel) = self.selections_by_doc.get_mut(&doc.id) {
                sel.deselect();
                let after = Some(sel.raw_mask().to_vec());
                self.invalidate_quick_mask_texture(doc.id);
                self.push_selection_undo(doc.id, "Deselect", doc.width, doc.height, before, after);
            }
        }
    }

    fn reselect_active(&mut self, state: &AppState) {
        let Some(doc) = state.active_document() else {
            return;
        };
        let expected_len = (doc.width as usize) * (doc.height as usize);
        let Some(saved) = self
            .last_deselected_by_doc
            .get(&doc.id)
            .filter(|v| v.len() == expected_len)
            .cloned()
        else {
            return;
        };
        let before = self
            .selections_by_doc
            .get(&doc.id)
            .map(|s| s.raw_mask().to_vec());
        let sel = self
            .selections_by_doc
            .entry(doc.id)
            .or_insert_with(|| SelectionMask::new_empty(doc.width, doc.height));
        sel.raw_mask_mut().copy_from_slice(&saved);
        sel.rebuild_cache();
        let after = Some(sel.raw_mask().to_vec());
        self.invalidate_quick_mask_texture(doc.id);
        self.push_selection_undo(doc.id, "Reselect", doc.width, doc.height, before, after);
    }

    fn select_from_layer_alpha(&mut self, state: &AppState, layer_id: u64, op: SelectionOp) {
        let Some(doc) = state.active_document() else {
            return;
        };
        let is_paint = doc
            .layers
            .iter()
            .find(|l| l.id == layer_id)
            .is_some_and(|l| l.kind == LayerNodeKind::Paint);
        if !is_paint {
            return;
        }
        let byte_len = (doc.width as usize) * (doc.height as usize) * 4;
        let sample_buf = self
            .layer_pixels
            .get(&layer_id)
            .filter(|(w, h, _)| *w == doc.width && *h == doc.height)
            .map(|(_, _, p)| p.clone())
            .unwrap_or_else(|| vec![0u8; byte_len]);
        let before = self
            .selections_by_doc
            .get(&doc.id)
            .map(|m| m.raw_mask().to_vec());
        let sel = self
            .selections_by_doc
            .entry(doc.id)
            .or_insert_with(|| SelectionMask::new_empty(doc.width, doc.height));
        sel.apply_layer_alpha(&sample_buf, op);
        let after = Some(sel.raw_mask().to_vec());
        self.invalidate_quick_mask_texture(doc.id);
        self.push_selection_undo(
            doc.id,
            "Select from Layer Alpha",
            doc.width,
            doc.height,
            before,
            after,
        );
    }

    fn commit_polygonal_lasso(&mut self, state: &AppState) {
        if self.polygonal_lasso_points.len() < 3 {
            self.polygonal_lasso_points.clear();
            return;
        }
        let Some(doc) = state.active_document() else {
            self.polygonal_lasso_points.clear();
            return;
        };
        let pts: Vec<(f32, f32)> = std::mem::take(&mut self.polygonal_lasso_points);
        let before = self
            .selections_by_doc
            .get(&doc.id)
            .map(|m| m.raw_mask().to_vec());
        let sel = self
            .selections_by_doc
            .entry(doc.id)
            .or_insert_with(|| SelectionMask::new_empty(doc.width, doc.height));
        sel.apply_polygon_ex(&pts, self.selection_anti_alias, self.polygonal_lasso_op);
        if self.selection_feather_px > 0.1 {
            sel.feather(self.selection_feather_px);
        }
        let after = Some(sel.raw_mask().to_vec());
        self.invalidate_quick_mask_texture(doc.id);
        self.push_selection_undo(
            doc.id,
            "Polygonal Lasso Selection",
            doc.width,
            doc.height,
            before,
            after,
        );
    }

    fn open_selection_modify_dialog(&mut self, state: &AppState, kind: SelectionModifyKind) {
        let Some(doc) = state.active_document() else {
            return;
        };
        if !self.has_active_selection(doc.id) {
            return;
        }
        self.active_selection_modify_dialog = Some(SelectionModifyDialog::new(kind));
    }

    fn render_selection_modify_dialog(&mut self, ctx: &Context, state: &AppState, s: &Strings) {
        let Some(mut dlg) = self.active_selection_modify_dialog.take() else {
            return;
        };
        let spec = SharpDialogSpec {
            id: "selection_modify_dialog",
            title: dlg.title(s),
            ok_label: s.dialog_ok,
            cancel_label: s.dialog_cancel,
            reset_label: None,
            live_preview_label: None,
            dim_backdrop: false,
        };
        let mut dialog_state = std::mem::replace(
            &mut dlg.dialog_state,
            SharpDialogState::new(Vec2::ZERO, Vec2::ZERO),
        );
        let out = sharp_modal_dialog(ctx, &mut dialog_state, &spec, None, |ui| {
            dlg.render_body(ui, s);
        });
        dlg.dialog_state = dialog_state;
        if out.ok {
            if let Some(doc) = state.active_document() {
                let before = self
                    .selections_by_doc
                    .get(&doc.id)
                    .map(|m| m.raw_mask().to_vec());
                if let Some(sel) = self.selections_by_doc.get_mut(&doc.id) {
                    dlg.apply_to_mask(sel);
                    let after = Some(sel.raw_mask().to_vec());
                    self.invalidate_quick_mask_texture(doc.id);
                    self.push_selection_undo(
                        doc.id,
                        dlg.undo_label(),
                        doc.width,
                        doc.height,
                        before,
                        after,
                    );
                }
            }
            return;
        }
        if out.cancel {
            return;
        }
        self.active_selection_modify_dialog = Some(dlg);
    }

    fn invert_selection_active(&mut self, state: &AppState) {
        if let Some(doc) = state.active_document() {
            let before = self
                .selections_by_doc
                .get(&doc.id)
                .map(|s| s.raw_mask().to_vec());
            let sel = self
                .selections_by_doc
                .entry(doc.id)
                .or_insert_with(|| SelectionMask::new_empty(doc.width, doc.height));
            sel.invert();
            let after = Some(sel.raw_mask().to_vec());
            self.invalidate_quick_mask_texture(doc.id);
            self.push_selection_undo(
                doc.id,
                "Invert Selection",
                doc.width,
                doc.height,
                before,
                after,
            );
        }
    }

    fn apply_builtin_preset(&self, preset_id: &str) {
        if let Some(p) = find_builtin_preset(preset_id) {
            self.dispatch(AppCommand::ApplyBrushPreset {
                preset_id: p.id.to_owned(),
                tip_shape: p.tip_shape,
                size: p.size,
                hardness: p.hardness,
                opacity: p.opacity,
                flow: p.flow,
                spacing_pct: p.spacing_pct,
                roundness_pct: p.roundness_pct,
                angle_deg: p.angle_deg,
                smoothing_mode: p.smoothing_mode,
                smoothing_pct: p.smoothing_pct,
                eraser_mode: p.eraser_mode,
            });
        }
    }

    fn clear_active_layer_pixels(&mut self, state: &AppState, s: &Strings) {
        let Some(doc) = state.active_document() else {
            self.status_notice =
                Some(block_reason_message(s, EditBlockReason::NoDocument).to_owned());
            return;
        };
        let has_sel = self.has_active_selection(doc.id);
        let opts = default_apply_options(has_sel, state.quick_mask);
        let resolved = match resolve_apply_targets(
            doc,
            opts,
            OperationKind::PixelPaint,
            has_sel,
            state.quick_mask,
        ) {
            Ok(r) => r,
            Err(reason) => {
                self.status_notice = Some(block_reason_message(s, reason).to_owned());
                return;
            }
        };
        if resolved.target_selection_mask {
            self.deselect_active(state);
            return;
        }
        let Some(&lid) = resolved.layer_ids.first() else {
            return;
        };
        let alpha_locked = doc
            .layers
            .iter()
            .find(|l| l.id == lid)
            .is_some_and(|l| l.alpha_locked);
        let byte_len = (doc.width as usize) * (doc.height as usize) * 4;
        let entry = self
            .layer_pixels
            .entry(lid)
            .or_insert_with(|| (doc.width, doc.height, vec![0u8; byte_len]));
        let before_full = entry.2.clone();
        let sel_ref = if resolved.effective_clip {
            self.selections_by_doc.get(&doc.id)
        } else {
            None
        };
        if let Some(dirty) =
            clear_surface_pixels(&mut entry.2, doc.width, doc.height, sel_ref, alpha_locked)
        {
            let before = extract_rgba_patch(&before_full, doc.width, dirty);
            let after = extract_rgba_patch(&entry.2, doc.width, dirty);
            self.update_layer_texture_partial(lid, dirty);
            self.push_pixel_undo(
                "Clear",
                PixelPatchUndo {
                    doc_id: doc.id,
                    layer_id: lid,
                    rect: dirty,
                    before,
                    after,
                },
            );
            self.dispatch(AppCommand::MarkDirty { id: doc.id });
        }
    }

    fn apply_one_click_filter(
        &mut self,
        state: &AppState,
        s: &Strings,
        label: &str,
        filter: &dyn PixelFilter,
    ) {
        let Some(doc) = state.active_document() else {
            self.status_notice =
                Some(block_reason_message(s, EditBlockReason::NoDocument).to_owned());
            return;
        };
        let has_sel = self.has_active_selection(doc.id);
        let mut opts = default_apply_options(has_sel, state.quick_mask);
        if opts.target == ApplyTarget::SelectionMask && !filter.supports_mask() {
            opts.target = ApplyTarget::ActiveLayer;
        }
        let resolved = match resolve_apply_targets(
            doc,
            opts,
            OperationKind::PixelFilter,
            has_sel,
            state.quick_mask,
        ) {
            Ok(r) => r,
            Err(reason) => {
                self.status_notice = Some(block_reason_message(s, reason).to_owned());
                return;
            }
        };
        let full_rect = PixelRect {
            x0: 0,
            y0: 0,
            x1: doc.width,
            y1: doc.height,
        };
        let roi = if resolved.effective_clip {
            self.selections_by_doc
                .get(&doc.id)
                .and_then(|m| m.bounds())
                .unwrap_or(full_rect)
        } else {
            full_rect
        };

        if resolved.target_selection_mask {
            if !filter.supports_mask() {
                return;
            }
            let Some(sel) = self.selections_by_doc.get_mut(&doc.id) else {
                self.status_notice =
                    Some(block_reason_message(s, EditBlockReason::NoActiveSelection).to_owned());
                return;
            };
            let sess =
                FilterPreviewSession::begin_selection(doc.id, doc.width, doc.height, roi, sel);
            let mut empty_layers = HashMap::new();
            let _ = sess.apply_preview(filter, &mut empty_layers, Some(sel));
            let tx = sess.commit_transaction(label, &empty_layers, Some(sel));
            self.invalidate_quick_mask_texture(doc.id);
            if !tx.is_empty() {
                self.push_history(tx);
                self.dispatch(AppCommand::MarkDirty { id: doc.id });
            }
            self.status_notice = Some(label.to_owned());
            return;
        }

        let targets: Vec<(u64, bool)> = resolved
            .layer_ids
            .iter()
            .map(|&lid| {
                let alpha_locked = doc
                    .layers
                    .iter()
                    .find(|l| l.id == lid)
                    .is_some_and(|l| l.alpha_locked);
                (lid, alpha_locked)
            })
            .collect();
        let sel_opt = self.selections_by_doc.get_mut(&doc.id);
        let (dirty, tx) = with_borrowed_layer_buffers(
            &mut self.layer_pixels,
            &resolved.layer_ids,
            doc.width,
            doc.height,
            |bufs| {
                let sess = FilterPreviewSession::begin_layers(
                    doc.id,
                    doc.width,
                    doc.height,
                    roi,
                    resolved.effective_clip,
                    &targets,
                    bufs,
                );
                let dirty = sess.apply_preview(filter, bufs, sel_opt);
                let tx = sess.commit_transaction(label, bufs, None);
                (dirty, tx)
            },
        );
        for (lid, rect) in dirty {
            self.update_layer_texture_partial(lid, rect);
        }
        if !tx.is_empty() {
            self.push_history(tx);
            self.dispatch(AppCommand::MarkDirty { id: doc.id });
        }
        self.status_notice = Some(label.to_owned());
    }

    fn restore_filter_dialog_session(
        &mut self,
        dialog: &mut ActiveFilterDialog,
        doc_w: u32,
        doc_h: u32,
    ) {
        let Some(sess) = dialog.session.as_ref() else {
            return;
        };
        if sess.is_targeting_selection() {
            let mut empty = HashMap::new();
            let sel = self.selections_by_doc.get_mut(&dialog.doc_id);
            let _ = sess.restore_all(&mut empty, sel);
            self.invalidate_quick_mask_texture(dialog.doc_id);
        } else {
            let dirty = with_borrowed_layer_buffers(
                &mut self.layer_pixels,
                &dialog.target_layer_ids,
                doc_w,
                doc_h,
                |bufs| sess.restore_all(bufs, None),
            );
            for (lid, rect) in dirty {
                self.update_layer_texture_partial(lid, rect);
            }
        }
    }

    fn apply_filter_dialog_preview(&mut self, dialog: &ActiveFilterDialog, doc_w: u32, doc_h: u32) {
        let Some(sess) = dialog.session.as_ref() else {
            return;
        };
        let filter = dialog.params.as_filter();
        if sess.is_targeting_selection() {
            let mut empty = HashMap::new();
            let sel = self.selections_by_doc.get_mut(&dialog.doc_id);
            let _ = sess.apply_preview(filter, &mut empty, sel);
            self.invalidate_quick_mask_texture(dialog.doc_id);
        } else {
            let sel = self.selections_by_doc.get_mut(&dialog.doc_id);
            let dirty = with_borrowed_layer_buffers(
                &mut self.layer_pixels,
                &dialog.target_layer_ids,
                doc_w,
                doc_h,
                |bufs| sess.apply_preview(filter, bufs, sel),
            );
            for (lid, rect) in dirty {
                self.update_layer_texture_partial(lid, rect);
            }
        }
    }

    fn rebuild_filter_dialog_session(
        &mut self,
        dialog: &mut ActiveFilterDialog,
        doc: &DocumentTab,
        quick_mask: bool,
        s: &Strings,
    ) {
        self.restore_filter_dialog_session(dialog, doc.width, doc.height);
        dialog.session = None;
        dialog.target_layer_ids.clear();

        let has_sel = self.has_active_selection(doc.id);
        if !dialog.kind.supports_selection_mask()
            && dialog.apply_options.target == ApplyTarget::SelectionMask
        {
            dialog.apply_options.target = ApplyTarget::ActiveLayer;
        }
        let resolved = match resolve_apply_targets(
            doc,
            dialog.apply_options,
            OperationKind::PixelFilter,
            has_sel,
            quick_mask,
        ) {
            Ok(r) => r,
            Err(reason) => {
                dialog.block_reason = Some(reason);
                dialog.target_summary = block_reason_message(s, reason).to_owned();
                dialog.histogram = Histogram256::default();
                return;
            }
        };

        dialog.block_reason = None;
        dialog.target_summary = format_target_summary(doc, &resolved, s);

        let full_rect = PixelRect {
            x0: 0,
            y0: 0,
            x1: doc.width,
            y1: doc.height,
        };
        let roi = if resolved.effective_clip {
            self.selections_by_doc
                .get(&doc.id)
                .and_then(|m| m.bounds())
                .unwrap_or(full_rect)
        } else {
            full_rect
        };

        if resolved.target_selection_mask {
            if let Some(sel) = self.selections_by_doc.get(&doc.id) {
                dialog.histogram = compute_histogram_mask(sel, roi);
                dialog.session = Some(FilterPreviewSession::begin_selection(
                    doc.id, doc.width, doc.height, roi, sel,
                ));
            }
        } else {
            dialog.target_layer_ids = resolved.layer_ids.clone();
            let targets: Vec<(u64, bool)> = resolved
                .layer_ids
                .iter()
                .map(|&lid| {
                    let alpha_locked = doc
                        .layers
                        .iter()
                        .find(|l| l.id == lid)
                        .is_some_and(|l| l.alpha_locked);
                    (lid, alpha_locked)
                })
                .collect();
            let primary_lid = resolved.layer_ids.first().copied();
            let sel_ref = if resolved.effective_clip {
                self.selections_by_doc.get(&doc.id)
            } else {
                None
            };
            let (sess, hist) = with_borrowed_layer_buffers(
                &mut self.layer_pixels,
                &dialog.target_layer_ids,
                doc.width,
                doc.height,
                |bufs| {
                    let hist = primary_lid
                        .and_then(|lid| bufs.get(&lid))
                        .map(|rgba| {
                            compute_histogram_rgba(rgba, doc.width, doc.height, roi, sel_ref)
                        })
                        .unwrap_or_default();
                    let sess = FilterPreviewSession::begin_layers(
                        doc.id,
                        doc.width,
                        doc.height,
                        roi,
                        resolved.effective_clip,
                        &targets,
                        bufs,
                    );
                    (sess, hist)
                },
            );
            dialog.histogram = hist;
            dialog.session = Some(sess);
        }

        if dialog.live_preview {
            self.apply_filter_dialog_preview(dialog, doc.width, doc.height);
        }
    }

    fn open_filter_dialog(&mut self, state: &AppState, s: &Strings, kind: FilterDialogKind) {
        if let Some(mut prev) = self.active_filter_dialog.take()
            && let Some(prev_doc) = state.documents.iter().find(|d| d.id == prev.doc_id)
        {
            self.restore_filter_dialog_session(&mut prev, prev_doc.width, prev_doc.height);
        }
        let Some(doc) = state.active_document() else {
            self.status_notice =
                Some(block_reason_message(s, EditBlockReason::NoDocument).to_owned());
            return;
        };
        let has_sel = self.has_active_selection(doc.id);
        let opts = default_apply_options(has_sel, state.quick_mask);
        let mut dialog =
            ActiveFilterDialog::new(doc.id, kind, opts, state.preferences.live_preview_default);
        self.rebuild_filter_dialog_session(&mut dialog, doc, state.quick_mask, s);
        self.active_filter_dialog = Some(dialog);
    }

    fn render_active_filter_dialog(&mut self, ctx: &Context, state: &AppState, s: &Strings) {
        let Some(mut dialog) = self.active_filter_dialog.take() else {
            return;
        };
        let Some(doc) = state.active_document() else {
            if let Some(prev_doc) = state.documents.iter().find(|d| d.id == dialog.doc_id) {
                self.restore_filter_dialog_session(&mut dialog, prev_doc.width, prev_doc.height);
            }
            return;
        };
        if doc.id != dialog.doc_id {
            if let Some(prev_doc) = state.documents.iter().find(|d| d.id == dialog.doc_id) {
                self.restore_filter_dialog_session(&mut dialog, prev_doc.width, prev_doc.height);
            }
            return;
        }

        let has_sel = self.has_active_selection(doc.id);
        let spec = SharpDialogSpec {
            id: dialog.kind.dialog_id(),
            title: dialog.kind.title(s),
            ok_label: s.dialog_ok,
            cancel_label: s.dialog_cancel,
            reset_label: Some(s.dialog_reset),
            live_preview_label: Some(s.dialog_live_preview),
            dim_backdrop: false,
        };

        let mut target_changed = false;
        let mut params_changed = false;
        let out = {
            let ActiveFilterDialog {
                kind,
                params,
                dialog_state,
                live_preview,
                apply_options,
                histogram,
                block_reason,
                target_summary,
                ..
            } = &mut dialog;
            sharp_modal_dialog(ctx, dialog_state, &spec, Some(live_preview), |ui| {
                let (tc, pc) = render_filter_dialog_body(
                    ui,
                    *kind,
                    apply_options,
                    params,
                    histogram,
                    block_reason.is_some(),
                    target_summary,
                    has_sel,
                    s,
                );
                target_changed = tc;
                params_changed = pc;
            })
        };

        if out.cancel {
            self.restore_filter_dialog_session(&mut dialog, doc.width, doc.height);
            return;
        }

        if out.ok {
            if dialog.block_reason.is_none() {
                if !dialog.live_preview {
                    self.apply_filter_dialog_preview(&dialog, doc.width, doc.height);
                }
                if let Some(sess) = dialog.session.as_ref() {
                    let label = dialog.kind.title(s);
                    let tx = if sess.is_targeting_selection() {
                        let empty = HashMap::new();
                        let sel = self.selections_by_doc.get(&doc.id);
                        sess.commit_transaction(label, &empty, sel)
                    } else {
                        with_borrowed_layer_buffers(
                            &mut self.layer_pixels,
                            &dialog.target_layer_ids,
                            doc.width,
                            doc.height,
                            |bufs| sess.commit_transaction(label, bufs, None),
                        )
                    };
                    if !tx.is_empty() {
                        self.push_history(tx);
                        self.dispatch(AppCommand::MarkDirty { id: doc.id });
                    }
                    self.status_notice = Some(label.to_owned());
                }
            }
            return;
        }

        if target_changed {
            self.rebuild_filter_dialog_session(&mut dialog, doc, state.quick_mask, s);
        } else if out.reset {
            dialog.params.reset_to_identity();
            if dialog.live_preview {
                self.apply_filter_dialog_preview(&dialog, doc.width, doc.height);
            }
        } else if out.live_preview_toggled {
            if dialog.live_preview {
                self.apply_filter_dialog_preview(&dialog, doc.width, doc.height);
            } else {
                self.restore_filter_dialog_session(&mut dialog, doc.width, doc.height);
            }
        } else if params_changed && dialog.live_preview {
            self.apply_filter_dialog_preview(&dialog, doc.width, doc.height);
        }

        self.active_filter_dialog = Some(dialog);
    }

    fn duplicate_layer_with_pixels(&mut self, layer_id: u64) {
        let src_pix = self.layer_pixels.get(&layer_id).cloned();
        self.dispatch(AppCommand::DuplicateLayer { id: layer_id });
        if let Some((w, h, pixels)) = src_pix {
            let next = self.host.core.latest_snapshot();
            if let Some(doc) = next.active_document() {
                self.layer_pixels
                    .insert(doc.active_layer_id, (w, h, pixels));
                self.layer_textures.remove(&doc.active_layer_id);
            }
        }
    }

    fn merge_layer_down_with_pixels(&mut self, state: &AppState, layer_id: u64) {
        let Some(doc) = state.active_document() else {
            return;
        };
        let Some(pos) = doc.layers.iter().position(|l| l.id == layer_id) else {
            return;
        };
        let src_layer = &doc.layers[pos];
        let Some(below_pos) = ((pos + 1)..doc.layers.len()).find(|&idx| {
            doc.layers[idx].parent_id == src_layer.parent_id && !doc.layers[idx].kind.is_mask()
        }) else {
            return;
        };
        let target_layer = &doc.layers[below_pos];
        let byte_len = (doc.width as usize) * (doc.height as usize) * 4;
        let before_full = self
            .layer_pixels
            .get(&target_layer.id)
            .map(|(_, _, p)| p.clone())
            .unwrap_or_else(|| vec![0u8; byte_len]);
        let mut merged = before_full.clone();
        if let Some((_, _, src_buf)) = self.layer_pixels.get(&src_layer.id)
            && src_buf.len() == merged.len()
        {
            let op = src_layer.opacity_pct as f32 / 100.0;
            for (dst, src) in merged
                .as_chunks_mut::<4>()
                .0
                .iter_mut()
                .zip(src_buf.as_chunks::<4>().0.iter())
            {
                let sa = (src[3] as f32 / 255.0) * op;
                if sa <= 0.0001 {
                    continue;
                }
                let da = dst[3] as f32 / 255.0;
                let out_a = sa + da * (1.0 - sa);
                if out_a <= 0.0001 {
                    continue;
                }
                for c in 0..3 {
                    let sc = src[c] as f32 / 255.0;
                    let dc = dst[c] as f32 / 255.0;
                    dst[c] = (((sc * sa + dc * da * (1.0 - sa)) / out_a) * 255.0)
                        .round()
                        .clamp(0.0, 255.0) as u8;
                }
                dst[3] = (out_a * 255.0).round().clamp(0.0, 255.0) as u8;
            }
        }
        let full_rect = PixelRect {
            x0: 0,
            y0: 0,
            x1: doc.width,
            y1: doc.height,
        };
        self.layer_pixels
            .insert(target_layer.id, (doc.width, doc.height, merged.clone()));
        self.layer_textures.remove(&target_layer.id);
        self.layer_pixels.remove(&layer_id);
        self.layer_textures.remove(&layer_id);
        self.push_pixel_undo(
            "Merge Down",
            PixelPatchUndo {
                doc_id: doc.id,
                layer_id: target_layer.id,
                rect: full_rect,
                before: before_full,
                after: merged,
            },
        );
        self.dispatch(AppCommand::MergeLayerDown { id: layer_id });
    }

    fn handle_shortcuts(&mut self, ctx: &Context, state: &AppState, s: &Strings) {
        if self.pref_open
            || self.about_open
            || self.new_doc_open
            || self.color_picker_open
            || self.active_filter_dialog.is_some()
            || self.active_canvas_size_dialog.is_some()
            || self.active_image_size_dialog.is_some()
            || self.active_selection_modify_dialog.is_some()
            || ctx.egui_wants_keyboard_input()
        {
            return;
        }
        let input = ctx.input(|i| i.clone());
        let i = &input;
        {
            // Active Free Transform modal shortcuts (Enter = Apply, Esc = Cancel)
            if self.free_transform.is_some() {
                if i.key_pressed(Key::Enter) {
                    self.commit_free_transform();
                    return;
                }
                if i.key_pressed(Key::Escape) {
                    self.cancel_free_transform();
                    return;
                }
            }
            // Active Crop Tool shortcuts (Enter = Apply, Esc = Clear crop rect)
            if state.active_tool == ToolId::Crop && self.crop_tool.rect.is_some() {
                if i.key_pressed(Key::Enter) {
                    if let Some(rect) = self.crop_tool.rect {
                        self.apply_document_crop(ctx, state, rect, "Crop");
                    }
                    return;
                }
                if i.key_pressed(Key::Escape) {
                    self.crop_tool.clear();
                    return;
                }
            }

            // Active Pen Tool Draw Curve shortcuts (Enter = Commit, Backspace = Pop node, Esc = Cancel)
            if state.active_tool == ToolId::Pen
                && self.pen_tool.mode == PenToolMode::DrawCurve
                && !self.pen_tool.draft_nodes.is_empty()
            {
                if i.key_pressed(Key::Enter) {
                    if let Some(doc) = state.active_document() {
                        let closed =
                            self.pen_tool.draft_nodes.len() >= 3 && self.pen_tool.fill_enabled;
                        self.commit_pen_draft(doc, state, closed, s);
                    }
                    return;
                }
                if i.key_pressed(Key::Backspace) {
                    self.pen_tool.draft_nodes.pop();
                    return;
                }
                if i.key_pressed(Key::Escape) {
                    self.pen_tool.clear_draft();
                    return;
                }
            }

            // Active Polygonal Lasso shortcuts (Enter = Commit, Backspace = Undo vertex, Esc = Cancel)
            if state.active_tool == ToolId::Lasso
                && self.lasso_polygonal_mode
                && !self.polygonal_lasso_points.is_empty()
            {
                if i.key_pressed(Key::Enter) {
                    self.commit_polygonal_lasso(state);
                    return;
                }
                if i.key_pressed(Key::Backspace) {
                    self.polygonal_lasso_points.pop();
                    return;
                }
                if i.key_pressed(Key::Escape) {
                    self.polygonal_lasso_points.clear();
                    return;
                }
            }

            let ctrl = i.modifiers.command || i.modifiers.ctrl;
            if ctrl && i.modifiers.alt && i.key_pressed(Key::I) {
                self.open_image_size_dialog(state);
                return;
            }
            if ctrl && i.modifiers.alt && i.key_pressed(Key::C) {
                self.open_canvas_size_dialog(state);
                return;
            }
            if ctrl && i.key_pressed(Key::T) {
                self.begin_free_transform(state, s);
                return;
            }
            if ctrl && (i.key_pressed(Key::K) || i.key_pressed(Key::Comma)) {
                self.open_preferences(state);
                return;
            }
            if ctrl && i.key_pressed(Key::N) {
                self.open_new_document(state);
                return;
            }
            if ctrl && i.key_pressed(Key::O) {
                self.trigger_open_dialog(ctx);
                return;
            }
            if ctrl && i.modifiers.shift && i.key_pressed(Key::S) {
                if let Some(doc) = state.active_document() {
                    self.trigger_save_ora_dialog(ctx, doc);
                }
                return;
            }
            if ctrl && i.key_pressed(Key::S) {
                if let Some(doc) = state.active_document() {
                    if let Some(p) = doc.file_path.as_deref() {
                        self.save_document_to_ora(doc, Path::new(p));
                    } else {
                        self.trigger_save_ora_dialog(ctx, doc);
                    }
                }
                return;
            }
            if ctrl && i.modifiers.shift && i.key_pressed(Key::Z) || ctrl && i.key_pressed(Key::Y) {
                self.redo_active_doc(state);
                return;
            }
            if ctrl && i.key_pressed(Key::Z) {
                self.undo_active_doc(state);
                return;
            }
            if ctrl && i.key_pressed(Key::J) {
                if let Some(doc) = state.active_document() {
                    self.duplicate_layer_with_pixels(doc.active_layer_id);
                }
                return;
            }
            if ctrl && i.key_pressed(Key::E) && !i.modifiers.shift {
                if let Some(doc) = state.active_document() {
                    self.merge_layer_down_with_pixels(state, doc.active_layer_id);
                }
                return;
            }
            if ctrl && i.key_pressed(Key::G) {
                if let Some(doc) = state.active_document() {
                    self.dispatch(AppCommand::GroupSelectedLayer {
                        id: doc.active_layer_id,
                        clipping: i.modifiers.shift,
                    });
                }
                return;
            }
            if ctrl && i.modifiers.shift && i.key_pressed(Key::E) {
                if let Some(doc) = state.active_document() {
                    self.trigger_export_dialog(ctx, doc);
                }
                return;
            }
            if ctrl
                && i.key_pressed(Key::W)
                && let Some(id) = state.active_doc_id
            {
                self.dispatch(AppCommand::CloseDocument { id });
                return;
            }
            // Krita + universal Ctrl zoom / rotation / selection shortcuts
            if ctrl && (i.key_pressed(Key::Plus) || i.key_pressed(Key::Equals)) {
                self.step_active_zoom(ctx, state, true);
                return;
            }
            if ctrl && i.key_pressed(Key::Minus) {
                self.step_active_zoom(ctx, state, false);
                return;
            }
            if ctrl && i.key_pressed(Key::Num0) {
                self.fit_active_doc(ctx, state);
                return;
            }
            if ctrl && i.key_pressed(Key::Num1) {
                self.set_active_zoom_pct(ctx, state, 100.0);
                return;
            }
            if ctrl && i.key_pressed(Key::OpenBracket) {
                self.rotate_active_by(state, -15.0);
                return;
            }
            if ctrl && i.key_pressed(Key::CloseBracket) {
                self.rotate_active_by(state, 15.0);
                return;
            }
            if ctrl && i.key_pressed(Key::A) {
                if i.modifiers.shift {
                    self.deselect_active(state);
                } else {
                    self.select_all_active(state);
                }
                return;
            }
            if ctrl && i.modifiers.shift && i.key_pressed(Key::D) {
                self.reselect_active(state);
                return;
            }
            if ctrl && i.key_pressed(Key::D) {
                self.deselect_active(state);
                return;
            }
            if ctrl && i.modifiers.shift && i.key_pressed(Key::I) {
                self.invert_selection_active(state);
                return;
            }
            if ctrl && i.key_pressed(Key::I) {
                self.apply_one_click_filter(state, s, s.menu_invert, &InvertFilter);
                return;
            }
            if ctrl && i.modifiers.shift && i.key_pressed(Key::U) {
                self.apply_one_click_filter(state, s, s.menu_desaturate, &DesaturateFilter);
                return;
            }
            if ctrl && i.key_pressed(Key::U) {
                self.open_filter_dialog(state, s, FilterDialogKind::Hsl);
                return;
            }
            if ctrl && i.key_pressed(Key::L) {
                self.open_filter_dialog(state, s, FilterDialogKind::Levels);
                return;
            }
            if ctrl && i.key_pressed(Key::M) {
                self.open_filter_dialog(state, s, FilterDialogKind::Curves);
                return;
            }
            if ctrl && i.key_pressed(Key::R) {
                self.dispatch(AppCommand::SelectTool {
                    tool: ToolId::MarqueeRect,
                });
                return;
            }
            if ctrl && i.key_pressed(Key::H) {
                self.show_selection_edges = !self.show_selection_edges;
                return;
            }
            if ctrl {
                return;
            }

            if i.modifiers.shift && i.key_pressed(Key::F6) {
                self.open_selection_modify_dialog(state, SelectionModifyKind::Feather);
                return;
            }

            if i.key_pressed(Key::F2) {
                if let Some(doc) = state.active_document()
                    && let Some(layer) = doc.layers.iter().find(|l| l.id == doc.active_layer_id)
                {
                    self.renaming_layer_id = Some(layer.id);
                    self.renaming_layer_buf = layer.name.clone();
                }
                return;
            }
            if i.key_pressed(Key::Delete) {
                if state.active_tool == ToolId::Pen
                    && self.pen_tool.mode == PenToolMode::EditNodes
                    && let Some(doc) = state.active_document()
                    && let Ok(lid) = self.check_vector_edit_target(doc)
                    && let Some(node_idx) = self.pen_tool.selected_node_idx
                {
                    let item_idx = self
                        .pen_tool
                        .selected_item_idx
                        .filter(|&idx| self.vector_layers.get(&lid).is_some_and(|v| idx < v.len()))
                        .or_else(|| {
                            self.vector_layers
                                .get(&lid)
                                .and_then(|v| v.len().checked_sub(1))
                        });
                    if let Some(i_idx) = item_idx
                        && self
                            .vector_layers
                            .get(&lid)
                            .and_then(|v| v.get(i_idx))
                            .is_some_and(|it| it.nodes.len() > 2 && node_idx < it.nodes.len())
                    {
                        let before = self.snapshot_layer_pixels(doc, lid);
                        if let Some(items) = self.vector_layers.get_mut(&lid)
                            && let Some(item) = items.get_mut(i_idx)
                        {
                            item.nodes.remove(node_idx);
                            let next_sel = node_idx.min(item.nodes.len().saturating_sub(1));
                            self.pen_tool.selected_node_idx = Some(next_sel);
                        }
                        self.pen_tool.node_menu = None;
                        self.rerender_vector_layer(
                            doc,
                            lid,
                            Some(before),
                            Some("Delete Vector Node"),
                        );
                        return;
                    }
                }
                self.clear_active_layer_pixels(state, s);
                return;
            }
            // Krita single-key canvas navigation:
            // + / = (Zoom In), - (Zoom Out), 1 (100%), 2 (Fit), 3 (Fill)
            if i.key_pressed(Key::Plus) || i.key_pressed(Key::Equals) {
                self.step_active_zoom(ctx, state, true);
                return;
            }
            if i.key_pressed(Key::Minus) {
                self.step_active_zoom(ctx, state, false);
                return;
            }
            if i.key_pressed(Key::Num1) {
                self.set_active_zoom_pct(ctx, state, 100.0);
                return;
            }
            if i.key_pressed(Key::Num2) {
                self.fit_active_doc(ctx, state);
                return;
            }
            if i.key_pressed(Key::Num3) {
                self.fill_active_doc(ctx, state);
                return;
            }
            // Krita canvas rotation: 4 (-15°), 5 / Esc (reset 0°), 6 (+15°), M (Mirror View)
            if i.key_pressed(Key::Num4) {
                self.rotate_active_by(state, -15.0);
                return;
            }
            if i.key_pressed(Key::Num5) || i.key_pressed(Key::Escape) {
                self.set_active_rotation(state, 0.0);
                return;
            }
            if i.key_pressed(Key::Num6) {
                self.rotate_active_by(state, 15.0);
                return;
            }
            if i.modifiers.shift && i.key_pressed(Key::M) {
                self.marquee_ellipse_mode = !self.marquee_ellipse_mode;
                self.dispatch(AppCommand::SelectTool {
                    tool: ToolId::MarqueeRect,
                });
                return;
            }
            if i.key_pressed(Key::M) {
                self.toggle_active_mirror_x(state);
                return;
            }

            // Krita keyboard panning (Arrows, Home/End, PageUp/PageDown)
            let pan_step = if i.modifiers.shift { 192.0 } else { 64.0 };
            if i.key_pressed(Key::ArrowLeft) {
                self.pan_active_by(state, pan_step, 0.0);
                return;
            }
            if i.key_pressed(Key::ArrowRight) {
                self.pan_active_by(state, -pan_step, 0.0);
                return;
            }
            if i.key_pressed(Key::ArrowUp) {
                self.pan_active_by(state, 0.0, pan_step);
                return;
            }
            if i.key_pressed(Key::ArrowDown) {
                self.pan_active_by(state, 0.0, -pan_step);
                return;
            }
            if i.key_pressed(Key::Home) {
                self.scroll_active_corner(state, true);
                return;
            }
            if i.key_pressed(Key::End) {
                self.scroll_active_corner(state, false);
                return;
            }
            if i.key_pressed(Key::PageUp) {
                if i.modifiers.shift {
                    self.scroll_active_page(state, -1.0, 0.0);
                } else {
                    self.scroll_active_page(state, 0.0, -1.0);
                }
                return;
            }
            if i.key_pressed(Key::PageDown) {
                if i.modifiers.shift {
                    self.scroll_active_page(state, 1.0, 0.0);
                } else {
                    self.scroll_active_page(state, 0.0, 1.0);
                }
                return;
            }

            // Krita / Patchy proportional brush size ([ / ]) & opacity (I / O)
            if i.key_pressed(Key::OpenBracket) {
                let next = proportional_brush_size(state.brush_size, false);
                self.dispatch(AppCommand::SetBrushOptions {
                    size: Some(next),
                    hardness: None,
                    opacity: None,
                    flow: None,
                });
                return;
            }
            if i.key_pressed(Key::CloseBracket) {
                let next = proportional_brush_size(state.brush_size, true);
                self.dispatch(AppCommand::SetBrushOptions {
                    size: Some(next),
                    hardness: None,
                    opacity: None,
                    flow: None,
                });
                return;
            }
            if i.key_pressed(Key::I) {
                self.dispatch(AppCommand::SelectTool {
                    tool: ToolId::Eyedropper,
                });
                return;
            }
            if i.key_pressed(Key::O) {
                let next = (state.brush_opacity + 10).min(100);
                self.dispatch(AppCommand::SetBrushOptions {
                    size: None,
                    hardness: None,
                    opacity: Some(next),
                    flow: None,
                });
                return;
            }

            // Krita tool & color shortcuts
            if i.key_pressed(Key::X) {
                self.dispatch(AppCommand::SwapColors);
            } else if i.key_pressed(Key::D) {
                self.dispatch(AppCommand::ResetColors);
            } else if i.key_pressed(Key::B) {
                self.dispatch(AppCommand::SelectTool {
                    tool: ToolId::Brush,
                });
            } else if i.key_pressed(Key::E) {
                // Krita signature: `E` toggles Eraser Mode while keeping the active brush tip!
                self.dispatch(AppCommand::ToggleEraserMode);
            } else if i.key_pressed(Key::Q) {
                self.dispatch(AppCommand::ToggleQuickMask);
            } else if i.key_pressed(Key::F) {
                self.dispatch(AppCommand::SelectTool { tool: ToolId::Fill });
            } else if i.key_pressed(Key::G) {
                self.dispatch(AppCommand::SelectTool {
                    tool: if i.modifiers.shift {
                        ToolId::Gradient
                    } else {
                        ToolId::Fill
                    },
                });
            } else if i.key_pressed(Key::P) {
                self.dispatch(AppCommand::SelectTool { tool: ToolId::Pen });
            } else if i.key_pressed(Key::T) || i.key_pressed(Key::V) {
                self.dispatch(AppCommand::SelectTool { tool: ToolId::Move });
            } else if i.key_pressed(Key::C) {
                self.dispatch(AppCommand::SelectTool { tool: ToolId::Crop });
            } else if i.key_pressed(Key::L) {
                if i.modifiers.shift {
                    self.lasso_polygonal_mode = !self.lasso_polygonal_mode;
                    self.polygonal_lasso_points.clear();
                }
                self.dispatch(AppCommand::SelectTool {
                    tool: ToolId::Lasso,
                });
            } else if i.key_pressed(Key::W) {
                self.dispatch(AppCommand::SelectTool {
                    tool: ToolId::MagicWand,
                });
            } else if i.key_pressed(Key::S) {
                self.dispatch(AppCommand::SelectTool {
                    tool: ToolId::Clone,
                });
            } else if i.key_pressed(Key::R) {
                self.dispatch(AppCommand::SelectTool {
                    tool: if i.modifiers.shift {
                        ToolId::Blur
                    } else {
                        ToolId::RotateView
                    },
                });
            } else if i.key_pressed(Key::U) {
                self.dispatch(AppCommand::SelectTool {
                    tool: ToolId::Shape,
                });
            } else if i.key_pressed(Key::H) {
                self.dispatch(AppCommand::SelectTool { tool: ToolId::Hand });
            } else if i.key_pressed(Key::Z) {
                self.dispatch(AppCommand::SelectTool { tool: ToolId::Zoom });
            }
        }
    }

    fn render_menubar(&mut self, ui: &mut Ui, state: &AppState, s: &Strings) {
        let ctx = ui.ctx().clone();
        menubar_strip(ui, |ui| {
            sharp_menu(ui, s.menu_file, |ui| {
                if sharp_menu_item(ui, s.new_document, Some("Ctrl+N")) {
                    self.open_new_document(state);
                    ui.close();
                }
                if sharp_menu_item(ui, s.open_file, Some("Ctrl+O")) {
                    self.trigger_open_dialog(&ctx);
                    ui.close();
                }
                if sharp_menu_item(ui, s.close_tab, Some("Ctrl+W")) {
                    if let Some(id) = state.active_doc_id {
                        self.dispatch(AppCommand::CloseDocument { id });
                    }
                    ui.close();
                }
                sharp_menu_separator(ui);
                if sharp_menu_item(ui, s.save, Some("Ctrl+S")) {
                    if let Some(doc) = state.active_document() {
                        if let Some(p) = doc.file_path.as_deref() {
                            self.save_document_to_ora(doc, Path::new(p));
                        } else {
                            self.trigger_save_ora_dialog(&ctx, doc);
                        }
                    }
                    ui.close();
                }
                if sharp_menu_item(ui, s.save_as, Some("Ctrl+Shift+S")) {
                    if let Some(doc) = state.active_document() {
                        self.trigger_save_ora_dialog(&ctx, doc);
                    }
                    ui.close();
                }
                if let Some(doc) = state.active_document()
                    && let Some(imp) = doc.import_path.as_deref()
                {
                    let fname = Path::new(imp)
                        .file_name()
                        .and_then(|n| n.to_str())
                        .unwrap_or("file");
                    let lbl = format!("{} {fname}", s.overwrite_file);
                    if sharp_menu_item(ui, &lbl, None) {
                        self.export_document_to_raster(doc, Path::new(imp), true);
                        ui.close();
                    }
                }
                if sharp_menu_item(ui, s.export, Some("Ctrl+Shift+E")) {
                    if let Some(doc) = state.active_document() {
                        self.trigger_export_dialog(&ctx, doc);
                    }
                    ui.close();
                }
                sharp_menu_separator(ui);
                if sharp_menu_item(ui, s.quit, Some("Ctrl+Q")) {
                    let _ = self.host.quit_tx.send(true);
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                    ui.close();
                }
            });

            sharp_menu(ui, s.menu_edit, |ui| {
                if sharp_menu_item(ui, s.undo, Some("Ctrl+Z")) {
                    self.undo_active_doc(state);
                    ui.close();
                }
                if sharp_menu_item(ui, s.redo, Some("Ctrl+Y")) {
                    self.redo_active_doc(state);
                    ui.close();
                }
                sharp_menu_separator(ui);
                if sharp_menu_item(ui, s.menu_free_transform, Some("Ctrl+T")) {
                    self.begin_free_transform(state, s);
                    ui.close();
                }
                sharp_menu_separator(ui);
                if sharp_menu_item(ui, s.preferences, Some("Ctrl+K")) {
                    self.open_preferences(state);
                    ui.close();
                }
            });

            sharp_menu(ui, s.menu_image, |ui| {
                if sharp_menu_item(ui, s.menu_image_size, Some("Ctrl+Alt+I")) {
                    self.open_image_size_dialog(state);
                    ui.close();
                }
                if sharp_menu_item(ui, s.menu_canvas_size, Some("Ctrl+Alt+C")) {
                    self.open_canvas_size_dialog(state);
                    ui.close();
                }
                sharp_menu_separator(ui);
                if sharp_menu_item(ui, s.menu_crop_to_selection, None) {
                    self.crop_to_selection(&ctx, state, s);
                    ui.close();
                }
                sharp_menu_separator(ui);
                sharp_menu(ui, s.menu_image_rotation, |ui| {
                    if sharp_menu_item(ui, s.menu_rotate_90_cw, None) {
                        self.apply_document_quick_transform(
                            &ctx,
                            state,
                            QuickTransformKind::Rotate90Cw,
                        );
                        ui.close();
                    }
                    if sharp_menu_item(ui, s.menu_rotate_90_ccw, None) {
                        self.apply_document_quick_transform(
                            &ctx,
                            state,
                            QuickTransformKind::Rotate90Ccw,
                        );
                        ui.close();
                    }
                    if sharp_menu_item(ui, s.menu_rotate_180, None) {
                        self.apply_document_quick_transform(
                            &ctx,
                            state,
                            QuickTransformKind::Rotate180,
                        );
                        ui.close();
                    }
                    sharp_menu_separator(ui);
                    if sharp_menu_item(ui, s.menu_flip_horizontal, None) {
                        self.apply_document_quick_transform(
                            &ctx,
                            state,
                            QuickTransformKind::FlipHorizontal,
                        );
                        ui.close();
                    }
                    if sharp_menu_item(ui, s.menu_flip_vertical, None) {
                        self.apply_document_quick_transform(
                            &ctx,
                            state,
                            QuickTransformKind::FlipVertical,
                        );
                        ui.close();
                    }
                });
            });

            sharp_menu(ui, s.menu_layer, |ui| {
                if sharp_menu_item(ui, s.new_layer, Some("Ctrl+Shift+N")) {
                    self.dispatch(AppCommand::AddLayer { name: None });
                    ui.close();
                }
                if sharp_menu_item(ui, s.delete_layer, Some("Del")) {
                    if let Some(doc) = state.active_document() {
                        self.dispatch(AppCommand::RemoveLayer {
                            id: doc.active_layer_id,
                        });
                    }
                    ui.close();
                }
                sharp_menu_separator(ui);
                sharp_menu(ui, s.menu_layer_transform, |ui| {
                    if sharp_menu_item(ui, s.menu_flip_horizontal, None) {
                        self.apply_layer_quick_transform(
                            state,
                            s,
                            QuickTransformKind::FlipHorizontal,
                        );
                        ui.close();
                    }
                    if sharp_menu_item(ui, s.menu_flip_vertical, None) {
                        self.apply_layer_quick_transform(
                            state,
                            s,
                            QuickTransformKind::FlipVertical,
                        );
                        ui.close();
                    }
                    sharp_menu_separator(ui);
                    if sharp_menu_item(ui, s.menu_rotate_90_cw, None) {
                        self.apply_layer_quick_transform(state, s, QuickTransformKind::Rotate90Cw);
                        ui.close();
                    }
                    if sharp_menu_item(ui, s.menu_rotate_90_ccw, None) {
                        self.apply_layer_quick_transform(state, s, QuickTransformKind::Rotate90Ccw);
                        ui.close();
                    }
                    if sharp_menu_item(ui, s.menu_rotate_180, None) {
                        self.apply_layer_quick_transform(state, s, QuickTransformKind::Rotate180);
                        ui.close();
                    }
                });
            });

            sharp_menu(ui, s.menu_select, |ui| {
                if sharp_menu_item(ui, s.sel_select_all, Some("Ctrl+A")) {
                    self.select_all_active(state);
                    ui.close();
                }
                if sharp_menu_item(ui, s.sel_deselect, Some("Ctrl+D")) {
                    self.deselect_active(state);
                    ui.close();
                }
                if sharp_menu_item(ui, s.menu_reselect, Some("Ctrl+Shift+D")) {
                    self.reselect_active(state);
                    ui.close();
                }
                if sharp_menu_item(ui, s.sel_invert, Some("Ctrl+Shift+I")) {
                    self.invert_selection_active(state);
                    ui.close();
                }
                sharp_menu_separator(ui);
                if sharp_menu_item(ui, s.menu_sel_from_layer_alpha, None) {
                    if let Some(doc) = state.active_document() {
                        self.select_from_layer_alpha(
                            state,
                            doc.active_layer_id,
                            SelectionOp::Replace,
                        );
                    }
                    ui.close();
                }
                sharp_menu_separator(ui);
                sharp_menu(ui, s.menu_select_modify, |ui| {
                    if sharp_menu_item(ui, s.menu_sel_feather, Some("Shift+F6")) {
                        self.open_selection_modify_dialog(state, SelectionModifyKind::Feather);
                        ui.close();
                    }
                    if sharp_menu_item(ui, s.menu_sel_expand, None) {
                        self.open_selection_modify_dialog(state, SelectionModifyKind::Expand);
                        ui.close();
                    }
                    if sharp_menu_item(ui, s.menu_sel_contract, None) {
                        self.open_selection_modify_dialog(state, SelectionModifyKind::Contract);
                        ui.close();
                    }
                    if sharp_menu_item(ui, s.menu_sel_border, None) {
                        self.open_selection_modify_dialog(state, SelectionModifyKind::Border);
                        ui.close();
                    }
                    if sharp_menu_item(ui, s.menu_sel_smooth, None) {
                        self.open_selection_modify_dialog(state, SelectionModifyKind::Smooth);
                        ui.close();
                    }
                });
                sharp_menu_separator(ui);
                if sharp_menu_selectable_item(
                    ui,
                    &format!("{}  (Ctrl+H)", s.menu_sel_show_edges),
                    self.show_selection_edges,
                ) {
                    self.show_selection_edges = !self.show_selection_edges;
                    ui.close();
                }
                if sharp_menu_selectable_item(ui, s.opt_quick_mask, state.quick_mask) {
                    self.dispatch(AppCommand::ToggleQuickMask);
                    ui.close();
                }
            });

            sharp_menu(ui, s.menu_filter, |ui| {
                sharp_menu(ui, s.menu_adjust, |ui| {
                    if sharp_menu_item(ui, s.menu_auto_contrast, None) {
                        self.apply_one_click_filter(
                            state,
                            s,
                            s.menu_auto_contrast,
                            &AutoContrastFilter,
                        );
                        ui.close();
                    }
                    if sharp_menu_item(ui, s.menu_auto_levels, None) {
                        self.apply_one_click_filter(
                            state,
                            s,
                            s.menu_auto_levels,
                            &AutoLevelsFilter,
                        );
                        ui.close();
                    }
                    if sharp_menu_item(ui, s.menu_auto_color, None) {
                        self.apply_one_click_filter(state, s, s.menu_auto_color, &AutoColorFilter);
                        ui.close();
                    }
                    sharp_menu_separator(ui);
                    if sharp_menu_item(ui, s.menu_brightness_contrast, None) {
                        self.open_filter_dialog(state, s, FilterDialogKind::BrightnessContrast);
                        ui.close();
                    }
                    if sharp_menu_item(ui, s.menu_hsl, Some("Ctrl+U")) {
                        self.open_filter_dialog(state, s, FilterDialogKind::Hsl);
                        ui.close();
                    }
                    if sharp_menu_item(ui, s.menu_levels, Some("Ctrl+L")) {
                        self.open_filter_dialog(state, s, FilterDialogKind::Levels);
                        ui.close();
                    }
                    if sharp_menu_item(ui, s.menu_curves, Some("Ctrl+M")) {
                        self.open_filter_dialog(state, s, FilterDialogKind::Curves);
                        ui.close();
                    }
                    sharp_menu_separator(ui);
                    if sharp_menu_item(ui, s.menu_invert, Some("Ctrl+I")) {
                        self.apply_one_click_filter(state, s, s.menu_invert, &InvertFilter);
                        ui.close();
                    }
                    if sharp_menu_item(ui, s.menu_desaturate, Some("Ctrl+Shift+U")) {
                        self.apply_one_click_filter(state, s, s.menu_desaturate, &DesaturateFilter);
                        ui.close();
                    }
                });
                sharp_menu(ui, s.menu_blur, |ui| {
                    if sharp_menu_item(ui, s.menu_gaussian_blur, None) {
                        self.open_filter_dialog(state, s, FilterDialogKind::GaussianBlur);
                        ui.close();
                    }
                });
                sharp_menu(ui, s.menu_enhance, |ui| {
                    if sharp_menu_item(ui, s.menu_sharpen, None) {
                        self.open_filter_dialog(state, s, FilterDialogKind::Sharpen);
                        ui.close();
                    }
                });
            });

            sharp_menu(ui, s.menu_view, |ui| {
                if sharp_menu_item(ui, s.zoom_in, Some("+")) {
                    self.step_active_zoom(&ctx, state, true);
                    ui.close();
                }
                if sharp_menu_item(ui, s.zoom_out, Some("-")) {
                    self.step_active_zoom(&ctx, state, false);
                    ui.close();
                }
                if sharp_menu_item(ui, s.actual_size, Some("1")) {
                    self.set_active_zoom_pct(&ctx, state, 100.0);
                    ui.close();
                }
                if sharp_menu_item(ui, s.fit_canvas, Some("2")) {
                    self.fit_active_doc(&ctx, state);
                    ui.close();
                }
                if sharp_menu_item(ui, s.fill_canvas, Some("3")) {
                    self.fill_active_doc(&ctx, state);
                    ui.close();
                }
                sharp_menu_separator(ui);
                if sharp_menu_item(ui, s.rotate_left, Some("4")) {
                    self.rotate_active_by(state, -15.0);
                    ui.close();
                }
                if sharp_menu_item(ui, s.rotate_right, Some("6")) {
                    self.rotate_active_by(state, 15.0);
                    ui.close();
                }
                if sharp_menu_item(ui, s.reset_rotation, Some("5")) {
                    self.set_active_rotation(state, 0.0);
                    ui.close();
                }
                let mirrored = state
                    .active_doc_id
                    .and_then(|id| self.views_by_doc.get(&id))
                    .is_some_and(|v| v.mirrored_x);
                if sharp_menu_selectable_item(ui, "Mirror View (M)", mirrored) {
                    self.toggle_active_mirror_x(state);
                    ui.close();
                }
                sharp_menu_separator(ui);
                if sharp_menu_selectable_item(ui, s.show_extras, state.show_extras) {
                    self.dispatch(AppCommand::ToggleExtras);
                }
                if sharp_menu_selectable_item(ui, s.show_rulers, state.show_rulers) {
                    self.dispatch(AppCommand::ToggleRulers);
                }
                if sharp_menu_selectable_item(ui, s.show_grid, state.show_grid) {
                    self.dispatch(AppCommand::ToggleGrid);
                }
                if sharp_menu_selectable_item(ui, s.show_guides, state.show_guides) {
                    self.dispatch(AppCommand::ToggleGuides);
                }
                if sharp_menu_selectable_item(ui, s.show_pixel_grid, state.show_pixel_grid) {
                    self.dispatch(AppCommand::TogglePixelGrid);
                }
                sharp_menu_separator(ui);
                sharp_menu(ui, s.theme, |ui| {
                    for (mode, lbl) in [
                        (ThemePref::System, s.theme_system),
                        (ThemePref::Dark, s.theme_dark),
                        (ThemePref::Light, s.theme_light),
                    ] {
                        if sharp_menu_selectable_item(ui, lbl, state.preferences.theme == mode) {
                            let mut next = state.preferences.clone();
                            next.theme = mode;
                            self.dispatch(AppCommand::UpdatePreferences { preferences: next });
                            ui.close();
                        }
                    }
                });
                sharp_menu(ui, s.language, |ui| {
                    for loc in Locale::ALL {
                        if sharp_menu_selectable_item(
                            ui,
                            loc.native_label(),
                            state.preferences.locale == loc,
                        ) {
                            let mut next = state.preferences.clone();
                            next.locale = loc;
                            self.dispatch(AppCommand::UpdatePreferences { preferences: next });
                            ui.close();
                        }
                    }
                });
            });

            sharp_menu(ui, s.menu_window, |ui| {
                if sharp_menu_selectable_item(
                    ui,
                    s.show_panel_titles,
                    state.preferences.show_panel_titles,
                ) {
                    let mut next = state.preferences.clone();
                    next.show_panel_titles = !next.show_panel_titles;
                    self.dispatch(AppCommand::UpdatePreferences { preferences: next });
                }
                sharp_menu_separator(ui);
                if sharp_menu_item(ui, s.reset_workspace, None) {
                    self.color_panel_tab = 0;
                    self.color_panel_collapsed = false;
                    self.layers_group_tab = 0;
                    self.layers_panel_collapsed = false;
                    self.bottom_panel_tab = 0;
                    self.bottom_panel_collapsed = true;
                    self.dispatch(AppCommand::SetRightSidebarWidth { width: 280 });
                    ui.close();
                }
            });

            sharp_menu(ui, s.menu_help, |ui| {
                if sharp_menu_item(ui, s.about, None) {
                    self.about_dialog_state.request_auto_fit();
                    self.about_open = true;
                    ui.close();
                }
            });
        });
    }

    fn render_toolbar(&mut self, ui: &mut Ui, state: &AppState, s: &Strings) {
        let ctx = ui.ctx().clone();
        toolbar_strip(ui, |ui| {
            let p = sharp_palette(&ctx);

            // Free Transform (`Ctrl+T`) interactive options bar takes priority while active
            if self.free_transform.is_some() {
                let (ic_rect, _) = ui.allocate_exact_size(Vec2::splat(20.0), Sense::hover());
                paint_svg_icon(
                    ui.painter(),
                    ic_rect.shrink(2.0),
                    PainterIcon::Move,
                    p.accent_hover,
                );
                ui.label(s.menu_free_transform);
                toolbar_divider(ui);

                let mut changed = false;
                let mut do_apply = false;
                let mut do_cancel = false;
                if let Some(ft) = self.free_transform.as_mut() {
                    let base = ft.session.base_rect();
                    let base_w = base.width().max(1) as f32;
                    let base_h = base.height().max(1) as f32;
                    let cw = ft.session.canvas_w().max(1) as f32;
                    let ch = ft.session.canvas_h().max(1) as f32;

                    let mut cur_w = (base_w * ft.session.transform.scale_x).max(1.0);
                    let mut cur_h = (base_h * ft.session.transform.scale_y).max(1.0);
                    let mut cur_x = ft.session.transform.center_x - cur_w * 0.5;
                    let mut cur_y = ft.session.transform.center_y - cur_h * 0.5;
                    let mut ang = ft.session.transform.angle_rad.to_degrees();

                    if sharp_scrubber(ui, "X", &mut cur_x, -cw..=(cw * 2.0), "", 72.0) {
                        ft.session.transform.center_x = cur_x + cur_w * 0.5;
                        changed = true;
                    }
                    if sharp_scrubber(ui, "Y", &mut cur_y, -ch..=(ch * 2.0), "", 72.0) {
                        ft.session.transform.center_y = cur_y + cur_h * 0.5;
                        changed = true;
                    }
                    if sharp_scrubber(ui, "W", &mut cur_w, 1.0..=(cw * 4.0), "", 76.0) {
                        ft.session.transform.scale_x = (cur_w / base_w).clamp(0.02, 32.0);
                        changed = true;
                    }
                    if sharp_scrubber(ui, "H", &mut cur_h, 1.0..=(ch * 4.0), "", 76.0) {
                        ft.session.transform.scale_y = (cur_h / base_h).clamp(0.02, 32.0);
                        changed = true;
                    }
                    if sharp_scrubber(ui, s.transform_angle, &mut ang, -180.0..=180.0, "°", 88.0) {
                        ft.session.transform.angle_rad = ang.to_radians();
                        changed = true;
                    }
                    toolbar_divider(ui);
                    if sharp_button(
                        ui,
                        "Flip H",
                        None,
                        if ft.session.transform.flip_h {
                            ButtonVariant::Primary
                        } else {
                            ButtonVariant::Secondary
                        },
                        Vec2::new(50.0, 22.0),
                    )
                    .clicked()
                    {
                        ft.session.transform.flip_h = !ft.session.transform.flip_h;
                        changed = true;
                    }
                    if sharp_button(
                        ui,
                        "Flip V",
                        None,
                        if ft.session.transform.flip_v {
                            ButtonVariant::Primary
                        } else {
                            ButtonVariant::Secondary
                        },
                        Vec2::new(50.0, 22.0),
                    )
                    .clicked()
                    {
                        ft.session.transform.flip_v = !ft.session.transform.flip_v;
                        changed = true;
                    }
                    toolbar_divider(ui);
                    ui.label(
                        egui::RichText::new(s.transform_interp)
                            .small()
                            .color(p.text_secondary),
                    );
                    if sharp_segmented_control(
                        ui,
                        &mut ft.session.filter,
                        &[
                            (ResampleFilter::Bilinear, "Bilinear"),
                            (ResampleFilter::Nearest, "Nearest"),
                        ],
                        22.0,
                    ) {
                        changed = true;
                    }
                    toolbar_divider(ui);
                    if sharp_button(
                        ui,
                        s.apply_action,
                        None,
                        ButtonVariant::Primary,
                        Vec2::new(62.0, 22.0),
                    )
                    .clicked()
                    {
                        do_apply = true;
                    }
                    if sharp_button(
                        ui,
                        s.dialog_cancel,
                        None,
                        ButtonVariant::Secondary,
                        Vec2::new(62.0, 22.0),
                    )
                    .clicked()
                    {
                        do_cancel = true;
                    }
                }
                if changed {
                    self.update_free_transform_preview();
                }
                if do_apply {
                    self.commit_free_transform();
                } else if do_cancel {
                    self.cancel_free_transform();
                }
                return;
            }

            let tool_icon = map_tool_icon(state.active_tool);
            let (ic_rect, _) = ui.allocate_exact_size(Vec2::splat(20.0), Sense::hover());
            paint_svg_icon(ui.painter(), ic_rect.shrink(2.0), tool_icon, p.accent_hover);
            ui.label(format!("{:?}", state.active_tool));
            toolbar_divider(ui);

            match state.active_tool {
                ToolId::Crop => {
                    let doc_dims = state.active_document().map(|d| (d.id, d.width, d.height));
                    if let Some((doc_id, dw, dh)) = doc_dims {
                        self.crop_tool.ensure_doc(doc_id);
                        ui.label(
                            egui::RichText::new(s.crop_aspect)
                                .small()
                                .color(p.text_secondary),
                        );
                        let aspect_opts: Vec<(CropAspectMode, &str)> = CropAspectMode::ALL
                            .iter()
                            .map(|&m| (m, m.label(s)))
                            .collect();
                        if sharp_dropdown(
                            ui,
                            "crop_aspect_dd",
                            &mut self.crop_tool.aspect_mode,
                            &aspect_opts,
                            86.0,
                        ) && let Some(r) = self.crop_tool.rect
                            && let Some(ratio) = self.crop_tool.aspect_mode.ratio(dw, dh)
                        {
                            let w = r.width() as f32;
                            let target_h =
                                (w / ratio).round().clamp(1.0, (dh - r.y0) as f32) as u32;
                            self.crop_tool.rect = Some(PixelRect {
                                x0: r.x0,
                                y0: r.y0,
                                x1: r.x1,
                                y1: (r.y0 + target_h).min(dh),
                            });
                        }
                        toolbar_divider(ui);
                        let cur = self.crop_tool.rect.unwrap_or(PixelRect {
                            x0: 0,
                            y0: 0,
                            x1: dw,
                            y1: dh,
                        });
                        let mut x = cur.x0 as f32;
                        let mut y = cur.y0 as f32;
                        let mut w = cur.width() as f32;
                        let mut h = cur.height() as f32;
                        let mut edited = false;
                        if sharp_scrubber(
                            ui,
                            "X",
                            &mut x,
                            0.0..=(dw.saturating_sub(1) as f32),
                            "",
                            68.0,
                        ) {
                            edited = true;
                        }
                        if sharp_scrubber(
                            ui,
                            "Y",
                            &mut y,
                            0.0..=(dh.saturating_sub(1) as f32),
                            "",
                            68.0,
                        ) {
                            edited = true;
                        }
                        if sharp_scrubber(ui, "W", &mut w, 1.0..=(dw as f32), "", 72.0) {
                            if let Some(ratio) = self.crop_tool.aspect_mode.ratio(dw, dh) {
                                h = (w / ratio).clamp(1.0, dh as f32);
                            }
                            edited = true;
                        }
                        if sharp_scrubber(ui, "H", &mut h, 1.0..=(dh as f32), "", 72.0) {
                            if let Some(ratio) = self.crop_tool.aspect_mode.ratio(dw, dh) {
                                w = (h * ratio).clamp(1.0, dw as f32);
                            }
                            edited = true;
                        }
                        if edited {
                            let nx0 = (x.round() as u32).min(dw.saturating_sub(1));
                            let ny0 = (y.round() as u32).min(dh.saturating_sub(1));
                            let nx1 = (nx0 + (w.round() as u32).max(1)).min(dw);
                            let ny1 = (ny0 + (h.round() as u32).max(1)).min(dh);
                            self.crop_tool.rect = Some(PixelRect {
                                x0: nx0,
                                y0: ny0,
                                x1: nx1,
                                y1: ny1,
                            });
                        }
                        toolbar_divider(ui);
                        let has_crop = self.crop_tool.rect.is_some();
                        ui.add_enabled_ui(has_crop, |ui| {
                            if sharp_button(
                                ui,
                                s.apply_action,
                                None,
                                ButtonVariant::Primary,
                                Vec2::new(62.0, 22.0),
                            )
                            .clicked()
                                && let Some(rect) = self.crop_tool.rect
                            {
                                self.apply_document_crop(&ctx, state, rect, "Crop");
                            }
                            if sharp_button(
                                ui,
                                s.dialog_cancel,
                                None,
                                ButtonVariant::Secondary,
                                Vec2::new(62.0, 22.0),
                            )
                            .clicked()
                            {
                                self.crop_tool.clear();
                            }
                        });
                    }
                }
                ToolId::Move => {
                    if sharp_button(
                        ui,
                        s.menu_free_transform,
                        None,
                        ButtonVariant::Secondary,
                        Vec2::new(116.0, 22.0),
                    )
                    .clicked()
                    {
                        self.begin_free_transform(state, s);
                    }
                }
                ToolId::Zoom => {
                    if sharp_icon_button(
                        ui,
                        PainterIcon::ZoomIn,
                        Vec2::splat(24.0),
                        !state.zoom_tool_zooms_out,
                        s.zoom_in,
                    )
                    .clicked()
                    {
                        self.dispatch(AppCommand::SetZoomToolOptions {
                            zooms_out: Some(false),
                            scrubby: None,
                        });
                    }
                    if sharp_icon_button(
                        ui,
                        PainterIcon::ZoomOut,
                        Vec2::splat(24.0),
                        state.zoom_tool_zooms_out,
                        s.zoom_out,
                    )
                    .clicked()
                    {
                        self.dispatch(AppCommand::SetZoomToolOptions {
                            zooms_out: Some(true),
                            scrubby: None,
                        });
                    }
                    toolbar_divider(ui);
                    let mut scrubby = state.zoom_scrubby;
                    if sharp_checkbox(ui, &mut scrubby, s.scrubby_zoom).changed() {
                        self.dispatch(AppCommand::SetZoomToolOptions {
                            zooms_out: None,
                            scrubby: Some(scrubby),
                        });
                    }
                    toolbar_divider(ui);
                    if sharp_button(
                        ui,
                        "100%",
                        None,
                        ButtonVariant::Secondary,
                        Vec2::new(48.0, 22.0),
                    )
                    .clicked()
                    {
                        self.set_active_zoom_pct(&ctx, state, 100.0);
                    }
                    if sharp_button(
                        ui,
                        s.fit_canvas,
                        None,
                        ButtonVariant::Secondary,
                        Vec2::new(78.0, 22.0),
                    )
                    .clicked()
                    {
                        self.fit_active_doc(&ctx, state);
                    }
                    if sharp_button(
                        ui,
                        s.fill_canvas,
                        None,
                        ButtonVariant::Secondary,
                        Vec2::new(78.0, 22.0),
                    )
                    .clicked()
                    {
                        self.fill_active_doc(&ctx, state);
                    }
                }
                ToolId::Hand => {
                    if sharp_button(
                        ui,
                        "100%",
                        None,
                        ButtonVariant::Secondary,
                        Vec2::new(48.0, 22.0),
                    )
                    .clicked()
                    {
                        self.set_active_zoom_pct(&ctx, state, 100.0);
                    }
                    if sharp_button(
                        ui,
                        s.fit_canvas,
                        None,
                        ButtonVariant::Secondary,
                        Vec2::new(78.0, 22.0),
                    )
                    .clicked()
                    {
                        self.fit_active_doc(&ctx, state);
                    }
                    if sharp_button(
                        ui,
                        s.fill_canvas,
                        None,
                        ButtonVariant::Secondary,
                        Vec2::new(78.0, 22.0),
                    )
                    .clicked()
                    {
                        self.fill_active_doc(&ctx, state);
                    }
                }
                ToolId::RotateView => {
                    let cur_angle = state
                        .active_doc_id
                        .and_then(|id| self.views_by_doc.get(&id))
                        .map(|v| v.angle_deg)
                        .unwrap_or(0.0);
                    let mut ang = cur_angle as f32;
                    if sharp_scrubber(ui, s.rotation_angle, &mut ang, -180.0..=180.0, "°", 112.0) {
                        self.set_active_rotation(state, ang as f64);
                    }
                    if sharp_button(
                        ui,
                        s.reset_rotation,
                        None,
                        ButtonVariant::Secondary,
                        Vec2::new(84.0, 22.0),
                    )
                    .clicked()
                    {
                        self.set_active_rotation(state, 0.0);
                    }
                }
                ToolId::MarqueeRect | ToolId::Lasso | ToolId::MagicWand => {
                    if state.active_tool == ToolId::MarqueeRect {
                        ui.allocate_ui(Vec2::new(240.0, 22.0), |ui| {
                            sharp_segmented_control(
                                ui,
                                &mut self.marquee_ellipse_mode,
                                &[(false, s.tool_marquee_rect), (true, s.tool_marquee_ellipse)],
                                22.0,
                            );
                        });
                        toolbar_divider(ui);
                    } else if state.active_tool == ToolId::Lasso {
                        let prev = self.lasso_polygonal_mode;
                        ui.allocate_ui(Vec2::new(196.0, 22.0), |ui| {
                            sharp_segmented_control(
                                ui,
                                &mut self.lasso_polygonal_mode,
                                &[(false, s.tool_lasso), (true, s.tool_lasso_poly)],
                                22.0,
                            );
                        });
                        if self.lasso_polygonal_mode != prev {
                            self.polygonal_lasso_points.clear();
                            self.lasso_points.clear();
                        }
                        toolbar_divider(ui);
                    }

                    let mut op = state.selection_op;
                    ui.allocate_ui(Vec2::new(220.0, 22.0), |ui| {
                        if sharp_segmented_control(
                            ui,
                            &mut op,
                            &[
                                (SelectionOp::Replace, s.sel_op_replace),
                                (SelectionOp::Add, s.sel_op_add),
                                (SelectionOp::Subtract, s.sel_op_sub),
                                (SelectionOp::Intersect, s.sel_op_intersect),
                            ],
                            22.0,
                        ) {
                            self.dispatch(AppCommand::SetSelectionOptions {
                                op: Some(op),
                                wand_tolerance: None,
                            });
                        }
                    });

                    toolbar_divider(ui);
                    if state.active_tool == ToolId::MagicWand {
                        let mut tol = state.wand_tolerance as f32;
                        if sharp_scrubber(ui, s.sel_tolerance, &mut tol, 0.0..=255.0, "", 108.0) {
                            self.dispatch(AppCommand::SetSelectionOptions {
                                op: None,
                                wand_tolerance: Some(tol.round() as u8),
                            });
                        }
                        toolbar_divider(ui);
                        sharp_checkbox(ui, &mut self.wand_contiguous, s.sel_contiguous);
                        sharp_checkbox(
                            ui,
                            &mut self.wand_sample_all_layers,
                            s.sel_sample_all_layers,
                        );
                        sharp_checkbox(ui, &mut self.selection_anti_alias, s.sel_anti_alias);
                    } else {
                        sharp_checkbox(ui, &mut self.selection_anti_alias, s.sel_anti_alias);
                        toolbar_divider(ui);
                        sharp_scrubber(
                            ui,
                            s.sel_feather_px,
                            &mut self.selection_feather_px,
                            0.0..=64.0,
                            " px",
                            112.0,
                        );
                    }

                    toolbar_divider(ui);
                    if sharp_button(
                        ui,
                        s.sel_deselect,
                        None,
                        ButtonVariant::Secondary,
                        Vec2::new(72.0, 22.0),
                    )
                    .clicked()
                    {
                        self.deselect_active(state);
                    }
                }
                ToolId::Eyedropper => {
                    render_eyedropper_options(ui, &mut self.eyedropper_tool, s);
                }
                ToolId::Fill => {
                    render_fill_options(ui, &mut self.fill_tool, s);
                }
                ToolId::Gradient => {
                    render_gradient_options(
                        ui,
                        &mut self.gradient_tool,
                        state.fg_color,
                        state.bg_color,
                        s,
                    );
                }
                ToolId::Shape => {
                    render_shape_options(ui, &mut self.shape_tool, s);
                }
                ToolId::Pen => {
                    render_pen_options(ui, &mut self.pen_tool, s);
                }
                _ => {
                    // Krita + Patchy Brush Preset Picker + Eraser Mode (E) + Core Options + Tip Settings
                    let preset_items: Vec<BrushPresetUiItem<'_>> = BUILTIN_BRUSH_PRESETS
                        .iter()
                        .map(|bp| BrushPresetUiItem {
                            id: bp.id,
                            name: bp.name,
                            is_square: bp.tip_shape == BrushTipShape::Square,
                            size: bp.size,
                            hardness: bp.hardness,
                            roundness: bp.roundness_pct,
                            angle_deg: bp.angle_deg,
                            is_eraser: bp.eraser_mode,
                        })
                        .collect();
                    if let Some(pid) = brush_preset_picker(
                        ui,
                        &state.brush_preset_id,
                        &preset_items,
                        &mut self.brush_preset_filter,
                        s.brush_preset_filter,
                    ) {
                        self.apply_builtin_preset(pid);
                    }
                    if sharp_icon_button(
                        ui,
                        PainterIcon::Eraser,
                        Vec2::splat(24.0),
                        state.eraser_mode || state.active_tool == ToolId::Eraser,
                        s.brush_eraser_mode_tip,
                    )
                    .clicked()
                    {
                        self.dispatch(AppCommand::ToggleEraserMode);
                    }
                    toolbar_divider(ui);
                    let mut size = state.brush_size as f32;
                    if sharp_scrubber(ui, s.opt_size, &mut size, 1.0..=500.0, " px", 86.0) {
                        self.dispatch(AppCommand::SetBrushOptions {
                            size: Some(size.round() as u16),
                            hardness: None,
                            opacity: None,
                            flow: None,
                        });
                    }
                    let mut hardness = state.brush_hardness as f32;
                    if sharp_scrubber(ui, s.opt_hardness, &mut hardness, 0.0..=100.0, "%", 96.0) {
                        self.dispatch(AppCommand::SetBrushOptions {
                            size: None,
                            hardness: Some(hardness.round() as u8),
                            opacity: None,
                            flow: None,
                        });
                    }
                    let mut opacity = state.brush_opacity as f32;
                    if sharp_scrubber(ui, s.opt_opacity, &mut opacity, 0.0..=100.0, "%", 92.0) {
                        self.dispatch(AppCommand::SetBrushOptions {
                            size: None,
                            hardness: None,
                            opacity: Some(opacity.round() as u8),
                            flow: None,
                        });
                    }
                    let mut flow = state.brush_flow as f32;
                    if sharp_scrubber(ui, s.opt_flow, &mut flow, 0.0..=100.0, "%", 82.0) {
                        self.dispatch(AppCommand::SetBrushOptions {
                            size: None,
                            hardness: None,
                            opacity: None,
                            flow: Some(flow.round() as u8),
                        });
                    }
                    let mut smooth = state.brush_smoothing_pct as f32;
                    if sharp_scrubber(ui, s.brush_smoothing, &mut smooth, 0.0..=100.0, "%", 90.0) {
                        self.dispatch(AppCommand::SetBrushTipOptions {
                            tip_shape: None,
                            spacing_pct: None,
                            roundness_pct: None,
                            angle_deg: None,
                            smoothing_mode: None,
                            smoothing_pct: Some(smooth.round() as u8),
                        });
                    }
                    // Advanced Brush Tip Settings popup (Round/Square, Spacing, Roundness, Angle, Smoothing Mode)
                    let tip_btn = sharp_icon_button(
                        ui,
                        PainterIcon::Settings,
                        Vec2::splat(24.0),
                        false,
                        s.brush_tip_settings,
                    );
                    egui::Popup::menu(&tip_btn)
                        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
                        .show(|ui| {
                            ui.set_width(232.0);
                            ui.set_max_width(232.0);
                            Frame::NONE
                                .inner_margin(Margin::symmetric(10, 8))
                                .show(ui, |ui| {
                                    ui.spacing_mut().item_spacing.y = 6.0;
                                    ui.label(
                                        egui::RichText::new(s.brush_tip_shape)
                                            .small()
                                            .color(p.text_secondary),
                                    );
                                    let mut shape = state.brush_tip_shape;
                                    if sharp_segmented_control(
                                        ui,
                                        &mut shape,
                                        &[
                                            (BrushTipShape::Round, s.brush_shape_round),
                                            (BrushTipShape::Square, s.brush_shape_square),
                                        ],
                                        22.0,
                                    ) {
                                        self.dispatch(AppCommand::SetBrushTipOptions {
                                            tip_shape: Some(shape),
                                            spacing_pct: None,
                                            roundness_pct: None,
                                            angle_deg: None,
                                            smoothing_mode: None,
                                            smoothing_pct: None,
                                        });
                                    }
                                    let mut spacing = state.brush_spacing_pct as f32;
                                    if sharp_scrubber(
                                        ui,
                                        s.brush_spacing,
                                        &mut spacing,
                                        1.0..=200.0,
                                        "%",
                                        212.0,
                                    ) {
                                        self.dispatch(AppCommand::SetBrushTipOptions {
                                            tip_shape: None,
                                            spacing_pct: Some(spacing.round() as u8),
                                            roundness_pct: None,
                                            angle_deg: None,
                                            smoothing_mode: None,
                                            smoothing_pct: None,
                                        });
                                    }
                                    let mut roundness = state.brush_roundness_pct as f32;
                                    if sharp_scrubber(
                                        ui,
                                        s.brush_roundness,
                                        &mut roundness,
                                        10.0..=100.0,
                                        "%",
                                        212.0,
                                    ) {
                                        self.dispatch(AppCommand::SetBrushTipOptions {
                                            tip_shape: None,
                                            spacing_pct: None,
                                            roundness_pct: Some(roundness.round() as u8),
                                            angle_deg: None,
                                            smoothing_mode: None,
                                            smoothing_pct: None,
                                        });
                                    }
                                    let mut angle = state.brush_angle_deg as f32;
                                    if sharp_scrubber(
                                        ui,
                                        s.brush_angle,
                                        &mut angle,
                                        -180.0..=180.0,
                                        "°",
                                        212.0,
                                    ) {
                                        self.dispatch(AppCommand::SetBrushTipOptions {
                                            tip_shape: None,
                                            spacing_pct: None,
                                            roundness_pct: None,
                                            angle_deg: Some(angle.round() as i16),
                                            smoothing_mode: None,
                                            smoothing_pct: None,
                                        });
                                    }
                                    ui.label(
                                        egui::RichText::new(s.brush_smoothing)
                                            .small()
                                            .color(p.text_secondary),
                                    );
                                    let mut smode = state.brush_smoothing_mode;
                                    if sharp_segmented_control(
                                        ui,
                                        &mut smode,
                                        &[
                                            (BrushSmoothingMode::Off, s.brush_smooth_off),
                                            (BrushSmoothingMode::Basic, s.brush_smooth_basic),
                                            (BrushSmoothingMode::Stabilizer, s.brush_smooth_stab),
                                        ],
                                        22.0,
                                    ) {
                                        self.dispatch(AppCommand::SetBrushTipOptions {
                                            tip_shape: None,
                                            spacing_pct: None,
                                            roundness_pct: None,
                                            angle_deg: None,
                                            smoothing_mode: Some(smode),
                                            smoothing_pct: None,
                                        });
                                    }
                                });
                        });
                }
            }

            toolbar_divider(ui);
            if sharp_icon_button(ui, PainterIcon::Undo, Vec2::splat(24.0), false, s.undo).clicked()
            {
                self.undo_active_doc(state);
            }
            if sharp_icon_button(ui, PainterIcon::Redo, Vec2::splat(24.0), false, s.redo).clicked()
            {
                self.redo_active_doc(state);
            }
            toolbar_divider(ui);
            if sharp_icon_button(
                ui,
                PainterIcon::Ruler,
                Vec2::splat(24.0),
                state.show_rulers,
                s.show_rulers,
            )
            .clicked()
            {
                self.dispatch(AppCommand::ToggleRulers);
            }
            if sharp_icon_button(
                ui,
                PainterIcon::Grid,
                Vec2::splat(24.0),
                state.show_grid,
                s.show_grid,
            )
            .clicked()
            {
                self.dispatch(AppCommand::ToggleGrid);
            }
            if sharp_icon_button(
                ui,
                PainterIcon::Guides,
                Vec2::splat(24.0),
                state.show_guides,
                s.show_guides,
            )
            .clicked()
            {
                self.dispatch(AppCommand::ToggleGuides);
            }
            if sharp_icon_button(
                ui,
                PainterIcon::FitView,
                Vec2::splat(24.0),
                false,
                s.fit_canvas,
            )
            .clicked()
            {
                self.fit_active_doc(&ctx, state);
            }
            if sharp_icon_button(
                ui,
                PainterIcon::ActualSize,
                Vec2::splat(24.0),
                false,
                s.actual_size,
            )
            .clicked()
            {
                self.set_active_zoom_pct(&ctx, state, 100.0);
            }
        });
    }

    fn render_tool_rail(
        &mut self,
        ui: &mut Ui,
        state: &AppState,
        prefs: &PreferencesState,
        s: &Strings,
    ) {
        let ctx = ui.ctx().clone();
        let two_cols = prefs.tool_rail_two_columns;
        let bottom_reserved = if two_cols { 88.0 } else { 78.0 };
        let mut dbl_tool: Option<ToolId> = None;
        let mut open_picker_target: Option<ColorPickTarget> = None;
        let mut selected_tool: Option<ToolId> = None;
        let mut next_marquee_ellipse = self.marquee_ellipse_mode;
        let mut next_lasso_poly = self.lasso_polygonal_mode;
        let mut next_shape_kind = self.shape_tool.kind;

        let toggled_cols = dock_tool_rail_left_with_toggle(
            ui,
            two_cols,
            s.tool_rail_toggle_cols,
            bottom_reserved,
            |ui| {
                ui.spacing_mut().item_spacing = Vec2::new(2.0, 2.0);
                let btn_size = Vec2::splat(30.0);

                let mut render_btn = |ui: &mut Ui, tool: ToolId| {
                    let has_flyout =
                        matches!(tool, ToolId::MarqueeRect | ToolId::Lasso | ToolId::Shape);
                    let tip = tool_display_name(s, tool, next_marquee_ellipse, next_lasso_poly);
                    let r = sharp_tool_button_flyout(
                        ui,
                        map_tool_icon(tool),
                        btn_size,
                        state.active_tool == tool,
                        has_flyout,
                        &tip,
                    );
                    if r.double_clicked() {
                        dbl_tool = Some(tool);
                    } else if r.clicked() {
                        selected_tool = Some(tool);
                    }
                    if tool == ToolId::MarqueeRect {
                        r.context_menu(|ui| {
                            ui.set_width(196.0);
                            ui.spacing_mut().item_spacing = Vec2::ZERO;
                            ui.add_space(4.0);
                            if sharp_menu_selectable_item(
                                ui,
                                s.tool_marquee_rect,
                                !next_marquee_ellipse,
                            ) {
                                next_marquee_ellipse = false;
                                selected_tool = Some(ToolId::MarqueeRect);
                                ui.close();
                            }
                            if sharp_menu_selectable_item(
                                ui,
                                s.tool_marquee_ellipse,
                                next_marquee_ellipse,
                            ) {
                                next_marquee_ellipse = true;
                                selected_tool = Some(ToolId::MarqueeRect);
                                ui.close();
                            }
                            ui.add_space(4.0);
                        });
                    } else if tool == ToolId::Lasso {
                        r.context_menu(|ui| {
                            ui.set_width(196.0);
                            ui.spacing_mut().item_spacing = Vec2::ZERO;
                            ui.add_space(4.0);
                            if sharp_menu_selectable_item(ui, s.tool_lasso, !next_lasso_poly) {
                                next_lasso_poly = false;
                                selected_tool = Some(ToolId::Lasso);
                                ui.close();
                            }
                            if sharp_menu_selectable_item(ui, s.tool_lasso_poly, next_lasso_poly) {
                                next_lasso_poly = true;
                                selected_tool = Some(ToolId::Lasso);
                                ui.close();
                            }
                            ui.add_space(4.0);
                        });
                    } else if tool == ToolId::Shape {
                        r.context_menu(|ui| {
                            ui.set_width(196.0);
                            ui.spacing_mut().item_spacing = Vec2::ZERO;
                            ui.add_space(4.0);
                            for &kind in &ShapeKind::ALL {
                                if sharp_menu_selectable_item(
                                    ui,
                                    shape_kind_label(s, kind),
                                    next_shape_kind == kind,
                                ) {
                                    next_shape_kind = kind;
                                    selected_tool = Some(ToolId::Shape);
                                    ui.close();
                                }
                            }
                            ui.add_space(4.0);
                        });
                    }
                };

                for (g_idx, group) in TOOL_RAIL_GROUPS.iter().enumerate() {
                    if g_idx > 0 {
                        tool_rail_group_divider(ui);
                    }
                    if two_cols {
                        for pair in group.chunks(2) {
                            ui.horizontal(|ui| {
                                for &tool in pair {
                                    render_btn(ui, tool);
                                }
                            });
                        }
                    } else {
                        for &tool in *group {
                            render_btn(ui, tool);
                        }
                    }
                }
            },
            |ui| {
                ui.vertical_centered(|ui| {
                    ui.spacing_mut().item_spacing = Vec2::new(2.0, 4.0);
                    let well = fg_bg_swatch_pair(
                        ui,
                        "tool_rail_well",
                        state.fg_color,
                        state.bg_color,
                        !two_cols,
                        s.fg_swatch_tip,
                        s.bg_swatch_tip,
                        s.fg_bg_swap,
                        s.fg_bg_reset,
                    );
                    if well.clicked_fg {
                        open_picker_target = Some(ColorPickTarget::Foreground);
                    } else if well.clicked_bg {
                        open_picker_target = Some(ColorPickTarget::Background);
                    } else if well.swapped {
                        self.dispatch(AppCommand::SwapColors);
                    } else if well.reset {
                        self.dispatch(AppCommand::ResetColors);
                    }
                    if sharp_icon_button(
                        ui,
                        PainterIcon::QuickMask,
                        Vec2::splat(28.0),
                        state.quick_mask,
                        s.opt_quick_mask,
                    )
                    .clicked()
                    {
                        self.dispatch(AppCommand::ToggleQuickMask);
                    }
                });
            },
        );

        if toggled_cols {
            let mut updated = prefs.clone();
            updated.tool_rail_two_columns = !updated.tool_rail_two_columns;
            self.dispatch(AppCommand::UpdatePreferences {
                preferences: updated,
            });
        }

        if self.lasso_polygonal_mode != next_lasso_poly {
            self.polygonal_lasso_points.clear();
            self.lasso_points.clear();
        }
        self.marquee_ellipse_mode = next_marquee_ellipse;
        self.lasso_polygonal_mode = next_lasso_poly;
        self.shape_tool.kind = next_shape_kind;

        if let Some(tool) = selected_tool {
            if tool != ToolId::Lasso {
                self.polygonal_lasso_points.clear();
            }
            self.dispatch(AppCommand::SelectTool { tool });
        }

        if let Some(target) = open_picker_target {
            self.open_color_picker(target, state);
        }

        match dbl_tool {
            Some(ToolId::Hand) => self.fit_active_doc(&ctx, state),
            Some(ToolId::Zoom) => self.set_active_zoom_pct(&ctx, state, 100.0),
            Some(ToolId::RotateView) => self.set_active_rotation(state, 0.0),
            _ => {}
        }
    }

    fn render_right_sidebar(
        &mut self,
        ui: &mut Ui,
        state: &AppState,
        prefs: &PreferencesState,
        s: &Strings,
    ) {
        if state.fg_color != self.last_fg_for_hex {
            self.hex_input = format!(
                "{:02X}{:02X}{:02X}",
                state.fg_color[0], state.fg_color[1], state.fg_color[2]
            );
            self.last_fg_for_hex = state.fg_color;
        }

        let show_titles = prefs.show_panel_titles;
        let mut color_tab = self.color_panel_tab;
        let mut color_collapsed = self.color_panel_collapsed;
        let mut color_view = self.color_panel_view;
        let mut layers_tab = self.layers_group_tab;
        let mut layers_collapsed = self.layers_panel_collapsed;
        let mut bottom_tab = self.bottom_panel_tab;
        let mut bottom_collapsed = self.bottom_panel_collapsed;
        let mut pending_cmds: Vec<AppCommand> = Vec::new();
        let mut clone_bg_to_layer = false;
        let mut duplicate_layer_id: Option<u64> = None;
        let mut merge_down_layer_id: Option<u64> = None;
        let mut clear_layer_req = false;
        let mut select_layer_alpha_req: Option<(u64, SelectionOp)> = None;
        let mut open_picker_target: Option<ColorPickTarget> = None;
        let cursor_pos = self.cursor_canvas_pos;

        let resized = dock_sidebar_right(
            ui,
            state.right_sidebar_width as f32,
            232.0,
            520.0,
            |ui| {
                // =================================================================
                // Section 1 (Top, Expanded): Color | Swatches  (Patchy clone)
                // =================================================================
                let color_tabs = [
                    PanelTabSpec {
                        id: "color",
                        label: s.panel_color,
                        icon: PainterIcon::Palette,
                    },
                    PanelTabSpec {
                        id: "swatches",
                        label: s.panel_swatches,
                        icon: PainterIcon::Grid,
                    },
                ];
                let cur_color_tab = color_tab;
                let cur_color_view = color_view;
                let mut add_fg_swatch = false;
                dock_panel_with_header_action(
                    ui,
                    "panel_color_group",
                    &color_tabs,
                    &mut color_tab,
                    &mut color_collapsed,
                    show_titles,
                    |ui| {
                        if cur_color_tab == 0 {
                            let gear_resp = sharp_icon_button(
                                ui,
                                PainterIcon::Settings,
                                Vec2::splat(22.0),
                                false,
                                s.panel_color,
                            );
                            egui::Popup::menu(&gear_resp).show(|ui| {
                                ui.set_width(164.0);
                                ui.spacing_mut().item_spacing = Vec2::ZERO;
                                for (mode, lbl) in [
                                    (ColorPanelView::HueCube, s.color_view_cube),
                                    (ColorPanelView::RgbSliders, s.color_view_rgb),
                                    (ColorPanelView::HsbSliders, s.color_view_hsb),
                                    (ColorPanelView::CmykSliders, s.color_view_cmyk),
                                ] {
                                    if sharp_menu_selectable_item(ui, lbl, color_view == mode) {
                                        color_view = mode;
                                        ui.close();
                                    }
                                }
                            });
                        } else if sharp_icon_button(
                            ui,
                            PainterIcon::Plus,
                            Vec2::splat(22.0),
                            false,
                            s.swatch_add_fg,
                        )
                        .clicked()
                        {
                            add_fg_swatch = true;
                        }
                    },
                    |ui, tab_idx| match tab_idx {
                        0 => {
                            // Patchy ColorDockPanel: Left 42×44 Color Well + Right compact picker/sliders
                            ui.horizontal_top(|ui| {
                                ui.spacing_mut().item_spacing.x = 6.0;
                                ui.push_id("color_panel_well", |ui| {
                                    let well = fg_bg_swatch_pair(
                                        ui,
                                        "color_panel_well",
                                        state.fg_color,
                                        state.bg_color,
                                        false,
                                        s.fg_swatch_tip,
                                        s.bg_swatch_tip,
                                        s.fg_bg_swap,
                                        s.fg_bg_reset,
                                    );
                                    if well.clicked_fg {
                                        open_picker_target = Some(ColorPickTarget::Foreground);
                                    } else if well.clicked_bg {
                                        open_picker_target = Some(ColorPickTarget::Background);
                                    } else if well.swapped {
                                        pending_cmds.push(AppCommand::SwapColors);
                                    } else if well.reset {
                                        pending_cmds.push(AppCommand::ResetColors);
                                    }
                                });

                                ui.vertical(|ui| {
                                    ui.spacing_mut().item_spacing.y = 3.0;
                                    match cur_color_view {
                                        ColorPanelView::HueCube => {
                                            if let Some(pick) =
                                                color_cube_picker(ui, state.fg_color, 86.0)
                                            {
                                                match pick.target {
                                                    ColorPickTarget::Foreground => pending_cmds
                                                        .push(AppCommand::SetForegroundColor {
                                                            rgb: pick.rgb,
                                                        }),
                                                    ColorPickTarget::Background => pending_cmds
                                                        .push(AppCommand::SetBackgroundColor {
                                                            rgb: pick.rgb,
                                                        }),
                                                }
                                            }
                                        }
                                        ColorPanelView::RgbSliders => {
                                            let mut r = state.fg_color[0] as f32;
                                            let mut g = state.fg_color[1] as f32;
                                            let mut b = state.fg_color[2] as f32;
                                            let mut ch = false;
                                            ch |= color_channel_slider(
                                                ui,
                                                "R",
                                                &mut r,
                                                255.0,
                                                "",
                                                Color32::from_rgb(0, g as u8, b as u8),
                                                Color32::from_rgb(255, g as u8, b as u8),
                                            );
                                            ch |= color_channel_slider(
                                                ui,
                                                "G",
                                                &mut g,
                                                255.0,
                                                "",
                                                Color32::from_rgb(r as u8, 0, b as u8),
                                                Color32::from_rgb(r as u8, 255, b as u8),
                                            );
                                            ch |= color_channel_slider(
                                                ui,
                                                "B",
                                                &mut b,
                                                255.0,
                                                "",
                                                Color32::from_rgb(r as u8, g as u8, 0),
                                                Color32::from_rgb(r as u8, g as u8, 255),
                                            );
                                            if ch {
                                                pending_cmds.push(AppCommand::SetForegroundColor {
                                                    rgb: [r as u8, g as u8, b as u8],
                                                });
                                            }
                                        }
                                        ColorPanelView::HsbSliders => {
                                            let (h, sat, val) = rgb_to_hsv(state.fg_color);
                                            let mut h_deg = (h * 360.0).round();
                                            let mut s_pct = (sat * 100.0).round();
                                            let mut b_pct = (val * 100.0).round();
                                            let pure = hsv_to_rgb(h, 1.0, 1.0);
                                            let gray = hsv_to_rgb(h, 0.0, val);
                                            let full_s = hsv_to_rgb(h, 1.0, val);
                                            let full_v = hsv_to_rgb(h, sat, 1.0);
                                            let mut ch = false;
                                            ch |= color_channel_slider(
                                                ui,
                                                "H",
                                                &mut h_deg,
                                                359.0,
                                                "°",
                                                Color32::from_rgb(255, 48, 48),
                                                Color32::from_rgb(pure[0], pure[1], pure[2]),
                                            );
                                            ch |= color_channel_slider(
                                                ui,
                                                "S",
                                                &mut s_pct,
                                                100.0,
                                                "%",
                                                Color32::from_rgb(gray[0], gray[1], gray[2]),
                                                Color32::from_rgb(full_s[0], full_s[1], full_s[2]),
                                            );
                                            ch |= color_channel_slider(
                                                ui,
                                                "B",
                                                &mut b_pct,
                                                100.0,
                                                "%",
                                                Color32::BLACK,
                                                Color32::from_rgb(full_v[0], full_v[1], full_v[2]),
                                            );
                                            if ch {
                                                let rgb = hsv_to_rgb(
                                                    (h_deg / 360.0).clamp(0.0, 1.0),
                                                    (s_pct / 100.0).clamp(0.0, 1.0),
                                                    (b_pct / 100.0).clamp(0.0, 1.0),
                                                );
                                                pending_cmds
                                                    .push(AppCommand::SetForegroundColor { rgb });
                                            }
                                        }
                                        ColorPanelView::CmykSliders => {
                                            let [mut c, mut m, mut y, mut k] =
                                                rgb_to_cmyk(state.fg_color);
                                            let mut ch = false;
                                            ch |= color_channel_slider(
                                                ui,
                                                "C",
                                                &mut c,
                                                100.0,
                                                "%",
                                                Color32::WHITE,
                                                Color32::from_rgb(0, 180, 230),
                                            );
                                            ch |= color_channel_slider(
                                                ui,
                                                "M",
                                                &mut m,
                                                100.0,
                                                "%",
                                                Color32::WHITE,
                                                Color32::from_rgb(230, 0, 140),
                                            );
                                            ch |= color_channel_slider(
                                                ui,
                                                "Y",
                                                &mut y,
                                                100.0,
                                                "%",
                                                Color32::WHITE,
                                                Color32::from_rgb(245, 220, 0),
                                            );
                                            ch |= color_channel_slider(
                                                ui,
                                                "K",
                                                &mut k,
                                                100.0,
                                                "%",
                                                Color32::WHITE,
                                                Color32::BLACK,
                                            );
                                            if ch {
                                                let rgb = cmyk_to_rgb(c, m, y, k);
                                                pending_cmds
                                                    .push(AppCommand::SetForegroundColor { rgb });
                                            }
                                        }
                                    }
                                });
                            });

                            // Compact Hex + RGB readout bar
                            ui.add_space(4.0);
                            let row_w = ui.available_width();
                            let hex_w = 62.0;
                            let rgb_w = ((row_w - 14.0 - hex_w - 16.0) / 3.0).clamp(36.0, 58.0);
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 4.0;
                                ui.label("#");
                                let resp = ui.add_sized(
                                    Vec2::new(hex_w, 20.0),
                                    egui::TextEdit::singleline(&mut self.hex_input),
                                );
                                if resp.changed()
                                    && let Some(parsed) = parse_hex_rgb(&self.hex_input)
                                {
                                    pending_cmds
                                        .push(AppCommand::SetForegroundColor { rgb: parsed });
                                }
                                let mut r = state.fg_color[0] as f32;
                                let mut g = state.fg_color[1] as f32;
                                let mut b = state.fg_color[2] as f32;
                                let mut ch = false;
                                ch |= sharp_scrubber(ui, "R", &mut r, 0.0..=255.0, "", rgb_w);
                                ch |= sharp_scrubber(ui, "G", &mut g, 0.0..=255.0, "", rgb_w);
                                ch |= sharp_scrubber(ui, "B", &mut b, 0.0..=255.0, "", rgb_w);
                                if ch {
                                    pending_cmds.push(AppCommand::SetForegroundColor {
                                        rgb: [r as u8, g as u8, b as u8],
                                    });
                                }
                            });
                        }
                        _ => {
                            // Swatches: LMB sets FG, RMB or Alt+LMB sets BG
                            let p = sharp_palette(ui.ctx());
                            let cell = 20.0;
                            let gap = 2.0;
                            let cols = ((ui.available_width() + gap) / (cell + gap))
                                .floor()
                                .max(6.0) as usize;
                            let alt_down = ui.ctx().input(|i| i.modifiers.alt);
                            egui::Grid::new("swatch_grid")
                                .spacing(Vec2::splat(gap))
                                .show(ui, |ui| {
                                    for (i, &rgb) in self.custom_swatches.iter().enumerate() {
                                        let (rect, resp) = ui
                                            .allocate_exact_size(Vec2::splat(cell), Sense::click());
                                        ui.painter().rect_filled(
                                            rect,
                                            CornerRadius::ZERO,
                                            Color32::from_rgb(rgb[0], rgb[1], rgb[2]),
                                        );
                                        let is_fg = rgb == state.fg_color;
                                        let is_bg = rgb == state.bg_color;
                                        let stroke_col = if is_fg || resp.hovered() {
                                            p.accent
                                        } else if is_bg {
                                            p.text_primary
                                        } else {
                                            p.border_strong
                                        };
                                        ui.painter().rect_stroke(
                                            rect,
                                            CornerRadius::ZERO,
                                            Stroke::new(if is_fg { 1.5 } else { 1.0 }, stroke_col),
                                            StrokeKind::Inside,
                                        );
                                        if resp.secondary_clicked() || (resp.clicked() && alt_down)
                                        {
                                            pending_cmds
                                                .push(AppCommand::SetBackgroundColor { rgb });
                                        } else if resp.clicked() {
                                            pending_cmds
                                                .push(AppCommand::SetForegroundColor { rgb });
                                        }
                                        if (i + 1) % cols == 0 {
                                            ui.end_row();
                                        }
                                    }
                                });
                        }
                    },
                );
                if add_fg_swatch && !self.custom_swatches.contains(&state.fg_color) {
                    self.custom_swatches.push(state.fg_color);
                }

                // =================================================================
                // Section 2 (Middle, Flex-Fill): Layers | Channels | Paths
                // =================================================================
                let bottom_h_id = egui::Id::unique("painter_sidebar_bottom_h");
                let prev_bottom_h = ui.ctx().data(|d| d.get_temp::<f32>(bottom_h_id));
                let reserve_below = if bottom_collapsed {
                    25.0
                } else {
                    prev_bottom_h.unwrap_or(116.0).max(25.0)
                };

                let layer_tabs = [
                    PanelTabSpec {
                        id: "layers",
                        label: s.panel_layers,
                        icon: PainterIcon::Layers,
                    },
                    PanelTabSpec {
                        id: "channels",
                        label: s.panel_channels,
                        icon: PainterIcon::Sliders,
                    },
                    PanelTabSpec {
                        id: "paths",
                        label: s.panel_paths,
                        icon: PainterIcon::PenTool,
                    },
                ];
                dock_panel_flex(
                    ui,
                    "panel_layers_group",
                    &layer_tabs,
                    &mut layers_tab,
                    &mut layers_collapsed,
                    show_titles,
                    reserve_below,
                    120.0,
                    |ui, tab_idx| match tab_idx {
                        0 => {
                            let p = sharp_palette(ui.ctx());
                            let toolbar_h = 30.0;
                            ui.add_sized(
                                Vec2::new(ui.available_width(), 22.0),
                                egui::TextEdit::singleline(&mut self.layer_filter)
                                    .hint_text(s.layer_filter_hint),
                            );
                            ui.add_space(4.0);

                            if let Some(doc) = state.active_document() {
                                if let Some(active_layer) =
                                    doc.layers.iter().find(|l| l.id == doc.active_layer_id)
                                {
                                    let mut blend = active_layer.blend_mode;
                                    let mut opacity = active_layer.opacity_pct as f32;
                                    let mut fill = active_layer.fill_pct as f32;
                                    let lid = active_layer.id;
                                    let row_w = ui.available_width();
                                    let blend_w = (row_w * 0.36).clamp(72.0, 108.0);
                                    let rem_w = (row_w - blend_w - 8.0).max(80.0);
                                    let op_w = (rem_w * 0.54).floor();
                                    let fill_w = (rem_w - op_w - 4.0).floor().max(36.0);
                                    ui.horizontal(|ui| {
                                        ui.spacing_mut().item_spacing.x = 4.0;
                                        egui::ComboBox::from_id_salt("layer_blend_mode")
                                            .width(blend_w)
                                            .selected_text(blend.label())
                                            .show_ui(ui, |ui| {
                                                for &m in &BlendMode::ALL {
                                                    if ui
                                                        .selectable_value(&mut blend, m, m.label())
                                                        .changed()
                                                    {
                                                        pending_cmds.push(
                                                            AppCommand::SetLayerBlendMode {
                                                                id: lid,
                                                                blend_mode: blend,
                                                            },
                                                        );
                                                    }
                                                }
                                            });
                                        if sharp_value_toggle_button(
                                            ui,
                                            if op_w >= 82.0 { s.layer_opacity } else { "Op" },
                                            opacity,
                                            0.0..=100.0,
                                            "%",
                                            self.layer_slider_drawer == LayerSliderDrawer::Opacity,
                                            op_w,
                                        ) {
                                            self.layer_slider_drawer = if self.layer_slider_drawer
                                                == LayerSliderDrawer::Opacity
                                            {
                                                LayerSliderDrawer::None
                                            } else {
                                                LayerSliderDrawer::Opacity
                                            };
                                        }
                                        if sharp_value_toggle_button(
                                            ui,
                                            if fill_w >= 68.0 { s.layer_fill } else { "Fl" },
                                            fill,
                                            0.0..=100.0,
                                            "%",
                                            self.layer_slider_drawer == LayerSliderDrawer::Fill,
                                            fill_w,
                                        ) {
                                            self.layer_slider_drawer = if self.layer_slider_drawer
                                                == LayerSliderDrawer::Fill
                                            {
                                                LayerSliderDrawer::None
                                            } else {
                                                LayerSliderDrawer::Fill
                                            };
                                        }
                                    });
                                    ui.add_space(4.0);

                                    // Inline slider + numeric input row (no floating popover)
                                    match self.layer_slider_drawer {
                                        LayerSliderDrawer::Opacity => {
                                            let (ch, close) = sharp_inline_slider_row(
                                                ui,
                                                "layer_opacity_inline",
                                                &mut opacity,
                                                0.0..=100.0,
                                                "%",
                                            );
                                            if ch {
                                                pending_cmds.push(AppCommand::SetLayerOpacity {
                                                    id: lid,
                                                    opacity_pct: opacity.round() as u8,
                                                });
                                            }
                                            if close {
                                                self.layer_slider_drawer = LayerSliderDrawer::None;
                                            }
                                            ui.add_space(4.0);
                                        }
                                        LayerSliderDrawer::Fill => {
                                            let (ch, close) = sharp_inline_slider_row(
                                                ui,
                                                "layer_fill_inline",
                                                &mut fill,
                                                0.0..=100.0,
                                                "%",
                                            );
                                            if ch {
                                                pending_cmds.push(AppCommand::SetLayerFill {
                                                    id: lid,
                                                    fill_pct: fill.round() as u8,
                                                });
                                            }
                                            if close {
                                                self.layer_slider_drawer = LayerSliderDrawer::None;
                                            }
                                            ui.add_space(4.0);
                                        }
                                        LayerSliderDrawer::None => {}
                                    }
                                }

                                let bg_row_h = 30.0;
                                let bottom_fixed_h = bg_row_h + toolbar_h;
                                let list_max_h = (ui.available_height() - bottom_fixed_h).max(36.0);
                                let q = self.layer_filter.trim().to_ascii_lowercase();
                                let visible_tree = compute_visible_layer_tree(&doc.layers);
                                egui::ScrollArea::vertical()
                                    .id_salt("layers_list_scroll")
                                    .max_height(list_max_h)
                                    .auto_shrink([false, true])
                                    .show(ui, |ui| {
                                        for (idx, depth) in visible_tree {
                                            let layer = &doc.layers[idx];
                                            if !q.is_empty()
                                                && !layer.name.to_ascii_lowercase().contains(&q)
                                            {
                                                continue;
                                            }
                                            let is_renaming =
                                                self.renaming_layer_id == Some(layer.id);
                                            let thumb_fill = layer.fill_rgba.map(|[r, g, b, a]| {
                                                Color32::from_rgba_unmultiplied(r, g, b, a)
                                            });
                                            let spec = KritaLayerRowSpec {
                                                id: layer.id,
                                                name: &layer.name,
                                                kind_icon: map_layer_kind_icon(layer.kind),
                                                depth,
                                                is_group: layer.kind.is_group(),
                                                expanded: layer.expanded,
                                                visible: layer.visible,
                                                locked: layer.locked,
                                                alpha_locked: layer.alpha_locked,
                                                inherit_alpha: layer.inherit_alpha,
                                                selected: layer.id == doc.active_layer_id,
                                                color_label: layer.color_label.rgb(),
                                                thumb_fill,
                                                alpha_lock_tip: s.layer_alpha_lock_tip,
                                                inherit_alpha_tip: s.layer_inherit_alpha_tip,
                                            };
                                            let (out, row_resp, commit_rename) = krita_layer_row(
                                                ui,
                                                &spec,
                                                if is_renaming {
                                                    Some(&mut self.renaming_layer_buf)
                                                } else {
                                                    None
                                                },
                                            );
                                            if commit_rename {
                                                let new_name = self.renaming_layer_buf.clone();
                                                self.renaming_layer_id = None;
                                                pending_cmds.push(AppCommand::RenameLayer {
                                                    id: layer.id,
                                                    name: new_name,
                                                });
                                            }
                                            if out.double_clicked {
                                                self.renaming_layer_id = Some(layer.id);
                                                self.renaming_layer_buf = layer.name.clone();
                                            }
                                            if out.selected {
                                                let (cmd_down, shift_down, alt_down) =
                                                    ui.input(|i| {
                                                        (
                                                            i.modifiers.command || i.modifiers.ctrl,
                                                            i.modifiers.shift,
                                                            i.modifiers.alt,
                                                        )
                                                    });
                                                if cmd_down {
                                                    let op = if shift_down && alt_down {
                                                        SelectionOp::Intersect
                                                    } else if shift_down {
                                                        SelectionOp::Add
                                                    } else if alt_down {
                                                        SelectionOp::Subtract
                                                    } else {
                                                        SelectionOp::Replace
                                                    };
                                                    select_layer_alpha_req = Some((layer.id, op));
                                                } else {
                                                    pending_cmds.push(AppCommand::SelectLayer {
                                                        id: layer.id,
                                                    });
                                                }
                                            }
                                            if out.toggle_expand {
                                                pending_cmds.push(AppCommand::ToggleGroupExpanded {
                                                    id: layer.id,
                                                });
                                            }
                                            if out.toggle_visible {
                                                pending_cmds.push(
                                                    AppCommand::ToggleLayerVisibility {
                                                        id: layer.id,
                                                    },
                                                );
                                            }
                                            if out.toggle_alpha_lock {
                                                pending_cmds.push(
                                                    AppCommand::ToggleLayerAlphaLock {
                                                        id: layer.id,
                                                    },
                                                );
                                            }
                                            if out.toggle_inherit_alpha {
                                                pending_cmds.push(
                                                    AppCommand::ToggleLayerInheritAlpha {
                                                        id: layer.id,
                                                    },
                                                );
                                            }
                                            if out.toggle_lock {
                                                pending_cmds.push(AppCommand::ToggleLayerLock {
                                                    id: layer.id,
                                                });
                                            }

                                            // Krita Right-Click Context Menu on Layer Row
                                            row_resp.context_menu(|ui| {
                                                ui.set_width(224.0);
                                                ui.set_max_width(224.0);
                                                ui.spacing_mut().item_spacing = Vec2::ZERO;
                                                ui.add_space(4.0);
                                                if sharp_menu_item(
                                                    ui,
                                                    s.layer_ctx_duplicate,
                                                    Some("Ctrl+J"),
                                                ) {
                                                    duplicate_layer_id = Some(layer.id);
                                                    ui.close();
                                                }
                                                if sharp_menu_item(
                                                    ui,
                                                    s.layer_ctx_merge_down,
                                                    Some("Ctrl+E"),
                                                ) {
                                                    merge_down_layer_id = Some(layer.id);
                                                    ui.close();
                                                }
                                                if sharp_menu_item(
                                                    ui,
                                                    s.layer_ctx_group,
                                                    Some("Ctrl+G"),
                                                ) {
                                                    pending_cmds.push(
                                                        AppCommand::GroupSelectedLayer {
                                                            id: layer.id,
                                                            clipping: false,
                                                        },
                                                    );
                                                    ui.close();
                                                }
                                                if sharp_menu_item(
                                                    ui,
                                                    s.layer_ctx_clipping_group,
                                                    Some("Ctrl+Shift+G"),
                                                ) {
                                                    pending_cmds.push(
                                                        AppCommand::GroupSelectedLayer {
                                                            id: layer.id,
                                                            clipping: true,
                                                        },
                                                    );
                                                    ui.close();
                                                }
                                                sharp_menu_separator(ui);
                                                if sharp_menu_item(
                                                    ui,
                                                    s.layer_ctx_rename,
                                                    Some("F2"),
                                                ) {
                                                    self.renaming_layer_id = Some(layer.id);
                                                    self.renaming_layer_buf = layer.name.clone();
                                                    ui.close();
                                                }
                                                if sharp_menu_item(ui, s.layer_ctx_move_up, None) {
                                                    pending_cmds.push(AppCommand::MoveLayerOrder {
                                                        id: layer.id,
                                                        up: true,
                                                    });
                                                    ui.close();
                                                }
                                                if sharp_menu_item(ui, s.layer_ctx_move_down, None)
                                                {
                                                    pending_cmds.push(AppCommand::MoveLayerOrder {
                                                        id: layer.id,
                                                        up: false,
                                                    });
                                                    ui.close();
                                                }
                                                if layer.kind.is_raster_paintable()
                                                    && sharp_menu_item(
                                                        ui,
                                                        s.layer_ctx_clear,
                                                        Some("Del"),
                                                    )
                                                {
                                                    pending_cmds.push(AppCommand::SelectLayer {
                                                        id: layer.id,
                                                    });
                                                    clear_layer_req = true;
                                                    ui.close();
                                                }
                                                sharp_menu_separator(ui);
                                                // Krita 8-Color Label Palette Strip
                                                egui::Frame::NONE
                                                    .inner_margin(Margin::symmetric(10, 6))
                                                    .show(ui, |ui| {
                                                        ui.label(
                                                            egui::RichText::new(
                                                                s.layer_ctx_color_label,
                                                            )
                                                            .small()
                                                            .color(p.text_muted),
                                                        );
                                                        ui.add_space(4.0);
                                                        ui.horizontal(|ui| {
                                                            ui.spacing_mut().item_spacing.x = 4.0;
                                                            for lbl in LayerColorLabel::ALL {
                                                                let (r, lr) = ui
                                                                    .allocate_exact_size(
                                                                        Vec2::splat(16.0),
                                                                        Sense::click(),
                                                                    );
                                                                let fill = match lbl.rgb() {
                                                                    Some([cr, cg, cb]) => {
                                                                        Color32::from_rgb(
                                                                            cr, cg, cb,
                                                                        )
                                                                    }
                                                                    None => p.bg_app,
                                                                };
                                                                ui.painter().rect_filled(
                                                                    r,
                                                                    CornerRadius::ZERO,
                                                                    fill,
                                                                );
                                                                ui.painter().rect_stroke(
                                                                    r,
                                                                    CornerRadius::ZERO,
                                                                    Stroke::new(
                                                                        if layer.color_label == lbl
                                                                        {
                                                                            1.5
                                                                        } else {
                                                                            1.0
                                                                        },
                                                                        if layer.color_label == lbl
                                                                            || lr.hovered()
                                                                        {
                                                                            p.accent
                                                                        } else {
                                                                            p.border_strong
                                                                        },
                                                                    ),
                                                                    StrokeKind::Inside,
                                                                );
                                                                if lr.clicked() {
                                                                    pending_cmds.push(
                                                                        AppCommand::SetLayerColorLabel {
                                                                            id: layer.id,
                                                                            label: lbl,
                                                                        },
                                                                    );
                                                                    ui.close();
                                                                }
                                                            }
                                                        });
                                                    });
                                                sharp_menu_separator(ui);
                                                if sharp_menu_item(ui, s.delete_layer, None) {
                                                    pending_cmds.push(AppCommand::RemoveLayer {
                                                        id: layer.id,
                                                    });
                                                    ui.close();
                                                }
                                                ui.add_space(4.0);
                                            });
                                        }
                                    });

                                // Spring spacer: pins locked Background row + tool footer cleanly at bottom
                                vertical_spring_reserved(ui, bottom_fixed_h, 0.0);

                                // Locked bottom Background row (click to pick Transparent / White / Black / Custom / Convert)
                                let bg_rgba = doc.background_rgba;
                                let bg_tag = if bg_rgba[3] == 0 {
                                    s.new_doc_bg_transparent.to_owned()
                                } else if bg_rgba == [255, 255, 255, 255] {
                                    s.new_doc_bg_white.to_owned()
                                } else if bg_rgba == [0, 0, 0, 255] {
                                    s.new_doc_bg_black.to_owned()
                                } else {
                                    format!(
                                        "#{:02X}{:02X}{:02X}",
                                        bg_rgba[0], bg_rgba[1], bg_rgba[2]
                                    )
                                };
                                let bg_resp =
                                    background_layer_row(ui, s.bg_layer_label, &bg_tag, bg_rgba);
                                if bg_resp.clicked() && bg_rgba[3] > 0 {
                                    self.bg_hex_input = format!(
                                        "{:02X}{:02X}{:02X}",
                                        bg_rgba[0], bg_rgba[1], bg_rgba[2]
                                    );
                                }
                                egui::Popup::menu(&bg_resp)
                                    .id(ui.scope_id().with("bg_layer_popup"))
                                    .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
                                    .show(|ui| {
                                        ui.set_width(224.0);
                                        ui.set_max_width(224.0);
                                        ui.spacing_mut().item_spacing = Vec2::ZERO;
                                        ui.add_space(4.0);
                                        if sharp_menu_selectable_item(
                                            ui,
                                            s.new_doc_bg_transparent,
                                            bg_rgba[3] == 0,
                                        ) {
                                            pending_cmds.push(AppCommand::SetDocumentBackground {
                                                rgba: [0, 0, 0, 0],
                                            });
                                            ui.close();
                                        }
                                        if sharp_menu_selectable_item(
                                            ui,
                                            s.new_doc_bg_white,
                                            bg_rgba == [255, 255, 255, 255],
                                        ) {
                                            pending_cmds.push(AppCommand::SetDocumentBackground {
                                                rgba: [255, 255, 255, 255],
                                            });
                                            ui.close();
                                        }
                                        if sharp_menu_selectable_item(
                                            ui,
                                            s.new_doc_bg_black,
                                            bg_rgba == [0, 0, 0, 255],
                                        ) {
                                            pending_cmds.push(AppCommand::SetDocumentBackground {
                                                rgba: [0, 0, 0, 255],
                                            });
                                            ui.close();
                                        }
                                        let fg_rgba = [
                                            state.fg_color[0],
                                            state.fg_color[1],
                                            state.fg_color[2],
                                            255,
                                        ];
                                        if sharp_menu_item(ui, s.bg_use_fg, None) {
                                            pending_cmds.push(AppCommand::SetDocumentBackground {
                                                rgba: fg_rgba,
                                            });
                                            ui.close();
                                        }
                                        sharp_menu_separator(ui);
                                        egui::Frame::NONE
                                            .inner_margin(Margin::symmetric(10, 6))
                                            .show(ui, |ui| {
                                                ui.spacing_mut().item_spacing = Vec2::new(4.0, 5.0);
                                                ui.label(
                                                    egui::RichText::new(s.bg_custom_color)
                                                        .small()
                                                        .color(p.text_secondary),
                                                );
                                                let cur_rgb = if bg_rgba[3] == 0 {
                                                    [255, 255, 255]
                                                } else {
                                                    [bg_rgba[0], bg_rgba[1], bg_rgba[2]]
                                                };
                                                if let Some(pick) =
                                                    color_cube_picker(ui, cur_rgb, 76.0)
                                                {
                                                    self.bg_hex_input = format!(
                                                        "{:02X}{:02X}{:02X}",
                                                        pick.rgb[0], pick.rgb[1], pick.rgb[2]
                                                    );
                                                    pending_cmds.push(
                                                        AppCommand::SetDocumentBackground {
                                                            rgba: [
                                                                pick.rgb[0],
                                                                pick.rgb[1],
                                                                pick.rgb[2],
                                                                255,
                                                            ],
                                                        },
                                                    );
                                                }
                                                ui.horizontal(|ui| {
                                                    ui.label("#");
                                                    let resp = ui.add_sized(
                                                        Vec2::new(72.0, 20.0),
                                                        egui::TextEdit::singleline(
                                                            &mut self.bg_hex_input,
                                                        ),
                                                    );
                                                    if resp.changed()
                                                        && let Some(rgb) =
                                                            parse_hex_rgb(&self.bg_hex_input)
                                                    {
                                                        pending_cmds.push(
                                                            AppCommand::SetDocumentBackground {
                                                                rgba: [rgb[0], rgb[1], rgb[2], 255],
                                                            },
                                                        );
                                                    }
                                                });
                                            });
                                        sharp_menu_separator(ui);
                                        if sharp_menu_item(ui, s.bg_clone_to_layer, None) {
                                            clone_bg_to_layer = true;
                                            ui.close();
                                        }
                                        ui.add_space(4.0);
                                    });

                                let div_y = ui.cursor().top();
                                ui.painter().line_segment(
                                    [
                                        Pos2::new(ui.max_rect().left(), div_y),
                                        Pos2::new(ui.max_rect().right(), div_y),
                                    ],
                                    Stroke::new(1.0, p.border),
                                );
                                ui.add_space(4.0);
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing.x = 2.0;
                                    if sharp_icon_button(
                                        ui,
                                        PainterIcon::Plus,
                                        Vec2::splat(24.0),
                                        false,
                                        s.new_layer,
                                    )
                                    .clicked()
                                    {
                                        pending_cmds.push(AppCommand::AddLayer { name: None });
                                    }
                                    // Krita "+" kind picker dropdown (Paint / Vector / Group / Fill / Clone / Filter / File / Mask)
                                    let kind_btn = sharp_icon_button(
                                        ui,
                                        PainterIcon::ChevronDown,
                                        Vec2::new(16.0, 24.0),
                                        false,
                                        s.new_layer,
                                    );
                                    egui::Popup::menu(&kind_btn).show(|ui| {
                                        ui.set_width(224.0);
                                        ui.set_max_width(224.0);
                                        ui.spacing_mut().item_spacing = Vec2::ZERO;
                                        ui.add_space(4.0);
                                        for (kind, lbl) in [
                                            (LayerNodeKind::Paint, s.layer_kind_paint),
                                            (LayerNodeKind::Vector, s.layer_kind_vector),
                                            (LayerNodeKind::Group, s.layer_kind_group),
                                            (LayerNodeKind::Fill, s.layer_kind_fill),
                                            (LayerNodeKind::Clone, s.layer_kind_clone),
                                            (LayerNodeKind::Filter, s.layer_kind_filter),
                                            (LayerNodeKind::File, s.layer_kind_file),
                                            (
                                                LayerNodeKind::TransparencyMask,
                                                s.layer_kind_trans_mask,
                                            ),
                                        ] {
                                            if sharp_menu_item(ui, lbl, None) {
                                                pending_cmds.push(AppCommand::AddLayerOfKind {
                                                    kind,
                                                    name: None,
                                                    parent_id: None,
                                                });
                                                ui.close();
                                            }
                                        }
                                        ui.add_space(4.0);
                                    });
                                    if sharp_icon_button(
                                        ui,
                                        PainterIcon::Folder,
                                        Vec2::splat(24.0),
                                        false,
                                        s.layer_kind_group,
                                    )
                                    .clicked()
                                    {
                                        pending_cmds.push(AppCommand::AddLayerOfKind {
                                            kind: LayerNodeKind::Group,
                                            name: None,
                                            parent_id: None,
                                        });
                                    }
                                    if sharp_icon_button(
                                        ui,
                                        PainterIcon::Mask,
                                        Vec2::splat(24.0),
                                        false,
                                        s.layer_kind_trans_mask,
                                    )
                                    .clicked()
                                    {
                                        pending_cmds.push(AppCommand::AddLayerOfKind {
                                            kind: LayerNodeKind::TransparencyMask,
                                            name: None,
                                            parent_id: Some(doc.active_layer_id),
                                        });
                                    }
                                    if sharp_icon_button(
                                        ui,
                                        PainterIcon::Trash,
                                        Vec2::splat(24.0),
                                        false,
                                        s.delete_layer,
                                    )
                                    .clicked()
                                    {
                                        pending_cmds.push(AppCommand::RemoveLayer {
                                            id: doc.active_layer_id,
                                        });
                                    }
                                });
                            }
                        }
                        1 => {
                            let p = sharp_palette(ui.ctx());
                            let toolbar_h = 30.0;
                            let channels: [(&str, Color32, Option<usize>); 5] = [
                                ("RGB", p.text_secondary, None),
                                ("Red", Color32::from_rgb(220, 68, 68), Some(0)),
                                ("Green", Color32::from_rgb(68, 196, 98), Some(1)),
                                ("Blue", Color32::from_rgb(76, 136, 236), Some(2)),
                                ("Alpha", Color32::from_gray(190), Some(3)),
                            ];
                            let list_max_h = (ui.available_height() - toolbar_h).max(36.0);
                            egui::ScrollArea::vertical()
                                .id_salt("channels_list_scroll")
                                .max_height(list_max_h)
                                .auto_shrink([false, true])
                                .show(ui, |ui| {
                                    for (row_idx, (name, tint, idx_opt)) in
                                        channels.iter().enumerate()
                                    {
                                        let visible = match idx_opt {
                                            Some(i) => self.channel_visible[*i],
                                            None => {
                                                self.channel_visible[0]
                                                    && self.channel_visible[1]
                                                    && self.channel_visible[2]
                                            }
                                        };
                                        let locked = match idx_opt {
                                            Some(i) => self.channel_locked[*i],
                                            None => {
                                                self.channel_locked[0]
                                                    && self.channel_locked[1]
                                                    && self.channel_locked[2]
                                            }
                                        };
                                        let out = layer_row_tinted(
                                            ui,
                                            "channel",
                                            row_idx as u64,
                                            name,
                                            Some(*tint),
                                            visible,
                                            locked,
                                            self.active_channel_idx == row_idx,
                                        );
                                        if out.selected {
                                            self.active_channel_idx = row_idx;
                                        }
                                        if out.toggle_visible {
                                            match idx_opt {
                                                Some(i) => {
                                                    self.channel_visible[*i] =
                                                        !self.channel_visible[*i];
                                                }
                                                None => {
                                                    let next = !visible;
                                                    self.channel_visible[0] = next;
                                                    self.channel_visible[1] = next;
                                                    self.channel_visible[2] = next;
                                                }
                                            }
                                        }
                                        if out.toggle_lock {
                                            match idx_opt {
                                                Some(i) => {
                                                    self.channel_locked[*i] =
                                                        !self.channel_locked[*i];
                                                }
                                                None => {
                                                    let next = !locked;
                                                    self.channel_locked[0] = next;
                                                    self.channel_locked[1] = next;
                                                    self.channel_locked[2] = next;
                                                }
                                            }
                                        }
                                    }
                                });

                            vertical_spring_reserved(ui, toolbar_h, 0.0);
                            let div_y = ui.cursor().top();
                            ui.painter().line_segment(
                                [
                                    Pos2::new(ui.max_rect().left(), div_y),
                                    Pos2::new(ui.max_rect().right(), div_y),
                                ],
                                Stroke::new(1.0, p.border),
                            );
                            ui.add_space(4.0);
                            ui.horizontal(|ui| {
                                let all_vis = self.channel_visible.iter().all(|&v| v);
                                if sharp_icon_button(
                                    ui,
                                    if all_vis {
                                        PainterIcon::Eye
                                    } else {
                                        PainterIcon::EyeOff
                                    },
                                    Vec2::splat(24.0),
                                    false,
                                    s.panel_channels,
                                )
                                .clicked()
                                {
                                    self.channel_visible = [!all_vis; 4];
                                }
                                let any_locked = self.channel_locked.iter().any(|&l| l);
                                if sharp_icon_button(
                                    ui,
                                    if any_locked {
                                        PainterIcon::Unlock
                                    } else {
                                        PainterIcon::Lock
                                    },
                                    Vec2::splat(24.0),
                                    false,
                                    s.panel_channels,
                                )
                                .clicked()
                                {
                                    self.channel_locked = [!any_locked; 4];
                                }
                            });
                        }
                        _ => {
                            let p = sharp_palette(ui.ctx());
                            let toolbar_h = 30.0;
                            let list_max_h = (ui.available_height() - toolbar_h).max(36.0);
                            egui::ScrollArea::vertical()
                                .id_salt("paths_list_scroll")
                                .max_height(list_max_h)
                                .auto_shrink([false, true])
                                .show(ui, |ui| {
                                    for (idx, path) in self.paths_list.iter_mut().enumerate() {
                                        let out = layer_row_tinted(
                                            ui,
                                            "path",
                                            path.id,
                                            &path.name,
                                            None,
                                            path.visible,
                                            path.locked,
                                            idx == self.active_path_idx,
                                        );
                                        if out.selected {
                                            self.active_path_idx = idx;
                                        }
                                        if out.toggle_visible {
                                            path.visible = !path.visible;
                                        }
                                        if out.toggle_lock {
                                            path.locked = !path.locked;
                                        }
                                    }
                                });

                            vertical_spring_reserved(ui, toolbar_h, 0.0);
                            let div_y = ui.cursor().top();
                            ui.painter().line_segment(
                                [
                                    Pos2::new(ui.max_rect().left(), div_y),
                                    Pos2::new(ui.max_rect().right(), div_y),
                                ],
                                Stroke::new(1.0, p.border),
                            );
                            ui.add_space(4.0);
                            ui.horizontal(|ui| {
                                if sharp_icon_button(
                                    ui,
                                    PainterIcon::Plus,
                                    Vec2::splat(24.0),
                                    false,
                                    s.panel_paths,
                                )
                                .clicked()
                                {
                                    let id = self.next_path_id;
                                    self.next_path_id += 1;
                                    let n = self.paths_list.len() + 1;
                                    self.paths_list.push(PathItem {
                                        id,
                                        name: format!("Path {n}"),
                                        visible: true,
                                        locked: false,
                                    });
                                    self.active_path_idx = self.paths_list.len() - 1;
                                }
                                let can_delete = self.paths_list.len() > 1
                                    && self
                                        .paths_list
                                        .get(self.active_path_idx)
                                        .is_some_and(|p| !p.locked);
                                if sharp_icon_button(
                                    ui,
                                    PainterIcon::Trash,
                                    Vec2::splat(24.0),
                                    false,
                                    s.delete_layer,
                                )
                                .clicked()
                                    && can_delete
                                {
                                    self.paths_list.remove(self.active_path_idx);
                                    self.active_path_idx = self
                                        .active_path_idx
                                        .min(self.paths_list.len().saturating_sub(1));
                                }
                            });
                        }
                    },
                );

                // =================================================================
                // Section 3 (Bottom, Collapsed by default): Properties | Info | History
                // =================================================================
                let bottom_tabs = [
                    PanelTabSpec {
                        id: "props",
                        label: s.panel_properties,
                        icon: PainterIcon::Sliders,
                    },
                    PanelTabSpec {
                        id: "info",
                        label: s.panel_info,
                        icon: PainterIcon::Info,
                    },
                    PanelTabSpec {
                        id: "history",
                        label: s.panel_history,
                        icon: PainterIcon::History,
                    },
                ];
                let measured_bottom_h = dock_panel(
                    ui,
                    "panel_bottom_group",
                    &bottom_tabs,
                    &mut bottom_tab,
                    &mut bottom_collapsed,
                    show_titles,
                    |ui, tab_idx| match tab_idx {
                        0 => {
                            if let Some(doc) = state.active_document() {
                                ui.label(format!("Document: {}", doc.title));
                                ui.label(format!("Size: {} × {} px", doc.width, doc.height));
                                ui.label(format!(
                                    "{} DPI · {} · {}",
                                    doc.dpi,
                                    doc.color_space_tag(),
                                    doc.color_profile.label()
                                ));
                                ui.label(format!(
                                    "RAM: {}{}",
                                    format_bytes_human(doc.estimated_layer_bytes()),
                                    s.new_doc_per_layer
                                ));
                            } else {
                                ui.label(s.home_tab);
                            }
                        }
                        1 => {
                            if let Some(doc) = state.active_document() {
                                ui.label(format!(
                                    "{} × {} px ({} DPI)",
                                    doc.width, doc.height, doc.dpi
                                ));
                            }
                            ui.label(format!(
                                "FG: #{:02X}{:02X}{:02X}   BG: #{:02X}{:02X}{:02X}",
                                state.fg_color[0],
                                state.fg_color[1],
                                state.fg_color[2],
                                state.bg_color[0],
                                state.bg_color[1],
                                state.bg_color[2]
                            ));
                            if let Some(pos) = cursor_pos {
                                ui.label(format!(
                                    "{}: {:.0}, {:.0}",
                                    s.status_cursor, pos.x, pos.y
                                ));
                            }
                        }
                        _ => {
                            for entry in state.history_entries.iter().rev().take(10) {
                                ui.label(entry);
                            }
                        }
                    },
                );
                if prev_bottom_h.is_none_or(|prev| (prev - measured_bottom_h).abs() > 1.0) {
                    ui.ctx()
                        .data_mut(|d| d.insert_temp(bottom_h_id, measured_bottom_h));
                    ui.ctx().request_repaint();
                }
            },
        );

        self.color_panel_tab = color_tab;
        self.color_panel_collapsed = color_collapsed;
        self.color_panel_view = color_view;
        self.layers_group_tab = layers_tab;
        self.layers_panel_collapsed = layers_collapsed;
        self.bottom_panel_tab = bottom_tab;
        self.bottom_panel_collapsed = bottom_collapsed;
        for cmd in pending_cmds {
            self.dispatch(cmd);
        }
        if let Some(lid) = duplicate_layer_id {
            self.duplicate_layer_with_pixels(lid);
        }
        if let Some(lid) = merge_down_layer_id {
            self.merge_layer_down_with_pixels(state, lid);
        }
        if clear_layer_req {
            let latest = self.host.core.latest_snapshot();
            self.clear_active_layer_pixels(&latest, s);
        }
        if let Some((lid, op)) = select_layer_alpha_req {
            self.select_from_layer_alpha(state, lid, op);
        }
        if let Some(target) = open_picker_target {
            self.open_color_picker(target, state);
        }
        if clone_bg_to_layer && let Some(doc) = state.active_document() {
            let bg = doc.background_rgba;
            let (w, h) = (doc.width, doc.height);
            self.dispatch(AppCommand::CloneBackgroundToLayer);
            let next_state = self.host.core.latest_snapshot();
            if let Some(updated_doc) = next_state.active_document() {
                let new_lid = updated_doc.active_layer_id;
                let mut buf = vec![0u8; (w as usize) * (h as usize) * 4];
                if bg[3] > 0 {
                    for px in buf.as_chunks_mut::<4>().0 {
                        *px = bg;
                    }
                }
                self.layer_pixels.insert(new_lid, (w, h, buf));
                self.layer_textures.remove(&new_lid);
            }
        }

        if let Some(new_w) = resized {
            self.dispatch(AppCommand::SetRightSidebarWidth {
                width: new_w.round() as u16,
            });
        }
    }

    fn render_status_bar(
        &mut self,
        ui: &mut Ui,
        state: &AppState,
        s: &Strings,
        desktop_label: &str,
        effective_scale: f32,
    ) {
        let ctx = ui.ctx().clone();
        status_bar_strip(ui, |ui| {
            let p = sharp_palette(&ctx);
            if let Some(doc) = state.active_document() {
                let ppp = ctx.pixels_per_point();
                let (view_zoom, view_angle, view_mirrored) = self
                    .views_by_doc
                    .get(&doc.id)
                    .map(|v| (v.view_zoom_pct(ppp), v.angle_deg, v.mirrored_x))
                    .unwrap_or((doc.zoom_pct as f64, 0.0, false));
                let zout = status_zoom_control(ui, view_zoom, s.fit_canvas);
                if let Some(pct) = zout.set_zoom_pct {
                    self.set_active_zoom_pct(&ctx, state, pct);
                }
                if zout.fit_screen {
                    self.fit_active_doc(&ctx, state);
                }
                if view_angle.abs() > 0.05 {
                    toolbar_divider(ui);
                    ui.label(
                        egui::RichText::new(format!("{view_angle:.1}°")).color(p.accent_hover),
                    );
                }
                if view_mirrored {
                    toolbar_divider(ui);
                    ui.label(egui::RichText::new("Mirrored").color(p.accent_hover));
                }
                toolbar_divider(ui);
                ui.label(
                    egui::RichText::new(format!(
                        "{} × {} px · {} DPI · {}",
                        doc.width,
                        doc.height,
                        doc.dpi,
                        doc.color_space_tag()
                    ))
                    .color(p.text_secondary),
                );
                if let Some(pos) = self.cursor_canvas_pos {
                    toolbar_divider(ui);
                    ui.label(
                        egui::RichText::new(format!("X: {:.0}  Y: {:.0}", pos.x, pos.y))
                            .color(p.text_secondary),
                    );
                }
                if state.quick_mask {
                    toolbar_divider(ui);
                    ui.label(egui::RichText::new(s.quick_mask_active).color(p.danger));
                }
                if !self.show_selection_edges && self.has_active_selection(doc.id) {
                    toolbar_divider(ui);
                    ui.label(egui::RichText::new(s.sel_edges_hidden).color(p.accent_hover));
                }
                if let Some(notice) = &self.status_notice {
                    toolbar_divider(ui);
                    ui.label(egui::RichText::new(notice).color(p.accent_hover));
                }
            } else {
                ui.label(
                    egui::RichText::new(self.status_notice.as_deref().unwrap_or(s.status_ready))
                        .color(p.text_secondary),
                );
            }

            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let channel = if self.is_dev { "DEV" } else { "PROD" };
                ui.label(
                    egui::RichText::new(format!(
                        "{desktop_label} · {}: {:.0}% · {channel}",
                        s.status_scale,
                        effective_scale * 100.0
                    ))
                    .color(p.text_muted),
                );
            });
        });
    }

    fn render_central_area(&mut self, ui: &mut Ui, state: &AppState, s: &Strings) {
        let p = sharp_palette(ui.ctx());
        CentralPanel::default()
            .frame(Frame::NONE.fill(p.bg_canvas).inner_margin(Margin::ZERO))
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing = Vec2::ZERO;

                // 1. Document Tab Bar
                let tab_items: Vec<DocTabItem<'_>> = state
                    .documents
                    .iter()
                    .map(|d| DocTabItem {
                        id: d.id,
                        title: &d.title,
                        zoom_pct: d.zoom_pct,
                        dirty: d.dirty,
                    })
                    .collect();
                let tab_out = document_tab_bar(
                    ui,
                    s.home_tab,
                    &tab_items,
                    state.active_doc_id,
                    s.new_document,
                    s.close_tab,
                );
                if tab_out.select_home {
                    self.dispatch(AppCommand::SelectDocument { id: None });
                } else if let Some(id) = tab_out.close_doc {
                    self.dispatch(AppCommand::CloseDocument { id });
                } else if let Some(id) = tab_out.select_doc {
                    self.dispatch(AppCommand::SelectDocument { id: Some(id) });
                } else if tab_out.new_doc {
                    self.open_new_document(state);
                }

                // 2. Canvas or Home Screen
                if let Some(doc) = state.active_document() {
                    self.render_document_canvas(ui, state, doc, s);
                } else {
                    self.render_home_screen(ui, state, s);
                }
            });
    }

    fn render_home_screen(&mut self, ui: &mut Ui, state: &AppState, s: &Strings) {
        let p = sharp_palette(ui.ctx());
        let avail = ui.available_rect_before_wrap();
        ui.allocate_rect(avail, Sense::hover());

        let block_w = (avail.width() - 48.0).clamp(360.0, 620.0);
        let block_h = 300.0;
        let block_rect = Rect::from_center_size(avail.center(), Vec2::new(block_w, block_h));

        ui.scope_builder(egui::UiBuilder::new().max_rect(block_rect), |ui| {
            ui.vertical(|ui| {
                ui.horizontal(|ui| {
                    let (logo_rect, _) = ui.allocate_exact_size(Vec2::splat(48.0), Sense::hover());
                    ui.painter()
                        .rect_filled(logo_rect, CornerRadius::ZERO, p.bg_elevated);
                    ui.painter().rect_stroke(
                        logo_rect,
                        CornerRadius::ZERO,
                        Stroke::new(1.0, p.accent),
                        StrokeKind::Inside,
                    );
                    paint_svg_icon(
                        ui.painter(),
                        logo_rect.shrink(10.0),
                        PainterIcon::Brush,
                        p.accent,
                    );
                    ui.add_space(12.0);
                    ui.vertical(|ui| {
                        ui.label(
                            egui::RichText::new("Photon Painter")
                                .size(22.0)
                                .color(p.text_primary),
                        );
                        ui.label(egui::RichText::new(s.home_tagline).color(p.text_secondary));
                    });
                });

                ui.add_space(16.0);
                ui.horizontal(|ui| {
                    if sharp_button(
                        ui,
                        s.home_new_doc,
                        Some(PainterIcon::NewFile),
                        ButtonVariant::Primary,
                        Vec2::new(132.0, 32.0),
                    )
                    .clicked()
                    {
                        self.open_new_document(state);
                    }
                    ui.add_space(8.0);
                    let _ = sharp_button(
                        ui,
                        s.home_from_clipboard,
                        Some(PainterIcon::Layers),
                        ButtonVariant::Secondary,
                        Vec2::new(132.0, 32.0),
                    );
                    ui.add_space(8.0);
                    if sharp_button(
                        ui,
                        s.home_open,
                        Some(PainterIcon::OpenFile),
                        ButtonVariant::Secondary,
                        Vec2::new(120.0, 32.0),
                    )
                    .clicked()
                    {
                        self.trigger_open_dialog(ui.ctx());
                    }
                });

                ui.add_space(20.0);
                ui.label(egui::RichText::new(s.home_recent).color(p.text_primary));
                ui.add_space(6.0);
                let (box_rect, _) =
                    ui.allocate_exact_size(Vec2::new(block_w, 120.0), Sense::hover());
                ui.painter()
                    .rect_filled(box_rect, CornerRadius::ZERO, p.bg_surface);
                ui.painter().rect_stroke(
                    box_rect,
                    CornerRadius::ZERO,
                    Stroke::new(1.0, p.border),
                    StrokeKind::Inside,
                );
                let galley = ui.painter().layout_no_wrap(
                    s.home_no_recent.to_owned(),
                    egui::TextStyle::Body.resolve(ui.style()),
                    p.text_muted,
                );
                ui.painter().galley(
                    Pos2::new(
                        box_rect.center().x - galley.size().x * 0.5,
                        box_rect.center().y - galley.size().y * 0.5,
                    ),
                    galley,
                    p.text_muted,
                );
            });
        });
    }

    fn render_document_canvas(
        &mut self,
        ui: &mut Ui,
        state: &AppState,
        doc: &painter_protocol::DocumentTab,
        s: &Strings,
    ) {
        let ctx = ui.ctx().clone();
        let p = sharp_palette(&ctx);
        let ppp = ctx.pixels_per_point();
        let avail = ui.available_rect_before_wrap();
        let ruler_top_h = if state.show_rulers { 20.0 } else { 0.0 };
        let ruler_left_w = if state.show_rulers { 26.0 } else { 0.0 };
        let viewport_rect = Rect::from_min_max(
            Pos2::new(avail.left() + ruler_left_w, avail.top() + ruler_top_h),
            avail.right_bottom(),
        );
        self.last_viewport_rect = viewport_rect;

        let doc_size = Vec2::new(doc.width as f32, doc.height as f32);
        let view = self.views_by_doc.entry(doc.id).or_default();
        let was_init = view.initialized;
        view.sync_viewport_resize(viewport_rect, doc_size, ppp);
        if !was_init {
            let pct = view.view_zoom_pct(ppp);
            self.sync_core_zoom_pct(pct);
        }

        let resp = ui.allocate_rect(viewport_rect, Sense::click_and_drag());

        // Read modifiers, pinch-to-zoom, and raw wheel events (separating Line vs Point units)
        let (
            space_down,
            middle_down,
            ctrl_down,
            alt_down,
            shift_down,
            pinch_zoom,
            wheel_line_delta,
            wheel_point_delta,
        ) = ctx.input(|i| {
            let mut line_d = Vec2::ZERO;
            let mut point_d = Vec2::ZERO;
            for ev in &i.events {
                if let egui::Event::MouseWheel { unit, delta, .. } = ev {
                    match unit {
                        egui::MouseWheelUnit::Line => line_d += *delta,
                        egui::MouseWheelUnit::Point => point_d += *delta,
                        egui::MouseWheelUnit::Page => line_d += *delta * 4.0,
                    }
                }
            }
            (
                i.key_down(Key::Space) && !ctx.egui_wants_keyboard_input(),
                i.pointer.middle_down(),
                i.modifiers.ctrl || i.modifiers.command,
                i.modifiers.alt,
                i.modifiers.shift,
                i.zoom_delta(),
                line_d,
                point_d,
            )
        });

        // 1a. Native Touchpad Pinch-to-Zoom (1:1 at pointer)
        if resp.hovered() && (pinch_zoom - 1.0).abs() > 0.001 {
            let anchor = resp.hover_pos().unwrap_or_else(|| viewport_rect.center());
            let view = self.views_by_doc.entry(doc.id).or_default();
            view.zoom_at_widget_point(anchor, pinch_zoom as f64, ppp, viewport_rect, doc_size);
            let pct = view.view_zoom_pct(ppp);
            self.sync_core_zoom_pct(pct);
        }

        // 1b. Normalized Krita Wheel / Touchpad Swipe navigation (calibrated for Wayland/X11/Windows):
        //     - Plain Wheel/Swipe: Zoom at cursor (Line = 1.06^lines; Point = 1.0012^px, clamped ±20%/frame)
        //     - Shift + Wheel/Swipe: Pan horizontally (Line = 24px/line; Point = 0.75x px)
        //     - Ctrl  + Wheel/Swipe: Pan 2D (Line = 24px/line; Point = 0.75x px)
        let has_line = wheel_line_delta.x.abs() > 0.001 || wheel_line_delta.y.abs() > 0.001;
        let has_point = wheel_point_delta.x.abs() > 0.01 || wheel_point_delta.y.abs() > 0.01;
        if resp.hovered() && (has_line || has_point) {
            let view = self.views_by_doc.entry(doc.id).or_default();
            let pan_px = wheel_line_delta * 24.0 + wheel_point_delta * 0.75;
            if shift_down {
                let d = if pan_px.x.abs() > 0.01 {
                    pan_px.x
                } else {
                    pan_px.y
                };
                view.pan.x += d;
                view.constrain_pan(viewport_rect, doc_size);
            } else if ctrl_down {
                view.pan += pan_px;
                view.constrain_pan(viewport_rect, doc_size);
            } else {
                let mut factor = 1.0_f64;
                if wheel_line_delta.y.abs() > 0.001 {
                    factor *= 1.06_f64.powf(wheel_line_delta.y as f64);
                }
                if wheel_point_delta.y.abs() > 0.01 {
                    factor *= 1.0012_f64.powf(wheel_point_delta.y as f64);
                }
                factor = factor.clamp(1.0 / 1.20, 1.20);
                if (factor - 1.0).abs() > 0.0005 {
                    let anchor = resp.hover_pos().unwrap_or_else(|| viewport_rect.center());
                    view.zoom_at_widget_point(anchor, factor, ppp, viewport_rect, doc_size);
                    let pct = view.view_zoom_pct(ppp);
                    self.sync_core_zoom_pct(pct);
                } else if wheel_point_delta.x.abs() > 0.01 {
                    // Pure horizontal touchpad swipe pans X instead of zooming out
                    view.pan.x += wheel_point_delta.x * 0.75;
                    view.constrain_pan(viewport_rect, doc_size);
                }
            }
        }

        // Krita navigation modes:
        // - Middle-Click or Space+LMB:
        //     + Ctrl  => Smooth Zoom Drag (Krita default!)
        //     + Shift => Free Rotate Canvas (Krita default!)
        //     + plain => Pan Canvas
        let nav_chord = middle_down || space_down;
        let krita_chord_zoom = nav_chord && ctrl_down;
        let krita_chord_rotate = nav_chord && shift_down && !ctrl_down;
        let hand_mode =
            (state.active_tool == ToolId::Hand && !krita_chord_zoom && !krita_chord_rotate)
                || (nav_chord && !ctrl_down && !shift_down);
        let zoom_mode = state.active_tool == ToolId::Zoom && !nav_chord;
        let rotate_mode =
            (state.active_tool == ToolId::RotateView && !nav_chord) || krita_chord_rotate;

        // 2. Cursor icon feedback for Krita navigation modes
        if resp.hovered() {
            if krita_chord_rotate || rotate_mode {
                ctx.set_cursor_icon(egui::CursorIcon::Alias);
            } else if krita_chord_zoom {
                ctx.set_cursor_icon(egui::CursorIcon::ZoomIn);
            } else if hand_mode {
                ctx.set_cursor_icon(if resp.dragged() {
                    egui::CursorIcon::Grabbing
                } else {
                    egui::CursorIcon::Grab
                });
            } else if zoom_mode {
                let out_dir = state.zoom_tool_zooms_out ^ alt_down;
                ctx.set_cursor_icon(if out_dir {
                    egui::CursorIcon::ZoomOut
                } else {
                    egui::CursorIcon::ZoomIn
                });
            }
        }

        // 3a. Krita Ctrl + Middle-Drag / Ctrl + Space + Drag => Smooth Zoom
        if krita_chord_zoom {
            if resp.drag_started()
                && let Some(pos) = resp.interact_pointer_pos()
            {
                self.krita_zoom_anchor = Some(pos);
            }
            if resp.dragged() {
                let anchor = self
                    .krita_zoom_anchor
                    .or_else(|| resp.interact_pointer_pos())
                    .unwrap_or_else(|| viewport_rect.center());
                let delta = resp.drag_delta();
                // Dragging up (-y) or right (+x) zooms in, matching Krita (normalized 1.005/px)
                let amount = (-delta.y + delta.x * 0.5) as f64;
                if amount.abs() > 0.01 {
                    let factor = 1.005_f64.powf(amount);
                    let view = self.views_by_doc.entry(doc.id).or_default();
                    view.zoom_at_widget_point(anchor, factor, ppp, viewport_rect, doc_size);
                    let pct = view.view_zoom_pct(ppp);
                    self.sync_core_zoom_pct(pct);
                }
            }
            if resp.drag_stopped() {
                self.krita_zoom_anchor = None;
            }
        } else {
            self.krita_zoom_anchor = None;
        }

        // 3b. Hand tool / Spacebar / Middle-mouse Pan
        if hand_mode && resp.dragged() {
            let view = self.views_by_doc.entry(doc.id).or_default();
            view.pan += resp.drag_delta();
            view.constrain_pan(viewport_rect, doc_size);
        }

        // 4. Zoom Tool: Click (Ladder) / Scrubby Drag / Zoom Marquee
        if zoom_mode && !middle_down {
            let zoom_out = state.zoom_tool_zooms_out ^ alt_down;
            if resp.drag_started()
                && let Some(pos) = resp.interact_pointer_pos()
            {
                self.zoom_drag_start = Some(pos);
                self.zoom_drag_current = Some(pos);
                self.zoom_scrub_active = false;
            }
            if resp.dragged()
                && let (Some(start), Some(cur)) =
                    (self.zoom_drag_start, resp.interact_pointer_pos())
            {
                self.zoom_drag_current = Some(cur);
                let travel = (cur.x - start.x).abs() + (cur.y - start.y).abs();
                if state.zoom_scrubby && (self.zoom_scrub_active || travel >= ZOOM_CLICK_SLOP_PX) {
                    self.zoom_scrub_active = true;
                    let dx = resp.drag_delta().x as f64;
                    if dx.abs() > 0.01 {
                        let factor = ZOOM_DRAG_FACTOR_PER_PX.powf(dx);
                        let view = self.views_by_doc.entry(doc.id).or_default();
                        view.zoom_at_widget_point(start, factor, ppp, viewport_rect, doc_size);
                        let pct = view.view_zoom_pct(ppp);
                        self.sync_core_zoom_pct(pct);
                    }
                }
            }
            if resp.drag_stopped() {
                if let (Some(start), Some(end)) =
                    (self.zoom_drag_start.take(), self.zoom_drag_current.take())
                {
                    let travel = (end.x - start.x).abs() + (end.y - start.y).abs();
                    if self.zoom_scrub_active {
                        self.zoom_scrub_active = false;
                    } else if travel < ZOOM_CLICK_SLOP_PX {
                        let view = self.views_by_doc.entry(doc.id).or_default();
                        let cur = view.view_zoom_pct(ppp);
                        let next = next_zoom_ladder_step(cur, !zoom_out);
                        view.zoom_at_widget_point(
                            start,
                            next / cur.max(0.01),
                            ppp,
                            viewport_rect,
                            doc_size,
                        );
                        let pct = view.view_zoom_pct(ppp);
                        self.sync_core_zoom_pct(pct);
                    } else if !zoom_out {
                        let view = self.views_by_doc.entry(doc.id).or_default();
                        let tf = view.transform(doc_size);
                        let a = tf.map_to_document(start);
                        let b = tf.map_to_document(end);
                        let doc_marquee = Rect::from_two_pos(a, b);
                        view.zoom_to_document_rect(doc_marquee, viewport_rect, doc_size, ppp);
                        let pct = view.view_zoom_pct(ppp);
                        self.sync_core_zoom_pct(pct);
                    }
                }
                self.zoom_scrub_active = false;
            } else if resp.clicked()
                && let Some(pos) = resp.interact_pointer_pos()
            {
                let view = self.views_by_doc.entry(doc.id).or_default();
                let cur = view.view_zoom_pct(ppp);
                let next = next_zoom_ladder_step(cur, !zoom_out);
                view.zoom_at_widget_point(pos, next / cur.max(0.01), ppp, viewport_rect, doc_size);
                let pct = view.view_zoom_pct(ppp);
                self.sync_core_zoom_pct(pct);
            }
        }

        // 5. Rotate View Tool OR Krita Shift+Middle / Shift+Space Free Rotate
        if rotate_mode {
            let center = viewport_rect.center();
            if resp.drag_started()
                && let Some(pos) = resp.interact_pointer_pos()
            {
                let view = self.views_by_doc.entry(doc.id).or_default();
                self.rotate_drag_active = true;
                self.rotate_start_pointer_angle = ((pos.y - center.y) as f64)
                    .atan2((pos.x - center.x) as f64)
                    .to_degrees();
                self.rotate_start_view_angle = view.angle_deg;
            }
            if resp.dragged()
                && self.rotate_drag_active
                && let Some(pos) = resp.interact_pointer_pos()
            {
                let cur_ang = ((pos.y - center.y) as f64)
                    .atan2((pos.x - center.x) as f64)
                    .to_degrees();
                let mut next =
                    self.rotate_start_view_angle + (cur_ang - self.rotate_start_pointer_angle);
                // Snap to 15° when using Rotate Tool + Shift (or Ctrl+Shift during chord)
                if (!krita_chord_rotate && shift_down) || (krita_chord_rotate && alt_down) {
                    next = (next / 15.0).round() * 15.0;
                }
                let view = self.views_by_doc.entry(doc.id).or_default();
                view.set_rotation_about_center(next, viewport_rect, doc_size);
            }
            if resp.drag_stopped() {
                self.rotate_drag_active = false;
            }
        } else {
            self.rotate_drag_active = false;
        }

        let (tf, view_zoom_pct, view_angle_deg) = {
            let view = self.views_by_doc.entry(doc.id).or_default();
            (
                view.transform(doc_size),
                view.view_zoom_pct(ppp),
                view.angle_deg,
            )
        };

        // 6. Track cursor + Selection Tools + Live BrushStrokeSession (Tier 1 Engine)
        let mut brush_resize_preview: Option<(Pos2, f32, f32)> = None;
        let is_paint_tool = matches!(state.active_tool, ToolId::Brush | ToolId::Eraser);
        let is_eraser_active = state.eraser_mode || state.active_tool == ToolId::Eraser;
        let active_layer_opt = doc.layers.iter().find(|l| l.id == doc.active_layer_id);
        let has_sel_for_paint = self.has_active_selection(doc.id);
        let paint_resolution = resolve_apply_targets(
            doc,
            default_apply_options(has_sel_for_paint, state.quick_mask),
            OperationKind::PixelPaint,
            has_sel_for_paint,
            state.quick_mask,
        );
        let can_paint_active = paint_resolution.is_ok();
        let paint_block_reason = paint_resolution.err();
        let hover_screen_pt = resp.hover_pos().or_else(|| resp.interact_pointer_pos());
        self.eyedropper_tool.active_sample = None;

        if let Some(pointer) = hover_screen_pt {
            let doc_pt = tf.map_to_document(pointer);
            self.cursor_canvas_pos = Some(doc_pt);

            // Effective SelectionOp (Shift=Add, Alt=Subtract, Shift+Alt=Intersect, else toolbar op)
            let eff_sel_op = if shift_down && alt_down {
                SelectionOp::Intersect
            } else if shift_down {
                SelectionOp::Add
            } else if alt_down {
                SelectionOp::Subtract
            } else {
                state.selection_op
            };

            if !nav_chord {
                if self
                    .free_transform
                    .as_ref()
                    .is_some_and(|ft| ft.session.doc_id() == doc.id)
                {
                    let mut preview_dirty = false;
                    if let Some(ft) = self.free_transform.as_mut() {
                        let base = ft.session.base_rect();
                        let doc_corners = ft
                            .session
                            .transform
                            .corners(base.width() as f32, base.height() as f32);
                        let screen_corners =
                            doc_corners.map(|[x, y]| tf.map_to_widget(Pos2::new(x, y)));
                        let hover_mode = if ft.drag_mode != TransformDragMode::None {
                            ft.drag_mode
                        } else {
                            hit_test_transform_handle(pointer, screen_corners)
                        };
                        if resp.hovered() || resp.dragged() {
                            ctx.set_cursor_icon(cursor_for_transform_mode(hover_mode));
                        }
                        if resp.drag_started() {
                            ft.drag_mode = hit_test_transform_handle(pointer, screen_corners);
                            ft.drag_start_doc = doc_pt;
                            ft.drag_start_transform = ft.session.transform;
                            ft.drag_start_angle = (doc_pt.y - ft.session.transform.center_y)
                                .atan2(doc_pt.x - ft.session.transform.center_x);
                        } else if resp.dragged() && ft.drag_mode != TransformDragMode::None {
                            ft.session.transform = apply_transform_drag(
                                base,
                                ft.drag_start_transform,
                                ft.drag_mode,
                                ft.drag_start_doc,
                                doc_pt,
                                ft.drag_start_angle,
                                shift_down,
                            );
                            preview_dirty = true;
                        }
                    }
                    if preview_dirty {
                        self.update_free_transform_preview();
                    }
                } else if is_brush_resize_tool(state.active_tool)
                    && shift_down
                    && !ctrl_down
                    && resp.dragged()
                {
                    if self.brush_resize_anchor.is_none() {
                        self.brush_resize_anchor = Some((pointer, state.brush_size as f32));
                    }
                    if let Some((anchor, start_size)) = self.brush_resize_anchor {
                        let next_size = compute_quick_brush_size(start_size, pointer.x - anchor.x);
                        let next_u16 = next_size.round().clamp(1.0, 500.0) as u16;
                        if next_u16 != state.brush_size {
                            self.dispatch(AppCommand::SetBrushOptions {
                                size: Some(next_u16),
                                hardness: None,
                                opacity: None,
                                flow: None,
                            });
                        }
                        brush_resize_preview =
                            Some((anchor, next_size * tf.zoom() as f32 * 0.5, next_size));
                    }
                } else if state.active_tool == ToolId::Eyedropper
                    || (ctrl_down && is_quick_sampler_host_tool(state.active_tool))
                {
                    if resp.hovered() || resp.dragged() {
                        ctx.set_cursor_icon(egui::CursorIcon::Crosshair);
                    }
                    if (resp.clicked() || resp.drag_started() || resp.dragged())
                        && let Some(rgb) = self.sample_canvas_color(doc, doc_pt, resp.dragged())
                    {
                        self.eyedropper_tool.active_sample = Some((pointer, rgb));
                        if alt_down {
                            self.dispatch(AppCommand::SetBackgroundColor { rgb });
                        } else {
                            self.dispatch(AppCommand::SetForegroundColor { rgb });
                        }
                    }
                } else {
                    match state.active_tool {
                        ToolId::Crop => {
                            self.crop_tool.ensure_doc(doc.id);
                            let aspect = self.crop_tool.aspect_mode.ratio(doc.width, doc.height);
                            let hover_handle = if self.crop_tool.drag_handle != CropHandle::None {
                                self.crop_tool.drag_handle
                            } else if let Some(r) = self.crop_tool.rect {
                                let sr = Rect::from_two_pos(
                                    tf.map_to_widget(Pos2::new(r.x0 as f32, r.y0 as f32)),
                                    tf.map_to_widget(Pos2::new(r.x1 as f32, r.y1 as f32)),
                                );
                                hit_test_crop_handle(pointer, sr)
                            } else {
                                CropHandle::NewDrag
                            };
                            if resp.hovered() || resp.dragged() {
                                ctx.set_cursor_icon(cursor_for_crop_handle(hover_handle));
                            }
                            if resp.drag_started() {
                                self.crop_tool.drag_handle = hover_handle;
                                self.crop_tool.drag_start_doc = doc_pt;
                                self.crop_tool.drag_start_rect = self.crop_tool.rect;
                                if hover_handle == CropHandle::NewDrag {
                                    self.crop_tool.rect = rect_from_new_crop_drag(
                                        doc_pt, doc_pt, doc.width, doc.height, aspect,
                                    );
                                }
                            } else if resp.dragged() {
                                match self.crop_tool.drag_handle {
                                    CropHandle::NewDrag => {
                                        self.crop_tool.rect = rect_from_new_crop_drag(
                                            self.crop_tool.drag_start_doc,
                                            doc_pt,
                                            doc.width,
                                            doc.height,
                                            aspect,
                                        );
                                    }
                                    CropHandle::None => {}
                                    handle => {
                                        if let Some(start_r) = self.crop_tool.drag_start_rect {
                                            let delta = doc_pt - self.crop_tool.drag_start_doc;
                                            self.crop_tool.rect = Some(apply_crop_handle_drag(
                                                start_r, handle, delta, doc.width, doc.height,
                                                aspect,
                                            ));
                                        }
                                    }
                                }
                            }
                        }
                        ToolId::Move => {
                            let move_res = resolve_apply_targets(
                                doc,
                                ApplyOptions {
                                    target: ApplyTarget::ActiveLayer,
                                    clip_to_selection: has_sel_for_paint,
                                },
                                OperationKind::PixelPaint,
                                has_sel_for_paint,
                                false,
                            );
                            if resp.hovered() || resp.dragged() {
                                if move_res.is_err() {
                                    ctx.set_cursor_icon(egui::CursorIcon::NotAllowed);
                                } else if resp.dragged() {
                                    ctx.set_cursor_icon(egui::CursorIcon::Grabbing);
                                } else {
                                    ctx.set_cursor_icon(egui::CursorIcon::Grab);
                                }
                            }
                            if resp.drag_started() {
                                match move_res {
                                    Err(reason) => {
                                        self.status_notice =
                                            Some(block_reason_message(s, reason).to_owned());
                                    }
                                    Ok(_) => {
                                        let lid = doc.active_layer_id;
                                        let byte_len =
                                            (doc.width as usize) * (doc.height as usize) * 4;
                                        let buf = &mut self
                                            .layer_pixels
                                            .entry(lid)
                                            .or_insert_with(|| {
                                                (doc.width, doc.height, vec![0u8; byte_len])
                                            })
                                            .2;
                                        let sel_ref = self.selections_by_doc.get(&doc.id);
                                        if let Some(sess) = FloatingTransformSession::begin(
                                            doc.id, lid, doc.width, doc.height, buf, sel_ref,
                                        ) {
                                            let start_center =
                                                (sess.transform.center_x, sess.transform.center_y);
                                            self.move_drag = Some(MoveToolDragState {
                                                session: sess,
                                                start_doc: doc_pt,
                                                start_center,
                                            });
                                        }
                                    }
                                }
                            } else if resp.dragged()
                                && let Some(md) = self.move_drag.as_mut()
                                && md.session.doc_id() == doc.id
                            {
                                let mut dx = doc_pt.x - md.start_doc.x;
                                let mut dy = doc_pt.y - md.start_doc.y;
                                if shift_down {
                                    if dx.abs() >= dy.abs() {
                                        dy = 0.0;
                                    } else {
                                        dx = 0.0;
                                    }
                                }
                                md.session.transform.center_x = md.start_center.0 + dx;
                                md.session.transform.center_y = md.start_center.1 + dy;
                                let lid = md.session.layer_id();
                                let has_sel = md.session.has_selection();
                                if let Some((_, _, buf)) = self.layer_pixels.get_mut(&lid) {
                                    let sel = self.selections_by_doc.get_mut(&doc.id);
                                    let _ = md.session.render_preview(buf, sel);
                                }
                                self.reupload_layer_texture_full(lid);
                                if has_sel {
                                    self.invalidate_quick_mask_texture(doc.id);
                                }
                            }
                        }
                        ToolId::MarqueeRect => {
                            if resp.hovered() {
                                ctx.set_cursor_icon(egui::CursorIcon::Crosshair);
                            }
                            if resp.drag_started() {
                                self.marquee_drag_op = eff_sel_op;
                                self.marquee_drag = Some((doc_pt, doc_pt, doc_pt));
                            } else if resp.dragged()
                                && let Some((start, _, _)) = self.marquee_drag
                            {
                                let (a, b) =
                                    compute_marquee_rect(start, doc_pt, shift_down, alt_down);
                                self.marquee_drag = Some((start, a, b));
                            }
                        }
                        ToolId::Lasso => {
                            if resp.hovered() {
                                ctx.set_cursor_icon(egui::CursorIcon::Crosshair);
                            }
                            if self.lasso_polygonal_mode {
                                if resp.double_clicked() {
                                    if self.polygonal_lasso_points.len() >= 3 {
                                        self.commit_polygonal_lasso(state);
                                    }
                                } else if resp.clicked() {
                                    let close_to_first = self.polygonal_lasso_points.len() >= 3
                                        && {
                                            let first = self.polygonal_lasso_points[0];
                                            let first_screen =
                                                tf.map_to_widget(Pos2::new(first.0, first.1));
                                            pointer.distance(first_screen) <= 8.0
                                        };
                                    if close_to_first {
                                        self.commit_polygonal_lasso(state);
                                    } else {
                                        if self.polygonal_lasso_points.is_empty() {
                                            self.polygonal_lasso_op = eff_sel_op;
                                        }
                                        self.polygonal_lasso_points.push((doc_pt.x, doc_pt.y));
                                    }
                                }
                            } else if resp.drag_started() {
                                self.lasso_drag_op = eff_sel_op;
                                self.lasso_points.clear();
                                self.lasso_points.push(doc_pt);
                            } else if resp.dragged()
                                && self
                                    .lasso_points
                                    .last()
                                    .is_none_or(|p| p.distance(doc_pt) >= 2.0)
                            {
                                self.lasso_points.push(doc_pt);
                            }
                        }
                        ToolId::MagicWand => {
                            if resp.hovered() {
                                ctx.set_cursor_icon(egui::CursorIcon::Crosshair);
                            }
                            if resp.clicked() {
                                let sx = doc_pt.x.floor() as i32;
                                let sy = doc_pt.y.floor() as i32;
                                if sx >= 0
                                    && sy >= 0
                                    && (sx as u32) < doc.width
                                    && (sy as u32) < doc.height
                                {
                                    let sample_buf = if self.wand_sample_all_layers {
                                        let owned_layers = self.build_doc_layer_buffers(doc);
                                        let exports: Vec<OraLayerExport<'_>> = owned_layers
                                            .iter()
                                            .map(|(name, vis, op, bm, buf)| OraLayerExport {
                                                name,
                                                visible: *vis,
                                                opacity_pct: *op,
                                                blend_mode: *bm,
                                                rgba8: buf,
                                            })
                                            .collect();
                                        composite_flat_rgba8(
                                            doc.width,
                                            doc.height,
                                            doc.background_rgba,
                                            &exports,
                                        )
                                    } else {
                                        let byte_len =
                                            (doc.width as usize) * (doc.height as usize) * 4;
                                        self.layer_pixels
                                            .get(&doc.active_layer_id)
                                            .filter(|(w, h, _)| *w == doc.width && *h == doc.height)
                                            .map(|(_, _, p)| p.clone())
                                            .unwrap_or_else(|| vec![0u8; byte_len])
                                    };
                                    let before = self
                                        .selections_by_doc
                                        .get(&doc.id)
                                        .map(|m| m.raw_mask().to_vec());
                                    let sel =
                                        self.selections_by_doc.entry(doc.id).or_insert_with(|| {
                                            SelectionMask::new_empty(doc.width, doc.height)
                                        });
                                    sel.apply_magic_wand_ex(
                                        &sample_buf,
                                        sx as u32,
                                        sy as u32,
                                        state.wand_tolerance,
                                        self.wand_contiguous,
                                        self.selection_anti_alias,
                                        eff_sel_op,
                                    );
                                    let after = Some(sel.raw_mask().to_vec());
                                    self.invalidate_quick_mask_texture(doc.id);
                                    self.push_selection_undo(
                                        doc.id,
                                        "Magic Wand",
                                        doc.width,
                                        doc.height,
                                        before,
                                        after,
                                    );
                                }
                            }
                        }
                        ToolId::Brush | ToolId::Eraser => {
                            if resp.hovered() && !can_paint_active {
                                ctx.set_cursor_icon(egui::CursorIcon::NotAllowed);
                            }
                            if shift_down
                                && !ctrl_down
                                && resp.clicked()
                                && can_paint_active
                                && let Some((prev_doc_id, prev_pt)) = self.last_brush_end_pt
                                && prev_doc_id == doc.id
                            {
                                // Patchy/Krita Shift+Click: join previous stroke end with straight line
                                let lid = doc.active_layer_id;
                                let alpha_locked = active_layer_opt.is_some_and(|l| l.alpha_locked);
                                let params = BrushStrokeParams {
                                    color: state.fg_color,
                                    tip_shape: state.brush_tip_shape,
                                    size: state.brush_size as f32,
                                    hardness: state.brush_hardness as f32 / 100.0,
                                    opacity: state.brush_opacity as f32 / 100.0,
                                    flow: state.brush_flow as f32 / 100.0,
                                    spacing: state.brush_spacing_pct as f32 / 100.0,
                                    roundness: state.brush_roundness_pct as f32 / 100.0,
                                    angle_deg: state.brush_angle_deg as f32,
                                    smoothing_mode: BrushSmoothingMode::Off,
                                    smoothing_amount: 0.0,
                                    blend_mode: BlendMode::Normal,
                                    alpha_locked,
                                    eraser_mode: is_eraser_active,
                                };
                                let byte_len = (doc.width as usize) * (doc.height as usize) * 4;
                                let buf = &mut self
                                    .layer_pixels
                                    .entry(lid)
                                    .or_insert_with(|| (doc.width, doc.height, vec![0u8; byte_len]))
                                    .2;
                                let sel_ref = self.selections_by_doc.get(&doc.id);
                                let (mut sess, d0) = BrushStrokeSession::begin(
                                    doc.id, lid, doc.width, doc.height, buf, sel_ref, params,
                                    prev_pt.x, prev_pt.y,
                                );
                                let d1 = sess.stamp_line(
                                    buf,
                                    sel_ref,
                                    (prev_pt.x, prev_pt.y),
                                    (doc_pt.x, doc_pt.y),
                                );
                                let undo_opt = sess.finish(buf);
                                if let Some(dirty) = PixelRect::union_opt(d0, d1) {
                                    self.update_layer_texture_partial(lid, dirty);
                                }
                                if let Some(undo) = undo_opt {
                                    self.push_pixel_undo(
                                        if is_eraser_active {
                                            "Eraser Stroke"
                                        } else {
                                            "Brush Stroke"
                                        },
                                        undo,
                                    );
                                    self.dispatch(AppCommand::MarkDirty { id: doc.id });
                                }
                                self.last_brush_end_pt = Some((doc.id, doc_pt));
                            } else if !shift_down {
                                self.brush_resize_anchor = None;
                                if resp.drag_started() {
                                    if can_paint_active {
                                        let alpha_locked =
                                            active_layer_opt.is_some_and(|l| l.alpha_locked);
                                        let params = BrushStrokeParams {
                                            color: state.fg_color,
                                            tip_shape: state.brush_tip_shape,
                                            size: state.brush_size as f32,
                                            hardness: state.brush_hardness as f32 / 100.0,
                                            opacity: state.brush_opacity as f32 / 100.0,
                                            flow: state.brush_flow as f32 / 100.0,
                                            spacing: state.brush_spacing_pct as f32 / 100.0,
                                            roundness: state.brush_roundness_pct as f32 / 100.0,
                                            angle_deg: state.brush_angle_deg as f32,
                                            smoothing_mode: state.brush_smoothing_mode,
                                            smoothing_amount: state.brush_smoothing_pct as f32
                                                / 100.0,
                                            blend_mode: BlendMode::Normal,
                                            alpha_locked,
                                            eraser_mode: is_eraser_active,
                                        };
                                        if state.quick_mask {
                                            let sel = self
                                                .selections_by_doc
                                                .entry(doc.id)
                                                .or_insert_with(|| {
                                                    SelectionMask::new_empty(doc.width, doc.height)
                                                });
                                            let (sess, dirty) = BrushMaskStrokeSession::begin(
                                                doc.id, sel, params, doc_pt.x, doc_pt.y,
                                            );
                                            self.active_mask_stroke = Some(sess);
                                            if let Some(d) = dirty {
                                                self.update_quick_mask_texture_partial(doc.id, d);
                                            }
                                        } else {
                                            let lid = doc.active_layer_id;
                                            let byte_len =
                                                (doc.width as usize) * (doc.height as usize) * 4;
                                            let buf = &mut self
                                                .layer_pixels
                                                .entry(lid)
                                                .or_insert_with(|| {
                                                    (doc.width, doc.height, vec![0u8; byte_len])
                                                })
                                                .2;
                                            let sel_ref = self.selections_by_doc.get(&doc.id);
                                            let (sess, dirty) = BrushStrokeSession::begin(
                                                doc.id, lid, doc.width, doc.height, buf, sel_ref,
                                                params, doc_pt.x, doc_pt.y,
                                            );
                                            self.active_brush_session = Some(sess);
                                            if let Some(d) = dirty {
                                                self.update_layer_texture_partial(lid, d);
                                            }
                                        }
                                    } else if let Some(reason) = paint_block_reason {
                                        self.status_notice =
                                            Some(block_reason_message(s, reason).to_owned());
                                    }
                                } else if resp.dragged() {
                                    if let Some(sess) = self.active_mask_stroke.as_mut()
                                        && sess.doc_id() == doc.id
                                    {
                                        let dirty = if let Some(sel) =
                                            self.selections_by_doc.get_mut(&doc.id)
                                        {
                                            sess.move_to(sel, doc_pt.x, doc_pt.y)
                                        } else {
                                            None
                                        };
                                        if let Some(d) = dirty {
                                            self.update_quick_mask_texture_partial(doc.id, d);
                                        }
                                    } else if let Some(sess) = self.active_brush_session.as_mut()
                                        && sess.doc_id() == doc.id
                                    {
                                        let lid = sess.layer_id();
                                        let sel_ref = self.selections_by_doc.get(&doc.id);
                                        let dirty = if let Some((_, _, buf)) =
                                            self.layer_pixels.get_mut(&lid)
                                        {
                                            sess.move_to(buf, sel_ref, doc_pt.x, doc_pt.y)
                                        } else {
                                            None
                                        };
                                        if let Some(d) = dirty {
                                            self.update_layer_texture_partial(lid, d);
                                        }
                                    }
                                }
                            }
                        }
                        ToolId::Fill => {
                            let fill_res = resolve_apply_targets(
                                doc,
                                default_apply_options(has_sel_for_paint, false),
                                OperationKind::PixelPaint,
                                has_sel_for_paint,
                                false,
                            );
                            if resp.hovered() {
                                ctx.set_cursor_icon(if fill_res.is_err() {
                                    egui::CursorIcon::NotAllowed
                                } else {
                                    egui::CursorIcon::Crosshair
                                });
                            }
                            if resp.clicked() {
                                match fill_res {
                                    Err(reason) => {
                                        self.status_notice =
                                            Some(block_reason_message(s, reason).to_owned());
                                    }
                                    Ok(_) => {
                                        let sx = doc_pt.x.floor() as i32;
                                        let sy = doc_pt.y.floor() as i32;
                                        if sx >= 0
                                            && sy >= 0
                                            && (sx as u32) < doc.width
                                            && (sy as u32) < doc.height
                                        {
                                            let lid = doc.active_layer_id;
                                            let alpha_locked =
                                                active_layer_opt.is_some_and(|l| l.alpha_locked);
                                            let color = if self.fill_tool.use_bg_color {
                                                state.bg_color
                                            } else {
                                                state.fg_color
                                            };
                                            let sample_buf = if self.fill_tool.sample_all_layers {
                                                self.composite_doc_buffer(doc)
                                            } else {
                                                self.snapshot_layer_pixels(doc, lid)
                                            };
                                            let byte_len =
                                                (doc.width as usize) * (doc.height as usize) * 4;
                                            let dst_buf = &mut self
                                                .layer_pixels
                                                .entry(lid)
                                                .or_insert_with(|| {
                                                    (doc.width, doc.height, vec![0u8; byte_len])
                                                })
                                                .2;
                                            let sel_ref = self.selections_by_doc.get(&doc.id);
                                            let params = FillParams {
                                                color,
                                                opacity: 1.0,
                                                tolerance: self.fill_tool.tolerance,
                                                contiguous: self.fill_tool.contiguous,
                                                grow_px: self.fill_tool.grow_px,
                                                blend_mode: BlendMode::Normal,
                                                alpha_locked,
                                            };
                                            if let Some(undo) = flood_fill_rgba(
                                                doc.id,
                                                lid,
                                                &sample_buf,
                                                dst_buf,
                                                doc.width,
                                                doc.height,
                                                sx as u32,
                                                sy as u32,
                                                sel_ref,
                                                params,
                                            ) {
                                                let dirty = undo.rect;
                                                self.update_layer_texture_partial(lid, dirty);
                                                self.push_pixel_undo("Flood Fill", undo);
                                                self.dispatch(AppCommand::MarkDirty { id: doc.id });
                                            }
                                        }
                                    }
                                }
                            }
                        }
                        ToolId::Gradient => {
                            let can_grad = state.quick_mask || can_paint_active;
                            if resp.hovered() || resp.dragged() {
                                ctx.set_cursor_icon(if can_grad {
                                    egui::CursorIcon::Crosshair
                                } else {
                                    egui::CursorIcon::NotAllowed
                                });
                            }
                            if resp.drag_started() {
                                if !can_grad {
                                    if let Some(reason) = paint_block_reason {
                                        self.status_notice =
                                            Some(block_reason_message(s, reason).to_owned());
                                    }
                                } else {
                                    let pt = [doc_pt.x, doc_pt.y];
                                    self.gradient_tool.drag_start = Some(pt);
                                    self.gradient_tool.drag_end = Some(pt);
                                }
                            } else if resp.dragged()
                                && let Some(start) = self.gradient_tool.drag_start
                            {
                                let raw_end = [doc_pt.x, doc_pt.y];
                                let end = if shift_down {
                                    snap_angle_15_deg(start, raw_end)
                                } else {
                                    raw_end
                                };
                                self.gradient_tool.drag_end = Some(end);
                            }
                        }
                        ToolId::Shape => {
                            let shape_res = self.check_shape_or_pen_target(doc);
                            if resp.hovered() || resp.dragged() {
                                ctx.set_cursor_icon(if shape_res.is_ok() {
                                    egui::CursorIcon::Crosshair
                                } else {
                                    egui::CursorIcon::NotAllowed
                                });
                            }
                            if resp.drag_started() {
                                match shape_res {
                                    Err(reason) => {
                                        self.status_notice =
                                            Some(block_reason_message(s, reason).to_owned());
                                    }
                                    Ok(_) => {
                                        let pt = [doc_pt.x, doc_pt.y];
                                        self.shape_tool.drag_start = Some(pt);
                                        self.shape_tool.drag_end = Some(pt);
                                        self.shape_tool.drag_shift = shift_down;
                                        self.shape_tool.drag_alt = alt_down;
                                    }
                                }
                            } else if resp.dragged() && self.shape_tool.drag_start.is_some() {
                                self.shape_tool.drag_end = Some([doc_pt.x, doc_pt.y]);
                                self.shape_tool.drag_shift = shift_down;
                                self.shape_tool.drag_alt = alt_down;
                            }
                        }
                        ToolId::Pen => match self.pen_tool.mode {
                            PenToolMode::DrawCurve => {
                                let pen_res = self.check_shape_or_pen_target(doc);
                                if resp.hovered() || resp.dragged() {
                                    ctx.set_cursor_icon(if pen_res.is_ok() {
                                        egui::CursorIcon::Crosshair
                                    } else {
                                        egui::CursorIcon::NotAllowed
                                    });
                                }
                                if self.pen_tool.draft_doc_id.is_some_and(|did| did != doc.id) {
                                    self.pen_tool.clear_draft();
                                }
                                let close_to_first = self.pen_tool.draft_nodes.len() >= 3
                                    && self.pen_tool.draft_nodes.first().is_some_and(|first| {
                                        let fs =
                                            tf.map_to_widget(Pos2::new(first.pos[0], first.pos[1]));
                                        pointer.distance(fs) <= 10.0
                                    });
                                if resp.drag_started() {
                                    match pen_res {
                                        Err(reason) => {
                                            self.status_notice =
                                                Some(block_reason_message(s, reason).to_owned());
                                        }
                                        Ok(_) => {
                                            if close_to_first {
                                                self.commit_pen_draft(doc, state, true, s);
                                            } else {
                                                self.pen_tool.draft_doc_id = Some(doc.id);
                                                self.pen_tool
                                                    .draft_nodes
                                                    .push(BezierNode::corner([doc_pt.x, doc_pt.y]));
                                                self.pen_tool.dragging_new_node = true;
                                            }
                                        }
                                    }
                                } else if resp.dragged() && self.pen_tool.dragging_new_node {
                                    if let Some(last) = self.pen_tool.draft_nodes.last_mut() {
                                        let pos = last.pos;
                                        let dist = (doc_pt.x - pos[0]).hypot(doc_pt.y - pos[1]);
                                        if dist > 2.0 {
                                            last.handle_out = [doc_pt.x, doc_pt.y];
                                            last.handle_in =
                                                [2.0 * pos[0] - doc_pt.x, 2.0 * pos[1] - doc_pt.y];
                                            last.smooth = true;
                                        }
                                    }
                                } else if resp.clicked() {
                                    match pen_res {
                                        Err(reason) => {
                                            self.status_notice =
                                                Some(block_reason_message(s, reason).to_owned());
                                        }
                                        Ok(_) => {
                                            if close_to_first {
                                                self.commit_pen_draft(doc, state, true, s);
                                            } else {
                                                self.pen_tool.draft_doc_id = Some(doc.id);
                                                self.pen_tool
                                                    .draft_nodes
                                                    .push(BezierNode::corner([doc_pt.x, doc_pt.y]));
                                            }
                                        }
                                    }
                                }
                            }
                            PenToolMode::EditNodes => {
                                let edit_res = self.check_vector_edit_target(doc);
                                if resp.hovered() || resp.dragged() {
                                    ctx.set_cursor_icon(if edit_res.is_err() {
                                        egui::CursorIcon::NotAllowed
                                    } else if self.pen_tool.drag_target != PenNodeDragTarget::None {
                                        egui::CursorIcon::Grabbing
                                    } else {
                                        egui::CursorIcon::Default
                                    });
                                }
                                if let Ok(lid) = edit_res {
                                    let active_item_idx =
                                        self.vector_layers.get(&lid).filter(|v| !v.is_empty()).map(
                                            |v| {
                                                self.pen_tool
                                                    .selected_item_idx
                                                    .filter(|&i| i < v.len())
                                                    .unwrap_or(v.len() - 1)
                                            },
                                        );
                                    if resp.secondary_clicked() {
                                        if let Some(i_idx) = active_item_idx
                                            && let Some(item) = self
                                                .vector_layers
                                                .get(&lid)
                                                .and_then(|v| v.get(i_idx))
                                            && let PenNodeDragTarget::Anchor(n_idx) =
                                                hit_test_vector_node_or_handle(
                                                    &tf, item, pointer, 9.0,
                                                )
                                        {
                                            self.pen_tool.selected_item_idx = Some(i_idx);
                                            self.pen_tool.selected_node_idx = Some(n_idx);
                                            self.pen_tool.node_menu = Some((i_idx, n_idx, pointer));
                                        } else {
                                            self.pen_tool.node_menu = None;
                                        }
                                    } else if resp.double_clicked() {
                                        self.pen_tool.node_menu = None;
                                        if let Some(i_idx) = active_item_idx
                                            && let Some(item) = self
                                                .vector_layers
                                                .get(&lid)
                                                .and_then(|v| v.get(i_idx))
                                            && let PenNodeDragTarget::Anchor(n_idx) =
                                                hit_test_vector_node_or_handle(
                                                    &tf, item, pointer, 9.0,
                                                )
                                        {
                                            let before = self.snapshot_layer_pixels(doc, lid);
                                            if let Some(items) = self.vector_layers.get_mut(&lid)
                                                && let Some(item) = items.get_mut(i_idx)
                                            {
                                                toggle_node_smooth(item, n_idx);
                                            }
                                            self.pen_tool.selected_node_idx = Some(n_idx);
                                            self.rerender_vector_layer(
                                                doc,
                                                lid,
                                                Some(before),
                                                Some("Toggle Smooth Node"),
                                            );
                                        }
                                    } else if resp.drag_started() {
                                        self.pen_tool.node_menu = None;
                                        let mut hit = PenNodeDragTarget::None;
                                        if let Some(i_idx) = active_item_idx
                                            && let Some(item) = self
                                                .vector_layers
                                                .get(&lid)
                                                .and_then(|v| v.get(i_idx))
                                        {
                                            hit = hit_test_vector_node_or_handle(
                                                &tf, item, pointer, 9.0,
                                            );
                                            if hit != PenNodeDragTarget::None {
                                                self.pen_tool.selected_item_idx = Some(i_idx);
                                            }
                                        }
                                        if hit == PenNodeDragTarget::None
                                            && let Some(items) = self.vector_layers.get(&lid)
                                            && let Some(new_i) =
                                                hit_test_vector_item(&tf, items, pointer, 9.0)
                                        {
                                            self.pen_tool.selected_item_idx = Some(new_i);
                                            if let Some(item) = items.get(new_i) {
                                                hit = hit_test_vector_node_or_handle(
                                                    &tf, item, pointer, 9.0,
                                                );
                                            }
                                        }
                                        if hit != PenNodeDragTarget::None {
                                            self.pen_tool.drag_before_pixels =
                                                Some(self.snapshot_layer_pixels(doc, lid));
                                            self.pen_tool.drag_target = hit;
                                            let sel_n = match hit {
                                                PenNodeDragTarget::Anchor(n)
                                                | PenNodeDragTarget::HandleIn(n)
                                                | PenNodeDragTarget::HandleOut(n) => Some(n),
                                                PenNodeDragTarget::None => None,
                                            };
                                            self.pen_tool.selected_node_idx = sel_n;
                                        }
                                    } else if resp.dragged()
                                        && self.pen_tool.drag_target != PenNodeDragTarget::None
                                    {
                                        if let Some(i_idx) = active_item_idx
                                            && let Some(items) = self.vector_layers.get_mut(&lid)
                                            && let Some(item) = items.get_mut(i_idx)
                                        {
                                            move_vector_node_or_handle(
                                                item,
                                                self.pen_tool.drag_target,
                                                [doc_pt.x, doc_pt.y],
                                                alt_down,
                                            );
                                        }
                                        self.rerender_vector_layer(doc, lid, None, None);
                                    } else if resp.clicked() {
                                        self.pen_tool.node_menu = None;
                                        if let Some(i_idx) = active_item_idx
                                            && let Some(item) = self
                                                .vector_layers
                                                .get(&lid)
                                                .and_then(|v| v.get(i_idx))
                                            && let PenNodeDragTarget::Anchor(n_idx) =
                                                hit_test_vector_node_or_handle(
                                                    &tf, item, pointer, 9.0,
                                                )
                                        {
                                            self.pen_tool.selected_item_idx = Some(i_idx);
                                            self.pen_tool.selected_node_idx = Some(n_idx);
                                        } else if let Some(items) = self.vector_layers.get(&lid)
                                            && let Some(new_i) =
                                                hit_test_vector_item(&tf, items, pointer, 9.0)
                                        {
                                            self.pen_tool.selected_item_idx = Some(new_i);
                                            self.pen_tool.selected_node_idx = None;
                                        }
                                    }
                                } else if (resp.clicked() || resp.drag_started())
                                    && let Err(reason) = edit_res
                                {
                                    self.status_notice =
                                        Some(block_reason_message(s, reason).to_owned());
                                }
                            }
                        },
                        _ => {}
                    }
                }
            }
        }
        if resp.drag_stopped() {
            self.brush_resize_anchor = None;
            self.eyedropper_tool.cached_composite = None;
            self.eyedropper_tool.active_sample = None;
            self.pen_tool.dragging_new_node = false;
            if self.pen_tool.drag_target != PenNodeDragTarget::None {
                self.pen_tool.drag_target = PenNodeDragTarget::None;
                if let Some(before) = self.pen_tool.drag_before_pixels.take()
                    && let Ok(lid) = self.check_vector_edit_target(doc)
                {
                    self.rerender_vector_layer(doc, lid, Some(before), Some("Edit Vector Node"));
                }
            }
            if let (Some(start), Some(end)) = (
                self.gradient_tool.drag_start.take(),
                self.gradient_tool.drag_end.take(),
            ) && (end[0] - start[0]).hypot(end[1] - start[1]) >= 0.5
            {
                let params = self.gradient_tool.to_gradient_params(start, end, 1.0);
                if state.quick_mask {
                    let before = self
                        .selections_by_doc
                        .get(&doc.id)
                        .map(|m| m.raw_mask().to_vec());
                    let sel = self
                        .selections_by_doc
                        .entry(doc.id)
                        .or_insert_with(|| SelectionMask::new_empty(doc.width, doc.height));
                    render_gradient_mask(sel, &params);
                    let after = Some(sel.raw_mask().to_vec());
                    self.invalidate_quick_mask_texture(doc.id);
                    self.push_selection_undo(
                        doc.id,
                        "Gradient Quick Mask",
                        doc.width,
                        doc.height,
                        before,
                        after,
                    );
                } else if can_paint_active {
                    let lid = doc.active_layer_id;
                    let alpha_locked = active_layer_opt.is_some_and(|l| l.alpha_locked);
                    let byte_len = (doc.width as usize) * (doc.height as usize) * 4;
                    let buf = &mut self
                        .layer_pixels
                        .entry(lid)
                        .or_insert_with(|| (doc.width, doc.height, vec![0u8; byte_len]))
                        .2;
                    let sel_ref = self.selections_by_doc.get(&doc.id);
                    if let Some(undo) = render_gradient_rgba(
                        doc.id,
                        lid,
                        buf,
                        doc.width,
                        doc.height,
                        sel_ref,
                        alpha_locked,
                        &params,
                    ) {
                        let dirty = undo.rect;
                        self.update_layer_texture_partial(lid, dirty);
                        self.push_pixel_undo("Gradient", undo);
                        self.dispatch(AppCommand::MarkDirty { id: doc.id });
                    }
                }
            }
            if self.shape_tool.drag_start.is_some() {
                let id = self.alloc_vector_item_id();
                let item_opt = self
                    .shape_tool
                    .build_item(id, state.fg_color, state.bg_color);
                self.shape_tool.drag_start = None;
                self.shape_tool.drag_end = None;
                if let Some(item) = item_opt {
                    let label = shape_kind_label(s, self.shape_tool.kind);
                    self.commit_vector_or_paint_item(doc, item, label, s);
                }
            }
            self.crop_tool.drag_handle = CropHandle::None;
            if let Some(ft) = self.free_transform.as_mut() {
                ft.drag_mode = TransformDragMode::None;
            }
            if let Some(md) = self.move_drag.take() {
                let doc_id = md.session.doc_id();
                let lid = md.session.layer_id();
                if let Some((_, _, buf)) = self.layer_pixels.get(&lid) {
                    let sel_ref = self.selections_by_doc.get(&doc_id);
                    let tx = md.session.commit_transaction("Move", buf, sel_ref);
                    if !tx.is_empty() {
                        self.push_history(tx);
                        self.dispatch(AppCommand::MarkDirty { id: doc_id });
                    }
                }
            }
            // Finalize live Quick Mask BrushMaskStrokeSession -> UndoDelta::SelectionPatch
            if let Some(sess) = self.active_mask_stroke.take() {
                let doc_id = sess.doc_id();
                if let Some(sel) = self.selections_by_doc.get_mut(&doc_id)
                    && let Some(delta) = sess.finish(sel)
                {
                    self.invalidate_quick_mask_texture(doc_id);
                    self.push_history(HistoryTransaction {
                        doc_id,
                        label: "Quick Mask Stroke".to_owned(),
                        deltas: vec![delta],
                    });
                }
            }
            // Finalize live BrushStrokeSession -> lightweight PixelPatchUndo
            if let Some(sess) = self.active_brush_session.take() {
                let lid = sess.layer_id();
                let doc_id = sess.doc_id();
                let (lx, ly) = sess.last_point();
                self.last_brush_end_pt = Some((doc_id, Pos2::new(lx, ly)));
                if let Some((_, _, buf)) = self.layer_pixels.get(&lid)
                    && let Some(undo) = sess.finish(buf)
                {
                    self.push_pixel_undo(
                        if is_eraser_active {
                            "Eraser Stroke"
                        } else {
                            "Brush Stroke"
                        },
                        undo,
                    );
                    self.dispatch(AppCommand::MarkDirty { id: doc_id });
                }
            }
            // Finalize Marquee (Rectangular or Elliptical) selection
            if let Some((_, a, b)) = self.marquee_drag.take()
                && let Some(pr) = PixelRect::from_clamped(
                    a.x.min(b.x).floor() as i32,
                    a.y.min(b.y).floor() as i32,
                    a.x.max(b.x).ceil() as i32,
                    a.y.max(b.y).ceil() as i32,
                    doc.width,
                    doc.height,
                )
            {
                let before = self
                    .selections_by_doc
                    .get(&doc.id)
                    .map(|m| m.raw_mask().to_vec());
                let sel = self
                    .selections_by_doc
                    .entry(doc.id)
                    .or_insert_with(|| SelectionMask::new_empty(doc.width, doc.height));
                let label = if self.marquee_ellipse_mode {
                    sel.apply_ellipse(pr, self.selection_anti_alias, self.marquee_drag_op);
                    "Elliptical Marquee Selection"
                } else {
                    sel.apply_rect(pr, self.marquee_drag_op);
                    "Marquee Selection"
                };
                if self.selection_feather_px > 0.1 {
                    sel.feather(self.selection_feather_px);
                }
                let after = Some(sel.raw_mask().to_vec());
                self.invalidate_quick_mask_texture(doc.id);
                self.push_selection_undo(doc.id, label, doc.width, doc.height, before, after);
            }
            // Finalize Freehand Lasso polygon selection
            if self.lasso_points.len() >= 3 {
                let pts: Vec<(f32, f32)> =
                    self.lasso_points.drain(..).map(|pt| (pt.x, pt.y)).collect();
                let before = self
                    .selections_by_doc
                    .get(&doc.id)
                    .map(|m| m.raw_mask().to_vec());
                let sel = self
                    .selections_by_doc
                    .entry(doc.id)
                    .or_insert_with(|| SelectionMask::new_empty(doc.width, doc.height));
                sel.apply_polygon_ex(&pts, self.selection_anti_alias, self.lasso_drag_op);
                if self.selection_feather_px > 0.1 {
                    sel.feather(self.selection_feather_px);
                }
                let after = Some(sel.raw_mask().to_vec());
                self.invalidate_quick_mask_texture(doc.id);
                self.push_selection_undo(
                    doc.id,
                    "Lasso Selection",
                    doc.width,
                    doc.height,
                    before,
                    after,
                );
            } else {
                self.lasso_points.clear();
            }
        }

        // 7. Render Document (upright or rotated) via CanvasViewTransform
        let painter = ui.painter_at(viewport_rect);
        let doc_bounds_rect = Rect::from_min_size(Pos2::ZERO, doc_size);
        let corners = tf.map_document_rect(doc_bounds_rect);
        let doc_screen_bb = tf.document_widget_bounds();

        if tf.axis_aligned() {
            comp_egui_kit::paint_alpha_checkerboard(&painter, doc_screen_bb, 10.0);
        }
        let [br, bg, bb, ba] = doc.background_rgba;
        let bg_fill = if ba > 0 {
            Color32::from_rgba_unmultiplied(br, bg, bb, ba)
        } else if !tf.axis_aligned() {
            Color32::from_rgb(204, 204, 204)
        } else {
            Color32::TRANSPARENT
        };
        paint_doc_quad(&painter, corners, bg_fill, Stroke::NONE);

        // Render loaded raster/ORA layer textures using Patchy display interpolation rule
        let tex_filter = display_texture_filter(view_zoom_pct, !tf.axis_aligned());
        let doc_painter = if tf.axis_aligned() {
            ui.painter_at(doc_screen_bb.intersect(viewport_rect))
        } else {
            ui.painter_at(viewport_rect)
        };
        for layer in doc.layers.iter().rev() {
            if !is_layer_effectively_visible(&doc.layers, layer)
                || layer.opacity_pct == 0
                || layer.kind.is_group()
                || layer.kind.is_mask()
            {
                continue;
            }
            if layer.kind == LayerNodeKind::Fill
                && let Some([fr, fg, fb, fa]) = layer.fill_rgba
            {
                let eff_a = ((fa as f32 / 255.0) * (layer.opacity_pct as f32 / 100.0) * 255.0)
                    .round()
                    .clamp(0.0, 255.0) as u8;
                paint_doc_quad(
                    &doc_painter,
                    corners,
                    Color32::from_rgba_unmultiplied(fr, fg, fb, eff_a),
                    Stroke::NONE,
                );
                continue;
            }
            let pixel_src_id = if layer.kind == LayerNodeKind::Clone {
                layer.clone_source_id.unwrap_or(layer.id)
            } else {
                layer.id
            };
            if let Some((w, h, rgba)) = self.layer_pixels.get(&pixel_src_id) {
                let tex = self.layer_textures.entry(pixel_src_id).or_insert_with(|| {
                    let img = ColorImage::from_rgba_unmultiplied([*w as usize, *h as usize], rgba);
                    ctx.load_texture(
                        format!("layer-tex-{pixel_src_id}"),
                        img,
                        TextureOptions {
                            magnification: tex_filter,
                            minification: egui::TextureFilter::Linear,
                            ..Default::default()
                        },
                    )
                });
                let alpha = ((layer.opacity_pct as f32 / 100.0) * 255.0).round() as u8;
                let tint = Color32::from_rgba_unmultiplied(255, 255, 255, alpha);
                let mut mesh = egui::Mesh::with_texture(tex.id());
                let uvs = [
                    Pos2::new(0.0, 0.0),
                    Pos2::new(1.0, 0.0),
                    Pos2::new(1.0, 1.0),
                    Pos2::new(0.0, 1.0),
                ];
                for (c, uv) in corners.iter().zip(uvs.iter()) {
                    mesh.vertices.push(egui::epaint::Vertex {
                        pos: *c,
                        uv: *uv,
                        color: tint,
                    });
                }
                mesh.add_triangle(0, 1, 2);
                mesh.add_triangle(0, 2, 3);
                doc_painter.add(egui::Shape::mesh(mesh));
            }
        }

        // Quick Mask translucent red overlay (masked-out pixels shown in red tint)
        if state.quick_mask {
            let doc_id = doc.id;
            let dw = doc.width as usize;
            let dh = doc.height as usize;
            let sel_opt = self.selections_by_doc.get(&doc_id);
            let qm_tex = self.quick_mask_textures.entry(doc_id).or_insert_with(|| {
                let mut rgba = vec![0u8; dw * dh * 4];
                if let Some(sel) = sel_opt
                    && sel.width() == doc.width
                    && sel.height() == doc.height
                {
                    let raw = sel.raw_mask();
                    for (i, &m) in raw.iter().enumerate() {
                        let alpha = (((255u16 - m as u16) * 110) / 255) as u8;
                        let off = i * 4;
                        rgba[off] = 220;
                        rgba[off + 1] = 40;
                        rgba[off + 2] = 40;
                        rgba[off + 3] = alpha;
                    }
                } else {
                    for chunk in rgba.as_chunks_mut::<4>().0 {
                        *chunk = [220, 40, 40, 110];
                    }
                }
                let img = ColorImage::from_rgba_unmultiplied([dw, dh], &rgba);
                ctx.load_texture(
                    format!("quick-mask-tex-{doc_id}"),
                    img,
                    TextureOptions {
                        magnification: tex_filter,
                        minification: egui::TextureFilter::Linear,
                        ..Default::default()
                    },
                )
            });
            let mut mesh = egui::Mesh::with_texture(qm_tex.id());
            let uvs = [
                Pos2::new(0.0, 0.0),
                Pos2::new(1.0, 0.0),
                Pos2::new(1.0, 1.0),
                Pos2::new(0.0, 1.0),
            ];
            for (c, uv) in corners.iter().zip(uvs.iter()) {
                mesh.vertices.push(egui::epaint::Vertex {
                    pos: *c,
                    uv: *uv,
                    color: Color32::WHITE,
                });
            }
            mesh.add_triangle(0, 1, 2);
            mesh.add_triangle(0, 2, 3);
            doc_painter.add(egui::Shape::mesh(mesh));
        }

        // 8. Extras overlays (Grid, Guides, Pixel Grid >= 600%)
        if state.show_extras {
            if state.show_grid {
                let grid_stroke =
                    Stroke::new(1.0, Color32::from_rgba_unmultiplied(128, 128, 128, 70));
                let step = 64.0_f32;
                let mut gx = step;
                while gx < doc_size.x {
                    doc_painter.line_segment(
                        [
                            tf.map_to_widget(Pos2::new(gx, 0.0)),
                            tf.map_to_widget(Pos2::new(gx, doc_size.y)),
                        ],
                        grid_stroke,
                    );
                    gx += step;
                }
                let mut gy = step;
                while gy < doc_size.y {
                    doc_painter.line_segment(
                        [
                            tf.map_to_widget(Pos2::new(0.0, gy)),
                            tf.map_to_widget(Pos2::new(doc_size.x, gy)),
                        ],
                        grid_stroke,
                    );
                    gy += step;
                }
            }

            if state.show_guides {
                let guide_stroke =
                    Stroke::new(1.0, Color32::from_rgba_unmultiplied(59, 130, 246, 115));
                doc_painter.line_segment(
                    [
                        tf.map_to_widget(Pos2::new(doc_size.x * 0.5, 0.0)),
                        tf.map_to_widget(Pos2::new(doc_size.x * 0.5, doc_size.y)),
                    ],
                    guide_stroke,
                );
                doc_painter.line_segment(
                    [
                        tf.map_to_widget(Pos2::new(0.0, doc_size.y * 0.5)),
                        tf.map_to_widget(Pos2::new(doc_size.x, doc_size.y * 0.5)),
                    ],
                    guide_stroke,
                );
            }

            if state.show_pixel_grid {
                paint_pixel_grid(&doc_painter, viewport_rect, &tf, view_zoom_pct);
            }
        }

        // Document border
        paint_doc_quad(
            &painter,
            corners,
            Color32::TRANSPARENT,
            Stroke::new(1.0, p.border_strong),
        );

        // Zoom Marquee preview (when Scrubby Zoom is OFF)
        if zoom_mode
            && !state.zoom_scrubby
            && !(state.zoom_tool_zooms_out ^ alt_down)
            && let (Some(a), Some(b)) = (self.zoom_drag_start, self.zoom_drag_current)
            && ((b.x - a.x).abs() + (b.y - a.y).abs()) >= ZOOM_CLICK_SLOP_PX
        {
            let mr = Rect::from_two_pos(a, b);
            painter.rect_filled(
                mr,
                CornerRadius::ZERO,
                Color32::from_rgba_unmultiplied(p.accent.r(), p.accent.g(), p.accent.b(), 32),
            );
            painter.rect_stroke(
                mr,
                CornerRadius::ZERO,
                Stroke::new(1.0, p.accent),
                StrokeKind::Inside,
            );
        }

        // Animated Marching Ants for active SelectionMask
        if self.show_selection_edges
            && let Some(sel) = self.selections_by_doc.get(&doc.id)
            && !sel.is_empty()
        {
            let segs: Vec<(i32, i32, i32, i32)> = sel
                .contour_edges()
                .iter()
                .map(|c| (c.x0, c.y0, c.x1, c.y1))
                .collect();
            let t = ctx.input(|i| i.time);
            paint_selection_marching_ants(&painter, &tf, &segs, t);
            ctx.request_repaint_after(std::time::Duration::from_millis(60));
        }

        // Live Marquee (Rect / Ellipse) & Lasso (Freehand / Polygonal) previews
        if let Some((_, a, b)) = self.marquee_drag {
            if self.marquee_ellipse_mode {
                paint_ellipse_preview(&painter, &tf, a, b);
            } else {
                let mr = Rect::from_two_pos(tf.map_to_widget(a), tf.map_to_widget(b));
                painter.rect_stroke(
                    mr,
                    CornerRadius::ZERO,
                    Stroke::new(1.5, Color32::BLACK),
                    StrokeKind::Outside,
                );
                painter.rect_stroke(
                    mr,
                    CornerRadius::ZERO,
                    Stroke::new(1.0, Color32::WHITE),
                    StrokeKind::Inside,
                );
            }
        }
        if self.lasso_points.len() >= 2 {
            let pts: Vec<Pos2> = self
                .lasso_points
                .iter()
                .map(|&pt| tf.map_to_widget(pt))
                .collect();
            painter.add(egui::Shape::line(
                pts.clone(),
                Stroke::new(2.0, Color32::BLACK),
            ));
            painter.add(egui::Shape::line(pts, Stroke::new(1.0, Color32::WHITE)));
        }
        if state.active_tool == ToolId::Lasso
            && self.lasso_polygonal_mode
            && !self.polygonal_lasso_points.is_empty()
        {
            paint_polygonal_lasso_preview(
                &painter,
                &tf,
                &self.polygonal_lasso_points,
                self.cursor_canvas_pos,
                p.accent,
            );
        }

        // Crop Tool overlay (`C`, `ToolId::Crop`)
        if state.active_tool == ToolId::Crop
            && self.crop_tool.doc_id == Some(doc.id)
            && let Some(r) = self.crop_tool.rect
        {
            let doc_screen_rect = Rect::from_two_pos(corners[0], corners[2]);
            let crop_screen_rect = Rect::from_two_pos(
                tf.map_to_widget(Pos2::new(r.x0 as f32, r.y0 as f32)),
                tf.map_to_widget(Pos2::new(r.x1 as f32, r.y1 as f32)),
            );
            paint_crop_overlay(&painter, doc_screen_rect, crop_screen_rect);
        }

        // Free Transform overlay (`Ctrl+T`)
        if let Some(ft) = self.free_transform.as_ref()
            && ft.session.doc_id() == doc.id
        {
            let base = ft.session.base_rect();
            let doc_corners = ft
                .session
                .transform
                .corners(base.width() as f32, base.height() as f32);
            let screen_corners = doc_corners.map(|[x, y]| tf.map_to_widget(Pos2::new(x, y)));
            let screen_center = tf.map_to_widget(Pos2::new(
                ft.session.transform.center_x,
                ft.session.transform.center_y,
            ));
            paint_transform_overlay(&painter, screen_corners, screen_center);
        }

        // Canvas Size / Image Size Live Preview overlays (non-destructive)
        if let Some(dlg) = self.active_canvas_size_dialog.as_ref()
            && dlg.doc_id == doc.id
            && dlg.live_preview
        {
            let [dst_w, dst_h] = dlg.binding.pixel_size();
            let (ax, ay) = dlg.anchor.factors();
            let (ox, oy) = canvas_anchor_offset(doc.width, doc.height, dst_w, dst_h, ax, ay);
            paint_canvas_size_preview(&painter, &tf, dst_w, dst_h, ox, oy, dlg.target_bg_rgba());
        }
        if let Some(dlg) = self.active_image_size_dialog.as_ref()
            && dlg.doc_id == doc.id
            && dlg.live_preview
        {
            let [dst_w, dst_h] = dlg.binding.pixel_size();
            paint_image_size_preview(
                &painter,
                &tf,
                doc.width,
                doc.height,
                dst_w,
                dst_h,
                dlg.mode,
                dlg.target_bg_rgba(),
            );
        }

        // Shift+Click straight-line preview when holding Shift with Brush/Eraser
        if is_paint_tool
            && shift_down
            && !ctrl_down
            && !nav_chord
            && brush_resize_preview.is_none()
            && resp.hovered()
            && let (Some(pointer), Some((prev_doc_id, prev_pt))) =
                (hover_screen_pt, self.last_brush_end_pt)
            && prev_doc_id == doc.id
        {
            let a = tf.map_to_widget(prev_pt);
            painter.line_segment(
                [a, pointer],
                Stroke::new(2.0, Color32::from_rgba_unmultiplied(0, 0, 0, 140)),
            );
            painter.line_segment(
                [a, pointer],
                Stroke::new(1.0, Color32::from_rgba_unmultiplied(255, 255, 255, 200)),
            );
        }

        // Live Footprint Brush Cursor Outline (round / ellipse / square + center +)
        if is_paint_tool
            && !nav_chord
            && can_paint_active
            && brush_resize_preview.is_none()
            && resp.hovered()
            && let Some(pointer) = hover_screen_pt
        {
            paint_brush_cursor_outline(
                &painter,
                pointer,
                state.brush_size as f32,
                tf.zoom() as f32,
                state.brush_tip_shape == BrushTipShape::Square,
                state.brush_roundness_pct,
                state.brush_angle_deg as f32,
                view_angle_deg as f32,
                is_eraser_active,
            );
        }

        // Compass HUD while dragging Rotate View
        if self.rotate_drag_active {
            paint_compass_hud(&painter, viewport_rect, view_angle_deg, p);
        }

        // Gradient Tool drag vector line preview
        if let (Some(start), Some(end)) =
            (self.gradient_tool.drag_start, self.gradient_tool.drag_end)
        {
            paint_gradient_drag_preview(&painter, &tf, start, end);
        }

        // Shape Tool live vector preview polyline
        if self.shape_tool.drag_start.is_some()
            && let Some(preview_item) =
                self.shape_tool
                    .build_item(0, state.fg_color, state.bg_color)
        {
            paint_vector_item_preview(&painter, &tf, &preview_item, p.accent);
        }

        // Pen Tool live draft curve or Vector Node Edit overlay
        if state.active_tool == ToolId::Pen {
            match self.pen_tool.mode {
                PenToolMode::DrawCurve => {
                    if !self.pen_tool.draft_nodes.is_empty() {
                        paint_pen_draft_overlay(
                            &painter,
                            &tf,
                            &self.pen_tool.draft_nodes,
                            self.cursor_canvas_pos,
                            p.accent,
                        );
                    }
                }
                PenToolMode::EditNodes => {
                    if let Ok(lid) = self.check_vector_edit_target(doc)
                        && let Some(items) = self.vector_layers.get(&lid)
                    {
                        paint_vector_edit_overlay(
                            &painter,
                            &tf,
                            items,
                            self.pen_tool.selected_item_idx,
                            self.pen_tool.selected_node_idx,
                            p.accent,
                        );
                    }
                }
            }
        }

        // Right-click context menu for Vector Node Edit (Split Segment / Delete Node)
        if let Some((menu_item_idx, menu_node_idx, menu_pos)) = self.pen_tool.node_menu {
            let mut close_menu = false;
            let mut do_split = false;
            let mut do_delete = false;
            let can_delete = self
                .check_vector_edit_target(doc)
                .ok()
                .and_then(|lid| self.vector_layers.get(&lid))
                .and_then(|items| items.get(menu_item_idx))
                .is_some_and(|it| it.nodes.len() > 2);
            egui::Area::new(ui.scope_id().with("pen_node_ctx_menu"))
                .fixed_pos(menu_pos)
                .order(egui::Order::Foreground)
                .show(&ctx, |ui| {
                    Frame::popup(ui.style()).show(ui, |ui| {
                        ui.set_width(148.0);
                        ui.spacing_mut().item_spacing = Vec2::ZERO;
                        if sharp_menu_item(ui, "Split Segment", None) {
                            do_split = true;
                            close_menu = true;
                        }
                        ui.add_enabled_ui(can_delete, |ui| {
                            if sharp_menu_item(ui, "Delete Node", Some("Del")) {
                                do_delete = true;
                                close_menu = true;
                            }
                        });
                    });
                });
            if (do_split || do_delete)
                && let Ok(lid) = self.check_vector_edit_target(doc)
            {
                let before = self.snapshot_layer_pixels(doc, lid);
                if do_split {
                    if let Some(items) = self.vector_layers.get_mut(&lid)
                        && let Some(item) = items.get_mut(menu_item_idx)
                    {
                        split_segment_at_midpoint(item, menu_node_idx);
                    }
                    self.rerender_vector_layer(
                        doc,
                        lid,
                        Some(before),
                        Some("Split Vector Segment"),
                    );
                } else if do_delete && can_delete {
                    if let Some(items) = self.vector_layers.get_mut(&lid)
                        && let Some(item) = items.get_mut(menu_item_idx)
                        && menu_node_idx < item.nodes.len()
                    {
                        item.nodes.remove(menu_node_idx);
                        let next_sel = menu_node_idx.min(item.nodes.len().saturating_sub(1));
                        self.pen_tool.selected_node_idx = Some(next_sel);
                    }
                    self.rerender_vector_layer(doc, lid, Some(before), Some("Delete Vector Node"));
                }
            }
            if close_menu {
                self.pen_tool.node_menu = None;
            }
        }

        // Krita Quick Color Sampler / Eyedropper live comparison ring HUD
        if let Some((center, sampled_rgb)) = self.eyedropper_tool.active_sample {
            paint_eyedropper_ring(&painter, center, sampled_rgb, state.fg_color);
        }

        // Krita Shift+Drag live brush size HUD
        if let Some((center, radius, size_doc_px)) = brush_resize_preview {
            paint_brush_size_hud(&painter, center, radius, size_doc_px);
        }

        // Dynamic Rulers with live cursor highlight
        if state.show_rulers {
            paint_dynamic_rulers(
                ui.painter(),
                avail,
                ruler_top_h,
                ruler_left_w,
                &tf,
                self.cursor_canvas_pos,
                p,
            );
        }
    }

    fn render_preferences_dialog(&mut self, ctx: &Context, s: &Strings) {
        if !self.pref_open {
            return;
        }
        let spec = SharpDialogSpec {
            id: "preferences_dialog",
            title: s.pref_title,
            ok_label: s.dialog_ok,
            cancel_label: s.dialog_cancel,
            reset_label: Some(s.dialog_reset),
            live_preview_label: Some(s.dialog_live_preview),
            dim_backdrop: true,
        };

        let mut tab = self.pref_tab;
        let mut draft = self.pref_draft.clone();
        let mut live_preview = self.pref_live_preview;

        let outcome = sharp_modal_dialog(
            ctx,
            &mut self.pref_dialog_state,
            &spec,
            Some(&mut live_preview),
            |ui| {
                // Tab Switcher
                let prev_tab = tab;
                sharp_segmented_control(
                    ui,
                    &mut tab,
                    &[
                        (PrefTab::Appearance, s.pref_tab_appearance),
                        (PrefTab::Workspace, s.pref_tab_workspace),
                    ],
                    26.0,
                );
                if tab != prev_tab {
                    // Caller triggers height auto-fit after closure
                }
                ui.add_space(10.0);

                match tab {
                    PrefTab::Appearance => {
                        setting_row(ui, s.pref_theme, |ui| {
                            sharp_segmented_control(
                                ui,
                                &mut draft.theme,
                                &[
                                    (ThemePref::System, s.theme_system),
                                    (ThemePref::Dark, s.theme_dark),
                                    (ThemePref::Light, s.theme_light),
                                ],
                                24.0,
                            );
                        });
                        ui.add_space(6.0);

                        setting_row(ui, s.pref_language, |ui| {
                            sharp_segmented_control(
                                ui,
                                &mut draft.locale,
                                &[
                                    (Locale::En, Locale::En.native_label()),
                                    (Locale::Vi, Locale::Vi.native_label()),
                                ],
                                24.0,
                            );
                        });
                        ui.add_space(6.0);

                        setting_row(ui, s.pref_font, |ui| {
                            let w = ui.available_width();
                            sharp_dropdown(
                                ui,
                                "pref_font_dropdown",
                                &mut draft.font,
                                &[
                                    (FontPreset::NotoSans, FontPreset::NotoSans.label()),
                                    (FontPreset::Roboto, FontPreset::Roboto.label()),
                                    (
                                        FontPreset::RobotoCondensed,
                                        FontPreset::RobotoCondensed.label(),
                                    ),
                                    (FontPreset::NotoSerif, FontPreset::NotoSerif.label()),
                                    (
                                        FontPreset::NotoSerifDisplay,
                                        FontPreset::NotoSerifDisplay.label(),
                                    ),
                                    (
                                        FontPreset::LiberationSerif,
                                        FontPreset::LiberationSerif.label(),
                                    ),
                                    (FontPreset::NotoSansMono, FontPreset::NotoSansMono.label()),
                                ],
                                w,
                            );
                        });
                        ui.add_space(6.0);

                        setting_row(ui, s.pref_ui_scale, |ui| {
                            if let Some(pct) = &mut draft.ui_scale_pct {
                                let mut v = *pct as f32;
                                if sharp_scrubber(ui, "", &mut v, 75.0..=200.0, "%", 110.0) {
                                    *pct = v.round() as u16;
                                }
                                ui.add_space(8.0);
                            }
                            let mut use_system = draft.ui_scale_pct.is_none();
                            if sharp_checkbox(ui, &mut use_system, s.pref_ui_scale_system).changed()
                            {
                                draft.ui_scale_pct = if use_system { None } else { Some(100) };
                            }
                        });
                        ui.add_space(6.0);

                        setting_row(ui, s.pref_font_scale, |ui| {
                            let w = ui.available_width();
                            let mut v = draft.font_scale_pct as f32;
                            if sharp_scrubber(ui, "", &mut v, 80.0..=150.0, "%", w) {
                                draft.font_scale_pct = v.round() as u16;
                            }
                        });
                        ui.add_space(6.0);

                        setting_row(ui, s.pref_anti_aliasing, |ui| {
                            sharp_segmented_control(
                                ui,
                                &mut draft.anti_aliasing,
                                &[
                                    (AntiAliasingPref::Off, s.pref_aa_off),
                                    (AntiAliasingPref::Smooth, s.pref_aa_smooth),
                                    (AntiAliasingPref::HighQuality, s.pref_aa_hq),
                                ],
                                24.0,
                            );
                        });
                        ui.add_space(8.0);
                        ui.label(
                            egui::RichText::new(s.pref_platform_hint)
                                .color(sharp_palette(ui.ctx()).text_muted),
                        );
                    }
                    PrefTab::Workspace => {
                        setting_row(ui, s.pref_tool_rail_cols, |ui| {
                            sharp_segmented_control(
                                ui,
                                &mut draft.tool_rail_two_columns,
                                &[(false, s.pref_one_col), (true, s.pref_two_cols)],
                                24.0,
                            );
                        });
                        ui.add_space(6.0);

                        setting_row(ui, s.pref_show_panel_titles, |ui| {
                            sharp_checkbox(ui, &mut draft.show_panel_titles, "");
                        });
                    }
                }
            },
        );

        if tab != self.pref_tab {
            self.pref_tab = tab;
            self.pref_dialog_state.request_auto_fit();
        }
        self.pref_draft = draft;
        self.pref_live_preview = live_preview;

        if outcome.reset {
            self.pref_draft = PreferencesState::default();
        } else if outcome.ok {
            self.pref_draft.live_preview_default = self.pref_live_preview;
            self.dispatch(AppCommand::UpdatePreferences {
                preferences: self.pref_draft.clone(),
            });
            self.pref_open = false;
        } else if outcome.cancel {
            self.pref_open = false;
        }
    }

    fn render_new_document_dialog(&mut self, ctx: &Context, s: &Strings) {
        if !self.new_doc_open {
            return;
        }
        let outcome = show_new_document_dialog(
            ctx,
            &mut self.new_doc_state,
            &mut self.new_doc_persistence,
            s,
        );
        if outcome.persistence_dirty {
            save_new_doc_persistence(&self.host.paths.config_dir, &self.new_doc_persistence);
        }
        if let Some(draft) = outcome.create {
            self.dispatch_new_document_draft(&draft);
            self.new_doc_open = false;
        } else if outcome.cancel {
            self.new_doc_open = false;
        }
    }

    fn render_color_picker_dialog(&mut self, ctx: &Context, s: &Strings) {
        if let Some(pick) = self.screen_color_pick.poll()
            && let Some(rgb) = pick.rgb
        {
            if let Some(custom_target) = self.custom_color_target {
                self.color_picker_state.set_rgb(rgb);
                match custom_target {
                    SizeDialogColorTarget::CanvasSize => {
                        if let Some(dlg) = self.active_canvas_size_dialog.as_mut() {
                            dlg.custom_rgb = rgb;
                        }
                    }
                    SizeDialogColorTarget::ImageSize => {
                        if let Some(dlg) = self.active_image_size_dialog.as_mut() {
                            dlg.custom_rgb = rgb;
                        }
                    }
                }
            } else if pick.for_background {
                self.dispatch(AppCommand::SetBackgroundColor { rgb });
            } else {
                self.color_picker_state.set_rgb(rgb);
                match self.color_picker_target {
                    ColorPickTarget::Foreground => {
                        self.dispatch(AppCommand::SetForegroundColor { rgb });
                    }
                    ColorPickTarget::Background => {
                        self.dispatch(AppCommand::SetBackgroundColor { rgb });
                    }
                }
            }
        }

        if !self.color_picker_open {
            self.custom_color_target = None;
            return;
        }
        let title = if self.custom_color_target.is_some() {
            s.size_background
        } else {
            match self.color_picker_target {
                ColorPickTarget::Foreground => s.picker_fg_title,
                ColorPickTarget::Background => s.picker_bg_title,
            }
        };
        let mut open = self.color_picker_open;
        let out = show_color_picker_dialog(
            ctx,
            &mut open,
            title,
            &mut self.color_picker_state,
            &self.custom_swatches,
            s,
        );
        self.color_picker_open = open;

        if out.pick_screen_color && !self.screen_color_pick.is_busy() {
            self.screen_color_pick.trigger(ctx, out.pick_screen_for_bg);
        }

        if let Some(custom_target) = self.custom_color_target {
            let apply_custom = |this: &mut Self, rgb: [u8; 3]| match custom_target {
                SizeDialogColorTarget::CanvasSize => {
                    if let Some(dlg) = this.active_canvas_size_dialog.as_mut() {
                        dlg.custom_rgb = rgb;
                    }
                }
                SizeDialogColorTarget::ImageSize => {
                    if let Some(dlg) = this.active_image_size_dialog.as_mut() {
                        dlg.custom_rgb = rgb;
                    }
                }
            };
            if out.cancelled {
                let init = self.color_picker_state.initial_rgb;
                apply_custom(self, init);
                self.custom_color_target = None;
            } else if let Some(rgb) = out.accepted {
                apply_custom(self, rgb);
                self.custom_color_target = None;
            } else if let Some(rgb) = out.live_rgb {
                apply_custom(self, rgb);
            }
            if !self.color_picker_open {
                self.custom_color_target = None;
            }
            return;
        }

        let apply_target = |this: &Self, rgb: [u8; 3]| match this.color_picker_target {
            ColorPickTarget::Foreground => this.dispatch(AppCommand::SetForegroundColor { rgb }),
            ColorPickTarget::Background => this.dispatch(AppCommand::SetBackgroundColor { rgb }),
        };

        if let Some(bg) = out.background_pick {
            self.dispatch(AppCommand::SetBackgroundColor { rgb: bg });
        }
        if out.cancelled {
            apply_target(self, self.color_picker_state.initial_rgb);
        } else if let Some(rgb) = out.accepted.or(out.live_rgb) {
            apply_target(self, rgb);
        }
    }

    fn render_about_dialog(&mut self, ctx: &Context, s: &Strings) {
        if !self.about_open {
            return;
        }
        let spec = SharpDialogSpec {
            id: "about_dialog",
            title: s.about,
            ok_label: s.dialog_ok,
            cancel_label: s.dialog_cancel,
            reset_label: None,
            live_preview_label: None,
            dim_backdrop: true,
        };
        let out = sharp_modal_dialog(ctx, &mut self.about_dialog_state, &spec, None, |ui| {
            ui.label(egui::RichText::new("Photon Painter").size(18.0));
            ui.add_space(4.0);
            ui.label(format!("Version {}", env!("CARGO_PKG_VERSION")));
            ui.add_space(6.0);
            ui.label(s.home_tagline);
            ui.add_space(6.0);
            ui.label(
                "Built on Photon Framework (Rust / egui / OpenGL glow) with Rhai Code Mode MCP.",
            );
        });
        if out.ok || out.cancel {
            self.about_open = false;
        }
    }
}

impl eframe::App for PainterGuiApp {
    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        if *self.host.quit_rx.borrow() {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            return;
        }

        let state = self.host.core.latest_snapshot();
        self.poll_io_dialogs_and_drops(ui, &state);

        // Live preview applies draft immediately while Preferences is open and live_preview is ON
        let active_prefs = if self.pref_open && self.pref_live_preview {
            self.pref_draft.clone()
        } else {
            state.preferences.clone()
        };

        // 1. Unified GNOME / KDE / Windows anti-double-scale DPI + UI/Font Scale
        let ui_scale_pct = active_prefs.ui_scale_pct.unwrap_or(100);
        let font_scale_pct = active_prefs.font_scale_pct;
        let scale_state = self.dpi.sync(&ctx, ui_scale_pct, font_scale_pct);
        let desktop_label = format!("{:?}", scale_state.desktop);
        let effective_scale = scale_state.effective_pixels_per_point;
        let effective_font_scale = scale_state.effective_font_scale;

        // 2. Single-active embedded font (zero OS font scan)
        let font_family = self.fonts.sync(&ctx, map_font(active_prefs.font));

        // 3. Sharp 0-corner-radius Studio Theme (System / Dark / Light)
        self.theme.sync(
            &ctx,
            map_theme(active_prefs.theme),
            effective_font_scale,
            &font_family,
            map_aa(active_prefs.anti_aliasing),
        );

        let strings = Strings::for_locale(map_locale(active_prefs.locale));
        self.handle_shortcuts(&ctx, &state, &strings);

        // 4. Render 7-Zone Patchy-style Seamless Layout
        let state = self.host.core.latest_snapshot();
        self.render_menubar(ui, &state, &strings);
        self.render_toolbar(ui, &state, &strings);
        let state = self.host.core.latest_snapshot();
        self.render_status_bar(ui, &state, &strings, &desktop_label, effective_scale);
        self.render_tool_rail(ui, &state, &active_prefs, &strings);
        self.render_right_sidebar(ui, &state, &active_prefs, &strings);
        self.render_central_area(ui, &state, &strings);

        // 5. Modal Dialogs
        self.render_active_filter_dialog(&ctx, &state, &strings);
        self.render_canvas_size_dialog(&ctx, &state, &strings);
        self.render_image_size_dialog(&ctx, &state, &strings);
        self.render_selection_modify_dialog(&ctx, &state, &strings);
        self.render_new_document_dialog(&ctx, &strings);
        self.render_color_picker_dialog(&ctx, &strings);
        self.render_preferences_dialog(&ctx, &strings);
        self.render_about_dialog(&ctx, &strings);

        self.host.milestones.mark_gui_frame_ready();
    }
}

fn parse_hex_rgb(input: &str) -> Option<[u8; 3]> {
    let s = input.trim().trim_start_matches('#');
    if s.len() != 6 {
        return None;
    }
    let r = u8::from_str_radix(&s[0..2], 16).ok()?;
    let g = u8::from_str_radix(&s[2..4], 16).ok()?;
    let b = u8::from_str_radix(&s[4..6], 16).ok()?;
    Some([r, g, b])
}

fn map_theme(t: ThemePref) -> ThemeMode {
    match t {
        ThemePref::System => ThemeMode::System,
        ThemePref::Dark => ThemeMode::Dark,
        ThemePref::Light => ThemeMode::Light,
    }
}

fn map_font(f: FontPreset) -> EmbeddedFont {
    match f {
        FontPreset::NotoSans => EmbeddedFont::NotoSans,
        FontPreset::Roboto => EmbeddedFont::Roboto,
        FontPreset::RobotoCondensed => EmbeddedFont::RobotoCondensed,
        FontPreset::NotoSerif => EmbeddedFont::NotoSerif,
        FontPreset::NotoSerifDisplay => EmbeddedFont::NotoSerifDisplay,
        FontPreset::LiberationSerif => EmbeddedFont::LiberationSerif,
        FontPreset::NotoSansMono => EmbeddedFont::NotoSansMono,
    }
}

fn map_locale(l: Locale) -> UiLocale {
    match l {
        Locale::En => UiLocale::En,
        Locale::Vi => UiLocale::Vi,
    }
}

fn map_aa(a: AntiAliasingPref) -> AntiAliasingMode {
    match a {
        AntiAliasingPref::Off => AntiAliasingMode::Off,
        AntiAliasingPref::Smooth => AntiAliasingMode::Smooth,
        AntiAliasingPref::HighQuality => AntiAliasingMode::HighQuality,
    }
}

fn map_tool_icon(tool: ToolId) -> PainterIcon {
    match tool {
        ToolId::Move => PainterIcon::Move,
        ToolId::MarqueeRect => PainterIcon::MarqueeRect,
        ToolId::Lasso => PainterIcon::Lasso,
        ToolId::MagicWand => PainterIcon::MagicWand,
        ToolId::Crop => PainterIcon::Crop,
        ToolId::Eyedropper => PainterIcon::Eyedropper,
        ToolId::Brush => PainterIcon::Brush,
        ToolId::Eraser => PainterIcon::Eraser,
        ToolId::Fill => PainterIcon::FillBucket,
        ToolId::Gradient => PainterIcon::Gradient,
        ToolId::Clone => PainterIcon::CloneStamp,
        ToolId::Blur => PainterIcon::BlurDrop,
        ToolId::Dodge => PainterIcon::DodgeSun,
        ToolId::Pen => PainterIcon::PenTool,
        ToolId::Text => PainterIcon::TextTool,
        ToolId::Shape => PainterIcon::ShapeTool,
        ToolId::Hand => PainterIcon::HandPan,
        ToolId::RotateView => PainterIcon::RotateView,
        ToolId::Zoom => PainterIcon::ZoomLens,
    }
}

fn load_new_doc_persistence(config_dir: &std::path::Path) -> NewDocumentPersistence {
    let path = config_dir.join("new_document.json");
    std::fs::read_to_string(&path)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

fn save_new_doc_persistence(config_dir: &std::path::Path, data: &NewDocumentPersistence) {
    let _ = std::fs::create_dir_all(config_dir);
    let path = config_dir.join("new_document.json");
    if let Ok(json) = serde_json::to_string_pretty(data) {
        let _ = std::fs::write(path, json);
    }
}

fn map_doc_unit(u: DocUnit) -> MeasurementUnit {
    match u {
        DocUnit::Pixels => MeasurementUnit::Pixels,
        DocUnit::Millimeters => MeasurementUnit::Millimeters,
        DocUnit::Centimeters => MeasurementUnit::Centimeters,
        DocUnit::Inches => MeasurementUnit::Inches,
    }
}

fn map_color_model(m: DocColorModel) -> ColorModel {
    match m {
        DocColorModel::Rgba => ColorModel::Rgba,
        DocColorModel::GrayscaleA => ColorModel::GrayscaleA,
        DocColorModel::CmykProof => ColorModel::CmykProof,
    }
}

fn map_bit_depth(b: DocBitDepth) -> BitDepth {
    match b {
        DocBitDepth::UInt8 => BitDepth::UInt8,
        DocBitDepth::UInt16 => BitDepth::UInt16,
        DocBitDepth::Float16 => BitDepth::Float16,
        DocBitDepth::Float32 => BitDepth::Float32,
    }
}

fn map_color_profile(p: DocColorProfile) -> ColorProfile {
    match p {
        DocColorProfile::Srgb => ColorProfile::Srgb,
        DocColorProfile::SrgbLinear => ColorProfile::SrgbLinear,
        DocColorProfile::DisplayP3 => ColorProfile::DisplayP3,
        DocColorProfile::Rec2020 => ColorProfile::Rec2020,
    }
}

fn map_bg_mode(m: DocBgMode) -> BackgroundMode {
    match m {
        DocBgMode::AsFirstLayer => BackgroundMode::AsFirstLayer,
        DocBgMode::AsCanvasColor => BackgroundMode::AsCanvasColor,
    }
}

fn rgb_to_cmyk(rgb: [u8; 3]) -> [f32; 4] {
    let r = rgb[0] as f32 / 255.0;
    let g = rgb[1] as f32 / 255.0;
    let b = rgb[2] as f32 / 255.0;
    let k = 1.0 - r.max(g).max(b);
    if k >= 0.9999 {
        return [0.0, 0.0, 0.0, 100.0];
    }
    let inv = 1.0 - k;
    let c = ((1.0 - r - k) / inv * 100.0).round().clamp(0.0, 100.0);
    let m = ((1.0 - g - k) / inv * 100.0).round().clamp(0.0, 100.0);
    let y = ((1.0 - b - k) / inv * 100.0).round().clamp(0.0, 100.0);
    [c, m, y, (k * 100.0).round().clamp(0.0, 100.0)]
}

fn cmyk_to_rgb(c_pct: f32, m_pct: f32, y_pct: f32, k_pct: f32) -> [u8; 3] {
    let c = (c_pct / 100.0).clamp(0.0, 1.0);
    let m = (m_pct / 100.0).clamp(0.0, 1.0);
    let y = (y_pct / 100.0).clamp(0.0, 1.0);
    let k = (k_pct / 100.0).clamp(0.0, 1.0);
    let r = ((1.0 - c) * (1.0 - k) * 255.0).round().clamp(0.0, 255.0) as u8;
    let g = ((1.0 - m) * (1.0 - k) * 255.0).round().clamp(0.0, 255.0) as u8;
    let b = ((1.0 - y) * (1.0 - k) * 255.0).round().clamp(0.0, 255.0) as u8;
    [r, g, b]
}

fn map_layer_kind_icon(kind: LayerNodeKind) -> PainterIcon {
    match kind {
        LayerNodeKind::Paint => PainterIcon::Brush,
        LayerNodeKind::Vector => PainterIcon::PenTool,
        LayerNodeKind::Group => PainterIcon::Folder,
        LayerNodeKind::Fill => PainterIcon::FillBucket,
        LayerNodeKind::Clone => PainterIcon::CloneStamp,
        LayerNodeKind::Filter => PainterIcon::Sliders,
        LayerNodeKind::File => PainterIcon::OpenFile,
        LayerNodeKind::TransparencyMask
        | LayerNodeKind::FilterMask
        | LayerNodeKind::TransformMask
        | LayerNodeKind::SelectionMask => PainterIcon::Mask,
    }
}

fn is_layer_effectively_visible(layers: &[LayerItem], layer: &LayerItem) -> bool {
    if !layer.visible {
        return false;
    }
    let mut cur_parent = layer.parent_id;
    let mut guard = 0;
    while let Some(pid) = cur_parent {
        if guard > 16 {
            break;
        }
        guard += 1;
        if let Some(p) = layers.iter().find(|l| l.id == pid) {
            if !p.visible {
                return false;
            }
            cur_parent = p.parent_id;
        } else {
            break;
        }
    }
    true
}

fn compute_visible_layer_tree(layers: &[LayerItem]) -> Vec<(usize, usize)> {
    let mut out = Vec::with_capacity(layers.len());
    for (idx, layer) in layers.iter().enumerate() {
        let mut depth = 0usize;
        let mut hidden_by_collapsed = false;
        let mut cur_parent = layer.parent_id;
        while let Some(pid) = cur_parent {
            if depth >= 8 {
                break;
            }
            if let Some(p) = layers.iter().find(|l| l.id == pid) {
                if p.kind.is_group() && !p.expanded {
                    hidden_by_collapsed = true;
                    break;
                }
                depth += 1;
                cur_parent = p.parent_id;
            } else {
                break;
            }
        }
        if !hidden_by_collapsed {
            out.push((idx, depth));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use fw_observe::DebugRouter;
    use painter_host::{default_identity, start_host};

    #[test]
    fn crop_apply_and_enter_do_not_panic() {
        let rt = tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build()
            .unwrap();
        let tmp =
            std::env::temp_dir().join(format!("photon_painter_crop_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        let (identity, paths) =
            default_identity(Some("sandbox"), Some(tmp.clone()), Some("crop1")).unwrap();
        let host =
            start_host(rt.handle(), identity, paths, "gui", DebugRouter::headless()).unwrap();
        let ctx = Context::default();
        let mut app = PainterGuiApp::from_ctx(&ctx, rt.handle().clone(), host, true);

        app.dispatch(AppCommand::SelectTool { tool: ToolId::Crop });
        let state = app.host.core.latest_snapshot();
        let doc = state.active_document().unwrap();
        app.crop_tool.ensure_doc(doc.id);
        app.crop_tool.rect = Some(PixelRect {
            x0: 100,
            y0: 100,
            x1: 500,
            y1: 400,
        });

        // 1. Test Apply path inside a full egui frame
        let mut out1 = ctx.run_ui(egui::RawInput::default(), |ui| {
            let s = Strings::for_locale(UiLocale::En);
            let st = app.host.core.latest_snapshot();
            let rect = app.crop_tool.rect.unwrap();
            app.apply_document_crop(ui.ctx(), &st, rect, "Crop");
            app.render_toolbar(ui, &st, &s);
            app.render_central_area(ui, &st, &s);
        });
        out1.textures_delta.clear();

        // 2. Test Enter shortcut path inside handle_shortcuts (ctx.input)
        let state2 = app.host.core.latest_snapshot();
        let doc2 = state2.active_document().unwrap();
        assert_eq!((doc2.width, doc2.height), (400, 300));
        app.crop_tool.ensure_doc(doc2.id);
        app.crop_tool.rect = Some(PixelRect {
            x0: 10,
            y0: 10,
            x1: 210,
            y1: 160,
        });
        let mut raw = egui::RawInput::default();
        raw.events.push(egui::Event::Key {
            key: Key::Enter,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        });
        let mut out2 = ctx.run_ui(raw, |ui| {
            let s = Strings::for_locale(UiLocale::En);
            let st = app.host.core.latest_snapshot();
            app.handle_shortcuts(ui.ctx(), &st, &s);
            app.render_toolbar(ui, &st, &s);
            app.render_central_area(ui, &st, &s);
        });
        out2.textures_delta.clear();

        let state3 = app.host.core.latest_snapshot();
        let doc3 = state3.active_document().unwrap();
        assert_eq!((doc3.width, doc3.height), (200, 150));
        let _ = std::fs::remove_dir_all(&tmp);
    }
}
