//! Per-range rich text style spans (`Plain Text + Style Spans`, `L2`, zero GUI).
//!
//! Keeps [`crate::text::TextLayerData::body`] as plain UTF-8 text (100% compatible with
//! on-canvas typing, Vietnamese IME Telex/VNI, caret, and selection) while attaching
//! local character-range style overrides `[start, end)` in Unicode scalar (`char`) indices.

use photon_painter_engine_ui::Rgba8;
use serde::{Deserialize, Serialize};

use crate::text::TextLayerData;

/// Partial style overrides applied to a character range on a text layer.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct TextSpanStyle {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub family: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size_pt: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<Rgba8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tracking: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bold: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub italic: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub underline: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub strikethrough: Option<bool>,
}

impl TextSpanStyle {
    /// Returns `true` if no style property is overridden.
    pub fn is_empty(&self) -> bool {
        self.family.is_none()
            && self.size_pt.is_none()
            && self.color.is_none()
            && self.tracking.is_none()
            && self.bold.is_none()
            && self.italic.is_none()
            && self.underline.is_none()
            && self.strikethrough.is_none()
    }

    /// Overwrites any field that is `Some` in `patch`.
    pub fn merge_patch(&mut self, patch: &Self) {
        if let Some(ref v) = patch.family {
            self.family = Some(v.clone());
        }
        if let Some(v) = patch.size_pt {
            self.size_pt = Some(v);
        }
        if let Some(v) = patch.color {
            self.color = Some(v);
        }
        if let Some(v) = patch.tracking {
            self.tracking = Some(v);
        }
        if let Some(v) = patch.bold {
            self.bold = Some(v);
        }
        if let Some(v) = patch.italic {
            self.italic = Some(v);
        }
        if let Some(v) = patch.underline {
            self.underline = Some(v);
        }
        if let Some(v) = patch.strikethrough {
            self.strikethrough = Some(v);
        }
    }

    /// Clears every field that is `Some` in `patch` (used when applying a whole-layer update).
    pub fn clear_fields_in(&mut self, patch: &Self) {
        if patch.family.is_some() {
            self.family = None;
        }
        if patch.size_pt.is_some() {
            self.size_pt = None;
        }
        if patch.color.is_some() {
            self.color = None;
        }
        if patch.tracking.is_some() {
            self.tracking = None;
        }
        if patch.bold.is_some() {
            self.bold = None;
        }
        if patch.italic.is_some() {
            self.italic = None;
        }
        if patch.underline.is_some() {
            self.underline = None;
        }
        if patch.strikethrough.is_some() {
            self.strikethrough = None;
        }
    }

    /// Clears overrides that are identical to the layer's base style.
    pub fn prune_matching_base(&mut self, base: &ResolvedCharStyle) {
        if self.family.as_deref() == Some(base.family.as_str()) {
            self.family = None;
        }
        if self.size_pt.is_some_and(|v| (v - base.size_pt).abs() < 1e-4) {
            self.size_pt = None;
        }
        if self.color == Some(base.color) {
            self.color = None;
        }
        if self.tracking.is_some_and(|v| (v - base.tracking).abs() < 1e-4) {
            self.tracking = None;
        }
        if self.bold == Some(base.bold) {
            self.bold = None;
        }
        if self.italic == Some(base.italic) {
            self.italic = None;
        }
        if self.underline == Some(base.underline) {
            self.underline = None;
        }
        if self.strikethrough == Some(base.strikethrough) {
            self.strikethrough = None;
        }
    }
}

/// A half-open character-index style span `[start, end)` on `TextLayerData::body`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TextStyleSpan {
    /// Inclusive start character index (`body.chars()`).
    pub start: usize,
    /// Exclusive end character index (`body.chars()`).
    pub end: usize,
    pub style: TextSpanStyle,
}

/// Fully resolved concrete character style after combining layer defaults with a span.
#[derive(Clone, Debug, PartialEq)]
pub struct ResolvedCharStyle {
    pub family: String,
    pub size_pt: f32,
    pub color: Rgba8,
    pub tracking: f32,
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    pub strikethrough: bool,
}

impl ResolvedCharStyle {
    pub fn from_layer(data: &TextLayerData) -> Self {
        Self {
            family: data.family.clone(),
            size_pt: data.size_pt,
            color: data.color,
            tracking: data.tracking,
            bold: data.bold,
            italic: data.italic,
            underline: data.underline,
            strikethrough: data.strikethrough,
        }
    }

    pub fn with_override(&self, span: &TextSpanStyle) -> Self {
        Self {
            family: span.family.clone().unwrap_or_else(|| self.family.clone()),
            size_pt: span.size_pt.unwrap_or(self.size_pt),
            color: span.color.unwrap_or(self.color),
            tracking: span.tracking.unwrap_or(self.tracking),
            bold: span.bold.unwrap_or(self.bold),
            italic: span.italic.unwrap_or(self.italic),
            underline: span.underline.unwrap_or(self.underline),
            strikethrough: span.strikethrough.unwrap_or(self.strikethrough),
        }
    }
}

/// Contiguous run of visible characters within a single line sharing one [`ResolvedCharStyle`].
#[derive(Clone, Debug, PartialEq)]
pub struct StyledRun {
    pub start_char: usize,
    pub end_char: usize,
    pub text: String,
    pub style: ResolvedCharStyle,
}

/// Enforces span invariants: non-overlapping, sorted, clamped to `text_char_len`,
/// non-empty, and coalesced across adjacent identical styles.
pub fn normalize_spans(spans: &mut Vec<TextStyleSpan>, text_char_len: usize, base: Option<&ResolvedCharStyle>) {
    if spans.is_empty() || text_char_len == 0 {
        spans.clear();
        return;
    }

    // Clamp and drop invalid/empty spans first.
    let mut valid: Vec<TextStyleSpan> = spans
        .drain(..)
        .filter_map(|mut sp| {
            let s = sp.start.min(text_char_len);
            let e = sp.end.min(text_char_len);
            if s >= e {
                return None;
            }
            if let Some(b) = base {
                sp.style.prune_matching_base(b);
            }
            if sp.style.is_empty() {
                return None;
            }
            Some(TextStyleSpan { start: s, end: e, style: sp.style })
        })
        .collect();

    if valid.is_empty() {
        return;
    }

    // Collect all unique boundary points to resolve any overlapping spans deterministically
    // (later spans in input order win on conflicting properties).
    let mut points: Vec<usize> = Vec::with_capacity(valid.len() * 2);
    for sp in &valid {
        points.push(sp.start);
        points.push(sp.end);
    }
    points.sort_unstable();
    points.dedup();

    let mut out: Vec<TextStyleSpan> = Vec::with_capacity(points.len());
    for pair in points.windows(2) {
        let seg_start = pair[0];
        let seg_end = pair[1];
        if seg_start >= seg_end {
            continue;
        }
        let mut combined = TextSpanStyle::default();
        for sp in &valid {
            if sp.start <= seg_start && sp.end >= seg_end {
                combined.merge_patch(&sp.style);
            }
        }
        if let Some(b) = base {
            combined.prune_matching_base(b);
        }
        if combined.is_empty() {
            continue;
        }
        if let Some(last) = out.last_mut()
            && last.end == seg_start
            && last.style == combined
        {
            last.end = seg_end;
        } else {
            out.push(TextStyleSpan { start: seg_start, end: seg_end, style: combined });
        }
    }
    valid.clear();
    *spans = out;
}

/// Applies `patch` to the half-open character range `[range.0, range.1)`.
pub fn apply_style_to_range(
    spans: &mut Vec<TextStyleSpan>,
    text_char_len: usize,
    range: (usize, usize),
    patch: &TextSpanStyle,
    base: Option<&ResolvedCharStyle>,
) {
    let r0 = range.0.min(range.1).min(text_char_len);
    let r1 = range.0.max(range.1).min(text_char_len);
    if r0 >= r1 || patch.is_empty() {
        return;
    }
    spans.push(TextStyleSpan { start: r0, end: r1, style: patch.clone() });
    normalize_spans(spans, text_char_len, base);
}

/// Removes overrides matching any `Some` field in `patch` across all spans.
pub fn clear_style_overrides(spans: &mut Vec<TextStyleSpan>, patch: &TextSpanStyle) {
    if spans.is_empty() || patch.is_empty() {
        return;
    }
    for sp in spans.iter_mut() {
        sp.style.clear_fields_in(patch);
    }
    spans.retain(|sp| !sp.style.is_empty() && sp.start < sp.end);
    // Coalesce adjacent spans that may have become identical after clearing overrides.
    let mut i = 0;
    while i + 1 < spans.len() {
        if spans[i].end == spans[i + 1].start && spans[i].style == spans[i + 1].style {
            spans[i].end = spans[i + 1].end;
            spans.remove(i + 1);
        } else {
            i += 1;
        }
    }
}

/// Adjusts `spans` when `old_body` is edited into `new_body` (typing, deletion, paste, IME).
///
/// Uses a fast common-prefix / common-suffix diff in `char` space; newly inserted characters
/// inherit the style of the character immediately preceding the edit (or the replaced range
/// when editing at index 0).
pub fn adjust_spans_for_text_edit(spans: &mut Vec<TextStyleSpan>, old_body: &str, new_body: &str) {
    if spans.is_empty() || old_body == new_body {
        return;
    }
    let old_chars: Vec<char> = old_body.chars().collect();
    let new_chars: Vec<char> = new_body.chars().collect();
    let old_len = old_chars.len();
    let new_len = new_chars.len();

    let min_len = old_len.min(new_len);
    let mut prefix = 0usize;
    while prefix < min_len && old_chars[prefix] == new_chars[prefix] {
        prefix += 1;
    }
    let max_suffix = min_len - prefix;
    let mut suffix = 0usize;
    while suffix < max_suffix && old_chars[old_len - 1 - suffix] == new_chars[new_len - 1 - suffix] {
        suffix += 1;
    }

    let edit_start = prefix;
    let old_end = old_len - suffix;
    let new_end = new_len - suffix;
    let deleted_len = old_end - edit_start;
    let inserted_len = new_end - edit_start;
    if deleted_len == 0 && inserted_len == 0 {
        return;
    }

    // Determine inherited style for inserted text.
    let inherit_style = if inserted_len > 0 {
        if edit_start > 0 {
            spans.iter().find(|sp| sp.start < edit_start && edit_start <= sp.end).map(|sp| sp.style.clone())
        } else if deleted_len > 0 {
            spans.iter().find(|sp| sp.start <= edit_start && edit_start < sp.end).map(|sp| sp.style.clone())
        } else {
            None
        }
    } else {
        None
    };

    let mut adjusted = Vec::with_capacity(spans.len() + 1);
    let mut inserted_covered = false;
    for sp in spans.drain(..) {
        if sp.end <= edit_start {
            adjusted.push(sp);
        } else if sp.start >= old_end {
            let s = sp.start - deleted_len + inserted_len;
            let e = sp.end - deleted_len + inserted_len;
            adjusted.push(TextStyleSpan { start: s, end: e, style: sp.style });
        } else if sp.start < edit_start && sp.end > old_end {
            let e = sp.end - deleted_len + inserted_len;
            adjusted.push(TextStyleSpan { start: sp.start, end: e, style: sp.style });
            inserted_covered = true;
        } else if sp.start < edit_start {
            if sp.start < edit_start {
                adjusted.push(TextStyleSpan { start: sp.start, end: edit_start, style: sp.style });
            }
        } else if sp.end > old_end {
            let e = sp.end - deleted_len + inserted_len;
            if new_end < e {
                adjusted.push(TextStyleSpan { start: new_end, end: e, style: sp.style });
            }
        }
    }

    if inserted_len > 0
        && !inserted_covered
        && let Some(style) = inherit_style
    {
        adjusted.push(TextStyleSpan { start: edit_start, end: new_end, style });
    }

    *spans = adjusted;
    normalize_spans(spans, new_len, None);
}

/// Resolves the concrete style at character index `char_idx`.
pub fn resolve_style_at_char(data: &TextLayerData, char_idx: usize) -> ResolvedCharStyle {
    let base = ResolvedCharStyle::from_layer(data);
    for sp in &data.spans {
        if sp.start <= char_idx && char_idx < sp.end {
            return base.with_override(&sp.style);
        }
    }
    base
}

/// Resolves the representative style for a caret (`start == end`) or selection (`start < end`).
pub fn resolve_style_for_selection(data: &TextLayerData, start: usize, end: usize) -> ResolvedCharStyle {
    let r0 = start.min(end);
    let r1 = start.max(end);
    let total = data.body.chars().count();
    if total == 0 {
        return ResolvedCharStyle::from_layer(data);
    }
    let probe = if r0 < r1 { r0.min(total - 1) } else { r0.saturating_sub(1).min(total - 1) };
    resolve_style_at_char(data, probe)
}

/// Splits a single line (`line_str`, starting at `line_char_offset` in `data.body`)
/// into contiguous [`StyledRun`]s, omitting `\r` while keeping char indices exact.
pub fn resolve_runs_for_line(data: &TextLayerData, line_str: &str, line_char_offset: usize) -> Vec<StyledRun> {
    let base = ResolvedCharStyle::from_layer(data);
    if data.spans.is_empty() {
        let text: String = line_str.chars().filter(|&ch| ch != '\r').collect();
        if text.is_empty() {
            return Vec::new();
        }
        let line_len = line_str.chars().count();
        return vec![StyledRun {
            start_char: line_char_offset,
            end_char: line_char_offset + line_len,
            text,
            style: base,
        }];
    }

    let mut runs: Vec<StyledRun> = Vec::new();
    for (rel_idx, ch) in line_str.chars().enumerate() {
        if ch == '\r' {
            continue;
        }
        let char_idx = line_char_offset + rel_idx;
        let style = resolve_style_at_char(data, char_idx);
        if let Some(last) = runs.last_mut()
            && last.style == style
        {
            last.text.push(ch);
            last.end_char = char_idx + 1;
        } else {
            let mut text = String::new();
            text.push(ch);
            runs.push(StyledRun { start_char: char_idx, end_char: char_idx + 1, text, style });
        }
    }
    runs
}
