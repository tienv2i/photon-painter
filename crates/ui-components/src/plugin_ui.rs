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
        let settings_width = 24.0;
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
            if ui
                .add_enabled_ui(row.configurable, |ui| {
                    sharp_icon_button(
                        ui,
                        PainterIcon::Settings,
                        Vec2::new(settings_width, 22.0),
                        false,
                        l.settings,
                    )
                })
                .inner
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

pub struct PluginDialogView<'a> {
    pub title: &'a str,
    pub fields: &'a [Setting],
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

fn fields(ui: &mut Ui, values: &mut Settings, view: &PluginDialogView<'_>) -> bool {
    if let Some(status) = view.status {
        ui.label(status);
    }
    let mut changed = false;
    ui.add_enabled_ui(!view.busy, |ui| {
        for field in view.fields {
            let value = values
                .entry(field.id.clone())
                .or_insert_with(|| field.kind.default_value());
            let label = field.label.localized(view.vi);
            let tip = field
                .tooltip
                .as_ref()
                .map_or(label, |tip| tip.localized(view.vi));
            ui.push_id(&field.id, |ui| {
                setting_row(ui, label, |ui| {
                    let width = ui.available_width();
                    match &field.kind {
                        SettingKind::Bool { default } => {
                            let mut checked = value.as_bool().unwrap_or(*default);
                            if sharp_checkbox(ui, &mut checked, "")
                                .on_hover_text(tip)
                                .changed()
                            {
                                *value = checked.into();
                                changed = true;
                            }
                        }
                        SettingKind::Integer { min, max, default } => {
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
                        }
                        SettingKind::Choice { values, default } => {
                            let mut selected = values
                                .iter()
                                .position(|item| {
                                    Some(item.value.as_str()) == value.as_str().or(Some(default))
                                })
                                .unwrap_or(0);
                            let options: Vec<_> = values
                                .iter()
                                .enumerate()
                                .map(|(index, item)| (index, item.label.localized(view.vi)))
                                .collect();
                            if sharp_dropdown_tipped(
                                ui,
                                "choice",
                                &mut selected,
                                &options,
                                width,
                                tip,
                            ) && let Some(item) = values.get(selected)
                            {
                                *value = item.value.clone().into();
                                changed = true;
                            }
                        }
                    }
                })
            });
        }
    });
    changed
}
