//! Direct on-canvas inline text controller, hot-path updates & Move drag (`L6`).

use std::time::{Duration, Instant};

use iced::{Task, keyboard, mouse, widget};
use photon_painter_engine::{
    CommandInvocation, CommandSource, InlineTextMode, PainterDocumentSlot, PainterState, compute_text_layout_metrics,
};
use photon_painter_ui_iced_kit::inline_text_sink_id;
use photon_painter_ui_kit::{InlineTextHitRegion, InlineTextOverlayMode};
use serde_json::json;

use crate::PainterApp;
use crate::components::workspace::PainterMsg;

/// Minimum pointer movement (in doc pixels) before an inline text press counts as a Move drag.
const INLINE_MOVE_DRAG_THRESHOLD_PX: f64 = 1.5;
/// Live raster flush interval during inline text Move drag (~30 fps pixels, 120+ fps frame).
const INLINE_MOVE_LIVE_SYNC_MS: u64 = 33;

/// Active pointer drag state for moving an inline text layer directly on canvas.
#[derive(Clone, Copy, Debug)]
pub(crate) struct InlineTextDragState {
    pub committed_doc: [f64; 2],
    pub last_live_sync: Instant,
    pub moved: bool,
}

/// Converts a `(line, col)` editor cursor position (where `col` is the character column on `line`)
/// into a 0-based Unicode scalar (`char`) index in `body`.
pub(crate) fn line_col_to_char_index(body: &str, line: usize, col: usize) -> usize {
    let mut offset = 0usize;
    for (idx, line_str) in body.split('\n').enumerate() {
        let line_chars = line_str.chars().filter(|&c| c != '\r').count();
        if idx == line {
            return offset + col.min(line_chars);
        }
        offset += line_str.chars().count() + 1;
    }
    body.chars().count()
}

/// Converts a 0-based Unicode scalar (`char`) index in `body` back to `(line, col)`.
#[cfg_attr(not(test), allow(dead_code))]
pub(crate) fn char_index_to_line_col(body: &str, char_idx: usize) -> (usize, usize) {
    let mut line = 0usize;
    let mut col = 0usize;
    for (idx, ch) in body.chars().enumerate() {
        if idx == char_idx {
            return (line, col);
        }
        if ch == '\n' {
            line += 1;
            col = 0;
        } else if ch != '\r' {
            col += 1;
        }
    }
    (line, col)
}

impl PainterApp {
    /// Returns the ordered `(start_char, end_char)` range for the current inline text caret/selection.
    pub(crate) fn inline_text_caret_char_range(&self) -> (usize, usize) {
        let body = self.inline_text_content.text();
        let cursor = self.inline_text_content.cursor();
        let pos_idx = line_col_to_char_index(&body, cursor.position.line, cursor.position.column);
        if let Some(sel) = cursor.selection {
            let sel_idx = line_col_to_char_index(&body, sel.line, sel.column);
            (pos_idx.min(sel_idx), pos_idx.max(sel_idx))
        } else {
            (pos_idx, pos_idx)
        }
    }

    /// Returns `Some((start_char, end_char))` when a non-empty text range is currently selected.
    pub(crate) fn inline_text_selection_char_range(&self) -> Option<(usize, usize)> {
        let (a, b) = self.inline_text_caret_char_range();
        (a < b).then_some((a, b))
    }

    /// Refreshes only the Options Toolbar snapshot (hot-path, avoids rebuilding menus/layers/histogram).
    pub(crate) fn refresh_options_bar_only(&mut self) {
        if let Ok(guard) = self.session.lock()
            && let (Ok(ws), Ok(retouch), Ok(docs), Ok(ui)) = (
                guard.slot::<PainterState>(),
                guard.slot::<photon_painter_engine::painter::RetouchState>(),
                guard.slot::<PainterDocumentSlot>(),
                guard.slot::<photon_painter_engine::UiState>(),
            )
        {
            let tr = |key: &str| ui.i18n.tr(ui.locale, key);
            self.snapshot.options_bar = crate::options_snapshot::build_options_bar(
                ws,
                retouch,
                self.snapshot.active_doc.as_ref(),
                &docs.fonts,
                docs.right_flyout.as_deref(),
                &tr,
            );
        }
    }
    /// Returns a focus task for the transparent on-canvas IME input sink when in `Edit` mode.
    pub(crate) fn focus_inline_text_sink(&self) -> Task<PainterMsg> {
        if self.full_text_editor_open {
            return Task::none();
        }
        let is_edit = self.snapshot.inline_text.as_ref().is_some_and(|spec| spec.mode == InlineTextOverlayMode::Edit);
        if is_edit { widget::operation::focus(inline_text_sink_id()) } else { Task::none() }
    }

    /// Hot-path command execution for live typing, caret/mode toggles, and inline text drags.
    ///
    /// Updates only the active canvas GPU tiles and the `InlineTextOverlaySpec` without
    /// rebuilding MenuBar, Sidebar, layer thumbnails, or histogram.
    pub(crate) fn exec_inline_text_hot(&mut self, control_id: &str, cmd: CommandInvocation) {
        let mut rev_changed = false;
        if let Ok(mut guard) = self.session.lock() {
            let rev_before =
                guard.slot::<PainterDocumentSlot>().ok().and_then(|d| d.active_doc().map(|doc| doc.revision));
            let src = CommandSource::Gui { window_id: "win:1".to_string(), control_id: control_id.to_string() };
            if let Err(err) = guard.execute_from(src, cmd) {
                self.status_message = Some(err.to_string());
            } else {
                self.status_message = None;
            }
            let rev_after =
                guard.slot::<PainterDocumentSlot>().ok().and_then(|d| d.active_doc().map(|doc| doc.revision));
            rev_changed = rev_before != rev_after || rev_after.is_none();
        }
        if rev_changed {
            crate::gpu_cache::sync_stroke_canvas_only(&self.session, &mut self.gpu_cache, &mut self.snapshot);
        }
        self.sync_inline_text_overlay_from_content();
    }

    /// Recomputes `bounds_doc`, `caret_doc`, `selection_rects_doc`, `mode`, and `preview_clean`
    /// on `self.snapshot.inline_text` using `self.inline_text_content.cursor()`.
    pub(crate) fn sync_inline_text_overlay_from_content(&mut self) {
        let caret_range = self.inline_text_caret_char_range();
        let mut selection_changed_with_spans = false;
        {
            let Ok(mut guard) = self.session.lock() else {
                return;
            };
            let active_doc_info = guard
                .slot::<PainterDocumentSlot>()
                .ok()
                .and_then(|docs| docs.active_doc().map(|doc| (doc.id, doc.dpi, docs.fonts.system_loaded)));
            let Some((doc_id, doc_dpi, system_loaded)) = active_doc_info else {
                self.snapshot.inline_text = None;
                self.snapshot.inline_text_body = None;
                return;
            };
            let Ok(ws) = guard.slot_mut::<PainterState>() else {
                return;
            };
            let Some(sess) = ws.active_inline_text.as_mut().filter(|s| s.doc_id == doc_id) else {
                self.snapshot.inline_text = None;
                self.snapshot.inline_text_body = None;
                return;
            };
            if sess.selection_range != Some(caret_range) {
                sess.selection_range = Some(caret_range);
                selection_changed_with_spans = !sess.draft.spans.is_empty();
            }

            let metrics = compute_text_layout_metrics(&sess.draft, doc_dpi, system_loaded);
            let cursor = self.inline_text_content.cursor();
            let pos = (cursor.position.line, cursor.position.column);
            let caret_doc = metrics.caret_segment(pos.0, pos.1);
            let selection_rects_doc =
                cursor.selection.map(|sel| metrics.selection_rects((sel.line, sel.column), pos)).unwrap_or_default();
            let mode = match sess.mode {
                InlineTextMode::Edit => InlineTextOverlayMode::Edit,
                InlineTextMode::Move => InlineTextOverlayMode::Move,
            };
            let drag_offset_doc = self.snapshot.inline_text.as_ref().map_or([0.0, 0.0], |s| s.drag_offset_doc);

            if let Some(spec) = self.snapshot.inline_text.as_mut() {
                spec.layer_id = sess.layer_id;
                spec.origin_doc = sess.draft.origin;
                spec.bounds_doc = metrics.bounds;
                spec.caret_doc = caret_doc;
                spec.selection_rects_doc = selection_rects_doc;
                spec.drag_offset_doc = drag_offset_doc;
                spec.mode = mode;
                spec.preview_clean = sess.preview_clean;
                spec.caret_visible = self.inline_text_caret_visible;
                spec.font_size_pt = sess.draft.size_pt;
                spec.line_height_mul = sess.draft.line_height_mul;
                spec.tracking = sess.draft.tracking;
                spec.color = sess.draft.color;
            }
            self.snapshot.inline_text_body = Some(sess.draft.body.clone());
        }
        if selection_changed_with_spans {
            self.refresh_options_bar_only();
        }
    }

    /// Moves `self.inline_text_content`'s cursor to `(target_line, target_col)`.
    pub(crate) fn move_inline_text_cursor_to(&mut self, target_line: usize, target_col: usize) {
        use widget::text_editor::{Action, Motion};
        self.inline_text_content.perform(Action::Move(Motion::DocumentStart));
        for _ in 0..target_line {
            self.inline_text_content.perform(Action::Move(Motion::Down));
        }
        self.inline_text_content.perform(Action::Move(Motion::Home));
        for _ in 0..target_col {
            self.inline_text_content.perform(Action::Move(Motion::Right));
        }
        self.inline_text_caret_visible = true;
        self.sync_inline_text_overlay_from_content();
    }

    /// Handles a left-button press on the canvas while `PainterTool::Type` is active.
    pub(crate) fn on_inline_text_stage_press(&mut self, doc_pos: [f64; 2]) -> Task<PainterMsg> {
        let Some(spec) = self.snapshot.inline_text.clone() else {
            self.exec(
                "canvas.type.inline_begin",
                CommandInvocation::new("painter.text.inline.begin", json!({ "x": doc_pos[0], "y": doc_pos[1] })),
            );
            self.inline_text_caret_visible = true;
            self.sync_inline_text_overlay_from_content();
            return Task::batch([self.focus_inline_text_sink(), self.maybe_spawn_system_fonts_task()]);
        };

        let eff_zoom = f64::from(self.effective_stage_zoom().max(0.05));
        let border_margin_doc = (12.0 / eff_zoom).clamp(4.0, 28.0);
        let hit = spec.hit_test_region(doc_pos[0], doc_pos[1], border_margin_doc);

        if spec.mode == InlineTextOverlayMode::Move || self.modifiers.command() || hit == InlineTextHitRegion::Border {
            self.inline_text_drag =
                Some(InlineTextDragState { committed_doc: doc_pos, last_live_sync: Instant::now(), moved: false });
            return Task::none();
        }

        if hit == InlineTextHitRegion::Inside {
            if let Some((line, col)) = self.hit_test_inline_text_caret(doc_pos) {
                self.move_inline_text_cursor_to(line, col);
            }
            return self.focus_inline_text_sink();
        }

        // Click outside active text frame in Edit mode -> commit cleanly.
        let body = self.inline_text_content.text();
        self.inline_text_drag = None;
        self.exec(
            "canvas.type.commit_outside",
            CommandInvocation::new("painter.text.inline.commit", json!({ "body": body })),
        );
        Task::none()
    }

    /// Handles pointer motion during an active inline text Move drag.
    /// Returns `true` if the event was consumed.
    pub(crate) fn on_inline_text_stage_move(&mut self, doc_pos: [f64; 2]) -> bool {
        let Some(mut drag) = self.inline_text_drag else {
            return false;
        };
        let dx = doc_pos[0] - drag.committed_doc[0];
        let dy = doc_pos[1] - drag.committed_doc[1];
        if !drag.moved && dx.hypot(dy) < INLINE_MOVE_DRAG_THRESHOLD_PX {
            return true;
        }
        drag.moved = true;
        if drag.last_live_sync.elapsed() >= Duration::from_millis(INLINE_MOVE_LIVE_SYNC_MS) {
            if let Some(spec) = self.snapshot.inline_text.as_mut() {
                spec.drag_offset_doc = [0.0, 0.0];
            }
            self.exec_inline_text_hot(
                "inline_text.drag_move",
                CommandInvocation::new("painter.text.inline.update", json!({ "dx": dx, "dy": dy })),
            );
            drag.committed_doc = doc_pos;
            drag.last_live_sync = Instant::now();
        } else if let Some(spec) = self.snapshot.inline_text.as_mut() {
            spec.drag_offset_doc = [dx, dy];
        }
        self.inline_text_drag = Some(drag);
        true
    }

    /// Finishes an active inline text Move drag on pointer release.
    pub(crate) fn on_inline_text_stage_release(&mut self, doc_pos: [f64; 2]) -> Option<Task<PainterMsg>> {
        let drag = self.inline_text_drag.take()?;
        let dx = doc_pos[0] - drag.committed_doc[0];
        let dy = doc_pos[1] - drag.committed_doc[1];
        if let Some(spec) = self.snapshot.inline_text.as_mut() {
            spec.drag_offset_doc = [0.0, 0.0];
        }
        if drag.moved && dx.hypot(dy) > 0.25 {
            self.exec_inline_text_hot(
                "inline_text.drag_move_end",
                CommandInvocation::new("painter.text.inline.update", json!({ "dx": dx, "dy": dy })),
            );
        }
        Some(self.focus_inline_text_sink())
    }

    /// Handles keyboard shortcuts while an inline text session is active (respecting `Edit` vs `Move` mode).
    pub(crate) fn handle_inline_text_key(
        &mut self,
        key: keyboard::Key,
        modifiers: keyboard::Modifiers,
    ) -> Task<PainterMsg> {
        let Some(spec) = self.snapshot.inline_text.clone() else {
            return Task::none();
        };
        if let keyboard::Key::Named(named) = key {
            match named {
                keyboard::key::Named::Escape => {
                    self.inline_text_drag = None;
                    self.exec("inline_text.esc", CommandInvocation::new("painter.text.inline.cancel", json!({})));
                    return Task::none();
                }
                keyboard::key::Named::Enter if modifiers.command() => {
                    self.inline_text_drag = None;
                    let body = self.inline_text_content.text();
                    self.exec(
                        "inline_text.commit",
                        CommandInvocation::new("painter.text.inline.commit", json!({ "body": body })),
                    );
                    return Task::none();
                }
                keyboard::key::Named::Enter if spec.mode == InlineTextOverlayMode::Move => {
                    self.exec(
                        "inline_text.mode_edit",
                        CommandInvocation::new("painter.text.inline.update", json!({ "mode": "edit" })),
                    );
                    return self.focus_inline_text_sink();
                }
                keyboard::key::Named::ArrowLeft
                | keyboard::key::Named::ArrowRight
                | keyboard::key::Named::ArrowUp
                | keyboard::key::Named::ArrowDown
                    if spec.mode == InlineTextOverlayMode::Move =>
                {
                    let step = if modifiers.shift() { 10.0 } else { 1.0 };
                    let (dx, dy) = match named {
                        keyboard::key::Named::ArrowLeft => (-step, 0.0),
                        keyboard::key::Named::ArrowRight => (step, 0.0),
                        keyboard::key::Named::ArrowUp => (0.0, -step),
                        keyboard::key::Named::ArrowDown => (0.0, step),
                        _ => (0.0, 0.0),
                    };
                    self.exec_inline_text_hot(
                        "inline_text.arrow_nudge",
                        CommandInvocation::new("painter.text.inline.update", json!({ "dx": dx, "dy": dy })),
                    );
                    return Task::none();
                }
                _ => {}
            }
        }
        Task::none()
    }

    /// Computes dynamic cursor interaction over the canvas during an active inline text session.
    pub(crate) fn inline_text_cursor_override(&self) -> Option<mouse::Interaction> {
        let spec = self.snapshot.inline_text.as_ref()?;
        if self.inline_text_drag.is_some() {
            return Some(mouse::Interaction::Grabbing);
        }
        if spec.mode == InlineTextOverlayMode::Move || self.modifiers.command() {
            return Some(mouse::Interaction::Grab);
        }
        let doc_pos = self.last_doc_pointer?;
        let eff_zoom = f64::from(self.effective_stage_zoom().max(0.05));
        let border_margin_doc = (12.0 / eff_zoom).clamp(4.0, 28.0);
        match spec.hit_test_region(doc_pos[0], doc_pos[1], border_margin_doc) {
            InlineTextHitRegion::Border => Some(mouse::Interaction::Grab),
            InlineTextHitRegion::Inside => Some(mouse::Interaction::Text),
            InlineTextHitRegion::Outside => None,
        }
    }

    fn effective_stage_zoom(&self) -> f32 {
        let stage_sz = self.last_stage_size.unwrap_or(self.window_size);
        self.snapshot
            .active_doc
            .as_ref()
            .and_then(|d| d.zoom_override)
            .unwrap_or_else(|| self.compute_fit_zoom(stage_sz))
            .max(0.05)
    }

    fn hit_test_inline_text_caret(&self, doc_pos: [f64; 2]) -> Option<(usize, usize)> {
        let guard = self.session.lock().ok()?;
        let ws = guard.slot::<PainterState>().ok()?;
        let docs = guard.slot::<PainterDocumentSlot>().ok()?;
        let doc = docs.active_doc()?;
        let sess = ws.active_inline_text.as_ref().filter(|s| s.doc_id == doc.id)?;
        let metrics = compute_text_layout_metrics(&sess.draft, doc.dpi, docs.fonts.system_loaded);
        Some(metrics.hit_test(doc_pos[0], doc_pos[1]))
    }

    /// Spawns a non-blocking background `iced::Task` to await the shared OS font scan if needed.
    pub(crate) fn maybe_spawn_system_fonts_task(&mut self) -> Task<PainterMsg> {
        if self.system_fonts_task_inflight {
            return Task::none();
        }
        let needs_load = self
            .session
            .lock()
            .ok()
            .and_then(|g| g.slot::<PainterDocumentSlot>().ok().map(|d| !d.fonts.system_loaded && d.fonts.loading))
            .unwrap_or(false);
        if !needs_load {
            return Task::none();
        }
        self.system_fonts_task_inflight = true;
        Task::perform(
            async {
                let (tx, rx) = iced::futures::channel::oneshot::channel();
                let _ = std::thread::Builder::new().name("photon-font-await".to_string()).spawn(move || {
                    let fams = photon_painter_engine::wait_system_font_families();
                    let _ = tx.send(fams);
                });
                rx.await.unwrap_or_else(|_| vec!["Noto Sans".to_string()])
            },
            PainterMsg::SystemFontsLoaded,
        )
    }

    /// Applies an edit/navigation action from the on-canvas IME sink on the hot-path.
    pub(crate) fn handle_inline_text_action(&mut self, action: widget::text_editor::Action) -> Task<PainterMsg> {
        let is_edit = action.is_edit();
        self.inline_text_content.perform(action);
        self.inline_text_caret_visible = true;
        if is_edit && self.snapshot.inline_text.is_some() {
            let body = self.inline_text_content.text();
            self.exec_inline_text_hot(
                "inline_text.update",
                CommandInvocation::new("painter.text.inline.update", json!({ "body": body })),
            );
        } else if self.snapshot.inline_text.is_some() {
            self.sync_inline_text_overlay_from_content();
        }
        Task::none()
    }

    /// Commits the active inline text session as one atomic Undo step.
    pub(crate) fn handle_inline_text_commit(&mut self) -> Task<PainterMsg> {
        if self.snapshot.inline_text.is_some() {
            self.inline_text_drag = None;
            let body = self.inline_text_content.text();
            self.exec(
                "inline_text.commit",
                CommandInvocation::new("painter.text.inline.commit", json!({ "body": body })),
            );
        }
        Task::none()
    }

    /// Cancels the active inline text session and restores pre-session state.
    pub(crate) fn handle_inline_text_cancel(&mut self) -> Task<PainterMsg> {
        if self.snapshot.inline_text.is_some() {
            self.inline_text_drag = None;
            self.exec("inline_text.cancel", CommandInvocation::new("painter.text.inline.cancel", json!({})));
        }
        Task::none()
    }

    /// Toggles caret blink visibility while editing directly on canvas.
    pub(crate) fn handle_inline_text_blink_tick(&mut self) -> Task<PainterMsg> {
        if self.snapshot.inline_text.is_some() && !self.full_text_editor_open {
            self.inline_text_caret_visible = !self.inline_text_caret_visible;
            if let Some(spec) = self.snapshot.inline_text.as_mut() {
                spec.caret_visible = self.inline_text_caret_visible;
            }
        }
        Task::none()
    }

    /// Applies asynchronously loaded OS system font families into `LazyFontCatalog` and refreshes UI.
    pub(crate) fn handle_system_fonts_loaded(&mut self, families: Vec<String>) -> Task<PainterMsg> {
        self.system_fonts_task_inflight = false;
        let mut rebuild_active_text = false;
        if let Ok(mut guard) = self.session.lock() {
            if let Ok(docs) = guard.slot_mut::<PainterDocumentSlot>() {
                let _ = docs.fonts.apply_loaded_system_fonts(families);
                if !docs.fonts.active_family.eq_ignore_ascii_case("Noto Sans") {
                    rebuild_active_text = true;
                }
            }
            if rebuild_active_text {
                let _ = guard.execute(CommandInvocation::new("painter.text.inline.update", json!({})));
            }
        }
        self.refresh_snapshot();
        self.sync_inline_text_overlay_from_content();
        Task::none()
    }
}

#[cfg(test)]
mod tests {
    use iced::widget::text_editor::{Action, Content, Motion};

    use super::{char_index_to_line_col, line_col_to_char_index};

    #[test]
    fn line_col_char_index_roundtrip_vietnamese_multiline() {
        let body = "Xin chào\nViệt Nam\nĐẹp quá";
        let chars: Vec<char> = body.chars().collect();
        for idx in 0..=chars.len() {
            let (line, col) = char_index_to_line_col(body, idx);
            let back = line_col_to_char_index(body, line, col);
            assert_eq!(back, idx, "roundtrip failed at char {idx} -> ({line}, {col})");
        }
        // "chào" is chars [4..8) on line 0; "Việt" is chars [9..13) on line 1.
        assert_eq!(line_col_to_char_index(body, 0, 4), 4);
        assert_eq!(line_col_to_char_index(body, 0, 8), 8);
        assert_eq!(line_col_to_char_index(body, 1, 0), 9);
        assert_eq!(line_col_to_char_index(body, 1, 4), 13);
    }

    #[test]
    fn iced_text_editor_cursor_selection_maps_to_vietnamese_char_range() {
        let mut content: Content<iced::Renderer> = Content::with_text("Xin chào\nViệt Nam");
        content.perform(Action::Move(Motion::DocumentStart));
        // Move to start of "chào" (4 chars right)
        for _ in 0..4 {
            content.perform(Action::Move(Motion::Right));
        }
        // Select "chào" (4 chars right)
        for _ in 0..4 {
            content.perform(Action::Select(Motion::Right));
        }
        let body = content.text();
        let cursor = content.cursor();
        let pos = line_col_to_char_index(&body, cursor.position.line, cursor.position.column);
        let sel = cursor.selection.map(|s| line_col_to_char_index(&body, s.line, s.column));
        assert_eq!(sel, Some(4));
        assert_eq!(pos, 8);
    }
}
