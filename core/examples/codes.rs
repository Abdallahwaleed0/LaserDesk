//! Prints every barcode type as an outline list, so that a scanner library can check them.
use laserdesk_core::barcode::{TYPES, encode};

fn main() {
    for kind in TYPES {
        let data = match kind {
            "EAN13" => "4006381333931",
            "EAN8" => "96385074",
            "UPCA" => "036000291452",
            "ITF" => "12345678",
            _ => "LD-2026",
        };
        match encode(kind, data, "M") {
            Ok(m) => println!("{kind}\t{data}\t{}", m.iter().map(|r| r.iter().map(|&b| if b { '1' } else { '0' }).collect::<String>()).collect::<Vec<_>>().join("/")),
            Err(e) => println!("{kind}\t{data}\tERROR {e}"),
        }
    }
}
