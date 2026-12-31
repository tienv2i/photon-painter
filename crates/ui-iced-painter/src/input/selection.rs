use iced::keyboard::Modifiers;
use photon_painter_engine::{CommandInvocation, MarqueeStyle, PainterTool, SelectOp, WandToolMode};
use serde_json::json;

use crate::{PainterApp, PainterSnapshot};

#[derive(Clone, Copy, Debug)]
pub(crate) struct DragBox {
    pub tool: PainterTool,
    pub start: [f64; 2],
    pub end: [f64; 2],
    pub op: SelectOp,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct PointSelectDraft {
    pub points: Vec<[f64; 2]>,
    pub op: SelectOp,
}

impl PointSelectDraft {
    pub(crate) fn clear(&mut self) {
        self.points.clear();
        self.op = SelectOp::Replace;
    }
}

pub(crate) fn effective_select_op(op: SelectOp, shift: bool, alt: bool) -> SelectOp {
    match (shift, alt) {
        (true, true) => SelectOp::Intersect,
        (true, false) => SelectOp::Add,
        (false, true) => SelectOp::Subtract,
        (false, false) => op,
    }
}

pub(crate) fn resolve_select_op(
    tool: PainterTool,
    bar: SelectOp,
    shift: bool,
    alt: bool,
    has_selection: bool,
) -> SelectOp {
    if tool == PainterTool::SelectionBrush {
        return if alt && !shift {
            SelectOp::Subtract
        } else if shift || bar != SelectOp::Subtract {
            SelectOp::Add
        } else {
            SelectOp::Subtract
        };
    }
    let op = effective_select_op(bar, shift, alt);
    if !has_selection && (shift || alt) && matches!(op, SelectOp::Subtract | SelectOp::Intersect) {
        SelectOp::Replace
    } else {
        op
    }
}

pub(crate) fn constrain_marquee_box(
    snap: &PainterSnapshot,
    anchor: [f64; 2],
    pointer: [f64; 2],
    modifiers: Modifiers,
) -> ([f64; 2], [f64; 2]) {
    let delta = [pointer[0] - anchor[0], pointer[1] - anchor[1]];
    let ratio = match snap.marquee_style {
        MarqueeStyle::FixedRatio => Some(snap.marquee_ratio[0] / snap.marquee_ratio[1]),
        MarqueeStyle::Normal if modifiers.shift() => Some(1.0),
        _ => None,
    };
    let extent = if snap.marquee_style == MarqueeStyle::FixedSize {
        let multiplier = if modifiers.alt() { 0.5 } else { 1.0 };
        snap.marquee_size.map(|px| px * multiplier)
    } else if let Some(ratio) = ratio {
        let width = delta[0].abs().max(delta[1].abs() * ratio);
        [width, width / ratio]
    } else {
        delta.map(f64::abs)
    };
    let signed = [extent[0].copysign(delta[0]), extent[1].copysign(delta[1])];
    let end = [anchor[0] + signed[0], anchor[1] + signed[1]];
    let start = if modifiers.alt() { [anchor[0] - signed[0], anchor[1] - signed[1]] } else { anchor };
    (start, end)
}

impl PainterApp {
    pub(crate) fn selection_gesture_op(&self) -> SelectOp {
        let has_selection = self.snapshot.active_doc.as_ref().is_some_and(|d| d.has_selection);
        resolve_select_op(
            self.snapshot.active_tool,
            self.snapshot.selection_op,
            self.modifiers.shift(),
            self.modifiers.alt(),
            has_selection,
        )
    }

    pub(crate) fn lasso_invocation(&self, points: Vec<[f64; 2]>, op: SelectOp) -> CommandInvocation {
        CommandInvocation::new("painter.select.lasso", json!({ "points": points, "mode": op.id() }))
    }

    pub(super) fn finish_quick_select(&mut self, draft: PointSelectDraft) {
        let op = draft.op.id();
        let pts = draft.points;
        let cmd = match self.snapshot.wand_mode {
            WandToolMode::MagicWand => {
                let Some(&[x, y]) = pts.first() else { return };
                CommandInvocation::new("painter.select.magic_wand", json!({ "x": x, "y": y, "op": op }))
            }
            WandToolMode::SimilarColor => {
                let Some(&[x, y]) = pts.first() else { return };
                CommandInvocation::new("painter.select.similarColor", json!({ "x": x, "y": y, "op": op }))
            }
            WandToolMode::ObjectSelection => {
                let Some(&[x, y]) = pts.first() else { return };
                let args = if pts.len() >= 3 {
                    json!({ "mode": "lasso", "points": pts, "op": op })
                } else {
                    json!({ "mode": "point", "x": x, "y": y, "op": op })
                };
                CommandInvocation::new("painter.select.object", args)
            }
            WandToolMode::QuickSelect => CommandInvocation::new(
                "painter.select.quick",
                json!({ "points": pts, "size": self.snapshot.brush_cursor.map_or(30.0, |cursor| cursor.diameter_px), "op": op }),
            ),
        };
        self.exec("canvas.wand", cmd);
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use iced::{Point, Size, keyboard, mouse};
    use photon_painter_engine::{CommandInvocation, Session};
    use photon_painter_ui_iced_kit::{StagePointerEvent, StagePointerKind};
    use serde_json::json;

    use crate::PainterApp;

    #[test]
    fn selection_gestures_dispatch_boolean_modes_and_brush_diameter() {
        let session = Arc::new(Mutex::new(Session::painter()));
        let (mut app, _) = PainterApp::boot(Arc::clone(&session), 0, [1000.0, 800.0]);
        app.exec("test", CommandInvocation::new("painter.doc.new", json!({ "width": 120, "height": 120 })));
        app.exec(
            "test",
            CommandInvocation::new("painter.select.rect", json!({ "x0": 10, "y0": 10, "x1": 90, "y1": 90 })),
        );
        app.exec("test", CommandInvocation::new("painter.tool.select", json!({ "tool": "marquee_rect" })));

        let pointer = |app: &mut PainterApp, kind, doc_pos: [f64; 2]| {
            let _ = app.handle_stage_pointer(StagePointerEvent {
                kind,
                doc_pos,
                stage_pos: Point::new(doc_pos[0] as f32, doc_pos[1] as f32),
                stage_size: Size::new(500.0, 500.0),
            });
        };
        let press = StagePointerKind::Pressed(mouse::Button::Left);
        let release = StagePointerKind::Released(mouse::Button::Left);
        for (modifiers, mode) in [
            (keyboard::Modifiers::SHIFT, "add"),
            (keyboard::Modifiers::ALT, "subtract"),
            (keyboard::Modifiers::SHIFT | keyboard::Modifiers::ALT, "intersect"),
        ] {
            app.modifiers = modifiers;
            pointer(&mut app, press, [30.0, 30.0]);
            pointer(&mut app, StagePointerKind::Moved, [45.0, 50.0]);
            pointer(&mut app, release, [45.0, 50.0]);
            let dispatched = session.lock().ok().and_then(|g| g.journal().last().map(|entry| entry.invocation.clone()));
            assert_eq!(
                dispatched.map(|invocation| (invocation.id, invocation.params["mode"].clone())),
                Some(("painter.select.rect".to_string(), json!(mode)))
            );
        }

        let _ = app.handle_key_shortcut(keyboard::Key::Character("m".into()), keyboard::Modifiers::SHIFT);
        assert_eq!(app.snapshot.marquee_mode, photon_painter_engine::MarqueeMode::Ellipse);
        let _ = app.handle_key_shortcut(keyboard::Key::Character("l".into()), keyboard::Modifiers::SHIFT);
        assert_eq!(app.snapshot.lasso_mode, photon_painter_engine::LassoMode::Polygonal);
        let _ = app.handle_key_shortcut(keyboard::Key::Character("w".into()), keyboard::Modifiers::SHIFT);
        assert_eq!(app.snapshot.wand_mode, photon_painter_engine::WandToolMode::MagicWand);
        let _ = app.handle_key_shortcut(keyboard::Key::Character("w".into()), keyboard::Modifiers::SHIFT);
        assert_eq!(app.snapshot.wand_mode, photon_painter_engine::WandToolMode::SimilarColor);
        let _ = app.handle_key_shortcut(keyboard::Key::Character("w".into()), keyboard::Modifiers::SHIFT);
        assert_eq!(app.snapshot.wand_mode, photon_painter_engine::WandToolMode::ObjectSelection);
        let _ = app.handle_key_shortcut(keyboard::Key::Character("w".into()), keyboard::Modifiers::SHIFT);
        assert_eq!(app.snapshot.active_tool, photon_painter_engine::PainterTool::SelectionBrush);
        let _ = app.handle_key_shortcut(keyboard::Key::Character("w".into()), keyboard::Modifiers::SHIFT);
        assert_eq!(app.snapshot.active_tool, photon_painter_engine::PainterTool::QuickSelect);
        assert_eq!(app.snapshot.wand_mode, photon_painter_engine::WandToolMode::QuickSelect);
        let _ = app.handle_key_shortcut(keyboard::Key::Character("h".into()), keyboard::Modifiers::CTRL);
        assert!(!app.snapshot.show_selection_edges);

        app.modifiers = keyboard::Modifiers::empty();
        app.exec("test", CommandInvocation::new("painter.brush.set", json!({ "size": 71.0 })));
        pointer(&mut app, press, [60.0, 60.0]);
        pointer(&mut app, release, [60.0, 60.0]);
        let dispatched = session.lock().ok().and_then(|g| g.journal().last().map(|entry| entry.invocation.clone()));
        assert_eq!(
            dispatched.map(|invocation| (invocation.id, invocation.params["size"].clone())),
            Some(("painter.select.quick".to_string(), json!(71.0)))
        );
    }
    #[test]
    fn fill_shortcut_opens_localized_dialog_and_reselect_restores_selection() {
        let session = Arc::new(Mutex::new(Session::painter()));
        let (mut app, _) = PainterApp::boot(session, 0, [1000.0, 800.0]);
        app.exec("test", CommandInvocation::new("painter.doc.new", json!({ "width": 32, "height": 32 })));
        app.exec("test", CommandInvocation::new("painter.select.all", json!({})));
        app.exec("test", CommandInvocation::new("painter.select.deselect", json!({})));
        let _ = app.handle_key_shortcut(
            keyboard::Key::Character("d".into()),
            keyboard::Modifiers::CTRL | keyboard::Modifiers::SHIFT,
        );
        assert!(app.snapshot.active_doc.as_ref().is_some_and(|doc| doc.has_selection));
        for (locale, title) in [("en", "Fill…"), ("vi", "Tô màu…")] {
            app.exec("test.locale", CommandInvocation::new("ui.locale.set", json!({ "locale": locale })));
            app.exec("test.fill_dlg", CommandInvocation::new("painter.dialog.edit.fill", json!({})));
            let dialog = app.snapshot.ui_dialog.as_ref();
            assert_eq!(dialog.map(|dlg| dlg.title.as_str()), Some(title));
            assert!(dialog.is_some_and(|dlg| dlg.fields.iter().any(|field| {
                matches!(&field.kind, photon_painter_engine::DialogFieldKind::LocalizedSelect { options }
                    if options.iter().all(|option| !option.label.is_empty() && !option.label.starts_with("painter.")))
            })));
            let _ = app
                .handle_key_shortcut(keyboard::Key::Named(keyboard::key::Named::Escape), keyboard::Modifiers::empty());
        }
    }

    #[test]
    fn marquee_locks_boolean_op_on_press_while_shift_and_alt_toggle_geometry_live() {
        let session = Arc::new(Mutex::new(Session::painter()));
        let (mut app, _) = PainterApp::boot(Arc::clone(&session), 0, [1000.0, 800.0]);
        app.exec("test", CommandInvocation::new("painter.doc.new", json!({ "width": 200, "height": 200 })));
        app.exec("test", CommandInvocation::new("painter.tool.select", json!({ "tool": "marquee_rect" })));

        let pointer = |app: &mut PainterApp, kind, doc_pos: [f64; 2]| {
            let _ = app.handle_stage_pointer(StagePointerEvent {
                kind,
                doc_pos,
                stage_pos: Point::new(doc_pos[0] as f32, doc_pos[1] as f32),
                stage_size: Size::new(500.0, 500.0),
            });
        };
        let press = StagePointerKind::Pressed(mouse::Button::Left);
        let release = StagePointerKind::Released(mouse::Button::Left);

        // 1. On empty canvas, Alt+Drag (center-out) creates a Replace selection instead of subtracting to empty.
        app.modifiers = keyboard::Modifiers::ALT;
        pointer(&mut app, press, [30.0, 30.0]);
        pointer(&mut app, StagePointerKind::Moved, [45.0, 40.0]);
        pointer(&mut app, release, [45.0, 40.0]);
        assert!(app.snapshot.active_doc.as_ref().is_some_and(|d| d.has_selection));
        let last = session.lock().ok().and_then(|g| g.journal().last().map(|e| e.invocation.clone()));
        assert_eq!(last.map(|i| i.params["mode"].clone()), Some(json!("replace")));

        // 2. Existing selection [15..45, 20..40]: press Shift+MouseDown (locks Add), release Shift mid-drag
        // to draw a non-square rectangle [60..120, 20..50] -> commits Add without square constraint.
        app.modifiers = keyboard::Modifiers::SHIFT;
        pointer(&mut app, press, [60.0, 20.0]);
        pointer(&mut app, StagePointerKind::Moved, [120.0, 50.0]);
        let (sa, sb) = super::constrain_marquee_box(&app.snapshot, [60.0, 20.0], [120.0, 50.0], app.modifiers);
        assert_eq!((sb[0] - sa[0], sb[1] - sa[1]), (60.0, 60.0));
        app.modifiers = keyboard::Modifiers::empty();
        let (ra, rb) = super::constrain_marquee_box(&app.snapshot, [60.0, 20.0], [120.0, 50.0], app.modifiers);
        assert_eq!((rb[0] - ra[0], rb[1] - ra[1]), (60.0, 30.0));
        pointer(&mut app, release, [120.0, 50.0]);
        let last = session.lock().ok().and_then(|g| g.journal().last().map(|e| e.invocation.clone()));
        assert_eq!(
            last.map(|i| (i.params["mode"].clone(), i.params["x1"].clone(), i.params["y1"].clone())),
            Some((json!("add"), json!(120.0), json!(50.0)))
        );
        // Both original [25, 30] and newly added [90, 35] are selected.
        let (orig_sel, added_sel) = session
            .lock()
            .ok()
            .and_then(|g| {
                let doc = g.slot::<photon_painter_engine::painter::PainterDocumentSlot>().ok()?.active_doc()?;
                let sel = doc.selection.as_ref()?;
                Some((sel.byte_at(25, 30) > 0, sel.byte_at(90, 35) > 0))
            })
            .unwrap_or((false, false));
        assert!(orig_sel && added_sel);

        // 3. Start Replace drag with no modifiers, hold Shift mid-drag to constrain to square -> keeps Replace!
        app.modifiers = keyboard::Modifiers::empty();
        pointer(&mut app, press, [10.0, 10.0]);
        app.modifiers = keyboard::Modifiers::SHIFT;
        pointer(&mut app, StagePointerKind::Moved, [40.0, 25.0]);
        pointer(&mut app, release, [40.0, 25.0]);
        let last = session.lock().ok().and_then(|g| g.journal().last().map(|e| e.invocation.clone()));
        assert_eq!(
            last.map(|i| (i.params["mode"].clone(), i.params["x1"].clone(), i.params["y1"].clone())),
            Some((json!("replace"), json!(40.0), json!(40.0)))
        );
    }

    #[test]
    fn polygonal_and_magnetic_lasso_lock_op_at_first_anchor() {
        let session = Arc::new(Mutex::new(Session::painter()));
        let (mut app, _) = PainterApp::boot(Arc::clone(&session), 0, [1000.0, 800.0]);
        app.exec("test", CommandInvocation::new("painter.doc.new", json!({ "width": 120, "height": 120 })));
        app.exec(
            "test",
            CommandInvocation::new("painter.select.rect", json!({ "x0": 5, "y0": 5, "x1": 25, "y1": 25 })),
        );

        let click = |app: &mut PainterApp, doc_pos: [f64; 2]| {
            let _ = app.handle_stage_pointer(StagePointerEvent {
                kind: StagePointerKind::Pressed(mouse::Button::Left),
                doc_pos,
                stage_pos: Point::new(doc_pos[0] as f32, doc_pos[1] as f32),
                stage_size: Size::new(500.0, 500.0),
            });
        };

        // Polygonal lasso: Shift on first click, released before remaining clicks & Enter commit -> Add.
        app.exec(
            "test",
            CommandInvocation::new("painter.tool.select", json!({ "tool": "lasso", "sub_mode": "polygonal" })),
        );
        app.modifiers = keyboard::Modifiers::SHIFT;
        click(&mut app, [40.0, 40.0]);
        app.modifiers = keyboard::Modifiers::empty();
        click(&mut app, [70.0, 40.0]);
        click(&mut app, [70.0, 70.0]);
        let _ =
            app.handle_key_shortcut(keyboard::Key::Named(keyboard::key::Named::Enter), keyboard::Modifiers::empty());
        let last = session.lock().ok().and_then(|g| g.journal().last().map(|e| e.invocation.clone()));
        assert_eq!(
            last.map(|i| (i.id, i.params["mode"].clone())),
            Some(("painter.select.lasso".to_string(), json!("add")))
        );

        // Magnetic lasso: Shift on first anchor, Alt held during straight closing commit -> keeps Add!
        app.exec(
            "test",
            CommandInvocation::new("painter.tool.select", json!({ "tool": "lasso", "sub_mode": "magnetic" })),
        );
        app.modifiers = keyboard::Modifiers::SHIFT;
        click(&mut app, [80.0, 80.0]);
        app.modifiers = keyboard::Modifiers::ALT;
        click(&mut app, [100.0, 80.0]);
        click(&mut app, [100.0, 100.0]);
        let _ =
            app.handle_key_shortcut(keyboard::Key::Named(keyboard::key::Named::Enter), keyboard::Modifiers::empty());
        let last = session.lock().ok().and_then(|g| g.journal().last().map(|e| e.invocation.clone()));
        assert_eq!(
            last.map(|i| (i.id, i.params["mode"].clone())),
            Some(("painter.select.lasso".to_string(), json!("add")))
        );
    }

    #[test]
    fn freehand_lasso_samples_finely_when_zoomed_in() {
        let session = Arc::new(Mutex::new(Session::painter()));
        let (mut app, _) = PainterApp::boot(Arc::clone(&session), 0, [1000.0, 800.0]);
        app.exec("test", CommandInvocation::new("painter.doc.new", json!({ "width": 120, "height": 120 })));
        app.exec("test", CommandInvocation::new("painter.view.setZoom", json!({ "zoom": 8.0 })));
        app.exec(
            "test",
            CommandInvocation::new("painter.tool.select", json!({ "tool": "lasso", "sub_mode": "freehand" })),
        );

        let pointer = |app: &mut PainterApp, kind, doc_pos: [f64; 2]| {
            let _ = app.handle_stage_pointer(StagePointerEvent {
                kind,
                doc_pos,
                stage_pos: Point::new((doc_pos[0] * 8.0) as f32, (doc_pos[1] * 8.0) as f32),
                stage_size: Size::new(800.0, 600.0),
            });
        };
        pointer(&mut app, StagePointerKind::Pressed(mouse::Button::Left), [10.0, 10.0]);
        // Move in 0.5 doc-px increments (4 screen-px at 800% zoom) — must record fine points, not skip 3 doc-px!
        for step in 1..=6 {
            let d = 10.0 + f64::from(step) * 0.5;
            pointer(&mut app, StagePointerKind::Moved, [d, 10.0 + f64::from(step) * 0.25]);
        }
        assert!(
            app.lasso_draft.points.len() >= 6,
            "zoomed-in freehand lasso must record sub-pixel screen-space steps, got {} points",
            app.lasso_draft.points.len()
        );
    }

    #[test]
    fn polygonal_lasso_ctrl_click_closes_or_cancels_outline() {
        let session = Arc::new(Mutex::new(Session::painter()));
        let (mut app, _) = PainterApp::boot(Arc::clone(&session), 0, [1000.0, 800.0]);
        app.exec("test", CommandInvocation::new("painter.doc.new", json!({ "width": 120, "height": 120 })));
        app.exec(
            "test",
            CommandInvocation::new("painter.tool.select", json!({ "tool": "lasso", "sub_mode": "polygonal" })),
        );
        let click = |app: &mut PainterApp, doc_pos: [f64; 2]| {
            let _ = app.handle_stage_pointer(StagePointerEvent {
                kind: StagePointerKind::Pressed(mouse::Button::Left),
                doc_pos,
                stage_pos: Point::new(doc_pos[0] as f32, doc_pos[1] as f32),
                stage_size: Size::new(800.0, 600.0),
            });
        };
        // Single vertex + Ctrl-click cancels the unfinished outline cleanly.
        click(&mut app, [10.0, 10.0]);
        assert_eq!(app.lasso_draft.points.len(), 1);
        app.modifiers = keyboard::Modifiers::COMMAND;
        click(&mut app, [20.0, 20.0]);
        assert!(app.lasso_draft.points.is_empty());

        // 3 vertices + Ctrl-click closes and commits the polygon selection.
        app.modifiers = keyboard::Modifiers::empty();
        click(&mut app, [10.0, 10.0]);
        click(&mut app, [60.0, 10.0]);
        click(&mut app, [60.0, 60.0]);
        app.modifiers = keyboard::Modifiers::COMMAND;
        click(&mut app, [30.0, 40.0]);
        assert!(app.lasso_draft.points.is_empty());
        let last = session.lock().ok().and_then(|g| g.journal().last().map(|e| e.invocation.id.clone()));
        assert_eq!(last.as_deref(), Some("painter.select.lasso"));
    }

    #[test]
    fn painting_tools_show_not_allowed_cursor_on_locked_or_type_layer() {
        let session = Arc::new(Mutex::new(Session::painter()));
        let (mut app, _) = PainterApp::boot(Arc::clone(&session), 0, [1000.0, 800.0]);
        app.exec("test", CommandInvocation::new("painter.doc.new", json!({ "width": 120, "height": 120 })));
        app.exec("test", CommandInvocation::new("painter.tool.select", json!({ "tool": "brush" })));
        assert_eq!(app.compute_cursor_override(), None);

        // Lock active raster layer -> NotAllowed for Brush.
        app.exec("test", CommandInvocation::new("painter.layer.toggleLock", json!({})));
        assert_eq!(app.compute_cursor_override(), Some(mouse::Interaction::NotAllowed));

        // Add a Type layer -> NotAllowed for Brush and Eraser.
        app.exec("test", CommandInvocation::new("painter.text.add", json!({ "text": "Hi", "x": 10, "y": 20 })));
        assert_eq!(app.compute_cursor_override(), Some(mouse::Interaction::NotAllowed));
        app.exec("test", CommandInvocation::new("painter.tool.select", json!({ "tool": "eraser" })));
        assert_eq!(app.compute_cursor_override(), Some(mouse::Interaction::NotAllowed));
    }

    #[test]
    fn transform_slot_highlights_active_and_shortcut_tool_switch_commits_transform_and_clears_drafts() {
        let session = Arc::new(Mutex::new(Session::painter()));
        let (mut app, _) = PainterApp::boot(Arc::clone(&session), 0, [1000.0, 800.0]);
        app.exec("test", CommandInvocation::new("painter.doc.new", json!({ "width": 120, "height": 120 })));
        app.exec("test", CommandInvocation::new("painter.layer.add", json!({ "name": "Paint" })));
        app.exec(
            "test",
            CommandInvocation::new("painter.select.rect", json!({ "x": 10, "y": 10, "width": 40, "height": 40 })),
        );
        app.exec("test", CommandInvocation::new("painter.edit.fill", json!({ "color": "#00ff00" })));
        app.exec("test", CommandInvocation::new("painter.select.deselect", json!({})));

        // Enter Free Transform -> Transform slot on Tool Rail is active; regular tools are inactive.
        app.exec("test", CommandInvocation::new("painter.transform.begin", json!({ "mode": "free_transform" })));
        assert!(app.snapshot.transform_overlay.is_some());
        let transform_slot_active = app
            .snapshot
            .tool_rail
            .sections
            .iter()
            .flat_map(|s| &s.slots)
            .find(|slot| slot.active_item.id.starts_with("move."))
            .is_some_and(|slot| slot.active);
        assert!(transform_slot_active, "Transform slot must highlight active during Free Transform");

        // Pressing shortcut `B` (Brush) auto-commits Transform and switches cleanly to Brush.
        let _ = app.handle_key_shortcut(keyboard::Key::Character("b".into()), keyboard::Modifiers::empty());
        assert!(app.snapshot.transform_overlay.is_none());
        assert_eq!(app.snapshot.active_tool, photon_painter_engine::PainterTool::Brush);

        // Start a Polygonal Lasso draft, then switch via shortcut `C` (Crop) -> lasso_draft is cleared.
        app.exec(
            "test",
            CommandInvocation::new("painter.tool.select", json!({ "tool": "lasso", "sub_mode": "polygonal" })),
        );
        let _ = app.handle_stage_pointer(StagePointerEvent {
            kind: StagePointerKind::Pressed(mouse::Button::Left),
            doc_pos: [20.0, 20.0],
            stage_pos: Point::new(20.0, 20.0),
            stage_size: Size::new(800.0, 600.0),
        });
        assert_eq!(app.lasso_draft.points.len(), 1);
        let _ = app.handle_key_shortcut(keyboard::Key::Character("c".into()), keyboard::Modifiers::empty());
        assert!(app.lasso_draft.points.is_empty());
        assert_eq!(app.snapshot.active_tool, photon_painter_engine::PainterTool::Crop);
    }

    #[test]
    fn polygonal_lasso_shift_z_and_backspace_undo_nodes_without_switching_to_zoom() {
        let session = Arc::new(Mutex::new(Session::painter()));
        let (mut app, _) = PainterApp::boot(Arc::clone(&session), 0, [800.0, 600.0]);
        app.exec("test", CommandInvocation::new("painter.doc.new", json!({ "width": 200, "height": 200 })));
        app.exec(
            "test",
            CommandInvocation::new("painter.tool.select", json!({ "tool": "lasso", "sub_mode": "polygonal" })),
        );
        for [x, y] in [[20.0, 20.0], [100.0, 20.0], [100.0, 100.0]] {
            let _ = app.handle_stage_pointer(StagePointerEvent {
                kind: StagePointerKind::Pressed(mouse::Button::Left),
                doc_pos: [x, y],
                stage_pos: Point::new(x as f32, y as f32),
                stage_size: Size::new(800.0, 600.0),
            });
        }
        assert_eq!(app.lasso_draft.points.len(), 3);

        // Shift+Z removes the last placed polygon node without switching to Zoom tool.
        let _ = app.handle_key_shortcut(keyboard::Key::Character("Z".into()), keyboard::Modifiers::SHIFT);
        assert_eq!(app.lasso_draft.points.len(), 2);
        assert_eq!(app.snapshot.active_tool, photon_painter_engine::PainterTool::Lasso);

        // Backspace also removes the last node.
        let _ = app
            .handle_key_shortcut(keyboard::Key::Named(keyboard::key::Named::Backspace), keyboard::Modifiers::empty());
        assert_eq!(app.lasso_draft.points.len(), 1);

        // Removing the final node clears the draft, and an extra Shift+Z still stays on Lasso (never jumps to Zoom).
        let _ = app.handle_key_shortcut(keyboard::Key::Character("z".into()), keyboard::Modifiers::SHIFT);
        assert!(app.lasso_draft.points.is_empty());
        let _ = app.handle_key_shortcut(keyboard::Key::Character("z".into()), keyboard::Modifiers::SHIFT);
        assert_eq!(app.snapshot.active_tool, photon_painter_engine::PainterTool::Lasso);
    }

    #[test]
    fn file_menu_exposes_save_as_and_export_as_with_distinct_shortcuts() {
        let session = Arc::new(Mutex::new(Session::painter()));
        let (mut app, _) = PainterApp::boot(Arc::clone(&session), 0, [800.0, 600.0]);
        app.exec("test", CommandInvocation::new("painter.doc.new", json!({ "width": 64, "height": 64 })));
        let file_menu = app.snapshot.menu_bar.menus.iter().find(|m| m.id == "file");
        let items = file_menu.map(|m| m.items.as_slice()).unwrap_or(&[]);
        let has_save_as = items.iter().any(|n| {
            matches!(
                n,
                photon_painter_ui_kit::MenuNode::Action { id, command_id, shortcut, .. }
                    if id == "file.save_as" && command_id == "painter.dialog.saveAs" && shortcut == "Ctrl+Shift+S"
            )
        });
        let has_export = items.iter().any(|n| {
            matches!(
                n,
                photon_painter_ui_kit::MenuNode::Action { id, command_id, shortcut, .. }
                    if id == "file.export" && command_id == "painter.dialog.export" && shortcut == "Ctrl+Alt+S"
            )
        });
        assert!(has_save_as, "File menu must include Save As… (Ctrl+Shift+S)");
        assert!(has_export, "File menu must include Export As… (Ctrl+Alt+S)");
    }

    #[test]
    fn direct_select_double_click_on_segment_inserts_anchor_and_options_expose_edit_shapes_controls() {
        let session = Arc::new(Mutex::new(Session::painter()));
        let (mut app, _) = PainterApp::boot(Arc::clone(&session), 0, [1000.0, 800.0]);
        app.exec("test", CommandInvocation::new("painter.doc.new", json!({ "width": 200, "height": 200 })));
        app.exec(
            "test",
            CommandInvocation::new(
                "painter.shape.create",
                json!({ "kind": "rect", "x0": 20, "y0": 20, "x1": 140, "y1": 100 }),
            ),
        );
        app.exec("test", CommandInvocation::new("painter.tool.select", json!({ "tool": "direct_select" })));
        assert_eq!(app.snapshot.vector_knots.len(), 4);

        // Verify Edit Shapes toolbar controls (segmentToLine, segmentToCurve, mergeNodes, convertToPath) are present.
        let ids: Vec<&str> = app
            .snapshot
            .options_bar
            .controls
            .iter()
            .filter_map(|c| match c {
                photon_painter_ui_kit::OptionControlSpec::IconAction { id, .. } => Some(id.as_str()),
                _ => None,
            })
            .collect();
        for expected in ["path.seg.line", "path.seg.curve", "path.merge_nodes", "path.convert_to_path"] {
            assert!(ids.contains(&expected), "DirectSelect options bar missing `{expected}`");
        }

        // Double-click directly on top edge segment (midpoint x=80, y=20) inserts a 5th anchor.
        let click = |app: &mut PainterApp, pos: [f64; 2]| {
            let _ = app.handle_stage_pointer(StagePointerEvent {
                kind: StagePointerKind::Pressed(mouse::Button::Left),
                doc_pos: pos,
                stage_pos: Point::new(pos[0] as f32, pos[1] as f32),
                stage_size: Size::new(800.0, 600.0),
            });
            let _ = app.handle_stage_pointer(StagePointerEvent {
                kind: StagePointerKind::Released(mouse::Button::Left),
                doc_pos: pos,
                stage_pos: Point::new(pos[0] as f32, pos[1] as f32),
                stage_size: Size::new(800.0, 600.0),
            });
        };
        click(&mut app, [80.0, 20.0]);
        click(&mut app, [80.0, 20.0]);
        assert_eq!(app.snapshot.vector_knots.len(), 5);
    }

    #[test]
    fn convert_point_options_bar_exposes_node_and_segment_actions_with_resolved_i18n() {
        let session = Arc::new(Mutex::new(Session::painter()));
        let (mut app, _) = PainterApp::boot(Arc::clone(&session), 0, [1000.0, 800.0]);
        app.exec("test", CommandInvocation::new("painter.doc.new", json!({ "width": 200, "height": 200 })));
        app.exec(
            "test",
            CommandInvocation::new(
                "painter.shape.create",
                json!({ "kind": "rect", "x0": 20, "y0": 20, "x1": 140, "y1": 100 }),
            ),
        );
        app.exec("test", CommandInvocation::new("painter.tool.select", json!({ "tool": "convert_point" })));

        for locale in ["en", "vi"] {
            app.exec("test.locale", CommandInvocation::new("ui.locale.set", json!({ "locale": locale })));
            let controls = &app.snapshot.options_bar.controls;
            let icon_ids: Vec<&str> = controls
                .iter()
                .filter_map(|c| match c {
                    photon_painter_ui_kit::OptionControlSpec::IconAction { id, .. } => Some(id.as_str()),
                    _ => None,
                })
                .collect();
            for expected in [
                "path.mode.sharp",
                "path.mode.cusp",
                "path.mode.smooth",
                "path.mode.symmetric",
                "path.seg.line",
                "path.seg.curve",
                "path.convert_to_path",
                "path.select_all",
                "path.deselect",
                "convert.swap_fill_stroke",
                "convert.to_sel",
                "convert.rasterize",
            ] {
                assert!(icon_ids.contains(&expected), "ConvertPoint ({locale}) options bar missing `{expected}`");
            }
            assert!(
                controls.iter().any(|c| matches!(
                    c,
                    photon_painter_ui_kit::OptionControlSpec::Dropdown { id, .. } if id == "convert.select_scope"
                )),
                "ConvertPoint ({locale}) missing scope dropdown"
            );
            for swatch_id in ["convert.fill_color", "convert.stroke_color"] {
                assert!(
                    controls.iter().any(|c| matches!(
                        c,
                        photon_painter_ui_kit::OptionControlSpec::ColorSwatch { id, .. } if id == swatch_id
                    )),
                    "ConvertPoint ({locale}) missing `{swatch_id}` swatch"
                );
            }
            for ctrl in controls {
                match ctrl {
                    photon_painter_ui_kit::OptionControlSpec::IconAction { tooltip, .. } => {
                        assert!(!tooltip.is_empty() && !tooltip.starts_with("painter."), "raw i18n tooltip: {tooltip}");
                    }
                    photon_painter_ui_kit::OptionControlSpec::Dropdown { tooltip, options, .. } => {
                        assert!(!tooltip.is_empty() && !tooltip.starts_with("painter."), "raw i18n tooltip: {tooltip}");
                        for (_, label) in options {
                            assert!(!label.is_empty() && !label.starts_with("painter."), "raw i18n option: {label}");
                        }
                    }
                    photon_painter_ui_kit::OptionControlSpec::ColorSwatch { label, tooltip, .. } => {
                        assert!(!label.is_empty() && !label.starts_with("painter."), "raw i18n label: {label}");
                        assert!(!tooltip.is_empty() && !tooltip.starts_with("painter."), "raw i18n tooltip: {tooltip}");
                    }
                    _ => {}
                }
            }
        }

        // Convert to Path is enabled on a live shape; node/segment actions enable once a node is selected.
        let is_enabled = |app: &PainterApp, target_id: &str| {
            app.snapshot.options_bar.controls.iter().any(|c| {
                matches!(
                    c,
                    photon_painter_ui_kit::OptionControlSpec::IconAction { id, enabled, .. }
                        if id == target_id && *enabled
                )
            })
        };
        assert!(is_enabled(&app, "path.convert_to_path"));
        assert!(!is_enabled(&app, "path.mode.sharp"));
        app.exec("test", CommandInvocation::new("painter.path.selectNode", json!({ "subpath_idx": 0, "knot_idx": 0 })));
        assert!(is_enabled(&app, "path.mode.sharp"));
        assert!(is_enabled(&app, "path.seg.line"));
        assert!(is_enabled(&app, "path.seg.curve"));
    }

    #[test]
    fn convert_point_single_click_converts_smooth_node_to_sharp() {
        let session = Arc::new(Mutex::new(Session::painter()));
        let (mut app, _) = PainterApp::boot(Arc::clone(&session), 0, [1000.0, 800.0]);
        app.exec("test", CommandInvocation::new("painter.doc.new", json!({ "width": 200, "height": 200 })));
        app.exec(
            "test",
            CommandInvocation::new(
                "painter.shape.create",
                json!({ "kind": "ellipse", "x0": 20, "y0": 20, "x1": 140, "y1": 100 }),
            ),
        );
        app.exec("test", CommandInvocation::new("painter.tool.select", json!({ "tool": "convert_point" })));

        let knot0 = app.snapshot.vector_knots.first().copied();
        let Some(k0) = knot0 else {
            assert!(knot0.is_some(), "expected ellipse vector knots");
            return;
        };
        assert!(
            (k0.in_ctrl[0] - k0.anchor[0]).hypot(k0.in_ctrl[1] - k0.anchor[1]) > 1.0
                && (k0.out_ctrl[0] - k0.anchor[0]).hypot(k0.out_ctrl[1] - k0.anchor[1]) > 1.0,
            "ellipse knot 0 should start with non-zero smooth handles"
        );

        let pos = k0.anchor;
        let _ = app.handle_stage_pointer(StagePointerEvent {
            kind: StagePointerKind::Pressed(mouse::Button::Left),
            doc_pos: pos,
            stage_pos: Point::new(pos[0] as f32, pos[1] as f32),
            stage_size: Size::new(800.0, 600.0),
        });
        let _ = app.handle_stage_pointer(StagePointerEvent {
            kind: StagePointerKind::Released(mouse::Button::Left),
            doc_pos: pos,
            stage_pos: Point::new(pos[0] as f32, pos[1] as f32),
            stage_size: Size::new(800.0, 600.0),
        });

        let after = app.snapshot.vector_knots.first().copied();
        let Some(after) = after else {
            assert!(after.is_some(), "expected ellipse vector knots after click");
            return;
        };
        assert!(
            (after.in_ctrl[0] - after.anchor[0]).hypot(after.in_ctrl[1] - after.anchor[1]) < 1e-4
                && (after.out_ctrl[0] - after.anchor[0]).hypot(after.out_ctrl[1] - after.anchor[1]) < 1e-4,
            "single-clicking smooth node with ConvertPoint must retract handles to anchor (Sharp): {after:?}"
        );
    }

    #[test]
    fn convert_point_segment_drag_starts_segment_bend() {
        let session = Arc::new(Mutex::new(Session::painter()));
        let (mut app, _) = PainterApp::boot(Arc::clone(&session), 0, [1000.0, 800.0]);
        app.exec("test", CommandInvocation::new("painter.doc.new", json!({ "width": 200, "height": 200 })));
        app.exec(
            "test",
            CommandInvocation::new(
                "painter.shape.create",
                json!({ "kind": "rect", "x0": 20, "y0": 20, "x1": 140, "y1": 100 }),
            ),
        );
        app.exec("test", CommandInvocation::new("painter.tool.select", json!({ "tool": "convert_point" })));

        // Press on top segment midpoint (80, 20) -> begins segment bend.
        let _ = app.handle_stage_pointer(StagePointerEvent {
            kind: StagePointerKind::Pressed(mouse::Button::Left),
            doc_pos: [80.0, 20.0],
            stage_pos: Point::new(80.0, 20.0),
            stage_size: Size::new(800.0, 600.0),
        });
        assert!(app.bending_path_segment, "ConvertPoint press on segment must start segment bend");
        let bend_active = session
            .lock()
            .ok()
            .and_then(|g| g.slot::<photon_painter_engine::PainterState>().ok().map(|ws| ws.active_path_bend.is_some()))
            .unwrap_or(false);
        assert!(bend_active, "engine active_path_bend must be active");

        // Drag downward to bend the top segment, then release.
        let _ = app.handle_stage_pointer(StagePointerEvent {
            kind: StagePointerKind::Moved,
            doc_pos: [80.0, 50.0],
            stage_pos: Point::new(80.0, 50.0),
            stage_size: Size::new(800.0, 600.0),
        });
        let _ = app.handle_stage_pointer(StagePointerEvent {
            kind: StagePointerKind::Released(mouse::Button::Left),
            doc_pos: [80.0, 50.0],
            stage_pos: Point::new(80.0, 50.0),
            stage_size: Size::new(800.0, 600.0),
        });
        assert!(!app.bending_path_segment);
        let bent = app.snapshot.vector_knots.first().is_some_and(|k| (k.out_ctrl[1] - 20.0).abs() > 1.0);
        assert!(bent, "dragging segment with ConvertPoint must bend segment handles");
    }

    #[test]
    fn add_layer_menu_closes_on_backdrop_click_command_run_toggle_and_top_menu() {
        use photon_painter_ui_iced_kit::StudioEvent;
        let session = Arc::new(Mutex::new(Session::painter()));
        let (mut app, _) = PainterApp::boot(Arc::clone(&session), 0, [1200.0, 800.0]);
        app.exec("test", CommandInvocation::new("painter.doc.new", json!({ "width": 120, "height": 120 })));

        // 1. Open -> backdrop CloseMenu closes cleanly.
        let _ = app.handle_studio_event(StudioEvent::OpenAddLayerMenu);
        assert!(app.snapshot.add_layer_menu.is_some());
        let _ = app.handle_studio_event(StudioEvent::CloseMenu);
        assert!(app.add_layer_menu.is_none());
        assert!(app.snapshot.add_layer_menu.is_none());

        // 2. Open -> selecting a command closes the popup even after refresh_snapshot.
        let _ = app.handle_studio_event(StudioEvent::OpenAddLayerMenu);
        assert!(app.snapshot.add_layer_menu.is_some());
        let _ = app.handle_studio_event(StudioEvent::RunCommand {
            command_id: "painter.layer.addAdjustment".to_string(),
            params: json!({ "kind": "clarity_dehaze" }),
        });
        assert!(app.add_layer_menu.is_none());
        assert!(app.snapshot.add_layer_menu.is_none());

        // 3. Open -> clicking OpenAddLayerMenu again toggles closed.
        let _ = app.handle_studio_event(StudioEvent::OpenAddLayerMenu);
        assert!(app.snapshot.add_layer_menu.is_some());
        let _ = app.handle_studio_event(StudioEvent::OpenAddLayerMenu);
        assert!(app.add_layer_menu.is_none());
        assert!(app.snapshot.add_layer_menu.is_none());

        // 4. Open -> opening a top menu closes add_layer_menu.
        let _ = app.handle_studio_event(StudioEvent::OpenAddLayerMenu);
        assert!(app.snapshot.add_layer_menu.is_some());
        let _ = app.handle_studio_event(StudioEvent::ToggleMenu("file".to_string()));
        assert!(app.add_layer_menu.is_none());
        assert!(app.snapshot.add_layer_menu.is_none());
    }

    #[test]
    fn selection_options_bar_exposes_xor_and_has_no_duplicate_controls_in_en_and_vi() {
        use std::collections::HashSet;

        use photon_painter_engine::IconId;
        use photon_painter_ui_kit::OptionControlSpec;

        let session = Arc::new(Mutex::new(Session::painter()));
        let (mut app, _) = PainterApp::boot(Arc::clone(&session), 0, [1200.0, 800.0]);
        app.exec("test", CommandInvocation::new("painter.doc.new", json!({ "width": 120, "height": 120 })));

        let tool_configs = [
            json!({ "tool": "marquee_rect" }),
            json!({ "tool": "lasso", "sub_mode": "freehand" }),
            json!({ "tool": "quick_select", "sub_mode": "quick_select" }),
            json!({ "tool": "quick_select", "sub_mode": "magic_wand" }),
            json!({ "tool": "quick_select", "sub_mode": "similar_color" }),
            json!({ "tool": "quick_select", "sub_mode": "object_selection" }),
        ];

        for locale in ["en", "vi"] {
            app.exec("test.locale", CommandInvocation::new("ui.locale.set", json!({ "locale": locale })));
            for cfg in &tool_configs {
                app.exec("test.tool", CommandInvocation::new("painter.tool.select", cfg.clone()));
                let controls = &app.snapshot.options_bar.controls;
                let xor_btn = controls.iter().find_map(|c| match c {
                    OptionControlSpec::IconAction { id, icon, tooltip, params, .. }
                        if id == "painter.select.op.xor" =>
                    {
                        Some((*icon, tooltip.as_str(), &params["op"]))
                    }
                    _ => None,
                });
                let Some((icon, tooltip, op_param)) = xor_btn else {
                    assert!(xor_btn.is_some(), "missing XOR button for {cfg} in locale {locale}");
                    continue;
                };
                assert_eq!(icon, IconId::SelectXor);
                assert_eq!(op_param, &json!("xor"));
                assert!(
                    !tooltip.is_empty() && !tooltip.starts_with("painter."),
                    "unresolved XOR tooltip in {locale}: {tooltip}"
                );

                let mut seen_ids = HashSet::new();
                let mut invert_count = 0usize;
                for c in controls {
                    let id = match c {
                        OptionControlSpec::IconAction { id, .. }
                        | OptionControlSpec::Action { id, .. }
                        | OptionControlSpec::Toggle { id, .. }
                        | OptionControlSpec::Scrubber { id, .. }
                        | OptionControlSpec::Dropdown { id, .. }
                        | OptionControlSpec::ColorSwatch { id, .. }
                        | OptionControlSpec::SegmentedIcons { id, .. } => Some(id.as_str()),
                        _ => None,
                    };
                    if let Some(id) = id {
                        assert!(
                            seen_ids.insert(id.to_string()),
                            "duplicate control id `{id}` for {cfg} in locale {locale}"
                        );
                        if id == "sel.invert" {
                            invert_count += 1;
                        }
                    }
                }
                assert_eq!(invert_count, 1, "expected exactly 1 `sel.invert` for {cfg} in locale {locale}");
            }
        }
    }

    #[test]
    fn lasso_and_magic_wand_drag_inside_selection_moves_outline_with_shift_constrain() {
        let session = Arc::new(Mutex::new(Session::painter()));
        let (mut app, _) = PainterApp::boot(Arc::clone(&session), 0, [1000.0, 800.0]);
        app.exec("test", CommandInvocation::new("painter.doc.new", json!({ "width": 200, "height": 200 })));
        app.exec(
            "test",
            CommandInvocation::new("painter.select.rect", json!({ "x0": 20, "y0": 20, "x1": 60, "y1": 60 })),
        );

        let pointer = |app: &mut PainterApp, kind, doc_pos: [f64; 2]| {
            let _ = app.handle_stage_pointer(StagePointerEvent {
                kind,
                doc_pos,
                stage_pos: Point::new(doc_pos[0] as f32, doc_pos[1] as f32),
                stage_size: Size::new(500.0, 500.0),
            });
        };
        let sel_bounds = |session: &Arc<Mutex<Session>>| {
            session.lock().ok().and_then(|g| {
                let doc = g.slot::<photon_painter_engine::painter::PainterDocumentSlot>().ok()?.active_doc()?;
                doc.selection.as_ref()?.bounds().map(|b| (b.x0, b.y0, b.x1, b.y1))
            })
        };

        // 1. Freehand Lasso: press inside selection, hold Shift while dragging (+30, +4) -> snaps to (+30, 0).
        app.exec(
            "test",
            CommandInvocation::new("painter.tool.select", json!({ "tool": "lasso", "sub_mode": "freehand" })),
        );
        app.modifiers = keyboard::Modifiers::empty();
        pointer(&mut app, StagePointerKind::Pressed(mouse::Button::Left), [40.0, 40.0]);
        assert!(app.selection_outline_start_doc_pos.is_some(), "Lasso inside selection must start outline drag");
        app.modifiers = keyboard::Modifiers::SHIFT;
        pointer(&mut app, StagePointerKind::Moved, [70.0, 44.0]);
        pointer(&mut app, StagePointerKind::Released(mouse::Button::Left), [70.0, 44.0]);
        assert_eq!(sel_bounds(&session), Some((50, 20, 90, 60)));

        // 2. Magic Wand: press inside shifted selection, hold Shift while dragging (+4, +40) -> snaps to (0, +40).
        app.exec(
            "test",
            CommandInvocation::new("painter.tool.select", json!({ "tool": "quick_select", "sub_mode": "magic_wand" })),
        );
        app.modifiers = keyboard::Modifiers::empty();
        pointer(&mut app, StagePointerKind::Pressed(mouse::Button::Left), [70.0, 40.0]);
        assert!(app.selection_outline_start_doc_pos.is_some(), "MagicWand inside selection must start outline drag");
        app.modifiers = keyboard::Modifiers::SHIFT;
        pointer(&mut app, StagePointerKind::Moved, [74.0, 80.0]);
        pointer(&mut app, StagePointerKind::Released(mouse::Button::Left), [74.0, 80.0]);
        assert_eq!(sel_bounds(&session), Some((50, 60, 90, 100)));
    }

    #[test]
    fn marquee_space_drag_repositions_live_without_panning_camera() {
        let session = Arc::new(Mutex::new(Session::painter()));
        let (mut app, _) = PainterApp::boot(Arc::clone(&session), 0, [1000.0, 800.0]);
        app.exec("test", CommandInvocation::new("painter.doc.new", json!({ "width": 200, "height": 200 })));
        app.exec("test", CommandInvocation::new("painter.tool.select", json!({ "tool": "marquee_rect" })));

        let initial_pan = app.snapshot.active_doc.as_ref().map(|d| d.pan);
        let pointer = |app: &mut PainterApp, kind, doc_pos: [f64; 2]| {
            let _ = app.handle_stage_pointer(StagePointerEvent {
                kind,
                doc_pos,
                stage_pos: Point::new(doc_pos[0] as f32, doc_pos[1] as f32),
                stage_size: Size::new(500.0, 500.0),
            });
        };

        pointer(&mut app, StagePointerKind::Pressed(mouse::Button::Left), [20.0, 20.0]);
        pointer(&mut app, StagePointerKind::Moved, [60.0, 50.0]);
        assert!(app.drag_box.is_some());

        // Press Space mid-Marquee drag: must NOT pan or cancel drag_box.
        let _ = app.handle_key_pressed(
            keyboard::Key::Named(keyboard::key::Named::Space),
            keyboard::key::Physical::Code(keyboard::key::Code::Space),
            keyboard::Modifiers::empty(),
        );
        assert!(app.space_held);
        assert!(!app.panning);
        assert!(app.drag_box.is_some());

        // Drag by (+25, +20): both start and end translate live without panning camera.
        pointer(&mut app, StagePointerKind::Moved, [85.0, 70.0]);
        assert!(!app.panning);
        assert_eq!(app.snapshot.active_doc.as_ref().map(|d| d.pan), initial_pan);
        let shifted = app.drag_box.map(|b| (b.start, b.end));
        assert_eq!(shifted, Some(([45.0, 40.0], [85.0, 70.0])));

        pointer(&mut app, StagePointerKind::Released(mouse::Button::Left), [85.0, 70.0]);
        let last = session.lock().ok().and_then(|g| g.journal().last().map(|e| e.invocation.clone()));
        assert_eq!(
            last.map(|i| (
                i.id,
                i.params["x0"].clone(),
                i.params["y0"].clone(),
                i.params["x1"].clone(),
                i.params["y1"].clone()
            )),
            Some(("painter.select.rect".to_string(), json!(45.0), json!(40.0), json!(85.0), json!(70.0)))
        );
    }

    #[test]
    fn path_select_exposes_transform_controls_on_single_vector_when_show_transform_false() {
        let session = Arc::new(Mutex::new(Session::painter()));
        let (mut app, _) = PainterApp::boot(Arc::clone(&session), 0, [1000.0, 800.0]);
        app.exec("test", CommandInvocation::new("painter.doc.new", json!({ "width": 200, "height": 200 })));
        app.exec(
            "test",
            CommandInvocation::new(
                "painter.shape.create",
                json!({ "kind": "rect", "x0": 30.0, "y0": 30.0, "x1": 130.0, "y1": 90.0 }),
            ),
        );
        app.exec("test", CommandInvocation::new("painter.move.options.set", json!({ "show_transform": false })));
        app.exec("test", CommandInvocation::new("painter.tool.select", json!({ "tool": "path_select" })));

        assert!(
            app.snapshot.active_doc.as_ref().is_some_and(|d| d.move_transformable),
            "single selected vector shape must be move_transformable"
        );
        assert!(
            app.snapshot.move_show_transform_box_uv.is_some(),
            "PathSelect must expose move_show_transform_box_uv even when move_show_transform == false"
        );
        assert!(
            app.snapshot.move_transform_controls().is_some(),
            "PathSelect must expose bounding-box transform controls even when move_show_transform == false"
        );
    }

    #[test]
    fn path_select_click_outside_and_escape_deselect_hiding_overlays_and_reselect_restores() {
        let session = Arc::new(Mutex::new(Session::painter()));
        let (mut app, _) = PainterApp::boot(Arc::clone(&session), 0, [1000.0, 800.0]);
        app.exec("test", CommandInvocation::new("painter.doc.new", json!({ "width": 200, "height": 200 })));
        app.exec(
            "test",
            CommandInvocation::new(
                "painter.shape.create",
                json!({ "kind": "rect", "x0": 30.0, "y0": 30.0, "x1": 130.0, "y1": 90.0 }),
            ),
        );
        app.exec("test", CommandInvocation::new("painter.tool.select", json!({ "tool": "path_select" })));

        assert!(app.snapshot.move_show_transform_box_uv.is_some());
        assert!(!app.snapshot.vector_knots.is_empty());
        assert!(!app.snapshot.live_corner_handles.is_empty());

        let click = |app: &mut PainterApp, pos: [f64; 2]| {
            let _ = app.handle_stage_pointer(StagePointerEvent {
                kind: StagePointerKind::Pressed(mouse::Button::Left),
                doc_pos: pos,
                stage_pos: Point::new(pos[0] as f32, pos[1] as f32),
                stage_size: Size::new(1000.0, 800.0),
            });
            let _ = app.handle_stage_pointer(StagePointerEvent {
                kind: StagePointerKind::Released(mouse::Button::Left),
                doc_pos: pos,
                stage_pos: Point::new(pos[0] as f32, pos[1] as f32),
                stage_size: Size::new(1000.0, 800.0),
            });
        };

        // Click outside the shape -> deselects shape and hides transform box, wireframe, and live corners.
        click(&mut app, [180.0, 180.0]);

        assert!(
            app.snapshot.move_show_transform_box_uv.is_none(),
            "clicking outside in PathSelect must hide transform box"
        );
        assert!(app.snapshot.move_transform_controls().is_none());
        assert!(app.snapshot.vector_knots.is_empty(), "clicking outside in PathSelect must hide wireframe");
        assert!(app.snapshot.live_corner_handles.is_empty(), "clicking outside in PathSelect must hide live corners");

        // Click inside the shape -> re-selects shape and restores overlays.
        click(&mut app, [80.0, 60.0]);

        assert!(app.snapshot.move_show_transform_box_uv.is_some(), "clicking shape must restore transform box");
        assert!(!app.snapshot.vector_knots.is_empty(), "clicking shape must restore wireframe");
        assert!(!app.snapshot.live_corner_handles.is_empty(), "clicking shape must restore live corners");

        // Escape in PathSelect also deselects cleanly.
        let _ =
            app.handle_key_shortcut(keyboard::Key::Named(keyboard::key::Named::Escape), keyboard::Modifiers::empty());
        assert!(app.snapshot.move_show_transform_box_uv.is_none(), "Escape in PathSelect must deselect");
        assert!(app.snapshot.vector_knots.is_empty());
        assert!(app.snapshot.live_corner_handles.is_empty());
    }
}
