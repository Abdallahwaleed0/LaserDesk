//! Geometry in millimetres, Y up, origin at the centre of the laser field.

use serde::{Deserialize, Serialize};
use std::f64::consts::PI;

pub type Pt = [f64; 2];
pub type Poly = Vec<Pt>;
pub type Shape = Vec<Poly>;

/// Largest distance (mm) between a curve and the straight pieces that replace it.
pub const TOLERANCE: f64 = 0.01;

/// Affine transform `x' = a*x + c*y + e`, `y' = b*x + d*y + f`.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(from = "[f64; 6]", into = "[f64; 6]")]
pub struct Matrix {
    pub a: f64,
    pub b: f64,
    pub c: f64,
    pub d: f64,
    pub e: f64,
    pub f: f64,
}

impl From<[f64; 6]> for Matrix {
    fn from([a, b, c, d, e, f]: [f64; 6]) -> Self {
        Self { a, b, c, d, e, f }
    }
}

impl From<Matrix> for [f64; 6] {
    fn from(m: Matrix) -> Self {
        [m.a, m.b, m.c, m.d, m.e, m.f]
    }
}

impl Default for Matrix {
    fn default() -> Self {
        Self::new(1.0, 0.0, 0.0, 1.0, 0.0, 0.0)
    }
}

impl Matrix {
    pub const fn new(a: f64, b: f64, c: f64, d: f64, e: f64, f: f64) -> Self {
        Self { a, b, c, d, e, f }
    }

    pub const fn translate(x: f64, y: f64) -> Self {
        Self::new(1.0, 0.0, 0.0, 1.0, x, y)
    }

    pub const fn scale(sx: f64, sy: f64) -> Self {
        Self::new(sx, 0.0, 0.0, sy, 0.0, 0.0)
    }

    pub fn rotate(degrees: f64) -> Self {
        let (s, c) = degrees.to_radians().sin_cos();
        Self::new(c, s, -s, c, 0.0, 0.0)
    }

    /// `self` applied around the point `(x, y)` instead of the origin.
    pub fn about(self, x: f64, y: f64) -> Self {
        Self::translate(x, y)
            .then_inner(self)
            .then_inner(Self::translate(-x, -y))
    }

    /// Matrix product `self * inner`: `inner` is applied first.
    pub fn then_inner(self, o: Self) -> Self {
        Self::new(
            self.a * o.a + self.c * o.b,
            self.b * o.a + self.d * o.b,
            self.a * o.c + self.c * o.d,
            self.b * o.c + self.d * o.d,
            self.a * o.e + self.c * o.f + self.e,
            self.b * o.e + self.d * o.f + self.f,
        )
    }

    pub fn apply(&self, [x, y]: Pt) -> Pt {
        [
            self.a * x + self.c * y + self.e,
            self.b * x + self.d * y + self.f,
        ]
    }

    pub fn apply_shape(&self, shape: &[Poly]) -> Shape {
        shape
            .iter()
            .map(|p| p.iter().map(|&q| self.apply(q)).collect())
            .collect()
    }

    pub fn rotation_degrees(&self) -> f64 {
        self.b.atan2(self.a).to_degrees()
    }

    pub fn determinant(&self) -> f64 {
        self.a * self.d - self.b * self.c
    }

    /// The same transform without its move part.
    pub fn linear(self) -> Self {
        Self {
            e: 0.0,
            f: 0.0,
            ..self
        }
    }
}

/// Axis-aligned box.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Bounds {
    pub x0: f64,
    pub y0: f64,
    pub x1: f64,
    pub y1: f64,
}

impl Bounds {
    pub fn of<'a>(pts: impl IntoIterator<Item = &'a Pt>) -> Option<Self> {
        let mut out: Option<Self> = None;
        for &[x, y] in pts {
            out = Some(match out {
                None => Self {
                    x0: x,
                    y0: y,
                    x1: x,
                    y1: y,
                },
                Some(b) => Self {
                    x0: b.x0.min(x),
                    y0: b.y0.min(y),
                    x1: b.x1.max(x),
                    y1: b.y1.max(y),
                },
            });
        }
        out
    }

    pub fn union(a: Option<Self>, b: Option<Self>) -> Option<Self> {
        match (a, b) {
            (Some(a), Some(b)) => Some(Self {
                x0: a.x0.min(b.x0),
                y0: a.y0.min(b.y0),
                x1: a.x1.max(b.x1),
                y1: a.y1.max(b.y1),
            }),
            (a, b) => a.or(b),
        }
    }

    pub fn width(&self) -> f64 {
        self.x1 - self.x0
    }

    pub fn height(&self) -> f64 {
        self.y1 - self.y0
    }

    pub fn center(&self) -> Pt {
        [(self.x0 + self.x1) / 2.0, (self.y0 + self.y1) / 2.0]
    }

    pub fn contains(&self, [x, y]: Pt, margin: f64) -> bool {
        x >= self.x0 - margin
            && x <= self.x1 + margin
            && y >= self.y0 - margin
            && y <= self.y1 + margin
    }

    pub fn corners(&self) -> [Pt; 4] {
        [
            [self.x0, self.y0],
            [self.x1, self.y0],
            [self.x1, self.y1],
            [self.x0, self.y1],
        ]
    }
}

pub fn dist(a: Pt, b: Pt) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

pub fn is_closed(p: &[Pt]) -> bool {
    p.len() > 2
        && (p[0][0] - p[p.len() - 1][0]).abs() < 1e-6
        && (p[0][1] - p[p.len() - 1][1]).abs() < 1e-6
}

pub fn close(mut p: Poly) -> Poly {
    if p.len() >= 2 && !is_closed(&p) {
        p.push(p[0]);
    }
    p
}

pub fn length(p: &[Pt]) -> f64 {
    p.windows(2).map(|w| dist(w[0], w[1])).sum()
}

/// Even-odd test over all closed outlines.
pub fn point_in_shape(p: Pt, shape: &[Poly]) -> bool {
    let mut inside = false;
    for poly in shape.iter().filter(|q| q.len() >= 3) {
        for w in poly.windows(2) {
            let ([x1, y1], [x2, y2]) = (w[0], w[1]);
            if (y1 > p[1]) != (y2 > p[1]) && p[0] < x1 + (p[1] - y1) * (x2 - x1) / (y2 - y1) {
                inside = !inside;
            }
        }
    }
    inside
}

pub fn distance_to_poly(p: Pt, poly: &[Pt]) -> f64 {
    if poly.len() == 1 {
        return dist(p, poly[0]);
    }
    poly.windows(2)
        .map(|w| {
            let ab = [w[1][0] - w[0][0], w[1][1] - w[0][1]];
            let den = (ab[0] * ab[0] + ab[1] * ab[1]).max(1e-30);
            let t = (((p[0] - w[0][0]) * ab[0] + (p[1] - w[0][1]) * ab[1]) / den).clamp(0.0, 1.0);
            dist(p, [w[0][0] + ab[0] * t, w[0][1] + ab[1] * t])
        })
        .fold(f64::INFINITY, f64::min)
}

/// Ramer-Douglas-Peucker simplification.
pub fn simplify(p: &[Pt], tol: f64) -> Poly {
    let n = p.len();
    if n < 3 || tol <= 0.0 {
        return p.to_vec();
    }
    let mut keep = vec![false; n];
    keep[0] = true;
    keep[n - 1] = true;
    let mut stack = vec![(0, n - 1)];
    while let Some((i, j)) = stack.pop() {
        if j <= i + 1 {
            continue;
        }
        let (a, b) = (p[i], p[j]);
        let seg = [b[0] - a[0], b[1] - a[1]];
        let len = seg[0].hypot(seg[1]);
        let mut best = (0.0, i);
        for (k, q) in p.iter().enumerate().take(j).skip(i + 1) {
            let d = if len < 1e-12 {
                dist(*q, a)
            } else {
                (seg[0] * (q[1] - a[1]) - seg[1] * (q[0] - a[0])).abs() / len
            };
            if d > best.0 {
                best = (d, k);
            }
        }
        if best.0 > tol {
            keep[best.1] = true;
            stack.push((i, best.1));
            stack.push((best.1, j));
        }
    }
    p.iter()
        .zip(keep)
        .filter_map(|(q, k)| k.then_some(*q))
        .collect()
}

/// Points at (about) equal distances along a line.
pub fn resample(p: &[Pt], step: f64) -> Poly {
    let total = length(p);
    if p.len() < 2 || step <= 0.0 || total <= 0.0 {
        return p.to_vec();
    }
    let n = ((total / step).ceil() as usize + 1).max(2);
    let mut out = Vec::with_capacity(n);
    let (mut seg, mut before) = (0, 0.0);
    let mut cur = dist(p[0], p[1]);
    for i in 0..n {
        let s = total * i as f64 / (n - 1) as f64;
        while before + cur < s && seg + 2 < p.len() {
            before += cur;
            seg += 1;
            cur = dist(p[seg], p[seg + 1]);
        }
        let t = if cur > 0.0 {
            ((s - before) / cur).clamp(0.0, 1.0)
        } else {
            0.0
        };
        out.push(lerp(p[seg], p[seg + 1], t));
    }
    out
}

pub fn lerp(a: Pt, b: Pt, t: f64) -> Pt {
    [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]
}

fn curve_steps(len: f64, tol: f64) -> usize {
    (((len.max(1e-9) / tol.max(1e-6)).sqrt() * 0.75).ceil() as usize).clamp(2, 4096)
}

/// Append a cubic curve to `out` (whose last point is the start).
pub fn cubic_to(out: &mut Poly, p1: Pt, p2: Pt, p3: Pt, tol: f64) {
    let Some(&p0) = out.last() else { return };
    let n = curve_steps(dist(p0, p1) + dist(p1, p2) + dist(p2, p3), tol);
    for i in 1..=n {
        out.push(cubic_at(p0, p1, p2, p3, i as f64 / n as f64));
    }
}

pub fn quad_to(out: &mut Poly, p1: Pt, p2: Pt, tol: f64) {
    let Some(&p0) = out.last() else { return };
    let n = curve_steps(dist(p0, p1) + dist(p1, p2), tol);
    for i in 1..=n {
        out.push(quad_at(p0, p1, p2, i as f64 / n as f64));
    }
}

pub fn cubic_at(p0: Pt, p1: Pt, p2: Pt, p3: Pt, t: f64) -> Pt {
    let m = 1.0 - t;
    let k = [m * m * m, 3.0 * m * m * t, 3.0 * m * t * t, t * t * t];
    [0, 1].map(|i| k[0] * p0[i] + k[1] * p1[i] + k[2] * p2[i] + k[3] * p3[i])
}

pub fn quad_at(p0: Pt, p1: Pt, p2: Pt, t: f64) -> Pt {
    let m = 1.0 - t;
    [0, 1].map(|i| m * m * p0[i] + 2.0 * m * t * p1[i] + t * t * p2[i])
}

/// Elliptical arc; `sweep` may be negative (clockwise).
pub struct Arc {
    pub center: Pt,
    pub rx: f64,
    pub ry: f64,
    pub start: f64,
    pub sweep: f64,
    pub rotation: f64,
}

impl Arc {
    pub fn points(&self, tol: f64) -> Poly {
        let r = self.rx.abs().max(self.ry.abs()).max(1e-9);
        let step = if tol >= r {
            PI / 4.0
        } else {
            2.0 * (1.0 - tol / r).acos()
        }
        .max(0.25_f64.to_radians());
        let sweep = self.sweep.to_radians();
        let n = ((sweep.abs() / step).ceil() as usize).max(4);
        let m = Matrix::translate(self.center[0], self.center[1])
            .then_inner(Matrix::rotate(self.rotation));
        (0..=n)
            .map(|i| {
                let t = self.start.to_radians() + sweep * i as f64 / n as f64;
                m.apply([self.rx * t.cos(), self.ry * t.sin()])
            })
            .collect()
    }
}

pub fn ellipse(cx: f64, cy: f64, rx: f64, ry: f64, tol: f64) -> Poly {
    let mut p = Arc {
        center: [cx, cy],
        rx,
        ry,
        start: 0.0,
        sweep: 360.0,
        rotation: 0.0,
    }
    .points(tol);
    let last = p.len() - 1;
    p[last] = p[0];
    p
}

pub fn rect(x: f64, y: f64, w: f64, h: f64, radius: f64, tol: f64) -> Poly {
    if radius <= 0.0 {
        return vec![[x, y], [x + w, y], [x + w, y + h], [x, y + h], [x, y]];
    }
    let r = radius.min(w.abs() / 2.0).min(h.abs() / 2.0);
    let mut out = Poly::new();
    for (cx, cy, start) in [
        (x + w - r, y + r, -90.0),
        (x + w - r, y + h - r, 0.0),
        (x + r, y + h - r, 90.0),
        (x + r, y + r, 180.0),
    ] {
        out.extend(
            Arc {
                center: [cx, cy],
                rx: r,
                ry: r,
                start,
                sweep: 90.0,
                rotation: 0.0,
            }
            .points(tol),
        );
    }
    out.push(out[0]);
    out
}

/// Regular polygon, or a star when `star_ratio` (inner / outer radius) is above zero.
pub fn polygon(cx: f64, cy: f64, radius: f64, sides: u32, star_ratio: f64) -> Poly {
    let sides = sides.max(3);
    let (n, ratio) = if star_ratio > 0.0 {
        (sides * 2, star_ratio)
    } else {
        (sides, 1.0)
    };
    let mut out: Poly = (0..n)
        .map(|i| {
            let r = if i % 2 == 0 { radius } else { radius * ratio };
            let a = PI / 2.0 + 2.0 * PI * f64::from(i) / f64::from(n);
            [cx + r * a.cos(), cy + r * a.sin()]
        })
        .collect();
    out.push(out[0]);
    out
}

pub fn spiral(cx: f64, cy: f64, r_outer: f64, r_inner: f64, pitch: f64) -> Poly {
    if pitch <= 0.0 || r_outer <= r_inner {
        return Poly::new();
    }
    let turns = (r_outer - r_inner) / pitch;
    let n = ((turns * 180.0) as usize).clamp(32, 2_000_000);
    (0..n)
        .map(|i| {
            let t = 2.0 * PI * turns * i as f64 / (n - 1) as f64;
            let r = r_outer - pitch * t / (2.0 * PI);
            [cx + r * t.cos(), cy + r * t.sin()]
        })
        .collect()
}

/// DXF "bulge" arc between two points; the start point is not included.
pub fn bulge_to(out: &mut Poly, p1: Pt, bulge: f64, tol: f64) {
    let Some(&p0) = out.last() else { return };
    let chord = [p1[0] - p0[0], p1[1] - p0[1]];
    let c = chord[0].hypot(chord[1]);
    if bulge.abs() < 1e-12 || c < 1e-12 {
        out.push(p1);
        return;
    }
    let theta = 4.0 * bulge.atan();
    let r = c / (2.0 * (theta / 2.0).sin());
    let h = r * (theta / 2.0).cos();
    let center = [
        (p0[0] + p1[0]) / 2.0 - chord[1] / c * h,
        (p0[1] + p1[1]) / 2.0 + chord[0] / c * h,
    ];
    let start = (p0[1] - center[1])
        .atan2(p0[0] - center[0])
        .to_degrees();
    let mut pts = Arc {
        center,
        rx: r.abs(),
        ry: r.abs(),
        start,
        sweep: theta.to_degrees(),
        rotation: 0.0,
    }
    .points(tol);
    let last = pts.len() - 1;
    pts[last] = p1;
    out.extend(pts.into_iter().skip(1));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matrix_applies_inner_first() {
        let m = Matrix::translate(10.0, 0.0).then_inner(Matrix::rotate(90.0));
        let p = m.apply([1.0, 0.0]);
        assert!((p[0] - 10.0).abs() < 1e-12 && (p[1] - 1.0).abs() < 1e-12);
    }

    #[test]
    fn arcs_stay_within_tolerance() {
        let p = ellipse(0.0, 0.0, 20.0, 20.0, 0.01);
        for w in p.windows(2) {
            let m = lerp(w[0], w[1], 0.5);
            assert!(20.0 - m[0].hypot(m[1]) <= 0.0101);
        }
    }

    #[test]
    fn half_circle_bulge() {
        let mut p = vec![[0.0, 0.0]];
        bulge_to(&mut p, [10.0, 0.0], 1.0, 0.01);
        let b = Bounds::of(&p).unwrap();
        assert!((b.y0 + 5.0).abs() < 0.02, "{b:?}");
    }

    #[test]
    fn resample_keeps_both_ends() {
        let p = resample(&[[0.0, 0.0], [3.0, 0.0], [3.0, 4.0]], 0.5);
        assert_eq!(p[0], [0.0, 0.0]);
        assert!(dist(*p.last().unwrap(), [3.0, 4.0]) < 1e-9);
        assert_eq!(p.len(), 15);
    }
}
