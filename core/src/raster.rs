//! Pictures: dots of black and white (dithering), marked as short lines.

use crate::entity::{Grey, GreyRow, params};
use crate::geometry::{Matrix, Pt};
use crate::{Error, Result, err};
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use image::GrayImage;
use std::io::Cursor;
use std::sync::Arc;

/// Steps of power in a grey picture. More cannot be told apart on a marked part.
const GREY_STEPS: u32 = 32;

/// More dots than this would need several GB of memory.
const MAX_DOTS: f64 = 400e6;

params!(ImageParams {
    /// PNG file
    image_b64: Arc<str> = "".into(),
    width_mm: f64 = 20.0,
    dpi: f64 = 2000.0,
    /// from the picture file, 0 = unknown
    file_dpi: f64 = 0.0,
    /// threshold | floyd | ordered | jarvis | grey
    dither: String = "floyd".into(),
    /// grey only: percent of power for the lightest grey
    grey_min_power: f64 = 10.0,
    threshold: f64 = 128.0,
    invert: bool = false,
    brightness: f64 = 1.0,
    contrast: f64 = 1.0,
    gamma: f64 = 1.0,
    bidirectional: bool = true,
    scan_angle: f64 = 0.0,
    overscan: f64 = 0.0,
});

/// How pictures come in, from the machine settings.
#[derive(Debug, Clone, PartialEq)]
pub struct PictureOptions {
    /// use the size stored in the file
    pub real_size: bool,
    /// when the file has no DPI
    pub fallback_dpi: f64,
    /// marking resolution
    pub marking_dpi: f64,
    /// mark at the DPI of the file when it is higher (up to 4000)
    pub keep_file_dpi: bool,
}

impl Default for PictureOptions {
    fn default() -> Self {
        Self { real_size: true, fallback_dpi: 96.0, marking_dpi: 2000.0, keep_file_dpi: true }
    }
}

fn bad(e: impl std::fmt::Display) -> Error {
    Error(format!("The picture could not be read: {e}"))
}

impl ImageParams {
    /// Any supported picture file. The size follows the DPI in the file, or 96 without one.
    pub fn from_file(data: &[u8], marking_dpi: f64) -> Result<Self> {
        Self::from_file_with(data, &PictureOptions { marking_dpi, ..Default::default() })
    }

    pub fn from_file_with(data: &[u8], o: &PictureOptions) -> Result<Self> {
        let img = image::load_from_memory(data).map_err(bad)?;
        let mut png = Vec::new();
        img.write_to(&mut Cursor::new(&mut png), image::ImageFormat::Png).map_err(bad)?;
        let file_dpi = file_dpi(data);
        let own = file_dpi.filter(|_| o.keep_file_dpi).unwrap_or(0.0);
        Ok(Self {
            image_b64: STANDARD.encode(png).into(),
            width_mm: if o.real_size { f64::from(img.width()) / file_dpi.unwrap_or(o.fallback_dpi.max(1.0)) * 25.4 } else { 20.0 },
            dpi: own.clamp(o.marking_dpi, 4000.0_f64.max(o.marking_dpi)),
            file_dpi: file_dpi.unwrap_or(0.0),
            ..Default::default()
        })
    }

    /// Another picture in the place of this one: same width on the field, same settings.
    pub fn replaced(&self, data: &[u8]) -> Result<Self> {
        let new = Self::from_file(data, self.dpi)?;
        Ok(Self { image_b64: new.image_b64, file_dpi: new.file_dpi, ..self.clone() })
    }

    fn png(&self) -> Result<Vec<u8>> {
        if self.image_b64.is_empty() {
            return err("This picture is empty");
        }
        STANDARD.decode(self.image_b64.as_bytes()).map_err(bad)
    }

    pub fn height_mm(&self) -> Result<f64> {
        let (w, h) = image::ImageReader::new(Cursor::new(self.png()?))
            .with_guessed_format()
            .map_err(bad)?
            .into_dimensions()
            .map_err(bad)?;
        Ok(self.width_mm * f64::from(h) / f64::from(w.max(1)))
    }

    /// The picture in grey on white, before any adjustment.
    pub fn grey(&self) -> Result<GrayImage> {
        let rgba = image::load_from_memory(&self.png()?).map_err(bad)?.into_rgba8();
        Ok(GrayImage::from_fn(rgba.width(), rgba.height(), |x, y| {
            let [r, g, b, a] = rgba.get_pixel(x, y).0.map(u32::from);
            let on_white = |c: u32| (c * a + 255 * (255 - a) + 127) / 255;
            let l = on_white(r) * 299 + on_white(g) * 587 + on_white(b) * 114;
            image::Luma([(l / 1000) as u8])
        }))
    }

    /// The picture with its adjustments, at most `max` dots wide or high, to show on screen.
    pub fn preview(&self, max: u32) -> Result<GrayImage> {
        let src = self.grey()?;
        let k = f64::from(max) / f64::from(src.width().max(src.height()));
        let mut img = if k < 1.0 {
            let side = |v: u32| (f64::from(v) * k).round().max(1.0) as u32;
            image::imageops::thumbnail(&src, side(src.width()), side(src.height()))
        } else {
            src
        };
        self.adjust(&mut img);
        Ok(img)
    }

    /// True when the power follows the brightness, instead of dots of one power.
    pub fn is_grey(&self) -> bool {
        self.dither == "grey"
    }

    /// The adjusted picture at marking resolution, rows from the top. `scan_angle` turns it first.
    fn pixels(&self) -> Result<(Vec<u8>, usize, usize)> {
        if self.dpi <= 0.0 || self.width_mm <= 0.0 {
            return err("The picture needs a size and a resolution above zero");
        }
        let src = self.grey()?;
        let k = self.dpi / 25.4;
        let h_mm = self.width_mm * f64::from(src.height()) / f64::from(src.width());
        let (w, h) = ((self.width_mm * k).round().max(1.0), (h_mm * k).round().max(1.0));
        if !(w * h).is_finite() || w * h > MAX_DOTS {
            return err("This picture is too large for its resolution. Lower the DPI or make it smaller");
        }
        let (w, h) = (w as u32, h as u32);
        let mut img = fast_image_resize::images::Image::new(w, h, fast_image_resize::PixelType::U8);
        let options = fast_image_resize::ResizeOptions::new().resize_alg(
            fast_image_resize::ResizeAlg::Convolution(fast_image_resize::FilterType::Lanczos3),
        );
        let (sw, sh) = src.dimensions();
        let view = fast_image_resize::images::ImageRef::new(sw, sh, src.as_raw(), fast_image_resize::PixelType::U8)
            .map_err(bad)?;
        fast_image_resize::Resizer::new().resize(&view, &mut img, &options).map_err(bad)?;
        let mut px = img.into_vec();
        self.adjust(&mut px);
        let (mut w, mut h) = (w as usize, h as usize);
        if self.scan_angle != 0.0 {
            (px, w, h) = turn(&px, w, h, self.scan_angle);
        }
        Ok((px, w, h))
    }

    fn adjust(&self, px: &mut [u8]) {
        let sum: u64 = px.iter().map(|&v| u64::from(v)).sum();
        let mean = (sum as f64 / px.len() as f64 * self.brightness).clamp(0.0, 255.0).round();
        let table: Vec<u8> = (0..=255u8)
            .map(|v| {
                let v = (f64::from(v) * self.brightness).clamp(0.0, 255.0);
                let v = (mean + (v - mean) * self.contrast).clamp(0.0, 255.0);
                let v = 255.0 * (v / 255.0).powf(self.gamma.max(0.01));
                if self.invert { 255 - v as u8 } else { v as u8 }
            })
            .collect();
        px.iter_mut().for_each(|v| *v = table[usize::from(*v)]);
    }

    fn dither(&self, px: &[u8], w: usize, h: usize) -> Vec<bool> {
        match self.dither.as_str() {
            "threshold" => px.iter().map(|&v| f64::from(v) < self.threshold).collect(),
            "ordered" => {
                const BAYER: [[f32; 4]; 4] = [
                    [0.0, 8.0, 2.0, 10.0],
                    [12.0, 4.0, 14.0, 6.0],
                    [3.0, 11.0, 1.0, 9.0],
                    [15.0, 7.0, 13.0, 5.0],
                ];
                px.iter()
                    .enumerate()
                    .map(|(i, &v)| f32::from(v) < (BAYER[i / w % 4][i % w % 4] + 0.5) / 16.0 * 255.0)
                    .collect()
            }
            "jarvis" => diffuse(px, w, h, 48.0, &JARVIS),
            _ => diffuse(px, w, h, 16.0, &FLOYD),
        }
    }

    /// One line for every run of dots, in the order they are marked.
    pub fn raster_lines(&self) -> Result<Vec<[Pt; 2]>> {
        let (px, w, h) = self.pixels()?;
        let dots = self.dither(&px, w, h);
        let pitch = 25.4 / self.dpi;
        let top = h as f64 * pitch;
        let mut out = Vec::new();
        for (r, row) in dots.chunks(w).enumerate() {
            let y = top - (r as f64 + 0.5) * pitch;
            let first = out.len();
            let mut c = 0;
            while c < w {
                let start = c;
                while c < w && row[c] {
                    c += 1;
                }
                if c > start {
                    out.push([[start as f64 * pitch, y], [c as f64 * pitch, y]]);
                }
                c += 1;
            }
            if self.bidirectional && r % 2 == 1 {
                out[first..].reverse();
                out[first..].iter_mut().for_each(|l| l.reverse());
            }
        }
        if let Some(m) = self.turned_back(w, h)? {
            out.iter_mut().flatten().for_each(|p| *p = m.apply(*p));
        }
        Ok(out)
    }

    /// From the turned picture back to its place on the field.
    fn turned_back(&self, w: usize, h: usize) -> Result<Option<Matrix>> {
        if self.scan_angle == 0.0 {
            return Ok(None);
        }
        let pitch = 25.4 / self.dpi;
        Ok(Some(
            Matrix::translate(self.width_mm / 2.0, self.height_mm()? / 2.0)
                .then_inner(Matrix::rotate(self.scan_angle))
                .then_inner(Matrix::translate(-(w as f64) * pitch / 2.0, -(h as f64) * pitch / 2.0)),
        ))
    }

    /// True grey: rows of joined pieces, each with its own darkness. White is left out, so a row can
    /// have several parts.
    pub fn grey_rows(&self) -> Result<Grey> {
        let (px, w, h) = self.pixels()?;
        let pitch = 25.4 / self.dpi;
        let steps = GREY_STEPS - 1;
        let step = |v: u8| ((255 - u32::from(v)) * steps + 127) / 255;
        let mut rows: Vec<GreyRow> = Vec::new();
        for (r, row) in px.chunks(w).enumerate() {
            let y = (h as f64 - r as f64 - 0.5) * pitch;
            let first = rows.len();
            let mut joined = false;
            let mut c = 0;
            while c < w {
                let (start, now) = (c, step(row[c]));
                while c < w && step(row[c]) == now {
                    c += 1;
                }
                if now == 0 {
                    joined = false;
                    continue;
                }
                if !joined {
                    rows.push(GreyRow { points: vec![[start as f64 * pitch, y]], levels: vec![] });
                    joined = true;
                }
                if let Some(part) = rows.last_mut() {
                    part.points.push([c as f64 * pitch, y]);
                    part.levels.push((now * 255 / steps) as u8);
                }
            }
            if self.bidirectional && r % 2 == 1 {
                rows[first..].reverse();
                for part in &mut rows[first..] {
                    part.points.reverse();
                    part.levels.reverse();
                }
            }
        }
        if let Some(m) = self.turned_back(w, h)? {
            rows.iter_mut().flat_map(|r| &mut r.points).for_each(|p| *p = m.apply(*p));
        }
        Ok(Grey { rows, min_power: self.grey_min_power })
    }
}

/// Turn clockwise; the corners that appear are white.
fn turn(px: &[u8], w: usize, h: usize, degrees: f64) -> (Vec<u8>, usize, usize) {
    let (s, c) = degrees.to_radians().sin_cos();
    let (wf, hf) = (w as f64, h as f64);
    let nw = (wf * c.abs() + hf * s.abs() - 1e-6).ceil().max(1.0) as usize;
    let nh = (wf * s.abs() + hf * c.abs() - 1e-6).ceil().max(1.0) as usize;
    let at = |x: f64, y: f64| {
        if x < 0.0 || y < 0.0 || x >= wf || y >= hf {
            255.0
        } else {
            f64::from(px[y as usize * w + x as usize])
        }
    };
    let mut out = Vec::with_capacity(nw * nh);
    for y in 0..nh {
        for x in 0..nw {
            let (dx, dy) = (x as f64 + 0.5 - nw as f64 / 2.0, y as f64 + 0.5 - nh as f64 / 2.0);
            let sx = c * dx + s * dy + wf / 2.0 - 0.5;
            let sy = -s * dx + c * dy + hf / 2.0 - 0.5;
            let (x0, y0) = (sx.floor(), sy.floor());
            let (fx, fy) = (sx - x0, sy - y0);
            let v = (at(x0, y0) * (1.0 - fx) + at(x0 + 1.0, y0) * fx) * (1.0 - fy)
                + (at(x0, y0 + 1.0) * (1.0 - fx) + at(x0 + 1.0, y0 + 1.0) * fx) * fy;
            out.push(v.round() as u8);
        }
    }
    (out, nw, nh)
}

/// (dx, dy, weight)
type Kernel = [(isize, usize, f32)];
const FLOYD: [(isize, usize, f32); 4] = [(1, 0, 7.0), (-1, 1, 3.0), (0, 1, 5.0), (1, 1, 1.0)];
#[rustfmt::skip]
const JARVIS: [(isize, usize, f32); 12] = [
    (1, 0, 7.0), (2, 0, 5.0), (-2, 1, 3.0), (-1, 1, 5.0), (0, 1, 7.0), (1, 1, 5.0), (2, 1, 3.0),
    (-2, 2, 1.0), (-1, 2, 3.0), (0, 2, 5.0), (1, 2, 3.0), (2, 2, 1.0),
];

fn diffuse(px: &[u8], w: usize, h: usize, total: f32, kernel: &Kernel) -> Vec<bool> {
    let mut out = vec![false; px.len()];
    // rounding errors for this row and the two below
    let mut errs = [vec![0.0f32; w], vec![0.0; w], vec![0.0; w]];
    for y in 0..h {
        for x in 0..w {
            let v = (f32::from(px[y * w + x]) + errs[0][x]).clamp(0.0, 255.0);
            let burn = v < 128.0;
            out[y * w + x] = burn;
            let e = (v - if burn { 0.0 } else { 255.0 }) / total;
            for &(dx, dy, k) in kernel {
                if let Some(cell) = x.checked_add_signed(dx).and_then(|x| errs[dy].get_mut(x)) {
                    *cell += e * k;
                }
            }
        }
        errs[0].fill(0.0);
        errs.rotate_left(1);
    }
    out
}

/// Resolution stored in a PNG, JPEG or BMP file.
fn file_dpi(d: &[u8]) -> Option<f64> {
    let be16 = |i: usize| Some(f64::from(u16::from_be_bytes(d.get(i..i + 2)?.try_into().ok()?)));
    let be32 = |i: usize| Some(f64::from(u32::from_be_bytes(d.get(i..i + 4)?.try_into().ok()?)));
    let dpi = if d.starts_with(b"\x89PNG") {
        let i = d.windows(4).take(100_000).position(|w| w == b"pHYs")?;
        if d.get(i + 12) != Some(&1) {
            return None;
        }
        be32(i + 4)? * 0.0254
    } else if d.starts_with(&[0xFF, 0xD8]) {
        let i = d.windows(5).take(100).position(|w| w == b"JFIF\0")?;
        match d.get(i + 7)? {
            1 => be16(i + 8)?,
            2 => be16(i + 8)? * 2.54,
            _ => return None,
        }
    } else if d.starts_with(b"BM") {
        f64::from(u32::from_le_bytes(d.get(38..42)?.try_into().ok()?)) * 0.0254
    } else {
        return None;
    };
    // files store dots per metre, so 300 DPI reads back as 299.999
    let whole = dpi.round();
    let dpi = if (dpi - whole).abs() < 0.05 { whole } else { dpi };
    (dpi >= 1.0).then_some(dpi)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn picture(value: impl Fn(u32, u32) -> u8, w: u32, h: u32) -> ImageParams {
        let img = GrayImage::from_fn(w, h, |x, y| image::Luma([value(x, y)]));
        let mut png = Vec::new();
        img.write_to(&mut Cursor::new(&mut png), image::ImageFormat::Png).unwrap();
        let mut p = ImageParams::from_file(&png, 254.0).unwrap();
        p.width_mm = 10.0;
        p
    }

    fn burned(p: &ImageParams) -> f64 {
        let area: f64 = p.raster_lines().unwrap().iter().map(|l| (l[0][0] - l[1][0]).hypot(l[0][1] - l[1][1])).sum();
        area * 25.4 / p.dpi / (p.width_mm * p.height_mm().unwrap())
    }

    #[test]
    fn grey_burns_in_proportion() {
        for dither in ["floyd", "jarvis", "ordered"] {
            for grey in [32u8, 128, 200] {
                let mut p = picture(|_, _| grey, 20, 20);
                p.dither = dither.into();
                let want = 1.0 - f64::from(grey) / 255.0;
                assert!((burned(&p) - want).abs() < 0.04, "{dither} {grey}: {}", burned(&p));
            }
        }
    }

    #[test]
    fn true_grey_follows_the_brightness() {
        // left half black, then mid grey, then white
        let mut p = picture(|x, _| [0, 0, 128, 255][x as usize / 5], 20, 20);
        p.dither = "grey".into();
        p.grey_min_power = 20.0;
        let g = p.grey_rows().unwrap();
        assert_eq!(g.rows.len(), 100, "one line per row, and white ends it");
        for (i, r) in g.rows.iter().enumerate() {
            assert_eq!(r.points.len(), r.levels.len() + 1);
            let (dark, light) = if i % 2 == 0 { (r.levels[0], *r.levels.last().unwrap()) } else { (*r.levels.last().unwrap(), r.levels[0]) };
            assert_eq!(dark, 255);
            assert!(light < 130, "{light}");
            assert!(r.points.iter().all(|q| q[0] < 7.7));
        }
        assert!((g.power(255, 60.0) - 60.0).abs() < 1e-9 && g.power(1, 60.0) < 21.0 && g.power(1, 60.0) > 20.0);
        // the least power is never above the power of the pen
        assert!(g.power(1, 10.0) <= 10.0);
        // turned by 90 degrees it stays in place
        p.scan_angle = 90.0;
        assert!(p.grey_rows().unwrap().rows.iter().flat_map(|r| &r.points).all(|q| q[0] < 7.7 && q[0] > -0.1 && q[1] > -0.1 && q[1] < 10.1));
    }

    #[test]
    fn scan_angle_keeps_the_picture_in_place() {
        let mut p = picture(|x, _| if x < 10 { 0 } else { 255 }, 20, 20);
        p.dither = "threshold".into();
        p.scan_angle = 90.0;
        assert!((burned(&p) - 0.5).abs() < 0.02);
        assert!(p.raster_lines().unwrap().iter().flatten().all(|q| q[0] < 5.2));
    }
}
