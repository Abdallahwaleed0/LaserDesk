//! Project -> job: lines per pen, in marking order. Also mm -> mirror positions.

use super::settings::DeviceSettings;
use crate::document::Document;
use crate::entity::{Grey, GreyRow, Kind, Lines};
use crate::geometry::{self as g, Bounds, Matrix, Poly, Pt};
use crate::pens::Pen;
use crate::{Error, Result, err};
use std::collections::BTreeSet;
use std::f64::consts::PI;

#[derive(Debug, Clone)]
pub struct Block {
    pub pen: Pen,
    pub lines: Lines,
    pub name: String,
    /// The object of the project it belongs to.
    pub id: String,
}

#[derive(Debug, Clone)]
#[allow(clippy::large_enum_variant)] // a job holds a few dozen items
pub enum Item {
    Mark(Block),
    /// Turn the rotary to this position (pulses).
    Axis(u16),
}

#[derive(Debug, Clone, Default)]
pub struct Job {
    pub items: Vec<Item>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Stats {
    pub mark_mm: f64,
    pub seconds: f64,
}

impl Block {
    /// About how long the board needs for this line of the block, coming from `from`.
    pub fn seconds(&self, from: Pt, l: &[Pt]) -> f64 {
        let p = &self.pen;
        let jump = g::dist(from, l[0]);
        let settle = if jump > p.jump_distance_limit { p.jump_delay_max } else { p.jump_delay_min };
        // a row of a grey picture is straight, its points are no corners
        let corners = if matches!(self.lines, Lines::Grey(_)) { 0.0 } else { l.len().saturating_sub(2) as f64 };
        let delays = (settle + p.laser_on_delay + p.laser_off_delay + p.end_delay + corners * p.polygon_delay) * 1e-6;
        let dot = if l.len() == 1 { p.point_time * 1e-3 } else { 0.0 };
        jump / p.jump_speed.max(1.0) + g::length(l) / p.speed.max(0.1) + delays + dot
    }
}

impl Job {
    /// The lines of a project. `only` limits it to these object ids.
    pub fn compile(doc: &Document, s: &DeviceSettings, only: Option<&BTreeSet<String>>) -> Result<Self> {
        let mut ctx = doc.context();
        if s.line_width > 0.0 {
            let wobble = |p: &Pen| if p.wobble { p.wobble_diameter.max(0.0) } else { 0.0 };
            ctx.line_widths = doc.pens.iter().map(|p| s.line_width + wobble(p)).collect();
        }
        let mut job = Self::default();
        for e in &doc.entities {
            if !e.visible || !e.mark_enabled || only.is_some_and(|ids| !ids.contains(&e.id)) {
                continue;
            }
            let name = |err: Error| Error(format!("\"{}\": {err}", e.name));
            for pass in 0..doc.pens[e.pen].loop_count.max(1) {
                for (pen, mut lines) in e.toolpaths(&ctx, pass).map_err(name)? {
                    let pen = doc.pens[pen].clone();
                    if !pen.enabled || lines.is_empty() {
                        continue;
                    }
                    if let Lines::Polys(p) = &mut lines {
                        if pen.wobble {
                            p.iter_mut().for_each(|l| *l = wobble(l, &pen));
                        }
                        if s.optimize_paths && !matches!(e.kind, Kind::Image(_)) {
                            nearest_first(p);
                        }
                    }
                    job.items.push(Item::Mark(Block {
                        pen,
                        lines,
                        name: e.name.clone(),
                        id: e.id.clone(),
                    }));
                }
            }
        }
        if s.rotary_enabled { job.wrap_around(s) } else { Ok(job) }
    }

    pub fn blocks(&self) -> impl Iterator<Item = &Block> {
        self.items.iter().filter_map(|i| match i {
            Item::Mark(b) => Some(b),
            Item::Axis(_) => None,
        })
    }

    pub fn is_empty(&self) -> bool {
        self.blocks().next().is_none()
    }

    pub fn bounds(&self) -> Option<Bounds> {
        Bounds::of(self.blocks().flat_map(|b| b.lines.iter()).flatten())
    }

    pub fn stats(&self) -> Stats {
        let mut out = Stats::default();
        let mut pos = [0.0, 0.0];
        for b in self.blocks() {
            for l in b.lines.iter().filter(|l| !l.is_empty()) {
                out.mark_mm += g::length(l);
                out.seconds += b.seconds(pos, l);
                pos = l[l.len() - 1];
            }
        }
        out
    }

    /// Cut the job into strips along Y; the rotary turns each strip under the lens.
    ///
    /// Y of the design is the way around the part, X lies along its axis. On a cup the surface moves
    /// further per turn where the cup is wider, so each point is placed by its angle at its own
    /// diameter: the design keeps its size all along the cup.
    fn wrap_around(self, s: &DeviceSettings) -> Result<Self> {
        let Some(b) = self.bounds() else { return Ok(self) };
        if self.blocks().any(|b| matches!(b.lines, Lines::Grey(_))) {
            return err("A picture in true grey does not work with the rotary. Choose dots for its shading");
        }
        let mean = s.rotary_mean_diameter();
        let around = PI * mean;
        let per_mm = s.rotary_pulses_per_mm();
        if around <= 0.0 || per_mm <= 0.0 {
            return err("The rotary needs a diameter and pulses per turn above zero");
        }
        let cone = s.rotary_cone() && (s.rotary_diameter - s.rotary_diameter2).abs() > 1e-9;
        if cone && (s.rotary_diameter <= 0.0 || s.rotary_diameter2 <= 0.0 || s.rotary_length <= 0.0) {
            return err("The cup needs two diameters and a length above zero");
        }
        // radius of the part at this place along its axis, as a share of the middle radius
        let slope = if cone { (s.rotary_diameter2 - s.rotary_diameter) / s.rotary_length / mean } else { 0.0 };
        let share = |x: f64| (1.0 + slope * x).max(0.05);
        let stretch = if s.rotary_fill && b.height() > 1e-9 { around / b.height() } else { 1.0 };
        // the design as it lies on the middle diameter: the same angles, measured in mm there
        let flat = |p: &Pt| [p[0], b.y0 + (p[1] - b.y0) * stretch / share(p[0])];
        let blocks: Vec<(&Block, Vec<Poly>)> = self
            .blocks()
            .map(|block| {
                let lines = block.lines.iter();
                let lines = if cone {
                    lines.map(|l| g::resample(l, 0.25).iter().map(flat).collect()).collect()
                } else if stretch != 1.0 {
                    lines.map(|l| l.iter().map(flat).collect()).collect()
                } else {
                    lines.map(|l| l.to_vec()).collect()
                };
                (block, lines)
            })
            .collect();
        let top = blocks.iter().flat_map(|(_, l)| l.iter().flatten()).map(|p| p[1]).fold(b.y0, f64::max);
        let height = top - b.y0;
        if height > around + 1e-6 {
            return err(format!(
                "The design is {height:.1} mm high, but the part is only {around:.1} mm around. It would overlap itself"
            ));
        }
        let strip = s.rotary_segment.max(0.5);
        let n = ((height / strip).ceil() as usize).max(1);
        let mut out = Self::default();
        for i in 0..n {
            let y0 = b.y0 + i as f64 * strip;
            let y1 = if i + 1 < n { y0 + strip } else { top + 1e-6 };
            let mid = (y0 + y1) / 2.0;
            let pulses = (per_mm * (mid - b.y0)).round_ties_even();
            if pulses > 65535.0 {
                return err("The rotary has too many pulses per turn for this job (the board counts to 65535)");
            }
            out.items.push(Item::Axis(pulses as u16));
            for (block, flat_lines) in &blocks {
                let mut cut: Vec<Poly> = flat_lines.iter().flat_map(|l| cut_band(l, y0, y1)).collect();
                if cut.is_empty() {
                    continue;
                }
                for p in cut.iter_mut().flatten() {
                    p[1] = (p[1] - mid) * share(p[0]);
                }
                out.items.push(Item::Mark(Block { lines: Lines::Polys(cut), ..(*block).clone() }));
            }
        }
        out.items.push(Item::Axis(0));
        Ok(out)
    }

    /// What the red light shows: the frame around the job, or the outlines.
    pub fn light_path(&self, s: &DeviceSettings) -> Vec<Poly> {
        let Some(b) = self.bounds() else { return Vec::new() };
        if s.light_mode == "outline" {
            let shapes: Vec<Poly> = self
                .blocks()
                .flat_map(|b| b.lines.iter())
                .filter(|l| g::is_closed(l))
                .map(|l| g::simplify(l, 0.05))
                .collect();
            let points: usize = shapes.iter().map(Vec::len).sum();
            if (1..20_000).contains(&points) {
                return shapes;
            }
        }
        vec![g::rect(b.x0, b.y0, b.width(), b.height(), 0.0, g::TOLERANCE)]
    }
}

/// Small circles along the line, for wide or deep marks.
fn wobble(l: &[Pt], pen: &Pen) -> Poly {
    let (r, spacing) = (pen.wobble_diameter / 2.0, pen.wobble_spacing);
    if l.len() < 2 || r <= 0.0 || spacing <= 0.0 {
        return l.to_vec();
    }
    let path = g::resample(l, (spacing / 12.0).min(r / 3.0).max(0.002));
    let mut along = 0.0;
    let mut last = path[0];
    path.iter()
        .map(|&p| {
            along += g::dist(last, p);
            last = p;
            let (s, c) = (2.0 * PI * along / spacing).sin_cos();
            [p[0] + r * c, p[1] + r * s]
        })
        .collect()
}

/// Order separate closed outlines so the beam always goes to the nearest one.
fn nearest_first(polys: &mut [Poly]) {
    if polys.len() < 3 || !polys.iter().all(|p| g::is_closed(p)) {
        return;
    }
    let mut pos = polys[0][0];
    for i in 0..polys.len() {
        let d = |p: &Poly| g::dist(p[0], pos);
        let next = (i..polys.len()).min_by(|&a, &b| d(&polys[a]).total_cmp(&d(&polys[b])));
        if let Some(k) = next {
            polys[i..=k].rotate_right(1); // the others keep their order
        }
        pos = polys[i][polys[i].len() - 1];
    }
}

/// The parts of a line with y0 <= y < y1.
fn cut_band(l: &[Pt], y0: f64, y1: f64) -> Vec<Poly> {
    cut(l, 1, y0, y1)
}

/// The parts of a grey row inside a window; every piece keeps its darkness.
fn cut_grey(row: &GreyRow, w: &Bounds) -> Vec<GreyRow> {
    let mut out: Vec<GreyRow> = Vec::new();
    for (pair, &level) in row.points.windows(2).zip(&row.levels) {
        for piece in cut(pair, 1, w.y0, w.y1).iter().flat_map(|p| cut(p, 0, w.x0, w.x1)) {
            let [from, to] = piece[..] else { continue };
            match out.last_mut() {
                Some(last) if last.points.last() == Some(&from) => {
                    last.points.push(to);
                    last.levels.push(level);
                }
                _ => out.push(GreyRow { points: vec![from, to], levels: vec![level] }),
            }
        }
    }
    out
}

/// The parts of a line with lo <= x < hi (`axis` 0) or lo <= y < hi (`axis` 1).
fn cut(l: &[Pt], axis: usize, y0: f64, y1: f64) -> Vec<Poly> {
    if l.len() == 1 {
        return if (y0..y1).contains(&l[0][axis]) { vec![l.to_vec()] } else { vec![] };
    }
    let mut out: Vec<Poly> = Vec::new();
    let mut open = false;
    for w in l.windows(2) {
        let (a, b) = (w[0], w[1]);
        let dy = b[axis] - a[axis];
        let (t0, t1) = if dy.abs() < 1e-12 {
            if (y0..y1).contains(&a[axis]) { (0.0, 1.0) } else { (1.0, 0.0) }
        } else {
            let (ta, tb) = ((y0 - a[axis]) / dy, (y1 - a[axis]) / dy);
            (ta.min(tb).max(0.0), ta.max(tb).min(1.0))
        };
        if t0 >= t1 {
            open = false;
            continue;
        }
        let end = g::lerp(a, b, t1);
        match out.last_mut() {
            Some(cur) if open && t0 == 0.0 => cur.push(end),
            _ => out.push(vec![g::lerp(a, b, t0), end]),
        }
        open = t1 == 1.0;
    }
    out
}

impl Job {
    /// A design that is larger than the field, as parts of at most `width` x `height` mm.
    ///
    /// The parts lie in a grid around the middle of the design, in rows that go there and back, so
    /// the workpiece moves one step at a time. Parts without lines are left out.
    pub fn parts(&self, width: f64, height: f64) -> Result<Vec<Bounds>> {
        if self.items.iter().any(|i| matches!(i, Item::Axis(_))) {
            return err("Marking in parts does not work together with the rotary");
        }
        if !(width >= 1.0 && height >= 1.0) {
            return err("A part must be at least 1 mm wide and high");
        }
        let Some(b) = self.bounds() else { return Ok(vec![]) };
        let count = |size: f64, part: f64| ((size / part - 1e-9).ceil() as usize).max(1);
        let (columns, rows) = (count(b.width(), width), count(b.height(), height));
        if columns * rows > 400 {
            return err("That would be more than 400 parts: make the parts larger");
        }
        let (cx, cy) = ((b.x0 + b.x1) / 2.0, (b.y0 + b.y1) / 2.0);
        let (left, top) = (cx - columns as f64 * width / 2.0, cy + rows as f64 * height / 2.0);
        let mut out = Vec::new();
        for r in 0..rows {
            for c in 0..columns {
                let c = if r % 2 == 0 { c } else { columns - 1 - c };
                // a line on the far edge of the design belongs to the last part
                let far = |i: usize, n: usize| if i + 1 == n { 1e-6 } else { 0.0 };
                let w = Bounds {
                    x0: left + c as f64 * width,
                    x1: left + (c + 1) as f64 * width + far(c, columns),
                    y0: top - (r + 1) as f64 * height,
                    y1: top - r as f64 * height + far(rows - 1 - r, rows),
                };
                if !self.clone_inside(&w).is_empty() {
                    out.push(w);
                }
            }
        }
        Ok(out)
    }

    fn clone_inside(&self, w: &Bounds) -> Self {
        let inside = |l: &[Pt]| cut(l, 1, w.y0, w.y1).iter().flat_map(|p| cut(p, 0, w.x0, w.x1)).collect::<Vec<_>>();
        let items = self.blocks().filter_map(|b| {
            let lines = match &b.lines {
                Lines::Polys(p) => Lines::Polys(p.iter().flat_map(|l| inside(l)).collect()),
                Lines::Raster(r) => Lines::Raster(r.iter().flat_map(|l| inside(l)).filter_map(|p| Some([*p.first()?, *p.last()?])).collect()),
                Lines::Grey(g) => Lines::Grey(Grey { rows: g.rows.iter().flat_map(|r| cut_grey(r, w)).collect(), ..*g }),
            };
            (!lines.is_empty()).then(|| Item::Mark(Block { pen: b.pen.clone(), lines, name: b.name.clone(), id: b.id.clone() }))
        });
        Self { items: items.collect() }
    }

    /// Red light for a part made by [`Job::part`]: the lines themselves, so that the operator sees
    /// them meet the lines of the neighbour that is marked already. With very many lines (a
    /// picture) the frame of the lines is shown.
    pub fn light_lines(&self, w: &Bounds) -> Vec<Poly> {
        let Some(b) = self.bounds() else { return Vec::new() };
        let lines: Vec<Poly> = self.blocks().flat_map(|b| b.lines.iter()).map(|l| g::simplify(l, 0.05)).collect();
        let points: usize = lines.iter().map(Vec::len).sum();
        if points < 20_000 && self.blocks().all(|b| matches!(b.lines, Lines::Polys(_))) {
            return lines;
        }
        // never outside the part itself
        let (hw, hh) = (w.width() / 2.0, w.height() / 2.0);
        let (x0, y0, x1, y1) = (b.x0.max(-hw), b.y0.max(-hh), b.x1.min(hw), b.y1.min(hh));
        vec![g::rect(x0, y0, x1 - x0, y1 - y0, 0.0, g::TOLERANCE)]
    }

    /// Only what lies in this window, moved so that the middle of the window is the middle of the field.
    pub fn part(&self, w: &Bounds) -> Self {
        let mut job = self.clone_inside(w);
        let m = Matrix::translate(-(w.x0 + w.x1) / 2.0, -(w.y0 + w.y1) / 2.0);
        // the last parts reach a hair past the design, which must not push a point out of the field
        let (hw, hh) = (w.width() / 2.0 - 2e-6, w.height() / 2.0 - 2e-6);
        let keep = |q: &mut Pt| *q = [q[0].clamp(-hw, hw), q[1].clamp(-hh, hh)];
        for i in &mut job.items {
            if let Item::Mark(b) = i {
                b.lines.transform(&m);
                match &mut b.lines {
                    Lines::Polys(p) => p.iter_mut().flatten().for_each(keep),
                    Lines::Raster(r) => r.iter_mut().flatten().for_each(keep),
                    Lines::Grey(g) => g.rows.iter_mut().flat_map(|r| &mut r.points).for_each(keep),
                }
            }
        }
        job
    }
}

/// mm in the field -> mirror position 0..65535, with calibration.
pub struct Mapping(Matrix);

impl Mapping {
    pub fn new(s: &DeviceSettings, light: bool) -> Self {
        let mut m = Matrix::translate(s.offset_x, s.offset_y);
        if light {
            m = Matrix::translate(s.light_offset_x, s.light_offset_y).then_inner(m);
        }
        m = Matrix::rotate(s.rotate).then_inner(m);
        m = Matrix::scale(s.scale_x / 100.0, s.scale_y / 100.0).then_inner(m);
        let sign = |flip| if flip { -1.0 } else { 1.0 };
        m = Matrix::scale(sign(s.flip_x), sign(s.flip_y)).then_inner(m);
        if s.swap_xy {
            m = Matrix::new(0.0, 1.0, 1.0, 0.0, 0.0, 0.0).then_inner(m);
        }
        let k = s.galvo_per_mm();
        Self(Matrix::translate(32768.0, 32768.0).then_inner(Matrix::scale(k, k)).then_inner(m))
    }

    /// `None` when the point is outside the field.
    pub fn get(&self, p: Pt) -> Option<[u16; 2]> {
        let q = self.0.apply(p).map(f64::round_ties_even);
        q.iter().all(|v| (0.0..=65535.0).contains(v)).then(|| q.map(|v| v as u16))
    }

    pub fn clamped(&self, p: Pt) -> [u16; 2] {
        self.0.apply(p).map(|v| v.round_ties_even() as u16) // `as` keeps it in range
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rotary_job(w: f64, h: f64, change: impl FnOnce(&mut DeviceSettings)) -> Result<Job> {
        use crate::entity::{Entity, RectParams};
        let mut doc = Document::default();
        doc.entities.push(Entity::new(Kind::Rect(RectParams { x: -w / 2.0, y: 0.0, w, h, corner_radius: 0.0 }), "Rectangle", 0));
        let mut s = DeviceSettings { rotary_enabled: true, rotary_diameter: 50.0, rotary_pulses_per_rev: 3600.0, rotary_segment: 5.0, ..Default::default() };
        change(&mut s);
        Job::compile(&doc, &s, None)
    }

    fn turns(job: &Job) -> Vec<u16> {
        job.items.iter().filter_map(|i| if let Item::Axis(p) = i { Some(*p) } else { None }).collect()
    }

    #[test]
    fn filled_shapes_keep_their_size() {
        use crate::entity::{Entity, GroupParams, RectParams};
        let mut e = Entity::new(Kind::Rect(RectParams { x: 0.0, y: 0.0, w: 10.0, h: 10.0, corner_radius: 0.0 }), "Rectangle", 0);
        let size = |e: &Entity, line_width: f64, wobble: bool| {
            let mut doc = Document::default();
            doc.entities.push(e.clone());
            doc.pens[0].wobble = wobble;
            doc.pens[0].wobble_diameter = 0.3;
            Job::compile(&doc, &DeviceSettings { line_width, ..Default::default() }, None).unwrap().bounds().unwrap().width()
        };
        assert_eq!(size(&e, 0.1, false), 10.0, "a shape without fill is marked where it is drawn");
        e.hatch.enabled = true;
        assert_eq!(size(&e, 0.0, false), 10.0);
        assert!((size(&e, 0.1, false) - 9.9).abs() < 1e-3);
        // the wobble makes the line wider, and is itself part of the bounds
        assert!((size(&e, 0.1, true) - 9.9).abs() < 0.02);
        // the line stays as wide in a group that was made smaller
        let mut group = Entity::new(Kind::Group(GroupParams { children: vec![e], hatch_as_one: false }), "Group", 0);
        group.transform = Matrix::scale(0.5, 0.5);
        assert!((size(&group, 0.1, false) - 4.9).abs() < 1e-3);
    }

    #[test]
    fn large_design_in_parts() {
        use crate::entity::{Entity, RectParams};
        let mut doc = Document::default();
        doc.entities.push(Entity::new(Kind::Rect(RectParams { x: 10.0, y: 20.0, w: 250.0, h: 120.0, corner_radius: 0.0 }), "Rectangle", 0));
        // a line that crosses every part
        doc.entities.push(crate::entity::Entity::new(Kind::Path(crate::entity::PathParams { polylines: std::sync::Arc::new(vec![vec![[10.0, 20.0], [260.0, 140.0]]]) }), "Line", 0));
        let job = Job::compile(&doc, &DeviceSettings::default(), None).unwrap();
        let whole = job.stats().mark_mm;
        let parts = job.parts(100.0, 100.0).unwrap();
        assert_eq!(parts.len(), 6);
        // rows go there and back: the workpiece moves one step at a time
        let middle = |w: &Bounds| [(w.x0 + w.x1) / 2.0, (w.y0 + w.y1) / 2.0];
        for w in parts.windows(2) {
            let (a, b) = (middle(&w[0]), middle(&w[1]));
            assert!(((a[0] - b[0]).abs() + (a[1] - b[1]).abs() - 100.0).abs() < 1e-3, "{a:?} {b:?}");
        }
        assert!((middle(&parts[0])[0] - 35.0).abs() < 1e-3 && (middle(&parts[0])[1] - 130.0).abs() < 1e-3);
        // nothing is lost, nothing is marked twice, and every part fits a 100 mm field
        let mut sum = 0.0;
        for w in &parts {
            let part = job.part(w);
            let b = part.bounds().unwrap();
            assert!(b.x0 >= -50.0 && b.x1 <= 50.0 && b.y0 >= -50.0 && b.y1 <= 50.0, "{b:?}");
            sum += part.stats().mark_mm;
            assert!(!part.light_lines(w).is_empty());
        }
        assert!((sum - whole).abs() < 1e-3, "{sum} {whole}");
        // a design that fits is one part
        assert_eq!(job.parts(300.0, 300.0).unwrap().len(), 1);
        assert!(job.parts(0.1, 100.0).is_err());
    }

    #[test]
    fn rotary_with_rollers_and_all_the_way_round() {
        // chuck: 10 mm in two strips; the middle of the first is 2.5 mm = 3600 * 2.5 / (pi * 50) pulses
        let chuck = rotary_job(20.0, 10.0, |_| {}).unwrap();
        assert_eq!(turns(&chuck), vec![57, 172, 0]);
        // rollers of 25 mm turn twice as far for the same way on the surface
        let rollers = rotary_job(20.0, 10.0, |s| {
            s.rotary_kind = "rollers".into();
            s.rotary_roller_diameter = 25.0;
        })
        .unwrap();
        assert_eq!(turns(&rollers), vec![115, 344, 0]);
        // stretched once around: pi * 50 = 157.08 mm in 32 strips, the last ends at a full turn
        let full = rotary_job(20.0, 10.0, |s| s.rotary_fill = true).unwrap();
        let t = turns(&full);
        assert_eq!(t.len(), 33);
        assert!(t[31] > 3500 && t[31] < 3600, "{t:?}");
        // too high for the part
        assert!(rotary_job(20.0, 200.0, |_| {}).is_err());
    }

    #[test]
    fn rotary_on_a_cup() {
        // 40 mm at the left end and 60 mm at the right end, measured 100 mm apart: 50 mm in the middle
        let cup = |s: &mut DeviceSettings| {
            s.rotary_shape = "cone".into();
            s.rotary_diameter = 40.0;
            s.rotary_diameter2 = 60.0;
            s.rotary_length = 100.0;
        };
        let job = rotary_job(100.0, 4.0, cup).unwrap();
        // at the narrow end the same 4 mm are a larger angle than at the wide end: 4/20 against 4/30 rad
        let pts: Vec<Pt> = job.blocks().flat_map(|b| b.lines.iter()).flatten().copied().collect();
        let high = |x: f64| pts.iter().filter(|p| (p[0] - x).abs() < 1e-6).map(|p| p[1]).fold(f64::MIN, f64::max);
        let low = |x: f64| pts.iter().filter(|p| (p[0] - x).abs() < 1e-6).map(|p| p[1]).fold(f64::MAX, f64::min);
        // one strip, turned to its middle angle: on the surface the rectangle is still 4 mm high at both ends
        assert_eq!(turns(&job).len(), 2);
        assert!((high(-50.0) - low(-50.0) - 4.0).abs() < 1e-6, "{} {}", high(-50.0), low(-50.0));
        assert!((high(50.0) - low(50.0) - 4.0).abs() < 1e-6);
        // the turn is the same for the whole strip, but it moves the wide end further: -3 against -2 mm
        assert!((low(-50.0) + 2.0).abs() < 1e-6 && (low(50.0) + 3.0).abs() < 1e-6);
        // the same numbers at both ends are a plain cylinder
        let same = rotary_job(100.0, 4.0, |s| {
            s.rotary_shape = "cone".into();
        })
        .unwrap();
        assert_eq!(turns(&same), turns(&rotary_job(100.0, 4.0, |_| {}).unwrap()));
    }

    #[test]
    fn band_cuts_and_joins() {
        let l = [[0.0, 0.0], [0.0, 10.0], [5.0, 10.0], [5.0, 0.0]];
        let parts = cut_band(&l, 2.0, 12.0);
        assert_eq!(parts, vec![vec![[0.0, 2.0], [0.0, 10.0], [5.0, 10.0], [5.0, 2.0]]]);
        assert_eq!(cut_band(&l, 2.0, 4.0).len(), 2);
    }

    #[test]
    fn grey_rows_are_cut_with_their_darkness() {
        let row = GreyRow { points: vec![[0.0, 0.0], [4.0, 0.0], [10.0, 0.0]], levels: vec![100, 200] };
        let w = |x0, x1| Bounds { x0, y0: -1.0, x1, y1: 1.0 };
        assert_eq!(cut_grey(&row, &w(2.0, 6.0)), vec![GreyRow { points: vec![[2.0, 0.0], [4.0, 0.0], [6.0, 0.0]], levels: vec![100, 200] }]);
        assert_eq!(cut_grey(&row, &w(5.0, 20.0)), vec![GreyRow { points: vec![[5.0, 0.0], [10.0, 0.0]], levels: vec![200] }]);
        assert!(cut_grey(&row, &w(11.0, 20.0)).is_empty());
    }

    #[test]
    fn mapping_edges() {
        let m = Mapping::new(&DeviceSettings::default(), false);
        assert_eq!(m.get([0.0, 0.0]), Some([32768, 32768]));
        assert_eq!(m.get([-55.0, 0.0]), Some([0, 32768]));
        assert_eq!(m.get([55.1, 0.0]), None);
    }

    #[test]
    fn nearest_outline_comes_next() {
        let at = |x| g::rect(x, 0.0, 1.0, 1.0, 0.0, 0.01);
        let mut p = vec![at(0.0), at(50.0), at(2.0), at(30.0)];
        nearest_first(&mut p);
        assert_eq!(p.iter().map(|p| p[0][0]).collect::<Vec<_>>(), [0.0, 2.0, 30.0, 50.0]);
    }
}
