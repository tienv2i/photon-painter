//! Image Size, Canvas Size, Crop Tool, Free Transform, and Move Tool state & UI helpers.
//!
//! Keeps `app.rs` clean and maintainable while integrating Tier 1 geometry engine
//! (`painter_core::engine`) and Tier 2 sharp studio controls (`painter_ui_components`).

use egui::{Color32, CornerRadius, CursorIcon, Painter, Pos2, Rect, Stroke, StrokeKind, Ui, Vec2};
use painter_core::engine::{FloatingTransformSession, PixelRect, Transform2D};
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
}

/// Interactive Free Transform (`Ctrl+T`) session state held by `PainterGuiApp`.
pub struct FreeTransformState {
    pub session: FloatingTransformSession,
    pub drag_mode: TransformDragMode,
    pub drag_start_doc: Pos2,
    pub drag_start_transform: Transform2D,
    pub drag_start_angle: f32,
}

impl FreeTransformState {
    pub fn new(session: FloatingTransformSession) -> Self {
        let drag_start_transform = session.transform;
        Self {
            session,
            drag_mode: TransformDragMode::None,
            drag_start_doc: Pos2::ZERO,
            drag_start_transform,
            drag_start_angle: 0.0,
        }
    }
}

/// Interactive Move Tool (`V`) drag session state held by `PainterGuiApp`.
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
pub fn hit_test_transform_handle(pointer: Pos2, corners: [Pos2; 4]) -> TransformDragMode {
    let hit_r = 10.0;
    for (idx, &c) in corners.iter().enumerate() {
        if pointer.distance(c) <= hit_r {
            return TransformDragMode::ScaleCorner(idx);
        }
    }
    for idx in 0..4 {
        let a = corners[idx];
        let b = corners[(idx + 1) % 4];
        let mid = Pos2::new((a.x + b.x) * 0.5, (a.y + b.y) * 0.5);
        if pointer.distance(mid) <= hit_r {
            return TransformDragMode::ScaleEdge(idx);
        }
    }
    if point_in_quad(pointer, corners) {
        TransformDragMode::Translate
    } else {
        TransformDragMode::Rotate
    }
}

pub fn cursor_for_transform_mode(mode: TransformDragMode) -> CursorIcon {
    match mode {
        TransformDragMode::Translate => CursorIcon::Grab,
        TransformDragMode::ScaleCorner(0 | 2) => CursorIcon::ResizeNwSe,
        TransformDragMode::ScaleCorner(_) => CursorIcon::ResizeNeSw,
        TransformDragMode::ScaleEdge(0 | 2) => CursorIcon::ResizeVertical,
        TransformDragMode::ScaleEdge(_) => CursorIcon::ResizeHorizontal,
        TransformDragMode::Rotate => CursorIcon::Alias,
        TransformDragMode::None => CursorIcon::Default,
    }
}

/// Apply pointer drag in document coordinates to a `Transform2D`.
pub fn apply_transform_drag(
    base_rect: PixelRect,
    start_tf: Transform2D,
    mode: TransformDragMode,
    start_doc: Pos2,
    curr_doc: Pos2,
    start_angle: f32,
    shift_down: bool,
) -> Transform2D {
    let mut tf = start_tf;
    let base_w = base_rect.width().max(1) as f32;
    let base_h = base_rect.height().max(1) as f32;

    match mode {
        TransformDragMode::None => {}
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
            let cur_angle = (curr_doc.y - start_tf.center_y).atan2(curr_doc.x - start_tf.center_x);
            let mut next = start_tf.angle_rad + (cur_angle - start_angle);
            if shift_down {
                let step = 15.0_f32.to_radians();
                next = (next / step).round() * step;
            }
            tf.angle_rad = next;
        }
        TransformDragMode::ScaleCorner(_) => {
            // Project pointer into transform-local coordinates (unrotated around center)
            let (sin_a, cos_a) = start_tf.angle_rad.sin_cos();
            let dx = curr_doc.x - start_tf.center_x;
            let dy = curr_doc.y - start_tf.center_y;
            let lx = (dx * cos_a + dy * sin_a).abs();
            let ly = (-dx * sin_a + dy * cos_a).abs();
            let mut sx = (lx / (base_w * 0.5)).clamp(0.02, 32.0);
            let mut sy = (ly / (base_h * 0.5)).clamp(0.02, 32.0);
            if shift_down {
                let ratio = start_tf.scale_x.max(1e-4) / start_tf.scale_y.max(1e-4);
                let uniform = (sx / ratio).max(sy);
                sx = (uniform * ratio).clamp(0.02, 32.0);
                sy = uniform.clamp(0.02, 32.0);
            }
            tf.scale_x = sx;
            tf.scale_y = sy;
        }
        TransformDragMode::ScaleEdge(edge) => {
            let (sin_a, cos_a) = start_tf.angle_rad.sin_cos();
            let dx = curr_doc.x - start_tf.center_x;
            let dy = curr_doc.y - start_tf.center_y;
            let lx = (dx * cos_a + dy * sin_a).abs();
            let ly = (-dx * sin_a + dy * cos_a).abs();
            match edge {
                0 | 2 => {
                    let sy = (ly / (base_h * 0.5)).clamp(0.02, 32.0);
                    tf.scale_y = sy;
                    if shift_down {
                        let ratio = start_tf.scale_x.max(1e-4) / start_tf.scale_y.max(1e-4);
                        tf.scale_x = (sy * ratio).clamp(0.02, 32.0);
                    }
                }
                _ => {
                    let sx = (lx / (base_w * 0.5)).clamp(0.02, 32.0);
                    tf.scale_x = sx;
                    if shift_down {
                        let ratio = start_tf.scale_y.max(1e-4) / start_tf.scale_x.max(1e-4);
                        tf.scale_y = (sx * ratio).clamp(0.02, 32.0);
                    }
                }
            }
        }
    }

    tf
}
