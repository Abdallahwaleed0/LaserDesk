//! Tags that arrive from a website or a folder. Files and settings are shared with the Python version.

mod folder;
mod secret;
mod settings;
mod store;
mod website;
mod worker;

pub use secret::{read as read_secret, write as write_secret};
pub use settings::InboxSettings;
pub use store::{Item, Store};
pub use worker::{Event, Online, Worker, lock, test};

use crate::document::Document;
use crate::entity::{Entity, Kind};
use crate::geometry::is_closed;
use crate::hatch::HatchSet;
use crate::laser::settings::DeviceSettings;
use crate::{Error, Result, templates};
use serde_json::{Map, Value};
use std::collections::BTreeMap;

/// Something a source offers.
#[derive(Debug, Clone, Default)]
pub struct Tag {
    pub id: String,
    pub title: String,
    pub filename: String,
    pub created_at: String,
    /// Web address, or the path of the file.
    pub address: String,
    pub sha256: String,
    pub meta: Map<String, Value>,
    pub source: &'static str,
    /// dxf | data (values for a template) | file
    pub kind: &'static str,
    pub template: String,
    pub fields: BTreeMap<String, String>,
}

impl Tag {
    pub fn key(&self) -> String {
        format!("{}:{}", self.source, self.id)
    }
}

/// Why a check failed.
#[derive(Debug)]
pub enum Trouble {
    /// Wrong token or password: trying again does not help.
    Refused(String),
    Failed(String),
}

impl From<Trouble> for Error {
    fn from(t: Trouble) -> Self {
        let (Trouble::Refused(s) | Trouble::Failed(s)) = t;
        Self(s)
    }
}

/// A website or a folder.
trait Source: Send {
    fn name(&self) -> &'static str;
    fn list(&mut self) -> Result<Vec<Tag>, Trouble>;
    fn fetch(&mut self, tag: &Tag) -> Result<Vec<u8>, Trouble>;
    fn report(&mut self, id: &str, status: &str, meta: &Map<String, Value>, count: u32) -> Result<(), Trouble>;
    /// Name of the site when the connection works.
    fn test(&mut self) -> Result<String, Trouble>;
    /// One bad file must not hold up the others.
    fn skips_bad(&self) -> bool {
        false
    }
}

fn source(s: &InboxSettings, secret: &str) -> Result<Box<dyn Source>, Trouble> {
    Ok(match s.mode.as_str() {
        "api" => Box::new(website::Addon::new(s, secret)?),
        "web" => Box::new(website::Login::new(s, secret)?),
        _ => Box::new(folder::Folder::new(s)),
    })
}

fn looks_like_dxf(data: &[u8]) -> bool {
    let has = |d: &[u8], w: &[u8]| d.windows(w.len()).any(|x| x == w);
    let head = &data[..data.len().min(65536)];
    let head = &head[head.iter().take_while(|c| c.is_ascii_whitespace() || **c >= 0xBB).count()..];
    head.starts_with(b"AutoCAD Binary DXF")
        || head.starts_with(b"0") && has(&head[..head.len().min(200)], b"SECTION")
        || has(head, b"ENTITIES") && has(&data[data.len().saturating_sub(64)..], b"EOF")
}

/// What a received tag puts on the field.
pub struct Opened {
    pub doc: Document,
    /// Things the user should know, such as values the website did not send.
    pub notes: Vec<String>,
}

/// Read a tag. `pens` are kept unless the tag brings its own.
pub fn open(item: &Item, s: &InboxSettings, machine: &DeviceSettings, pens: &[crate::pens::Pen]) -> Result<Opened> {
    if item.kind == "data" {
        let path = templates::find(&templates::folder(&s.templates_dir), &item.template, &s.default_template)?;
        let mut doc = Document::load(&path)?;
        (doc.path, doc.mark_count) = (None, 0);
        let missing: Vec<_> = doc.field_names().into_iter()
            .filter(|n| !item.fields.keys().any(|k| k.to_lowercase() == n.to_lowercase())).collect();
        doc.fill_fields(&item.fields);
        let notes = if missing.is_empty() { vec![] } else { vec![format!("The website sent no value for {}", missing.join(", "))] };
        return Ok(Opened { doc, notes });
    }
    let path = std::path::Path::new(&item.path);
    if path.extension().is_some_and(|e| e.eq_ignore_ascii_case("gfm")) {
        let mut doc = Document::load(path)?;
        (doc.path, doc.mark_count) = (None, 0);
        return Ok(Opened { doc, notes: vec![] });
    }
    let got = crate::import::import_with(path, s.pen, &machine.pictures(), s.placement != "keep")?;
    let mut doc = Document { pens: pens.to_vec(), ..Default::default() };
    let mut notes = got.warnings;
    if !s.template_path.trim().is_empty() {
        match Document::load(std::path::Path::new(s.template_path.trim())) {
            Ok(frame) => doc = Document { path: None, mark_count: 0, ..frame },
            Err(e) => notes.push(format!("The template project was not used: {e}")),
        }
    }
    let n = got.entities.len();
    for (i, mut e) in got.entities.into_iter().enumerate() {
        e.name = if n == 1 { item.title.clone() } else { format!("{} {}", item.title, i + 1) };
        e.pen = s.pen.min(doc.pens.len() - 1);
        if s.auto_hatch && matches!(&e.kind, Kind::Path(p) if p.polylines.iter().any(|l| is_closed(l))) {
            e.hatch.enabled = true;
            e.hatch.mark_outline = true;
            e.hatch.sets = vec![HatchSet { spacing: s.hatch_spacing, angle: s.hatch_angle, ..Default::default() }];
        }
        doc.entities.push(e);
    }
    Ok(Opened { doc, notes })
}

/// Bring the pen settings of a tag into `doc`. Refused when objects there already use one of these pens
/// with other settings: they would be marked with the wrong power.
pub fn bring_pens(doc: &mut Document, tag: &Document) -> Result<()> {
    let used = |d: &Document| {
        let mut out = std::collections::BTreeSet::new();
        d.entities.iter().for_each(|e| e.pens(&mut out));
        out
    };
    let (mine, theirs) = (used(doc), used(tag));
    if let Some(p) = theirs.iter().find(|&&p| mine.contains(&p) && doc.pens.get(p) != tag.pens.get(p)) {
        let name = tag.pens.get(*p).map_or("", |p| p.name.as_str());
        return crate::err(format!("it needs other settings for pen \"{name}\" than the objects on the field. Mark it on its own"));
    }
    let counts = |d: &Document| d.entities.iter().any(Entity::uses_mark_count);
    if counts(tag) {
        if counts(doc) && doc.serial_defaults != tag.serial_defaults {
            return crate::err("it counts its serial numbers in another way than the objects on the field. Mark it on its own");
        }
        doc.serial_defaults = tag.serial_defaults.clone();
    }
    for p in theirs {
        if let Some(pen) = tag.pens.get(p) {
            if doc.pens.len() <= p {
                doc.pens.resize(p + 1, Default::default());
            }
            doc.pens[p] = pen.clone();
        }
    }
    Ok(())
}

fn hex(data: &[u8]) -> String {
    data.iter().map(|b| format!("{b:02x}")).collect()
}
