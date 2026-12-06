//! Manifest-driven plugin dialogs and the plugin manager.
use crate::{
    button::{ButtonVariant, sharp_button, sharp_icon_button, sharp_toggle_switch},
    chrome::{
        sharp_dropdown_tipped, sharp_menu_item, sharp_popup_frame, sharp_scrubber,
        sharp_section_frame,
    },
    dialog::{
        SharpDialogSpec, SharpDialogState, setting_row, sharp_checkbox, sharp_modal_dialog,
        sharp_modal_dialog_with_controls,
    },
    icons::PainterIcon,
    theme::sharp_palette,
};
use egui::{Align, Context, Layout, Ui, Vec2};
use painter_plugin_api::{JobProgress, Setting, SettingKind, Settings};

pub struct PluginLabels {
    pub menu: &'static str,
    pub manager: &'static str,
    pub install: &'static str,
    pub installing: &'static str,
    pub enabled: &'static str,
    pub disabled: &'static str,
    pub settings: &'static str,
    pub prepare: &'static str,
    pub preparing: &'static str,
    pub ready: &'static str,
    pub preview: &'static str,
    pub running: &'static str,
    pub downloading: &'static str,
    pub loading: &'static str,
    pub apply: &'static str,
    pub save: &'static str,
    pub close: &'static str,
    pub cancel: &'static str,
    pub remove: &'static str,
    pub toggle_preview: &'static str,
    pub reset: &'static str,
    pub mask_clear: &'static str,
    pub mask_soft: &'static str,
    pub mask_soft_short: &'static str,
    pub mask_brush_size: &'static str,
    pub mask_brush_tip: &'static str,
    pub mask_eraser_tip: &'static str,
    pub mask_rect_tip: &'static str,
    pub before_after_tip: &'static str,
    pub clipping_tip: &'static str,
    pub original_badge: &'static str,
    pub zoom_in: &'static str,
    pub zoom_out: &'static str,
    pub fit_view: &'static str,
    pub download: &'static str,
    pub delete: &'static str,
    pub installed: &'static str,
    pub not_installed: &'static str,
    pub refresh: &'static str,
}

impl PluginLabels {
    pub fn for_locale(vi: bool) -> Self {
        if vi {
            Self {
                menu: "Tiện ích",
                manager: "Quản lý tiện ích…",
                install: "Cài từ tệp…",
                installing: "Đang cài…",
                enabled: "Đang bật",
                disabled: "Đang tắt",
                settings: "Cài đặt",
                prepare: "Chuẩn bị",
                preparing: "Đang chuẩn bị…",
                ready: "Sẵn sàng",
                preview: "Xem trước",
                running: "Đang xử lý…",
                downloading: "Đang tải model…",
                loading: "Đang nạp model…",
                apply: "Áp dụng",
                save: "Lưu",
                close: "Đóng",
                cancel: "Hủy",
                remove: "Gỡ",
                toggle_preview: "Hiện xem trước",
                reset: "Đặt lại",
                mask_clear: "Xóa mask",
                mask_soft: "Cọ mềm",
                mask_soft_short: "Mềm",
                mask_brush_size: "Cỡ cọ",
                mask_brush_tip: "Cọ vẽ vùng chọn (B)",
                mask_eraser_tip: "Tẩy vùng chọn (E)",
                mask_rect_tip: "Tô vùng chọn chữ nhật (R)",
                before_after_tip: "So sánh Trước / Sau (Giữ \\ xem ảnh gốc)",
                clipping_tip: "Cảnh báo cháy sáng / bết tối (J)",
                original_badge: "Ảnh gốc",
                zoom_in: "Phóng to",
                zoom_out: "Thu nhỏ",
                fit_view: "Vừa khung hình",
                download: "Tải",
                delete: "Xóa",
                installed: "Đã tải",
                not_installed: "Chưa tải",
                refresh: "Làm mới",
            }
        } else {
            Self {
                menu: "Plugins",
                manager: "Plugin Manager…",
                install: "Install from File…",
                installing: "Installing…",
                enabled: "Enabled",
                disabled: "Disabled",
                settings: "Settings",
                prepare: "Prepare",
                preparing: "Preparing…",
                ready: "Ready",
                preview: "Preview",
                running: "Running…",
                downloading: "Downloading model…",
                loading: "Loading model…",
                apply: "Apply",
                save: "Save",
                close: "Close",
                cancel: "Cancel",
                remove: "Remove",
                toggle_preview: "Show Preview",
                reset: "Reset",
                mask_clear: "Clear mask",
                mask_soft: "Soft brush",
                mask_soft_short: "Soft",
                mask_brush_size: "Size",
                mask_brush_tip: "Mask Brush (B)",
                mask_eraser_tip: "Mask Eraser (E)",
                mask_rect_tip: "Rectangle Mask Fill (R)",
                before_after_tip: "Split-View Before / After (Hold \\ for Original)",
                clipping_tip: "Highlight / Shadow Clipping Warning (J)",
                original_badge: "Original",
                zoom_in: "Zoom in",
                zoom_out: "Zoom out",
                fit_view: "Fit on screen",
                download: "Download",
                delete: "Delete",
                installed: "Installed",
                not_installed: "Not installed",
                refresh: "Refresh",
            }
        }
    }
}

pub struct PluginRow<'a> {
    pub id: &'a str,
    pub name: &'a str,
    pub description: Option<&'a str>,
    pub enabled: bool,
    pub configurable: bool,
    pub can_prepare: bool,
    pub status: Option<&'a str>,
}

pub struct PluginManagerState {
    dialog: SharpDialogState,
}

impl Default for PluginManagerState {
    fn default() -> Self {
        Self {
            dialog: SharpDialogState::new(Vec2::new(520.0, 326.0), Vec2::new(390.0, 250.0)),
        }
    }
}

pub enum ManagerOutcome {
    None,
    Close,
    Install,
    Enable(String, bool),
    Settings(String),
    Prepare(String),
    Remove(String),
}

pub fn show_plugin_manager(
    ctx: &Context,
    state: &mut PluginManagerState,
    rows: &[PluginRow<'_>],
    error: Option<&str>,
    installing: bool,
    progress: Option<JobProgress>,
    l: &PluginLabels,
) -> ManagerOutcome {
    let mut outcome = ManagerOutcome::None;
    let mut install = false;
    let spec = SharpDialogSpec {
        id: "plugin_manager",
        title: l.manager.trim_end_matches('…'),
        ok_label: l.close,
        cancel_label: l.cancel,
        reset_label: None,
        live_preview_label: None,
        dim_backdrop: true,
    };
    let result = sharp_modal_dialog_with_controls(
        ctx,
        &mut state.dialog,
        &spec,
        progress.is_some(),
        |ui| {
            if let Some(progress) = progress {
                show_job_progress(ui, progress, l);
                return;
            }
            if let Some(error) = error {
                ui.colored_label(sharp_palette(ui.ctx()).danger, error);
            }
            for row in rows {
                ui.push_id(row.id, |ui| {
                    if let Some(action) = plugin_row(ui, row, l) {
                        outcome = action;
                    }
                });
            }
        },
        |ui| {
            if progress.is_some() {
                return;
            }
            let label = if installing { l.installing } else { l.install };
            install = ui
                .add_enabled_ui(!installing, |ui| {
                    sharp_button(
                        ui,
                        label,
                        None,
                        ButtonVariant::Secondary,
                        Vec2::new(152.0, 26.0),
                    )
                    .on_hover_text(label)
                    .clicked()
                })
                .inner;
        },
    );
    if install {
        ManagerOutcome::Install
    } else if result.ok || result.cancel {
        ManagerOutcome::Close
    } else {
        outcome
    }
}

fn plugin_row(ui: &mut Ui, row: &PluginRow<'_>, l: &PluginLabels) -> Option<ManagerOutcome> {
    let mut outcome = None;
    sharp_section_frame(ui, |ui| {
        let palette = sharp_palette(ui.ctx());
        let gap = 6.0;
        // Only plugins that declare a settings dialog get the button; no dialog, no button.
        let settings_width = if row.configurable { 24.0 + gap } else { 0.0 };
        let controls_width = 36.0 + gap + settings_width;
        let text_width = (ui.available_width() - controls_width - gap).max(0.0);
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            let title = ui
                .allocate_ui_with_layout(
                    Vec2::new(text_width, 0.0),
                    Layout::top_down(Align::LEFT),
                    |ui| {
                        ui.set_max_width(text_width);
                        let title = ui.add(
                            egui::Label::new(egui::RichText::new(row.name).strong())
                                .wrap()
                                .sense(egui::Sense::click()),
                        );
                        if let Some(description) = row.description {
                            ui.add(
                                egui::Label::new(
                                    egui::RichText::new(description).color(palette.text_muted),
                                )
                                .wrap(),
                            );
                        }
                        if let Some(status) = row.status {
                            ui.colored_label(palette.text_muted, status);
                        }
                        title
                    },
                )
                .inner;

            let mut enabled = row.enabled;
            let label = if enabled { l.enabled } else { l.disabled };
            if sharp_toggle_switch(ui, &mut enabled, label).changed() {
                outcome = Some(ManagerOutcome::Enable(row.id.to_owned(), enabled));
            }
            if row.configurable
                && sharp_icon_button(
                    ui,
                    PainterIcon::Settings,
                    Vec2::new(24.0, 22.0),
                    false,
                    l.settings,
                )
                .clicked()
            {
                outcome = Some(ManagerOutcome::Settings(row.id.to_owned()));
            }

            egui::Popup::context_menu(&title)
                .frame(sharp_popup_frame(ui.ctx()))
                .show(|ui| {
                    if row.can_prepare && sharp_menu_item(ui, l.prepare, None) {
                        outcome = Some(ManagerOutcome::Prepare(row.id.to_owned()));
                        ui.close();
                    }
                    if sharp_menu_item(ui, l.remove, None) {
                        outcome = Some(ManagerOutcome::Remove(row.id.to_owned()));
                        ui.close();
                    }
                });
        });
    });
    outcome
}

/// State of a plugin-declared settings dialog.
pub struct PluginSettingsState {
    window: SharpDialogState,
    pub values: Settings,
}

impl PluginSettingsState {
    pub fn new(values: Settings) -> Self {
        Self {
            window: SharpDialogState::new(Vec2::new(520.0, 360.0), Vec2::new(420.0, 260.0)),
            values,
        }
    }
}

/// One row of the host-rendered model cache list.
#[derive(Clone, Debug)]
pub struct ModelRow {
    pub id: String,
    pub label: String,
    pub installed: bool,
    pub bytes: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ModelAction {
    Download,
    Delete,
}

pub struct PluginSettingsView<'a> {
    pub title: &'a str,
    pub description: Option<&'a str>,
    pub fields: &'a [Setting],
    pub models: Option<&'a [ModelRow]>,
    /// Progress of a running download/delete, if any.
    pub busy: Option<JobProgress>,
    /// Status line below the title (e.g. "Loading model list…").
    pub status: Option<&'a str>,
    pub error: Option<&'a str>,
    pub vi: bool,
}

#[derive(Default)]
pub struct PluginSettingsOutcome {
    pub accept: bool,
    pub cancel: bool,
    pub refresh: bool,
    pub changed: bool,
    pub model_action: Option<(ModelAction, String)>,
}

/// Render a plugin-declared settings dialog (`settings_dialog` in `plugin.json`).
pub fn show_plugin_settings(
    ctx: &Context,
    state: &mut PluginSettingsState,
    view: PluginSettingsView<'_>,
    l: &PluginLabels,
) -> PluginSettingsOutcome {
    let mut outcome = PluginSettingsOutcome::default();
    let spec = SharpDialogSpec {
        id: "plugin_settings",
        title: view.title,
        ok_label: l.save,
        cancel_label: l.cancel,
        reset_label: None,
        live_preview_label: None,
        dim_backdrop: true,
    };
    let busy = view.busy.is_some();
    let result = sharp_modal_dialog_with_controls(
        ctx,
        &mut state.window,
        &spec,
        busy,
        |ui| {
            let palette = sharp_palette(ui.ctx());
            if let Some(description) = view.description {
                ui.add(egui::Label::new(description).wrap());
                ui.add_space(4.0);
            }
            if let Some(error) = view.error {
                ui.colored_label(palette.danger, error);
            }
            if let Some(progress) = view.busy {
                show_job_progress(ui, progress, l);
                return;
            }
            if let Some(status) = view.status {
                ui.colored_label(palette.text_muted, status);
            }
            if !view.fields.is_empty() {
                sharp_section_frame(ui, |ui| {
                    outcome.changed = fields(
                        ui,
                        &mut state.values,
                        &PluginDialogView {
                            title: view.title,
                            width: 0,
                            height: 0,
                            fields: view.fields,
                            left_sidebar: None,
                            toolbar_actions: &[],
                            overlays: &[],
                            histogram: None,
                            action: false,
                            busy: false,
                            status: None,
                            progress: None,
                            vi: view.vi,
                        },
                    );
                });
            }
            if let Some(models) = view.models {
                sharp_section_frame(ui, |ui| {
                    for model in models {
                        model_row(ui, model, l, &mut outcome.model_action);
                    }
                });
            }
        },
        |ui| {
            if view.models.is_some()
                && !busy
                && sharp_button(
                    ui,
                    l.refresh,
                    None,
                    ButtonVariant::Secondary,
                    Vec2::new(88.0, 26.0),
                )
                .clicked()
            {
                outcome.refresh = true;
            }
        },
    );
    outcome.accept = result.ok && !busy;
    outcome.cancel = result.cancel;
    outcome
}

fn model_row(
    ui: &mut Ui,
    model: &ModelRow,
    l: &PluginLabels,
    action: &mut Option<(ModelAction, String)>,
) {
    let palette = sharp_palette(ui.ctx());
    let buttons = 2.0 * 24.0 + 6.0;
    let text_width = (ui.available_width() - buttons - 12.0).max(0.0);
    ui.horizontal_top(|ui| {
        ui.allocate_ui_with_layout(
            Vec2::new(text_width, 0.0),
            Layout::top_down(Align::LEFT),
            |ui| {
                ui.set_max_width(text_width);
                ui.add(egui::Label::new(model.label.as_str()).wrap());
                let status = if model.installed {
                    format!("{} · {}", l.installed, human_bytes(model.bytes))
                } else {
                    l.not_installed.to_owned()
                };
                ui.colored_label(
                    if model.installed {
                        palette.text_muted
                    } else {
                        palette.danger
                    },
                    status,
                );
            },
        );
        let size = Vec2::splat(22.0);
        if model.installed {
            if sharp_icon_button(ui, PainterIcon::Trash, size, false, l.delete).clicked() {
                *action = Some((ModelAction::Delete, model.id.clone()));
            }
        } else if sharp_icon_button(ui, PainterIcon::Save, size, false, l.download).clicked() {
            *action = Some((ModelAction::Download, model.id.clone()));
        }
    });
}

fn human_bytes(bytes: u64) -> String {
    let mb = bytes as f64 / (1024.0 * 1024.0);
    if mb >= 100.0 {
        format!("{mb:.0} MB")
    } else {
        format!("{mb:.1} MB")
    }
}

pub struct PluginDialogState {
    window: SharpDialogState,
    pub values: Settings,
    pub show_preview: bool,
}

impl PluginDialogState {
    pub fn new(values: Settings) -> Self {
        Self {
            window: SharpDialogState::new(Vec2::new(405.0, 220.0), Vec2::new(350.0, 175.0)),
            values,
            show_preview: true,
        }
    }
}

#[derive(Clone, Copy)]
pub struct PluginSidebarView<'a> {
    pub title: Option<&'a str>,
    pub width: f32,
    pub fields: &'a [Setting],
}

#[derive(Clone, Copy)]
pub struct PluginDialogView<'a> {
    pub title: &'a str,
    pub width: u32,
    pub height: u32,
    pub fields: &'a [Setting],
    pub left_sidebar: Option<PluginSidebarView<'a>>,
    pub toolbar_actions: &'a [painter_plugin_api::DialogToolbarAction],
    pub overlays: &'a [painter_plugin_api::OverlayPrimitive],
    pub histogram: Option<&'a painter_plugin_api::HistogramData>,
    pub action: bool,
    pub busy: bool,
    pub status: Option<&'a str>,
    pub progress: Option<JobProgress>,
    pub vi: bool,
}

#[derive(Default)]
pub struct PluginDialogOutcome {
    pub accept: bool,
    pub cancel: bool,
    pub preview: bool,
    pub changed: bool,
}

pub fn show_plugin_dialog(
    ctx: &Context,
    state: &mut PluginDialogState,
    view: PluginDialogView<'_>,
    l: &PluginLabels,
) -> PluginDialogOutcome {
    let spec = SharpDialogSpec {
        id: "plugin_fields",
        title: view.title,
        ok_label: if view.action { l.apply } else { l.save },
        cancel_label: l.cancel,
        reset_label: None,
        live_preview_label: None,
        dim_backdrop: !view.action,
    };
    let mut outcome = PluginDialogOutcome::default();
    let result = if view.busy {
        sharp_modal_dialog_with_controls(
            ctx,
            &mut state.window,
            &spec,
            true,
            |ui| {
                show_job_progress(ui, view.progress.unwrap_or(JobProgress::Processing), l);
            },
            |_| {},
        )
    } else if view.action {
        let show_preview = &mut state.show_preview;
        let mut preview_requested = false;
        let result = sharp_modal_dialog_with_controls(
            ctx,
            &mut state.window,
            &spec,
            false,
            |ui| {
                outcome.changed = fields(ui, &mut state.values, &view);
            },
            |ui| {
                preview_requested = ui
                    .add_enabled_ui(!view.busy, |ui| {
                        sharp_button(
                            ui,
                            l.preview,
                            None,
                            ButtonVariant::Secondary,
                            Vec2::new(96.0, 26.0),
                        )
                        .on_hover_text(l.preview)
                        .clicked()
                    })
                    .inner;
                sharp_checkbox(ui, show_preview, "").on_hover_text(l.toggle_preview);
            },
        );
        outcome.preview = preview_requested;
        result
    } else {
        sharp_modal_dialog(ctx, &mut state.window, &spec, None, |ui| {
            outcome.changed = fields(ui, &mut state.values, &view);
        })
    };
    outcome.accept = result.ok && !view.busy;
    outcome.cancel = result.cancel;
    outcome
}

fn show_job_progress(ui: &mut Ui, progress: JobProgress, l: &PluginLabels) {
    let palette = sharp_palette(ui.ctx());
    match progress {
        JobProgress::Downloading {
            received,
            total: Some(total),
        } if total > 0 => {
            ui.label(l.downloading);
            let fraction = (received as f64 / total as f64).clamp(0.0, 1.0) as f32;
            ui.add(
                egui::ProgressBar::new(fraction)
                    .desired_width(ui.available_width())
                    .corner_radius(egui::CornerRadius::ZERO)
                    .fill(palette.accent)
                    .show_percentage(),
            );
        }
        progress => {
            let label = match progress {
                JobProgress::Downloading { .. } => l.downloading,
                JobProgress::Loading => l.loading,
                JobProgress::Processing => l.running,
            };
            ui.horizontal(|ui| {
                ui.add(egui::Spinner::new().color(palette.accent));
                ui.label(label);
            });
        }
    }
}

pub(crate) fn fields(ui: &mut Ui, values: &mut Settings, view: &PluginDialogView<'_>) -> bool {
    if let Some(status) = view.status {
        ui.label(status);
    }
    render_fields_slice(ui, values, view.fields, view.busy, view.vi)
}

pub(crate) fn render_fields_slice(
    ui: &mut Ui,
    values: &mut Settings,
    fields_slice: &[Setting],
    busy: bool,
    vi: bool,
) -> bool {
    let mut changed = false;
    ui.add_enabled_ui(!busy, |ui| {
        let mut idx = 0usize;
        while idx < fields_slice.len() {
            if let Some(section_name) = fields_slice[idx].section.as_deref() {
                let start = idx;
                while idx < fields_slice.len()
                    && fields_slice[idx].section.as_deref() == Some(section_name)
                {
                    idx += 1;
                }
                egui::CollapsingHeader::new(section_name)
                    .id_salt(("plugin_section", section_name))
                    .default_open(true)
                    .show(ui, |ui| {
                        for field in &fields_slice[start..idx] {
                            if render_single_field(ui, values, field, vi) {
                                changed = true;
                            }
                        }
                    });
            } else {
                if render_single_field(ui, values, &fields_slice[idx], vi) {
                    changed = true;
                }
                idx += 1;
            }
        }
    });
    changed
}

fn render_single_field(ui: &mut Ui, values: &mut Settings, field: &Setting, vi: bool) -> bool {
    let mut changed = false;
    let value = values
        .entry(field.id.clone())
        .or_insert_with(|| field.kind.default_value());
    let label = field.label.localized(vi);
    let tip = field
        .tooltip
        .as_ref()
        .map_or(label, |tip| tip.localized(vi));
    ui.push_id(&field.id, |ui| match &field.kind {
        SettingKind::Bool { default } => {
            setting_row(ui, label, |ui| {
                let mut checked = value.as_bool().unwrap_or(*default);
                if sharp_checkbox(ui, &mut checked, "")
                    .on_hover_text(tip)
                    .changed()
                {
                    *value = checked.into();
                    changed = true;
                }
            });
        }
        SettingKind::Integer { min, max, default } => {
            setting_row(ui, label, |ui| {
                let width = ui.available_width();
                let mut numeric = value.as_i64().unwrap_or(i64::from(*default)) as f32;
                if sharp_scrubber(
                    ui,
                    label,
                    &mut numeric,
                    *min as f32..=*max as f32,
                    "",
                    width,
                ) {
                    *value = (numeric.round() as i32).into();
                    changed = true;
                }
            });
        }
        SettingKind::Float {
            min,
            max,
            default,
            unit,
            gradient,
            ..
        } => {
            let mut numeric = value.as_f64().unwrap_or(*default) as f32;
            let suffix = unit.as_deref().unwrap_or("");
            setting_row(ui, label, |ui| {
                let width = ui.available_width();
                if sharp_scrubber(
                    ui,
                    label,
                    &mut numeric,
                    *min as f32..=*max as f32,
                    suffix,
                    width,
                ) {
                    *value = f64::from(numeric).into();
                    changed = true;
                }
            });
            if let Some([left_rgb, right_rgb]) = gradient {
                let (bar_rect, _) = ui.allocate_exact_size(
                    Vec2::new(ui.available_width(), 3.0),
                    egui::Sense::hover(),
                );
                let steps = 16usize;
                let step_w = bar_rect.width() / steps as f32;
                for i in 0..steps {
                    let t = i as f32 / (steps - 1) as f32;
                    let c = egui::Color32::from_rgb(
                        (left_rgb[0] as f32 * (1.0 - t) + right_rgb[0] as f32 * t).round() as u8,
                        (left_rgb[1] as f32 * (1.0 - t) + right_rgb[1] as f32 * t).round() as u8,
                        (left_rgb[2] as f32 * (1.0 - t) + right_rgb[2] as f32 * t).round() as u8,
                    );
                    let seg = egui::Rect::from_min_size(
                        egui::Pos2::new(bar_rect.left() + i as f32 * step_w, bar_rect.top()),
                        Vec2::new(step_w + 0.5, bar_rect.height()),
                    );
                    ui.painter().rect_filled(seg, egui::CornerRadius::ZERO, c);
                }
            }
        }
        SettingKind::Choice { values, default } => {
            setting_row(ui, label, |ui| {
                let width = ui.available_width();
                let mut selected = values
                    .iter()
                    .position(|item| Some(item.value.as_str()) == value.as_str().or(Some(default)))
                    .unwrap_or(0);
                let options: Vec<_> = values
                    .iter()
                    .enumerate()
                    .map(|(index, item)| (index, item.label.localized(vi)))
                    .collect();
                if sharp_dropdown_tipped(ui, "choice", &mut selected, &options, width, tip)
                    && let Some(item) = values.get(selected)
                {
                    *value = item.value.clone().into();
                    changed = true;
                }
            });
        }
        SettingKind::Curve { default } => {
            let mut pts: Vec<(f32, f32)> = value
                .as_array()
                .map(|arr| {
                    arr.iter()
                        .filter_map(|p| {
                            let pair = p.as_array()?;
                            Some((
                                pair.first()?.as_f64()? as f32,
                                pair.get(1)?.as_f64()? as f32,
                            ))
                        })
                        .collect()
                })
                .unwrap_or_else(|| default.iter().map(|p| (p[0], p[1])).collect());
            if pts.len() < 2 {
                pts = vec![(0.0, 0.0), (1.0, 1.0)];
            }
            let p = sharp_palette(ui.ctx());
            ui.label(egui::RichText::new(label).small().color(p.text_secondary))
                .on_hover_text(tip);
            let hist_bins = [0u32; 256];
            let mut lut = [0u8; 256];
            for (i, slot) in lut.iter_mut().enumerate() {
                let x = i as f32 / 255.0;
                let y = eval_curve_linear(&pts, x);
                *slot = (y * 255.0).round().clamp(0.0, 255.0) as u8;
            }
            if crate::filter_ui::curves_editor_widget(ui, &hist_bins, &mut pts, &lut) {
                let arr: Vec<[f32; 2]> = pts.iter().map(|&(x, y)| [x, y]).collect();
                *value = SettingKind::Curve { default: arr }.default_value();
                changed = true;
            }
        }
        SettingKind::ColorWheel { default } => {
            let mut hsl = value
                .as_array()
                .and_then(|arr| {
                    Some([
                        arr.first()?.as_f64()? as f32,
                        arr.get(1)?.as_f64()? as f32,
                        arr.get(2)?.as_f64()? as f32,
                    ])
                })
                .unwrap_or(*default);
            let p = sharp_palette(ui.ctx());
            ui.label(egui::RichText::new(label).small().color(p.text_secondary))
                .on_hover_text(tip);
            let side = 80.0;
            let (wheel_rect, resp) =
                ui.allocate_exact_size(Vec2::new(side, side), egui::Sense::click_and_drag());
            let center = wheel_rect.center();
            let radius = side * 0.46;
            let painter = ui.painter();
            painter.circle_filled(center, radius, p.bg_app);
            painter.circle_stroke(center, radius, egui::Stroke::new(1.0, p.border_strong));
            if (resp.clicked() || resp.dragged())
                && let Some(pos) = resp.interact_pointer_pos()
            {
                let d = pos - center;
                let dist = (d.length() / radius).clamp(0.0, 1.0);
                let mut deg = d.y.atan2(d.x).to_degrees();
                if deg < 0.0 {
                    deg += 360.0;
                }
                hsl[0] = deg;
                hsl[1] = dist;
                changed = true;
            }
            let rad_ang = hsl[0].to_radians();
            let dot = center
                + Vec2::new(rad_ang.cos(), rad_ang.sin()) * (hsl[1].clamp(0.0, 1.0) * radius);
            let [r, g, b] = crate::chrome::hsv_to_rgb(hsl[0], hsl[1].clamp(0.0, 1.0), 1.0);
            painter.circle_filled(dot, 4.5, egui::Color32::from_rgb(r, g, b));
            painter.circle_stroke(dot, 4.5, egui::Stroke::new(1.2, egui::Color32::WHITE));
            if sharp_scrubber(ui, "L", &mut hsl[2], -1.0..=1.0, "", ui.available_width()) {
                changed = true;
            }
            if changed {
                *value = SettingKind::ColorWheel { default: hsl }.default_value();
            }
        }
    });
    changed
}

fn eval_curve_linear(pts: &[(f32, f32)], x: f32) -> f32 {
    if pts.is_empty() {
        return x;
    }
    if x <= pts[0].0 {
        return pts[0].1;
    }
    for pair in pts.windows(2) {
        if x <= pair[1].0 {
            let span = (pair[1].0 - pair[0].0).max(1e-5);
            let t = ((x - pair[0].0) / span).clamp(0.0, 1.0);
            return pair[0].1 + (pair[1].1 - pair[0].1) * t;
        }
    }
    pts.last().map_or(x, |p| p.1)
}
