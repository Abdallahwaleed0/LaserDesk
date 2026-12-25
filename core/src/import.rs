//! Import of drawings and pictures.

use crate::document::Document;
use crate::entity::{Entity, Kind, PathParams};
use crate::geometry::{self as g, Bounds, Matrix, Poly, Pt, Shape};
use crate::raster::{ImageParams, PictureOptions};
use crate::{Error, Result, err};
use std::collections::{BTreeMap, HashMap};
use std::path::Path;
use std::sync::Arc;

pub const PICTURES: [&str; 8] = ["png", "jpg", "jpeg", "bmp", "gif", "tif", "tiff", "webp"];
mod more;

pub const DRAWINGS: [&str; 6] = ["svg", "dxf", "ezd", "plt", "hpgl", "ai"];

#[derive(Debug, Default)]
pub struct Imported {
    pub entities: Vec<Entity>,
    /// Things in the file that were left out, for the user to know.
    pub warnings: Vec<String>,
    /// The marking parameters of an EZCAD file, by pen number.
    pub ezd_pens: Vec<crate::ezd::EzdPen>,
}

/// Read a file and centre it in the field. Projects keep their own layout.
pub fn import(path: &Path, pen: usize, picture_dpi: f64) -> Result<Imported> {
    import_file(path, pen, picture_dpi, true)
}

pub fn import_file(path: &Path, pen: usize, picture_dpi: f64, center: bool) -> Result<Imported> {
    import_with(path, pen, &PictureOptions { marking_dpi: picture_dpi, ..Default::default() }, center)
}

/// `center` false keeps the place the drawing has in its file.
pub fn import_with(path: &Path, pen: usize, pictures: &PictureOptions, center: bool) -> Result<Imported> {
    let picture_dpi = pictures.marking_dpi;
    let ext = path.extension().unwrap_or_default().to_string_lossy().to_ascii_lowercase();
    let base = path.file_stem().unwrap_or_default().to_string_lossy().into_owned();
    let read = || std::fs::read(path).map_err(|e| Error(format!("{} could not be opened: {e}", path.display())));
    let mut out = match ext.as_str() {
        "gfm" => {
            let doc = Document::load(path)?;
            return Ok(Imported {
                entities: doc.entities.iter().map(Entity::duplicate).collect(),
                ..Default::default()
            });
        }
        "svg" => layers(svg(&read()?)?, &base, pen),
        "dxf" => layers(dxf(&read()?)?, &base, pen),
        "plt" | "hpgl" | "hpg" => layers(more::plt(&read()?)?, &base, pen),
        "ai" => layers(more::ai(&read()?)?, &base, pen),
        e if PICTURES.contains(&e) => {
            let img = ImageParams::from_file_with(&read()?, pictures)?;
            Imported {
                entities: vec![Entity::new(Kind::Image(img), base, pen)],
                ..Default::default()
            }
        }
        "ezd" => {
            // EZCAD drawings stay where they were on the field
            let file = crate::ezd::read(&read()?, picture_dpi)?;
            if file.entities.is_empty() {
                return err("There is nothing to mark in this EZCAD file");
            }
            return Ok(Imported {
                entities: file.entities,
                warnings: file.skipped.into_iter().map(|(what, n)| format!("Left out: {what} ({n})")).collect(),
                ezd_pens: file.pens,
            });
        }
        _ => return err(format!("LaserDesk cannot import .{ext} files")),
    };
    if out.entities.is_empty() {
        return err("There is nothing to mark in this file");
    }
    let ctx = crate::entity::Context::default();
    let mut all = None;
    for e in &out.entities {
        all = Bounds::union(all, e.bounds(&ctx)?);
    }
    if let Some(b) = all.filter(|_| center) {
        let [x, y] = b.center();
        for e in &mut out.entities {
            e.apply_transform(Matrix::translate(-x, -y));
        }
    }
    Ok(out)
}

#[derive(Default)]
struct Drawing {
    /// (layer or colour, outlines) in file order
    layers: Vec<(String, Shape)>,
    skipped: BTreeMap<String, usize>,
}

impl Drawing {
    fn add(&mut self, layer: &str, p: Poly) {
        if p.is_empty() {
            return;
        }
        match self.layers.iter_mut().find(|(l, _)| l == layer) {
            Some((_, s)) => s.push(p),
            None => self.layers.push((layer.into(), vec![p])),
        }
    }

    fn skip(&mut self, what: &str) {
        *self.skipped.entry(what.into()).or_default() += 1;
    }
}

fn layers(d: Drawing, base: &str, pen: usize) -> Imported {
    let entities = d.layers.into_iter().enumerate().map(|(i, (layer, shape))| {
        let polylines = Arc::new(shape);
        Entity::new(Kind::Path(PathParams { polylines }), format!("{base} [{layer}]"), (pen + i).min(255))
    });
    Imported {
        entities: entities.collect(),
        warnings: d.skipped.into_iter().map(|(what, n)| format!("Left out: {what} ({n})")).collect(),
        ezd_pens: Vec::new(),
    }
}

// ---------------------------------------------------------------- SVG

fn svg(data: &[u8]) -> Result<Drawing> {
    let fonts = usvg::FontdbResolver::system();
    let resolvers = usvg::Resolvers {
        font: &fonts,
        ..Default::default()
    };
    let tree = usvg::Tree::from_data(data, &usvg::Options::default(), &resolvers).map_err(|e| Error(format!("This SVG file could not be read: {e}")))?;
    // SVG units are 1/96 inch with Y down
    let k = 25.4 / 96.0;
    let page = Matrix::new(k, 0.0, 0.0, -k, 0.0, f64::from(tree.size().height()) * k);
    let mut out = Drawing::default();
    svg_group(tree.root(), page, &mut out);
    Ok(out)
}

fn svg_group(group: &usvg::Group, page: Matrix, out: &mut Drawing) {
    if group.clip_path().is_some() || group.mask().is_some() {
        out.skip("clipping (the full shapes were imported)");
    }
    for node in group.children() {
        match node {
            usvg::Node::Group(g) => svg_group(g, page, out),
            usvg::Node::Text(t) => svg_group(t.flattened(), page, out),
            usvg::Node::Image(_) => out.skip("pictures inside the drawing"),
            usvg::Node::Path(p) if p.is_visible() => {
                let paint = p.stroke().map(usvg::Stroke::paint).or(p.fill().map(usvg::Fill::paint));
                let colour = match paint {
                    Some(usvg::Paint::Color(c)) => format!("#{:02x}{:02x}{:02x}", c.red, c.green, c.blue),
                    _ => "#000000".into(),
                };
                let t = p.abs_transform();
                let m = Matrix::from([t.sx, t.ky, t.kx, t.sy, t.tx, t.ty].map(f64::from));
                svg_path(p.data(), page.then_inner(m), |poly| out.add(&colour, poly));
            }
            usvg::Node::Path(_) => {}
        }
    }
}

fn svg_path(path: &usvg::tiny_skia_path::Path, m: Matrix, mut add: impl FnMut(Poly)) {
    use usvg::tiny_skia_path::PathSegment as S;
    let at = |p: usvg::tiny_skia_path::Point| m.apply([p.x.into(), p.y.into()]);
    let mut cur = Poly::new();
    for seg in path.segments() {
        match seg {
            S::MoveTo(p) => {
                let done = std::mem::replace(&mut cur, vec![at(p)]);
                if done.len() > 1 {
                    add(done);
                }
            }
            S::LineTo(p) => cur.push(at(p)),
            S::QuadTo(a, p) => g::quad_to(&mut cur, at(a), at(p), g::TOLERANCE),
            S::CubicTo(a, b, p) => g::cubic_to(&mut cur, at(a), at(b), at(p), g::TOLERANCE),
            S::Close => {
                if let Some(&start) = cur.first() {
                    let mut done = std::mem::replace(&mut cur, vec![start]);
                    if done.last() != Some(&start) {
                        done.push(start);
                    }
                    if done.len() > 2 {
                        add(done);
                    }
                }
            }
        }
    }
    if cur.len() > 1 {
        add(cur);
    }
}

// ---------------------------------------------------------------- DXF

#[derive(Default, Clone)]
struct Item {
    kind: String,
    tags: Vec<(i32, String)>,
}

impl Item {
    fn all(&self, code: i32) -> Vec<f64> {
        self.tags.iter().filter(|t| t.0 == code).filter_map(|t| t.1.parse().ok()).collect()
    }

    fn num(&self, code: i32, default: f64) -> f64 {
        self.tags.iter().find(|t| t.0 == code).and_then(|t| t.1.parse().ok()).unwrap_or(default)
    }

    fn text(&self, code: i32, default: &str) -> String {
        self.tags.iter().find(|t| t.0 == code).map_or(default.into(), |t| t.1.clone())
    }

    fn point(&self, code: i32) -> Pt {
        [self.num(code, 0.0), self.num(code + 10, 0.0)]
    }

    fn is_closed(&self) -> bool {
        self.num(70, 0.0) as i64 & 1 == 1
    }
}

struct Dxf {
    blocks: HashMap<String, Vec<Item>>,
    tol: f64,
    unit: Matrix,
    out: Drawing,
}

fn dxf(data: &[u8]) -> Result<Drawing> {
    if data.starts_with(b"AutoCAD Binary DXF") {
        return err("This is a binary DXF. Save it as an ASCII (text) DXF and import it again");
    }
    let text = String::from_utf8_lossy(data);
    let mut lines = text.lines();
    let mut section = String::new();
    let mut unit = 1.0;
    let mut variable = String::new();
    let mut blocks: HashMap<String, Vec<Item>> = HashMap::new();
    let mut block: Option<String> = None;
    let mut entities: Vec<Item> = Vec::new();
    let mut in_header = false; // reading the tags of BLOCK itself
    while let (Some(code), Some(value)) = (lines.next(), lines.next()) {
        let (Ok(code), value) = (code.trim().parse::<i32>(), value.trim()) else {
            return err("This DXF file is damaged");
        };
        if code == 0 {
            in_header = false;
            match value {
                "SECTION" => section = "?".into(),
                "ENDSEC" => section.clear(),
                "BLOCK" => {
                    block = None;
                    in_header = true;
                }
                "ENDBLK" => block = None,
                kind => {
                    let item = Item {
                        kind: kind.into(),
                        ..Default::default()
                    };
                    match (section.as_str(), &block) {
                        ("ENTITIES", _) => entities.push(item),
                        ("BLOCKS", Some(b)) => blocks.entry(b.clone()).or_default().push(item),
                        _ => {}
                    }
                }
            }
        } else if section == "?" && code == 2 {
            section = value.into();
        } else if section == "HEADER" {
            if code == 9 {
                variable = value.into();
            } else if variable == "$INSUNITS" && code == 70 {
                unit = match value.parse().unwrap_or(0) {
                    1 => 25.4,
                    2 => 304.8,
                    5 => 10.0,
                    6 => 1000.0,
                    8 => 0.000_025_4,
                    9 => 0.0254,
                    10 => 914.4,
                    _ => 1.0,
                };
            }
        } else if in_header {
            if code == 2 && block.is_none() {
                block = Some(value.into());
            }
        } else {
            let list = match (section.as_str(), &block) {
                ("ENTITIES", _) => Some(&mut entities),
                ("BLOCKS", Some(b)) => blocks.get_mut(b),
                _ => None,
            };
            if let Some(item) = list.and_then(|l| l.last_mut()) {
                item.tags.push((code, value.into()));
            }
        }
    }
    let mut d = Dxf {
        blocks,
        tol: g::TOLERANCE / unit,
        unit: Matrix::scale(unit, unit),
        out: Drawing::default(),
    };
    d.items(&entities, Matrix::default(), "0", 0);
    Ok(d.out)
}

impl Dxf {
    fn items(&mut self, items: &[Item], m: Matrix, parent: &str, depth: u32) {
        let mut i = 0;
        while i < items.len() {
            let e = &items[i];
            i += 1;
            let mut layer = e.text(8, "0");
            if layer == "0" {
                layer = parent.into(); // layer 0 inside a block takes the layer of the insert
            }
            let shape = match e.kind.as_str() {
                "POLYLINE" => {
                    let n = items[i..].iter().take_while(|v| v.kind == "VERTEX").count();
                    let v = items[i..i + n].iter().map(|v| (v.point(10), v.num(42, 0.0))).collect::<Vec<_>>();
                    i += n;
                    self.bulged(&v, e.is_closed())
                }
                "LWPOLYLINE" => {
                    let mut v: Vec<(Pt, f64)> = Vec::new();
                    for (code, val) in &e.tags {
                        let val = val.parse().unwrap_or(0.0);
                        match (code, v.last_mut()) {
                            (10, _) => v.push(([val, 0.0], 0.0)),
                            (20, Some(p)) => p.0[1] = val,
                            (42, Some(p)) => p.1 = val,
                            _ => {}
                        }
                    }
                    self.bulged(&v, e.is_closed())
                }
                "INSERT" => {
                    let block = self.blocks.get(&e.text(2, "")).cloned();
                    if let (Some(block), true) = (block, depth < 16) {
                        let [x, y] = e.point(10);
                        let place = Matrix::translate(x, y)
                            .then_inner(Matrix::rotate(e.num(50, 0.0)))
                            .then_inner(Matrix::scale(e.num(41, 1.0), e.num(42, 1.0)));
                        self.items(&block, m.then_inner(place), &layer, depth + 1);
                    }
                    continue;
                }
                "SEQEND" | "VERTEX" | "ATTRIB" | "ATTDEF" | "VIEWPORT" => continue,
                _ => match self.simple(e) {
                    Some(p) => p,
                    None => {
                        self.out.skip(&e.kind);
                        continue;
                    }
                },
            };
            let m = self.unit.then_inner(m);
            self.out.add(&layer, shape.into_iter().map(|p| m.apply(p)).collect());
        }
    }

    fn bulged(&self, v: &[(Pt, f64)], closed: bool) -> Poly {
        let Some(first) = v.first() else { return Poly::new() };
        let mut out = vec![first.0];
        let n = if closed { v.len() } else { v.len() - 1 };
        for i in 0..n {
            g::bulge_to(&mut out, v[(i + 1) % v.len()].0, v[i].1, self.tol);
        }
        out
    }

    fn simple(&self, e: &Item) -> Option<Poly> {
        let c = e.point(10);
        let r = e.num(40, 0.0);
        Some(match e.kind.as_str() {
            "LINE" => vec![c, e.point(11)],
            "POINT" => vec![c],
            "CIRCLE" => g::ellipse(c[0], c[1], r, r, self.tol),
            "ARC" => {
                let start = e.num(50, 0.0);
                let sweep = (e.num(51, 360.0) - start).rem_euclid(360.0);
                g::Arc {
                    center: c,
                    rx: r,
                    ry: r,
                    start,
                    sweep: if sweep == 0.0 { 360.0 } else { sweep },
                    rotation: 0.0,
                }
                .points(self.tol)
            }
            "ELLIPSE" => {
                let [mx, my] = e.point(11);
                let start = e.num(41, 0.0);
                let full = std::f64::consts::TAU;
                let sweep = (e.num(42, full) - start).rem_euclid(full);
                let a = mx.hypot(my);
                g::Arc {
                    center: c,
                    rx: a,
                    ry: a * e.num(40, 1.0),
                    start: start.to_degrees(),
                    sweep: if sweep < 1e-9 { 360.0 } else { sweep.to_degrees() },
                    rotation: my.atan2(mx).to_degrees(),
                }
                .points(self.tol)
            }
            "SPLINE" => {
                let points = |x, y| e.all(x).into_iter().zip(e.all(y)).map(|(x, y)| [x, y]).collect::<Poly>();
                let ctrl = points(10, 20);
                let degree = e.num(71, 3.0) as usize;
                let p = if ctrl.len() > degree && degree > 0 {
                    b_spline(degree, &ctrl, e.all(40), e.all(41), self.tol)
                } else {
                    points(11, 21)
                };
                if e.is_closed() { g::close(p) } else { p }
            }
            "SOLID" | "TRACE" | "3DFACE" => {
                let last = if e.tags.iter().any(|t| t.0 == 13) { e.point(13) } else { e.point(12) };
                g::close(vec![c, e.point(11), last, e.point(12)])
            }
            _ => return None,
        })
    }
}

fn b_spline(degree: usize, ctrl: &[Pt], mut knots: Vec<f64>, mut weights: Vec<f64>, tol: f64) -> Poly {
    let n = ctrl.len();
    if knots.len() != n + degree + 1 {
        let inner = n - degree;
        knots = vec![0.0; degree];
        knots.extend((0..=inner).map(|i| i as f64 / inner as f64));
        knots.extend(vec![1.0; degree]);
    }
    if weights.len() != n {
        weights = vec![1.0; n];
    }
    let samples = ((g::length(ctrl) / tol.max(1e-4).sqrt() * 2.0) as usize).clamp(16, 4000);
    let (t0, t1) = (knots[degree], knots[n]);
    let mut k = degree;
    (0..samples)
        .map(|i| {
            let t = t0 + (t1 - t0) * i as f64 / (samples - 1) as f64;
            while k < n - 1 && knots[k + 1] <= t {
                k += 1;
            }
            // de Boor's algorithm on (x*w, y*w, w)
            let mut d: Vec<[f64; 3]> = (k - degree..=k)
                .map(|j| [ctrl[j][0] * weights[j], ctrl[j][1] * weights[j], weights[j]])
                .collect();
            for r in 1..=degree {
                for j in (r..=degree).rev() {
                    let i = j + k - degree;
                    let den = knots[i + degree + 1 - r] - knots[i];
                    let a = if den == 0.0 { 0.0 } else { (t - knots[i]) / den };
                    d[j] = [0, 1, 2].map(|c| (1.0 - a) * d[j - 1][c] + a * d[j][c]);
                }
            }
            let [x, y, w] = d[degree];
            let w = if w == 0.0 { 1.0 } else { w };
            [x / w, y / w]
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pairs(rows: &[(i32, &str)]) -> Vec<u8> {
        rows.iter().map(|(c, v)| format!("{c}\n{v}\n")).collect::<String>().into_bytes()
    }

    #[test]
    fn dxf_blocks_units_and_warnings() {
        let d = dxf(&pairs(&[
            (0, "SECTION"), (2, "HEADER"), (9, "$INSUNITS"), (70, "5"), (0, "ENDSEC"),
            (0, "SECTION"), (2, "BLOCKS"), (0, "BLOCK"), (8, "0"), (2, "B1"), (0, "LINE"), (8, "0"),
            (10, "0"), (20, "0"), (11, "1"), (21, "0"), (0, "ENDBLK"), (8, "0"), (0, "ENDSEC"),
            (0, "SECTION"), (2, "ENTITIES"), (0, "INSERT"), (8, "CUT"), (2, "B1"), (10, "2"), (20, "3"), (50, "90"),
            (0, "MTEXT"), (8, "T"), (1, "hello"), (0, "ENDSEC"), (0, "EOF"),
        ]))
        .unwrap();
        assert_eq!(d.layers.len(), 1);
        assert_eq!(d.layers[0].0, "CUT");
        let end = d.layers[0].1[0][1];
        assert!((end[0] - 20.0).abs() < 1e-9 && (end[1] - 40.0).abs() < 1e-9, "{end:?}");
        assert_eq!(d.skipped["MTEXT"], 1);
    }

    #[test]
    fn svg_size_and_hidden_shapes() {
        let src = br##"<svg xmlns="http://www.w3.org/2000/svg" width="50mm" height="20mm" viewBox="0 0 100 40">
            <style>.h{display:none}</style><rect width="100" height="40" stroke="#ff0000" fill="none"/>
            <rect class="h" width="10" height="10"/></svg>"##;
        let d = svg(src).unwrap();
        assert_eq!(d.layers.len(), 1);
        let b = Bounds::of(d.layers[0].1.iter().flatten()).unwrap();
        assert!((b.width() - 50.0).abs() < 0.01 && (b.height() - 20.0).abs() < 0.01, "{b:?}");
    }
}
