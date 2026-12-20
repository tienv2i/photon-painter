//! Shared async system-font registry & glyph layout metrics (`L2`, zero GUI).
//!
//! - Uses a single process-wide [`fontdb::Database`] scanned lazily on a background thread
//!   (`photon-font-scan`) when the Type tool or font APIs are first used (`0 ms` startup).
//! - Computes exact doc-space line/glyph metrics for on-canvas caret placement, selection
//!   highlighting, and pointer hit-testing.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Condvar, Mutex, OnceLock};

use ttf_parser::Face;

use crate::text::{BUNDLED_NOTO_SANS, TextAlign, TextLayerData};

/// Lifecycle state of the lazy OS system font scan.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SystemFontLoadState {
    /// Not started yet (`0 ms` startup; only bundled `Noto Sans` is active).
    Idle,
    /// Background thread is scanning OS font directories.
    Loading,
    /// OS font database and family list are ready in memory.
    Ready,
}

type CachedFaceEntry = Option<(Arc<Vec<u8>>, u32, bool, bool)>;
type FontCacheKey = (String, bool, bool);

/// Resolved font face bytes plus synthetic style fallback flags when a face lacks native bold/italic.
pub(crate) struct ResolvedFont {
    pub bytes: Option<Arc<Vec<u8>>>,
    pub face_idx: u32,
    pub synthetic_bold: bool,
    pub synthetic_italic: bool,
}

struct SystemFontRegistryInner {
    state: SystemFontLoadState,
    db: Option<fontdb::Database>,
    families: Vec<String>,
    bytes_by_key: BTreeMap<FontCacheKey, CachedFaceEntry>,
}

static SYSTEM_FONT_REGISTRY: OnceLock<(Mutex<SystemFontRegistryInner>, Condvar)> = OnceLock::new();

fn registry() -> &'static (Mutex<SystemFontRegistryInner>, Condvar) {
    SYSTEM_FONT_REGISTRY.get_or_init(|| {
        (
            Mutex::new(SystemFontRegistryInner {
                state: SystemFontLoadState::Idle,
                db: None,
                families: vec!["Noto Sans".to_string()],
                bytes_by_key: BTreeMap::new(),
            }),
            Condvar::new(),
        )
    })
}

/// Returns the current state of the shared OS system font scanner without blocking.
pub fn system_fonts_load_state() -> SystemFontLoadState {
    registry().0.lock().map_or(SystemFontLoadState::Idle, |g| g.state)
}

/// Starts scanning OS system fonts on a background thread if not yet started.
///
/// Always returns immediately (`0 ms` on caller thread) and never scans twice.
pub fn start_system_fonts_scan_async() -> SystemFontLoadState {
    let (lock, _cvar) = registry();
    let should_spawn = {
        let Ok(mut guard) = lock.lock() else {
            return SystemFontLoadState::Idle;
        };
        match guard.state {
            SystemFontLoadState::Idle => {
                guard.state = SystemFontLoadState::Loading;
                true
            }
            state => return state,
        }
    };

    if should_spawn {
        let spawned = std::thread::Builder::new().name("photon-font-scan".to_string()).spawn(|| {
            let (db, families) = scan_os_font_database();
            let (lock, cvar) = registry();
            if let Ok(mut guard) = lock.lock() {
                guard.db = Some(db);
                guard.families = families;
                guard.state = SystemFontLoadState::Ready;
                cvar.notify_all();
            }
        });
        if spawned.is_err() {
            // Fallback synchronous scan only if OS refuses thread creation.
            let (db, families) = scan_os_font_database();
            let (lock, cvar) = registry();
            if let Ok(mut guard) = lock.lock() {
                guard.db = Some(db);
                guard.families = families;
                guard.state = SystemFontLoadState::Ready;
                cvar.notify_all();
            }
            return SystemFontLoadState::Ready;
        }
    }
    SystemFontLoadState::Loading
}

/// Returns the scanned OS font family list if ready, without blocking.
pub fn try_system_font_families() -> Option<Vec<String>> {
    let guard = registry().0.lock().ok()?;
    if guard.state == SystemFontLoadState::Ready { Some(guard.families.clone()) } else { None }
}

/// Ensures OS system fonts are scanned (reusing any in-flight background scan) and returns the family list.
pub fn wait_system_font_families() -> Vec<String> {
    let _ = start_system_fonts_scan_async();
    let (lock, cvar) = registry();
    let Ok(mut guard) = lock.lock() else {
        return vec!["Noto Sans".to_string()];
    };
    while guard.state != SystemFontLoadState::Ready {
        let Ok(next) = cvar.wait(guard) else {
            return vec!["Noto Sans".to_string()];
        };
        guard = next;
    }
    guard.families.clone()
}

fn scan_os_font_database() -> (fontdb::Database, Vec<String>) {
    let mut db = fontdb::Database::new();
    db.load_system_fonts();
    let mut unique: BTreeSet<String> = BTreeSet::new();
    for face in db.faces() {
        for (family, _) in &face.families {
            let trimmed = family.trim();
            if !trimmed.is_empty() && !trimmed.eq_ignore_ascii_case("Noto Sans") {
                unique.insert(trimmed.to_string());
            }
        }
    }
    let mut families = Vec::with_capacity(unique.len() + 1);
    families.push("Noto Sans".to_string());
    families.extend(unique);
    (db, families)
}

/// Resolves face bytes for `(family, bold, italic)` from the shared registry when `allow_system_scan` is true.
///
/// Falls back to bundled `Noto Sans` with synthetic bold/italic flags when OS fonts are not loaded
/// or the chosen font family does not ship a dedicated Bold/Italic face.
pub(crate) fn resolve_font_data_styled(
    family: &str,
    bold: bool,
    italic: bool,
    allow_system_scan: bool,
) -> ResolvedFont {
    let trimmed = family.trim();
    let bundled_fallback = ResolvedFont { bytes: None, face_idx: 0, synthetic_bold: bold, synthetic_italic: italic };
    if !allow_system_scan || (trimmed.is_empty() && !bold && !italic) {
        return bundled_fallback;
    }
    let query_name = if trimmed.is_empty() { "Noto Sans" } else { trimmed };
    if query_name.eq_ignore_ascii_case("Noto Sans") && !bold && !italic {
        return bundled_fallback;
    }
    let (lock, cvar) = registry();
    if system_fonts_load_state() != SystemFontLoadState::Ready {
        let _ = start_system_fonts_scan_async();
    }
    let Ok(mut guard) = lock.lock() else {
        return bundled_fallback;
    };
    while guard.state != SystemFontLoadState::Ready {
        let Ok(next) = cvar.wait(guard) else {
            return bundled_fallback;
        };
        guard = next;
    }
    let cache_key = (query_name.to_string(), bold, italic);
    if let Some(cached) = guard.bytes_by_key.get(&cache_key) {
        return match cached {
            Some((bytes, face_idx, matched_bold, matched_italic)) => ResolvedFont {
                bytes: Some(Arc::clone(bytes)),
                face_idx: *face_idx,
                synthetic_bold: bold && !*matched_bold,
                synthetic_italic: italic && !*matched_italic,
            },
            None => bundled_fallback,
        };
    }
    let query = fontdb::Query {
        families: &[fontdb::Family::Name(query_name)],
        weight: if bold { fontdb::Weight::BOLD } else { fontdb::Weight::NORMAL },
        stretch: fontdb::Stretch::Normal,
        style: if italic { fontdb::Style::Italic } else { fontdb::Style::Normal },
    };
    let loaded = guard.db.as_ref().and_then(|db| {
        let id = db.query(&query)?;
        let info = db.face(id)?;
        let matched_bold = info.weight.0 >= 600;
        let matched_italic = info.style != fontdb::Style::Normal;
        let (bytes, face_idx) = load_face_bytes(db, id)?;
        Some((bytes, face_idx, matched_bold, matched_italic))
    });
    guard.bytes_by_key.insert(cache_key, loaded.clone());
    match loaded {
        Some((bytes, face_idx, matched_bold, matched_italic)) => ResolvedFont {
            bytes: Some(bytes),
            face_idx,
            synthetic_bold: bold && !matched_bold,
            synthetic_italic: italic && !matched_italic,
        },
        None => bundled_fallback,
    }
}

fn load_face_bytes(db: &fontdb::Database, id: fontdb::ID) -> Option<(Arc<Vec<u8>>, u32)> {
    let (src, idx) = db.face_source(id)?;
    match src {
        fontdb::Source::Binary(data) => Some((Arc::new(data.as_ref().as_ref().to_vec()), idx)),
        fontdb::Source::File(path) | fontdb::Source::SharedFile(path, _) => {
            std::fs::read(path).ok().map(|v| (Arc::new(v), idx))
        }
    }
}

/// Measured doc-space geometry for a single line of a [`TextLayerData`].
#[derive(Clone, Debug, PartialEq)]
pub struct TextLineMetrics {
    pub line_index: usize,
    pub start_x: f64,
    pub width: f64,
    pub top_y: f64,
    pub baseline_y: f64,
    pub bottom_y: f64,
    /// Doc-space X positions for each character boundary (`len == char_count + 1`).
    pub char_offsets: Vec<f64>,
}

/// Measured doc-space layout metrics for a [`TextLayerData`], used for caret, selection, and hit-testing.
#[derive(Clone, Debug, PartialEq)]
pub struct TextLayoutMetrics {
    pub lines: Vec<TextLineMetrics>,
    pub ascent: f64,
    pub descent: f64,
    pub line_height: f64,
    /// Enclosing doc-space bounding box `[min_x, min_y, max_x, max_y]`.
    pub bounds: [f64; 4],
}

/// Computes exact doc-space line & character boundary metrics for `data`.
pub fn compute_text_layout_metrics(data: &TextLayerData, dpi: u16, system_fonts_loaded: bool) -> TextLayoutMetrics {
    let resolved = resolve_font_data_styled(&data.family, data.bold, data.italic, system_fonts_loaded);
    let font_slice: &[u8] = resolved.bytes.as_deref().map_or(BUNDLED_NOTO_SANS, Vec::as_slice);
    let face_opt = Face::parse(font_slice, resolved.face_idx).or_else(|_| Face::parse(BUNDLED_NOTO_SANS, 0)).ok();

    let px_per_em = f64::from(data.size_pt.clamp(4.0, 600.0)) * (f64::from(dpi.max(1)) / 72.0);
    let (scale, ascent, descent, line_height, fallback_adv) = if let Some(ref face) = face_opt {
        let upem = f64::from(face.units_per_em().max(1));
        let sc = px_per_em / upem;
        let asc = f64::from(face.ascender()) * sc;
        let desc = f64::from(-face.descender()) * sc;
        let gap = f64::from(face.line_gap().max(0)) * sc;
        let lh = (asc + desc + gap).max(px_per_em * 1.15) * f64::from(data.line_height_mul.clamp(0.5, 4.0));
        (sc, asc, desc, lh, f64::from(face.units_per_em() / 2))
    } else {
        let asc = px_per_em * 0.8;
        let desc = px_per_em * 0.2;
        let lh = px_per_em * 1.15 * f64::from(data.line_height_mul.clamp(0.5, 4.0));
        (1.0, asc, desc, lh, px_per_em * 0.5)
    };

    let tracking = f64::from(data.tracking.clamp(-50.0, 200.0));
    let raw_lines: Vec<&str> = data.body.split('\n').collect();
    let mut lines = Vec::with_capacity(raw_lines.len().max(1));

    let mut min_x = f64::INFINITY;
    let mut max_x = f64::NEG_INFINITY;
    let mut min_y = f64::INFINITY;
    let mut max_y = f64::NEG_INFINITY;

    for (line_idx, raw_line) in raw_lines.iter().enumerate() {
        let visible_chars: Vec<char> = raw_line.chars().filter(|&ch| ch != '\r').collect();
        let mut rel_offsets = Vec::with_capacity(visible_chars.len() + 1);
        rel_offsets.push(0.0);
        let mut width = 0.0f64;
        let last_idx = visible_chars.len().saturating_sub(1);
        for (char_idx, ch) in visible_chars.iter().copied().enumerate() {
            let adv = if let Some(ref face) = face_opt {
                face.glyph_index(ch).and_then(|id| face.glyph_hor_advance(id)).map_or(fallback_adv, f64::from) * scale
            } else {
                px_per_em * 0.5
            };
            width += adv;
            if char_idx < last_idx {
                width += tracking;
            }
            rel_offsets.push(width.max(0.0));
        }
        let line_w = width.max(0.0);
        let start_x = match data.align {
            TextAlign::Left => data.origin[0],
            TextAlign::Center => data.origin[0] - line_w * 0.5,
            TextAlign::Right => data.origin[0] - line_w,
        };
        let char_offsets: Vec<f64> = rel_offsets.into_iter().map(|dx| start_x + dx).collect();
        let top_y = data.origin[1] + (line_idx as f64) * line_height;
        let baseline_y = top_y + ascent;
        let bottom_y = (baseline_y + descent).max(top_y + px_per_em);

        min_x = min_x.min(start_x);
        max_x = max_x.max(start_x + line_w);
        min_y = min_y.min(top_y);
        max_y = max_y.max(bottom_y);

        lines.push(TextLineMetrics {
            line_index: line_idx,
            start_x,
            width: line_w,
            top_y,
            baseline_y,
            bottom_y,
            char_offsets,
        });
    }

    let min_box_w = (px_per_em * 0.6).max(16.0);
    if !min_x.is_finite() || !max_x.is_finite() {
        min_x = data.origin[0];
        max_x = data.origin[0] + min_box_w;
    } else if max_x - min_x < min_box_w {
        match data.align {
            TextAlign::Left => max_x = min_x + min_box_w,
            TextAlign::Center => {
                let cx = data.origin[0];
                min_x = cx - min_box_w * 0.5;
                max_x = cx + min_box_w * 0.5;
            }
            TextAlign::Right => min_x = max_x - min_box_w,
        }
    }
    if !min_y.is_finite() || !max_y.is_finite() {
        min_y = data.origin[1];
        max_y = data.origin[1] + line_height.max(16.0);
    }

    TextLayoutMetrics { lines, ascent, descent, line_height, bounds: [min_x, min_y, max_x, max_y] }
}

impl TextLayoutMetrics {
    /// Returns the doc-space vertical caret segment `[x, top_y, x, bottom_y]` for `(line, col)`.
    pub fn caret_segment(&self, line: usize, col: usize) -> [f64; 4] {
        let Some(lm) = self.lines.get(line).or_else(|| self.lines.last()) else {
            return [self.bounds[0], self.bounds[1], self.bounds[0], self.bounds[3]];
        };
        let x = lm.char_offsets.get(col).or_else(|| lm.char_offsets.last()).copied().unwrap_or(lm.start_x);
        [x, lm.top_y, x, lm.bottom_y]
    }

    /// Returns per-line doc-space selection rectangles `[x0, y0, x1, y1]` for `[start, end)`.
    pub fn selection_rects(&self, start: (usize, usize), end: (usize, usize)) -> Vec<[f64; 4]> {
        if start == end || self.lines.is_empty() {
            return Vec::new();
        }
        let (a, b) = if start <= end { (start, end) } else { (end, start) };
        let last_line = self.lines.len().saturating_sub(1);
        let l0 = a.0.min(last_line);
        let l1 = b.0.min(last_line);
        let mut rects = Vec::with_capacity(l1.saturating_sub(l0) + 1);
        for line_idx in l0..=l1 {
            let lm = &self.lines[line_idx];
            let max_col = lm.char_offsets.len().saturating_sub(1);
            let c0 = if line_idx == l0 { a.1.min(max_col) } else { 0 };
            let c1 = if line_idx == l1 { b.1.min(max_col) } else { max_col };
            let x0 = lm.char_offsets.get(c0).copied().unwrap_or(lm.start_x);
            let mut x1 = lm.char_offsets.get(c1).copied().unwrap_or(lm.start_x + lm.width);
            if line_idx < l1 && (x1 - x0).abs() < 4.0 {
                x1 = x0 + (self.ascent * 0.35).max(6.0);
            }
            if x1 > x0 + 0.5 {
                rects.push([x0, lm.top_y, x1, lm.bottom_y]);
            }
        }
        rects
    }

    /// Maps a doc-space point `(doc_x, doc_y)` to the nearest `(line, col)` cursor position.
    pub fn hit_test(&self, doc_x: f64, doc_y: f64) -> (usize, usize) {
        if self.lines.is_empty() {
            return (0, 0);
        }
        let mut best_line = 0usize;
        let mut best_dy = f64::INFINITY;
        for (idx, lm) in self.lines.iter().enumerate() {
            let mid_y = (lm.top_y + lm.bottom_y) * 0.5;
            let dy = (doc_y - mid_y).abs();
            if dy < best_dy {
                best_dy = dy;
                best_line = idx;
            }
        }
        let lm = &self.lines[best_line];
        let mut best_col = 0usize;
        let mut best_dx = f64::INFINITY;
        for (col, &cx) in lm.char_offsets.iter().enumerate() {
            let dx = (doc_x - cx).abs();
            if dx < best_dx {
                best_dx = dx;
                best_col = col;
            }
        }
        (best_line, best_col)
    }
}
