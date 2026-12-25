use super::{Tag, hex};
use crate::document::write_safely;
use crate::laser::settings::config_dir;
use crate::{Error, Result};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Item {
    pub id: String,
    /// source:remote id, so nothing comes in twice
    pub key: String,
    pub remote_id: String,
    pub source: String,
    pub title: String,
    pub filename: String,
    pub path: String,
    pub received_at: f64,
    /// new | opened | marked | failed
    pub status: String,
    pub sha256: String,
    pub created_at: String,
    pub meta: Map<String, Value>,
    pub marks: u32,
    pub kind: String,
    pub template: String,
    pub fields: BTreeMap<String, String>,
    /// A status the website does not know yet; sent again until it answers.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub unsent: Option<String>,
}

pub(super) fn now() -> f64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0.0, |d| d.as_secs_f64())
}

impl Item {
    pub fn is_open(&self) -> bool {
        matches!(self.status.as_str(), "new" | "failed")
    }

    /// Minutes since it arrived.
    pub fn minutes(&self) -> u64 {
        ((now() - self.received_at).max(0.0) / 60.0) as u64
    }
}

/// The received tags, in `<settings>/inbox`.
#[derive(Debug, Default)]
pub struct Store {
    pub folder: PathBuf,
    items: Vec<Item>,
    /// Removed by hand: never fetched again.
    removed: Vec<String>,
}

fn read<T: serde::de::DeserializeOwned + Default>(path: &Path) -> Result<T> {
    let text = match std::fs::read_to_string(path) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(T::default()),
        Err(e) => return Err(Error(format!("The inbox could not be read: {e}"))),
    };
    serde_json::from_str(&text).map_err(|e| {
        // keep the damaged list for repair, instead of writing over it
        let _ = std::fs::rename(path, path.with_extension("damaged"));
        Error(format!("The inbox list was damaged and starts empty. The old one is kept as {}: {e}", path.with_extension("damaged").display()))
    })
}

impl Store {
    /// The store, and what went wrong while reading it.
    pub fn open(folder: Option<PathBuf>) -> (Self, Option<String>) {
        let folder = folder.unwrap_or_else(|| config_dir().join("inbox"));
        let (items, a) = read(&folder.join("index.json")).map_or_else(|e| (vec![], Some(e.0)), |v| (v, None));
        let (removed, b) = read(&folder.join("removed.json")).map_or_else(|e| (vec![], Some(e.0)), |v| (v, None));
        (Self { folder, items, removed }, a.or(b))
    }

    fn save(&self) -> Result<()> {
        write_safely(&self.folder.join("index.json"), &serde_json::to_string_pretty(&self.items).map_err(|e| Error(e.to_string()))?)
    }

    /// Newest first.
    pub fn items(&self) -> Vec<Item> {
        let mut v = self.items.clone();
        v.sort_by(|a, b| b.received_at.total_cmp(&a.received_at));
        v
    }

    pub fn get(&self, id: &str) -> Option<&Item> {
        self.items.iter().find(|i| i.id == id)
    }

    pub fn has(&self, key: &str) -> bool {
        self.removed.iter().any(|k| k == key) || self.items.iter().any(|i| i.key == key)
    }

    pub fn add(&mut self, tag: &Tag, data: &[u8]) -> Result<Item> {
        let bad = |e: std::io::Error| Error(format!("The tag could not be stored: {e}"));
        std::fs::create_dir_all(&self.folder).map_err(bad)?;
        let id = crate::entity::new_id();
        let ending = match tag.kind {
            "data" => "json".into(),
            "dxf" => "dxf".into(),
            _ => Path::new(&tag.filename).extension().map_or("bin".into(), |e| e.to_string_lossy().to_ascii_lowercase()),
        };
        // the name comes from outside: letters and digits only
        let clean = |s: &str| s.chars().map(|c| if c.is_ascii_alphanumeric() || "._- ".contains(c) { c } else { '_' }).take(60).collect::<String>();
        let stem = Path::new(&tag.filename).file_stem().unwrap_or_default().to_string_lossy().into_owned();
        let name = format!("{}.{}", clean(&stem).trim_matches([' ', '.']), clean(&ending));
        let path = self.folder.join(format!("{id}_{name}"));
        std::fs::write(&path, data).map_err(bad)?;
        let item = Item {
            id,
            key: tag.key(),
            remote_id: tag.id.clone(),
            source: tag.source.into(),
            title: tag.title.clone(),
            filename: name,
            path: path.to_string_lossy().into_owned(),
            received_at: now(),
            status: "new".into(),
            sha256: hex(&Sha256::digest(data)),
            created_at: tag.created_at.clone(),
            meta: tag.meta.clone(),
            marks: 0,
            kind: tag.kind.into(),
            template: tag.template.clone(),
            fields: tag.fields.clone(),
            unsent: None,
        };
        self.items.push(item.clone());
        self.save()?;
        Ok(item)
    }

    /// `tell`: the source has to hear about it.
    pub fn set_status(&mut self, id: &str, status: &str, tell: bool) -> Result<()> {
        if let Some(i) = self.items.iter_mut().find(|i| i.id == id) {
            i.status = status.into();
            i.marks += u32::from(status == "marked");
            if tell {
                i.unsent = Some(status.into());
            }
        }
        self.save()
    }

    pub(super) fn unsent(&self, source: &str) -> Vec<Item> {
        self.items.iter().filter(|i| i.unsent.is_some() && i.source == source).cloned().collect()
    }

    /// The source knows about `was` now, unless it changed again meanwhile.
    pub(super) fn sent(&mut self, was: &Item) -> Result<()> {
        if let Some(i) = self.items.iter_mut().find(|i| i.id == was.id && i.unsent == was.unsent && i.marks == was.marks) {
            i.unsent = None;
        }
        self.save()
    }

    pub fn remove(&mut self, id: &str) -> Result<()> {
        let Some(at) = self.items.iter().position(|i| i.id == id) else { return Ok(()) };
        let i = self.items.remove(at);
        self.removed.push(i.key);
        let extra = self.removed.len().saturating_sub(5000);
        self.removed.drain(..extra);
        write_safely(&self.folder.join("removed.json"), &serde_json::to_string(&self.removed).map_err(|e| Error(e.to_string()))?)?;
        self.save()?;
        // only our own copy, never a file elsewhere that a damaged list might name
        let path = Path::new(&i.path);
        if path.parent() == Some(&self.folder) {
            let _ = std::fs::remove_file(path);
        }
        Ok(())
    }

    pub fn count_new(&self) -> usize {
        self.items.iter().filter(|i| i.status == "new").count()
    }
}
