//! Headless unit tests for Step 4.4 Inline Text Editing (`L2`, zero GUI).

use photon_painter_engine_core::registry::Install;
use photon_painter_engine_core::{CommandInvocation, Session};
use photon_painter_engine_ui::Rgba8;
use serde_json::json;

use crate::doc::{LayerKind, PainterDocumentSlot};
use crate::text::TextAlign;
use crate::tools::PainterState;
use crate::transform::compute_surface_bounds;

fn painter_session() -> Session {
    let mut install = Install::new();
    photon_painter_engine_ui::register(&mut install);
    crate::register(&mut install);
    let mut s = Session::from_install(install);
    let _ = s.execute(CommandInvocation::new(
        "painter.doc.new",
        json!({ "title": "InlineTextTest", "width": 320, "height": 200, "background": [255, 255, 255, 255] }),
    ));
    s
}

fn active_text_layer(session: &Session) -> Option<crate::text::TextLayerData> {
    let docs = session.slot::<PainterDocumentSlot>().ok()?;
    let doc = docs.active_doc()?;
    let layer = doc.active_layer()?;
    match &layer.kind {
        LayerKind::Text(t) => Some(t.clone()),
        _ => None,
    }
}

fn layer_count(session: &Session) -> usize {
    session.slot::<PainterDocumentSlot>().ok().and_then(|d| d.active_doc()).map_or(0, |doc| doc.layers.len())
}

#[test]
fn inline_text_new_layer_begin_commit_and_single_undo() {
    let mut s = painter_session();
    let initial_layers = layer_count(&s);
    let undo_before = s.history_entries().len();

    assert!(s.execute(CommandInvocation::new("painter.text.inline.begin", json!({ "x": 24.0, "y": 24.0 }))).is_ok());
    assert_eq!(layer_count(&s), initial_layers + 1);
    assert_eq!(s.history_entries().len(), undo_before);
    assert!(s.slot::<PainterState>().ok().is_some_and(|ws| ws.active_inline_text.is_some()));

    assert!(s.execute(CommandInvocation::new("painter.text.inline.update", json!({ "body": "Hello\nWorld" }))).is_ok());
    assert_eq!(s.history_entries().len(), undo_before);

    // Commit -> 1 atomic Undo step.
    assert!(s.execute(CommandInvocation::new("painter.text.inline.commit", json!({}))).is_ok());
    assert!(s.slot::<PainterState>().ok().is_some_and(|ws| ws.active_inline_text.is_none()));
    assert_eq!(s.history_entries().len(), undo_before + 1);
    assert_eq!(layer_count(&s), initial_layers + 1);

    // Single Undo cleanly removes the newly created Text layer; Redo restores it.
    assert!(s.undo().is_ok());
    assert_eq!(layer_count(&s), initial_layers);
    assert!(active_text_layer(&s).is_none());

    assert!(s.redo().is_ok());
    assert_eq!(layer_count(&s), initial_layers + 1);
    assert_eq!(active_text_layer(&s).map(|t| t.body), Some("Hello\nWorld".to_string()));
}

#[test]
fn inline_text_live_update_tracking_leading_align_and_color() {
    let mut s = painter_session();
    assert!(s.execute(CommandInvocation::new("painter.text.inline.begin", json!({ "x": 160.0, "y": 24.0 }))).is_ok());
    assert!(
        s.execute(CommandInvocation::new(
            "painter.text.inline.update",
            json!({
                "body": "Hello\nWorld",
                "size_pt": 28.0,
                "line_height_mul": 1.2,
                "tracking": 0.0,
                "align": "left",
                "color": [200, 30, 40, 255],
            }),
        ))
        .is_ok()
    );
    let base_bounds = active_text_layer(&s).and_then(|t| compute_surface_bounds(&t.cache));
    assert!(base_bounds.is_some());

    // Increase tracking & leading and change alignment + color -> bounds must expand.
    assert!(
        s.execute(CommandInvocation::new(
            "painter.text.inline.update",
            json!({
                "line_height_mul": 2.0,
                "tracking": 12.0,
                "align": "center",
                "color": [20, 120, 230, 255],
            }),
        ))
        .is_ok()
    );

    let data_wide = active_text_layer(&s);
    if let (Some(t), Some(b0), Some(b1)) =
        (data_wide.as_ref(), base_bounds, data_wide.as_ref().and_then(|t| compute_surface_bounds(&t.cache)))
    {
        assert_eq!(t.align, TextAlign::Center);
        assert_eq!(t.color, Rgba8::rgb(20, 120, 230));
        assert!((t.line_height_mul - 2.0).abs() < 1e-4);
        assert!((t.tracking - 12.0).abs() < 1e-4);
        assert!(b1[2] - b1[0] > b0[2] - b0[0], "positive tracking must widen rasterized text");
        assert!(b1[3] - b1[1] > b0[3] - b0[1], "larger leading must increase multi-line height");
    } else {
        assert!(data_wide.is_some());
    }
}

#[test]
fn inline_text_existing_layer_hit_test_edit_commit_and_cancel() {
    let mut s = painter_session();
    let create = s
        .execute(CommandInvocation::new(
            "painter.text.create",
            json!({ "body": "Original", "x": 40.0, "y": 40.0, "size_pt": 32.0 }),
        ))
        .ok();
    assert!(create.is_some());
    let created_id = create.as_ref().and_then(|o| o.data.get("layer_id")).and_then(serde_json::Value::as_u64);
    assert!(created_id.is_some());
    let layers_before = layer_count(&s);
    let undo_before = s.history_entries().len();

    // Click inside the existing Text layer bounds -> edits in-place without adding a layer.
    let begin = s.execute(CommandInvocation::new("painter.text.inline.begin", json!({ "x": 55.0, "y": 55.0 }))).ok();
    assert!(begin.is_some());
    assert_eq!(layer_count(&s), layers_before);
    assert_eq!(
        begin.as_ref().and_then(|o| o.data.get("is_new_layer")).and_then(serde_json::Value::as_bool),
        Some(false)
    );
    assert_eq!(begin.as_ref().and_then(|o| o.data.get("layer_id")).and_then(serde_json::Value::as_u64), created_id);

    // Live edit then cancel -> restores pristine Original text with 0 Undo entries added.
    assert!(
        s.execute(CommandInvocation::new(
            "painter.text.inline.update",
            json!({ "body": "Discarded", "tracking": 15.0 })
        ))
        .is_ok()
    );
    assert_eq!(active_text_layer(&s).map(|t| t.body), Some("Discarded".to_string()));
    assert!(s.execute(CommandInvocation::new("painter.text.inline.cancel", json!({}))).is_ok());
    assert!(s.slot::<PainterState>().ok().is_some_and(|ws| ws.active_inline_text.is_none()));
    assert_eq!(active_text_layer(&s).map(|t| t.body), Some("Original".to_string()));
    assert_eq!(active_text_layer(&s).map(|t| t.tracking), Some(0.0));
    assert_eq!(s.history_entries().len(), undo_before);

    // Edit again and commit -> 1 atomic Undo step restores Original.
    assert!(s.execute(CommandInvocation::new("painter.text.inline.begin", json!({ "layer_id": created_id }))).is_ok());
    assert!(
        s.execute(CommandInvocation::new(
            "painter.text.inline.update",
            json!({ "body": "Edited\nLine 2", "size_pt": 24.0 })
        ))
        .is_ok()
    );
    assert!(s.execute(CommandInvocation::new("painter.text.inline.commit", json!({}))).is_ok());
    assert_eq!(s.history_entries().len(), undo_before + 1);
    assert_eq!(active_text_layer(&s).map(|t| t.body), Some("Edited\nLine 2".to_string()));

    assert!(s.undo().is_ok());
    assert_eq!(active_text_layer(&s).map(|t| t.body), Some("Original".to_string()));
}

#[test]
fn inline_text_cancel_new_layer_and_style_sync() {
    let mut s = painter_session();
    let initial_layers = layer_count(&s);
    let undo_before = s.history_entries().len();

    assert!(s.execute(CommandInvocation::new("painter.text.inline.begin", json!({ "x": 20.0, "y": 20.0 }))).is_ok());
    assert!(s.execute(CommandInvocation::new("painter.text.inline.update", json!({ "body": "Temp" }))).is_ok());

    // Calling setStyle & colors.set while inline text is active updates draft live.
    assert!(
        s.execute(CommandInvocation::new(
            "painter.text.setStyle",
            json!({ "size_pt": 42.0, "line_height": 1.6, "tracking": 8.0, "align": "right" })
        ))
        .is_ok()
    );
    assert!(s.execute(CommandInvocation::new("painter.colors.set", json!({ "color": [12, 180, 90, 255] }))).is_ok());
    let synced = active_text_layer(&s);
    assert!(synced.is_some());
    if let Some(t) = synced {
        assert!((t.size_pt - 42.0).abs() < 1e-4);
        assert!((t.line_height_mul - 1.6).abs() < 1e-4);
        assert!((t.tracking - 8.0).abs() < 1e-4);
        assert_eq!(t.align, TextAlign::Right);
        assert_eq!(t.color, Rgba8::rgb(12, 180, 90));
    }

    // Cancel removes the newly created draft layer and leaves Undo stack untouched.
    assert!(s.execute(CommandInvocation::new("painter.text.inline.cancel", json!({}))).is_ok());
    assert_eq!(layer_count(&s), initial_layers);
    assert_eq!(s.history_entries().len(), undo_before);
}

#[test]
fn inline_text_modes_preview_clean_relative_move_and_validation() {
    let mut s = painter_session();
    assert!(
        s.execute(CommandInvocation::new(
            "painter.text.inline.begin",
            json!({ "x": 50.0, "y": 40.0, "body": "MoveMe" })
        ))
        .is_ok()
    );

    // Switch to Move mode + Preview Clean without altering body or pushing Undo.
    let undo_before = s.history_entries().len();
    let upd = s
        .execute(CommandInvocation::new(
            "painter.text.inline.update",
            json!({ "mode": "move", "preview_clean": true, "dx": 15.0, "dy": -10.0 }),
        ))
        .ok();
    assert!(upd.is_some());
    assert_eq!(s.history_entries().len(), undo_before);
    if let Some(out) = upd {
        assert_eq!(out.data["mode"], json!("move"));
        assert_eq!(out.data["preview_clean"], json!(true));
        assert_eq!(out.data["origin"], json!([65.0, 30.0]));
    }
    let moved = active_text_layer(&s);
    assert_eq!(moved.map(|t| t.origin), Some([65.0, 30.0]));

    // Invalid mode or non-boolean preview_clean must return InvalidParams.
    assert!(s.execute(CommandInvocation::new("painter.text.inline.update", json!({ "mode": "bogus" }))).is_err());
    assert!(
        s.execute(CommandInvocation::new("painter.text.inline.update", json!({ "preview_clean": "yes" }))).is_err()
    );

    // Switch back to Edit mode & turn off preview_clean.
    let back = s
        .execute(CommandInvocation::new(
            "painter.text.inline.update",
            json!({ "mode": "edit", "preview_clean": false }),
        ))
        .ok();
    assert!(back.is_some());
    if let Some(out) = back {
        assert_eq!(out.data["mode"], json!("edit"));
        assert_eq!(out.data["preview_clean"], json!(false));
    }
}

#[test]
fn text_layout_metrics_caret_selection_and_hit_test() {
    use crate::surface::TiledSurface;
    use crate::text::TextLayerData;
    use crate::text_layout::compute_text_layout_metrics;

    // Empty body still yields non-degenerate bounds and valid caret segment.
    let empty = TextLayerData {
        body: String::new(),
        family: "Noto Sans".to_string(),
        size_pt: 24.0,
        color: Rgba8::rgb(0, 0, 0),
        origin: [40.0, 30.0],
        align: TextAlign::Left,
        line_height_mul: 1.2,
        tracking: 0.0,
        bold: false,
        italic: false,
        underline: false,
        strikethrough: false,
        spans: Vec::new(),
        cache: TiledSurface::empty(),
    };
    let m_empty = compute_text_layout_metrics(&empty, 72, false);
    assert!(m_empty.bounds[2] > m_empty.bounds[0]);
    assert!(m_empty.bounds[3] > m_empty.bounds[1]);
    let caret0 = m_empty.caret_segment(0, 0);
    assert!((caret0[0] - 40.0).abs() < 1e-4);
    assert!(caret0[3] > caret0[1]);

    // Multi-line centered text: caret advances monotonically and hit_test round-trips.
    let multi = TextLayerData { body: "Hello\nWorld!".to_string(), align: TextAlign::Center, tracking: 4.0, ..empty };
    let m = compute_text_layout_metrics(&multi, 72, false);
    assert_eq!(m.lines.len(), 2);
    assert!(m.lines[0].char_offsets.len() == 6);
    assert!(m.lines[1].char_offsets.len() == 7);
    let c0 = m.caret_segment(0, 0);
    let c3 = m.caret_segment(0, 3);
    assert!(c3[0] > c0[0], "caret must advance right across glyphs");

    let sel = m.selection_rects((0, 1), (1, 4));
    assert_eq!(sel.len(), 2, "cross-line selection must emit 2 line rects");
    assert!(sel[0][2] > sel[0][0]);
    assert!(sel[1][2] > sel[1][0]);

    let mid_y_line1 = (m.lines[1].top_y + m.lines[1].bottom_y) * 0.5;
    let target_x = m.lines[1].char_offsets[3];
    assert_eq!(m.hit_test(target_x, mid_y_line1), (1, 3));
}

#[test]
fn async_system_font_loader_populates_catalog_with_noto_first() {
    use crate::doc::LazyFontCatalog;
    use crate::text_layout::{
        SystemFontLoadState, start_system_fonts_scan_async, system_fonts_load_state, wait_system_font_families,
    };

    let state = start_system_fonts_scan_async();
    assert!(matches!(state, SystemFontLoadState::Loading | SystemFontLoadState::Ready));
    let fams = wait_system_font_families();
    assert_eq!(system_fonts_load_state(), SystemFontLoadState::Ready);
    assert_eq!(fams.first().map(String::as_str), Some("Noto Sans"));

    let mut catalog = LazyFontCatalog::default();
    assert!(!catalog.system_loaded);
    assert!(catalog.sync_if_system_fonts_ready());
    assert!(catalog.system_loaded);
    assert!(!catalog.loading);
    assert_eq!(catalog.families.first().map(String::as_str), Some("Noto Sans"));
}

#[test]
fn inline_text_updates_record_bounded_dirty_rect_for_tiled_gpu_preview() {
    let mut install = Install::new();
    photon_painter_engine_ui::register(&mut install);
    crate::register(&mut install);
    let mut s = Session::from_install(install);
    assert!(
        s.execute(CommandInvocation::new(
            "painter.doc.new",
            json!({ "title": "4KText", "width": 3840, "height": 2160, "background": [255, 255, 255, 255] }),
        ))
        .is_ok()
    );
    assert!(
        s.execute(CommandInvocation::new(
            "painter.text.inline.begin",
            json!({ "x": 200.0, "y": 200.0, "body": "Hi", "size_pt": 24.0 }),
        ))
        .is_ok()
    );
    assert!(s.execute(CommandInvocation::new("painter.text.inline.update", json!({ "body": "Hi!" }))).is_ok());

    let (doc_id, rev) = s
        .slot::<PainterDocumentSlot>()
        .ok()
        .and_then(|d| d.active_doc().map(|doc| (doc.id, doc.revision)))
        .unwrap_or((0, 0));
    let ws = s.slot::<PainterState>().ok();
    assert!(ws.is_some());
    if let Some(ws) = ws {
        assert_eq!(ws.last_dirty_doc_id, doc_id);
        assert_eq!(ws.last_dirty_revision, rev);
        let dirty = ws.last_dirty_rect;
        assert!(dirty.is_some(), "inline text update must record a bounded dirty_rect for 256x256 GPU tile patching");
        if let Some(r) = dirty {
            assert!(r.width() < 512 && r.height() < 512, "dirty_rect must stay local to text, got {r:?}");
        }
    }
}

#[test]
fn text_styles_bold_italic_underline_and_strikethrough_rasterize_and_convert_to_path() {
    let mut s = painter_session();
    assert!(
        s.execute(CommandInvocation::new(
            "painter.text.inline.begin",
            json!({ "x": 30.0, "y": 40.0, "body": "Style", "size_pt": 32.0 }),
        ))
        .is_ok()
    );
    let plain_cov = active_text_layer(&s)
        .map_or(0usize, |t| t.cache.content_bounds().map_or(0, |b| (b.width() * b.height()) as usize));

    // Toggle B/I/U/S via setStyle and verify inline draft syncs & increases rendered coverage/subpaths.
    assert!(
        s.execute(CommandInvocation::new(
            "painter.text.setStyle",
            json!({ "bold": true, "italic": true, "underline": true, "strikethrough": true }),
        ))
        .is_ok()
    );
    let styled = active_text_layer(&s);
    assert!(styled.is_some());
    if let Some(t) = styled {
        assert!(t.bold && t.italic && t.underline && t.strikethrough);
        let styled_cov = t.cache.content_bounds().map_or(0, |b| (b.width() * b.height()) as usize);
        assert!(styled_cov >= plain_cov, "styled B/I/U/S text must render at least as much area as plain text");
        let path = crate::text::text_to_vector_path(&t, 72, false);
        assert!(
            path.subpaths.len() >= 7,
            "underline + strikethrough must add closed vector bars to text_to_vector_path"
        );
    }

    // Invalid non-boolean style flag must fail with InvalidParams.
    assert!(s.execute(CommandInvocation::new("painter.text.setStyle", json!({ "bold": "yes" }))).is_err());
    assert!(s.execute(CommandInvocation::new("painter.text.inline.update", json!({ "underline": 123 }))).is_err());
}

#[test]
fn text_spans_utf8_vietnamese_edit_split_merge() {
    use photon_painter_engine_ui::Rgba8;

    use crate::text_spans::{TextSpanStyle, TextStyleSpan, adjust_spans_for_text_edit, apply_style_to_range};

    let body = "Xin chào Việt Nam";
    let char_len = body.chars().count();
    let mut spans: Vec<TextStyleSpan> = Vec::new();

    let red_bold = TextSpanStyle { color: Some(Rgba8::rgb(220, 30, 30)), bold: Some(true), ..Default::default() };
    apply_style_to_range(&mut spans, char_len, (4, 8), &red_bold, None);
    assert_eq!(spans.len(), 1);
    assert_eq!((spans[0].start, spans[0].end), (4, 8));

    // Overlapping italic on [6..13) splits [4..8) into [4..6) red+bold, [6..8) red+bold+italic, [8..13) italic.
    let italic = TextSpanStyle { italic: Some(true), ..Default::default() };
    apply_style_to_range(&mut spans, char_len, (6, 13), &italic, None);
    assert_eq!(spans.len(), 3);
    assert_eq!((spans[0].start, spans[0].end), (4, 6));
    assert_eq!((spans[1].start, spans[1].end), (6, 8));
    assert_eq!(spans[1].style.bold, Some(true));
    assert_eq!(spans[1].style.italic, Some(true));
    assert_eq!((spans[2].start, spans[2].end), (8, 13));

    // Insert Vietnamese prefix "rất " before "chào" (at char 4) -> shifts all spans right by 4.
    let edited = "Xin rất chào Việt Nam";
    adjust_spans_for_text_edit(&mut spans, body, edited);
    assert_eq!((spans[0].start, spans[0].end), (8, 10));
    assert_eq!((spans[1].start, spans[1].end), (10, 12));
    assert_eq!((spans[2].start, spans[2].end), (12, 17));

    // Insert inside "chào" -> expands span seamlessly.
    let edited2 = "Xin rất chàoo Việt Nam";
    adjust_spans_for_text_edit(&mut spans, edited, edited2);
    assert_eq!((spans[1].start, spans[1].end), (10, 13));
    assert_eq!((spans[2].start, spans[2].end), (13, 18));

    // Re-applying red_bold to [13..18) and italic to [8..10) coalesces back into 1 span [8..18).
    let len2 = edited2.chars().count();
    apply_style_to_range(&mut spans, len2, (13, 18), &red_bold, None);
    apply_style_to_range(&mut spans, len2, (8, 10), &italic, None);
    assert_eq!(spans.len(), 1);
    assert_eq!((spans[0].start, spans[0].end), (8, 18));
}

#[test]
fn text_spans_mixed_colors_sizes_and_layout() {
    use crate::text::text_to_vector_path;
    use crate::text_layout::compute_text_layout_metrics;

    let mut s = painter_session();
    assert!(
        s.execute(CommandInvocation::new(
            "painter.text.inline.begin",
            json!({
                "x": 20.0,
                "y": 20.0,
                "body": "Alpha Beta",
                "size_pt": 20.0,
                "color": [15, 20, 25, 255]
            }),
        ))
        .is_ok()
    );

    // Invalid range must fail with InvalidParams.
    assert!(s.execute(CommandInvocation::new("painter.text.inline.update", json!({ "range": [1] }))).is_err());
    assert!(s.execute(CommandInvocation::new("painter.text.inline.update", json!({ "range": "0..5" }))).is_err());

    // Format "Beta" [6..10) with red color, larger 44pt size, bold, italic, underline, strikethrough.
    let res = s.execute(CommandInvocation::new(
        "painter.text.inline.update",
        json!({
            "range": [6, 10],
            "color": [230, 30, 30, 255],
            "size_pt": 44.0,
            "bold": true,
            "italic": true,
            "underline": true,
            "strikethrough": true
        }),
    ));
    assert!(res.is_ok(), "range update failed: {res:?}");
    assert!(s.execute(CommandInvocation::new("painter.text.inline.commit", json!({}))).is_ok());

    let td = active_text_layer(&s);
    assert!(td.is_some());
    let Some(t) = td else {
        return;
    };
    assert_eq!(t.spans.len(), 1);
    assert_eq!((t.spans[0].start, t.spans[0].end), (6, 10));
    assert_eq!(t.spans[0].style.size_pt, Some(44.0));
    assert_eq!(t.spans[0].style.bold, Some(true));

    // Verify both dark ("Alpha") and red ("Beta") pixels were rasterized onto the surface.
    let mut has_dark = false;
    let mut has_red = false;
    for tile in t.cache.tiles().values() {
        for px in tile.as_chunks::<4>().0 {
            if px[3] > 180 {
                if px[0] < 40 && px[1] < 40 && px[2] < 50 {
                    has_dark = true;
                }
                if px[0] > 200 && px[1] < 60 && px[2] < 60 {
                    has_red = true;
                }
            }
        }
    }
    assert!(has_dark, "base-styled 'Alpha' must render dark pixels");
    assert!(has_red, "span-styled 'Beta' must render red pixels");

    // Layout metrics must reflect the taller 44pt run and monotonic char_offsets.
    let m = compute_text_layout_metrics(&t, 72, false);
    assert_eq!(m.lines.len(), 1);
    assert_eq!(m.lines[0].char_offsets.len(), 11);
    for w in m.lines[0].char_offsets.windows(2) {
        assert!(w[1] > w[0], "char offsets must strictly increase across mixed runs: {w:?}");
    }
    let line_h = m.lines[0].bottom_y - m.lines[0].top_y;
    assert!(line_h > 40.0, "line height must accommodate 44pt span, got {line_h}");
    let c7 = m.caret_segment(0, 7);
    assert_eq!(m.hit_test(c7[0], (c7[1] + c7[3]) * 0.5), (0, 7));

    let vpath = text_to_vector_path(&t, 72, false);
    assert!(vpath.subpaths.len() >= 10);
}

#[test]
fn text_spans_pcz_roundtrip() {
    let mut s = painter_session();
    assert!(
        s.execute(CommandInvocation::new(
            "painter.text.inline.begin",
            json!({ "x": 20.0, "y": 20.0, "body": "Xin chào", "size_pt": 24.0 }),
        ))
        .is_ok()
    );
    assert!(
        s.execute(CommandInvocation::new(
            "painter.text.inline.update",
            json!({ "range": [4, 8], "color": [220, 40, 40, 255], "bold": true }),
        ))
        .is_ok()
    );
    assert!(s.execute(CommandInvocation::new("painter.text.inline.commit", json!({}))).is_ok());

    let doc_opt = s.slot::<PainterDocumentSlot>().ok().and_then(|d| d.active_doc().cloned());
    assert!(doc_opt.is_some());
    if let Some(doc) = doc_opt {
        let tmp_path = std::env::temp_dir().join(format!("photon_rich_text_spans_{}.pcz", std::process::id()));
        let write_res = crate::pcz::write_pcz_file(&doc, &tmp_path);
        assert!(write_res.is_ok(), "write_pcz_file failed: {write_res:?}");
        let open_res = crate::pcz::open_pcz_file(&tmp_path, 99);
        let _ = std::fs::remove_file(&tmp_path);
        assert!(open_res.is_ok(), "open_pcz_file failed: {open_res:?}");
        if let Ok(report) = open_res {
            let mut found_spans = false;
            for l in &report.document.layers {
                if let LayerKind::Text(t) = &l.kind {
                    found_spans |= !t.spans.is_empty();
                } else if let LayerKind::Group { children, .. } = &l.kind {
                    found_spans |=
                        children.iter().any(|c| matches!(&c.kind, LayerKind::Text(t) if !t.spans.is_empty()));
                }
            }
            assert!(found_spans, "PCZ round-trip must preserve TextLayerData::spans");
        }
    }
}
