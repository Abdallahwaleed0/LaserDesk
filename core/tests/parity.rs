//! The Rust engine must send the same commands to the board as LaserDesk 0.23.4 (Python).
//! The reference files are written by tools/make_golden.py.

use laserdesk_core::document::Document;
use laserdesk_core::laser::{board::Board, compiler::Job, runner::execute, settings::DeviceSettings, transport::Simulator};
use laserdesk_core::text;
use std::collections::BTreeSet;
use std::io::Read;
use std::path::PathBuf;

const GET_VERSION: u16 = 0x0007; // status questions; how often they are asked does not matter

type Row = (bool, [u16; 6]);

fn compare(name: &str, same_order: bool) {
    let file = |ext: &str| PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/golden").join(format!("{name}.{ext}"));
    let mut bytes = Vec::new();
    flate2::read::GzDecoder::new(std::fs::File::open(file("bin.gz")).unwrap()).read_to_end(&mut bytes).unwrap();
    let want: Vec<Row> = bytes
        .chunks_exact(14)
        .map(|r| {
            let w = |i: usize| u16::from_le_bytes([r[i * 2], r[i * 2 + 1]]);
            (w(0) == 1, [w(1), w(2), w(3), w(4), w(5), w(6)])
        })
        .filter(|r| r.1[0] != GET_VERSION)
        .collect();

    let doc = Document::load(&file("gfm")).unwrap();
    let mut s: DeviceSettings = serde_json::from_str(&std::fs::read_to_string(file("json")).unwrap()).unwrap();
    s.line_width = 0.0; // the Python version marks on the edge itself
    let link = Simulator::new(0.0, s.galvo_per_mm()).recording();
    let log = link.log.clone();
    let mut board = Board::new(Box::new(link), s.clone());
    board.connect().unwrap();
    execute(&mut board, &Job::compile(&doc, &s, None).unwrap(), &s, &mut |_| {}).unwrap();
    let got: Vec<Row> = log.lock().unwrap().commands.iter().filter(|r| r.1[0] != GET_VERSION).copied().collect();

    if !same_order {
        // a merged outline may start at another of its corners; the marked places must be the same
        let places = |rows: &[Row]| -> BTreeSet<[u16; 2]> { rows.iter().filter(|r| r.0).map(|r| [r.1[1], r.1[2]]).collect() };
        assert_eq!(got.len(), want.len(), "{name}: number of commands");
        let missing: Vec<_> = places(&want).symmetric_difference(&places(&got)).copied().collect();
        assert!(missing.len() <= 4, "{name}: {missing:?}"); // jump delays and the like
        return;
    }

    let mut off_by_one = 0;
    for (i, (g, w)) in got.iter().zip(&want).enumerate() {
        // positions may differ by one mirror step (0.002 mm) from rounding in the last digit
        let same = g.0 == w.0 && g.1[0] == w.1[0] && g.1.iter().zip(w.1).all(|(a, b)| a.abs_diff(b) <= 1);
        assert!(same, "{name}: command {i} of {}: got {g:x?}, Python sent {w:x?}", want.len());
        off_by_one += usize::from(g != w);
    }
    assert_eq!(got.len(), want.len(), "{name}: number of commands");
    println!("{name}: {} commands, {off_by_one} differ by one step", got.len());
    assert!(off_by_one * 100 <= got.len(), "{name}: {off_by_one} of {} differ", got.len());
}

macro_rules! cases {
    ($($name:ident),*) => { $(#[test] fn $name() { compare(stringify!($name), true); })* };
}
cases!(demo, shapes, co2, rotary, text);

#[test]
fn arabic() {
    if text::fonts().iter().any(|f| f.label() == "DejaVu Sans") {
        compare("arabic", false);
    } else {
        eprintln!("skipped: DejaVu Sans is not installed");
    }
}
