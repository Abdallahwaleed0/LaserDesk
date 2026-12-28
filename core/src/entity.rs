//! Objects that can be marked.

use crate::geometry::{self as g, Bounds, Matrix, Poly, Pt, Shape};
use crate::hatch::{HatchSet, HatchSettings};
use crate::raster::ImageParams;
use crate::sharp::Sharp;
use crate::text::{self, TextParams};
use crate::variable::{Variables, uses_mark_count};
use crate::{Result, barcode};
use serde::{Deserialize, Deserializer, Serialize};
use std::sync::Arc;

/// Older project files sometimes hold whole numbers as "5.0".
pub(crate) fn lenient_u32<'de, D: Deserializer<'de>>(d: D) -> std::result::Result<u32, D::Error> {
    f64::deserialize(d).map(|v| v.clamp(0.0, f64::from(u32::MAX)) as u32)
}

/// Lines to mark, in order.
#[derive(Debug, Clone, PartialEq)]
pub enum Lines {
    Polys(Vec<Poly>),
    /// Pictures can hold millions of short lines, so they are kept without one allocation each.
    Raster(Vec<[Pt; 2]>),
    /// Pictures in true grey: the power changes along the line.
    Grey(Grey),
}

/// The rows of a picture whose power follows the brightness.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Grey {
    pub rows: Vec<GreyRow>,
    /// Percent of the lightest grey that is marked; the darkest gets the power of the pen.
    pub min_power: f64,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct GreyRow {
    pub points: Poly,
    /// How dark each piece between two points is, 1 to 255. One less than the points.
    pub levels: Vec<u8>,
}

impl Grey {
    /// Laser power for a level, in percent. Never more than the pen allows.
    pub fn power(&self, level: u8, most: f64) -> f64 {
        let least = self.min_power.clamp(0.0, most.max(0.0));
        least + (most - least) * f64::from(level) / 255.0
    }
}

impl Lines {
    pub fn len(&self) -> usize {
        match self {
            Self::Polys(p) => p.len(),
            Self::Raster(r) => r.len(),
            Self::Grey(g) => g.rows.len(),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub fn iter(&self) -> Box<dyn Iterator<Item = &[Pt]> + '_> {
        match self {
            Self::Polys(p) => Box::new(p.iter().map(Vec::as_slice)),
            Self::Raster(r) => Box::new(r.iter().map(<[Pt; 2]>::as_slice)),
            Self::Grey(g) => Box::new(g.rows.iter().map(|r| r.points.as_slice())),
        }
    }

    pub fn transform(&mut self, m: &Matrix) {
        match self {
            Self::Polys(p) => p.iter_mut().flatten().for_each(|q| *q = m.apply(*q)),
            Self::Raster(r) => r.iter_mut().flatten().for_each(|q| *q = m.apply(*q)),
            Self::Grey(g) => g.rows.iter_mut().flat_map(|r| &mut r.points).for_each(|q| *q = m.apply(*q)),
        }
    }
}

/// (pen number, lines)
pub type Toolpath = (usize, Lines);

/// What an object needs to know to draw itself.
#[derive(Debug, Clone, Default)]
pub struct Context {
    pub vars: Variables,
    pub tolerance: Option<f64>,
    /// Width of the laser line of every pen in mm, to keep filled shapes at their size. Empty: do not.
    pub line_widths: Vec<f64>,
}

impl Context {
    fn tol(&self) -> f64 {
        self.tolerance.unwrap_or(g::TOLERANCE)
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "params", rename_all = "lowercase")]
pub enum Kind {
    Path(PathParams),
    Rect(RectParams),
    Ellipse(EllipseParams),
    Polygon(PolygonParams),
    Spiral(SpiralParams),
    Point(PointParams),
    Text(TextParams),
    Barcode(BarcodeParams),
    Image(ImageParams),
    Group(GroupParams),
}

macro_rules! params {
    ($(#[$m:meta])* $name:ident { $($(#[$fm:meta])* $f:ident : $t:ty = $d:expr),* $(,)? }) => {
        $(#[$m])*
        #[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
        #[serde(default)]
        pub struct $name { $($(#[$fm])* pub $f: $t),* }
        impl Default for $name {
            fn default() -> Self { Self { $($f: $d),* } }
        }
    };
}
pub(crate) use params;

params!(PathParams { polylines: Arc<Vec<Poly>> = Arc::default() });
params!(RectParams { x: f64 = 0.0, y: f64 = 0.0, w: f64 = 10.0, h: f64 = 10.0, corner_radius: f64 = 0.0 });
params!(EllipseParams { cx: f64 = 0.0, cy: f64 = 0.0, rx: f64 = 5.0, ry: f64 = 5.0, start: f64 = 0.0, sweep: f64 = 360.0 });
params!(PolygonParams {
    cx: f64 = 0.0, cy: f64 = 0.0, radius: f64 = 5.0,
    #[serde(deserialize_with = "lenient_u32")] sides: u32 = 6,
    star_ratio: f64 = 0.0,
});
params!(SpiralParams { cx: f64 = 0.0, cy: f64 = 0.0, r_outer: f64 = 5.0, r_inner: f64 = 0.0, pitch: f64 = 0.1 });
params!(PointParams { points: Vec<Pt> = vec![[0.0, 0.0]] });
params!(BarcodeParams {
    data: String = "LaserDesk".into(),
    barcode_type: String = "QR".into(),
    /// mm per module
    module: f64 = 0.3,
    /// mm, 1D codes only
    bar_height: f64 = 10.0,
    #[serde(deserialize_with = "lenient_u32")] quiet_zone: u32 = 2,
    /// mark the background instead of the bars
    invert: bool = false,
    ecl: String = "M".into(),
    /// mm taken off every side, to make up for the width of the laser line
    module_shrink: f64 = 0.0,
    human_readable: bool = true,
    text_height: f64 = 2.0,
    font: String = String::new(),
});
params!(GroupParams { children: Vec<Entity> = Vec::new(), hatch_as_one: bool = false });

fn yes() -> bool {
    true
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Entity {
    #[serde(default = "new_id")]
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub pen: usize,
    #[serde(default)]
    pub transform: Matrix,
    #[serde(default)]
    pub hatch: HatchSettings,
    #[serde(default = "yes")]
    pub visible: bool,
    #[serde(default)]
    pub locked: bool,
    #[serde(default = "yes")]
    pub mark_enabled: bool,
    #[serde(flatten)]
    pub kind: Kind,
}

/// 12 hex digits, unique enough to tell objects of one project apart.
pub fn new_id() -> String {
    use std::hash::{BuildHasher, RandomState};
    // every RandomState has its own random keys
    format!("{:012x}", RandomState::new().hash_one(0u8) & 0xffff_ffff_ffff)
}

impl Entity {
    pub fn new(kind: Kind, name: impl Into<String>, pen: usize) -> Self {
        let mut hatch = HatchSettings::default();
        if matches!(kind, Kind::Barcode(_)) {
            hatch.enabled = true;
            hatch.mark_outline = false;
            hatch.sets = vec![HatchSet {
                spacing: 0.03,
                ..Default::default()
            }];
        }
        Self {
            id: new_id(),
            name: name.into(),
            pen,
            transform: Matrix::default(),
            hatch,
            visible: true,
            locked: false,
            mark_enabled: true,
            kind,
        }
    }

    pub fn apply_transform(&mut self, m: Matrix) {
        self.transform = m.then_inner(self.transform);
    }

    /// A copy with new ids, also for the objects inside a group.
    pub fn duplicate(&self) -> Self {
        fn renew(e: &mut Entity) {
            e.id = new_id();
            if let Kind::Group(grp) = &mut e.kind {
                grp.children.iter_mut().for_each(renew);
            }
        }
        let mut e = self.clone();
        renew(&mut e);
        e
    }

    /// Every text and code content, also inside groups.
    pub fn each_text(&mut self, change: &mut dyn FnMut(&mut String)) {
        match &mut self.kind {
            Kind::Text(t) => change(&mut t.text),
            Kind::Barcode(b) => change(&mut b.data),
            Kind::Group(grp) => grp.children.iter_mut().for_each(|c| c.each_text(change)),
            _ => {}
        }
    }

    /// The ids of this object and of all inside it.
    pub fn ids(&self) -> Vec<&str> {
        let mut out = vec![self.id.as_str()];
        if let Kind::Group(grp) = &self.kind {
            out.extend(grp.children.iter().flat_map(Entity::ids));
        }
        out
    }

    /// Closed shapes can be filled with hatch lines.
    pub fn can_hatch(&self) -> bool {
        match &self.kind {
            Kind::Spiral(_) | Kind::Point(_) | Kind::Image(_) => false,
            Kind::Text(t) => !t.is_single_line(),
            _ => true,
        }
    }

    /// Outlines before the object's own transform.
    fn local_shape(&self, ctx: &Context) -> Result<Shape> {
        let tol = ctx.tol();
        Ok(match &self.kind {
            Kind::Path(p) => p.polylines.iter().filter(|l| !l.is_empty()).cloned().collect(),
            Kind::Rect(r) => vec![g::rect(r.x, r.y, r.w, r.h, r.corner_radius, tol)],
            Kind::Ellipse(e) if e.sweep.abs() >= 360.0 => {
                vec![g::ellipse(e.cx, e.cy, e.rx, e.ry, tol)]
            }
            Kind::Ellipse(e) => vec![
                g::Arc {
                    center: [e.cx, e.cy],
                    rx: e.rx,
                    ry: e.ry,
                    start: e.start,
                    sweep: e.sweep,
                    rotation: 0.0,
                }
                .points(tol),
            ],
            Kind::Polygon(p) => vec![g::polygon(p.cx, p.cy, p.radius, p.sides, p.star_ratio)],
            Kind::Spiral(s) => {
                let p = g::spiral(s.cx, s.cy, s.r_outer, s.r_inner, s.pitch);
                if p.is_empty() { vec![] } else { vec![p] }
            }
            Kind::Point(p) => p.points.iter().map(|&q| vec![q]).collect(),
            Kind::Text(t) => text::render(&ctx.vars.expand(&t.text)?, t, tol)?,
            Kind::Barcode(b) => b.shape(&ctx.vars.expand(&b.data)?, tol)?,
            Kind::Image(i) => vec![g::rect(0.0, 0.0, i.width_mm, i.height_mm()?, 0.0, tol)],
            Kind::Group(grp) => {
                let mut out = Shape::new();
                for c in &grp.children {
                    out.extend(c.shape(ctx)?);
                }
                out
            }
        })
    }

    /// Outlines in field coordinates; a picture gives its frame.
    pub fn shape(&self, ctx: &Context) -> Result<Shape> {
        Ok(self.transform.apply_shape(&self.local_shape(ctx)?))
    }

    pub fn bounds(&self, ctx: &Context) -> Result<Option<Bounds>> {
        Ok(Bounds::of(self.shape(ctx)?.iter().flatten()))
    }

    /// Lines to mark on pass number `pass` (0 = first), outline and hatch in the chosen order.
    pub fn toolpaths(&self, ctx: &Context, pass: u32) -> Result<Vec<Toolpath>> {
        match &self.kind {
            Kind::Image(i) => {
                let mut lines = if i.is_grey() { Lines::Grey(i.grey_rows()?) } else { Lines::Raster(i.raster_lines()?) };
                lines.transform(&self.transform);
                return Ok(vec![(self.pen, lines)]);
            }
            Kind::Point(_) => return Ok(vec![(self.pen, Lines::Polys(self.shape(ctx)?))]),
            Kind::Group(grp) if !grp.hatch_as_one => {
                let mut out = Vec::new();
                // the group's own scale changes the drawing, but not the width of the laser line
                let scale = self.transform.determinant().abs().sqrt();
                let mut ctx = ctx.clone();
                ctx.line_widths.iter_mut().for_each(|w| *w /= scale.max(1e-6));
                for c in grp.children.iter().filter(|c| c.mark_enabled) {
                    for (pen, mut lines) in c.toolpaths(&ctx, pass)? {
                        lines.transform(&self.transform);
                        out.push((pen, lines));
                    }
                }
                return Ok(out);
            }
            _ => {}
        }
        let shape = self.shape(ctx)?;
        let mut out: Vec<Toolpath> = Vec::new();
        let hatched = self.hatch.enabled && self.can_hatch();
        // codes have their own setting for this ("module shrink")
        let width = ctx.line_widths.get(self.pen).copied().unwrap_or(0.0);
        let sharp = (hatched && width > 1e-3 && !matches!(self.kind, Kind::Barcode(_))).then(|| {
            let widest = self.hatch.sets.iter().filter(|s| s.enabled).map(|s| s.spacing).fold(0.0, f64::max);
            Sharp::new(&shape, width, if self.hatch.mark_outline { 0.0 } else { widest })
        });
        if hatched {
            let fill = self.hatch.generate(&shape, pass, sharp.as_ref())?;
            out.extend(
                fill.into_iter()
                    .map(|(pen, l)| (pen.unwrap_or(self.pen), Lines::Polys(l))),
            );
        }
        if !hatched || self.hatch.mark_outline || sharp.is_some() {
            let outline = match sharp {
                Some(s) if self.hatch.mark_outline => s.outline,
                Some(s) => s.thin, // too thin for a fill line
                None => shape.into_iter().filter(|p| p.len() >= 2).collect(),
            };
            let at = if hatched && !self.hatch.outline_first {
                out.len()
            } else {
                0
            };
            out.insert(at, (self.pen, Lines::Polys(outline)));
        }
        out.retain(|(_, l)| !l.is_empty());
        Ok(out)
    }

    /// True when the object changes with every mark (serial numbers, data-file lines).
    pub fn uses_mark_count(&self) -> bool {
        match &self.kind {
            Kind::Text(t) => uses_mark_count(&t.text),
            Kind::Barcode(b) => uses_mark_count(&b.data),
            Kind::Group(grp) => grp.children.iter().any(Self::uses_mark_count),
            _ => false,
        }
    }

    /// Pens used by this object, its hatch and everything inside it.
    pub fn pens(&self, out: &mut std::collections::BTreeSet<usize>) {
        out.insert(self.pen);
        out.extend(self.hatch.sets.iter().filter_map(|s| s.pen));
        if let Kind::Group(grp) = &self.kind {
            grp.children.iter().for_each(|c| c.pens(out));
        }
    }
}

impl BarcodeParams {
    fn shape(&self, data: &str, tol: f64) -> Result<Shape> {
        let m = barcode::encode(&self.barcode_type, data, &self.ecl)?;
        let two_d = barcode::is_2d(&self.barcode_type);
        let (cols, s) = (m[0].len(), self.module_shrink);
        let row_h = if two_d { self.module } else { self.bar_height };
        let sy = if two_d { s } else { 0.0 };
        let total_h = m.len() as f64 * row_h;
        let width = cols as f64 * self.module;
        let mut out = Shape::new();
        for (r, row) in m.iter().enumerate() {
            let top = total_h - r as f64 * row_h;
            let mut c = 0;
            while c < cols {
                let start = c;
                while c < cols && row[c] {
                    c += 1;
                }
                if c == start {
                    c += 1;
                    continue;
                }
                let (x0, x1) = (start as f64 * self.module + s, c as f64 * self.module - s);
                let (y0, y1) = (top - row_h + sy, top - sy);
                if x1 > x0 && y1 > y0 {
                    out.push(g::rect(x0, y0, x1 - x0, y1 - y0, 0.0, tol));
                }
            }
        }
        if !two_d && self.human_readable {
            let label = TextParams {
                font: self.font.clone(),
                height: self.text_height,
                align: text::Align::Center,
                ..Default::default()
            };
            let place = Matrix::translate(width / 2.0, -self.text_height * 1.4);
            out.extend(place.apply_shape(&text::render(data, &label, tol)?));
        }
        if self.invert {
            let q = f64::from(self.quiet_zone) * self.module;
            let b = Bounds::of(out.iter().flatten()).unwrap_or(Bounds {
                x0: 0.0,
                y0: 0.0,
                x1: width,
                y1: total_h,
            });
            let (x0, y0) = (b.x0.min(0.0) - q, b.y0.min(0.0) - q);
            let (x1, y1) = (b.x1.max(width) + q, b.y1.max(total_h) + q);
            out.insert(0, g::rect(x0, y0, x1 - x0, y1 - y0, 0.0, tol));
        }
        Ok(out)
    }
}
