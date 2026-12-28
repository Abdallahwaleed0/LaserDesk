//! A project: objects, pens and serial number settings. Files are `.gfm` JSON,
//! the same format as the Python version.

use crate::entity::{Context, Entity, GroupParams, Kind};
use crate::geometry::Bounds;
use crate::pens::{Pen, default_pens};
use crate::variable::{SerialDefaults, Variables};
use crate::{Error, Result, err};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq)]
pub struct Document {
    pub entities: Vec<Entity>,
    pub pens: Vec<Pen>,
    pub serial_defaults: SerialDefaults,
    /// Completed marks. Serial numbers follow it, so losing it would repeat numbers.
    pub mark_count: i64,
    pub notes: String,
    pub fields: BTreeMap<String, String>,
    pub path: Option<PathBuf>,
}

impl Default for Document {
    fn default() -> Self {
        Self {
            entities: Vec::new(),
            pens: default_pens(),
            serial_defaults: SerialDefaults::default(),
            mark_count: 0,
            notes: String::new(),
            fields: BTreeMap::new(),
            path: None,
        }
    }
}

#[derive(Serialize, Deserialize)]
struct File {
    format: String,
    #[serde(default)]
    version: u32,
    #[serde(default)]
    entities: Vec<Entity>,
    #[serde(default)]
    pens: BTreeMap<String, Pen>,
    #[serde(default)]
    serial_defaults: SerialDefaults,
    #[serde(default)]
    mark_count: i64,
    #[serde(default)]
    notes: String,
    #[serde(default)]
    fields: BTreeMap<String, String>,
}

impl Document {
    pub fn context(&self) -> Context {
        Context {
            vars: Variables {
                mark_count: self.mark_count,
                base_dir: self
                    .path
                    .as_deref()
                    .and_then(Path::parent)
                    .map(Path::to_path_buf)
                    .unwrap_or_default(),
                serial: self.serial_defaults.clone(),
                fields: self.fields.clone(),
                ..Default::default()
            },
            tolerance: None,
            line_widths: Vec::new(),
        }
    }

    pub fn find(&self, id: &str) -> Option<&Entity> {
        self.entities.iter().find(|e| e.id == id)
    }

    pub fn find_mut(&mut self, id: &str) -> Option<&mut Entity> {
        self.entities.iter_mut().find(|e| e.id == id)
    }

    /// Website values asked for anywhere in the design.
    pub fn field_names(&self) -> Vec<String> {
        let mut out = Vec::new();
        for e in &mut self.entities.clone() {
            e.each_text(&mut |t| {
                for n in crate::variable::field_names(t) {
                    if !out.contains(&n) {
                        out.push(n);
                    }
                }
            });
        }
        out
    }

    /// Turn a template into a real tag with these values.
    pub fn fill_fields(&mut self, fields: &BTreeMap<String, String>) {
        for e in &mut self.entities {
            e.each_text(&mut |t| *t = crate::variable::fill_fields(t, fields));
        }
        self.fields.clone_from(fields);
    }

    pub fn uses_mark_count(&self) -> bool {
        self.entities.iter().any(Entity::uses_mark_count)
    }

    pub fn bounds(&self) -> Option<Bounds> {
        let ctx = self.context();
        self.entities
            .iter()
            .filter(|e| e.visible)
            .filter_map(|e| e.bounds(&ctx).ok())
            .fold(None, Bounds::union)
    }

    /// Put the objects with these ids into one group; returns the id of the group.
    pub fn group(&mut self, ids: &BTreeSet<String>) -> Option<String> {
        let at = self.entities.iter().position(|e| ids.contains(&e.id))?;
        let (inside, rest): (Vec<_>, Vec<_>) = std::mem::take(&mut self.entities)
            .into_iter()
            .partition(|e| ids.contains(&e.id));
        self.entities = rest;
        let pen = inside[0].pen;
        let children = GroupParams {
            children: inside,
            hatch_as_one: false,
        };
        let e = Entity::new(Kind::Group(children), "Group", pen);
        let id = e.id.clone();
        self.entities.insert(at, e);
        Some(id)
    }

    /// Take a group apart; returns the ids of its objects.
    pub fn ungroup(&mut self, id: &str) -> Vec<String> {
        let Some(at) = self
            .entities
            .iter()
            .position(|e| e.id == id && matches!(e.kind, Kind::Group(_)))
        else {
            return Vec::new();
        };
        let e = self.entities.remove(at);
        let Kind::Group(grp) = e.kind else {
            return Vec::new();
        };
        let mut ids = Vec::new();
        for (i, mut c) in grp.children.into_iter().enumerate() {
            c.apply_transform(e.transform);
            ids.push(c.id.clone());
            self.entities.insert(at + i, c);
        }
        ids
    }

    pub fn to_json(&self) -> Result<String> {
        let mut used = BTreeSet::from([0]);
        self.entities.iter().for_each(|e| e.pens(&mut used));
        let file = File {
            format: "laserdesk".into(),
            version: 1,
            entities: self.entities.clone(),
            pens: self
                .pens
                .iter()
                .enumerate()
                .filter(|(i, p)| used.contains(i) || **p != Pen::numbered(*i))
                .map(|(i, p)| (i.to_string(), p.clone()))
                .collect(),
            serial_defaults: self.serial_defaults.clone(),
            mark_count: self.mark_count,
            notes: self.notes.clone(),
            fields: self.fields.clone(),
        };
        serde_json::to_string(&file).map_err(|e| Error(format!("The project could not be written: {e}")))
    }

    pub fn from_json(text: &str) -> Result<Self> {
        // projects from before the name LaserDesk say "galvoforge" and name the single-line font after it
        let text = text
            .replace(r#""font":"GalvoForge Single""#, r#""font":"LaserDesk Single""#)
            .replace(r#""font": "GalvoForge Single""#, r#""font": "LaserDesk Single""#);
        let file: File = serde_json::from_str(&text)
            .map_err(|e| Error(format!("This is not a LaserDesk project, or it is damaged: {e}")))?;
        if !["laserdesk", "galvoforge"].contains(&file.format.as_str()) {
            return err("This is not a LaserDesk project file");
        }
        let mut doc = Self {
            entities: file.entities,
            serial_defaults: file.serial_defaults,
            mark_count: file.mark_count.max(0),
            notes: file.notes,
            fields: file.fields,
            ..Self::default()
        };
        for (i, pen) in file.pens {
            if let Some(slot) = i.parse().ok().and_then(|i: usize| doc.pens.get_mut(i)) {
                *slot = pen;
            }
        }
        let mut used = BTreeSet::new();
        doc.entities.iter().for_each(|e| e.pens(&mut used));
        if let Some(p) = used.iter().find(|&&p| p >= doc.pens.len()) {
            return err(format!("The project uses pen {p}, but there are only 256 pens"));
        }
        Ok(doc)
    }

    pub fn load(path: &Path) -> Result<Self> {
        let text = std::fs::read_to_string(path)
            .map_err(|e| Error(format!("{} could not be opened: {e}", path.display())))?;
        let mut doc = Self::from_json(&text)?;
        doc.path = Some(path.to_path_buf());
        Ok(doc)
    }

    /// Write next to the old file first, so a crash or full disk cannot destroy the project.
    pub fn save(&self, path: &Path) -> Result<()> {
        write_safely(path, &self.to_json()?)
    }
}

pub fn write_safely(path: &Path, text: &str) -> Result<()> {
    let mut tmp = path.as_os_str().to_owned();
    tmp.push(".tmp");
    let tmp = PathBuf::from(tmp);
    let write = || -> std::io::Result<()> {
        let mut f = std::fs::File::create(&tmp)?;
        std::io::Write::write_all(&mut f, text.as_bytes())?;
        f.sync_all()?;
        std::fs::rename(&tmp, path)
    };
    write().map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        Error(format!("{} could not be saved: {e}", path.display()))
    })
}
