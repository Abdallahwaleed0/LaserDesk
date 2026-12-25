//! Camera positioning: the picture of a USB camera is laid under the design, so the design can be
//! put on the real part. Four points that are known both in the picture and on the field tie the two
//! together, also when the camera looks at the field from the side.
use crate::geometry::Pt;
use crate::laser::settings::config_dir;
use crate::{Error, Result};
use serde::{Deserialize, Serialize};

/// A projective map `(x, y) -> (x', y')`, row by row.
pub type Map = [f64; 9];

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct CameraSetup {
    /// Number of the camera, as Windows lists it.
    pub camera: u32,
    /// The four corners of the test square in the picture, as shares of its width and height
    /// (0, 0 is the top left), in the order top left, top right, bottom right, bottom left.
    pub corners: Option<[Pt; 4]>,
    /// Side of the test square (mm). It is marked around the centre of the field.
    pub square: f64,
    /// How strongly the picture shows, 0 to 100 %.
    pub strength: f64,
}

impl Default for CameraSetup {
    fn default() -> Self {
        Self { camera: 0, corners: None, square: 50.0, strength: 70.0 }
    }
}

impl CameraSetup {
    fn file() -> std::path::PathBuf {
        config_dir().join("camera.json")
    }

    pub fn load() -> Self {
        std::fs::read_to_string(Self::file()).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
    }

    pub fn save(&self) -> Result<()> {
        let text = serde_json::to_string_pretty(self).map_err(|e| Error(e.to_string()))?;
        std::fs::create_dir_all(config_dir()).and_then(|()| std::fs::write(Self::file(), text)).map_err(|e| Error(format!("The camera setup could not be saved: {e}")))
    }

    /// The corners of the test square on the field (mm, Y up), in the order of `corners`.
    pub fn square_on_field(&self) -> [Pt; 4] {
        let h = self.square / 2.0;
        [[-h, h], [h, h], [h, -h], [-h, -h]]
    }

    /// From a place on the field (mm) to a place in the picture (shares of width and height).
    pub fn field_to_picture(&self) -> Option<Map> {
        map_between(self.square_on_field(), self.corners?)
    }
}

/// The projective map that takes the four `from` points to the four `to` points.
pub fn map_between(from: [Pt; 4], to: [Pt; 4]) -> Option<Map> {
    // eight equations for the eight unknowns h0..h7 (h8 = 1)
    let mut m = [[0.0f64; 9]; 8];
    for i in 0..4 {
        let ([x, y], [u, v]) = (from[i], to[i]);
        m[2 * i] = [x, y, 1.0, 0.0, 0.0, 0.0, -u * x, -u * y, u];
        m[2 * i + 1] = [0.0, 0.0, 0.0, x, y, 1.0, -v * x, -v * y, v];
    }
    for col in 0..8 {
        let best = (col..8).max_by(|a, b| m[*a][col].abs().total_cmp(&m[*b][col].abs()))?;
        if m[best][col].abs() < 1e-12 {
            return None; // three of the points lie on one line
        }
        m.swap(col, best);
        for row in 0..8 {
            if row != col {
                let k = m[row][col] / m[col][col];
                let pivot = m[col];
                for (cell, above) in m[row].iter_mut().zip(pivot).skip(col) {
                    *cell -= k * above;
                }
            }
        }
    }
    let mut h = [1.0; 9];
    for i in 0..8 {
        h[i] = m[i][8] / m[i][i];
    }
    h.iter().all(|v| v.is_finite()).then_some(h)
}

pub fn apply(h: &Map, [x, y]: Pt) -> Option<Pt> {
    let w = h[6] * x + h[7] * y + h[8];
    (w.abs() > 1e-12).then(|| [(h[0] * x + h[1] * y + h[2]) / w, (h[3] * x + h[4] * y + h[5]) / w])
}

/// One picture of the camera: RGB, row by row from the top.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Frame {
    pub width: u32,
    pub height: u32,
    pub rgb: Vec<u8>,
}

/// The picture as it lies on the field: a square RGBA picture of `side` pixels that covers the
/// whole field (`field` mm wide, centre in the middle, top row at the top of the field).
/// Places the camera does not see stay clear.
pub fn on_field(frame: &Frame, setup: &CameraSetup, field: f64, side: u32) -> Option<Vec<u8>> {
    let h = setup.field_to_picture()?;
    let (w, ht) = (frame.width as usize, frame.height as usize);
    if w == 0 || ht == 0 || frame.rgb.len() < w * ht * 3 || side == 0 {
        return None;
    }
    let alpha = (setup.strength.clamp(0.0, 100.0) * 2.55).round() as u8;
    let mut out = vec![0u8; side as usize * side as usize * 4];
    let step = field / f64::from(side);
    for (row, line) in out.chunks_exact_mut(side as usize * 4).enumerate() {
        let y = field / 2.0 - (row as f64 + 0.5) * step;
        for (col, px) in line.chunks_exact_mut(4).enumerate() {
            let x = -field / 2.0 + (col as f64 + 0.5) * step;
            let Some([u, v]) = apply(&h, [x, y]) else { continue };
            if !(0.0..1.0).contains(&u) || !(0.0..1.0).contains(&v) {
                continue;
            }
            let at = ((v * ht as f64) as usize * w + (u * w as f64) as usize) * 3;
            px[..3].copy_from_slice(&frame.rgb[at..at + 3]);
            px[3] = alpha;
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn four_points_fix_the_map() {
        // a camera that looks from the side: the square appears as a trapezoid
        let seen = [[0.30, 0.20], [0.72, 0.24], [0.80, 0.78], [0.22, 0.70]];
        let setup = CameraSetup { corners: Some(seen), square: 50.0, ..Default::default() };
        let h = setup.field_to_picture().unwrap();
        for (on_field, in_picture) in setup.square_on_field().iter().zip(seen) {
            let p = apply(&h, *on_field).unwrap();
            assert!((p[0] - in_picture[0]).abs() < 1e-9 && (p[1] - in_picture[1]).abs() < 1e-9);
        }
        // and back again
        let back = map_between(seen, setup.square_on_field()).unwrap();
        let p = apply(&back, apply(&h, [7.0, -3.0]).unwrap()).unwrap();
        assert!((p[0] - 7.0).abs() < 1e-9 && (p[1] + 3.0).abs() < 1e-9);
        // four points on one line fix nothing
        assert!(map_between([[0.0, 0.0], [1.0, 0.0], [2.0, 0.0], [3.0, 0.0]], seen).is_none());
        assert!(CameraSetup::default().field_to_picture().is_none());
    }

    #[test]
    fn picture_lies_on_the_field() {
        // a picture of 4 x 4 pixels: the left half red, the right half blue. It shows the middle 40 mm.
        let mut rgb = Vec::new();
        for _ in 0..4 {
            rgb.extend([255, 0, 0, 255, 0, 0, 0, 0, 255, 0, 0, 255]);
        }
        let frame = Frame { width: 4, height: 4, rgb };
        let setup = CameraSetup { corners: Some([[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]]), square: 40.0, strength: 100.0, camera: 0 };
        let out = on_field(&frame, &setup, 80.0, 8).unwrap();
        let px = |col: usize, row: usize| &out[(row * 8 + col) * 4..(row * 8 + col) * 4 + 4];
        assert_eq!(px(0, 0), [0, 0, 0, 0]); // outside the picture
        assert_eq!(px(2, 3), [255, 0, 0, 255]);
        assert_eq!(px(5, 4), [0, 0, 255, 255]);
        assert_eq!(px(6, 4), [0, 0, 0, 0]);
    }
}
