//! CAD tools, jig and calibration give the same as the Python version. See tools/make_cad_golden.py.

use laserdesk_core::geometry::{Poly, Pt};
use laserdesk_core::jig::Jig;
use laserdesk_core::laser::settings::DeviceSettings;
use laserdesk_core::{cad, calibration};
use serde_json::Value;

fn golden(name: &str) -> Vec<Value> {
    let all: Value = serde_json::from_str(include_str!("golden/cad-tools.json")).unwrap();
    all[name].as_array().unwrap().clone()
}

fn get<T: serde::de::DeserializeOwned>(v: &Value) -> T {
    serde_json::from_value(v.clone()).unwrap()
}

/// Same corners, or for arcs drawn with other points: nowhere more than the tolerance apart.
fn same(a: &[Poly], b: &[Poly]) -> bool {
    let far = |a: &Poly, b: &Poly| a.iter().map(|&p| laserdesk_core::geometry::distance_to_poly(p, b)).fold(0.0, f64::max);
    a.len() == b.len() && a.iter().zip(b).all(|(a, b)| far(a, b) < 0.011 && far(b, a) < 0.011)
}

#[test]
fn parallel_lines() {
    for c in golden("offset") {
        let (shape, d, want): (Vec<Poly>, f64, Vec<Poly>) = (get(&c[0]), get(&c[1]), get(&c[2]));
        let got = cad::offset_shape(&shape, d, 0.01);
        assert!(same(&got, &want), "{shape:?} by {d}\n got {got:?}\nwant {want:?}");
    }
}

#[test]
fn round_corners() {
    for c in golden("round") {
        let (shape, r, want): (Vec<Poly>, f64, Vec<Poly>) = (get(&c[0]), get(&c[1]), get(&c[2]));
        let got: Vec<Poly> = shape.iter().map(|l| cad::round_line(l, r, 0.01)).collect();
        assert!(same(&got, &want), "{shape:?} by {r}\n got {got:?}\nwant {want:?}");
    }
}

#[test]
fn arcs() {
    for c in golden("arc") {
        let p: [Pt; 3] = get(&c[0]);
        let want: Option<[f64; 5]> = get(&c[1]);
        let got = cad::arc_through(p[0], p[1], p[2]).map(|a| [a.cx, a.cy, a.rx, a.start, a.sweep]);
        match (got, want) {
            (Some(g), Some(w)) => g.iter().zip(w).for_each(|(g, w)| assert!((g - w).abs() < 1e-6 * w.abs().max(1.0), "{p:?} {g} {w}")),
            (g, w) => assert_eq!(g, w),
        }
    }
}

#[test]
fn slots_and_calibration() {
    for c in golden("jig") {
        let j: Jig = get(&c[0]);
        assert_eq!(j.slots(), get::<Vec<Pt>>(&c[1]));
    }
    for c in golden("size") {
        assert_eq!(calibration::suggested_size(get(&c[0])), get::<f64>(&c[1]));
    }
    for c in golden("calibration") {
        let [field_size, scale_x, scale_y, size, x, y]: [f64; 6] = get(&c[0]);
        let s = DeviceSettings { field_size, scale_x, scale_y, ..Default::default() };
        let r = calibration::correct(&s, size, x, y).unwrap();
        let want: [f64; 5] = get(&c[1]);
        for (g, w) in [r.field_size, r.scale_x, r.scale_y, r.error_x, r.error_y].iter().zip(want) {
            assert!((g - w).abs() < 1e-6, "{g} {w}");
        }
        assert_eq!(r.uneven, get::<bool>(&c[2]));
    }
}
