//! Periodic `.pcz` auto-save snapshots and crash-recovery commands (`L2`, zero GUI).

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};

use photon_painter_engine_core::{EngineError, Result, Session};
use serde_json::{Value, json};

use crate::doc::PainterDocumentSlot;
use crate::pcz::write_pcz_file;

static AUTOSAVE_INSTANCE_ID: AtomicU32 = AtomicU32::new(0);
static NEXT_AUTOSAVE_SESSION_SEQ: AtomicU64 = AtomicU64::new(1);

/// Generates a process- and session-unique autosave tag so separate sessions never
/// overwrite or delete each other's crash-recovery `.pcz` snapshots.
pub(crate) fn next_autosave_session_id() -> String {
    let seq = NEXT_AUTOSAVE_SESSION_SEQ.fetch_add(1, Ordering::Relaxed);
    format!("p{}_s{seq}", std::process::id())
}

/// Scopes [`default_autosave_dir`] to a `win_<id>` subdirectory for isolated test/window instances.
pub fn set_autosave_instance_id(id: u32) {
    AUTOSAVE_INSTANCE_ID.store(id, Ordering::Relaxed);
}

fn autosave_root_dir() -> PathBuf {
    if let Ok(custom) = std::env::var("PHOTON_PAINTER_AUTOSAVE_DIR")
        && !custom.trim().is_empty()
    {
        PathBuf::from(custom)
    } else if let Ok(xdg) = std::env::var("XDG_DATA_HOME")
        && !xdg.trim().is_empty()
    {
        PathBuf::from(xdg).join("photon-painter").join("autosave")
    } else if let Ok(home) = std::env::var("HOME")
        && !home.trim().is_empty()
    {
        PathBuf::from(home).join(".local").join("share").join("photon-painter").join("autosave")
    } else {
        std::env::temp_dir().join("photon-painter").join("autosave")
    }
}

/// Resolves the default directory for crash-recovery `.pcz` snapshots.
pub fn default_autosave_dir() -> PathBuf {
    let base = autosave_root_dir();
    let inst = AUTOSAVE_INSTANCE_ID.load(Ordering::Relaxed);
    if inst != 0 { base.join(format!("win_{inst}")) } else { base }
}

/// Canonical recovery file path for `doc_id` inside `dir`.
pub fn autosave_path_for(dir: &Path, doc_id: u64) -> PathBuf {
    dir.join(format!("doc_{doc_id}.pcz"))
}

/// Session-scoped recovery file path for `(session_id, doc_id)` inside `dir`.
pub fn autosave_path_for_session(dir: &Path, session_id: &str, doc_id: u64) -> PathBuf {
    dir.join(format!("doc_{session_id}_{doc_id}.pcz"))
}

/// Removes the crash-recovery `.pcz` snapshot owned by the current session for `doc_id`,
/// never touching snapshots created by other or previous sessions.
pub fn clear_autosave_for_session_doc(session_id: &str, doc_id: u64, tracked_path: Option<&Path>) {
    if let Some(p) = tracked_path
        && p.exists()
    {
        let _ = fs::remove_file(p);
    }
    let default_path = autosave_path_for_session(&default_autosave_dir(), session_id, doc_id);
    if default_path.exists() {
        let _ = fs::remove_file(default_path);
    }
}

/// Removes the legacy unscoped crash-recovery `.pcz` snapshot for `doc_id` if present.
pub fn clear_autosave_for_doc(doc_id: u64) {
    let path = autosave_path_for(&default_autosave_dir(), doc_id);
    if path.exists() {
        let _ = fs::remove_file(path);
    }
}

fn explicit_dir(args: &Value) -> Option<PathBuf> {
    args.get("dir").and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty()).map(PathBuf::from)
}

fn resolve_dir(args: &Value) -> PathBuf {
    explicit_dir(args).unwrap_or_else(default_autosave_dir)
}

fn is_pcz_file(path: &Path) -> bool {
    path.is_file() && path.extension().and_then(|e| e.to_str()).is_some_and(|e| e.eq_ignore_ascii_case("pcz"))
}

fn collect_pcz_files(dir: &Path, include_win_subdirs: bool) -> Vec<PathBuf> {
    let mut files = Vec::new();
    let Ok(read_dir) = fs::read_dir(dir) else {
        return files;
    };
    for entry in read_dir.flatten() {
        let path = entry.path();
        if is_pcz_file(&path) {
            files.push(path);
        } else if include_win_subdirs
            && path.is_dir()
            && path.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.starts_with("win_"))
            && let Ok(sub_dir) = fs::read_dir(&path)
        {
            for sub_entry in sub_dir.flatten() {
                let sub_path = sub_entry.path();
                if is_pcz_file(&sub_path) {
                    files.push(sub_path);
                }
            }
        }
    }
    files.sort();
    files
}

fn remove_recovery_file_and_prune_empty_win_dir(path: &Path) -> bool {
    if fs::remove_file(path).is_err() {
        return false;
    }
    if let Some(parent) = path.parent()
        && parent.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.starts_with("win_"))
        && fs::read_dir(parent).ok().is_some_and(|mut it| it.next().is_none())
    {
        let _ = fs::remove_dir(parent);
    }
    true
}

/// Command `painter.doc.autosave`: writes lossless `.pcz` recovery snapshots for dirty documents.
pub fn handle_doc_autosave(session: &mut Session, args: &Value) -> Result<Value> {
    let dir = resolve_dir(args);
    let only_id = args.get("id").and_then(Value::as_u64);
    let (session_id, docs_to_save): (String, Vec<_>) = {
        let slot = session.slot::<PainterDocumentSlot>()?;
        (
            slot.autosave_session_id.clone(),
            slot.documents.iter().filter(|d| d.dirty && only_id.is_none_or(|id| d.id == id)).cloned().collect(),
        )
    };

    if docs_to_save.is_empty() {
        return Ok(json!({ "saved_count": 0, "paths": [] }));
    }

    fs::create_dir_all(&dir)
        .map_err(|e| EngineError::Failed(format!("failed creating autosave dir `{}`: {e}", dir.display())))?;

    let mut paths = Vec::with_capacity(docs_to_save.len());
    let mut saved_pairs: Vec<(u64, PathBuf)> = Vec::with_capacity(docs_to_save.len());
    for doc in &docs_to_save {
        let path = autosave_path_for_session(&dir, &session_id, doc.id);
        let report = write_pcz_file(doc, &path)?;
        paths.push(report.path);
        saved_pairs.push((doc.id, path));
    }
    if let Ok(slot) = session.slot_mut::<PainterDocumentSlot>() {
        for (doc_id, path) in saved_pairs {
            if let Some(doc) = slot.documents.iter_mut().find(|d| d.id == doc_id) {
                doc.autosave_path = Some(path);
            }
        }
    }
    Ok(json!({ "saved_count": paths.len(), "paths": paths }))
}

/// Command `painter.doc.listRecovery`: lists available `.pcz` crash-recovery snapshots.
pub fn handle_doc_list_recovery(_session: &mut Session, args: &Value) -> Result<Value> {
    let is_default_root = explicit_dir(args).is_none() && AUTOSAVE_INSTANCE_ID.load(Ordering::Relaxed) == 0;
    let dir = resolve_dir(args);
    let mut entries = Vec::new();
    for path in collect_pcz_files(&dir, is_default_root) {
        let bytes = fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
        let name = path.file_name().map_or_else(String::new, |n| n.to_string_lossy().into_owned());
        entries.push(json!({
            "path": path.to_string_lossy().into_owned(),
            "name": name,
            "bytes": bytes,
        }));
    }
    entries.sort_by(|a, b| a["name"].as_str().cmp(&b["name"].as_str()));
    Ok(json!({ "count": entries.len(), "files": entries }))
}

/// Command `painter.doc.recover`: opens one (or all) crash-recovery `.pcz` snapshots as dirty documents.
pub fn handle_doc_recover(session: &mut Session, args: &Value) -> Result<Value> {
    let is_default_root = explicit_dir(args).is_none() && AUTOSAVE_INSTANCE_ID.load(Ordering::Relaxed) == 0;
    let dir = resolve_dir(args);
    let explicit_path = args.get("path").and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty());

    let targets: Vec<PathBuf> =
        if let Some(p) = explicit_path { vec![PathBuf::from(p)] } else { collect_pcz_files(&dir, is_default_root) };

    if targets.is_empty() {
        return Ok(json!({ "recovered_ids": [], "count": 0 }));
    }

    let mut recovered_ids = Vec::with_capacity(targets.len());
    for path in targets {
        let doc_id = {
            let slot = session.slot_mut::<PainterDocumentSlot>()?;
            let id = slot.next_doc_id;
            slot.next_doc_id = id.saturating_add(1);
            id
        };
        let mut report = crate::pcz::open_pcz_file_with_title_mode(&path, doc_id, true)?;
        report.document.dirty = true;
        report.document.saved_pixel_revision = None;
        report.document.file_path = None;
        let title_base = report.document.title.trim_end_matches(".pcz");
        report.document.title = format!("{title_base} (Recovered)");
        let slot = session.slot_mut::<PainterDocumentSlot>()?;
        let pushed_id = slot.push_document(report.document);
        slot.mark_opened_outside_history(pushed_id);
        let _ = remove_recovery_file_and_prune_empty_win_dir(&path);
        recovered_ids.push(doc_id);
    }
    if !recovered_ids.is_empty() {
        session.mark_history_baseline_dirty();
    }

    Ok(json!({ "recovered_ids": recovered_ids, "count": recovered_ids.len() }))
}

/// Command `painter.doc.discardRecovery`: deletes one or all `.pcz` recovery snapshots.
pub fn handle_doc_discard_recovery(_session: &mut Session, args: &Value) -> Result<Value> {
    let is_default_root = explicit_dir(args).is_none() && AUTOSAVE_INSTANCE_ID.load(Ordering::Relaxed) == 0;
    let dir = resolve_dir(args);
    let explicit_path = args.get("path").and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty());
    let mut removed = 0usize;
    if let Some(p) = explicit_path {
        if remove_recovery_file_and_prune_empty_win_dir(Path::new(p)) {
            removed = 1;
        }
    } else {
        for path in collect_pcz_files(&dir, is_default_root) {
            if remove_recovery_file_and_prune_empty_win_dir(&path) {
                removed += 1;
            }
        }
    }
    Ok(json!({ "removed": removed }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use photon_painter_engine_core::{CommandInvocation, Install, Session};

    #[test]
    fn autosave_list_recover_and_discard_work_headlessly() -> Result<()> {
        let mut install = Install::new();
        photon_painter_engine_ui::register(&mut install);
        crate::register(&mut install);
        let mut session = Session::from_install(install);

        let dir = std::env::temp_dir().join(format!("photon_painter_autosave_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let dir_str = dir.to_string_lossy().into_owned();

        session.execute(CommandInvocation::new("painter.doc.new", json!({ "width": 64, "height": 64 })))?;
        session.execute(CommandInvocation::new(
            "painter.shape.create",
            json!({ "kind": "rectangle", "x0": 8.0, "y0": 8.0, "x1": 40.0, "y1": 40.0, "fill_color": [220, 40, 40, 255] }),
        ))?;

        let saved = session.execute(CommandInvocation::new("painter.doc.autosave", json!({ "dir": dir_str })))?;
        assert_eq!(saved.data["saved_count"], json!(1));

        let listed = session.execute(CommandInvocation::new("painter.doc.listRecovery", json!({ "dir": dir_str })))?;
        assert_eq!(listed.data["count"], json!(1));

        let recovered = session.execute(CommandInvocation::new("painter.doc.recover", json!({ "dir": dir_str })))?;
        assert_eq!(recovered.data["count"], json!(1));
        let listed_after =
            session.execute(CommandInvocation::new("painter.doc.listRecovery", json!({ "dir": dir_str })))?;
        assert_eq!(listed_after.data["count"], json!(0));

        // Re-autosave then discard
        session.execute(CommandInvocation::new("painter.doc.autosave", json!({ "dir": dir_str })))?;
        let discarded =
            session.execute(CommandInvocation::new("painter.doc.discardRecovery", json!({ "dir": dir_str })))?;
        assert!(discarded.data["removed"].as_u64().is_some_and(|n| n >= 1));

        let _ = fs::remove_dir_all(&dir);
        Ok(())
    }

    #[test]
    fn unsaved_discard_clears_autosave_snapshot_so_doc_is_not_recovered() -> Result<()> {
        set_autosave_instance_id(std::process::id().wrapping_mul(31).wrapping_add(7));
        let dir = default_autosave_dir();
        let _ = fs::remove_dir_all(&dir);

        let mut install = Install::default();
        photon_painter_engine_ui::register(&mut install);
        crate::register(&mut install);
        let mut s = Session::from_install(install);
        s.execute(CommandInvocation::new(
            "painter.doc.new",
            json!({ "width": 32, "height": 32, "transparent": true }),
        ))?;
        s.execute(CommandInvocation::new(
            "painter.shape.create",
            json!({ "kind": "rectangle", "x0": 4.0, "y0": 4.0, "x1": 24.0, "y1": 24.0 }),
        ))?;
        let saved = s.execute(CommandInvocation::new("painter.doc.autosave", json!({})))?;
        assert_eq!(saved.data["saved_count"].as_u64(), Some(1));
        let listed = s.execute(CommandInvocation::new("painter.doc.listRecovery", json!({})))?;
        assert_eq!(listed.data["count"].as_u64(), Some(1));

        s.execute(CommandInvocation::new("painter.doc.close", json!({})))?;
        s.execute(CommandInvocation::new("painter.doc.unsavedResolve", json!({ "action": "discard" })))?;
        let after = s.execute(CommandInvocation::new("painter.doc.listRecovery", json!({})))?;
        assert_eq!(after.data["count"].as_u64(), Some(0));

        let _ = fs::remove_dir_all(&dir);
        Ok(())
    }

    #[test]
    fn separate_window_and_legacy_win_subdir_autosaves_are_discovered_and_pruned() -> Result<()> {
        let dir = std::env::temp_dir().join(format!("photon_painter_autosave_win_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let win_dir = dir.join("win_99999");
        fs::create_dir_all(&win_dir).map_err(|e| EngineError::Failed(e.to_string()))?;

        let mut s = Session::from_install({
            let mut i = Install::new();
            photon_painter_engine_ui::register(&mut i);
            crate::register(&mut i);
            i
        });
        s.execute(CommandInvocation::new("painter.doc.new", json!({ "width": 32, "height": 32 })))?;
        s.execute(CommandInvocation::new(
            "painter.shape.create",
            json!({ "kind": "rectangle", "x0": 2.0, "y0": 2.0, "x1": 16.0, "y1": 16.0 }),
        ))?;

        // Write a legacy `win_<pid>` autosave plus a root autosave from another session.
        s.execute(CommandInvocation::new("painter.doc.autosave", json!({ "dir": win_dir.to_string_lossy() })))?;
        s.execute(CommandInvocation::new("painter.doc.autosave", json!({ "dir": dir.to_string_lossy() })))?;

        let found = collect_pcz_files(&dir, true);
        assert_eq!(found.len(), 2, "must discover both root and win_* subdirectory autosaves");

        for p in &found {
            assert!(remove_recovery_file_and_prune_empty_win_dir(p));
        }
        assert!(!win_dir.exists(), "empty legacy win_* subdirectory should be pruned after recovery/discard");

        let _ = fs::remove_dir_all(&dir);
        Ok(())
    }
}
