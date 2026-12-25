//! Drawing helpers: parallel copies, round corners, arcs through three points, copies in rows, snapping.

use crate::entity::{Context, EllipseParams, Entity, Kind, PathParams};
use crate::geometry::{self as g, Matrix, Poly, Pt, dist};
use crate::variable::offset_serials;
use crate::{Result, err};
use std::f64::consts::PI;
use std::sync::Arc;

/// The arc from `a` through `b` to `c`, as an ellipse object. `None` when they lie on one line.
pub fn arc_through([x1, y1]: Pt, [x2, y2]: Pt, [x3, y3]: Pt) -> Option<EllipseParams> {
    let span = [x1 - x2, x1 - x3, y1 - y2, y1 - y3].into_iter().fold(1e-9, |m: f64, v| m.max(v.abs()));
    let d = 2.0 * (x1 * (y2 - y3) + x2 * (y3 - y1) + x3 * (y1 - y2));
    if d.abs() < 1e-9 * span * span {
        return None;
    }
    let (s1, s2, s3) = (x1 * x1 + y1 * y1, x2 * x2 + y2 * y2, x3 * x3 + y3 * y3);
    let cx = (s1 * (y2 - y3) + s2 * (y3 - y1) + s3 * (y1 - y2)) / d;
    let cy = (s1 * (x3 - x2) + s2 * (x1 - x3) + s3 * (x2 - x1)) / d;
    let r = (x1 - cx).hypot(y1 - cy);
    let angle = |x: f64, y: f64| (y - cy).atan2(x - cx).to_degrees();
    let start = angle(x1, y1);
    let end = (angle(x3, y3) - start).rem_euclid(360.0);
    let sweep = if (angle(x2, y2) - start).rem_euclid(360.0) <= end { end } else { end - 360.0 };
    Some(EllipseParams { cx, cy, rx: r, ry: r, start, sweep })
}

/// Points without repeats; for a closed line also without the last one, and `true`.
fn corners(p: &[Pt]) -> (Poly, bool) {
    let closed = p.len() > 3 && g::is_closed(p);
    let mut out: Poly = Vec::with_capacity(p.len());
    for &q in p {
        if out.last().is_none_or(|&l| dist(l, q) > 1e-10) {
            out.push(q);
        }
    }
    if closed {
        out.pop();
    }
    (out, closed)
}

fn unit(a: Pt, b: Pt) -> Pt {
    let l = dist(a, b);
    [(b[0] - a[0]) / l, (b[1] - a[1]) / l]
}

/// Short way around from angle `a` to `b`.
fn turn(a: f64, b: f64) -> f64 {
    (b - a + PI).rem_euclid(2.0 * PI) - PI
}

/// Points of an arc, within `tol` of the true curve.
fn arc(out: &mut Poly, c: Pt, r: f64, a: f64, sweep: f64, tol: f64) {
    let step = if r <= tol { PI / 4.0 } else { (2.0 * (1.0 - tol / r).acos()).max(0.5_f64.to_radians()) };
    let n = (sweep.abs() / step).ceil().max(2.0) as usize;
    out.extend((0..=n).map(|i| {
        let t = a + sweep * i as f64 / n as f64;
        [c[0] + r * t.cos(), c[1] + r * t.sin()]
    }));
}

/// Round every corner. Where two corners are too close for `radius`, a smaller one is used.
pub fn round_line(line: &[Pt], radius: f64, tol: f64) -> Poly {
    let (p, closed) = corners(line);
    let n = p.len();
    if n < 3 || radius <= 0.0 {
        return line.to_vec();
    }
    let mut out = Poly::new();
    for i in 0..n {
        let v = p[i];
        if !closed && (i == 0 || i == n - 1) {
            out.push(v);
            continue;
        }
        let (a, b) = (p[(i + n - 1) % n], p[(i + 1) % n]);
        let (u, w) = (unit(v, a), unit(v, b));
        let theta = (u[0] * w[0] + u[1] * w[1]).clamp(-1.0, 1.0).acos();
        // nearly straight, as in a curve made of short lines, or folded back on itself
        if PI - theta < 1f64.to_radians() || theta < 1e-6 {
            out.push(v);
            continue;
        }
        let room = |to: Pt, end: bool| dist(v, to) * if end { 1.0 } else { 0.5 };
        let room = room(a, !closed && i == 1).min(room(b, !closed && i == n - 2));
        let half = (theta / 2.0).tan();
        let t = (radius / half).min(room);
        let r = t * half;
        let mid = [u[0] + w[0], u[1] + w[1]];
        let k = r / (theta / 2.0).sin() / mid[0].hypot(mid[1]).max(1e-12);
        let c = [v[0] + mid[0] * k, v[1] + mid[1] * k];
        let at = |d: Pt| (v[1] + d[1] * t - c[1]).atan2(v[0] + d[0] * t - c[0]);
        arc(&mut out, c, r, at(u), turn(at(u), at(w)), tol);
    }
    if closed {
        out.push(out[0]);
    }
    out
}

fn area(p: &[Pt]) -> f64 {
    let n = p.len();
    (0..n).map(|i| p[i][0] * p[(i + 1) % n][1] - p[(i + 1) % n][0] * p[i][1]).sum::<f64>() / 2.0
}

/// Parallel line at distance `d`: above zero is outside a closed line, or left of an open one.
/// Corners stay sharp unless they would stick out more than four times `d`. `None` when nothing is left.
pub fn offset_line(line: &[Pt], d: f64, tol: f64) -> Option<Poly> {
    let (p, closed) = corners(line);
    let n = p.len();
    if n < if closed { 3 } else { 2 } || d == 0.0 {
        return None;
    }
    let size = area(&p);
    let side = if closed && size > 0.0 { -d } else { d };
    let m = if closed { n } else { n - 1 };
    let dirs: Vec<Pt> = (0..m).map(|i| unit(p[i], p[(i + 1) % n])).collect();
    let beside = |q: Pt, u: Pt| [q[0] - u[1] * side, q[1] + u[0] * side];
    let mut out = Poly::new();
    if !closed {
        out.push(beside(p[0], dirs[0]));
    }
    for k in 0..if closed { m } else { m - 1 } {
        let (d1, d2, v) = (dirs[k], dirs[(k + 1) % m], p[(k + 1) % n]);
        let (e, s) = (beside(v, d1), beside(v, d2));
        let cross = d1[0] * d2[1] - d1[1] * d2[0];
        if cross.abs() < 1e-9 {
            out.push(e);
            if dist(e, s) > 1e-9 {
                out.push(s);
            }
            continue;
        }
        let t = ((s[0] - e[0]) * d2[1] - (s[1] - e[1]) * d2[0]) / cross;
        let x = [e[0] + d1[0] * t, e[1] + d1[1] * t];
        if cross * side > 0.0 || dist(x, v) <= 4.0 * side.abs() {
            out.push(x);
        } else {
            let at = |q: Pt| (q[1] - v[1]).atan2(q[0] - v[0]);
            arc(&mut out, v, side.abs(), at(e), turn(at(e), at(s)), tol);
        }
    }
    if closed {
        let new = area(&out);
        // moved so far in that it came out inside out: no side is as far from the old line as it should be
        let n = out.len();
        let right = (0..n).any(|i| g::distance_to_poly(g::lerp(out[i], out[(i + 1) % n], 0.5), line) >= side.abs() - tol);
        if !right || new * size <= 0.0 || d < 0.0 && new.abs() >= size.abs() {
            return None;
        }
        out.push(out[0]);
    } else {
        out.push(beside(p[n - 1], dirs[m - 1]));
    }
    Some(out)
}

/// Offset all lines of a shape. Holes go the other way, so the filled part grows or shrinks as a whole.
pub fn offset_shape(shape: &[Poly], d: f64, tol: f64) -> Vec<Poly> {
    let closed = |p: &Poly| p.len() > 3 && g::is_closed(p);
    let mut out = Vec::new();
    for (i, p) in shape.iter().enumerate().filter(|(_, p)| p.len() > 1) {
        let depth = shape.iter().enumerate()
            .filter(|&(j, q)| i != j && closed(p) && closed(q) && g::point_in_shape(p[0], std::slice::from_ref(q)))
            .count();
        out.extend(offset_line(p, if depth % 2 == 1 { -d } else { d }, tol));
    }
    out
}

/// Size change of a transform that does not distort.
fn even_scale(m: Matrix) -> Option<f64> {
    let (x, y) = (m.a.hypot(m.b), m.c.hypot(m.d));
    let even = x > 1e-12 && (x - y).abs() <= 1e-9 * x.max(1.0) && (m.a * m.c + m.b * m.d).abs() <= 1e-9 * x * y;
    even.then_some(x)
}

fn as_path(e: &Entity, shape: Vec<Poly>, name: String) -> Entity {
    let mut new = Entity::new(Kind::Path(PathParams { polylines: Arc::new(shape) }), name, e.pen);
    new.hatch = e.hatch.clone();
    new.mark_enabled = e.mark_enabled;
    new
}

/// Parallel copy of an object, outside (`d` above zero) or inside. Rectangles and circles stay what they are.
pub fn offset(e: &Entity, d: f64, ctx: &Context) -> Result<Entity> {
    let gone = || err(format!("\"{}\" is too small for this distance", e.name));
    let s = even_scale(e.transform);
    let mut new = e.duplicate();
    match (&e.kind, &mut new.kind, s) {
        (Kind::Image(_) | Kind::Point(_) | Kind::Barcode(_), ..) => err("Pictures, dots and barcodes have no outline to copy"),
        (Kind::Rect(r), Kind::Rect(n), Some(s)) => {
            let d = d / s;
            (n.x, n.y, n.w, n.h) = (r.x - d, r.y - d, r.w + 2.0 * d, r.h + 2.0 * d);
            n.corner_radius = if r.corner_radius > 0.0 { (r.corner_radius + d).max(0.0) } else { 0.0 };
            if n.w <= 1e-6 || n.h <= 1e-6 { gone() } else { Ok(new) }
        }
        (Kind::Ellipse(r), Kind::Ellipse(n), Some(s)) if (r.rx - r.ry).abs() < 1e-9 && r.sweep.abs() >= 360.0 => {
            n.rx = r.rx + d / s;
            n.ry = n.rx;
            if n.rx <= 1e-6 { gone() } else { Ok(new) }
        }
        _ => {
            let shape = offset_shape(&e.shape(ctx)?, d, g::TOLERANCE);
            if shape.is_empty() { gone() } else { Ok(as_path(e, shape, format!("{} offset", e.name))) }
        }
    }
}

/// The object with round corners, under the same id. `None` when it has no corners to round.
pub fn round_corners(e: &Entity, radius: f64, ctx: &Context) -> Result<Option<Entity>> {
    let mut new = match (&e.kind, even_scale(e.transform)) {
        (Kind::Rect(r), Some(s)) => {
            let mut n = e.clone();
            if let Kind::Rect(p) = &mut n.kind {
                p.corner_radius = (radius / s).min(r.w.abs().min(r.h.abs()) / 2.0);
            }
            n
        }
        (Kind::Rect(_) | Kind::Path(_) | Kind::Polygon(_) | Kind::Group(_), _) if !holds_pictures(e) => {
            let shape = e.shape(ctx)?.iter().map(|l| round_line(l, radius, g::TOLERANCE)).collect();
            as_path(e, shape, e.name.clone())
        }
        _ => return Ok(None),
    };
    new.id.clone_from(&e.id);
    Ok(Some(new))
}

/// Text, codes and shapes turned into plain lines, under the same id. `None` for pictures.
pub fn to_lines(e: &Entity, ctx: &Context) -> Result<Option<Entity>> {
    if matches!(e.kind, Kind::Path(_)) || holds_pictures(e) {
        return Ok(None);
    }
    let mut new = as_path(e, e.shape(ctx)?, e.name.clone());
    new.id.clone_from(&e.id);
    Ok(Some(new))
}

/// Pictures, and groups with one inside, would lose it when only outlines are kept.
fn holds_pictures(e: &Entity) -> bool {
    match &e.kind {
        Kind::Image(_) => true,
        Kind::Group(grp) => grp.children.iter().any(holds_pictures),
        _ => false,
    }
}

/// Copies in columns (to the right) and rows (down), without the original.
/// With `count_on` every copy gets the next serial number.
pub fn array(source: &[Entity], columns: u32, rows: u32, dx: f64, dy: f64, count_on: bool) -> Vec<Entity> {
    let mut out = Vec::new();
    for k in 1..columns * rows {
        for e in source {
            let mut n = e.duplicate();
            n.apply_transform(Matrix::translate(f64::from(k % columns) * dx, -f64::from(k / columns) * dy));
            if count_on {
                n.each_text(&mut |t| *t = offset_serials(t, i64::from(k)));
            }
            out.push(n);
        }
    }
    out
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Snap {
    End,
    Center,
    Middle,
}

/// Places of one object worth snapping to: ends and corners, the middle of straight sides, and the centre.
/// Points along a curve are left out, there would be one everywhere.
pub fn snap_points(shape: &[Poly], center: Option<Pt>) -> Vec<(Pt, Snap)> {
    /// More than this is an engraved picture or a page of text, not something to line up with.
    const MOST: usize = 4000;
    let mut out: Vec<_> = center.map(|c| (c, Snap::Center)).into_iter().collect();
    for l in shape {
        let (p, closed) = corners(l);
        let n = p.len();
        let is_corner: Vec<bool> = (0..n).map(|i| {
            if !closed && (i == 0 || i == n - 1) {
                return true;
            }
            let (u, w) = (unit(p[(i + n - 1) % n], p[i]), unit(p[i], p[(i + 1) % n]));
            (u[0] * w[0] + u[1] * w[1]) < 15f64.to_radians().cos()
        }).collect();
        for i in (0..n).filter(|&i| is_corner[i]) {
            out.push((p[i], Snap::End));
            let next = (i + 1) % n;
            if is_corner[next] && (closed || i + 1 < n) {
                out.push((g::lerp(p[i], p[next], 0.5), Snap::Middle));
            }
        }
        if out.len() > MOST {
            out.truncate(1);
            break;
        }
    }
    out
}

/// The point closest to `p`, at most `near` away.
pub fn nearest<'a>(points: impl Iterator<Item = &'a (Pt, Snap)>, p: Pt, near: f64) -> Option<(Pt, Snap)> {
    points.map(|s| (dist(p, s.0), s)).filter(|(d, _)| *d <= near).min_by(|a, b| a.0.total_cmp(&b.0)).map(|(_, s)| *s)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::entity::RectParams;
    use crate::text::TextParams;
    use crate::geometry::Bounds;

    fn square(s: f64) -> Poly {
        vec![[0.0, 0.0], [s, 0.0], [s, s], [0.0, s], [0.0, 0.0]]
    }

    #[test]
    fn offset_grows_and_shrinks_both_ways_round() {
        for p in [square(10.0), square(10.0).into_iter().rev().collect()] {
            let b = Bounds::of(&offset_line(&p, 2.0, 0.01).unwrap()).unwrap();
            assert!((b.width() - 14.0).abs() < 1e-9 && (b.x0 + 2.0).abs() < 1e-9);
            let b = Bounds::of(&offset_line(&p, -2.0, 0.01).unwrap()).unwrap();
            assert!((b.width() - 6.0).abs() < 1e-9);
            assert_eq!(offset_line(&p, -6.0, 0.01), None);
        }
        let l = offset_line(&[[0.0, 0.0], [10.0, 0.0]], 1.0, 0.01).unwrap();
        assert_eq!(l, vec![[0.0, 1.0], [10.0, 1.0]]);
    }

    #[test]
    fn holes_shrink_when_the_shape_grows() {
        let hole: Poly = square(4.0).iter().map(|p| [p[0] + 3.0, p[1] + 3.0]).collect();
        let out = offset_shape(&[square(10.0), hole], 1.0, 0.01);
        assert!((Bounds::of(&out[0]).unwrap().width() - 12.0).abs() < 1e-9);
        assert!((Bounds::of(&out[1]).unwrap().width() - 2.0).abs() < 1e-9);
    }

    #[test]
    fn round_corners_touch_the_sides() {
        let r = round_line(&square(10.0), 2.0, 0.01);
        assert!(g::is_closed(&r));
        assert!((area(&r[..r.len() - 1]) - (100.0 - (4.0 - PI) * 4.0)).abs() < 0.1);
        // no room for 9 mm: 5 mm is used and it becomes a circle
        let r = round_line(&square(10.0), 9.0, 0.01);
        assert!(r.iter().all(|&p| (dist(p, [5.0, 5.0]) - 5.0).abs() < 1e-6));
    }

    #[test]
    fn arc_goes_through_the_middle_point() {
        let a = arc_through([1.0, 0.0], [0.0, -1.0], [-1.0, 0.0]).unwrap();
        assert!((a.rx - 1.0).abs() < 1e-9 && (a.sweep + 180.0).abs() < 1e-9, "{a:?}");
        assert!(arc_through([0.0, 0.0], [1.0, 1.0], [2.0, 2.0]).is_none());
    }

    #[test]
    fn array_counts_on() {
        let e = Entity::new(Kind::Text(TextParams { text: "No {serial:width=3}".into(), ..Default::default() }), "Text", 0);
        let out = array(&[e], 2, 2, 10.0, 5.0, true);
        let texts: Vec<_> = out.iter().map(|e| if let Kind::Text(t) = &e.kind { t.text.as_str() } else { "" }).collect();
        assert_eq!(texts, ["No {serial:width=3,offset=1}", "No {serial:width=3,offset=2}", "No {serial:width=3,offset=3}"]);
        assert_eq!((out[2].transform.e, out[2].transform.f), (10.0, -5.0));
    }

    #[test]
    fn objects_keep_their_kind_and_id() {
        let ctx = Context::default();
        let e = Entity::new(Kind::Rect(RectParams { w: 20.0, ..Default::default() }), "R", 3);
        assert!(matches!(offset(&e, 1.0, &ctx).unwrap().kind, Kind::Rect(RectParams { w: 22.0, h: 12.0, .. })));
        assert!(offset(&e, -5.0, &ctx).is_err());
        assert_eq!(round_corners(&e, 2.0, &ctx).unwrap().unwrap().id, e.id);
        let l = to_lines(&e, &ctx).unwrap().unwrap();
        assert_eq!((l.id, l.pen), (e.id.clone(), 3));
    }

    #[test]
    fn snaps_to_the_nearest() {
        let points = snap_points(&[square(10.0)], Some([5.0, 5.0]));
        assert_eq!(points.len(), 9);
        let at = |x, y| nearest(points.iter(), [x, y], 0.5);
        assert_eq!(at(0.2, 0.1), Some(([0.0, 0.0], Snap::End)));
        assert_eq!(at(5.1, 0.1), Some(([5.0, 0.0], Snap::Middle)));
        assert_eq!(at(5.1, 5.1), Some(([5.0, 5.0], Snap::Center)));
        assert_eq!(at(2.0, 2.0), None);
        // a circle has its centre only
        let circle: Poly = (0..=60).map(|i| f64::from(i % 60) * PI / 30.0).map(|a| [a.cos(), a.sin()]).collect();
        assert_eq!(snap_points(&[circle], Some([0.0, 0.0])).len(), 1);
    }
}
