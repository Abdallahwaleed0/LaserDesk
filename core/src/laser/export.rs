//! The lines the laser will draw, as an SVG drawing or a PNG picture.

use super::compiler::Job;
use crate::geometry::Pt;
use crate::{Error, Result};
use image::{Rgb, RgbImage};
use std::fmt::Write;

/// One polyline per laser line, in mm, coloured by pen.
pub fn svg(job: &Job) -> String {
    let b = job.bounds();
    let [x0, y0, x1, y1] = b.map_or([0.0, 0.0, 1.0, 1.0], |b| [b.x0, b.y0, b.x1, b.y1]);
    let (w, h) = (x1 - x0, y1 - y0);
    let mut out = format!(r#"<svg xmlns="http://www.w3.org/2000/svg" width="{w:.3}mm" height="{h:.3}mm" viewBox="{x0:.4} {:.4} {w:.4} {h:.4}">"#, -y1);
    for block in job.blocks() {
        let _ = write!(out, "\n<g stroke=\"{}\" fill=\"none\" stroke-width=\"0.02\">", block.pen.color);
        for line in block.lines.iter().filter(|l| l.len() >= 2) {
            let pts: Vec<String> = line.iter().map(|[x, y]| format!("{x:.4},{:.4}", -y)).collect();
            let _ = write!(out, "\n<polyline points=\"{}\"/>", pts.join(" "));
        }
        out += "\n</g>";
    }
    out + "\n</svg>"
}

fn line(img: &mut RgbImage, a: [f64; 2], b: [f64; 2], colour: Rgb<u8>) {
    let (w, h) = (i64::from(img.width()), i64::from(img.height()));
    let (mut x, mut y) = (a[0].round() as i64, a[1].round() as i64);
    let (xe, ye) = (b[0].round() as i64, b[1].round() as i64);
    let (dx, dy) = ((xe - x).abs(), -(ye - y).abs());
    let (sx, sy) = (if x < xe { 1 } else { -1 }, if y < ye { 1 } else { -1 });
    let mut e = dx + dy;
    loop {
        if (0..w).contains(&x) && (0..h).contains(&y) {
            img.put_pixel(x as u32, y as u32, colour);
        }
        if x == xe && y == ye {
            break;
        }
        let e2 = 2 * e;
        if e2 >= dy {
            e += dy;
            x += sx;
        }
        if e2 <= dx {
            e += dx;
            y += sy;
        }
    }
}

/// A picture of the job at `px_per_mm`, jumps in light grey. Very large jobs get fewer pixels per mm.
pub fn png(job: &Job, px_per_mm: f64) -> Result<Vec<u8>> {
    let margin = 2.0;
    let [bx0, by0, bx1, by1] = job.bounds().map_or([-1.0, -1.0, 1.0, 1.0], |b| [b.x0, b.y0, b.x1, b.y1]);
    let (x0, y1) = (bx0 - margin, by1 + margin);
    let (wmm, hmm) = (bx1 + margin - x0, y1 - (by0 - margin));
    let mut k = px_per_mm;
    let dots = wmm * k * hmm * k;
    if dots > 60e6 {
        k *= (60e6 / dots).sqrt();
    }
    let size = |mm: f64| ((mm * k) as u32).max(1);
    let mut img = RgbImage::from_pixel(size(wmm), size(hmm), Rgb([255, 255, 255]));
    let at = |[x, y]: Pt| [(x - x0) * k, (y1 - y) * k];
    let mut last: Option<Pt> = None;
    for block in job.blocks() {
        let colour = Rgb(block.pen.rgb());
        for l in block.lines.iter().filter(|l| !l.is_empty()) {
            if let Some(from) = last {
                line(&mut img, at(from), at(l[0]), Rgb([200, 200, 200]));
            }
            if l.len() == 1 {
                let [cx, cy] = at(l[0]);
                for (dx, dy) in [(0.0, 0.0), (1.0, 0.0), (-1.0, 0.0), (0.0, 1.0), (0.0, -1.0)] {
                    line(&mut img, [cx + dx, cy + dy], [cx + dx, cy + dy], colour);
                }
            }
            for pair in l.windows(2) {
                line(&mut img, at(pair[0]), at(pair[1]), colour);
            }
            last = l.last().copied();
        }
    }
    let mut out = Vec::new();
    img.write_to(&mut std::io::Cursor::new(&mut out), image::ImageFormat::Png).map_err(|e| Error(format!("The picture could not be made: {e}")))?;
    Ok(out)
}
