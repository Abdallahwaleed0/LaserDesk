//! Reader for EZCAD2 .ezd files (JCZ). The format is not documented; this follows what real files contain.
//!
//! * 0x000 "EZCADUNI" in UTF-16LE
//! * 0x158 seven u32 offsets: preview, ?, pens, fonts, ?, objects, ?
//! * pens: u32 count, u32 offset of the first pen, then one field block per pen
//! * objects: a Huffman-packed stream: u32 raw length, ?, packed length, ?, ?; u16 symbol count;
//!   symbols as (u8 symbol, u32 code, u16 bit length); then the bits, highest first.
//!
//! Inside the object stream everything is made of field blocks: u32 count, then count x (u32 length, bytes).
//! An object is a u32 type, a block of 15 header fields (pen, type, flags, name, ...) and a body that depends on the type.

use crate::entity::{Entity, GroupParams, Kind, PathParams, RectParams};
use crate::geometry::{self as g, Matrix, Poly, Pt, Shape};
use crate::hatch::{HatchSet, HatchSettings};
use crate::pens::Pen;
use crate::raster::ImageParams;
use crate::{Error, Result, err};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::Arc;

const CURVE: u32 = 0x1;
const RECT: u32 = 0x3;
const GROUP: u32 = 0x10;
const HATCH: u32 = 0x20;
const BITMAP: u32 = 0x40;
const TEXT: u32 = 0x800;
const OFFSETS: usize = 0x158;
const MAX_RAW: usize = 200_000_000;
const TOL: f64 = 0.01;

pub fn is_ezd(data: &[u8]) -> bool {
    let magic = "EZCADUNI".encode_utf16().flat_map(u16::to_le_bytes);
    data.len() >= 16 && data.iter().copied().take(16).eq(magic)
}

/// The marking parameters EZCAD keeps for one pen.
#[derive(Debug, Clone, PartialEq)]
pub struct EzdPen {
    pub color: String,
    pub loop_count: u32,
    pub speed: f64,
    pub power: f64,
    /// kHz
    pub frequency: f64,
    pub laser_on_delay: f64,
    pub laser_off_delay: f64,
    pub end_delay: f64,
    pub jump_speed: f64,
    pub jump_delay_min: f64,
    pub jump_delay_max: f64,
}

#[derive(Debug, Default)]
pub struct EzdFile {
    /// At the place they have in EZCAD (mm, Y up).
    pub entities: Vec<Entity>,
    pub pens: Vec<EzdPen>,
    /// Kinds of objects LaserDesk has no use for, and how many of each.
    pub skipped: BTreeMap<String, usize>,
}

/// Copy the pens of an EZCAD file that the drawing uses. Returns how many were copied.
pub fn apply_pens(from: &[EzdPen], entities: &[Entity], pens: &mut [Pen]) -> usize {
    let mut used = BTreeSet::new();
    entities.iter().for_each(|e| e.pens(&mut used));
    let mut n = 0;
    for (i, src) in from.iter().enumerate().filter(|(i, _)| used.contains(i)) {
        let Some(p) = pens.get_mut(i) else { continue };
        p.color.clone_from(&src.color);
        p.loop_count = src.loop_count;
        p.speed = src.speed;
        p.power = src.power;
        p.frequency = src.frequency;
        p.laser_on_delay = src.laser_on_delay;
        p.laser_off_delay = src.laser_off_delay;
        p.end_delay = src.end_delay;
        p.jump_speed = src.jump_speed;
        p.jump_delay_min = src.jump_delay_min;
        p.jump_delay_max = src.jump_delay_max;
        n += 1;
    }
    n
}

// ---------------------------------------------------------------- bytes

fn u32_at(b: &[u8], p: usize) -> Result<u32> {
    match b.get(p..p + 4) {
        Some(s) => Ok(u32::from_le_bytes([s[0], s[1], s[2], s[3]])),
        None => err("This EZCAD file ends too early"),
    }
}

fn int(f: &[u8], default: i32) -> i32 {
    match f.len() {
        4 => i32::from_le_bytes([f[0], f[1], f[2], f[3]]),
        2 => i32::from(u16::from_le_bytes([f[0], f[1]])),
        _ => default,
    }
}

fn num(f: &[u8], default: f64) -> f64 {
    f.try_into().map_or(default, f64::from_le_bytes)
}

fn point(f: &[u8]) -> Pt {
    if f.len() == 16 { [num(&f[..8], 0.0), num(&f[8..], 0.0)] } else { [0.0, 0.0] }
}

fn string(f: &[u8]) -> String {
    let units: Vec<u16> = f.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).take_while(|&u| u != 0).collect();
    String::from_utf16(&units).unwrap_or_default()
}

struct Reader<'a> {
    b: &'a [u8],
    p: usize,
}

impl<'a> Reader<'a> {
    fn u32(&mut self) -> Result<u32> {
        let v = u32_at(self.b, self.p)?;
        self.p += 4;
        Ok(v)
    }

    fn take(&mut self, n: usize) -> Result<&'a [u8]> {
        let end = self.p.checked_add(n).filter(|&e| e <= self.b.len());
        let Some(end) = end else { return err("This EZCAD file ends too early") };
        let s = &self.b[self.p..end];
        self.p = end;
        Ok(s)
    }

    fn block(&mut self, max: u32) -> Result<Vec<&'a [u8]>> {
        let n = self.u32()?;
        if n > max {
            return err("This EZCAD file is damaged (bad field count)");
        }
        (0..n)
            .map(|_| {
                let len = self.u32()? as usize;
                self.take(len)
            })
            .collect()
    }
}

/// The object stream, unpacked.
fn unpack(d: &[u8], o: usize) -> Result<Vec<u8>> {
    let raw_len = u32_at(d, o)? as usize;
    let packed_len = u32_at(d, o + 8)? as usize;
    let symbols = d.get(o + 20..o + 22).map(|s| usize::from(u16::from_le_bytes([s[0], s[1]])));
    let Some(symbols) = symbols else { return err("This EZCAD file ends too early") };
    if raw_len > MAX_RAW {
        return err("This EZCAD file is too large");
    }
    let mut p = o + 22;
    let mut codes: HashMap<(u16, u32), u8> = HashMap::new();
    let mut longest = 0;
    for _ in 0..symbols {
        let Some(s) = d.get(p..p + 7) else { return err("This EZCAD file ends too early") };
        let len = u16::from_le_bytes([s[5], s[6]]);
        if len > 0 {
            codes.insert((len, u32::from_le_bytes([s[1], s[2], s[3], s[4]])), s[0]);
            longest = longest.max(len);
        }
        p += 7;
    }
    if longest > 32 {
        return err("This EZCAD file is damaged (bad code table)");
    }
    let data = d.get(p..).map_or(&[][..], |rest| &rest[..packed_len.min(rest.len())]);
    // codes of up to 12 bits are found in one step
    let quick = longest.min(12);
    let mut table = vec![(0u8, 0u16); 1 << quick];
    for (&(len, code), &sym) in &codes {
        if len <= quick && u64::from(code) < 1u64 << len {
            let lo = (code as usize) << (quick - len);
            table[lo..lo + (1 << (quick - len))].fill((sym, len));
        }
    }
    let bit = |i: usize| data.get(i >> 3).is_some_and(|b| b >> (7 - (i & 7)) & 1 == 1);
    let total = data.len() * 8;
    let mut out = Vec::with_capacity(raw_len);
    let mut pos = 0;
    while out.len() < raw_len && pos < total {
        let mut cur = 0u32;
        for k in 0..usize::from(quick) {
            cur = cur << 1 | u32::from(bit(pos + k));
        }
        let (sym, len) = table[cur as usize];
        if len > 0 {
            if pos + usize::from(len) > total {
                break;
            }
            out.push(sym);
            pos += usize::from(len);
            continue;
        }
        let mut found = false;
        for len in quick + 1..=longest {
            cur = cur << 1 | u32::from(bit(pos + usize::from(len) - 1));
            if let Some(&sym) = codes.get(&(len, cur)) {
                out.push(sym);
                pos += usize::from(len);
                found = true;
                break;
            }
        }
        if !found {
            if pos + usize::from(longest) > total {
                break;
            }
            return err("This EZCAD file is damaged (the drawing data cannot be unpacked)");
        }
    }
    Ok(out)
}

// ---------------------------------------------------------------- objects

#[derive(Default)]
struct Object {
    kind: u32,
    pen: usize,
    name: String,
    children: Vec<Object>,
    /// (closed, [(segment type, points)])
    curve: Option<(bool, Vec<(u32, Poly)>)>,
    /// x0, y0, x1, y1, corner radius
    rect: Option<[f64; 5]>,
    matrix: Option<Matrix>,
    text: String,
    hatch: Option<HatchSet>,
    bitmap: Option<Vec<u8>>,
    /// x, y, width, height
    bitmap_box: Option<[f64; 4]>,
}

fn kind_name(kind: u32) -> String {
    match kind {
        CURVE => "curve".into(),
        RECT => "rectangle".into(),
        GROUP => "group".into(),
        HATCH => "hatch".into(),
        BITMAP => "picture".into(),
        TEXT => "text".into(),
        0x2000 => "delay".into(),
        0x4000 => "wait for input".into(),
        0x8000 => "output".into(),
        k => format!("0x{k:x}"),
    }
}

fn children(r: &mut Reader, depth: u32) -> Result<Vec<Object>> {
    let n = r.u32()?;
    (0..n).map(|_| object(r, depth + 1, true)).collect()
}

fn object(r: &mut Reader, depth: u32, typed: bool) -> Result<Object> {
    if depth > 64 {
        return err("This EZCAD file has groups inside groups too many times");
    }
    let kind = if typed { Some(r.u32()?) } else { None };
    let head = r.block(100_000)?;
    if head.len() != 15 {
        return err("This EZCAD file is damaged (bad object header)");
    }
    let mut o = Object {
        kind: kind.unwrap_or_else(|| int(head[1], 0).cast_unsigned()),
        pen: usize::try_from(int(head[0], 0)).unwrap_or(0),
        name: if head[3].len() > 2 { string(head[3]) } else { String::new() },
        ..Default::default()
    };
    match o.kind {
        CURVE => {
            let segments = r.u32()?;
            let closed = r.u32()? != 0;
            let mut segs = Vec::new();
            for _ in 0..segments {
                let h = r.take(10)?;
                let kind = u32_at(h, 1)?;
                let n = u32_at(h, 6)? as usize;
                let Some(bytes) = n.checked_mul(16) else { return err("This EZCAD file is damaged (bad curve)") };
                segs.push((kind, r.take(bytes)?.chunks_exact(16).map(point).collect()));
            }
            o.curve = Some((closed, segs));
        }
        GROUP => o.children = children(r, depth)?,
        HATCH => {
            o.children = children(r, depth)?;
            let fs = r.block(100_000)?;
            let d = |i: usize, default: f64| fs.get(i).map_or(default, |f| num(f, default));
            o.hatch = Some(HatchSet {
                angle: d(4, 0.0),
                spacing: d(5, 0.05).max(0.001),
                edge_offset: d(6, 0.0),
                start_offset: d(7, 0.0),
                end_offset: d(8, 0.0),
                ..Default::default()
            });
            // the fill lines EZCAD worked out; LaserDesk makes its own
            object(r, depth + 1, false)?;
        }
        TEXT => {
            let fs = r.block(100_000)?;
            o.text = fs.get(10).map(|f| string(f)).unwrap_or_default();
            r.u32()?;
            o.children = children(r, depth)?;
        }
        RECT => {
            let fs = r.block(100_000)?;
            if fs.len() >= 3 {
                let ([x0, y0], [x1, y1]) = (point(fs[0]), point(fs[1]));
                // the corner radius is a percentage of half the short side
                let pct = num(fs[2], 0.0).clamp(0.0, 100.0);
                o.rect = Some([x0, y0, x1, y1, pct / 100.0 * (x1 - x0).abs().min((y1 - y0).abs()) / 2.0]);
            }
            if let Some(m) = fs.get(7).filter(|m| m.len() == 72) {
                let v: Vec<f64> = m.chunks_exact(8).map(|c| num(c, 0.0)).collect();
                o.matrix = Some(Matrix::new(v[0], v[1], v[3], v[4], v[6], v[7]));
            }
        }
        BITMAP => {
            let fs = r.block(100_000)?;
            if fs.len() > 5 {
                let [x, y] = point(fs[2]);
                o.bitmap_box = Some([x, y, num(fs[4], 0.0), num(fs[5], 0.0)]);
                if o.name.is_empty() {
                    let path = string(fs[0]).replace('\\', "/");
                    o.name = path.rsplit('/').next().unwrap_or_default().to_owned();
                }
            }
            if r.b.get(r.p..r.p + 2) == Some(b"BM") {
                let size = u32_at(r.b, r.p + 2)? as usize;
                o.bitmap = Some(r.take(size)?.to_vec());
            }
        }
        _ => {
            r.block(100_000)?;
        }
    }
    Ok(o)
}

fn pens(d: &[u8], o: usize) -> Vec<EzdPen> {
    let mut out = Vec::new();
    let (Ok(n), Ok(first)) = (u32_at(d, o), u32_at(d, o + 4)) else { return out };
    if n > 256 || first as usize >= d.len() {
        return out;
    }
    let mut r = Reader { b: d, p: first as usize };
    for _ in 0..n {
        let Ok(fs) = r.block(1000) else { break };
        if fs.len() < 15 {
            break;
        }
        let colour = int(fs[0], 0);
        out.push(EzdPen {
            color: format!("#{:02x}{:02x}{:02x}", colour & 0xff, colour >> 8 & 0xff, colour >> 16 & 0xff),
            loop_count: int(fs[4], 1).max(1).cast_unsigned(),
            speed: num(fs[5], 500.0),
            power: num(fs[6], 50.0),
            frequency: f64::from(int(fs[7], 20000)) / 1000.0,
            laser_on_delay: int(fs[9], 300).into(),
            laser_off_delay: int(fs[10], 100).into(),
            end_delay: int(fs[11], 300).into(),
            jump_speed: num(fs[12], 4000.0),
            jump_delay_min: int(fs[13], 100).into(),
            jump_delay_max: int(fs[14], 400).into(),
        });
    }
    out
}

// ---------------------------------------------------------------- conversion

fn near(a: Pt, b: Pt) -> bool {
    (a[0] - b[0]).abs() <= 1e-8 + 1e-5 * b[0].abs() && (a[1] - b[1]).abs() <= 1e-8 + 1e-5 * b[1].abs()
}

fn curve_lines(o: &Object) -> Shape {
    let Some((closed, segs)) = &o.curve else { return Shape::new() };
    let mut poly = Poly::new();
    let mut add = |pts: &[Pt]| {
        let skip = usize::from(poly.last().zip(pts.first()).is_some_and(|(a, b)| near(*a, *b)));
        poly.extend_from_slice(&pts[skip.min(pts.len())..]);
    };
    for (kind, pts) in segs {
        if *kind == 3 && pts.len() >= 4 {
            for k in (0..pts.len() - 3).step_by(3) {
                let mut part = vec![pts[k]];
                g::cubic_to(&mut part, pts[k + 1], pts[k + 2], pts[k + 3], TOL);
                add(&part);
            }
        } else {
            add(pts);
        }
    }
    if *closed && poly.len() > 2 && !near(poly[0], poly[poly.len() - 1]) {
        poly.push(poly[0]);
    }
    if poly.is_empty() { Shape::new() } else { vec![poly] }
}

/// Every outline inside an object, for fills and the outlines of text.
fn outlines(o: &Object) -> Shape {
    if o.kind == CURVE {
        return curve_lines(o);
    }
    let mut out = Shape::new();
    if let (RECT, Some([x0, y0, x1, y1, radius])) = (o.kind, o.rect) {
        let poly = g::rect(x0.min(x1), y0.min(y1), (x1 - x0).abs(), (y1 - y0).abs(), radius, TOL);
        out.push(match o.matrix {
            Some(m) => poly.into_iter().map(|p| m.apply(p)).collect(),
            None => poly,
        });
    }
    out.extend(o.children.iter().flat_map(outlines));
    out
}

fn path(shape: Shape, name: &str, pen: usize) -> Entity {
    Entity::new(Kind::Path(PathParams { polylines: Arc::new(shape) }), name, pen)
}

struct Convert {
    dpi: f64,
    skipped: BTreeMap<String, usize>,
}

impl Convert {
    fn skip(&mut self, what: String) -> Option<Entity> {
        *self.skipped.entry(what).or_default() += 1;
        None
    }

    fn entity(&mut self, o: &Object) -> Option<Entity> {
        let name = o.name.trim();
        let named = |default: &str| if name.is_empty() { default.to_owned() } else { name.to_owned() };
        match o.kind {
            CURVE => Some(curve_lines(o)).filter(|s| !s.is_empty()).map(|s| path(s, &named("Curve"), o.pen)),
            RECT if o.rect.is_some() => {
                let [x0, y0, x1, y1, radius] = o.rect?;
                let rect = RectParams {
                    x: x0.min(x1),
                    y: y0.min(y1),
                    w: (x1 - x0).abs(),
                    h: (y1 - y0).abs(),
                    corner_radius: radius.max(0.0),
                };
                let mut e = Entity::new(Kind::Rect(rect), named("Rectangle"), o.pen);
                if let Some(m) = o.matrix {
                    e.apply_transform(m);
                }
                Some(e)
            }
            GROUP => {
                let children: Vec<Entity> = o.children.iter().filter_map(|c| self.entity(c)).collect();
                let group = GroupParams { children, hatch_as_one: false };
                (!group.children.is_empty()).then(|| Entity::new(Kind::Group(group), named("Group"), o.pen))
            }
            HATCH => {
                let shape: Shape = o.children.iter().flat_map(outlines).collect();
                if shape.is_empty() {
                    return None;
                }
                let mut e = path(shape, &named("Hatch"), o.pen);
                if let Some(set) = &o.hatch {
                    e.hatch = HatchSettings {
                        enabled: true,
                        mark_outline: true,
                        outline_first: false,
                        sets: vec![set.clone()],
                    };
                }
                Some(e)
            }
            TEXT => {
                let mut parts = Vec::new();
                for c in &o.children {
                    if c.kind == HATCH {
                        parts.extend(self.entity(c));
                    } else {
                        let shape = outlines(c);
                        if !shape.is_empty() {
                            parts.push(path(shape, "Outline", o.pen));
                        }
                    }
                }
                let label = if o.text.is_empty() { named("Text") } else { o.text.clone() };
                let label: String = label.replace(['\r', '\n'], " ").trim().chars().take(40).collect();
                let mut e = match parts.len() {
                    0 => return None,
                    1 => parts.remove(0),
                    _ => Entity::new(Kind::Group(GroupParams { children: parts, hatch_as_one: false }), "", o.pen),
                };
                e.name = format!("Text: {label}");
                e.pen = o.pen;
                Some(e)
            }
            BITMAP if o.bitmap.is_some() => {
                let Ok(mut img) = ImageParams::from_file(o.bitmap.as_deref()?, self.dpi) else {
                    return self.skip("picture".into());
                };
                let [x, y, w, h] = o.bitmap_box.unwrap_or([0.0, 0.0, 20.0, 20.0]);
                img.width_mm = w.max(0.01);
                let own = img.height_mm().unwrap_or(0.0);
                let stretch = if own > 1e-9 && h > 0.0 { h / own } else { 1.0 };
                let mut e = Entity::new(Kind::Image(img), named("Picture"), o.pen);
                let mut m = Matrix::translate(x, y);
                if (stretch - 1.0).abs() > 1e-3 {
                    m = m.then_inner(Matrix::scale(1.0, stretch));
                }
                e.apply_transform(m);
                Some(e)
            }
            k => self.skip(kind_name(k)),
        }
    }
}

/// Read an EZCAD file. `picture_dpi` is the marking resolution for pictures inside it.
pub fn read(d: &[u8], picture_dpi: f64) -> Result<EzdFile> {
    if !is_ezd(d) {
        return err("This is not an EZCAD file");
    }
    if d.len() < OFFSETS + 28 {
        return err("This EZCAD file is too short");
    }
    let raw = unpack(d, u32_at(d, OFFSETS + 20)? as usize)?;
    let mut r = Reader { b: &raw, p: 0 };
    let mut objects = Vec::new();
    while r.p + 4 < raw.len() {
        objects.push(object(&mut r, 0, true)?);
    }
    let mut c = Convert { dpi: picture_dpi, skipped: BTreeMap::new() };
    let entities = objects.iter().filter_map(|o| c.entity(o)).collect();
    Ok(EzdFile {
        entities,
        pens: pens(d, u32_at(d, OFFSETS + 8)? as usize),
        skipped: c.skipped,
    })
}

/// Turn .ezd files into LaserDesk projects in the folder `to`.
/// Gives (file name, what happened) for every file; a project that is there already is never overwritten.
pub fn convert_files(files: &[std::path::PathBuf], to: &std::path::Path, picture_dpi: f64) -> Vec<(String, Result<String>)> {
    let one = |p: &std::path::Path| -> Result<String> {
        let data = std::fs::read(p).map_err(|e| Error(format!("could not be opened: {e}")))?;
        let file = read(&data, picture_dpi)?;
        if file.entities.is_empty() {
            return err("there is nothing to mark in this file");
        }
        let mut doc = crate::document::Document::default();
        let pens = apply_pens(&file.pens, &file.entities, &mut doc.pens);
        let count = file.entities.len();
        let left: usize = file.skipped.values().sum();
        doc.entities = file.entities;
        let target = to.join(p.file_stem().unwrap_or_default()).with_extension("gfm");
        if target.exists() {
            return err(format!("{} is there already", target.file_name().unwrap_or_default().to_string_lossy()));
        }
        doc.save(&target)?;
        let mut note = format!("{count} objects, {pens} pens");
        if left > 0 {
            note += &format!(", {left} left out");
        }
        Ok(note)
    };
    files.iter().map(|p| (p.file_name().unwrap_or_default().to_string_lossy().into_owned(), one(p))).collect()
}
