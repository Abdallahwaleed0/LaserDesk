//! Marking parameter sets ("pens"). A project has 256 of them, as in EZCAD.

use serde::{Deserialize, Serialize};

pub const NUM_PENS: usize = 256;

const COLORS: [&str; 16] = [
    "#111827", "#2563eb", "#dc2626", "#16a34a", "#f97316", "#7c3aed", "#0d9488", "#a16207",
    "#b45309", "#db2777", "#0f766e", "#4f46e5", "#65a30d", "#e11d48", "#0891b2", "#6b7280",
];

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Pen {
    pub name: String,
    pub color: String,
    /// Objects drawn with a disabled pen are not marked.
    pub enabled: bool,
    #[serde(deserialize_with = "crate::entity::lenient_u32")]
    pub loop_count: u32,
    /// mm/s
    pub speed: f64,
    /// percent
    pub power: f64,
    /// kHz
    pub frequency: f64,
    /// ns, for MOPA lasers; 0 = do not send
    pub pulse_width: f64,
    // Delays in microseconds
    pub laser_on_delay: f64,
    pub laser_off_delay: f64,
    pub end_delay: f64,
    pub polygon_delay: f64,
    /// mm/s
    pub jump_speed: f64,
    pub jump_delay_min: f64,
    pub jump_delay_max: f64,
    /// mm; longer jumps use `jump_delay_max`
    pub jump_distance_limit: f64,
    pub wobble: bool,
    pub wobble_diameter: f64,
    pub wobble_spacing: f64,
    /// ms the laser stays on for a single dot
    pub point_time: f64,
}

impl Default for Pen {
    fn default() -> Self {
        Self {
            name: String::new(),
            color: "#000000".into(),
            enabled: true,
            loop_count: 1,
            speed: 500.0,
            power: 50.0,
            frequency: 30.0,
            pulse_width: 0.0,
            laser_on_delay: 100.0,
            laser_off_delay: 100.0,
            end_delay: 300.0,
            polygon_delay: 100.0,
            jump_speed: 4000.0,
            jump_delay_min: 100.0,
            jump_delay_max: 400.0,
            jump_distance_limit: 10.0,
            wobble: false,
            wobble_diameter: 0.3,
            wobble_spacing: 0.05,
            point_time: 0.1,
        }
    }
}

impl Pen {
    pub fn numbered(i: usize) -> Self {
        Self {
            name: format!("Pen {i}"),
            color: default_color(i),
            ..Self::default()
        }
    }

    pub fn rgb(&self) -> [u8; 3] {
        let v = u32::from_str_radix(self.color.trim_start_matches('#'), 16).unwrap_or(0);
        [(v >> 16) as u8, (v >> 8) as u8, v as u8]
    }
}

/// One pen in a file of its own (.gfpen), to carry settings to another project or PC.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PenFile {
    pub name: String,
    pub material: String,
    pub pen: Pen,
}

impl PenFile {
    pub fn save(pen: &Pen, path: &std::path::Path) -> crate::Result<()> {
        let file = Self { name: pen.name.clone(), material: String::new(), pen: pen.clone() };
        let text = serde_json::to_string_pretty(&file).map_err(|e| crate::Error(format!("The pen could not be saved: {e}")))?;
        crate::document::write_safely(path, &text)
    }

    /// The pen of a file; `keep` gives the colour when the file has none.
    pub fn load(path: &std::path::Path, keep: &Pen) -> crate::Result<Pen> {
        let bad = |e: &dyn std::fmt::Display| crate::Error(format!("This pen file could not be read: {e}"));
        let text = std::fs::read_to_string(path).map_err(|e| bad(&e))?;
        let raw: serde_json::Value = serde_json::from_str(&text).map_err(|e| bad(&e))?;
        if raw.get("pen").is_none_or(|p| !p.is_object()) {
            return Err(bad(&"there is no pen in it"));
        }
        let file: Self = serde_json::from_value(raw.clone()).map_err(|e| bad(&e))?;
        let mut pen = file.pen;
        if raw["pen"].get("color").and_then(|c| c.as_str()).is_none_or(str::is_empty) {
            pen.color.clone_from(&keep.color);
        }
        if pen.name.is_empty() {
            pen.name = if file.name.is_empty() { keep.name.clone() } else { file.name };
        }
        Ok(pen)
    }
}

fn default_color(i: usize) -> String {
    if let Some(c) = COLORS.get(i) {
        return (*c).into();
    }
    // spread the remaining pens around the colour wheel
    let h = ((i * 47) % 360) as f64 / 60.0;
    let (v, s) = (0.85, 0.75);
    let f = h - h.floor();
    let (p, q, t) = (v * (1.0 - s), v * (1.0 - s * f), v * (1.0 - s * (1.0 - f)));
    let c = match h as u32 {
        0 => [v, t, p],
        1 => [q, v, p],
        2 => [p, v, t],
        3 => [p, q, v],
        4 => [t, p, v],
        _ => [v, p, q],
    }
    .map(|c| (c * 255.0) as u8);
    format!("#{:02x}{:02x}{:02x}", c[0], c[1], c[2])
}

pub fn default_pens() -> Vec<Pen> {
    (0..NUM_PENS).map(Pen::numbered).collect()
}
