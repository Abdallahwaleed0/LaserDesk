//! Prints every line a project marks, in mm: `cargo run --example dump -- file.gfm`.
//! A second argument sets the width of the laser line in mm (0 = mark on the edges).
use laserdesk_core::{document::Document, laser::{compiler::Job, settings::DeviceSettings}};

fn main() -> laserdesk_core::Result<()> {
    let path = std::env::args().nth(1).expect("a project file");
    let doc = Document::load(std::path::Path::new(&path))?;
    let mut s = DeviceSettings::default();
    if let Some(w) = std::env::args().nth(2) {
        s.line_width = w.parse().expect("a line width in mm");
    }
    for b in Job::compile(&doc, &s, None)?.blocks() {
        for l in b.lines.iter() {
            println!("{l:?}");
        }
    }
    Ok(())
}
