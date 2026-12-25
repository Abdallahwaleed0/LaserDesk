//! EZCAD files, the material test grid and typed sizes give the same as the Python version.
//! See tools/make_step3_golden.py.

use laserdesk_core::document::Document;
use laserdesk_core::entity::{Context, Entity, Kind};
use laserdesk_core::geometry::Poly;
use laserdesk_core::presets::{self, TestGrid};
use laserdesk_core::{drafting, ezd};
use serde_json::Value;

fn golden(name: &str) -> Value {
    let all: Value = serde_json::from_str(include_str!("golden/step3.json")).unwrap();
    all[name].clone()
}

fn get<T: serde::de::DeserializeOwned>(v: &Value) -> T {
    serde_json::from_value(v.clone()).unwrap()
}

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-6
}

/// Same corners, or for curves drawn with other points: nowhere more than the tolerance apart.
fn same(a: &[Poly], b: &[Poly]) -> bool {
    let far = |a: &Poly, b: &Poly| a.iter().map(|&p| laserdesk_core::geometry::distance_to_poly(p, b)).fold(0.0, f64::max);
    a.len() == b.len() && a.iter().zip(b).all(|(a, b)| far(a, b) < 0.011 && far(b, a) < 0.011)
}

/// One object against what Python made of it; `parent` moves the children of a group.
fn check(e: &Entity, want: &Value, path: &str) {
    let ctx = Context::default();
    let kind = match &e.kind {
        Kind::Path(_) => "PathEntity",
        Kind::Rect(_) => "RectEntity",
        Kind::Group(_) => "GroupEntity",
        Kind::Image(_) => "ImageEntity",
        Kind::Text(_) => "TextEntity",
        _ => "?",
    };
    assert_eq!(kind, want["type"], "{path}");
    assert_eq!(e.name, want["name"].as_str().unwrap(), "{path}");
    assert_eq!(e.pen as u64, want["pen"].as_u64().unwrap(), "{path} pen");
    let b = e.bounds(&ctx).unwrap().unwrap();
    let wb: [f64; 4] = get(&want["bounds"]);
    for (got, want) in [b.x0, b.y0, b.x1, b.y1].into_iter().zip(wb) {
        assert!((got - want).abs() < 0.011, "{path} bounds {b:?} {wb:?}");
    }
    let (on, sets): (bool, Vec<[f64; 5]>) = get(&want["hatch"]);
    assert_eq!(e.hatch.enabled, on, "{path} fill");
    let mine: Vec<[f64; 5]> = e.hatch.sets.iter().map(|s| [s.angle, s.spacing, s.edge_offset, s.start_offset, s.end_offset]).collect();
    assert_eq!(mine, sets, "{path} fill");
    if let Some(shape) = want.get("shape") {
        let shape: Vec<Poly> = get(shape);
        assert!(same(&e.shape(&ctx).unwrap(), &shape), "{path} outline");
    }
    if let (Kind::Group(g), Some(children)) = (&e.kind, want.get("children")) {
        let children = children.as_array().unwrap();
        assert_eq!(g.children.len(), children.len(), "{path}");
        for (i, (c, w)) in g.children.iter().zip(children).enumerate() {
            check(c, w, &format!("{path}/{i}"));
        }
    }
}

#[test]
fn ezcad_file() {
    let want = golden("ezd");
    let data = include_bytes!("golden/sample.ezd");
    assert!(ezd::is_ezd(data));
    let file = ezd::read(data, 2000.0).unwrap();
    let entities = want["entities"].as_array().unwrap();
    assert_eq!(file.entities.len(), entities.len());
    for (i, (e, w)) in file.entities.iter().zip(entities).enumerate() {
        check(e, w, &i.to_string());
    }
    let skipped: std::collections::BTreeMap<String, usize> = get(&want["skipped"]);
    assert_eq!(file.skipped, skipped);
    let pens = want["pens"].as_array().unwrap();
    assert_eq!(file.pens.len(), pens.len());
    for (p, w) in file.pens.iter().zip(pens) {
        assert_eq!(p.color, w["color"].as_str().unwrap());
        let n = |k: &str| w[k].as_f64().unwrap();
        assert_eq!(f64::from(p.loop_count), n("loop_count"));
        let pairs = [
            (p.speed, "speed"), (p.power, "power"), (p.frequency, "frequency"), (p.laser_on_delay, "laser_on_delay"),
            (p.laser_off_delay, "laser_off_delay"), (p.end_delay, "end_delay"), (p.jump_speed, "jump_speed"),
            (p.jump_delay_min, "jump_delay_min"), (p.jump_delay_max, "jump_delay_max"),
        ];
        for (got, key) in pairs {
            assert_eq!(got, n(key), "{key}");
        }
    }
    // only the pens the drawing uses are taken over
    let mut doc = Document::default();
    let before = doc.pens[2].clone();
    assert_eq!(ezd::apply_pens(&file.pens, &file.entities, &mut doc.pens), 3);
    assert_eq!((doc.pens[1].speed, doc.pens[1].loop_count, doc.pens[1].color.as_str()), (1200.0, 3, "#0000ff"));
    assert_eq!(doc.pens[2].speed, 900.0);
    assert_ne!(doc.pens[2], before);
}

#[test]
fn damaged_ezcad_files_give_an_error() {
    let data = include_bytes!("golden/sample.ezd");
    assert!(ezd::read(b"hello world, this is not a drawing", 2000.0).is_err());
    assert!(ezd::read(&data[..0x160], 2000.0).is_err());
    // cut anywhere, or with bytes changed: an error or a shorter drawing, never a crash
    for cut in (0x170..data.len()).step_by(37) {
        let _ = ezd::read(&data[..cut], 2000.0);
    }
    let mut seed = 12345u32;
    for _ in 0..300 {
        let mut d = data.to_vec();
        for _ in 0..4 {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let at = 0x158 + (seed >> 8) as usize % (d.len() - 0x158);
            d[at] = (seed >> 3) as u8;
        }
        let _ = ezd::read(&d, 2000.0);
    }
}

#[test]
fn ezcad_file_through_import() {
    let dir = std::env::temp_dir().join(format!("ld-ezd-{}", std::process::id()));
    std::fs::create_dir_all(dir.join("out")).unwrap();
    std::fs::write(dir.join("job.EZD"), include_bytes!("golden/sample.ezd")).unwrap();
    std::fs::write(dir.join("bad.ezd"), b"nothing").unwrap();
    let got = laserdesk_core::import::import(&dir.join("job.EZD"), 0, 2000.0).unwrap();
    // EZCAD positions are kept
    let b = got.entities[1].bounds(&Context::default()).unwrap().unwrap();
    assert!(close(b.x0, 45.0) && close(b.x1, 65.0));
    assert_eq!(got.ezd_pens.len(), 3);
    assert_eq!(got.warnings, ["Left out: delay (1)"]);
    let files = [dir.join("bad.ezd"), dir.join("job.EZD")];
    let done = ezd::convert_files(&files, &dir.join("out"), 2000.0);
    assert_eq!(done.len(), 2);
    assert!(done[0].1.is_err() && done[0].0 == "bad.ezd");
    assert_eq!(done[1].1.as_deref(), Ok("7 objects, 3 pens, 1 left out"));
    let doc = Document::load(&dir.join("out/job.gfm")).unwrap();
    assert_eq!((doc.entities.len(), doc.pens[1].speed), (7, 1200.0));
    // a project that is there already is never overwritten
    assert!(ezd::convert_files(&files, &dir.join("out"), 2000.0)[1].1.is_err());
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn material_test_grid() {
    for case in golden("grid").as_array().unwrap() {
        let a = &case["args"];
        let d = TestGrid::default();
        let n = |k: &str, d: f64| a.get(k).and_then(Value::as_f64).unwrap_or(d);
        let grid = TestGrid {
            power_from: n("power_from", d.power_from),
            power_to: n("power_to", d.power_to),
            columns: n("columns", d.columns.into()) as u32,
            speed_from: n("speed_from", d.speed_from),
            speed_to: n("speed_to", d.speed_to),
            rows: n("rows", d.rows.into()) as u32,
            frequency: n("frequency", d.frequency),
            cell: n("cell", d.cell),
            gap: n("gap", d.gap),
            label_height: n("label_height", d.label_height),
            first_pen: n("first_pen", d.first_pen as f64) as usize,
            labels: a.get("labels").and_then(Value::as_bool).unwrap_or(true),
            ..d
        };
        let mut doc = Document::default();
        let id = grid.build(&mut doc).unwrap();
        check(doc.find(&id).unwrap(), &case["group"], "grid");
        let pens: std::collections::BTreeMap<String, (String, f64, f64, f64)> = get(&case["pens"]);
        for (i, p) in doc.pens.iter().enumerate() {
            match pens.get(&i.to_string()) {
                Some(w) => assert_eq!((&p.name, p.speed, p.power, p.frequency), (&w.0, w.1, w.2, w.3)),
                None => assert!(!p.name.starts_with("Test")),
            }
        }
    }
}

#[test]
fn built_in_presets() {
    let want = golden("presets");
    let mine = presets::builtin();
    assert_eq!(mine.len(), want.as_array().unwrap().len());
    for (p, w) in mine.iter().zip(want.as_array().unwrap()) {
        assert_eq!((&p.name, &p.material, &p.note), (&get(&w[0]), &get(&w[1]), &get(&w[2])));
        assert_eq!(p.summary(), w[3].as_str().unwrap());
        for (k, v) in w[4].as_object().unwrap() {
            assert_eq!(p.pen[k].as_f64(), v.as_f64(), "{} {k}", p.name);
        }
        let hatch = w[5].as_object().unwrap();
        assert_eq!(p.hatch.len(), hatch.len());
        for (k, v) in hatch {
            assert!(p.hatch[k].as_f64() == v.as_f64() && p.hatch[k].as_bool() == v.as_bool(), "{} {k}", p.name);
        }
    }
}

#[test]
fn typed_sizes() {
    for c in golden("numbers").as_array().unwrap() {
        let (text, want): (String, Option<f64>) = (get(&c[0]), get(&c[1]));
        assert_eq!(drafting::parse_number(&text), want, "{text}");
    }
    for c in golden("snaps").as_array().unwrap() {
        let (a, step, want): (f64, f64, f64) = (get(&c[0]), get(&c[1]), get(&c[2]));
        assert!(close(drafting::snap_angle(a, step), want), "{a} {step}");
    }
    type Line = ([f64; 2], [f64; 2], f64, Option<f64>, Option<f64>, [f64; 2], f64, f64);
    for c in golden("lines").as_array().unwrap() {
        let (s, m, step, len, angle, p, a, l): Line = get(c);
        let (gp, ga, gl) = drafting::line_target(s, m, step, len, angle);
        assert!(close(gp[0], p[0]) && close(gp[1], p[1]) && close(ga, a) && close(gl, l), "{c}");
    }
    for c in golden("circles").as_array().unwrap() {
        let (s, m, r, d, want): ([f64; 2], [f64; 2], Option<f64>, Option<f64>, f64) = get(c);
        assert!(close(drafting::circle_radius(s, m, r, d), want), "{c}");
    }
    type Corner = ([f64; 2], [f64; 2], Option<f64>, Option<f64>, [f64; 2]);
    for c in golden("corners").as_array().unwrap() {
        let (s, m, w, h, want): Corner = get(c);
        let got = drafting::corner_target(s, m, w, h);
        assert!(close(got[0], want[0]) && close(got[1], want[1]), "{c}");
    }
}
