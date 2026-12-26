//! What LaserDesk remembers of the work itself: a safety copy of the open project, and the projects used last.
//!
//! Every running LaserDesk has a safety copy of its own, held by a lock that the system lets go when
//! the program ends, however it ends. A copy without a living owner is work that was not saved.

use crate::document::{Document, write_safely};
use crate::laser::settings::config_dir;
use crate::{Error, Result};
use serde::{Deserialize, Serialize};
use std::fs::File;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};

#[derive(Serialize, Deserialize)]
struct Copy {
    /// Local time, `2026-01-31 14:05`.
    saved: String,
    /// The project file it belongs to, if it was ever saved.
    path: Option<PathBuf>,
    project: String,
}

fn folder() -> PathBuf {
    config_dir().join("autosave")
}

/// The safety copy of this running program.
pub struct SafetyCopy {
    file: PathBuf,
    lock_file: PathBuf,
    /// Held as long as the program runs.
    _lock: File,
    /// The newest state that counts. An older copy that is still on its way is not written any more.
    turn: Mutex<u64>,
}

impl SafetyCopy {
    pub fn new() -> Result<Self> {
        let bad = |e: std::io::Error| Error(format!("Automatic saving does not work: {e}"));
        std::fs::create_dir_all(folder()).map_err(bad)?;
        let name = format!("{}-{}", std::process::id(), crate::entity::new_id());
        let lock_file = folder().join(format!("{name}.lock"));
        let lock = File::create(&lock_file).map_err(bad)?;
        lock.try_lock().map_err(|e| bad(e.into()))?;
        Ok(Self { file: folder().join(format!("{name}.gfm")), lock_file, _lock: lock, turn: Mutex::new(0) })
    }

    /// Write the project, unless something newer was written or the copy was removed since `turn`.
    pub fn save(&self, doc: &Document, turn: u64) -> Result<()> {
        let copy = Copy { saved: chrono::Local::now().format("%Y-%m-%d %H:%M").to_string(), path: doc.path.clone(), project: doc.to_json()? };
        let text = serde_json::to_string(&copy).map_err(|e| Error(e.to_string()))?;
        let mut newest = self.turn.lock().unwrap_or_else(PoisonError::into_inner);
        if turn <= *newest {
            return Ok(());
        }
        write_safely(&self.file, &text)?;
        *newest = turn;
        Ok(())
    }

    /// The project is saved or thrown away: no copy up to `turn` is needed any more.
    pub fn clear(&self, turn: u64) {
        let mut newest = self.turn.lock().unwrap_or_else(PoisonError::into_inner);
        *newest = turn.max(*newest);
        let _ = std::fs::remove_file(&self.file);
    }
}

impl Drop for SafetyCopy {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.lock_file);
    }
}

/// Work that was not saved before LaserDesk ended.
#[derive(Debug, Clone, PartialEq)]
pub struct Unsaved {
    pub file: PathBuf,
    pub saved: String,
    pub path: Option<PathBuf>,
    pub objects: usize,
}

impl Unsaved {
    /// The project as it was. It still belongs to its old file, which was not changed.
    pub fn open(&self) -> Result<Document> {
        read(&self.file).map(|(_, d)| d)
    }

    pub fn delete(&self) {
        let _ = std::fs::remove_file(&self.file);
        let _ = std::fs::remove_file(self.file.with_extension("lock"));
    }
}

fn read(file: &Path) -> Result<(Copy, Document)> {
    let bad = |e: &dyn std::fmt::Display| Error(format!("The safety copy {} could not be read: {e}", file.display()));
    let text = std::fs::read_to_string(file).map_err(|e| bad(&e))?;
    let copy: Copy = serde_json::from_str(&text).map_err(|e| bad(&e))?;
    let mut doc = Document::from_json(&copy.project)?;
    doc.path.clone_from(&copy.path);
    Ok((copy, doc))
}

/// Safety copies whose program is gone, the newest first.
pub fn unsaved() -> Vec<Unsaved> {
    let mut out = Vec::new();
    for entry in std::fs::read_dir(folder()).into_iter().flatten().flatten() {
        let file = entry.path();
        let lock = file.with_extension("lock");
        let is = |e: &str| file.extension().is_some_and(|x| x == e);
        // another LaserDesk that runs now holds its lock
        let alive = File::open(&lock).is_ok_and(|l| l.try_lock().is_err());
        if alive {
            continue;
        }
        if is("lock") && !file.with_extension("gfm").exists() {
            let _ = std::fs::remove_file(&file);
        }
        if is("gfm") && let Ok((copy, doc)) = read(&file) {
            out.push(Unsaved { file, saved: copy.saved, path: copy.path, objects: doc.entities.len() });
        }
    }
    out.sort_by(|a, b| b.saved.cmp(&a.saved));
    out
}

// ---------------------------------------------------------------- projects used last

const RECENT: usize = 9;

fn recent_file() -> PathBuf {
    config_dir().join("recent.json")
}

pub fn recent() -> Vec<PathBuf> {
    std::fs::read(recent_file()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

/// Put a project at the top of the list. `keep` false takes it off the list instead.
pub fn note_recent(path: &Path, keep: bool) -> Vec<PathBuf> {
    let path = std::path::absolute(path).unwrap_or_else(|_| path.into());
    let mut all = recent();
    all.retain(|p| *p != path);
    if keep {
        all.insert(0, path);
    }
    all.truncate(RECENT);
    if let Ok(text) = serde_json::to_string(&all) {
        let _ = std::fs::create_dir_all(config_dir());
        let _ = write_safely(&recent_file(), &text); // a lost list is no reason to stop anybody
    }
    all
}
