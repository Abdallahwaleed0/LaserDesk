//! Keeps filled shapes at their drawn size although the laser line has a width.
//!
//! A line marked exactly on the edge of a letter lands half outside it, so small letters grow
//! fat and their gaps close. Here the line runs half its width inside the edge. Where a stroke
//! is thinner than the line, both edges meet in the middle of the stroke: it is never lost.

use crate::geometry::{Matrix, Poly, Pt, close, dist, ellipse, is_closed, lerp, simplify};
use std::collections::HashMap;

/// How far beside an edge to look for ink, mm. Outlines that touch are closer than this.
const BESIDE: f64 = 0.001;
/// Edges that face each other at this angle or more are the two sides of one stroke, less is a corner.
const STROKE_COS: f64 = -0.9; // 154 degrees
const MAX_PIECES: f64 = 200_000.0;

/// A short piece of an edge with ink on exactly one side.
#[derive(Clone, Copy)]
struct Edge {
    a: Pt,
    b: Pt,
}

pub struct Sharp {
    /// half the width of the laser line
    r: f64,
    /// how far into the ink to look for the opposite edge
    reach: f64,
    edges: Vec<Edge>,
    grid: HashMap<(i64, i64), Vec<usize>>,
    /// where the laser line goes to mark the edges
    pub outline: Vec<Poly>,
    /// only the strokes that are too thin for fill lines
    pub thin: Vec<Poly>,
}

/// One place of the moved outline.
#[derive(Clone, Copy)]
enum Place {
    Line(Pt),
    /// a stroke too thin for fill lines
    Thin(Pt),
    /// cut off, because the neighbours cover this corner
    Corner,
    /// no edge here: two outlines touch
    Open,
}

impl Sharp {
    /// `spacing` of the fill lines when no outline is marked, else 0: a stroke that could fall
    /// between two fill lines is then in `thin`.
    pub fn new(shape: &[Poly], line_width: f64, spacing: f64) -> Self {
        let r = line_width / 2.0;
        let rings: Vec<Poly> = shape.iter().filter(|p| p.len() >= 3).map(|p| close(p.clone())).collect();
        let total: f64 = rings.iter().map(|p| crate::geometry::length(p)).sum();
        let step = (r * 0.4).max(total / MAX_PIECES);
        let ink = Ink::new(&rings, line_width.max(0.05));

        // every ring in short pieces, with the direction to the ink
        let mut out = Self { r, reach: r + spacing, edges: Vec::new(), grid: HashMap::new(), outline: Vec::new(), thin: Vec::new() };
        let mut pieces: Vec<Vec<(Edge, Option<Pt>)>> = Vec::new();
        for ring in &rings {
            let mut list = Vec::new();
            for w in ring.windows(2) {
                let len = dist(w[0], w[1]);
                if len < 1e-9 {
                    continue;
                }
                let n = [-(w[1][1] - w[0][1]) / len, (w[1][0] - w[0][0]) / len];
                let count = (len / step).ceil().max(1.0) as usize;
                for i in 0..count {
                    let at = |i: usize| lerp(w[0], w[1], i as f64 / count as f64);
                    let e = Edge { a: at(i), b: at(i + 1) };
                    let m = lerp(e.a, e.b, 0.5);
                    let left = ink.at(shift(m, n, BESIDE));
                    let right = ink.at(shift(m, n, -BESIDE));
                    let inward = (left != right).then(|| if left { n } else { [-n[0], -n[1]] });
                    if inward.is_some() {
                        out.add(e);
                    }
                    list.push((e, inward));
                }
            }
            pieces.push(list);
        }

        for list in &pieces {
            out.move_ring(list);
        }
        // lines that are not closed have no inside: they stay where they are
        out.outline.extend(shape.iter().filter(|p| p.len() >= 2 && !is_closed(p)).cloned());
        out
    }

    fn cell(&self, p: Pt) -> (i64, i64) {
        let size = self.reach * 2.0;
        ((p[0] / size).floor() as i64, (p[1] / size).floor() as i64)
    }

    fn add(&mut self, e: Edge) {
        let cell = self.cell(lerp(e.a, e.b, 0.5));
        self.grid.entry(cell).or_default().push(self.edges.len());
        self.edges.push(e);
    }

    /// Move a place on the edge into the ink, until the line touches this edge from inside or
    /// meets the opposite edge.
    fn place(&self, p: Pt, n: Pt) -> Place {
        let (cx, cy) = self.cell(p);
        let mut best = (self.reach, None);
        for x in cx - 1..=cx + 1 {
            for y in cy - 1..=cy + 1 {
                for &i in self.grid.get(&(x, y)).into_iter().flatten() {
                    let e = &self.edges[i];
                    for q in [e.a, lerp(e.a, e.b, 0.5), e.b] {
                        let d = [q[0] - p[0], q[1] - p[1]];
                        let ahead = d[0] * n[0] + d[1] * n[1];
                        if ahead > 1e-7 {
                            // the circle that touches `p` and `q`
                            let radius = (d[0] * d[0] + d[1] * d[1]) / (2.0 * ahead);
                            if radius < best.0 {
                                best = (radius, Some(q));
                            }
                        }
                    }
                }
            }
        }
        let (radius, other) = best;
        let c = shift(p, n, radius);
        let line = shift(p, n, radius.min(self.r));
        match other {
            None => Place::Line(line),
            Some(q) => {
                let cos = -(n[0] * (q[0] - c[0]) + n[1] * (q[1] - c[1])) / radius;
                if cos < STROKE_COS {
                    Place::Thin(line)
                } else if radius >= self.r {
                    Place::Line(line)
                } else {
                    Place::Corner
                }
            }
        }
    }

    fn move_ring(&mut self, list: &[(Edge, Option<Pt>)]) {
        let mut places = Vec::with_capacity(list.len());
        for (i, (e, inward)) in list.iter().enumerate() {
            let Some(n) = *inward else {
                places.push(Place::Open);
                continue;
            };
            places.push(self.place(lerp(e.a, e.b, 0.5), n));
            // around a corner that points into the ink the line makes a small arc
            let (next, Some(m)) = list[(i + 1) % list.len()] else { continue };
            let opens = (next.b[0] - next.a[0]) * n[0] + (next.b[1] - next.a[1]) * n[1] < 0.0;
            let turn = (n[0] * m[0] + n[1] * m[1]).clamp(-1.0, 1.0).acos().to_degrees();
            if opens && turn > 20.0 && turn < 179.0 {
                let k = (turn / 15.0).ceil() as usize;
                for j in 0..=k {
                    let v = lerp(n, m, j as f64 / k as f64);
                    let len = v[0].hypot(v[1]);
                    places.push(self.place(e.b, [v[0] / len, v[1] / len]));
                }
            }
        }
        let line = self.runs(&places, |p| match p {
            Place::Line(c) | Place::Thin(c) => Some(Some(c)),
            Place::Corner => Some(None),
            Place::Open => None,
        });
        if line.is_empty() {
            self.dot(list);
        }
        self.outline.extend(line);
        let thin = self.runs(&places, |p| match p {
            Place::Thin(c) => Some(Some(c)),
            Place::Corner => Some(None),
            _ => None,
        });
        self.thin.extend(thin);
    }

    /// Join neighbouring places to lines. `pick`: `None` ends a line, `Some(None)` is skipped.
    fn runs(&self, places: &[Place], pick: impl Fn(Place) -> Option<Option<Pt>>) -> Vec<Poly> {
        let far = self.r * 3.0;
        let picked: Vec<_> = places.iter().map(|&p| pick(p)).collect();
        // start after a break, so that no line is cut where the ring happens to begin
        let start = picked.iter().position(Option::is_none).map_or(0, |i| i + 1);
        let mut out: Vec<Poly> = Vec::new();
        let mut cur: Poly = Vec::new();
        for i in 0..picked.len() {
            match picked[(start + i) % picked.len()] {
                None => out.push(std::mem::take(&mut cur)),
                Some(None) => {}
                Some(Some(p)) => {
                    if cur.last().is_some_and(|&l| dist(l, p) > far) {
                        out.push(std::mem::take(&mut cur));
                    }
                    cur.push(p);
                }
            }
        }
        let whole = start == 0;
        if whole && let (Some(&end), Some(&first)) = (cur.last(), out.first().unwrap_or(&cur).first()) {
            if dist(end, first) <= far {
                if out.is_empty() {
                    cur.push(first);
                } else {
                    cur.append(&mut out[0]);
                    out.swap_remove(0);
                }
            }
        }
        out.push(cur);
        out.retain(|l| l.len() >= 2);
        out.iter().map(|l| simplify(l, 0.002)).collect()
    }

    /// A shape smaller than the laser line, such as a full stop: a tiny circle in its middle.
    fn dot(&mut self, list: &[(Edge, Option<Pt>)]) {
        if list.is_empty() || list.iter().any(|(_, n)| n.is_none()) {
            return;
        }
        let ring: Poly = list.iter().map(|(e, _)| e.a).collect();
        let n = ring.len() as f64;
        let c = [ring.iter().map(|p| p[0]).sum::<f64>() / n, ring.iter().map(|p| p[1]).sum::<f64>() / n];
        // a hole has its ink outside and needs nothing
        let ink_inside = list.iter().filter(|(e, n)| n.is_some_and(|n| {
            (c[0] - e.a[0]) * n[0] + (c[1] - e.a[1]) * n[1] > 0.0
        })).count() * 2 > list.len();
        if ink_inside {
            let mark = ellipse(c[0], c[1], self.r * 0.25, self.r * 0.25, 0.002);
            self.outline.push(mark.clone());
            self.thin.push(mark);
        }
    }

    /// The edges, turned so that fill lines are horizontal, sorted into bands of height `band`.
    pub fn turned(&self, m: &Matrix, band: f64) -> Bands {
        let mut out = Bands { band, rows: HashMap::new() };
        for e in &self.edges {
            let (a, b) = (m.apply(e.a), m.apply(e.b));
            let k = (a[1].min(b[1]) / band).floor() as i64..=(a[1].max(b[1]) / band).floor() as i64;
            for k in k {
                out.rows.entry(k).or_default().push((a, b));
            }
        }
        out
    }

    pub fn radius(&self) -> f64 {
        self.r
    }
}

pub struct Bands {
    band: f64,
    rows: HashMap<i64, Vec<(Pt, Pt)>>,
}

impl Bands {
    /// The parts of a fill line that stay `gap` away from every edge. `gap` must not exceed the band height.
    pub fn clear(&self, (x0, x1): (f64, f64), y: f64, gap: f64) -> Vec<(f64, f64)> {
        let k = (y / self.band).floor() as i64;
        let mut blocked: Vec<(f64, f64)> = (k - 1..=k + 1)
            .filter_map(|k| self.rows.get(&k))
            .flatten()
            .filter(|(a, b)| a[0].min(b[0]) - gap < x1 && a[0].max(b[0]) + gap > x0)
            .filter_map(|&(a, b)| near_edge(a, b, y, gap))
            .collect();
        blocked.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut out = Vec::new();
        let mut from = x0;
        for (lo, hi) in blocked {
            if lo > from {
                out.push((from, lo.min(x1)));
            }
            from = from.max(hi);
            if from >= x1 {
                return out;
            }
        }
        out.push((from, x1));
        out
    }
}

/// Where the horizontal line at `y` is closer than `gap` to the edge `a`-`b`.
fn near_edge(a: Pt, b: Pt, y: f64, gap: f64) -> Option<(f64, f64)> {
    let mut hit: Option<(f64, f64)> = None;
    let mut add = |x: f64| hit = Some(hit.map_or((x, x), |(lo, hi)| (lo.min(x), hi.max(x))));
    for p in [a, b] {
        let h = gap * gap - (y - p[1]) * (y - p[1]);
        if h > 0.0 {
            add(p[0] - h.sqrt());
            add(p[0] + h.sqrt());
        }
    }
    let len = dist(a, b);
    if len > 1e-12 {
        let n = [-(b[1] - a[1]) / len, (b[0] - a[0]) / len];
        for side in [gap, -gap] {
            let (p, q) = (shift(a, n, side), shift(b, n, side));
            if (p[1] - y) * (q[1] - y) < 0.0 {
                add(p[0] + (y - p[1]) / (q[1] - p[1]) * (q[0] - p[0]));
            }
        }
    }
    hit
}

fn shift(p: Pt, n: Pt, by: f64) -> Pt {
    [p[0] + n[0] * by, p[1] + n[1] * by]
}

/// Answers "is there ink here?" (even-odd, as the fill), quickly also for thousands of edges.
struct Ink {
    band: f64,
    rows: HashMap<i64, Vec<(Pt, Pt)>>,
}

impl Ink {
    fn new(rings: &[Poly], band: f64) -> Self {
        let mut rows: HashMap<i64, Vec<(Pt, Pt)>> = HashMap::new();
        for w in rings.iter().flat_map(|r| r.windows(2)) {
            let (lo, hi) = (w[0][1].min(w[1][1]), w[0][1].max(w[1][1]));
            for k in (lo / band).floor() as i64..=(hi / band).floor() as i64 {
                rows.entry(k).or_default().push((w[0], w[1]));
            }
        }
        Self { band, rows }
    }

    fn at(&self, [x, y]: Pt) -> bool {
        let row = self.rows.get(&((y / self.band).floor() as i64));
        row.into_iter().flatten().filter(|(p, q)| (p[1] <= y) != (q[1] <= y) && p[0] + (y - p[1]) / (q[1] - p[1]) * (q[0] - p[0]) > x).count() % 2 == 1
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geometry::{Bounds, distance_to_poly, point_in_shape, rect};
    use crate::hatch::{HatchSet, HatchSettings};

    /// Share of the shape that gets marked, and marked area outside it in mm2, for a line `w` wide.
    fn marked(shape: &[Poly], lines: &[Poly], w: f64) -> (f64, f64) {
        let step = 0.01;
        let b = Bounds::of(shape.iter().flatten()).unwrap();
        let (x0, y0) = (b.x0 - w + 0.0041, b.y0 - w + 0.0037);
        let (nx, ny) = (((b.width() + 2.0 * w) / step) as usize, ((b.height() + 2.0 * w) / step) as usize);
        let mut on = vec![false; nx * ny];
        let index = |v: f64, from: f64, n: usize| (((v - from) / step).max(0.0) as usize).min(n);
        for s in lines.iter().flat_map(|l| l.windows(2)) {
            let c = Bounds::of(s).unwrap();
            for j in index(c.y0 - w, y0, ny)..index(c.y1 + w, y0, ny) {
                for i in index(c.x0 - w, x0, nx)..index(c.x1 + w, x0, nx) {
                    let p = [x0 + i as f64 * step, y0 + j as f64 * step];
                    on[j * nx + i] |= distance_to_poly(p, s) <= w / 2.0;
                }
            }
        }
        let (mut ink, mut hit, mut outside) = (0.0, 0.0, 0.0);
        for (k, on) in on.into_iter().enumerate() {
            let p = [x0 + (k % nx) as f64 * step, y0 + (k / nx) as f64 * step];
            let on = f64::from(u8::from(on));
            if point_in_shape(p, shape) {
                ink += 1.0;
                hit += on;
            } else {
                outside += on;
            }
        }
        (hit / ink, outside * step * step)
    }

    fn lines(shape: &[Poly], w: f64, outline: bool, spacing: f64) -> Vec<Poly> {
        let h = HatchSettings { enabled: true, mark_outline: outline, sets: vec![HatchSet { spacing, ..Default::default() }], ..Default::default() };
        let sharp = Sharp::new(shape, w, if outline { 0.0 } else { spacing });
        let mut out: Vec<Poly> = h.generate(shape, 0, Some(&sharp)).unwrap().into_iter().flat_map(|(_, l)| l).collect();
        out.extend(if outline { sharp.outline } else { sharp.thin });
        out
    }

    #[test]
    fn a_large_shape_keeps_its_size() {
        let mut hole = rect(1.0, 1.0, 1.0, 1.0, 0.0, 0.01);
        hole.reverse();
        let shape = [rect(0.0, 0.0, 3.0, 3.0, 0.0, 0.01), hole];
        for outline in [true, false] {
            let l = lines(&shape, 0.1, outline, 0.05);
            let (full, outside) = marked(&shape, &l, 0.1);
            assert!(full > if outline { 0.985 } else { 0.96 }, // fill lines end up to one spacing before an edge
                "{outline}: {full}");
            assert!(outside < 0.05, "{outline}: {outside}"); // 1.6 mm2 with the line on the edge
        }
    }

    #[test]
    fn a_thin_stroke_becomes_one_line_in_its_middle() {
        let shape = [rect(0.0, 0.0, 0.06, 2.0, 0.0, 0.01)];
        for outline in [true, false] {
            let l = lines(&shape, 0.1, outline, 0.05);
            assert!(!l.is_empty());
            for p in l.iter().flatten() {
                assert!((p[0] - 0.03).abs() < 0.003, "{p:?}");
            }
            let b = Bounds::of(l.iter().flatten()).unwrap();
            assert!(b.height() > 1.9, "{}", b.height());
        }
    }

    #[test]
    fn a_bar_is_not_lost_between_two_fill_lines() {
        // 0.02 mm of room for the middle of the line, and fill lines every 0.05 mm
        for at in [0.0, 0.01, 0.02, 0.03, 0.04] {
            let shape = [rect(0.0, 0.0, 1.0, 1.0, 0.0, 0.01), rect(2.0, at, 1.0, 0.12, 0.0, 0.01)];
            let l = lines(&shape, 0.1, false, 0.05);
            let (full, _) = marked(&shape[1..], &l, 0.1);
            assert!(full > 0.9, "{at}: {full}"); // the line is round, so the four corners stay open
        }
    }

    #[test]
    fn a_full_stop_is_not_lost() {
        let l = lines(&[ellipse(5.0, 5.0, 0.03, 0.03, 0.001)], 0.1, true, 0.05);
        assert!(!l.is_empty());
        assert!(l.iter().flatten().all(|p| dist(*p, [5.0, 5.0]) < 0.03));
        assert!(!lines(&[rect(0.0, 0.0, 0.05, 0.05, 0.0, 0.01)], 0.1, false, 0.05).is_empty());
    }

    #[test]
    fn shapes_that_touch_stay_one_area() {
        // modules of a QR code from a drawing: no gap may appear between them
        let shape = [rect(0.0, 0.0, 1.0, 0.5, 0.0, 0.01), rect(0.5, 0.5, 1.0, 0.5, 0.0, 0.01)];
        for outline in [true, false] {
            let l = lines(&shape, 0.1, outline, 0.04);
            let (seam, _) = marked(&[rect(0.55, 0.4, 0.4, 0.2, 0.0, 0.01)], &l, 0.1);
            assert!(seam > 0.999, "{outline}: {seam}");
        }
    }

    #[test]
    fn small_letters_keep_their_shape() {
        use crate::text::{TextParams, render};
        let t = TextParams { height: 1.2, ..Default::default() };
        let shape = render("Equipment 0123456789 @a", &t, 0.005).unwrap();
        let edge: Vec<Poly> = shape.iter().map(|p| close(p.clone())).collect();
        for w in [0.06, 0.1, 0.15] {
            let (_, before) = marked(&shape, &edge, w);
            let (full, after) = marked(&shape, &lines(&shape, w, true, 0.03), w);
            assert!(full > 0.93, "{w}: {full}");
            assert!(after < before * 0.45, "{w}: {after} of {before}");
        }
    }
}
