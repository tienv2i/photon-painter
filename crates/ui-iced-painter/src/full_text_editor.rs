//! Full Text Editor dialog controller (`L6`, synced 2-way with `ActiveInlineTextSession`).

use iced::{Task, widget};
use photon_painter_engine::{
    CommandInvocation, PainterDocumentSlot, PainterState, ResolvedCharStyle, TextAlign, TextLayerData, TextSpanStyle,
    adjust_spans_for_text_edit, apply_style_to_range, clear_style_overrides, resolve_style_for_selection,
};
use photon_painter_ui_iced_kit::{FullTextEditorEvent, full_text_editor_id};
use photon_painter_ui_kit::FullTextEditorSpec;
use serde_json::json;

use crate::PainterApp;
use crate::components::workspace::PainterMsg;

/// Ephemeral UI state while the Full Text Editor dialog is open.
#[derive(Clone, Debug)]
pub(crate) struct FullTextEditorState {
    pub live_preview: bool,
    pub snapshot_before_open: TextLayerData,
    pub draft: TextLayerData,
    pub started_inline_session: bool,
}

impl PainterApp {
    /// Opens the Full Text Editor dialog synced with the active inline text session
    /// (or starts an inline session on the active Text layer / new Text layer).
    pub(crate) fn open_full_text_editor(&mut self) -> Task<PainterMsg> {
        let had_session = self.snapshot.inline_text.is_some();
        if !had_session {
            self.exec("full_text.inline_begin", CommandInvocation::new("painter.text.inline.begin", json!({})));
        }
        let Some(draft) = self.read_active_inline_draft() else {
            return Task::none();
        };
        if self.inline_text_content.text() != draft.body {
            self.inline_text_content = widget::text_editor::Content::with_text(&draft.body);
            self.inline_text_content
                .perform(widget::text_editor::Action::Move(widget::text_editor::Motion::DocumentEnd));
        }
        self.full_text_editor = Some(FullTextEditorState {
            live_preview: true,
            snapshot_before_open: draft.clone(),
            draft,
            started_inline_session: !had_session,
        });
        self.full_text_editor_open = true;
        self.dialog_pos = None;
        self.snapshot.dialog_pos = None;
        Task::batch([widget::operation::focus(full_text_editor_id()), self.maybe_spawn_system_fonts_task()])
    }

    /// Builds the localized [`FullTextEditorSpec`] view-model when the Full Text Editor is open.
    pub(crate) fn build_full_text_editor_spec(&self) -> Option<FullTextEditorSpec> {
        let state = self.full_text_editor.as_ref()?;
        let (families, fonts_loading, tr) = {
            let guard = self.session.lock().ok()?;
            let docs = guard.slot::<PainterDocumentSlot>().ok()?;
            let ui = guard.slot::<photon_painter_engine::UiState>().ok()?;
            let tr = |key: &str| ui.i18n.tr(ui.locale, key);
            let mut fams = docs.fonts.families.clone();
            if fams.is_empty() {
                fams.push("Noto Sans".to_string());
            }
            if !fams.iter().any(|f| f == &state.draft.family) {
                fams.insert(0, state.draft.family.clone());
            }
            (
                fams,
                docs.fonts.loading,
                (
                    tr("painter.type.full_editor_title"),
                    tr("painter.type.inline_placeholder"),
                    tr("painter.type.fonts_loading"),
                    tr("painter.type.family"),
                    tr("painter.type.size"),
                    tr("painter.type.leading"),
                    tr("painter.type.tracking"),
                    tr("painter.type.align"),
                    tr("painter.type.align.left"),
                    tr("painter.type.align.center"),
                    tr("painter.type.align.right"),
                    tr("painter.type.style.bold"),
                    tr("painter.type.style.italic"),
                    tr("painter.type.style.underline"),
                    tr("painter.type.style.strike"),
                    tr("painter.options.color_short"),
                    tr("painter.type.x"),
                    tr("painter.type.y"),
                    tr("painter.type.live_preview"),
                    tr("painter.type.stats_lines"),
                    tr("painter.type.stats_chars"),
                    tr("painter.new_doc.reset"),
                    tr("painter.options.cancel"),
                    tr("painter.type.apply"),
                    tr("ui.toggle.on"),
                    tr("ui.toggle.off"),
                ),
            )
        };
        let body = self.inline_text_content.text();
        let line_count = body.split('\n').count().max(1);
        let char_count = body.chars().filter(|&c| c != '\r').count();
        let live_draft = self.read_active_inline_draft().unwrap_or_else(|| state.draft.clone());
        let (r0, r1) = self.inline_text_caret_char_range();
        let cur_style = resolve_style_for_selection(&live_draft, r0, r1);
        Some(FullTextEditorSpec {
            title: tr.0,
            placeholder: tr.1,
            family: cur_style.family,
            families,
            fonts_loading,
            fonts_loading_label: tr.2,
            size_pt: cur_style.size_pt,
            line_height_mul: state.draft.line_height_mul,
            tracking: cur_style.tracking,
            align_id: state.draft.align.id().to_string(),
            bold: cur_style.bold,
            italic: cur_style.italic,
            underline: cur_style.underline,
            strikethrough: cur_style.strikethrough,
            color: cur_style.color,
            origin_x: state.draft.origin[0],
            origin_y: state.draft.origin[1],
            live_preview: state.live_preview,
            line_count,
            char_count,
            family_label: tr.3,
            size_label: tr.4,
            leading_label: tr.5,
            tracking_label: tr.6,
            align_label: tr.7,
            align_left_label: tr.8,
            align_center_label: tr.9,
            align_right_label: tr.10,
            bold_label: tr.11,
            italic_label: tr.12,
            underline_label: tr.13,
            strike_label: tr.14,
            color_label: tr.15,
            x_label: tr.16,
            y_label: tr.17,
            live_preview_label: tr.18,
            lines_label: tr.19,
            chars_label: tr.20,
            reset_label: tr.21,
            cancel_label: tr.22,
            apply_label: tr.23,
            on_label: tr.24,
            off_label: tr.25,
        })
    }

    /// Handles UI events emitted by [`photon_painter_ui_iced_kit::full_text_editor_dialog`].
    pub(crate) fn handle_full_text_editor_event(&mut self, event: FullTextEditorEvent) -> Task<PainterMsg> {
        let Some(mut state) = self.full_text_editor.take() else {
            self.full_text_editor_open = false;
            return Task::none();
        };

        match event {
            FullTextEditorEvent::StartDrag => {
                self.dialog_dragging = true;
                self.dialog_drag_cursor = None;
                self.full_text_editor = Some(state);
                Task::none()
            }
            FullTextEditorEvent::Action(act) => {
                let is_edit = act.is_edit();
                self.inline_text_content.perform(act);
                if is_edit {
                    let next_body = self.inline_text_content.text();
                    adjust_spans_for_text_edit(&mut state.draft.spans, &state.draft.body, &next_body);
                    state.draft.body = next_body.clone();
                    if state.live_preview {
                        self.exec_inline_text_hot(
                            "full_text.body",
                            CommandInvocation::new("painter.text.inline.update", json!({ "body": next_body })),
                        );
                    }
                } else {
                    self.sync_inline_text_overlay_from_content();
                }
                self.full_text_editor = Some(state);
                Task::none()
            }
            FullTextEditorEvent::SetFamily(fam) => {
                let patch = TextSpanStyle { family: Some(fam.clone()), ..Default::default() };
                self.apply_full_text_style_patch(&mut state, &patch, json!({ "family": fam }));
                self.full_text_editor = Some(state);
                self.maybe_spawn_system_fonts_task()
            }
            FullTextEditorEvent::SetSizePt(sz) => {
                let clamped = sz.clamp(4.0, 600.0);
                let patch = TextSpanStyle { size_pt: Some(clamped), ..Default::default() };
                self.apply_full_text_style_patch(&mut state, &patch, json!({ "size_pt": clamped }));
                self.full_text_editor = Some(state);
                Task::none()
            }
            FullTextEditorEvent::SetLineHeight(lh) => {
                let clamped = lh.clamp(0.5, 4.0);
                state.draft.line_height_mul = clamped;
                if state.live_preview {
                    self.exec_inline_text_hot(
                        "full_text.leading",
                        CommandInvocation::new("painter.text.inline.update", json!({ "line_height_mul": clamped })),
                    );
                }
                self.full_text_editor = Some(state);
                Task::none()
            }
            FullTextEditorEvent::SetTracking(tr) => {
                let clamped = tr.clamp(-50.0, 200.0);
                let patch = TextSpanStyle { tracking: Some(clamped), ..Default::default() };
                self.apply_full_text_style_patch(&mut state, &patch, json!({ "tracking": clamped }));
                self.full_text_editor = Some(state);
                Task::none()
            }
            FullTextEditorEvent::SetAlign(raw) => {
                if let Some(al) = TextAlign::from_id(&raw) {
                    state.draft.align = al;
                    if state.live_preview {
                        self.exec_inline_text_hot(
                            "full_text.align",
                            CommandInvocation::new("painter.text.inline.update", json!({ "align": al.id() })),
                        );
                    }
                }
                self.full_text_editor = Some(state);
                Task::none()
            }
            FullTextEditorEvent::ToggleBold(v) => {
                let patch = TextSpanStyle { bold: Some(v), ..Default::default() };
                self.apply_full_text_style_patch(&mut state, &patch, json!({ "bold": v }));
                self.full_text_editor = Some(state);
                Task::none()
            }
            FullTextEditorEvent::ToggleItalic(v) => {
                let patch = TextSpanStyle { italic: Some(v), ..Default::default() };
                self.apply_full_text_style_patch(&mut state, &patch, json!({ "italic": v }));
                self.full_text_editor = Some(state);
                Task::none()
            }
            FullTextEditorEvent::ToggleUnderline(v) => {
                let patch = TextSpanStyle { underline: Some(v), ..Default::default() };
                self.apply_full_text_style_patch(&mut state, &patch, json!({ "underline": v }));
                self.full_text_editor = Some(state);
                Task::none()
            }
            FullTextEditorEvent::ToggleStrikethrough(v) => {
                let patch = TextSpanStyle { strikethrough: Some(v), ..Default::default() };
                self.apply_full_text_style_patch(&mut state, &patch, json!({ "strikethrough": v }));
                self.full_text_editor = Some(state);
                Task::none()
            }
            FullTextEditorEvent::OpenColorPicker => {
                let live = self.read_active_inline_draft().unwrap_or_else(|| state.draft.clone());
                let (r0, r1) = self.inline_text_caret_char_range();
                let col = resolve_style_for_selection(&live, r0, r1).color;
                let layer_id = self.snapshot.inline_text.as_ref().map(|s| s.layer_id);
                let mut params = json!({
                    "target": "fg",
                    "color": [col.r, col.g, col.b, col.a],
                    "title_key": "painter.colorPicker.title_text",
                });
                if let Some(obj) = params.as_object_mut() {
                    if r0 < r1 {
                        obj.insert("preview_command".to_string(), json!("painter.text.inline.update"));
                        obj.insert("preview_params".to_string(), json!({ "range": [r0, r1] }));
                    } else if let Some(lid) = layer_id {
                        obj.insert("preview_command".to_string(), json!("painter.text.recolor"));
                        obj.insert("preview_params".to_string(), json!({ "layer": lid }));
                    }
                }
                self.full_text_editor = Some(state);
                self.exec("full_text.color_picker", CommandInvocation::new("painter.colorPicker.open", params));
                Task::none()
            }
            FullTextEditorEvent::SetOriginX(x) => {
                state.draft.origin[0] = f64::from(x);
                if state.live_preview {
                    self.exec_inline_text_hot(
                        "full_text.origin_x",
                        CommandInvocation::new("painter.text.inline.update", json!({ "x": f64::from(x) })),
                    );
                }
                self.full_text_editor = Some(state);
                Task::none()
            }
            FullTextEditorEvent::SetOriginY(y) => {
                state.draft.origin[1] = f64::from(y);
                if state.live_preview {
                    self.exec_inline_text_hot(
                        "full_text.origin_y",
                        CommandInvocation::new("painter.text.inline.update", json!({ "y": f64::from(y) })),
                    );
                }
                self.full_text_editor = Some(state);
                Task::none()
            }
            FullTextEditorEvent::ToggleLivePreview(enabled) => {
                state.live_preview = enabled;
                if enabled {
                    state.draft.body = self.inline_text_content.text();
                    self.push_full_text_draft_hot(&state.draft);
                } else {
                    self.push_full_text_draft_hot(&state.snapshot_before_open);
                }
                self.full_text_editor = Some(state);
                Task::none()
            }
            FullTextEditorEvent::Reset => {
                state.draft = state.snapshot_before_open.clone();
                self.inline_text_content = widget::text_editor::Content::with_text(&state.draft.body);
                if state.live_preview {
                    self.push_full_text_draft_hot(&state.draft);
                }
                self.full_text_editor = Some(state);
                Task::none()
            }
            FullTextEditorEvent::Cancel => {
                self.full_text_editor = None;
                self.full_text_editor_open = false;
                if state.started_inline_session {
                    self.exec("full_text.cancel", CommandInvocation::new("painter.text.inline.cancel", json!({})));
                    Task::none()
                } else {
                    self.inline_text_content =
                        widget::text_editor::Content::with_text(&state.snapshot_before_open.body);
                    self.push_full_text_draft_hot(&state.snapshot_before_open);
                    self.refresh_snapshot();
                    self.focus_inline_text_sink()
                }
            }
            FullTextEditorEvent::Apply => {
                state.draft.body = self.inline_text_content.text();
                if let Some(live) = self.read_active_inline_draft() {
                    state.draft.color = live.color;
                    if state.live_preview {
                        state.draft.spans = live.spans;
                    }
                }
                self.full_text_editor = None;
                self.full_text_editor_open = false;
                if !state.live_preview {
                    self.restore_full_text_draft_hot(&state.draft);
                }
                self.exec(
                    "full_text.apply",
                    CommandInvocation::new("painter.text.inline.commit", json!({ "body": state.draft.body })),
                );
                Task::none()
            }
        }
    }

    fn apply_full_text_style_patch(
        &mut self,
        state: &mut FullTextEditorState,
        patch: &TextSpanStyle,
        mut cmd_params: serde_json::Value,
    ) {
        if let Some((r0, r1)) = self.inline_text_selection_char_range() {
            let char_len = state.draft.body.chars().count();
            let base = ResolvedCharStyle::from_layer(&state.draft);
            apply_style_to_range(&mut state.draft.spans, char_len, (r0, r1), patch, Some(&base));
            if let Some(obj) = cmd_params.as_object_mut() {
                obj.insert("range".to_string(), json!([r0, r1]));
            }
        } else {
            if let Some(ref fam) = patch.family {
                state.draft.family = fam.clone();
            }
            if let Some(sz) = patch.size_pt {
                state.draft.size_pt = sz;
            }
            if let Some(tr) = patch.tracking {
                state.draft.tracking = tr;
            }
            if let Some(b) = patch.bold {
                state.draft.bold = b;
            }
            if let Some(i) = patch.italic {
                state.draft.italic = i;
            }
            if let Some(u) = patch.underline {
                state.draft.underline = u;
            }
            if let Some(s) = patch.strikethrough {
                state.draft.strikethrough = s;
            }
            clear_style_overrides(&mut state.draft.spans, patch);
        }
        if state.live_preview {
            self.exec_inline_text_hot(
                "full_text.style_patch",
                CommandInvocation::new("painter.text.inline.update", cmd_params),
            );
        }
    }

    fn restore_full_text_draft_hot(&mut self, draft: &TextLayerData) {
        if let Ok(mut guard) = self.session.lock()
            && let Ok(ws) = guard.slot_mut::<PainterState>()
            && let Some(sess) = ws.active_inline_text.as_mut()
        {
            sess.draft.spans = draft.spans.clone();
        }
        self.push_full_text_draft_hot(draft);
    }

    fn read_active_inline_draft(&self) -> Option<TextLayerData> {
        let guard = self.session.lock().ok()?;
        let ws = guard.slot::<PainterState>().ok()?;
        ws.active_inline_text.as_ref().map(|s| s.draft.clone())
    }

    fn push_full_text_draft_hot(&mut self, draft: &TextLayerData) {
        if let Ok(mut guard) = self.session.lock()
            && let Ok(ws) = guard.slot_mut::<PainterState>()
            && let Some(sess) = ws.active_inline_text.as_mut()
        {
            sess.draft = draft.clone();
        }
        self.exec_inline_text_hot(
            "full_text.live_update",
            CommandInvocation::new("painter.text.inline.update", json!({ "x": draft.origin[0] })),
        );
    }
}
