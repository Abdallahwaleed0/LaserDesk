//! Picture to outlines: the edges between dark and light become clean closed lines, which mark
//! faster and sharper than a picture made of dots.
use crate::geometry::{self as g, Poly, Pt, Shape};
use crate::raster::ImageParams;
use crate::{Result, err};
use image::GrayImage;

#[derive(Debug, Clone, PartialEq)]
pub struct TraceOptions {
    /// Darker than this (0 to 255) counts as dark. `None` finds a good value in the picture.
    pub threshold: Option<f64>,
    /// Outline the light parts instead.
    pub invert: bool,
    /// Round the small steps of the dots away. Sharp corners stay sharp.
    pub smooth: bool,
    /// Spots smaller than this many dots of the picture are left out.
    pub specks: f64,
}

impl Default for TraceOptions {
    fn default() -> Self {
        Self { threshold: None, invert: false, smooth: true, specks: 12.0 }
    }
}

/// The value that splits the picture best into dark and light (Otsu's method).
pub fn best_threshold(img: &GrayImage) -> u8 {
    let mut count = [0u64; 256];
    for p in img.as_raw() {
        count[usize::from(*p)] += 1;
    }
    let total: u64 = count.iter().sum();
    let sum: f64 = count.iter().enumerate().map(|(v, n)| v as f64 * *n as f64).sum();
    // between two clear groups of values every split is equally good: the middle of them is taken
    let (mut below, mut sum_below, mut best, mut first, mut last) = (0u64, 0.0, -1.0, 127usize, 127usize);
    for (v, n) in count.iter().enumerate() {
        below += n;
        if below == 0 || below == total {
            continue;
        }
        sum_below += v as f64 * *n as f64;
        let above = total - below;
        let gap = sum_below / below as f64 - (sum - sum_below) / above as f64;
        let score = below as f64 * above as f64 * gap * gap;
        if score > best * (1.0 + 1e-12) {
            best = score;
            (first, last) = (v, v);
        } else if score >= best * (1.0 - 1e-12) {
            last = v;
        }
    }
    (first.midpoint(last) + 1).min(255) as u8
}

// directions in the order right, down, left, up (the picture has Y down)
const STEP: [(i64, i64); 4] = [(1, 0), (0, 1), (-1, 0), (0, -1)];

/// Closed outlines of the dark parts, in dots of the picture (Y down). Holes run the other way round.
pub fn outlines(img: &GrayImage, o: &TraceOptions) -> Shape {
    let (w, h) = (img.width() as usize, img.height() as usize);
    if w == 0 || h == 0 {
        return Vec::new();
    }
    let limit = o.threshold.map_or_else(|| f64::from(best_threshold(img)), |t| t.clamp(0.0, 256.0));
    let raw = img.as_raw();
    let dark = |x: i64, y: i64| x >= 0 && y >= 0 && (x as usize) < w && (y as usize) < h && ((f64::from(raw[y as usize * w + x as usize]) < limit) != o.invert);
    // for every corner between dots: the edges that leave it, as one bit per direction
    let across = w + 1;
    let mut leaving = vec![0u8; across * (h + 1)];
    for y in 0..h as i64 {
        for x in 0..w as i64 {
            if !dark(x, y) {
                continue;
            }
            let (xu, yu) = (x as usize, y as usize);
            if !dark(x, y - 1) {
                leaving[yu * across + xu] |= 1; // along the top, to the right
            }
            if !dark(x + 1, y) {
                leaving[yu * across + xu + 1] |= 2; // down the right side
            }
            if !dark(x, y + 1) {
                leaving[(yu + 1) * across + xu + 1] |= 4; // along the bottom, to the left
            }
            if !dark(x - 1, y) {
                leaving[(yu + 1) * across + xu] |= 8; // up the left side
            }
        }
    }
    let mut out = Shape::new();
    for start in 0..leaving.len() {
        while leaving[start] != 0 {
            let mut dir = leaving[start].trailing_zeros() as usize;
            let (mut x, mut y) = ((start % across) as i64, (start / across) as i64);
            let mut middles: Poly = Vec::new();
            let mut area = 0.0;
            loop {
                leaving[y as usize * across + x as usize] &= !(1 << dir);
                let (nx, ny) = (x + STEP[dir].0, y + STEP[dir].1);
                // the middle of each edge: steps of a slanted line fall on one straight line
                middles.push([(x + nx) as f64 / 2.0, (y + ny) as f64 / 2.0]);
                area += (x * ny - nx * y) as f64 / 2.0;
                (x, y) = (nx, ny);
                let here = leaving[y as usize * across + x as usize];
                // where two dark dots touch at a corner they stay one piece: turn left first
                let Some(next) = [3, 0, 1].iter().map(|turn| (dir + turn) % 4).find(|d| here & (1 << d) != 0) else { break };
                dir = next;
            }
            if area.abs() < o.specks.max(0.0) || middles.len() < 4 {
                continue;
            }
            out.push(tidy(middles, o.smooth));
        }
    }
    out
}

/// Fewer points, and gentle bends rounded.
fn tidy(mut p: Poly, smooth: bool) -> Poly {
    // start at a corner, so that the place where the line closes is not cut straight
    let far = (0..p.len()).max_by(|a, b| g::dist(p[0], p[*a]).total_cmp(&g::dist(p[0], p[*b]))).unwrap_or(0);
    p.rotate_left(far);
    p.push(p[0]);
    let mut p = g::simplify(&p, 0.45);
    if smooth && p.len() > 4 {
        for _ in 0..2 {
            p = round_bends(&p);
        }
        p = g::simplify(&p, 0.05);
    }
    p
}

/// One round of corner cutting, only where the line bends gently (a real corner stays).
fn round_bends(p: &[Pt]) -> Poly {
    let n = p.len() - 1; // the last point repeats the first
    let mut out = Vec::with_capacity(n * 2 + 1);
    for i in 0..n {
        let (a, b, c) = (p[(i + n - 1) % n], p[i], p[(i + 1) % n]);
        let (u, v) = ([b[0] - a[0], b[1] - a[1]], [c[0] - b[0], c[1] - b[1]]);
        let turn = (u[0] * v[1] - u[1] * v[0]).atan2(u[0] * v[0] + u[1] * v[1]).abs();
        if turn < 0.7 {
            out.push(g::lerp(a, b, 0.75));
            out.push(g::lerp(b, c, 0.25));
        } else {
            out.push(b);
        }
    }
    out.push(out[0]);
    out
}

impl ImageParams {
    /// The outlines of this picture, in the place and size of the picture itself (mm, before the
    /// transform of the object).
    pub fn traced(&self, o: &TraceOptions) -> Result<Shape> {
        let grey = self.grey()?;
        let (w, h) = (grey.width(), grey.height());
        // a small picture is enlarged first: the soft edges of its dots give smoother lines
        let k = (1600.0 / f64::from(w.max(h))).clamp(0.25, 4.0);
        let grey = if (k - 1.0).abs() > 0.05 {
            let side = |v: u32| (f64::from(v) * k).round().max(1.0) as u32;
            image::imageops::resize(&grey, side(w), side(h), image::imageops::FilterType::Triangle)
        } else {
            grey
        };
        let scaled = TraceOptions { specks: o.specks * k * k, ..o.clone() };
        let (sx, height) = (self.width_mm / f64::from(grey.width()), self.height_mm()?);
        let sy = height / f64::from(grey.height());
        let shape: Shape = outlines(&grey, &scaled).into_iter().map(|l| l.into_iter().map(|[x, y]| [x * sx, height - y * sy]).collect()).collect();
        if shape.is_empty() {
            return err("No outlines were found in this picture. Try another threshold");
        }
        Ok(shape)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn area(p: &[Pt]) -> f64 {
        p.windows(2).map(|w| w[0][0] * w[1][1] - w[1][0] * w[0][1]).sum::<f64>() / 2.0
    }

    #[test]
    fn ring_gives_two_smooth_circles() {
        // a dark ring: outer radius 40, inner radius 20, with soft edges, and one speck
        let img = GrayImage::from_fn(120, 120, |x, y| {
            let r = (f64::from(x) - 59.5).hypot(f64::from(y) - 59.5);
            let ink = ((40.0 - r).clamp(0.0, 1.0)).min((r - 20.0).clamp(0.0, 1.0));
            let speck = x == 5 && y == 5;
            image::Luma([if speck { 0 } else { (255.0 * (1.0 - ink)) as u8 }])
        });
        let found = outlines(&img, &TraceOptions::default());
        assert_eq!(found.len(), 2, "the speck is left out");
        let (outer, inner) = (area(&found[0]), area(&found[1]));
        // the edge lies where the dots are half dark: half a dot inside the ring's own edges
        assert!((outer.abs() - std::f64::consts::PI * 39.5 * 39.5).abs() < 60.0, "{outer}");
        assert!((inner.abs() - std::f64::consts::PI * 20.5 * 20.5).abs() < 40.0, "{inner}");
        assert!(outer * inner < 0.0, "the hole runs the other way round");
        for l in &found {
            assert_eq!(l.first(), l.last());
            // every point lies close to its circle, and far fewer points than dots on the edge
            let r = if l == &found[0] { 39.5 } else { 20.5 };
            assert!(l.iter().all(|p| ((p[0] - 60.0).hypot(p[1] - 60.0) - r).abs() < 0.8), "{l:?}");
            assert!(l.len() < 200, "{}", l.len());
        }
        // with the speck allowed, it is found too
        assert_eq!(outlines(&img, &TraceOptions { specks: 0.0, ..Default::default() }).len(), 3);
        // light parts instead: the picture frame, the ring's edges and nothing else
        assert_eq!(outlines(&img, &TraceOptions { invert: true, ..Default::default() }).len(), 3);
    }

    #[test]
    fn square_keeps_its_corners() {
        let img = GrayImage::from_fn(60, 60, |x, y| image::Luma([if (10..50).contains(&x) && (20..40).contains(&y) { 20 } else { 240 }]));
        assert!((100..200).contains(&best_threshold(&img)));
        let found = outlines(&img, &TraceOptions::default());
        assert_eq!(found.len(), 1);
        assert!((area(&found[0]).abs() - 800.0).abs() < 4.0);
        // straight sides: only a few points, all on the edge of the square
        assert!(found[0].len() <= 9, "{:?}", found[0]);
    }
}
