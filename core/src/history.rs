//! What was marked, when, and with which values: one line of JSON for every finished mark.

use crate::document::{Document, write_safely};
use crate::entity::{Entity, Kind};
use crate::laser::settings::config_dir;
use crate::pens::Pen;
use crate::variable::uses_mark_count;
use crate::{Error, Result};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::io::Write;
use std::path::PathBuf;

/// A larger file loses its older half.
const LARGEST: u64 = 8 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Record {
    /// Local time, `2026-01-31 14:05:09`.
    pub when: String,
    /// Name of the project file, empty when it was never saved.
    pub project: String,
    pub path: Option<PathBuf>,
    /// The number of this mark in its project.
    pub number: i64,
    /// Serial numbers and other words that change with every mark, as they were marked.
    pub words: Vec<String>,
    pub seconds: f64,
    /// Made with the simulator, without a laser.
    pub simulated: bool,
    /// Every pen that was used, by its number.
    pub pens: BTreeMap<usize, Pen>,
}

fn changing_words(e: &Entity, out: &mut Vec<String>) {
    match &e.kind {
        Kind::Text(t) if uses_mark_count(&t.text) => out.push(t.text.clone()),
        Kind::Barcode(b) if uses_mark_count(&b.data) => out.push(b.data.clone()),
        Kind::Group(g) => g.children.iter().filter(|c| c.mark_enabled).for_each(|c| changing_words(c, out)),
        _ => {}
    }
}

impl Record {
    /// `doc` as it was marked: its count is still the one from before this mark.
    pub fn new(doc: &Document, only: Option<&BTreeSet<String>>, seconds: f64, simulated: bool) -> Self {
        let mut words = Vec::new();
        let mut used = BTreeSet::new();
        for e in doc.entities.iter().filter(|e| e.visible && e.mark_enabled && only.is_none_or(|ids| ids.contains(&e.id))) {
            changing_words(e, &mut words);
            e.pens(&mut used);
        }
        let vars = doc.context().vars;
        let mut shown: Vec<String> = Vec::new();
        for w in words.iter().filter_map(|w| vars.expand(w).ok()) {
            if !shown.contains(&w) {
                shown.push(w);
            }
        }
        let pens = used.into_iter().filter_map(|i| doc.pens.get(i).filter(|p| p.enabled).map(|p| (i, p.clone()))).collect();
        Self {
            when: chrono::Local::now().format("%Y-%m-%d %H:%M:%S").to_string(),
            project: doc.path.as_deref().and_then(|p| p.file_name()).map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(),
            path: doc.path.clone(),
            number: doc.mark_count + 1,
            words: shown,
            seconds,
            simulated,
            pens,
        }
    }

    pub fn fits(&self, find: &str) -> bool {
        let all = format!("{} {} {} {}", self.when, self.project, self.number, self.words.join(" ")).to_lowercase();
        find.to_lowercase().split_whitespace().all(|w| all.contains(w))
    }
}

fn file() -> PathBuf {
    config_dir().join("history.jsonl")
}

pub fn add(r: &Record) -> Result<()> {
    let bad = |e: &dyn std::fmt::Display| Error(format!("The history could not be written: {e}"));
    let path = file();
    std::fs::create_dir_all(config_dir()).map_err(|e| bad(&e))?;
    if std::fs::metadata(&path).is_ok_and(|m| m.len() > LARGEST) {
        let text = std::fs::read_to_string(&path).map_err(|e| bad(&e))?;
        let lines: Vec<&str> = text.lines().collect();
        write_safely(&path, &(lines[lines.len() / 2..].join("\n") + "\n"))?;
    }
    let line = serde_json::to_string(r).map_err(|e| bad(&e))? + "\n";
    let mut f = std::fs::OpenOptions::new().create(true).append(true).open(&path).map_err(|e| bad(&e))?;
    f.write_all(line.as_bytes()).map_err(|e| bad(&e))
}

/// All marks, the newest first. A damaged line (after a power cut) is left out.
pub fn load() -> Vec<Record> {
    let bytes = std::fs::read(file()).unwrap_or_default();
    let mut all: Vec<Record> = String::from_utf8_lossy(&bytes).lines().filter_map(|l| serde_json::from_str(l).ok()).collect();
    all.reverse();
    all
}

/// A table for Excel and other programs.
pub fn csv(all: &[Record]) -> String {
    let cell = |s: &str| {
        // a cell that starts like a formula would be run by a spreadsheet
        let s = if s.starts_with(['=', '+', '-', '@']) { format!("'{s}") } else { s.to_owned() };
        format!("\"{}\"", s.replace('"', "\"\""))
    };
    // the mark at the start tells Excel that Arabic letters are UTF-8
    let mut out = String::from("\u{feff}Date,Project,Number,Words,Seconds,Simulator,Pens\r\n");
    for r in all {
        let pens: Vec<String> = r.pens.iter().map(|(i, p)| format!("{i}: {} mm/s {} % {} kHz x{}", p.speed, p.power, p.frequency, p.loop_count)).collect();
        let _ = write!(
            out,
            "{},{},{},{},{:.1},{},{}\r\n",
            cell(&r.when), cell(&r.project), r.number, cell(&r.words.join(" | ")), r.seconds, if r.simulated { "yes" } else { "no" }, cell(&pens.join("; "))
        );
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::text::TextParams;

    #[test]
    fn a_mark_is_described_as_it_was() {
        let mut doc = Document { mark_count: 4, path: Some("/work/ring.gfm".into()), ..Default::default() };
        let text = |t: &str| Entity::new(Kind::Text(TextParams { text: t.into(), ..Default::default() }), "Text", 2);
        doc.entities = vec![text("SN-{serial}"), text("always the same")];
        doc.pens[2].speed = 321.0;
        let r = Record::new(&doc, None, 1.5, false);
        assert_eq!((r.number, r.project.as_str(), r.words.len()), (5, "ring.gfm", 1));
        assert!(r.words[0].starts_with("SN-") && !r.words[0].contains('{'), "{:?}", r.words);
        assert_eq!(r.pens.keys().copied().collect::<Vec<_>>(), [2]);
        assert!(r.fits("RING sn-") && !r.fits("other"));
        let again: Record = serde_json::from_str(&serde_json::to_string(&r).unwrap()).unwrap();
        assert_eq!(again, r);
        let table = csv(&[Record { project: "=1+1".into(), ..r }]);
        assert!(table.contains("\"'=1+1\"") && table.contains("321 mm/s"), "{table}");
    }
}
