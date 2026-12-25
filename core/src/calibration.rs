//! Lens calibration: mark a square of a known size, measure it, and correct field size and scale.

use crate::document::Document;
use crate::entity::{Entity, Kind, PathParams, RectParams};
use crate::geometry::{Matrix, Poly};
use crate::laser::settings::DeviceSettings;
use crate::pens::Pen;
use crate::text::TextParams;
use crate::{Result, err, strokefont};
use std::sync::Arc;

/// A square that fits well inside the lens: about 70 % of it, in steps of 10 mm (5 mm for a small lens).
pub fn suggested_size(lens: f64) -> f64 {
    let a = lens.max(10.0) * 0.7;
    let step = if a >= 40.0 { 10.0 } else { 5.0 };
    ((a / step).round_ties_even() * step).max(step)
}

#[derive(Debug, Clone, PartialEq)]
pub struct Correction {
    pub field_size: f64,
    pub scale_x: f64,
    pub scale_y: f64,
    /// How much too large the square was, in percent.
    pub error_x: f64,
    pub error_y: f64,
    /// Width and height differ a lot: perhaps something else was measured.
    pub uneven: bool,
}

/// `s` are the settings the square of `size` mm was marked with.
pub fn correct(s: &DeviceSettings, size: f64, width: f64, height: f64) -> Result<Correction> {
    if !(size > 0.0 && width > 0.0 && height > 0.0) {
        return err("Type the width and the height you measured, in mm");
    }
    let (x, y) = (width / size, height / size);
    if ![x, y].iter().all(|r| (0.33..3.0).contains(r)) {
        return err(format!("This is very different from {size} mm. Measure the outside of the square again, in millimetres"));
    }
    let middle = (width + height) / 2.0;
    let round = |v: f64, n: f64| (v * n).round() / n;
    let field_size = round(s.field_size * middle / size, 1000.0);
    if !(10.0..=2000.0).contains(&field_size) {
        return err(format!("The new field size would be {field_size} mm, and that cannot be right. Measure again"));
    }
    Ok(Correction {
        field_size,
        scale_x: round(s.scale_x * middle / width, 10_000.0),
        scale_y: round(s.scale_y * middle / height, 10_000.0),
        error_x: (x - 1.0) * 100.0,
        error_y: (y - 1.0) * 100.0,
        uneven: (x - y).abs() / x.max(y) > 0.15,
    })
}

/// The square with a cross, arrows that show which way is X and Y, and a tick every 10 mm.
pub fn test_square(size: f64, pens: &[Pen], pen: usize) -> Document {
    let mut doc = Document { pens: pens.to_vec(), ..Default::default() };
    let h = size / 2.0;
    let lines = |l: Vec<Poly>, name: &str| Entity::new(Kind::Path(PathParams { polylines: Arc::new(l) }), name, pen);
    doc.entities.push(Entity::new(Kind::Rect(RectParams { x: -h, y: -h, w: size, h: size, corner_radius: 0.0 }), "Test square", pen));
    let c = (size * 0.08).min(5.0);
    doc.entities.push(lines(vec![vec![[-c, 0.0], [c, 0.0]], vec![[0.0, -c], [0.0, c]]], "Cross"));
    let (long, tip, o) = (size * 0.28, (size * 0.025).max(0.8), -h + size * 0.14);
    let end = o + long;
    doc.entities.push(lines(vec![
        vec![[o, o], [end, o]],
        vec![[end - tip, o + tip * 0.6], [end, o], [end - tip, o - tip * 0.6]],
        vec![[o, o], [o, end]],
        vec![[o - tip * 0.6, end - tip], [o, end], [o + tip * 0.6, end - tip]],
    ], "Arrows"));
    let high = (size * 0.05).max(1.5);
    for (t, x, y) in [("X", end + tip, o - high / 2.0), ("Y", o - high * 0.35, end + tip)] {
        let p = TextParams { text: t.into(), font: strokefont::NAME.into(), height: high, ..Default::default() };
        let mut e = Entity::new(Kind::Text(p), t, pen);
        e.apply_transform(Matrix::translate(x, y));
        doc.entities.push(e);
    }
    let t = (size * 0.03).min(2.0);
    let ticks: Vec<Poly> = (1..).map(|k| f64::from(k) * 10.0).take_while(|k| *k < size - 1e-6)
        .flat_map(|k| [vec![[k - h, -h], [k - h, t - h]], vec![[-h, k - h], [t - h, k - h]]]).collect();
    if !ticks.is_empty() {
        doc.entities.push(lines(ticks, "Ticks"));
    }
    doc
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::laser::compiler::Mapping;

    #[test]
    fn the_corrected_square_has_the_right_size() {
        // a machine whose real field is 118 x 121 mm at 100 % while 110 mm is set
        let real = |s: &DeviceSettings, mm: f64| {
            let m = Mapping::new(s, false);
            let (a, b) = (m.get([-mm / 2.0, -mm / 2.0]).unwrap(), m.get([mm / 2.0, mm / 2.0]).unwrap());
            [f64::from(b[0] - a[0]) / 65535.0 * 118.0, f64::from(b[1] - a[1]) / 65535.0 * 121.0]
        };
        let mut s = DeviceSettings::default();
        let [w, h] = real(&s, 80.0);
        let c = correct(&s, 80.0, w, h).unwrap();
        (s.field_size, s.scale_x, s.scale_y) = (c.field_size, c.scale_x, c.scale_y);
        for v in real(&s, 80.0) {
            assert!((v - 80.0).abs() < 0.01, "{v}");
        }
    }

    #[test]
    fn wrong_numbers_are_refused() {
        let s = DeviceSettings::default();
        assert!(correct(&s, 80.0, 8.0, 8.0).is_err()); // measured in cm
        assert!(correct(&s, 80.0, 0.0, 80.0).is_err());
        assert!(correct(&s, 80.0, 60.0, 80.0).unwrap().uneven);
        assert_eq!((suggested_size(110.0), suggested_size(175.0), suggested_size(50.0)), (80.0, 120.0, 35.0));
        assert!(!test_square(80.0, &Document::default().pens, 0).entities.is_empty());
    }
}
