//! Image Size, Canvas Size, Crop Tool, Free Transform, and Move Tool state & UI helpers.
//!
//! Keeps `app.rs` clean and maintainable while integrating Tier 1 geometry engine
//! (`painter_core::engine`) and Tier 2 sharp studio controls (`painter_ui_components`).

use egui::{Color32, CornerRadius, CursorIcon, Painter, Pos2, Rect, Stroke, StrokeKind, Ui, Vec2};
use painter_core::engine::{
    FloatingTransformSession, PixelRect, Transform2D, TransformMode, WarpPreset, eval_warp_grid,
    warp_grid_for_preset, warp_grid_from_quad,
};
use painter_protocol::ResampleFilter;
use painter_ui_components::{
    CanvasViewTransform, LORA_768_PRESETS, LORA_1024_PRESETS, PAPER_PRESETS, RATIO_PRESETS,
    STANDARD_SIZE_PRESETS, SharpDialogState, SizeBinding, Strings, UiAnchor3x3, UiBgChoice,
    anchor_3x3_grid, color_preset_dropdown, fit_ratio_to_grid, setting_row, sharp_dropdown,
    sharp_palette, sharp_segmented_control, width_height_ratio_ui,
};

/// Which size dialog requested the Studio Color Picker for its `Custom…` background color.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SizeDialogColorTarget {
    CanvasSize,
    ImageSize,
    GradientStop,
}

fn bg_labels(s: &Strings) -> [&str; 5] {
    [
        s.bg_keep_current,
        s.bg_transparent,
        s.bg_white,
        s.bg_black,
        s.bg_custom,
    ]
}

fn resolve_bg_rgba(choice: UiBgChoice, custom_rgb: [u8; 3], orig_bg: [u8; 4]) -> [u8; 4] {
    match choice {
        UiBgChoice::KeepCurrent => orig_bg,
        UiBgChoice::Transparent => [0, 0, 0, 0],
        UiBgChoice::White => [255, 255, 255, 255],
        UiBgChoice::Black => [0, 0, 0, 255],
        UiBgChoice::Custom => [custom_rgb[0], custom_rgb[1], custom_rgb[2], 255],
    }
}

fn keep_rgb_from_rgba(rgba: [u8; 4]) -> Option<[u8; 3]> {
    if rgba[3] == 0 {
        None
    } else {
        Some([rgba[0], rgba[1], rgba[2]])
    }
}

/// Preset choice for the Canvas Size dialog.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum CanvasPresetChoice {
    #[default]
    Free,
    Ratio(usize),
    Lora1024(usize),
    Lora768(usize),
}

/// Active state for the Canvas Size dialog (`Ctrl+Alt+C`).
pub struct CanvasSizeDialog {
    pub doc_id: u64,
    pub orig_w: u32,
    pub orig_h: u32,
    pub orig_bg: [u8; 4],
    pub dpi: u32,
    pub binding: SizeBinding,
    pub preset: CanvasPresetChoice,
    pub anchor: UiAnchor3x3,
    pub bg_choice: UiBgChoice,
    pub custom_rgb: [u8; 3],
    pub live_preview: bool,
    pub dialog_state: SharpDialogState,
}

impl CanvasSizeDialog {
    pub fn new(
        doc_id: u64,
        width: u32,
        height: u32,
        dpi: u32,
        bg_rgba: [u8; 4],
        live_preview: bool,
    ) -> Self {
        let custom_rgb = if bg_rgba[3] > 0 {
            [bg_rgba[0], bg_rgba[1], bg_rgba[2]]
        } else {
            [255, 255, 255]
        };
        let mut dialog_state =
            SharpDialogState::new(Vec2::new(430.0, 340.0), Vec2::new(360.0, 280.0));
        dialog_state.request_auto_fit();
        Self {
            doc_id,
            orig_w: width,
            orig_h: height,
            orig_bg: bg_rgba,
            dpi,
            binding: SizeBinding::new(width, height, dpi, false),
            preset: CanvasPresetChoice::Free,
            anchor: UiAnchor3x3::Center,
            bg_choice: UiBgChoice::KeepCurrent,
            custom_rgb,
            live_preview,
            dialog_state,
        }
    }

    pub fn reset(&mut self) {
        self.binding = SizeBinding::new(self.orig_w, self.orig_h, self.dpi, false);
        self.preset = CanvasPresetChoice::Free;
        self.anchor = UiAnchor3x3::Center;
        self.bg_choice = UiBgChoice::KeepCurrent;
    }

    pub fn target_bg_rgba(&self) -> [u8; 4] {
        resolve_bg_rgba(self.bg_choice, self.custom_rgb, self.orig_bg)
    }

    /// Render dialog body. Returns `true` if the user clicked `Custom…` to open the Color Picker.
    pub fn render_body(&mut self, ui: &mut Ui, s: &Strings) -> bool {
        let p = sharp_palette(ui.ctx());
        let mut open_custom_picker = false;

        // Current dimensions row
        setting_row(ui, s.size_current, |ui| {
            ui.label(
                egui::RichText::new(format!("{} × {} px", self.orig_w, self.orig_h))
                    .color(p.text_secondary),
            );
        });
        ui.add_space(6.0);

        // Width / Height / Ratio binding
        if width_height_ratio_ui(
            ui,
            &mut self.binding,
            s.size_width,
            s.size_height,
            s.size_ratio,
        ) {
            self.preset = CanvasPresetChoice::Free;
        }
        ui.add_space(6.0);

        // Preset dropdown (Free, RATIO_PRESETS via fit_ratio_to_grid, LoRA 1024, LoRA 768)
        let mut preset_opts: Vec<(CanvasPresetChoice, String)> =
            vec![(CanvasPresetChoice::Free, s.crop_free.to_owned())];
        for (idx, &(lbl, _)) in RATIO_PRESETS.iter().enumerate() {
            preset_opts.push((CanvasPresetChoice::Ratio(idx), format!("Ratio {lbl}")));
        }
        for (idx, item) in LORA_1024_PRESETS.iter().enumerate() {
            preset_opts.push((
                CanvasPresetChoice::Lora1024(idx),
                format!(
                    "LoRA 1024 · {} ({}×{})",
                    item.label, item.width, item.height
                ),
            ));
        }
        for (idx, item) in LORA_768_PRESETS.iter().enumerate() {
            preset_opts.push((
                CanvasPresetChoice::Lora768(idx),
                format!("LoRA 768 · {} ({}×{})", item.label, item.width, item.height),
            ));
        }
        let preset_refs: Vec<(CanvasPresetChoice, &str)> =
            preset_opts.iter().map(|(k, v)| (*k, v.as_str())).collect();

        setting_row(ui, s.size_preset, |ui| {
            let w = ui.available_width().max(140.0);
            if sharp_dropdown(ui, "canvas_size_preset", &mut self.preset, &preset_refs, w) {
                match self.preset {
                    CanvasPresetChoice::Free => {}
                    CanvasPresetChoice::Ratio(idx) => {
                        if let Some(&(_, r)) = RATIO_PRESETS.get(idx) {
                            let [pw, ph] = fit_ratio_to_grid(r, [self.orig_w, self.orig_h]);
                            self.binding.set_pixels(pw, ph);
                        }
                    }
                    CanvasPresetChoice::Lora1024(idx) => {
                        if let Some(item) = LORA_1024_PRESETS.get(idx) {
                            self.binding.set_pixels(item.width, item.height);
                        }
                    }
                    CanvasPresetChoice::Lora768(idx) => {
                        if let Some(item) = LORA_768_PRESETS.get(idx) {
                            self.binding.set_pixels(item.width, item.height);
                        }
                    }
                }
            }
        });
        ui.add_space(6.0);

        // 3x3 Anchor Grid
        anchor_3x3_grid(ui, s.size_anchor, &mut self.anchor);
        ui.add_space(6.0);

        // Background color dropdown
        let labels = bg_labels(s);
        let keep_rgb = keep_rgb_from_rgba(self.orig_bg);
        setting_row(ui, s.size_background, |ui| {
            let (_, open_picker) = color_preset_dropdown(
                ui,
                "canvas_size_bg",
                true,
                &mut self.bg_choice,
                self.custom_rgb,
                keep_rgb,
                &labels,
            );
            if open_picker {
                open_custom_picker = true;
            }
        });

        open_custom_picker
    }
}

/// Resize mode for the Image Size dialog.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum ImageResizeMode {
    #[default]
    Exact,
    PadFill,
}

/// Preset choice for the Image Size dialog.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum ImagePresetChoice {
    #[default]
    Custom,
    Paper(usize),
    Standard(usize),
    Lora1024(usize),
    Lora768(usize),
}

/// Active state for the Image Size dialog (`Ctrl+Alt+I`).
pub struct ImageSizeDialog {
    pub doc_id: u64,
    pub orig_w: u32,
    pub orig_h: u32,
    pub orig_bg: [u8; 4],
    pub dpi: u32,
    pub binding: SizeBinding,
    pub preset: ImagePresetChoice,
    pub filter: ResampleFilter,
    pub mode: ImageResizeMode,
    pub bg_choice: UiBgChoice,
    pub custom_rgb: [u8; 3],
    pub live_preview: bool,
    pub dialog_state: SharpDialogState,
}

impl ImageSizeDialog {
    pub fn new(
        doc_id: u64,
        width: u32,
        height: u32,
        dpi: u32,
        bg_rgba: [u8; 4],
        live_preview: bool,
    ) -> Self {
        let custom_rgb = if bg_rgba[3] > 0 {
            [bg_rgba[0], bg_rgba[1], bg_rgba[2]]
        } else {
            [255, 255, 255]
        };
        let mut dialog_state =
            SharpDialogState::new(Vec2::new(430.0, 360.0), Vec2::new(360.0, 300.0));
        dialog_state.request_auto_fit();
        Self {
            doc_id,
            orig_w: width,
            orig_h: height,
            orig_bg: bg_rgba,
            dpi,
            binding: SizeBinding::new(width, height, dpi, true),
            preset: ImagePresetChoice::Custom,
            filter: ResampleFilter::Lanczos,
            mode: ImageResizeMode::Exact,
            bg_choice: UiBgChoice::KeepCurrent,
            custom_rgb,
            live_preview,
            dialog_state,
        }
    }

    pub fn reset(&mut self) {
        self.binding = SizeBinding::new(self.orig_w, self.orig_h, self.dpi, true);
        self.preset = ImagePresetChoice::Custom;
        self.filter = ResampleFilter::Lanczos;
        self.mode = ImageResizeMode::Exact;
        self.bg_choice = UiBgChoice::KeepCurrent;
    }

    pub fn target_bg_rgba(&self) -> [u8; 4] {
        resolve_bg_rgba(self.bg_choice, self.custom_rgb, self.orig_bg)
    }

    /// Render dialog body. Returns `true` if the user clicked `Custom…` to open the Color Picker.
    pub fn render_body(&mut self, ui: &mut Ui, s: &Strings) -> bool {
        let p = sharp_palette(ui.ctx());
        let mut open_custom_picker = false;

        // Current dimensions row
        setting_row(ui, s.size_current, |ui| {
            ui.label(
                egui::RichText::new(format!("{} × {} px", self.orig_w, self.orig_h))
                    .color(p.text_secondary),
            );
        });
        ui.add_space(6.0);

        // Width / Height / Ratio binding
        if width_height_ratio_ui(
            ui,
            &mut self.binding,
            s.size_width,
            s.size_height,
            s.size_ratio,
        ) {
            self.preset = ImagePresetChoice::Custom;
        }
        ui.add_space(6.0);

        // Preset dropdown (Paper 300 DPI, Standard, AI / LoRA)
        let mut preset_opts: Vec<(ImagePresetChoice, String)> =
            vec![(ImagePresetChoice::Custom, s.crop_free.to_owned())];
        for (idx, item) in PAPER_PRESETS.iter().enumerate() {
            preset_opts.push((
                ImagePresetChoice::Paper(idx),
                format!("Paper · {} ({}×{})", item.label, item.width, item.height),
            ));
        }
        for (idx, item) in STANDARD_SIZE_PRESETS.iter().enumerate() {
            preset_opts.push((
                ImagePresetChoice::Standard(idx),
                format!("Standard · {} ({}×{})", item.label, item.width, item.height),
            ));
        }
        for (idx, item) in LORA_1024_PRESETS.iter().enumerate() {
            preset_opts.push((
                ImagePresetChoice::Lora1024(idx),
                format!(
                    "AI / LoRA 1024 · {} ({}×{})",
                    item.label, item.width, item.height
                ),
            ));
        }
        for (idx, item) in LORA_768_PRESETS.iter().enumerate() {
            preset_opts.push((
                ImagePresetChoice::Lora768(idx),
                format!(
                    "AI / LoRA 768 · {} ({}×{})",
                    item.label, item.width, item.height
                ),
            ));
        }
        let preset_refs: Vec<(ImagePresetChoice, &str)> =
            preset_opts.iter().map(|(k, v)| (*k, v.as_str())).collect();

        setting_row(ui, s.size_preset, |ui| {
            let w = ui.available_width().max(140.0);
            if sharp_dropdown(ui, "image_size_preset", &mut self.preset, &preset_refs, w) {
                let dims = match self.preset {
                    ImagePresetChoice::Custom => None,
                    ImagePresetChoice::Paper(i) => {
                        PAPER_PRESETS.get(i).map(|x| (x.width, x.height))
                    }
                    ImagePresetChoice::Standard(i) => {
                        STANDARD_SIZE_PRESETS.get(i).map(|x| (x.width, x.height))
                    }
                    ImagePresetChoice::Lora1024(i) => {
                        LORA_1024_PRESETS.get(i).map(|x| (x.width, x.height))
                    }
                    ImagePresetChoice::Lora768(i) => {
                        LORA_768_PRESETS.get(i).map(|x| (x.width, x.height))
                    }
                };
                if let Some((pw, ph)) = dims {
                    self.binding.set_pixels(pw, ph);
                }
            }
        });
        ui.add_space(6.0);

        // Resample filter dropdown
        let filter_opts: Vec<(ResampleFilter, &str)> = ResampleFilter::ALL
            .iter()
            .map(|&f| (f, f.label()))
            .collect();
        setting_row(ui, s.size_filter, |ui| {
            let w = ui.available_width().max(140.0);
            sharp_dropdown(ui, "image_size_filter", &mut self.filter, &filter_opts, w);
        });
        ui.add_space(6.0);

        // Resize mode segmented control (Exact | Pad Fill)
        setting_row(ui, s.size_mode, |ui| {
            sharp_segmented_control(
                ui,
                &mut self.mode,
                &[
                    (ImageResizeMode::Exact, s.size_mode_exact),
                    (ImageResizeMode::PadFill, s.size_mode_pad_fill),
                ],
                24.0,
            );
        });
        ui.add_space(6.0);

        // Background dropdown (enabled only in Pad Fill mode)
        let labels = bg_labels(s);
        let keep_rgb = keep_rgb_from_rgba(self.orig_bg);
        let pad_enabled = self.mode == ImageResizeMode::PadFill;
        ui.add_enabled_ui(pad_enabled, |ui| {
            setting_row(ui, s.size_background, |ui| {
                let (_, open_picker) = color_preset_dropdown(
                    ui,
                    "image_size_bg",
                    true,
                    &mut self.bg_choice,
                    self.custom_rgb,
                    keep_rgb,
                    &labels,
                );
                if open_picker {
                    open_custom_picker = true;
                }
            });
        });

        open_custom_picker
    }
}

/// Draw crisp anchored Canvas Size live preview frame on the canvas without mutating pixel buffers.
#[allow(clippy::too_many_arguments)]
pub fn paint_canvas_size_preview(
    painter: &Painter,
    tf: &CanvasViewTransform,
    dst_w: u32,
    dst_h: u32,
    offset_x: i32,
    offset_y: i32,
    bg_rgba: [u8; 4],
) {
    let p = sharp_palette(painter.ctx());
    // In current document coordinates, new canvas starts at (-offset_x, -offset_y)
    let min_doc = Pos2::new(-offset_x as f32, -offset_y as f32);
    let max_doc = Pos2::new(min_doc.x + dst_w as f32, min_doc.y + dst_h as f32);
    let rect_doc = Rect::from_min_max(min_doc, max_doc);
    let corners = tf.map_document_rect(rect_doc);

    // Subtle translucent fill tint for extended preview area
    let fill_col = if bg_rgba[3] == 0 {
        Color32::from_rgba_unmultiplied(p.accent.r(), p.accent.g(), p.accent.b(), 26)
    } else {
        Color32::from_rgba_unmultiplied(bg_rgba[0], bg_rgba[1], bg_rgba[2], 44)
    };
    let mut mesh = egui::Mesh::default();
    for c in corners {
        mesh.vertices.push(egui::epaint::Vertex {
            pos: c,
            uv: egui::epaint::WHITE_UV,
            color: fill_col,
        });
    }
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(0, 2, 3);
    painter.add(egui::Shape::mesh(mesh));

    // Crisp outer dark + accent border
    for i in 0..4 {
        let a = corners[i];
        let b = corners[(i + 1) % 4];
        painter.line_segment([a, b], Stroke::new(3.0, Color32::from_black_alpha(175)));
        painter.line_segment([a, b], Stroke::new(1.5, p.accent_hover));
    }

    // Target dimensions badge at top-left corner of preview frame
    paint_preview_badge(painter, corners[0], &format!("{dst_w} × {dst_h} px"));
}

/// Draw crisp Image Size live preview overlay (Pad Fill margins or target dimensions badge).
#[allow(clippy::too_many_arguments)]
pub fn paint_image_size_preview(
    painter: &Painter,
    tf: &CanvasViewTransform,
    orig_w: u32,
    orig_h: u32,
    dst_w: u32,
    dst_h: u32,
    mode: ImageResizeMode,
    bg_rgba: [u8; 4],
) {
    let p = sharp_palette(painter.ctx());
    let doc_rect = Rect::from_min_size(Pos2::ZERO, Vec2::new(orig_w as f32, orig_h as f32));
    let doc_corners = tf.map_document_rect(doc_rect);

    if mode == ImageResizeMode::PadFill && orig_w > 0 && orig_h > 0 && dst_w > 0 && dst_h > 0 {
        let scale = (dst_w as f32 / orig_w as f32).min(dst_h as f32 / orig_h as f32);
        let fit_w = (orig_w as f32 * scale).clamp(1.0, dst_w as f32);
        let fit_h = (orig_h as f32 * scale).clamp(1.0, dst_h as f32);
        // Project the padded canvas extent back into original-doc coordinate space
        let pad_w_doc = orig_w as f32 * (dst_w as f32 / fit_w);
        let pad_h_doc = orig_h as f32 * (dst_h as f32 / fit_h);
        let dx = (pad_w_doc - orig_w as f32) * 0.5;
        let dy = (pad_h_doc - orig_h as f32) * 0.5;
        let pad_rect = Rect::from_min_max(
            Pos2::new(-dx, -dy),
            Pos2::new(orig_w as f32 + dx, orig_h as f32 + dy),
        );
        let pad_corners = tf.map_document_rect(pad_rect);
        let tint = if bg_rgba[3] == 0 {
            Color32::from_rgba_unmultiplied(p.accent.r(), p.accent.g(), p.accent.b(), 28)
        } else {
            Color32::from_rgba_unmultiplied(bg_rgba[0], bg_rgba[1], bg_rgba[2], 54)
        };
        let mut mesh = egui::Mesh::default();
        for c in pad_corners {
            mesh.vertices.push(egui::epaint::Vertex {
                pos: c,
                uv: egui::epaint::WHITE_UV,
                color: tint,
            });
        }
        mesh.add_triangle(0, 1, 2);
        mesh.add_triangle(0, 2, 3);
        painter.add(egui::Shape::mesh(mesh));
        for i in 0..4 {
            let a = pad_corners[i];
            let b = pad_corners[(i + 1) % 4];
            painter.line_segment([a, b], Stroke::new(3.0, Color32::from_black_alpha(175)));
            painter.line_segment([a, b], Stroke::new(1.5, p.accent_hover));
        }
        paint_preview_badge(
            painter,
            pad_corners[0],
            &format!("{dst_w} × {dst_h} px (Pad Fill)"),
        );
    } else {
        for i in 0..4 {
            let a = doc_corners[i];
            let b = doc_corners[(i + 1) % 4];
            painter.line_segment([a, b], Stroke::new(2.0, p.accent_hover));
        }
        paint_preview_badge(
            painter,
            doc_corners[0],
            &format!("{orig_w}×{orig_h} → {dst_w}×{dst_h} px"),
        );
    }
}

fn paint_preview_badge(painter: &Painter, anchor: Pos2, text: &str) {
    let p = sharp_palette(painter.ctx());
    let font = egui::FontId::monospace(11.0);
    let galley = painter.layout_no_wrap(text.to_owned(), font, Color32::WHITE);
    let pad = Vec2::new(6.0, 3.0);
    let size = galley.size() + pad * 2.0;
    let rect = Rect::from_min_size(Pos2::new(anchor.x, anchor.y - size.y - 4.0), size);
    painter.rect_filled(
        rect,
        CornerRadius::ZERO,
        Color32::from_rgba_unmultiplied(16, 18, 22, 225),
    );
    painter.rect_stroke(
        rect,
        CornerRadius::ZERO,
        Stroke::new(1.0, p.accent),
        StrokeKind::Inside,
    );
    painter.galley(rect.min + pad, galley, Color32::WHITE);
}

// ============================================================================
// Crop Tool (`C`, `ToolId::Crop`)
// ============================================================================

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum CropAspectMode {
    #[default]
    Free,
    Original,
    Square1x1,
    Ratio4x3,
    Ratio16x9,
}

impl CropAspectMode {
    pub const ALL: [Self; 5] = [
        Self::Free,
        Self::Original,
        Self::Square1x1,
        Self::Ratio4x3,
        Self::Ratio16x9,
    ];

    pub fn label(self, s: &Strings) -> &str {
        match self {
            Self::Free => s.crop_free,
            Self::Original => s.crop_original,
            Self::Square1x1 => "1:1",
            Self::Ratio4x3 => "4:3",
            Self::Ratio16x9 => "16:9",
        }
    }

    pub fn ratio(self, doc_w: u32, doc_h: u32) -> Option<f32> {
        match self {
            Self::Free => None,
            Self::Original => Some(doc_w.max(1) as f32 / doc_h.max(1) as f32),
            Self::Square1x1 => Some(1.0),
            Self::Ratio4x3 => Some(4.0 / 3.0),
            Self::Ratio16x9 => Some(16.0 / 9.0),
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum CropHandle {
    #[default]
    None,
    Move,
    NewDrag,
    TopLeft,
    Top,
    TopRight,
    Right,
    BottomRight,
    Bottom,
    BottomLeft,
    Left,
}

#[derive(Debug, Clone, Default)]
pub struct CropToolState {
    pub doc_id: Option<u64>,
    pub rect: Option<PixelRect>,
    pub aspect_mode: CropAspectMode,
    /// When `false` (default, Krita/Photoshop non-destructive mode), Crop shrinks the canvas
    /// viewport and shifts unbounded Paint layer offsets instead of discarding cropped pixels.
    pub delete_cropped_pixels: bool,
    pub drag_handle: CropHandle,
    pub drag_start_doc: Pos2,
    pub drag_start_rect: Option<PixelRect>,
}

impl CropToolState {
    pub fn clear(&mut self) {
        self.rect = None;
        self.drag_handle = CropHandle::None;
        self.drag_start_rect = None;
    }

    pub fn ensure_doc(&mut self, doc_id: u64) {
        if self.doc_id != Some(doc_id) {
            self.doc_id = Some(doc_id);
            self.clear();
        }
    }
}

/// Hit-test 8 crop handles + interior move area in screen coordinates.
pub fn hit_test_crop_handle(pointer: Pos2, r: Rect) -> CropHandle {
    let hit_r = 9.0;
    let cx = r.center().x;
    let cy = r.center().y;
    let handles = [
        (r.left_top(), CropHandle::TopLeft),
        (Pos2::new(cx, r.top()), CropHandle::Top),
        (r.right_top(), CropHandle::TopRight),
        (Pos2::new(r.right(), cy), CropHandle::Right),
        (r.right_bottom(), CropHandle::BottomRight),
        (Pos2::new(cx, r.bottom()), CropHandle::Bottom),
        (r.left_bottom(), CropHandle::BottomLeft),
        (Pos2::new(r.left(), cy), CropHandle::Left),
    ];
    for (pt, h) in handles {
        if (pointer.x - pt.x).abs() <= hit_r && (pointer.y - pt.y).abs() <= hit_r {
            return h;
        }
    }
    if r.contains(pointer) {
        CropHandle::Move
    } else {
        CropHandle::NewDrag
    }
}

pub fn cursor_for_crop_handle(handle: CropHandle) -> CursorIcon {
    match handle {
        CropHandle::TopLeft | CropHandle::BottomRight => CursorIcon::ResizeNwSe,
        CropHandle::TopRight | CropHandle::BottomLeft => CursorIcon::ResizeNeSw,
        CropHandle::Top | CropHandle::Bottom => CursorIcon::ResizeVertical,
        CropHandle::Left | CropHandle::Right => CursorIcon::ResizeHorizontal,
        CropHandle::Move => CursorIcon::Grab,
        CropHandle::NewDrag | CropHandle::None => CursorIcon::Crosshair,
    }
}

/// Build a clamped `PixelRect` from a new crop drag, optionally locking to `aspect`.
pub fn rect_from_new_crop_drag(
    start: Pos2,
    curr: Pos2,
    doc_w: u32,
    doc_h: u32,
    aspect: Option<f32>,
) -> Option<PixelRect> {
    let sx = start.x.clamp(0.0, doc_w as f32);
    let sy = start.y.clamp(0.0, doc_h as f32);
    let mut dx = curr.x - sx;
    let mut dy = curr.y - sy;

    if let Some(r) = aspect {
        let sign_x = if dx < 0.0 { -1.0 } else { 1.0 };
        let sign_y = if dy < 0.0 { -1.0 } else { 1.0 };
        let aw = dx.abs();
        let ah = dy.abs();
        if aw >= ah * r {
            dy = sign_y * (aw / r);
        } else {
            dx = sign_x * (ah * r);
        }
    }

    let ex = (sx + dx).clamp(0.0, doc_w as f32);
    let ey = (sy + dy).clamp(0.0, doc_h as f32);
    PixelRect::from_clamped(
        sx.min(ex).floor() as i32,
        sy.min(ey).floor() as i32,
        sx.max(ex).ceil() as i32,
        sy.max(ey).ceil() as i32,
        doc_w,
        doc_h,
    )
}

/// Apply an interactive handle drag to an existing crop `PixelRect`.
pub fn apply_crop_handle_drag(
    start: PixelRect,
    handle: CropHandle,
    delta_doc: Vec2,
    doc_w: u32,
    doc_h: u32,
    aspect: Option<f32>,
) -> PixelRect {
    let dw = doc_w as i32;
    let dh = doc_h as i32;
    let dx = delta_doc.x.round() as i32;
    let dy = delta_doc.y.round() as i32;

    if handle == CropHandle::Move {
        let w = start.width() as i32;
        let h = start.height() as i32;
        let nx0 = (start.x0 as i32 + dx).clamp(0, (dw - w).max(0));
        let ny0 = (start.y0 as i32 + dy).clamp(0, (dh - h).max(0));
        return PixelRect {
            x0: nx0 as u32,
            y0: ny0 as u32,
            x1: (nx0 + w).min(dw) as u32,
            y1: (ny0 + h).min(dh) as u32,
        };
    }

    let mut x0 = start.x0 as i32;
    let mut y0 = start.y0 as i32;
    let mut x1 = start.x1 as i32;
    let mut y1 = start.y1 as i32;

    match handle {
        CropHandle::Left | CropHandle::TopLeft | CropHandle::BottomLeft => {
            x0 = (x0 + dx).clamp(0, x1 - 1);
        }
        CropHandle::Right | CropHandle::TopRight | CropHandle::BottomRight => {
            x1 = (x1 + dx).clamp(x0 + 1, dw);
        }
        _ => {}
    }
    match handle {
        CropHandle::Top | CropHandle::TopLeft | CropHandle::TopRight => {
            y0 = (y0 + dy).clamp(0, y1 - 1);
        }
        CropHandle::Bottom | CropHandle::BottomLeft | CropHandle::BottomRight => {
            y1 = (y1 + dy).clamp(y0 + 1, dh);
        }
        _ => {}
    }

    if let Some(r) = aspect {
        let cur_w = (x1 - x0).max(1) as f32;
        let cur_h = (y1 - y0).max(1) as f32;
        match handle {
            CropHandle::Left | CropHandle::Right => {
                let target_h = (cur_w / r).round().max(1.0) as i32;
                let cy = (y0 + y1) / 2;
                y0 = (cy - target_h / 2).clamp(0, (dh - 1).max(0));
                y1 = (y0 + target_h).clamp(y0 + 1, dh);
            }
            CropHandle::Top | CropHandle::Bottom => {
                let target_w = (cur_h * r).round().max(1.0) as i32;
                let cx = (x0 + x1) / 2;
                x0 = (cx - target_w / 2).clamp(0, (dw - 1).max(0));
                x1 = (x0 + target_w).clamp(x0 + 1, dw);
            }
            CropHandle::TopLeft => {
                let target_h = (cur_w / r).round().max(1.0) as i32;
                y0 = (y1 - target_h).clamp(0, y1 - 1);
            }
            CropHandle::TopRight => {
                let target_h = (cur_w / r).round().max(1.0) as i32;
                y0 = (y1 - target_h).clamp(0, y1 - 1);
            }
            CropHandle::BottomLeft => {
                let target_h = (cur_w / r).round().max(1.0) as i32;
                y1 = (y0 + target_h).clamp(y0 + 1, dh);
            }
            CropHandle::BottomRight => {
                let target_h = (cur_w / r).round().max(1.0) as i32;
                y1 = (y0 + target_h).clamp(y0 + 1, dh);
            }
            _ => {}
        }
    }

    PixelRect {
        x0: x0.clamp(0, (dw - 1).max(0)) as u32,
        y0: y0.clamp(0, (dh - 1).max(0)) as u32,
        x1: x1.clamp(1, dw.max(1)) as u32,
        y1: y1.clamp(1, dh.max(1)) as u32,
    }
}

// ============================================================================
// Free Transform (`Ctrl+T`) & Move Tool (`V`)
// ============================================================================

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum TransformDragMode {
    #[default]
    None,
    Translate,
    /// Corner index 0=TL, 1=TR, 2=BR, 3=BL
    ScaleCorner(usize),
    /// Edge index 0=Top, 1=Right, 2=Bottom, 3=Left
    ScaleEdge(usize),
    Rotate,
    MovePivot,
}

/// Interactive Free Transform (`Ctrl+T`) or Floating Paste (`Ctrl+V`) session state held by `PainterGuiApp`.
pub struct FreeTransformState {
    pub session: FloatingTransformSession,
    pub mode: TransformMode,
    pub drag_mode: TransformDragMode,
    pub drag_start_doc: Pos2,
    pub drag_start_transform: Transform2D,
    pub drag_start_quad: [[f32; 2]; 4],
    pub drag_start_warp: Option<[[f32; 2]; 16]>,
    pub drag_warp_point: Option<usize>,
    pub drag_start_angle: f32,
    /// Rotation / reference pivot in document coordinates (freely draggable or snapped to 3×3 anchor).
    pub pivot_doc: [f32; 2],
    /// Selected 3×3 anchor when the pivot is bound to a standard box point (`None` when dragged freely).
    pub pivot_anchor: Option<UiAnchor3x3>,
    /// Pivot position at drag start so translations carry the pivot along smoothly.
    pub drag_start_pivot: [f32; 2],
    /// Live rotation HUD tracking (pointer position in screen space + Shift snap state).
    pub live_rotate_pointer: Option<Pos2>,
    pub live_rotate_snapped: bool,
    /// Maintain aspect ratio by default on corner drags & W/H numeric edits (Shift toggles).
    pub aspect_lock: bool,
    pub warp_preset: WarpPreset,
    pub warp_bend: f32,
    /// `true` when this session originated from a non-destructive Floating Paste (`Ctrl+V` / `Ctrl+Shift+V`).
    pub is_pasted: bool,
    /// History label used when committing this transform session.
    pub commit_label: String,
    /// When transforming a Vector layer (`LayerNodeKind::Vector`), stores
    /// `(before_all_items, target_item_ids)` so preview/commit/cancel operate directly on
    /// vector geometry without rasterizing.
    pub vector_target: Option<(Vec<painter_core::engine::VectorShapeItem>, Vec<u64>)>,
}

impl FreeTransformState {
    pub fn new(session: FloatingTransformSession) -> Self {
        Self::with_origin(session, false, "Free Transform", None)
    }

    pub fn new_pasted(session: FloatingTransformSession, label: impl Into<String>) -> Self {
        Self::with_origin(session, true, label, None)
    }

    pub fn new_vector(
        session: FloatingTransformSession,
        before_items: Vec<painter_core::engine::VectorShapeItem>,
        target_ids: Vec<u64>,
    ) -> Self {
        Self::with_origin(
            session,
            false,
            "Free Transform",
            Some((before_items, target_ids)),
        )
    }

    fn with_origin(
        session: FloatingTransformSession,
        is_pasted: bool,
        label: impl Into<String>,
        vector_target: Option<(Vec<painter_core::engine::VectorShapeItem>, Vec<u64>)>,
    ) -> Self {
        let drag_start_transform = session.transform;
        let drag_start_quad = session.current_corners();
        let pivot_doc = [session.transform.center_x, session.transform.center_y];
        Self {
            session,
            mode: TransformMode::Free,
            drag_mode: TransformDragMode::None,
            drag_start_doc: Pos2::ZERO,
            drag_start_transform,
            drag_start_quad,
            drag_start_warp: None,
            drag_warp_point: None,
            drag_start_angle: 0.0,
            pivot_doc,
            pivot_anchor: Some(UiAnchor3x3::Center),
            drag_start_pivot: pivot_doc,
            live_rotate_pointer: None,
            live_rotate_snapped: false,
            aspect_lock: true,
            warp_preset: WarpPreset::Custom,
            warp_bend: 50.0,
            is_pasted,
            commit_label: label.into(),
            vector_target,
        }
    }

    /// Evaluate one of the 9 standard reference points on `corners = [TL, TR, BR, BL]`.
    pub fn quad_anchor_point(corners: [[f32; 2]; 4], anchor: UiAnchor3x3) -> [f32; 2] {
        let (u, v) = anchor.factors();
        let top = [
            corners[0][0] + (corners[1][0] - corners[0][0]) * u,
            corners[0][1] + (corners[1][1] - corners[0][1]) * u,
        ];
        let bot = [
            corners[3][0] + (corners[2][0] - corners[3][0]) * u,
            corners[3][1] + (corners[2][1] - corners[3][1]) * u,
        ];
        [
            top[0] + (bot[0] - top[0]) * v,
            top[1] + (bot[1] - top[1]) * v,
        ]
    }

    /// Snap the rotation pivot to one of the 9 standard box anchor points.
    pub fn set_pivot_anchor(&mut self, anchor: UiAnchor3x3) {
        self.pivot_anchor = Some(anchor);
        self.pivot_doc = Self::quad_anchor_point(self.session.current_corners(), anchor);
    }

    /// Reset the rotation pivot back to the center of the transform box.
    pub fn reset_pivot_to_center(&mut self) {
        self.set_pivot_anchor(UiAnchor3x3::Center);
    }

    /// Keep `pivot_doc` aligned with `pivot_anchor` after box dimensions change.
    pub fn sync_pivot_to_anchor(&mut self) {
        if let Some(anchor) = self.pivot_anchor {
            self.pivot_doc = Self::quad_anchor_point(self.session.current_corners(), anchor);
        }
    }

    /// Switch transform mode (Patchy rule: clicking the already-active mode returns to Free).
    pub fn set_mode(&mut self, next: TransformMode) {
        let resolved = if self.mode == next && next != TransformMode::Free {
            TransformMode::Free
        } else {
            next
        };
        let cur_quad = self.session.current_corners();
        self.mode = resolved;
        self.drag_mode = TransformDragMode::None;
        self.drag_warp_point = None;
        match resolved {
            TransformMode::Free => {
                self.session.warp_grid = None;
                self.session.custom_quad = None;
            }
            TransformMode::Skew | TransformMode::Distort | TransformMode::Perspective => {
                self.session.warp_grid = None;
                self.session.custom_quad = Some(cur_quad);
            }
            TransformMode::Warp => {
                self.session.custom_quad = Some(cur_quad);
                if self.session.warp_grid.is_none() {
                    self.session.warp_grid = Some(warp_grid_from_quad(cur_quad));
                }
            }
        }
    }

    /// Translate the active transform (including `custom_quad` / `warp_grid` and `pivot_doc`) by `(dx, dy)`.
    pub fn translate_by(&mut self, dx: f32, dy: f32) {
        self.session.transform.center_x += dx;
        self.session.transform.center_y += dy;
        self.pivot_doc[0] += dx;
        self.pivot_doc[1] += dy;
        if let Some(q) = self.session.custom_quad.as_mut() {
            for p in q.iter_mut() {
                p[0] += dx;
                p[1] += dy;
            }
        }
        if let Some(grid) = self.session.warp_grid.as_mut() {
            for p in grid.iter_mut() {
                p[0] += dx;
                p[1] += dy;
            }
        }
    }

    /// Rotate the active transform (including `custom_quad` / `warp_grid` if present) around `self.pivot_doc`.
    pub fn rotate_by(&mut self, delta_rad: f32) {
        let [px, py] = self.pivot_doc;
        let (sin_a, cos_a) = delta_rad.sin_cos();
        let rx = self.session.transform.center_x - px;
        let ry = self.session.transform.center_y - py;
        self.session.transform.center_x = px + rx * cos_a - ry * sin_a;
        self.session.transform.center_y = py + rx * sin_a + ry * cos_a;
        self.session.transform.angle_rad += delta_rad;
        if let Some(q) = self.session.custom_quad.as_mut() {
            for p in q.iter_mut() {
                let rx = p[0] - px;
                let ry = p[1] - py;
                p[0] = px + rx * cos_a - ry * sin_a;
                p[1] = py + rx * sin_a + ry * cos_a;
            }
        }
        if let Some(grid) = self.session.warp_grid.as_mut() {
            for p in grid.iter_mut() {
                let rx = p[0] - px;
                let ry = p[1] - py;
                p[0] = px + rx * cos_a - ry * sin_a;
                p[1] = py + rx * sin_a + ry * cos_a;
            }
        }
    }

    /// Apply the selected [`WarpPreset`] and `warp_bend` to the current base quad.
    pub fn apply_warp_preset(&mut self) {
        let base_quad = self
            .session
            .custom_quad
            .unwrap_or_else(|| self.session.current_corners());
        self.session.warp_grid = Some(warp_grid_for_preset(
            base_quad,
            self.warp_preset,
            self.warp_bend,
        ));
    }
}

/// Interactive Move Tool (`V`) drag session state held by `PainterGuiApp`.
#[allow(dead_code)]
pub struct MoveToolDragState {
    pub session: FloatingTransformSession,
    pub start_doc: Pos2,
    pub start_center: (f32, f32),
}

fn point_in_quad(pt: Pos2, q: [Pos2; 4]) -> bool {
    // Winding / cross-product test (works for both CW and CCW quads, including flipped)
    let mut pos = 0;
    let mut neg = 0;
    for i in 0..4 {
        let a = q[i];
        let b = q[(i + 1) % 4];
        let cross = (b.x - a.x) * (pt.y - a.y) - (b.y - a.y) * (pt.x - a.x);
        if cross > 0.0 {
            pos += 1;
        } else if cross < 0.0 {
            neg += 1;
        }
    }
    pos == 0 || neg == 0
}

/// Hit-test transform handles in screen space (`corners` = `[TL, TR, BR, BL]`).
/// When `anywhere_outside_rotates` is `true` (active Free Transform session), any point outside
/// the box initiates rotation; when `false` (passive Move `Show Transform Controls`), rotation
/// only triggers on the top rotation knob or within a 26px outer corner halo so clicking elsewhere
/// on the canvas still selects/marquees layers normally.
pub fn hit_test_transform_handle_with_pivot(
    pointer: Pos2,
    corners: [Pos2; 4],
    pivot_screen: Option<Pos2>,
    anywhere_outside_rotates: bool,
) -> TransformDragMode {
    let hit_r = 12.0;
    // Pick closest corner within hit radius first
    let mut best_corner: Option<(usize, f32)> = None;
    for (idx, &c) in corners.iter().enumerate() {
        let d = pointer.distance(c);
        if d <= hit_r && best_corner.is_none_or(|(_, bd)| d < bd) {
            best_corner = Some((idx, d));
        }
    }
    if let Some((idx, _)) = best_corner {
        return TransformDragMode::ScaleCorner(idx);
    }
    // Then closest edge midpoint within hit radius
    let mut best_edge: Option<(usize, f32)> = None;
    for idx in 0..4 {
        let a = corners[idx];
        let b = corners[(idx + 1) % 4];
        let mid = Pos2::new((a.x + b.x) * 0.5, (a.y + b.y) * 0.5);
        let d = pointer.distance(mid);
        if d <= hit_r && best_edge.is_none_or(|(_, bd)| d < bd) {
            best_edge = Some((idx, d));
        }
    }
    if let Some((idx, _)) = best_edge {
        return TransformDragMode::ScaleEdge(idx);
    }
    // Top rotation knob (22px outward from top edge midpoint)
    let top_mid = Pos2::new(
        (corners[0].x + corners[1].x) * 0.5,
        (corners[0].y + corners[1].y) * 0.5,
    );
    let top_vec = corners[1] - corners[0];
    let top_len = top_vec.length().max(1e-3);
    let normal = Vec2::new(top_vec.y / top_len, -top_vec.x / top_len);
    let rot_knob = top_mid + normal * 22.0;
    if pointer.distance(rot_knob) <= hit_r {
        return TransformDragMode::Rotate;
    }
    // Draggable pivot reticle (takes priority over Translate inside the quad)
    if let Some(pv) = pivot_screen
        && pointer.distance(pv) <= 10.0
    {
        return TransformDragMode::MovePivot;
    }

    if point_in_quad(pointer, corners) {
        TransformDragMode::Translate
    } else if anywhere_outside_rotates {
        TransformDragMode::Rotate
    } else {
        // Passive Move / Vector OBB box: allow rotate only in a tight outer halo around corners
        for &c in &corners {
            if pointer.distance(c) <= 26.0 {
                return TransformDragMode::Rotate;
            }
        }
        TransformDragMode::None
    }
}

pub fn hit_test_transform_handle_ex(
    pointer: Pos2,
    corners: [Pos2; 4],
    anywhere_outside_rotates: bool,
) -> TransformDragMode {
    hit_test_transform_handle_with_pivot(pointer, corners, None, anywhere_outside_rotates)
}

/// Hit-test transform handles for an active Free Transform (`Ctrl+T`) session.
pub fn hit_test_transform_handle(pointer: Pos2, corners: [Pos2; 4]) -> TransformDragMode {
    hit_test_transform_handle_ex(pointer, corners, true)
}

fn resize_cursor_for_direction(dir: Vec2) -> CursorIcon {
    if dir.length_sq() < 1e-4 {
        return CursorIcon::ResizeNwSe;
    }
    let mut deg = dir.y.atan2(dir.x).to_degrees().rem_euclid(180.0);
    if deg >= 157.5 {
        deg -= 180.0;
    }
    if deg < 22.5 {
        CursorIcon::ResizeHorizontal
    } else if deg < 67.5 {
        CursorIcon::ResizeNwSe
    } else if deg < 112.5 {
        CursorIcon::ResizeVertical
    } else {
        CursorIcon::ResizeNeSw
    }
}

pub fn cursor_for_transform_mode_oriented(
    mode: TransformDragMode,
    corners: [Pos2; 4],
) -> CursorIcon {
    let center = Pos2::new(
        (corners[0].x + corners[1].x + corners[2].x + corners[3].x) * 0.25,
        (corners[0].y + corners[1].y + corners[2].y + corners[3].y) * 0.25,
    );
    match mode {
        TransformDragMode::Translate => CursorIcon::Grab,
        TransformDragMode::ScaleCorner(idx) => {
            resize_cursor_for_direction(corners[idx.min(3)] - center)
        }
        TransformDragMode::ScaleEdge(edge) => {
            let a = corners[edge % 4];
            let b = corners[(edge + 1) % 4];
            let mid = Pos2::new((a.x + b.x) * 0.5, (a.y + b.y) * 0.5);
            resize_cursor_for_direction(mid - center)
        }
        TransformDragMode::Rotate => CursorIcon::Alias,
        TransformDragMode::MovePivot => CursorIcon::Crosshair,
        TransformDragMode::None => CursorIcon::Default,
    }
}

/// Apply pointer drag in document coordinates to a `Transform2D` with Photoshop/Patchy ergonomics:
/// - Anchors the **opposite** corner/edge by default (hold `Alt` to scale symmetrically from center).
/// - Corner drags respect `aspect_lock` by default (`Shift` temporarily toggles proportional/free).
/// - `Shift` on Translate locks to horizontal/vertical axis; `Shift` on Rotate snaps to 15° steps.
#[allow(clippy::too_many_arguments)]
pub fn apply_transform_drag(
    base_rect: PixelRect,
    start_tf: Transform2D,
    mode: TransformDragMode,
    start_doc: Pos2,
    curr_doc: Pos2,
    start_angle: f32,
    shift_down: bool,
    alt_down: bool,
    aspect_lock: bool,
) -> Transform2D {
    apply_transform_drag_with_pivot(
        base_rect,
        start_tf,
        mode,
        start_doc,
        curr_doc,
        start_angle,
        [start_tf.center_x, start_tf.center_y],
        shift_down,
        alt_down,
        aspect_lock,
    )
}

#[allow(clippy::too_many_arguments)]
pub fn apply_transform_drag_with_pivot(
    base_rect: PixelRect,
    start_tf: Transform2D,
    mode: TransformDragMode,
    start_doc: Pos2,
    curr_doc: Pos2,
    start_angle: f32,
    pivot_doc: [f32; 2],
    shift_down: bool,
    alt_down: bool,
    aspect_lock: bool,
) -> Transform2D {
    let mut tf = start_tf;
    let base_w = base_rect.width().max(1) as f32;
    let base_h = base_rect.height().max(1) as f32;
    let half_w = base_w * start_tf.scale_x * 0.5;
    let half_h = base_h * start_tf.scale_y * 0.5;
    let (sin_a, cos_a) = start_tf.angle_rad.sin_cos();

    let to_local = |p: Pos2| -> (f32, f32) {
        let dx = p.x - start_tf.center_x;
        let dy = p.y - start_tf.center_y;
        (dx * cos_a + dy * sin_a, -dx * sin_a + dy * cos_a)
    };
    let local_to_doc = |lx: f32, ly: f32| -> (f32, f32) {
        (
            start_tf.center_x + lx * cos_a - ly * sin_a,
            start_tf.center_y + lx * sin_a + ly * cos_a,
        )
    };

    match mode {
        TransformDragMode::None | TransformDragMode::MovePivot => {}
        TransformDragMode::Translate => {
            let mut dx = curr_doc.x - start_doc.x;
            let mut dy = curr_doc.y - start_doc.y;
            if shift_down {
                if dx.abs() >= dy.abs() {
                    dy = 0.0;
                } else {
                    dx = 0.0;
                }
            }
            tf.center_x = start_tf.center_x + dx;
            tf.center_y = start_tf.center_y + dy;
        }
        TransformDragMode::Rotate => {
            let cur_angle = (curr_doc.y - pivot_doc[1]).atan2(curr_doc.x - pivot_doc[0]);
            let mut next = start_tf.angle_rad + (cur_angle - start_angle);
            if shift_down {
                let step = 15.0_f32.to_radians();
                next = (next / step).round() * step;
            }
            let delta = next - start_tf.angle_rad;
            let (sin_d, cos_d) = delta.sin_cos();
            let rx = start_tf.center_x - pivot_doc[0];
            let ry = start_tf.center_y - pivot_doc[1];
            tf.center_x = pivot_doc[0] + rx * cos_d - ry * sin_d;
            tf.center_y = pivot_doc[1] + rx * sin_d + ry * cos_d;
            tf.angle_rad = next;
        }
        TransformDragMode::ScaleCorner(corner) => {
            let (csx, csy): (f32, f32) = match corner {
                0 => (-1.0, -1.0), // TL
                1 => (1.0, -1.0),  // TR
                2 => (1.0, 1.0),   // BR
                _ => (-1.0, 1.0),  // BL
            };
            let (start_lx, start_ly) = to_local(start_doc);
            let (curr_lx, curr_ly) = to_local(curr_doc);
            let delta_lx = curr_lx - start_lx;
            let delta_ly = curr_ly - start_ly;
            let keep_aspect = aspect_lock ^ shift_down;

            if alt_down {
                // Scale symmetrically from center (grab-offset compensated)
                let new_half_w = (half_w + delta_lx * csx).max(base_w * 0.01);
                let new_half_h = (half_h + delta_ly * csy).max(base_h * 0.01);
                let mut sx = (new_half_w * 2.0 / base_w).clamp(0.02, 32.0);
                let mut sy = (new_half_h * 2.0 / base_h).clamp(0.02, 32.0);
                if keep_aspect {
                    let ratio = start_tf.scale_x.max(1e-4) / start_tf.scale_y.max(1e-4);
                    let u = if (sx / start_tf.scale_x.max(1e-4) - 1.0).abs()
                        >= (sy / start_tf.scale_y.max(1e-4) - 1.0).abs()
                    {
                        sx / ratio
                    } else {
                        sy
                    };
                    sx = (u * ratio).clamp(0.02, 32.0);
                    sy = u.clamp(0.02, 32.0);
                }
                tf.scale_x = sx;
                tf.scale_y = sy;
            } else {
                // Anchor the opposite corner in document space!
                let opp_lx = -csx * half_w;
                let opp_ly = -csy * half_h;
                let new_w = (half_w * 2.0 + delta_lx * csx).max(base_w * 0.02);
                let new_h = (half_h * 2.0 + delta_ly * csy).max(base_h * 0.02);
                let mut sx = (new_w / base_w).clamp(0.02, 32.0);
                let mut sy = (new_h / base_h).clamp(0.02, 32.0);
                if keep_aspect {
                    let ratio = start_tf.scale_x.max(1e-4) / start_tf.scale_y.max(1e-4);
                    let u = if (sx / start_tf.scale_x.max(1e-4) - 1.0).abs()
                        >= (sy / start_tf.scale_y.max(1e-4) - 1.0).abs()
                    {
                        sx / ratio
                    } else {
                        sy
                    };
                    sx = (u * ratio).clamp(0.02, 32.0);
                    sy = u.clamp(0.02, 32.0);
                }
                let final_half_w = base_w * sx * 0.5;
                let final_half_h = base_h * sy * 0.5;
                let (cx, cy) =
                    local_to_doc(opp_lx + csx * final_half_w, opp_ly + csy * final_half_h);
                tf.center_x = cx;
                tf.center_y = cy;
                tf.scale_x = sx;
                tf.scale_y = sy;
            }
        }
        TransformDragMode::ScaleEdge(edge) => {
            let (start_lx, start_ly) = to_local(start_doc);
            let (curr_lx, curr_ly) = to_local(curr_doc);
            let delta_lx = curr_lx - start_lx;
            let delta_ly = curr_ly - start_ly;
            match edge {
                0 | 2 => {
                    // 0 = Top (-Y), 2 = Bottom (+Y)
                    let sign = if edge == 0 { -1.0 } else { 1.0 };
                    if alt_down {
                        let new_half_h = (half_h + delta_ly * sign).max(base_h * 0.01);
                        tf.scale_y = (new_half_h * 2.0 / base_h).clamp(0.02, 32.0);
                    } else {
                        let opp_ly = -sign * half_h;
                        let new_h = (half_h * 2.0 + delta_ly * sign).max(base_h * 0.02);
                        let sy = (new_h / base_h).clamp(0.02, 32.0);
                        let (cx, cy) = local_to_doc(0.0, opp_ly + sign * (base_h * sy * 0.5));
                        tf.center_x = cx;
                        tf.center_y = cy;
                        tf.scale_y = sy;
                    }
                    if shift_down {
                        let ratio = start_tf.scale_x.max(1e-4) / start_tf.scale_y.max(1e-4);
                        tf.scale_x = (tf.scale_y * ratio).clamp(0.02, 32.0);
                    }
                }
                _ => {
                    // 1 = Right (+X), 3 = Left (-X)
                    let sign = if edge == 1 { 1.0 } else { -1.0 };
                    if alt_down {
                        let new_half_w = (half_w + delta_lx * sign).max(base_w * 0.01);
                        tf.scale_x = (new_half_w * 2.0 / base_w).clamp(0.02, 32.0);
                    } else {
                        let opp_lx = -sign * half_w;
                        let new_w = (half_w * 2.0 + delta_lx * sign).max(base_w * 0.02);
                        let sx = (new_w / base_w).clamp(0.02, 32.0);
                        let (cx, cy) = local_to_doc(opp_lx + sign * (base_w * sx * 0.5), 0.0);
                        tf.center_x = cx;
                        tf.center_y = cy;
                        tf.scale_x = sx;
                    }
                    if shift_down {
                        let ratio = start_tf.scale_y.max(1e-4) / start_tf.scale_x.max(1e-4);
                        tf.scale_y = (tf.scale_x * ratio).clamp(0.02, 32.0);
                    }
                }
            }
        }
    }

    tf
}

/// Normalize a 2D vector `[x, y]`, falling back to `fallback` if degenerate.
fn normalize_axis(v: [f32; 2], fallback: [f32; 2]) -> [f32; 2] {
    let len = (v[0] * v[0] + v[1] * v[1]).sqrt();
    if len > 1e-4 {
        [v[0] / len, v[1] / len]
    } else {
        fallback
    }
}

/// Apply pointer drag to a 4-corner projective quad `[TL, TR, BR, BL]` for **Skew**, **Distort**,
/// or **Perspective** transform modes (matching Photoshop / Patchy behavior).
#[allow(clippy::too_many_arguments, dead_code)]
pub fn apply_quad_transform_drag(
    start_quad: [[f32; 2]; 4],
    mode: TransformMode,
    handle: TransformDragMode,
    start_doc: Pos2,
    curr_doc: Pos2,
    start_angle: f32,
    shift_down: bool,
) -> [[f32; 2]; 4] {
    let cx = (start_quad[0][0] + start_quad[1][0] + start_quad[2][0] + start_quad[3][0]) * 0.25;
    let cy = (start_quad[0][1] + start_quad[1][1] + start_quad[2][1] + start_quad[3][1]) * 0.25;
    apply_quad_transform_drag_with_pivot(
        start_quad,
        mode,
        handle,
        start_doc,
        curr_doc,
        start_angle,
        [cx, cy],
        shift_down,
    )
}

#[allow(clippy::too_many_arguments)]
pub fn apply_quad_transform_drag_with_pivot(
    start_quad: [[f32; 2]; 4],
    mode: TransformMode,
    handle: TransformDragMode,
    start_doc: Pos2,
    curr_doc: Pos2,
    start_angle: f32,
    pivot_doc: [f32; 2],
    shift_down: bool,
) -> [[f32; 2]; 4] {
    let mut q = start_quad;
    let dx = curr_doc.x - start_doc.x;
    let dy = curr_doc.y - start_doc.y;

    match handle {
        TransformDragMode::None | TransformDragMode::MovePivot => {}
        TransformDragMode::Rotate => {
            let [cx, cy] = pivot_doc;
            let cur_angle = (curr_doc.y - cy).atan2(curr_doc.x - cx);
            let mut delta = cur_angle - start_angle;
            if shift_down {
                let step = 15.0_f32.to_radians();
                delta = (delta / step).round() * step;
            }
            let (sin_a, cos_a) = delta.sin_cos();
            for p in &mut q {
                let rx = p[0] - cx;
                let ry = p[1] - cy;
                p[0] = cx + rx * cos_a - ry * sin_a;
                p[1] = cy + rx * sin_a + ry * cos_a;
            }
        }
        TransformDragMode::Translate => {
            let (mut tx, mut ty) = (dx, dy);
            if shift_down {
                if tx.abs() >= ty.abs() {
                    ty = 0.0;
                } else {
                    tx = 0.0;
                }
            }
            for p in &mut q {
                p[0] += tx;
                p[1] += ty;
            }
        }
        TransformDragMode::ScaleCorner(idx) => {
            let i = idx.min(3);
            let (horiz_pair, vert_pair) = match i {
                0 => (1, 3),
                1 => (0, 2),
                2 => (3, 1),
                _ => (2, 0),
            };
            let axis_h = normalize_axis(
                [q[horiz_pair][0] - q[i][0], q[horiz_pair][1] - q[i][1]],
                [1.0, 0.0],
            );
            let axis_v = normalize_axis(
                [q[vert_pair][0] - q[i][0], q[vert_pair][1] - q[i][1]],
                [0.0, 1.0],
            );
            let proj_h = dx * axis_h[0] + dy * axis_h[1];
            let proj_v = dx * axis_v[0] + dy * axis_v[1];

            match mode {
                TransformMode::Distort => {
                    q[i][0] += dx;
                    q[i][1] += dy;
                }
                TransformMode::Skew => {
                    // Constrain corner along the dominant adjacent edge axis (works at any rotation)
                    if proj_h.abs() >= proj_v.abs() {
                        q[i][0] += axis_h[0] * proj_h;
                        q[i][1] += axis_h[1] * proj_h;
                    } else {
                        q[i][0] += axis_v[0] * proj_v;
                        q[i][1] += axis_v[1] * proj_v;
                    }
                }
                TransformMode::Perspective => {
                    // Mirror the delta symmetrically on the adjacent corner along the dominant edge axis
                    if proj_h.abs() >= proj_v.abs() {
                        q[i][0] += axis_h[0] * proj_h;
                        q[i][1] += axis_h[1] * proj_h;
                        q[horiz_pair][0] -= axis_h[0] * proj_h;
                        q[horiz_pair][1] -= axis_h[1] * proj_h;
                    } else {
                        q[i][0] += axis_v[0] * proj_v;
                        q[i][1] += axis_v[1] * proj_v;
                        q[vert_pair][0] -= axis_v[0] * proj_v;
                        q[vert_pair][1] -= axis_v[1] * proj_v;
                    }
                }
                _ => {}
            }
        }
        TransformDragMode::ScaleEdge(edge) => {
            let (a, b, fallback) = match edge {
                0 => (0, 1, [1.0, 0.0]), // Top
                1 => (1, 2, [0.0, 1.0]), // Right
                2 => (2, 3, [1.0, 0.0]), // Bottom
                _ => (3, 0, [0.0, 1.0]), // Left
            };
            match mode {
                TransformMode::Distort => {
                    q[a][0] += dx;
                    q[a][1] += dy;
                    q[b][0] += dx;
                    q[b][1] += dy;
                }
                TransformMode::Skew | TransformMode::Perspective => {
                    // Slide the edge parallel to itself (pure shear at any rotation angle)
                    let edge_axis =
                        normalize_axis([q[b][0] - q[a][0], q[b][1] - q[a][1]], fallback);
                    let proj = dx * edge_axis[0] + dy * edge_axis[1];
                    q[a][0] += edge_axis[0] * proj;
                    q[a][1] += edge_axis[1] * proj;
                    q[b][0] += edge_axis[0] * proj;
                    q[b][1] += edge_axis[1] * proj;
                }
                _ => {}
            }
        }
    }
    q
}

/// Hit-test the 16 control points of a 4×4 bicubic Bézier warp mesh in screen space.
pub fn hit_test_warp_control_point(
    pointer: Pos2,
    grid: &[[f32; 2]; 16],
    tf: &CanvasViewTransform,
) -> Option<usize> {
    let mut best: Option<(usize, f32)> = None;
    for (idx, p) in grid.iter().enumerate() {
        let sp = tf.map_to_widget(Pos2::new(p[0], p[1]));
        let dist = pointer.distance(sp);
        if dist <= 12.0 && best.is_none_or(|(_, bd)| dist < bd) {
            best = Some((idx, dist));
        }
    }
    best.map(|(idx, _)| idx)
}

/// Paint the curved 3×3 Bézier Warp grid and its 16 draggable control points on the canvas.
pub fn paint_warp_overlay(
    painter: &egui::Painter,
    tf: &CanvasViewTransform,
    grid: &[[f32; 2]; 16],
    accent: egui::Color32,
) {
    let grid_stroke = egui::Stroke::new(1.0, accent);
    let sub_stroke = egui::Stroke::new(
        1.0,
        egui::Color32::from_rgba_unmultiplied(accent.r(), accent.g(), accent.b(), 145),
    );
    const SAMPLES: usize = 20;

    // Horizontal iso-curves (v = 0, 1/3, 2/3, 1)
    for row in 0..=3 {
        let v = row as f32 / 3.0;
        let stroke = if row == 0 || row == 3 {
            grid_stroke
        } else {
            sub_stroke
        };
        let mut prev = None;
        for s in 0..=SAMPLES {
            let u = s as f32 / SAMPLES as f32;
            let p = eval_warp_grid(grid, u, v);
            let sp = tf.map_to_widget(Pos2::new(p[0], p[1]));
            if let Some(pp) = prev {
                painter.line_segment([pp, sp], stroke);
            }
            prev = Some(sp);
        }
    }
    // Vertical iso-curves (u = 0, 1/3, 2/3, 1)
    for col in 0..=3 {
        let u = col as f32 / 3.0;
        let stroke = if col == 0 || col == 3 {
            grid_stroke
        } else {
            sub_stroke
        };
        let mut prev = None;
        for s in 0..=SAMPLES {
            let v = s as f32 / SAMPLES as f32;
            let p = eval_warp_grid(grid, u, v);
            let sp = tf.map_to_widget(Pos2::new(p[0], p[1]));
            if let Some(pp) = prev {
                painter.line_segment([pp, sp], stroke);
            }
            prev = Some(sp);
        }
    }

    // Draw tangent handle stems from the 4 corners to their adjacent control points
    let stems = [
        (0, 1),
        (0, 4),
        (3, 2),
        (3, 7),
        (12, 8),
        (12, 13),
        (15, 11),
        (15, 14),
    ];
    for (a, b) in stems {
        let pa = tf.map_to_widget(Pos2::new(grid[a][0], grid[a][1]));
        let pb = tf.map_to_widget(Pos2::new(grid[b][0], grid[b][1]));
        painter.line_segment([pa, pb], sub_stroke);
    }

    // Draw all 16 control handles (squares for 4 corners, circles for tangents & interior points)
    for (idx, p) in grid.iter().enumerate() {
        let sp = tf.map_to_widget(Pos2::new(p[0], p[1]));
        let is_corner = matches!(idx, 0 | 3 | 12 | 15);
        if is_corner {
            let r = egui::Rect::from_center_size(sp, egui::Vec2::splat(7.5));
            painter.rect_filled(r, egui::CornerRadius::ZERO, egui::Color32::WHITE);
            painter.rect_stroke(
                r,
                egui::CornerRadius::ZERO,
                grid_stroke,
                egui::StrokeKind::Inside,
            );
        } else {
            painter.circle_filled(sp, 3.8, egui::Color32::WHITE);
            painter.circle_stroke(sp, 3.8, grid_stroke);
        }
    }
}

#[cfg(test)]
mod transform_tests {
    use super::*;

    #[test]
    fn hit_test_all_eight_handles_and_rotate() {
        let corners = [
            Pos2::new(100.0, 100.0), // TL
            Pos2::new(300.0, 100.0), // TR
            Pos2::new(300.0, 200.0), // BR
            Pos2::new(100.0, 200.0), // BL
        ];
        for (i, &c) in corners.iter().enumerate() {
            assert_eq!(
                hit_test_transform_handle(c + Vec2::new(5.0, -5.0), corners),
                TransformDragMode::ScaleCorner(i)
            );
        }
        let edges = [
            Pos2::new(200.0, 100.0), // Top
            Pos2::new(300.0, 150.0), // Right
            Pos2::new(200.0, 200.0), // Bottom
            Pos2::new(100.0, 150.0), // Left
        ];
        for (i, &e) in edges.iter().enumerate() {
            assert_eq!(
                hit_test_transform_handle(e, corners),
                TransformDragMode::ScaleEdge(i)
            );
        }
        assert_eq!(
            hit_test_transform_handle(Pos2::new(200.0, 150.0), corners),
            TransformDragMode::Translate
        );
        assert_eq!(
            hit_test_transform_handle(Pos2::new(350.0, 150.0), corners),
            TransformDragMode::Rotate
        );
    }

    #[test]
    fn free_transform_all_four_corners_scale_outward_even_when_flipped() {
        let base = PixelRect {
            x0: 0,
            y0: 0,
            x1: 100,
            y1: 100,
        };
        let start_tf = Transform2D {
            center_x: 150.0,
            center_y: 150.0,
            scale_x: 1.0,
            scale_y: 1.0,
            angle_rad: 0.0,
            flip_h: true,
            flip_v: true,
        };
        let corners = start_tf.corners(100.0, 100.0);
        // Visual corners must remain [TL, TR, BR, BL] even when flipped
        assert_eq!(corners[0], [100.0, 100.0]);
        assert_eq!(corners[1], [200.0, 100.0]);
        assert_eq!(corners[2], [200.0, 200.0]);
        assert_eq!(corners[3], [100.0, 200.0]);

        let outward = [(-20.0, -20.0), (20.0, -20.0), (20.0, 20.0), (-20.0, 20.0)];
        for (idx, (dx, dy)) in outward.into_iter().enumerate() {
            let start = Pos2::new(corners[idx][0], corners[idx][1]);
            let end = start + Vec2::new(dx, dy);
            let next = apply_transform_drag(
                base,
                start_tf,
                TransformDragMode::ScaleCorner(idx),
                start,
                end,
                0.0,
                false,
                false,
                false,
            );
            assert!(
                (next.scale_x - 1.2).abs() < 1e-4 && (next.scale_y - 1.2).abs() < 1e-4,
                "corner {idx} failed to scale outward: {next:?}"
            );
        }
    }

    #[test]
    fn skew_edge_and_corner_and_rotate_work_at_any_angle() {
        // 90° rotated quad: top edge (0->1) runs vertically downward
        let rotated_quad = [
            [200.0, 100.0], // TL (top-right visually)
            [200.0, 200.0], // TR (bottom-right visually)
            [100.0, 200.0], // BR
            [100.0, 100.0], // BL
        ];
        // Dragging edge 0 along its own vertical direction (+30 in Y) must skew it!
        let skewed = apply_quad_transform_drag(
            rotated_quad,
            TransformMode::Skew,
            TransformDragMode::ScaleEdge(0),
            Pos2::new(200.0, 150.0),
            Pos2::new(200.0, 180.0),
            0.0,
            false,
        );
        assert!((skewed[0][1] - 130.0).abs() < 1e-3);
        assert!((skewed[1][1] - 230.0).abs() < 1e-3);
        assert!((skewed[2][1] - 200.0).abs() < 1e-3);

        // Rotate handle in Skew mode rotates all 4 corners around centroid
        let axis_quad = [[0.0, 0.0], [100.0, 0.0], [100.0, 100.0], [0.0, 100.0]];
        let rot = apply_quad_transform_drag(
            axis_quad,
            TransformMode::Skew,
            TransformDragMode::Rotate,
            Pos2::new(150.0, 50.0),
            Pos2::new(50.0, 150.0),
            0.0,
            false,
        );
        // +90 deg CW around (50, 50) maps (0, 0) -> (100, 0)
        assert!((rot[0][0] - 100.0).abs() < 1e-3 && rot[0][1].abs() < 1e-3);
    }

    #[test]
    fn custom_pivot_hit_test_anchor_and_orbit_rotation() {
        let corners = [
            Pos2::new(100.0, 100.0),
            Pos2::new(200.0, 100.0),
            Pos2::new(200.0, 200.0),
            Pos2::new(100.0, 200.0),
        ];
        let pivot = Pos2::new(150.0, 150.0);
        // Pivot reticle wins over Translate inside the quad
        assert_eq!(
            hit_test_transform_handle_with_pivot(
                Pos2::new(152.0, 148.0),
                corners,
                Some(pivot),
                true
            ),
            TransformDragMode::MovePivot
        );
        // Visual rotation handle 22px above top midpoint hits Rotate
        assert_eq!(
            hit_test_transform_handle_with_pivot(
                Pos2::new(150.0, 78.0),
                corners,
                Some(pivot),
                false
            ),
            TransformDragMode::Rotate
        );

        // 3×3 anchor point evaluation
        let doc_corners = [
            [100.0, 100.0],
            [200.0, 100.0],
            [200.0, 200.0],
            [100.0, 200.0],
        ];
        assert_eq!(
            FreeTransformState::quad_anchor_point(doc_corners, UiAnchor3x3::TopLeft),
            [100.0, 100.0]
        );
        assert_eq!(
            FreeTransformState::quad_anchor_point(doc_corners, UiAnchor3x3::BottomRight),
            [200.0, 200.0]
        );

        // Rotating +90° around TopLeft pivot (100, 100) orbits center (150, 150) -> (50, 150)
        let base = PixelRect {
            x0: 0,
            y0: 0,
            x1: 100,
            y1: 100,
        };
        let start_tf = Transform2D {
            center_x: 150.0,
            center_y: 150.0,
            scale_x: 1.0,
            scale_y: 1.0,
            angle_rad: 0.0,
            flip_h: false,
            flip_v: false,
        };
        let rotated = apply_transform_drag_with_pivot(
            base,
            start_tf,
            TransformDragMode::Rotate,
            Pos2::new(200.0, 100.0),
            Pos2::new(100.0, 200.0),
            0.0,
            [100.0, 100.0],
            false,
            false,
            true,
        );
        assert!((rotated.angle_rad - std::f32::consts::FRAC_PI_2).abs() < 1e-4);
        assert!((rotated.center_x - 50.0).abs() < 1e-3);
        assert!((rotated.center_y - 150.0).abs() < 1e-3);
    }
}
