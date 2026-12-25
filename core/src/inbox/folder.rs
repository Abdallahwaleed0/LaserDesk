//! Every new file in a folder on this PC, a network drive or a synced folder is a tag.

use super::{InboxSettings, Source, Tag, Trouble, looks_like_dxf, store::now};
use serde_json::{Map, Value, json};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

/// Files marked already are moved here.
const DONE: &str = "Marked";
/// A file is read once it has not changed for so many seconds: it may still be copied.
const SETTLE: f64 = 1.5;

pub struct Folder {
    folder: PathBuf,
    types: Vec<String>,
    subfolders: bool,
    since: f64,
    moves: bool,
    /// Could not be read; tried again when they change.
    bad: HashSet<String>,
}

fn seconds(t: std::io::Result<SystemTime>) -> f64 {
    t.ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map_or(0.0, |d| d.as_secs_f64())
}

impl Folder {
    pub fn new(s: &InboxSettings) -> Self {
        let types: Vec<String> = s.watch_types.split([',', ';', ' ']).map(|t| t.trim_start_matches(['*', '.']).to_ascii_lowercase()).filter(|t| !t.is_empty()).collect();
        Self {
            folder: s.watch_folder.trim().into(),
            types: if types.is_empty() { InboxSettings::default().watch_types.split(',').map(Into::into).collect() } else { types },
            subfolders: s.watch_subfolders,
            since: if s.watch_existing { 0.0 } else { s.watch_since },
            moves: s.watch_after_mark == "move",
            bad: HashSet::new(),
        }
    }

    fn check(&self) -> Result<(), Trouble> {
        if self.folder.is_dir() {
            Ok(())
        } else {
            Err(Trouble::Failed(format!("The folder \"{}\" cannot be found", self.folder.display())))
        }
    }

    fn files(&self) -> Vec<PathBuf> {
        let mut out = vec![];
        let mut open = vec![self.folder.clone()];
        while let Some(d) = open.pop() {
            for e in std::fs::read_dir(d).into_iter().flatten().flatten() {
                let name = e.file_name().to_string_lossy().into_owned();
                if name.starts_with('.') || name.starts_with("~$") {
                    continue;
                }
                match e.file_type() {
                    Ok(t) if t.is_dir() => if self.subfolders && name != DONE { open.push(e.path()) },
                    Ok(_) => out.push(e.path()),
                    Err(_) => {}
                }
            }
        }
        out
    }
}

fn failed(path: &Path, why: impl std::fmt::Display) -> Trouble {
    Trouble::Failed(format!("{}: {why}", path.file_name().unwrap_or_default().to_string_lossy()))
}

impl Source for Folder {
    fn name(&self) -> &'static str {
        "folder"
    }

    fn list(&mut self) -> Result<Vec<Tag>, Trouble> {
        self.check()?;
        let mut out: Vec<(f64, Tag)> = vec![];
        for path in self.files() {
            let ending = path.extension().unwrap_or_default().to_string_lossy().to_ascii_lowercase();
            if !self.types.contains(&ending) {
                continue;
            }
            let Ok(m) = path.metadata() else { continue };
            let (written, made) = (seconds(m.modified()), seconds(m.created()));
            // an old file copied here has just been made
            let arrived = written.max(made);
            if arrived < self.since || m.len() == 0 || now() - arrived < SETTLE {
                continue;
            }
            let nanos = m.modified().ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map_or(0, |d| d.as_nanos());
            let within = path.strip_prefix(&self.folder).unwrap_or(&path).to_string_lossy().replace('\\', "/");
            let id = format!("{within}|{nanos}|{}", m.len());
            if self.bad.contains(&id) {
                continue;
            }
            let mut meta = Map::new();
            meta.insert("path".into(), json!(path.to_string_lossy()));
            out.push((arrived, Tag {
                id,
                title: path.file_stem().unwrap_or_default().to_string_lossy().into_owned(),
                filename: path.file_name().unwrap_or_default().to_string_lossy().into_owned(),
                address: path.to_string_lossy().into_owned(),
                meta,
                source: "folder",
                kind: if ending == "dxf" { "dxf" } else { "file" },
                ..Default::default()
            }));
        }
        out.sort_by(|a, b| a.0.total_cmp(&b.0));
        Ok(out.into_iter().map(|t| t.1).collect())
    }

    fn fetch(&mut self, tag: &Tag) -> Result<Vec<u8>, Trouble> {
        let path = Path::new(&tag.address);
        let got = std::fs::read(path).map_err(|e| failed(path, e)).and_then(|d| {
            if tag.kind == "dxf" && !looks_like_dxf(&d) { Err(failed(path, "this is not a DXF drawing")) } else { Ok(d) }
        });
        if got.is_err() {
            self.bad.insert(tag.id.clone());
        }
        got
    }

    fn report(&mut self, _: &str, status: &str, meta: &Map<String, Value>, _: u32) -> Result<(), Trouble> {
        let path = PathBuf::from(meta.get("path").and_then(Value::as_str).unwrap_or_default());
        // only files of this folder are moved
        if status != "marked" || !self.moves || !path.starts_with(&self.folder) || !path.is_file() {
            return Ok(());
        }
        let done = self.folder.join(DONE);
        std::fs::create_dir_all(&done).map_err(|e| failed(&done, e))?;
        let (stem, end) = (path.file_stem().unwrap_or_default().to_string_lossy(), path.extension().unwrap_or_default().to_string_lossy());
        let to = (1..).map(|n| done.join(if n == 1 { format!("{stem}.{end}") } else { format!("{stem} ({n}).{end}") })).find(|p| !p.exists());
        std::fs::rename(&path, to.unwrap_or_default()).map_err(|e| failed(&path, format!("could not be moved to \"{DONE}\": {e}")))
    }

    fn test(&mut self) -> Result<String, Trouble> {
        self.check()?;
        Ok(self.folder.display().to_string())
    }

    fn skips_bad(&self) -> bool {
        true
    }
}
