//! EZCAD2 lens correction files (.cor): a 65 x 65 grid of (dx, dy), as f64 or i32.

use crate::{Error, Result, err};
use std::path::Path;

const CELLS: usize = 65 * 65;

/// The board takes negative values as magnitude + 0x8000.
fn signed(v: i64) -> Result<u16> {
    let magnitude = u16::try_from(v.unsigned_abs()).ok().filter(|&m| m < 0x8000);
    match magnitude {
        Some(m) if v < 0 => Ok(m | 0x8000),
        Some(m) => Ok(m),
        None => err("The lens correction file holds values that are out of range"),
    }
}

pub fn read(path: &Path) -> Result<Vec<[u16; 2]>> {
    let data = std::fs::read(path)
        .map_err(|e| Error(format!("The lens correction file {} could not be read: {e}", path.display())))?;
    parse(&data)
}

fn parse(data: &[u8]) -> Result<Vec<[u16; 2]>> {
    let label: Vec<u8> = "LMC1COR_1.0".encode_utf16().flat_map(u16::to_le_bytes).collect();
    let (start, size) = if data.starts_with(&label) {
        (0x16 + 0x1FA, 8)
    } else {
        (0x16 + 0xE, 4)
    };
    let Some(body) = data.get(start..start + CELLS * 2 * size) else {
        return err("The lens correction file is too short");
    };
    let values = body.chunks_exact(size).map(|c| match c.try_into() {
        Ok(c) => f64::from_le_bytes(c).round_ties_even() as i64,
        Err(_) => i64::from(i32::from_le_bytes([c[0], c[1], c[2], c[3]])),
    });
    let values = values.map(signed).collect::<Result<Vec<u16>>>()?;
    Ok(values.chunks_exact(2).map(|c| [c[0], c[1]]).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn both_formats() {
        let mut float: Vec<u8> = "LMC1COR_1.0".encode_utf16().flat_map(u16::to_le_bytes).collect();
        float.resize(0x16 + 0x1FA, 0);
        let mut int = vec![0; 0x16 + 0xE];
        for i in 0..CELLS * 2 {
            let v = if i % 2 == 0 { 12 } else { -7 };
            float.extend(f64::from(v).to_le_bytes());
            int.extend(i32::to_le_bytes(v));
        }
        for file in [float, int] {
            let t = parse(&file).unwrap();
            assert_eq!((t.len(), t[0]), (CELLS, [12, 0x8007]));
            assert!(parse(&file[..file.len() - 1]).is_err());
        }
    }
}
