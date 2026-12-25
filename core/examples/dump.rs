//! Prints every line a project marks, in mm: `cargo run --example dump -- file.gfm`
use laserdesk_core::{document::Document, laser::{compiler::Job, settings::DeviceSettings}};

fn main() -> laserdesk_core::Result<()> {
    let path = std::env::args().nth(1).expect("a project file");
    let doc = Document::load(std::path::Path::new(&path))?;
    for b in Job::compile(&doc, &DeviceSettings::default(), None)?.blocks() {
        for l in b.lines.iter() {
            println!("{l:?}");
        }
    }
    Ok(())
}
