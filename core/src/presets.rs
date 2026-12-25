//! Material presets (starting parameters) and the material test grid.
//!
//! The built-in values are typical starting points for a 20-30 W fibre laser (Q-switched unless the name says MOPA).
//! Every machine, lens and focus is different: mark a test grid on a scrap piece, then save the best square as a preset.

use crate::document::Document;
use crate::entity::{Context, Entity, GroupParams, Kind, RectParams};
use crate::geometry::{Bounds, Matrix};
use crate::hatch::HatchSet;
use crate::laser::settings::config_dir;
use crate::pens::Pen;
use crate::text::{Align, TextParams};
use crate::{Error, Result, err};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

/// The pen values a preset may carry.
const PEN_KEYS: [&str; 13] = [
    "loop_count", "speed", "power", "frequency", "pulse_width", "laser_on_delay", "laser_off_delay", "end_delay",
    "polygon_delay", "jump_speed", "wobble", "wobble_diameter", "wobble_spacing",
];

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Preset {
    pub name: String,
    pub material: String,
    pub note: String,
    /// some of the values of a pen
    pub pen: Map<String, Value>,
    /// spacing, angle, cross, auto_rotate; empty = no fill
    pub hatch: Map<String, Value>,
    #[serde(skip)]
    pub builtin: bool,
}

/// Short form of a number, as `%g` writes it.
fn g(v: f64) -> String {
    let s = format!("{v:.6}");
    s.trim_end_matches('0').trim_end_matches('.').to_owned()
}

impl Preset {
    pub fn from_pen(name: &str, material: &str, pen: &Pen, hatch: Option<&HatchSet>) -> Self {
        let all = serde_json::to_value(pen).unwrap_or_default();
        let keep = |k: &&str| all.get(*k).map(|v| ((*k).to_owned(), v.clone()));
        let hatch = hatch.map(|h| json!({"spacing": h.spacing, "angle": h.angle, "cross": h.cross, "auto_rotate": h.auto_rotate}));
        Self {
            name: name.into(),
            material: material.into(),
            pen: PEN_KEYS.iter().filter_map(keep).collect(),
            hatch: hatch.and_then(|h| h.as_object().cloned()).unwrap_or_default(),
            ..Default::default()
        }
    }

    /// Name and colour of the pen stay.
    pub fn apply_to(&self, pen: &mut Pen) {
        let Ok(Value::Object(mut all)) = serde_json::to_value(&*pen) else { return };
        for (k, v) in self.pen.iter().filter(|(k, _)| PEN_KEYS.contains(&k.as_str())) {
            // a value of the wrong kind in a file someone edited by hand is left out
            let mut one = all.clone();
            one.insert(k.clone(), v.clone());
            if serde_json::from_value::<Pen>(Value::Object(one.clone())).is_ok() {
                all = one;
            }
        }
        if let Ok(p) = serde_json::from_value(Value::Object(all)) {
            *pen = p;
        }
    }

    /// The fill of this preset, if it has one.
    pub fn hatch_set(&self) -> Option<HatchSet> {
        if self.hatch.is_empty() {
            return None;
        }
        let n = |k: &str, d: f64| self.hatch.get(k).and_then(Value::as_f64).unwrap_or(d);
        Some(HatchSet {
            spacing: n("spacing", 0.05),
            angle: n("angle", 0.0),
            cross: self.hatch.get("cross").and_then(Value::as_bool).unwrap_or(false),
            auto_rotate: n("auto_rotate", 0.0),
            ..Default::default()
        })
    }

    pub fn summary(&self) -> String {
        let n = |k: &str| self.pen.get(k).and_then(Value::as_f64).unwrap_or(0.0);
        let mut s = format!("{} mm/s · {}% · {} kHz", g(n("speed")), g(n("power")), g(n("frequency")));
        if n("pulse_width") != 0.0 {
            s += &format!(" · {} ns", g(n("pulse_width")));
        }
        if n("loop_count") > 1.0 {
            s += &format!(" · ×{}", g(n("loop_count")));
        }
        if let Some(h) = self.hatch_set() {
            s += &format!(" · hatch {} mm", g(h.spacing));
            if h.cross {
                s += " cross";
            }
            if h.auto_rotate != 0.0 {
                s += &format!(" rotate {}°", g(h.auto_rotate));
            }
        }
        s
    }
}

#[allow(clippy::too_many_arguments)]
fn p(name: &str, material: &str, note: &str, speed: f64, power: f64, freq: f64, pulse: f64, loops: u32, hatch: Value) -> Preset {
    let pen = json!({"speed": speed, "power": power, "frequency": freq, "pulse_width": pulse, "loop_count": loops});
    Preset {
        name: name.into(),
        material: material.into(),
        note: note.into(),
        pen: pen.as_object().cloned().unwrap_or_default(),
        hatch: hatch.as_object().cloned().unwrap_or_default(),
        builtin: true,
    }
}

pub fn builtin() -> Vec<Preset> {
    vec![
        p("Stainless steel – black (MOPA)", "Stainless steel",
          "MOPA sources only. Short pulses + high frequency + very fine hatch anneal the surface black.",
          300.0, 80.0, 500.0, 4.0, 1, json!({"spacing": 0.01, "angle": 0})),
        p("Stainless steel – dark annealing", "Stainless steel",
          "Q-switched. Slow and fine for a dark, smooth mark without removing material.",
          200.0, 45.0, 80.0, 0.0, 1, json!({"spacing": 0.015, "angle": 0})),
        p("Steel – deep engraving", "Stainless steel",
          "Many passes, hatch turns 37° every pass for an even floor. Check depth every few loops.",
          1000.0, 100.0, 30.0, 0.0, 10, json!({"spacing": 0.025, "angle": 0, "auto_rotate": 37})),
        p("Steel – light grey (fast)", "Steel",
          "Quick readable mark for serial numbers on steel tags.",
          1500.0, 70.0, 30.0, 0.0, 1, json!({"spacing": 0.04, "angle": 45})),
        p("Aluminium – bright white", "Aluminium",
          "Bare aluminium; gives a bright frosted mark.",
          1200.0, 75.0, 40.0, 0.0, 1, json!({"spacing": 0.03, "angle": 0})),
        p("Anodized aluminium – white", "Anodized aluminium",
          "Removes the dye layer only. Too much power turns the mark grey.",
          2000.0, 35.0, 30.0, 0.0, 1, json!({"spacing": 0.05, "angle": 0})),
        p("Brass / copper – mark", "Brass / copper",
          "Reflective metals need more energy: two passes at high power.",
          400.0, 90.0, 25.0, 0.0, 2, json!({"spacing": 0.02, "angle": 0, "cross": true})),
        p("Titanium – dark", "Titanium",
          "Slow, fine hatch for a dark oxide mark.",
          500.0, 40.0, 60.0, 0.0, 1, json!({"spacing": 0.02, "angle": 0})),
        p("Paint / powder coat removal", "Painted metal",
          "Burns away the coating to show bare metal.",
          1500.0, 60.0, 40.0, 0.0, 1, json!({"spacing": 0.05, "angle": 45})),
        p("Plastic (ABS / PC) – dark", "Plastic",
          "Low power; plastics melt easily. Not for PVC (toxic fumes).",
          1500.0, 20.0, 30.0, 0.0, 1, json!({"spacing": 0.05, "angle": 0})),
        p("Single-line text – steel", "Steel",
          "For serial numbers in a single-line font: one fast pass, no fill.",
          600.0, 80.0, 30.0, 0.0, 1, Value::Null),
    ]
}

fn user_file() -> std::path::PathBuf {
    config_dir().join("presets.json")
}

/// The user's own presets; none when the file is missing or damaged.
pub fn user() -> Vec<Preset> {
    std::fs::read_to_string(user_file()).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
}

fn write(items: &[Preset]) -> Result<()> {
    let bad = |e: &dyn std::fmt::Display| Error(format!("The presets could not be saved: {e}"));
    let text = serde_json::to_string_pretty(items).map_err(|e| bad(&e))?;
    std::fs::create_dir_all(config_dir()).map_err(|e| bad(&e))?;
    std::fs::write(user_file(), text).map_err(|e| bad(&e))
}

/// Keep a preset; one of the user's with the same name is replaced.
pub fn save(preset: Preset) -> Result<()> {
    if preset.name.trim().is_empty() {
        return err("Give the preset a name");
    }
    if builtin().iter().any(|b| b.name == preset.name) {
        return err("A built-in preset has this name. Choose another name");
    }
    let mut items: Vec<Preset> = user().into_iter().filter(|x| x.name != preset.name).collect();
    items.push(preset);
    items.sort_by_key(|x| (x.material.to_lowercase(), x.name.to_lowercase()));
    write(&items)
}

pub fn delete(name: &str) -> Result<()> {
    write(&user().into_iter().filter(|x| x.name != name).collect::<Vec<_>>())
}

/// The user's presets first, then the built-in ones.
pub fn all() -> Vec<Preset> {
    let mut out = user();
    out.extend(builtin());
    out
}

// ---------------------------------------------------------------- test grid

/// Squares marked with rising power (columns) and speed (rows), to find good values for a material.
#[derive(Debug, Clone, PartialEq)]
pub struct TestGrid {
    pub power_from: f64,
    pub power_to: f64,
    pub columns: u32,
    pub speed_from: f64,
    pub speed_to: f64,
    pub rows: u32,
    pub frequency: f64,
    pub pulse_width: f64,
    /// mm
    pub cell: f64,
    /// mm
    pub gap: f64,
    pub hatch_spacing: f64,
    pub hatch_angle: f64,
    pub first_pen: usize,
    pub labels: bool,
    pub label_height: f64,
    pub label_pen: usize,
}

impl Default for TestGrid {
    fn default() -> Self {
        Self {
            power_from: 30.0,
            power_to: 100.0,
            columns: 6,
            speed_from: 300.0,
            speed_to: 1800.0,
            rows: 6,
            frequency: 30.0,
            pulse_width: 0.0,
            cell: 5.0,
            gap: 2.0,
            hatch_spacing: 0.03,
            hatch_angle: 0.0,
            first_pen: 100,
            labels: true,
            label_height: 1.5,
            label_pen: 99,
        }
    }
}

fn steps(a: f64, b: f64, n: u32) -> Vec<f64> {
    if n <= 1 {
        return vec![a];
    }
    (0..n).map(|i| a + (b - a) * f64::from(i) / f64::from(n - 1)).collect()
}

fn tenth(v: f64) -> String {
    g((v * 10.0).round() / 10.0)
}

impl TestGrid {
    /// (powers, speeds)
    pub fn values(&self) -> (Vec<f64>, Vec<f64>) {
        (steps(self.power_from, self.power_to, self.columns), steps(self.speed_from, self.speed_to, self.rows))
    }

    /// Add the grid to the project, centred on the field. It sets one pen per square. Returns the id of the group.
    pub fn build(&self, doc: &mut Document) -> Result<String> {
        let (powers, speeds) = self.values();
        let n = powers.len() * speeds.len();
        if self.first_pen + n > doc.pens.len() {
            return err(format!("Too many squares: {n} squares starting at pen {} go past pen 255", self.first_pen));
        }
        if self.labels && (self.first_pen..self.first_pen + n).contains(&self.label_pen) {
            return err("The pen of the labels is one of the pens of the squares");
        }
        if self.labels && self.label_pen >= doc.pens.len() {
            return err("The pen of the labels must be 0 to 255");
        }
        if self.cell <= 0.0 || self.hatch_spacing <= 0.0 {
            return err("The square size and the line spacing must be above zero");
        }
        let mut children = Vec::new();
        let step = self.cell + self.gap;
        for (r, &speed) in speeds.iter().enumerate() {
            for (c, &power) in powers.iter().enumerate() {
                let at = self.first_pen + r * powers.len() + c;
                let pen = &mut doc.pens[at];
                pen.name = format!("Test P{} S{}", tenth(power), g(speed.round()));
                (pen.speed, pen.power, pen.frequency, pen.pulse_width) = (speed, power, self.frequency, self.pulse_width);
                pen.loop_count = 1;
                pen.enabled = true;
                let rect = RectParams {
                    x: c as f64 * step,
                    y: -(r as f64) * step - self.cell,
                    w: self.cell,
                    h: self.cell,
                    corner_radius: 0.0,
                };
                let mut e = Entity::new(Kind::Rect(rect), format!("P{}% S{}", tenth(power), g(speed.round())), at);
                e.hatch.enabled = true;
                e.hatch.mark_outline = false;
                e.hatch.sets = vec![HatchSet {
                    spacing: self.hatch_spacing,
                    angle: self.hatch_angle,
                    ..Default::default()
                }];
                children.push(e);
            }
        }
        if self.labels {
            let pen = &mut doc.pens[self.label_pen];
            pen.name = "Test labels".into();
            (pen.speed, pen.power, pen.frequency, pen.pulse_width, pen.loop_count) = (800.0, 60.0, 30.0, 0.0, 1);
            let h = self.label_height;
            let mut label = |text: String, name: &str, align: Align, x: f64, y: f64| {
                let text = TextParams {
                    text,
                    font: crate::strokefont::NAME.into(),
                    height: h,
                    align,
                    ..Default::default()
                };
                let mut e = Entity::new(Kind::Text(text), name, self.label_pen);
                e.apply_transform(Matrix::translate(x, y));
                children.push(e);
            };
            for (c, &power) in powers.iter().enumerate() {
                label(tenth(power), "Power label", Align::Center, c as f64 * step + self.cell / 2.0, h * 0.6);
            }
            for (r, &speed) in speeds.iter().enumerate() {
                label(g(speed.round()), "Speed label", Align::Right, -h * 0.8, -(r as f64) * step - self.cell / 2.0 - h / 2.0);
            }
            label(format!("POWER %  >    SPEED mm/s  v    {} kHz", g(self.frequency)), "Title", Align::Left, 0.0, h * 2.6);
        }
        let ctx = Context::default();
        let mut all = None;
        for c in &children {
            all = Bounds::union(all, c.bounds(&ctx)?);
        }
        let mut group = Entity::new(Kind::Group(GroupParams { children, hatch_as_one: false }), "Material test grid", self.first_pen);
        if let Some(b) = all {
            let [x, y] = b.center();
            group.apply_transform(Matrix::translate(-x, -y));
        }
        let id = group.id.clone();
        doc.entities.push(group);
        Ok(id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_preset_changes_only_its_own_values() {
        let mut pen = Pen::numbered(3);
        pen.jump_speed = 1234.0;
        let b = builtin();
        b[2].apply_to(&mut pen);
        assert_eq!((pen.speed, pen.power, pen.frequency, pen.loop_count), (1000.0, 100.0, 30.0, 10));
        assert_eq!((pen.name.as_str(), pen.jump_speed), ("Pen 3", 1234.0));
        assert_eq!(b[2].summary(), "1000 mm/s · 100% · 30 kHz · ×10 · hatch 0.025 mm rotate 37°");
        assert_eq!(b[0].summary(), "300 mm/s · 80% · 500 kHz · 4 ns · hatch 0.01 mm");
        assert!(b[10].hatch_set().is_none());
        assert!(b[6].hatch_set().unwrap().cross);
    }

    #[test]
    fn a_saved_pen_comes_back() {
        let mut pen = Pen::default();
        (pen.speed, pen.wobble, pen.loop_count) = (777.0, true, 4);
        let p = Preset::from_pen("Mine", "Steel", &pen, Some(&HatchSet { spacing: 0.02, ..Default::default() }));
        let text = serde_json::to_string(&[p]).unwrap();
        let back: Vec<Preset> = serde_json::from_str(&text).unwrap();
        let mut other = Pen::default();
        back[0].apply_to(&mut other);
        assert_eq!((other.speed, other.wobble, other.loop_count), (777.0, true, 4));
        assert_eq!(back[0].hatch_set().unwrap().spacing, 0.02);
        // a damaged value is left out, the others still count
        let odd: Preset = serde_json::from_str(r#"{"name":"x","pen":{"speed":"fast","power":12,"color":"red"}}"#).unwrap();
        let mut pen = Pen::default();
        odd.apply_to(&mut pen);
        assert_eq!((pen.speed, pen.power, pen.color.as_str()), (500.0, 12.0, "#000000"));
    }

    #[test]
    fn the_grid_checks_its_pens() {
        let mut doc = Document::default();
        let grid = TestGrid { first_pen: 230, ..Default::default() };
        assert!(grid.build(&mut doc).is_err());
        let grid = TestGrid { label_pen: 110, ..Default::default() };
        assert!(grid.build(&mut doc).is_err());
        assert!(doc.entities.is_empty());
        let id = TestGrid::default().build(&mut doc).unwrap();
        let b = doc.find(&id).unwrap().bounds(&doc.context()).unwrap().unwrap();
        assert!(b.center()[0].abs() < 1e-9 && b.center()[1].abs() < 1e-9);
        assert_eq!((doc.pens[100].power, doc.pens[100].speed), (30.0, 300.0));
        assert_eq!((doc.pens[135].power, doc.pens[135].speed), (100.0, 1800.0));
        assert_eq!(doc.pens[107].name, "Test P44 S600");
    }
}
