//! Fill lines for closed outlines (even-odd rule, so the inside of an "O" stays empty).

use crate::geometry::{Matrix, Poly, Pt, is_closed};
use crate::sharp::Sharp;
use crate::{Result, err};
use serde::{Deserialize, Serialize};

const MAX_LINES: f64 = 200_000.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum HatchMode {
    Unidirectional,
    #[default]
    Bidirectional,
    Connected,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct HatchSet {
    pub enabled: bool,
    /// `None` uses the pen of the object.
    pub pen: Option<usize>,
    pub angle: f64,
    /// mm between lines
    pub spacing: f64,
    pub mode: HatchMode,
    pub edge_offset: f64,
    pub start_offset: f64,
    pub end_offset: f64,
    /// degrees added on every pass
    pub auto_rotate: f64,
    /// also fill at `angle` + 90
    pub cross: bool,
    #[serde(deserialize_with = "crate::entity::lenient_u32")]
    pub loops: u32,
}

impl Default for HatchSet {
    fn default() -> Self {
        Self {
            enabled: true,
            pen: None,
            angle: 0.0,
            spacing: 0.05,
            mode: HatchMode::Bidirectional,
            edge_offset: 0.0,
            start_offset: 0.0,
            end_offset: 0.0,
            auto_rotate: 0.0,
            cross: false,
            loops: 1,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct HatchSettings {
    pub enabled: bool,
    pub mark_outline: bool,
    pub outline_first: bool,
    pub sets: Vec<HatchSet>,
}

impl Default for HatchSettings {
    fn default() -> Self {
        Self {
            enabled: false,
            mark_outline: true,
            outline_first: false,
            sets: vec![HatchSet::default()],
        }
    }
}

impl HatchSettings {
    /// Fill lines per enabled set, with the pen each set asks for. With `sharp` they stay inside
    /// the shape although the laser line has a width.
    pub fn generate(&self, shape: &[Poly], pass: u32, sharp: Option<&Sharp>) -> Result<Vec<(Option<usize>, Vec<Poly>)>> {
        let mut out = Vec::new();
        if !self.enabled {
            return Ok(out);
        }
        // next to a marked outline the fill can start where the outline ends, with some overlap
        let sharp = sharp.map(|s| (s, s.radius() * if self.mark_outline { 1.8 } else { 1.0 }));
        for set in self.sets.iter().filter(|s| s.enabled) {
            let loops = set.loops.max(1);
            for rep in 0..loops {
                let angle = set.angle + set.auto_rotate * f64::from(pass * loops + rep);
                let mut lines = set.lines(shape, angle, sharp)?;
                if set.cross {
                    lines.extend(set.lines(shape, angle + 90.0, sharp)?);
                }
                out.push((set.pen, lines));
            }
        }
        Ok(out)
    }
}

/// One fill line piece in the rotated frame, where every line is horizontal.
#[derive(Clone, Copy)]
struct Span {
    x0: f64,
    x1: f64,
    y: f64,
}

impl HatchSet {
    fn lines(&self, shape: &[Poly], angle: f64, sharp: Option<(&Sharp, f64)>) -> Result<Vec<Poly>> {
        let mut rows = self.rows(shape, angle)?;
        if let Some((sharp, gap)) = sharp {
            let edges = sharp.turned(&Matrix::rotate(-angle), gap);
            for row in &mut rows {
                *row = row
                    .iter()
                    .flat_map(|s| edges.clear((s.x0, s.x1), s.y, gap).into_iter().map(|(x0, x1)| Span { x0, x1, y: s.y }))
                    .filter(|s| s.x1 - s.x0 > sharp.radius() * 0.2)
                    .collect();
            }
        }
        let back = Matrix::rotate(angle);
        let ends = |s: &Span| [back.apply([s.x0, s.y]), back.apply([s.x1, s.y])];
        let mut out = Vec::new();
        for column in columns(&rows) {
            match self.mode {
                HatchMode::Unidirectional => {
                    out.extend(column.iter().map(|s| ends(s).to_vec()));
                }
                HatchMode::Bidirectional => {
                    out.extend(column.iter().enumerate().map(|(i, s)| alternate(ends(s), i)));
                }
                HatchMode::Connected => out.push(
                    column
                        .iter()
                        .enumerate()
                        .flat_map(|(i, s)| alternate(ends(s), i))
                        .collect(),
                ),
            }
        }
        Ok(out)
    }

    fn rows(&self, shape: &[Poly], angle: f64) -> Result<Vec<Vec<Span>>> {
        if self.spacing <= 0.0 {
            return Ok(Vec::new());
        }
        let rot = Matrix::rotate(-angle);
        let mut edges: Vec<[Pt; 2]> = Vec::new();
        for p in shape.iter().filter(|p| p.len() >= 3) {
            let q: Poly = p.iter().map(|&v| rot.apply(v)).collect();
            edges.extend(q.windows(2).map(|w| [w[0], w[1]]));
            if !is_closed(p) {
                edges.push([q[q.len() - 1], q[0]]);
            }
        }
        let ys = || edges.iter().flatten().map(|p| p[1]);
        let (lo, hi) = (
            ys().fold(f64::INFINITY, f64::min),
            ys().fold(f64::NEG_INFINITY, f64::max),
        );
        if edges.is_empty() {
            return Ok(Vec::new());
        }
        let base = lo + self.spacing * 0.5;
        let count = ((hi - base) / self.spacing).floor() + 1.0;
        if count <= 0.0 {
            return Ok(Vec::new());
        }
        if count > MAX_LINES {
            return err(format!(
                "The hatch spacing is too small for this object ({count:.0} lines)"
            ));
        }
        let count = count as usize;
        let mut crossings: Vec<Vec<f64>> = vec![Vec::new(); count];
        for [p, q] in edges {
            let (lo, hi) = (p[1].min(q[1]), p[1].max(q[1]));
            if hi <= lo {
                continue;
            }
            // lines from lo (included) to hi (not included), so a shared corner counts once
            let first = ((lo - base) / self.spacing).ceil().max(0.0) as usize;
            let end = ((hi - base) / self.spacing).ceil().max(0.0) as usize;
            for (k, row) in crossings.iter_mut().enumerate().take(end).skip(first) {
                let y = base + k as f64 * self.spacing;
                row.push(p[0] + (y - p[1]) / (q[1] - p[1]) * (q[0] - p[0]));
            }
        }
        let (cut_a, cut_b) = (
            self.edge_offset + self.start_offset,
            self.edge_offset + self.end_offset,
        );
        Ok(crossings
            .into_iter()
            .enumerate()
            .filter(|(_, xs)| !xs.is_empty())
            .map(|(k, mut xs)| {
                xs.sort_by(f64::total_cmp);
                xs.chunks_exact(2)
                    .map(|c| Span {
                        x0: c[0] + cut_a,
                        x1: c[1] - cut_b,
                        y: base + k as f64 * self.spacing,
                    })
                    .filter(|s| s.x1 - s.x0 > 1e-9)
                    .collect()
            })
            .collect())
    }
}

fn alternate(mut ends: [Pt; 2], i: usize) -> Poly {
    if i % 2 == 1 {
        ends.reverse();
    }
    ends.to_vec()
}

/// Group pieces that lie above each other, so neighbours are marked together
/// and the beam does not jump across holes on every line.
fn columns(rows: &[Vec<Span>]) -> Vec<Vec<Span>> {
    let mut used: Vec<Vec<bool>> = rows.iter().map(|r| vec![false; r.len()]).collect();
    let mut out = Vec::new();
    for start in 0..rows.len() {
        for s in 0..rows[start].len() {
            if used[start][s] {
                continue;
            }
            used[start][s] = true;
            let mut cur = rows[start][s];
            let mut column = vec![cur];
            for (row, used) in rows.iter().zip(&mut used).skip(start + 1) {
                let Some(k) =
                    (0..row.len()).find(|&k| !used[k] && row[k].x0 < cur.x1 && row[k].x1 > cur.x0)
                else {
                    break;
                };
                used[k] = true;
                cur = row[k];
                column.push(cur);
            }
            out.push(column);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geometry::{ellipse, length, rect};

    fn fill(set: HatchSet, shape: &[Poly]) -> Vec<Poly> {
        HatchSettings {
            enabled: true,
            sets: vec![set],
            ..Default::default()
        }
        .generate(shape, 0, None)
        .unwrap()
        .remove(0)
        .1
    }

    #[test]
    fn covers_the_area_at_any_angle() {
        let square = [rect(0.0, 0.0, 10.0, 10.0, 0.0, 0.01)];
        for angle in [0.0, 30.0, 45.0, 90.0, 137.0] {
            let set = HatchSet {
                angle,
                spacing: 0.1,
                ..Default::default()
            };
            let total: f64 = fill(set, &square).iter().map(|l| length(l)).sum();
            assert!((total * 0.1 - 100.0).abs() < 0.5, "{angle}: {total}");
        }
    }

    #[test]
    fn holes_stay_empty() {
        let ring = [
            ellipse(0.0, 0.0, 10.0, 10.0, 0.01),
            ellipse(0.0, 0.0, 5.0, 5.0, 0.01),
        ];
        for l in fill(HatchSet::default(), &ring) {
            let m = crate::geometry::lerp(l[0], l[1], 0.5);
            assert!(m[0].hypot(m[1]) > 4.98);
        }
    }

    #[test]
    fn refuses_absurd_spacing() {
        let s = HatchSettings {
            enabled: true,
            sets: vec![HatchSet {
                spacing: 1e-6,
                ..Default::default()
            }],
            ..Default::default()
        };
        assert!(s.generate(&[rect(0.0, 0.0, 10.0, 10.0, 0.0, 0.01)], 0, None).is_err());
    }
}
