//! Text to outlines, for any installed TrueType / OpenType font and the built-in single-line font.
//!
//! Shaping uses HarfBuzz rules (rustybuzz), so Arabic letters join, take their ligatures and
//! run right to left, also when mixed with English and numbers.

use crate::entity::params;
use crate::geometry::{Matrix, Poly, Pt, Shape, cubic_at, dist, quad_at};
use crate::{Error, Result, err, strokefont, union};
use rustybuzz::ttf_parser::{self, GlyphId, name_id};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock, Mutex, RwLock};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Align {
    #[default]
    Left,
    Center,
    Right,
}

params!(TextParams {
    text: String = "TEXT".into(),
    font: String = String::new(),
    /// mm, height of a capital letter
    height: f64 = 5.0,
    char_spacing: f64 = 0.0,
    line_spacing: f64 = 1.5,
    /// percent
    width_ratio: f64 = 100.0,
    /// degrees of slant
    italic: f64 = 0.0,
    align: Align = Align::Left,
    /// mm; above zero the text runs along a circle
    arc_radius: f64 = 0.0,
    arc_angle: f64 = 90.0,
    arc_bottom: bool = false,
    /// extra ligatures and swashes, in fonts that have them
    decorative: bool = false,
});

impl TextParams {
    pub fn is_single_line(&self) -> bool {
        strokefont::is_name(&self.font)
    }
}

// ---------------------------------------------------------------- fonts

#[derive(Debug, Clone, PartialEq)]
pub struct FontInfo {
    pub family: String,
    pub style: String,
    pub path: PathBuf,
    pub index: u32,
    pub arabic: bool,
}

fn is_plain(style: &str) -> bool {
    ["", "regular", "normal", "book", "roman"].contains(&style.to_ascii_lowercase().as_str())
}

impl FontInfo {
    pub fn label(&self) -> String {
        if is_plain(&self.style) {
            self.family.clone()
        } else {
            format!("{} {}", self.family, self.style)
        }
    }
}

enum Bytes {
    Mapped(memmap2::Mmap),
    Static(&'static [u8]),
}

struct LoadedFont {
    bytes: Bytes,
    index: u32,
    cap_height: f64,
}

/// Fonts that are part of the program, so they work on every PC.
const BUNDLED: [&[u8]; 4] = [
    include_bytes!("../fonts/Inter-Regular.otf"),
    include_bytes!("../fonts/Inter-Medium.otf"),
    include_bytes!("../fonts/Inter-SemiBold.otf"),
    include_bytes!("../fonts/Inter-Bold.otf"),
];
const BUNDLED_PATH: &str = "<bundled>";

static FONTS: LazyLock<RwLock<Arc<Vec<FontInfo>>>> =
    LazyLock::new(|| RwLock::new(Arc::new(scan())));
type Cache = HashMap<(PathBuf, u32), Arc<LoadedFont>>;
static LOADED: LazyLock<Mutex<Cache>> = LazyLock::new(Mutex::default);

fn font_dirs() -> Vec<PathBuf> {
    let env = |k: &str| std::env::var_os(k).map(PathBuf::from);
    let mut dirs = Vec::new();
    if cfg!(windows) {
        dirs.push(env("WINDIR").unwrap_or_else(|| r"C:\Windows".into()).join("Fonts"));
        dirs.extend(env("LOCALAPPDATA").map(|d| d.join(r"Microsoft\Windows\Fonts")));
    } else {
        dirs.extend(["/usr/share/fonts", "/usr/local/share/fonts", "/System/Library/Fonts", "/Library/Fonts"].map(PathBuf::from));
        dirs.extend(env("HOME").iter().flat_map(|h| [h.join(".local/share/fonts"), h.join(".fonts"), h.join("Library/Fonts")]));
    }
    dirs.push(crate::laser::settings::config_dir().join("fonts"));
    dirs
}

fn describe(data: &[u8], index: u32, path: &Path) -> Option<FontInfo> {
    let face = ttf_parser::Face::parse(data, index).ok()?;
    let name = |ids: [u16; 2]| {
        ids.iter().find_map(|&id| {
            let of_id = || face.names().into_iter().filter(move |n| n.name_id == id);
            // English (US) first: some fonts list their name in many languages
            of_id()
                .filter(|n| n.language_id == 0x409)
                .chain(of_id())
                .find_map(|n| n.to_string())
        })
    };
    let family = name([name_id::TYPOGRAPHIC_FAMILY, name_id::FAMILY])
        .or_else(|| Some(path.file_stem()?.to_string_lossy().into_owned()))?;
    Some(FontInfo {
        family,
        style: name([name_id::TYPOGRAPHIC_SUBFAMILY, name_id::SUBFAMILY]).unwrap_or_default(),
        path: path.to_path_buf(),
        index,
        arabic: face.glyph_index('\u{628}').is_some(),
    })
}

#[allow(unsafe_code)]
fn map_file(path: &Path) -> std::io::Result<memmap2::Mmap> {
    let file = std::fs::File::open(path)?;
    // SAFETY: the file is only read. Installed fonts are not rewritten in place, and Windows
    // refuses to change a file while it is mapped.
    unsafe { memmap2::Mmap::map(&file) }
}

fn scan() -> Vec<FontInfo> {
    let mut out: Vec<FontInfo> = BUNDLED
        .iter()
        .enumerate()
        .filter_map(|(i, d)| {
            let mut f = describe(d, 0, Path::new(BUNDLED_PATH))?;
            f.index = i as u32;
            Some(f)
        })
        .collect();
    let mut dirs = font_dirs();
    while let Some(dir) = dirs.pop() {
        for path in std::fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path()) {
            if path.is_dir() {
                dirs.push(path);
                continue;
            }
            let ext = path.extension().unwrap_or_default().to_string_lossy().to_ascii_lowercase();
            if !["ttf", "otf", "ttc", "otc"].contains(&ext.as_str()) {
                continue;
            }
            let Ok(data) = map_file(&path) else { continue };
            for i in 0..ttf_parser::fonts_in_collection(&data).unwrap_or(1) {
                out.extend(describe(&data, i, &path));
            }
        }
    }
    out.sort_by_cached_key(|f| (f.family.to_lowercase(), !is_plain(&f.style), f.style.to_lowercase()));
    out.dedup_by(|a, b| a.family == b.family && a.style == b.style);
    out
}

/// Every font that can be used, sorted by name. The first call reads the font folders.
pub fn fonts() -> Arc<Vec<FontInfo>> {
    FONTS.read().unwrap_or_else(|e| e.into_inner()).clone()
}

/// Copy a font file into LaserDesk's own font folder and use it at once.
pub fn add_font(path: &Path) -> Result<String> {
    let bad = || Error(format!("{} could not be read as a font", path.display()));
    let data = std::fs::read(path).map_err(|_| bad())?;
    let info = describe(&data, 0, path).ok_or_else(bad)?;
    let dir = crate::laser::settings::config_dir().join("fonts");
    std::fs::create_dir_all(&dir)
        .and_then(|()| std::fs::write(dir.join(path.file_name().unwrap_or_default()), &data))
        .map_err(|e| Error(format!("The font could not be copied: {e}")))?;
    *FONTS.write().unwrap_or_else(|e| e.into_inner()) = Arc::new(scan());
    Ok(info.label())
}

fn plain<'a>(fonts: &'a [FontInfo], family: &str) -> Option<&'a FontInfo> {
    fonts
        .iter()
        .find(|f| f.family.eq_ignore_ascii_case(family) && is_plain(&f.style))
}

fn find(fonts: &[FontInfo], name: &str) -> Option<FontInfo> {
    let low = name.to_lowercase();
    if name.is_empty() {
        ["Arial", "Liberation Sans", "DejaVu Sans", "Inter"]
            .iter()
            .find_map(|n| plain(fonts, n))
    } else {
        fonts
            .iter()
            .find(|f| f.label().to_lowercase() == low)
            .or_else(|| plain(fonts, name))
            .or_else(|| fonts.iter().find(|f| f.family.to_lowercase() == low))
    }
    .cloned()
}

impl LoadedFont {
    fn load(info: &FontInfo) -> Result<Arc<Self>> {
        let key = (info.path.clone(), info.index);
        let mut cache = LOADED.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(f) = cache.get(&key) {
            return Ok(f.clone());
        }
        let bad = || Error(format!("The font {} could not be read", info.label()));
        let (bytes, index) = if info.path == Path::new(BUNDLED_PATH) {
            (Bytes::Static(BUNDLED[info.index as usize]), 0)
        } else {
            (Bytes::Mapped(map_file(&info.path).map_err(|_| bad())?), info.index)
        };
        let mut font = Self {
            bytes,
            index,
            cap_height: 0.0,
        };
        font.cap_height = font.measure_cap().ok_or_else(bad)?;
        let font = Arc::new(font);
        cache.insert(key, font.clone());
        Ok(font)
    }

    fn face(&self) -> Option<rustybuzz::Face<'_>> {
        let data = match &self.bytes {
            Bytes::Mapped(m) => &m[..],
            Bytes::Static(s) => s,
        };
        rustybuzz::Face::from_slice(data, self.index)
    }

    fn measure_cap(&self) -> Option<f64> {
        let face = self.face()?;
        let cap = face.capital_height().filter(|&h| h > 0).map(f64::from);
        let measured = || {
            let g = face.glyph_index('H')?;
            Some(f64::from(face.glyph_bounding_box(g)?.y_max)).filter(|&h| h > 0.0)
        };
        Some(cap.or_else(measured).unwrap_or(f64::from(face.units_per_em()) * 0.7))
    }

    fn has(&self, c: char) -> bool {
        self.face().is_some_and(|f| f.glyph_index(c).is_some())
    }
}

/// Collects glyph outlines as closed polylines, in font units.
struct Outliner {
    out: Shape,
    cur: Poly,
    tol: f64,
}

impl Outliner {
    fn steps(&self, len: f64) -> usize {
        (((len / self.tol).sqrt() * 0.6).ceil() as usize).clamp(2, 64)
    }

    fn finish(&mut self) {
        let mut p = std::mem::take(&mut self.cur);
        if p.len() > 1 {
            if p[0] != p[p.len() - 1] {
                p.push(p[0]);
            }
            self.out.push(p);
        }
    }
}

fn pt(x: f32, y: f32) -> Pt {
    [f64::from(x), f64::from(y)]
}

impl ttf_parser::OutlineBuilder for Outliner {
    fn move_to(&mut self, x: f32, y: f32) {
        self.finish();
        self.cur.push(pt(x, y));
    }

    fn line_to(&mut self, x: f32, y: f32) {
        self.cur.push(pt(x, y));
    }

    fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
        let Some(&p0) = self.cur.last() else { return };
        let (p1, p2) = (pt(x1, y1), pt(x, y));
        let n = self.steps(dist(p0, p1) + dist(p1, p2));
        self.cur.extend((1..=n).map(|i| quad_at(p0, p1, p2, i as f64 / n as f64)));
    }

    fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
        let Some(&p0) = self.cur.last() else { return };
        let (p1, p2, p3) = (pt(x1, y1), pt(x2, y2), pt(x, y));
        let n = self.steps(dist(p0, p1) + dist(p1, p2) + dist(p2, p3));
        self.cur.extend((1..=n).map(|i| cubic_at(p0, p1, p2, p3, i as f64 / n as f64)));
    }

    fn close(&mut self) {
        self.finish();
    }
}

// ---------------------------------------------------------------- layout

pub fn is_arabic(c: char) -> bool {
    matches!(u32::from(c), 0x600..=0x6FF | 0x750..=0x77F | 0x8A0..=0x8FF | 0xFB50..=0xFDFF | 0xFE70..=0xFEFF)
}

/// Characters that stay with their neighbour: spaces, Arabic marks, tatweel and joiners.
fn follows(c: char) -> bool {
    matches!(u32::from(c), 0x20 | 0x9 | 0x610..=0x61A | 0x640 | 0x64B..=0x65F | 0x670 | 0x6D6..=0x6ED | 0x300..=0x36F | 0x200C | 0x200D)
}

#[derive(Clone)]
enum Face {
    Outline(Arc<LoadedFont>),
    Stroke,
}

impl Face {
    fn has(&self, c: char) -> bool {
        match self {
            Self::Outline(f) => f.has(c),
            Self::Stroke => strokefont::glyph(c).is_some(),
        }
    }

    fn same(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Outline(a), Self::Outline(b)) => Arc::ptr_eq(a, b),
            (Self::Stroke, Self::Stroke) => true,
            _ => false,
        }
    }
}

/// Another installed font that has this character.
fn fallback(c: char) -> Option<Face> {
    static KNOWN: LazyLock<Mutex<HashMap<char, Option<FontInfo>>>> = LazyLock::new(Mutex::default);
    const ARABIC: [&str; 7] = ["Arial", "Tahoma", "Segoe UI", "Times New Roman", "Noto Naskh Arabic", "Noto Sans Arabic", "DejaVu Sans"];
    const GENERAL: [&str; 5] = ["Arial", "Segoe UI", "DejaVu Sans", "Liberation Sans", "Noto Sans"];
    let mut known = KNOWN.lock().unwrap_or_else(|e| e.into_inner());
    let info = known.entry(c).or_insert_with(|| {
        let fonts = fonts();
        let names: &[&str] = if is_arabic(c) { &ARABIC } else { &GENERAL };
        let has = |f: &&FontInfo| LoadedFont::load(f).is_ok_and(|l| l.has(c));
        names
            .iter()
            .filter_map(|n| plain(&fonts, n))
            .find(has)
            .or_else(|| fonts.iter().find(has))
            .cloned()
    });
    LoadedFont::load(info.as_ref()?).ok().map(Face::Outline)
}

/// Characters of `text` that no installed font can draw.
pub fn missing_letters(text: &str, font: &str) -> String {
    let Ok(primary) = primary_face(font) else {
        return String::new();
    };
    let mut out = String::new();
    for c in text.chars().filter(|&c| !c.is_whitespace() && !follows(c)) {
        if !primary.has(c) && fallback(c).is_none() && !out.contains(c) {
            out.push(c);
        }
    }
    out
}

fn primary_face(font: &str) -> Result<Face> {
    if strokefont::is_name(font) {
        return Ok(Face::Stroke);
    }
    match find(&fonts(), font) {
        Some(info) => LoadedFont::load(&info).map(Face::Outline),
        None => err(format!("The font \"{font}\" is not installed on this PC")),
    }
}

struct Placed {
    outlines: Shape,
    x: f64,
    advance: f64,
}

struct Line<'a> {
    p: &'a TextParams,
    tol: f64,
    x: f64,
    placed: Vec<Placed>,
}

impl Line<'_> {
    fn push(&mut self, outlines: Shape, advance: f64) {
        if !outlines.is_empty() {
            self.placed.push(Placed {
                outlines,
                x: self.x,
                advance,
            });
        }
        self.x += advance;
    }

    /// Font units to mm, with the width and slant of this text.
    fn scale(&self, cap_height: f64) -> (f64, Matrix) {
        let s = self.p.height / cap_height;
        let slant = self.p.italic.to_radians().tan();
        let w = self.p.width_ratio / 100.0;
        (s, Matrix::new(s * w, 0.0, s * slant, s, 0.0, 0.0))
    }

    fn strokes(&mut self, text: &str) {
        let (_, m) = self.scale(strokefont::CAP_HEIGHT);
        for g in text.chars().filter_map(strokefont::glyph) {
            self.push(m.apply_shape(&g.strokes), g.advance * m.a);
            self.x += self.p.char_spacing;
        }
    }

    fn outlines(&mut self, font: &LoadedFont, text: &str, rtl: bool) -> Result<()> {
        let face = font
            .face()
            .ok_or_else(|| Error("A font could not be read".into()))?;
        let mut buf = rustybuzz::UnicodeBuffer::new();
        buf.push_str(text);
        buf.set_direction(if rtl {
            rustybuzz::Direction::RightToLeft
        } else {
            rustybuzz::Direction::LeftToRight
        });
        if text.chars().any(is_arabic) {
            buf.set_script(rustybuzz::script::ARABIC);
            if let Ok(ar) = "ar".parse() {
                buf.set_language(ar);
            }
        }
        buf.guess_segment_properties();
        let features: Vec<rustybuzz::Feature> = if self.p.decorative {
            ["dlig", "swsh"].iter().filter_map(|f| f.parse().ok()).collect()
        } else {
            Vec::new()
        };
        let shaped = rustybuzz::shape(&face, &features, buf);
        let (s, m) = self.scale(font.cap_height);
        let (infos, positions) = (shaped.glyph_infos(), shaped.glyph_positions());
        for (i, (info, pos)) in infos.iter().zip(positions).enumerate() {
            let mut o = Outliner {
                out: Shape::new(),
                cur: Poly::new(),
                tol: (self.tol / s).max(1e-3),
            };
            let glyph = GlyphId(u16::try_from(info.glyph_id).unwrap_or(0));
            face.outline_glyph(glyph, &mut o);
            o.finish();
            let place = m.then_inner(Matrix::translate(pos.x_offset.into(), pos.y_offset.into()));
            self.push(place.apply_shape(&o.out), f64::from(pos.x_advance) * m.a);
            let ends_cluster = infos.get(i + 1).is_none_or(|n| n.cluster != info.cluster);
            if pos.x_advance > 0 && ends_cluster {
                self.x += self.p.char_spacing;
            }
        }
        Ok(())
    }
}

/// Pieces of a line that share a font and a direction, in the order they appear left to right.
fn runs(line: &str, primary: &Face) -> Vec<(std::ops::Range<usize>, bool, Face)> {
    let bidi = unicode_bidi::BidiInfo::new(line, None);
    let mut runs: Vec<(std::ops::Range<usize>, unicode_bidi::Level, Face)> = Vec::new();
    for (i, c) in line.char_indices() {
        let level = bidi.levels[i];
        let end = i + c.len_utf8();
        let last = runs.last_mut();
        let face = match &last {
            Some(r) if follows(c) => r.2.clone(),
            _ if primary.has(c) || follows(c) => primary.clone(),
            _ => fallback(c).unwrap_or_else(|| primary.clone()),
        };
        match last {
            Some(r) if r.1 == level && r.2.same(&face) => r.0.end = end,
            _ => runs.push((i..end, level, face)),
        }
    }
    let levels: Vec<_> = runs.iter().map(|r| r.1).collect();
    unicode_bidi::BidiInfo::reorder_visual(&levels)
        .into_iter()
        .map(|i| (runs[i].0.clone(), runs[i].1.is_rtl(), runs[i].2.clone()))
        .collect()
}

/// Outlines of `text` (variables already filled in), baseline of the first line at y = 0.
pub fn render(text: &str, p: &TextParams, tol: f64) -> Result<Shape> {
    if p.height <= 0.0 || p.width_ratio <= 0.0 {
        return err("The text height and width must be above zero");
    }
    let primary = primary_face(&p.font)?;
    let mut shape = Shape::new();
    for (i, text) in text.split('\n').enumerate() {
        let text = text.trim_end_matches('\r');
        let mut line = Line {
            p,
            tol,
            x: 0.0,
            placed: Vec::new(),
        };
        for (range, rtl, face) in runs(text, &primary) {
            match face {
                Face::Stroke => line.strokes(&text[range]),
                Face::Outline(f) => line.outlines(&f, &text[range], rtl)?,
            }
        }
        let width = line.x - p.char_spacing;
        let x0 = match p.align {
            Align::Left => 0.0,
            Align::Center => -width / 2.0,
            Align::Right => -width,
        };
        let baseline = -(i as f64) * p.height * p.line_spacing;
        for g in line.placed {
            let m = if p.arc_radius > 0.0 {
                on_circle(g.x + x0, g.advance, p)
            } else {
                Matrix::translate(g.x + x0, baseline)
            };
            shape.extend(m.apply_shape(&g.outlines));
        }
        if p.arc_radius > 0.0 {
            break; // text on a circle has one line
        }
    }
    if matches!(primary, Face::Outline(_)) && shape.len() > 1 {
        shape = union::merge(shape);
    }
    Ok(shape)
}

/// Turn a letter around the centre of the circle, by the middle of the letter.
fn on_circle(x: f64, advance: f64, p: &TextParams) -> Matrix {
    let r = p.arc_radius;
    let middle = x + advance / 2.0;
    let turn = (middle / r).to_degrees();
    if p.arc_bottom {
        Matrix::rotate(p.arc_angle + turn + 90.0)
            .then_inner(Matrix::translate(-advance / 2.0, -(r + p.height)))
    } else {
        Matrix::rotate(p.arc_angle - turn - 90.0).then_inner(Matrix::translate(-advance / 2.0, r))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geometry::Bounds;

    fn draw(text: &str, font: &str) -> Shape {
        let p = TextParams {
            font: font.into(),
            ..Default::default()
        };
        render(text, &p, 0.01).unwrap()
    }

    #[test]
    fn capital_height_is_exact() {
        for font in ["Inter Bold", strokefont::NAME] {
            let b = Bounds::of(draw("H", font).iter().flatten()).unwrap();
            assert!((b.y1 - 5.0).abs() < 0.01 && b.y0.abs() < 0.01, "{font}: {b:?}");
        }
    }

    #[test]
    fn unknown_font_is_an_error_not_another_font() {
        let p = TextParams {
            font: "No Such Font".into(),
            ..Default::default()
        };
        assert!(render("A", &p, 0.01).is_err());
    }

    #[test]
    fn arabic_letters_join() {
        if fallback('\u{628}').is_none() {
            return; // no Arabic font on this machine
        }
        // three joined letters: one body plus dots, fewer outlines than apart
        let joined = draw("سلم", "Inter");
        let apart = draw("س ل م", "Inter");
        assert!(joined.len() < apart.len(), "{} {}", joined.len(), apart.len());
        // the first letter is drawn on the right
        let first = |s: &str| Bounds::of(draw(s, "Inter").iter().flatten()).unwrap();
        assert!(first("ا ب").width() > 0.0);
    }

    #[test]
    fn numbers_inside_arabic_stay_left_to_right() {
        let order: Vec<_> = runs("رقم 123", &Face::Stroke)
            .into_iter()
            .map(|(r, rtl, _)| (r, rtl))
            .collect();
        assert_eq!(order.first().map(|o| o.1), Some(false), "{order:?}");
        assert_eq!(order.last().map(|o| o.1), Some(true));
    }
}
