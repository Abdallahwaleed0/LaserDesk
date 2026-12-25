//! A fixture that holds several tags, so they are marked in one run.

use crate::document::write_safely;
use crate::entity::{Context, Entity, GroupParams, Kind, params};
use crate::geometry::{Bounds, Matrix, Pt};
use crate::laser::settings::config_dir;
use crate::templates::file_name;
use crate::{Error, Result, err};
use std::path::{Path, PathBuf};

params!(Jig {
    #[serde(deserialize_with = "crate::entity::lenient_u32")] cols: u32 = 3,
    #[serde(deserialize_with = "crate::entity::lenient_u32")] rows: u32 = 2,
    /// mm between the centres of two neighbours
    pitch_x: f64 = 32.0,
    pitch_y: f64 = 22.0,
    /// centre of the fixture in the field
    offset_x: f64 = 0.0,
    offset_y: f64 = 0.0,
    slot_w: f64 = 28.0,
    slot_h: f64 = 18.0,
    /// draw the slots on the field
    show: bool = false,
    /// rows = left to right, then down; cols = top to bottom, then right
    order: String = "rows".into(),
    name: String = String::new(),
});

impl Jig {
    /// Centres of the slots in the order they are filled.
    pub fn slots(&self) -> Vec<Pt> {
        let (cols, rows) = (self.cols.clamp(1, 100), self.rows.clamp(1, 100));
        let at = |c: u32, r: u32| {
            [
                self.offset_x + (f64::from(c) - f64::from(cols - 1) / 2.0) * self.pitch_x,
                self.offset_y - (f64::from(r) - f64::from(rows - 1) / 2.0) * self.pitch_y,
            ]
        };
        let n = cols * rows;
        (0..n).map(|i| if self.order == "cols" { at(i / rows, i % rows) } else { at(i % cols, i / cols) }).collect()
    }

    fn read(path: &Path) -> Result<Self> {
        let text = std::fs::read_to_string(path).map_err(|e| Error(format!("The jig layout could not be read: {e}")))?;
        serde_json::from_str(&text).map_err(|e| Error(format!("The jig layout {} is damaged: {e}", path.display())))
    }

    fn write(&self, path: &Path) -> Result<()> {
        if let Some(d) = path.parent() {
            std::fs::create_dir_all(d).map_err(|e| Error(e.to_string()))?;
        }
        write_safely(path, &serde_json::to_string_pretty(self).map_err(|e| Error(e.to_string()))?)
    }

    /// The layout used last.
    pub fn load() -> Result<Self> {
        let path = config_dir().join("jig.json");
        if path.exists() { Self::read(&path) } else { Ok(Self::default()) }
    }

    pub fn save(&self) -> Result<()> {
        self.write(&config_dir().join("jig.json"))
    }

    /// Keep this layout under a name; returns the name as it was stored.
    pub fn save_as(&mut self, name: &str) -> Result<()> {
        let name = file_name(name)?;
        self.name.clone_from(&name);
        self.write(&layout(&name))
    }

    pub fn load_named(name: &str) -> Result<Self> {
        let mut j = Self::read(&layout(name))?;
        j.name = name.into();
        Ok(j)
    }

    pub fn delete_named(name: &str) -> Result<()> {
        std::fs::remove_file(layout(name)).map_err(|e| Error(format!("The jig layout could not be deleted: {e}")))
    }

    pub fn names() -> Vec<String> {
        crate::templates::files(&config_dir().join("jigs"), "json")
    }

    /// Put each job in the next slot, as a group.
    pub fn place(&self, jobs: Vec<(String, Vec<Entity>)>, ctx: &Context) -> Result<Vec<Entity>> {
        let slots = self.slots();
        if jobs.len() > slots.len() {
            return err(format!("There are {} tags, but the jig has only {} slots", jobs.len(), slots.len()));
        }
        jobs.into_iter().zip(slots).enumerate().map(|(k, ((title, inside), slot))| {
            let mut b = None;
            for e in &inside {
                b = Bounds::union(b, e.bounds(ctx)?);
            }
            let pen = inside.first().map_or(0, |e| e.pen);
            let mut e = Entity::new(Kind::Group(GroupParams { children: inside, hatch_as_one: false }), format!("Slot {}: {title}", k + 1), pen);
            if let Some(b) = b {
                let [x, y] = b.center();
                e.apply_transform(Matrix::translate(slot[0] - x, slot[1] - y));
            }
            Ok(e)
        }).collect()
    }
}

fn layout(name: &str) -> PathBuf {
    config_dir().join("jigs").join(format!("{name}.json"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::entity::RectParams;

    #[test]
    fn slots_start_at_the_top_left() {
        let mut j = Jig { cols: 2, rows: 2, pitch_x: 10.0, pitch_y: 6.0, ..Default::default() };
        assert_eq!(j.slots(), [[-5.0, 3.0], [5.0, 3.0], [-5.0, -3.0], [5.0, -3.0]]);
        j.order = "cols".into();
        assert_eq!(j.slots()[1], [-5.0, -3.0]);
    }

    #[test]
    fn tags_are_centred_in_their_slots() {
        let j = Jig { cols: 2, rows: 1, pitch_x: 10.0, ..Default::default() };
        let r = || vec![Entity::new(Kind::Rect(RectParams { x: 50.0, ..Default::default() }), "R", 0)];
        let ctx = Context::default();
        let out = j.place(vec![("a".into(), r()), ("b".into(), r())], &ctx).unwrap();
        assert_eq!(out[1].bounds(&ctx).unwrap().unwrap().center(), [5.0, 0.0]);
        assert!(j.place(vec![("a".into(), r()), ("b".into(), r()), ("c".into(), r())], &ctx).is_err());
    }
}
