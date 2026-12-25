//! Reads a project and machine settings and writes them again: `resave in.gfm out.gfm in.json out.json`
use laserdesk_core::{document::Document, laser::settings::DeviceSettings};
use std::path::Path;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let a: Vec<String> = std::env::args().skip(1).collect();
    Document::load(Path::new(&a[0]))?.save(Path::new(&a[1]))?;
    let s: DeviceSettings = serde_json::from_str(&std::fs::read_to_string(&a[2])?)?;
    std::fs::write(&a[3], serde_json::to_string(&s)?)?;
    Ok(())
}
