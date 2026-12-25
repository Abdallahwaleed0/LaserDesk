//! Merge overlapping closed outlines into the outline a reader sees (non-zero rule).
//!
//! Joined scripts such as Arabic are built from letters that overlap where they connect.
//! Marked as they are, every join would show a line across the stroke and the hatch would
//! leave gaps. Every edge is split where it meets another outline, a piece is kept only when
//! exactly one side of it is filled, and the pieces are chained back into closed outlines.
//! If that fails anywhere, the outlines are returned unchanged.

use crate::geometry::{Bounds, Poly, Pt, close, dist, lerp};
use std::collections::{HashMap, HashSet};

type Key = (i64, i64);

pub fn merge(shape: Vec<Poly>) -> Vec<Poly> {
    let outlines: Vec<Poly> = shape
        .iter()
        .filter(|c| c.len() >= 3)
        .map(|c| close(c.clone()))
        .collect();
    if outlines.len() < 2 {
        return shape;
    }
    try_merge(&outlines).unwrap_or(shape)
}

fn winding([x, y]: Pt, outlines: &[&Poly]) -> i32 {
    let mut w = 0;
    for e in outlines.iter().flat_map(|c| c.windows(2)) {
        let ([x1, y1], [x2, y2]) = (e[0], e[1]);
        let side = (x2 - x1) * (y - y1) - (x - x1) * (y2 - y1);
        if y1 <= y && y2 > y && side > 0.0 {
            w += 1;
        } else if y1 > y && y2 <= y && side < 0.0 {
            w -= 1;
        }
    }
    w
}

/// Is exactly one side of the middle of `a`-`b` filled?
fn is_border(a: Pt, b: Pt, offset: f64, group: &[&Poly]) -> bool {
    let len = dist(a, b);
    let mid = lerp(a, b, 0.5);
    let n = [-(b[1] - a[1]) / len * offset, (b[0] - a[0]) / len * offset];
    (winding([mid[0] + n[0], mid[1] + n[1]], group) == 0)
        != (winding([mid[0] - n[0], mid[1] - n[1]], group) == 0)
}

fn try_merge(cs: &[Poly]) -> Option<Vec<Poly>> {
    let boxes: Vec<Bounds> = cs.iter().filter_map(Bounds::of).collect();
    let all = Bounds::of(cs.iter().flatten())?;
    let span = all.width().max(all.height()).max(1e-9);
    let eps = (span * 1e-9).max(1e-7);
    let near: Vec<Vec<usize>> = (0..cs.len())
        .map(|i| {
            let a = &boxes[i];
            (0..cs.len())
                .filter(|&j| {
                    let b = &boxes[j];
                    j != i
                        && b.x0 <= a.x1 + eps
                        && b.x1 >= a.x0 - eps
                        && b.y0 <= a.y1 + eps
                        && b.y1 >= a.y0 - eps
                })
                .collect()
        })
        .collect();

    let mut splits: HashMap<(usize, usize), Vec<(f64, Pt)>> = HashMap::new();
    for i in 0..cs.len() {
        for &j in near[i].iter().filter(|&&j| j > i) {
            split_pair((i, &cs[i]), (j, &cs[j]), eps, &mut splits);
        }
    }

    let offset = (span * 1e-6).max(eps * 20.0);
    let mut out = Vec::new();
    let mut pieces: Vec<(Key, Key, Pt, Pt)> = Vec::new();
    let mut seen = HashSet::new();
    let key = |p: Pt| -> Key {
        (
            (p[0] / eps).round_ties_even() as i64,
            (p[1] / eps).round_ties_even() as i64,
        )
    };
    for (i, c) in cs.iter().enumerate() {
        if near[i].is_empty() {
            out.push(c.clone());
            continue;
        }
        let group: Vec<&Poly> = std::iter::once(c).chain(near[i].iter().map(|&j| &cs[j])).collect();
        let edges = c.len() - 1;
        if !(0..edges).any(|e| splits.contains_key(&(i, e))) {
            // crosses nothing: the whole outline is kept or dropped together
            let e = c.windows(2).find(|w| dist(w[0], w[1]) > eps)?;
            if is_border(e[0], e[1], offset, &group) {
                out.push(c.clone());
            }
            continue;
        }
        let mut verts = vec![c[0]];
        for e in 0..edges {
            let end = c[e + 1];
            if let Some(sp) = splits.get_mut(&(i, e)) {
                sp.sort_by(|a, b| a.0.total_cmp(&b.0));
                for &(_, p) in sp.iter() {
                    if dist(p, *verts.last()?) > eps && dist(p, end) > eps {
                        verts.push(p);
                    }
                }
            }
            if dist(end, *verts.last()?) > eps {
                verts.push(end);
            } else if e == edges - 1 {
                *verts.last_mut()? = end;
            }
        }
        for w in verts.windows(2) {
            let len = dist(w[0], w[1]);
            if len > eps
                && is_border(w[0], w[1], offset.min(len * 0.25), &group)
                && seen.insert((key(w[0]), key(w[1])))
            {
                pieces.push((key(w[0]), key(w[1]), w[0], w[1]));
            }
        }
    }
    chain(&pieces, &mut out)?;
    Some(out)
}

fn split_pair(
    (i, a): (usize, &Poly),
    (j, b): (usize, &Poly),
    eps: f64,
    splits: &mut HashMap<(usize, usize), Vec<(f64, Pt)>>,
) {
    for (ia, ea) in a.windows(2).enumerate() {
        let (p, p2) = (ea[0], ea[1]);
        let r = [p2[0] - p[0], p2[1] - p[1]];
        let rr = (r[0] * r[0] + r[1] * r[1]).max(1e-300);
        for (ib, eb) in b.windows(2).enumerate() {
            let (q, q2) = (eb[0], eb[1]);
            if p[0].min(p2[0]) > q[0].max(q2[0]) + eps
                || p[0].max(p2[0]) < q[0].min(q2[0]) - eps
                || p[1].min(p2[1]) > q[1].max(q2[1]) + eps
                || p[1].max(p2[1]) < q[1].min(q2[1]) - eps
            {
                continue;
            }
            let s = [q2[0] - q[0], q2[1] - q[1]];
            let ss = (s[0] * s[0] + s[1] * s[1]).max(1e-300);
            let cross = r[0] * s[1] - r[1] * s[0];
            let qp = [q[0] - p[0], q[1] - p[1]];
            let qpr = qp[0] * r[1] - qp[1] * r[0];
            if cross.abs() > 1e-12 * (rr * ss).sqrt() {
                let (t, u) = ((qp[0] * s[1] - qp[1] * s[0]) / cross, qpr / cross);
                let (ta, tb) = (eps / rr.sqrt(), eps / ss.sqrt());
                if t > -ta && t < 1.0 + ta && u > -tb && u < 1.0 + tb {
                    let at = [p[0] + t * r[0], p[1] + t * r[1]];
                    splits.entry((i, ia)).or_default().push((t, at));
                    splits.entry((j, ib)).or_default().push((u, at));
                }
            } else if qpr.abs() <= eps * rr.sqrt() {
                // both run along the same line: split each at the ends of the other
                for end in [q, q2] {
                    let t = ((end[0] - p[0]) * r[0] + (end[1] - p[1]) * r[1]) / rr;
                    if t > 0.0 && t < 1.0 {
                        splits.entry((i, ia)).or_default().push((t, end));
                    }
                }
                for end in [p, p2] {
                    let t = ((end[0] - q[0]) * s[0] + (end[1] - q[1]) * s[1]) / ss;
                    if t > 0.0 && t < 1.0 {
                        splits.entry((j, ib)).or_default().push((t, end));
                    }
                }
            }
        }
    }
}

fn chain(pieces: &[(Key, Key, Pt, Pt)], out: &mut Vec<Poly>) -> Option<()> {
    let mut starts: HashMap<Key, Vec<usize>> = HashMap::new();
    for (i, p) in pieces.iter().enumerate() {
        starts.entry(p.0).or_default().push(i);
    }
    let mut used = vec![false; pieces.len()];
    for first in 0..pieces.len() {
        if used[first] {
            continue;
        }
        used[first] = true;
        let (begin, mut cur, a, b) = pieces[first];
        let mut ring = vec![a, b];
        while (cur.0 - begin.0).abs() > 1 || (cur.1 - begin.1).abs() > 1 {
            // rounding can put the same point one step away
            let around = std::iter::once((0, 0))
                .chain((-1..=1).flat_map(|x| (-1..=1).map(move |y| (x, y))).filter(|&d| d != (0, 0)));
            let next = around
                .filter_map(|(dx, dy)| starts.get(&(cur.0 + dx, cur.1 + dy)))
                .flatten()
                .copied()
                .find(|&k| !used[k])?;
            used[next] = true;
            ring.push(pieces[next].3);
            cur = pieces[next].1;
        }
        let last = ring.len() - 1;
        ring[last] = ring[0];
        if ring.len() >= 4 {
            out.push(ring);
        }
    }
    Some(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geometry::rect;

    fn area(p: &Poly) -> f64 {
        p.windows(2)
            .map(|w| w[0][0] * w[1][1] - w[1][0] * w[0][1])
            .sum::<f64>()
            / 2.0
    }

    #[test]
    fn overlapping_squares_become_one() {
        let m = merge(vec![
            rect(0.0, 0.0, 10.0, 10.0, 0.0, 0.01),
            rect(5.0, 5.0, 10.0, 10.0, 0.0, 0.01),
        ]);
        assert_eq!(m.len(), 1);
        assert!((area(&m[0]) - 175.0).abs() < 1e-6);
    }

    #[test]
    fn squares_sharing_a_side_become_one() {
        let m = merge(vec![
            rect(0.0, 0.0, 10.0, 10.0, 0.0, 0.01),
            rect(10.0, 0.0, 10.0, 10.0, 0.0, 0.01),
        ]);
        assert_eq!(m.len(), 1);
        assert!((area(&m[0]) - 200.0).abs() < 1e-6);
    }

    #[test]
    fn holes_are_kept_and_inner_copies_dropped() {
        let mut hole = rect(3.0, 3.0, 4.0, 4.0, 0.0, 0.01);
        hole.reverse();
        let outer = rect(0.0, 0.0, 10.0, 10.0, 0.0, 0.01);
        assert_eq!(merge(vec![outer.clone(), hole]).len(), 2);
        let inner = rect(3.0, 3.0, 4.0, 4.0, 0.0, 0.01);
        assert_eq!(merge(vec![outer, inner]).len(), 1);
    }
}
