//! Barcodes as rows of modules (true = mark).

use crate::{Error, Result, err};

pub const TYPES: [&str; 8] = [
    "QR", "DataMatrix", "Code128", "Code39", "EAN13", "UPCA", "EAN8", "ITF",
];

pub fn is_2d(kind: &str) -> bool {
    kind.eq_ignore_ascii_case("qr") || kind.eq_ignore_ascii_case("datamatrix")
}

/// Rows from top to bottom. 1D codes give one row.
pub fn encode(kind: &str, data: &str, ecl: &str) -> Result<Vec<Vec<bool>>> {
    if data.is_empty() {
        return err("The barcode has no content");
    }
    Ok(match kind.to_ascii_lowercase().as_str() {
        "qr" => qr(data, ecl)?,
        "datamatrix" => data_matrix(data)?,
        "code128" => vec![code128(data)?],
        "code39" => vec![code39(data)?],
        "ean13" => vec![ean13(&digits(data))?],
        "upca" => {
            let d = digits(data);
            if !matches!(d.len(), 11 | 12) {
                return err("UPC-A needs 11 or 12 digits");
            }
            vec![ean13(&[&[0], &d[..]].concat())?]
        }
        "ean8" => vec![ean8(digits(data))?],
        "itf" => vec![itf(digits(data))?],
        _ => return err(format!("Unknown barcode type \"{kind}\"")),
    })
}

fn qr(data: &str, ecl: &str) -> Result<Vec<Vec<bool>>> {
    let level = match ecl {
        "L" => qrcode::EcLevel::L,
        "Q" => qrcode::EcLevel::Q,
        "H" => qrcode::EcLevel::H,
        _ => qrcode::EcLevel::M,
    };
    let code = qrcode::QrCode::with_error_correction_level(data, level)
        .map_err(|_| Error("The text is too long for a QR code".into()))?;
    let dark = code.to_colors().into_iter().map(|c| c == qrcode::Color::Dark);
    let dark: Vec<bool> = dark.collect();
    Ok(dark.chunks(code.width()).map(<[bool]>::to_vec).collect())
}

fn data_matrix(data: &str) -> Result<Vec<Vec<bool>>> {
    let code = datamatrix::DataMatrix::encode_str(data, datamatrix::SymbolList::default().enforce_square())
        .map_err(|_| Error("This text does not fit in a Data Matrix code".into()))?;
    let bits = code.bitmap();
    let mut out = vec![vec![false; bits.width()]; bits.height()];
    for (x, y) in bits.pixels() {
        out[y][x] = true;
    }
    Ok(out)
}

fn digits(data: &str) -> Vec<u8> {
    data.bytes().filter(u8::is_ascii_digit).map(|b| b - b'0').collect()
}

/// Bars and gaps in turn, starting with a bar.
fn bars(out: &mut Vec<bool>, widths: impl IntoIterator<Item = usize>) {
    for (i, w) in widths.into_iter().enumerate() {
        out.extend(std::iter::repeat_n(i % 2 == 0, w));
    }
}

fn code128(text: &str) -> Result<Vec<bool>> {
    const START_B: usize = 104;
    const START_C: usize = 105;
    let t = text.as_bytes();
    if !t.iter().all(|b| (32..=126).contains(b)) {
        return err("Code 128 can only hold English letters, digits and signs");
    }
    let mut vals: Vec<usize> = Vec::new();
    let mut set_c = false;
    let mut i = 0;
    while i < t.len() {
        let run = t[i..].iter().take_while(|b| b.is_ascii_digit()).count();
        // set C packs two digits into one symbol; switching only pays off for longer runs
        let to_end = run >= 2 && run % 2 == 0 && run == t.len() - i && (set_c || i == 0);
        if run >= 4 || to_end {
            if !set_c {
                vals.push(if vals.is_empty() { START_C } else { 99 });
                set_c = true;
            }
            let end = i + run / 2 * 2;
            vals.extend(t[i..end].chunks(2).map(|c| usize::from(c[0] - b'0') * 10 + usize::from(c[1] - b'0')));
            i = end;
            continue;
        }
        if set_c || vals.is_empty() {
            vals.push(if vals.is_empty() { START_B } else { 100 });
            set_c = false;
        }
        vals.push(usize::from(t[i]) - 32);
        i += 1;
    }
    let sum: usize = vals[0] + vals.iter().enumerate().map(|(k, v)| k * v).sum::<usize>();
    vals.push(sum % 103);
    vals.push(106);
    let mut out = Vec::new();
    for v in vals {
        bars(&mut out, C128[v].bytes().map(|b| usize::from(b - b'0')));
    }
    Ok(out)
}

fn code39(text: &str) -> Result<Vec<bool>> {
    let mut out = Vec::new();
    for c in format!("*{}*", text.to_ascii_uppercase()).chars() {
        let Some((_, w)) = C39.iter().find(|(k, _)| *k == c) else {
            return err(format!("Code 39 cannot hold \"{c}\""));
        };
        if !out.is_empty() {
            out.push(false);
        }
        bars(&mut out, w.bytes().map(|b| if b == b'w' { 3 } else { 1 }));
    }
    if text.contains('*') {
        return err("Code 39 cannot hold \"*\"");
    }
    Ok(out)
}

fn check_digit(d: &[u8]) -> u8 {
    let sum: u32 = d.iter().rev().enumerate().map(|(i, &v)| u32::from(v) * if i % 2 == 0 { 3 } else { 1 }).sum();
    ((10 - sum % 10) % 10) as u8
}

/// Add the check digit, or make sure that the given one is right.
fn checked(mut d: Vec<u8>, len: usize, name: &str) -> Result<Vec<u8>> {
    if d.len() == len - 1 {
        d.push(check_digit(&d));
    }
    if d.len() != len {
        return err(format!("{name} needs {} or {len} digits", len - 1));
    }
    let want = check_digit(&d[..len - 1]);
    if d[len - 1] != want {
        return err(format!("The last digit of this {name} number should be {want}"));
    }
    Ok(d)
}

fn push_bits(out: &mut Vec<bool>, bits: &str) {
    out.extend(bits.bytes().map(|b| b == b'1'));
}

fn ean13(d: &[u8]) -> Result<Vec<bool>> {
    let d = checked(d.to_vec(), 13, "EAN-13")?;
    let parity = EAN_PARITY[usize::from(d[0])].as_bytes();
    let mut out = Vec::new();
    push_bits(&mut out, "101");
    for (i, &v) in d[1..7].iter().enumerate() {
        let table = if parity[i] == b'L' { &EAN_L } else { &EAN_G };
        push_bits(&mut out, table[usize::from(v)]);
    }
    push_bits(&mut out, "01010");
    d[7..].iter().for_each(|&v| push_bits(&mut out, EAN_R[usize::from(v)]));
    push_bits(&mut out, "101");
    Ok(out)
}

fn ean8(d: Vec<u8>) -> Result<Vec<bool>> {
    let d = checked(d, 8, "EAN-8")?;
    let mut out = Vec::new();
    push_bits(&mut out, "101");
    d[..4].iter().for_each(|&v| push_bits(&mut out, EAN_L[usize::from(v)]));
    push_bits(&mut out, "01010");
    d[4..].iter().for_each(|&v| push_bits(&mut out, EAN_R[usize::from(v)]));
    push_bits(&mut out, "101");
    Ok(out)
}

fn itf(mut d: Vec<u8>) -> Result<Vec<bool>> {
    if d.is_empty() {
        return err("An ITF code needs digits");
    }
    if d.len() == 13 {
        d.push(check_digit(&d)); // ITF-14
    }
    if d.len() % 2 == 1 {
        d.insert(0, 0);
    }
    let width = |b: u8| if b == b'w' { 3 } else { 1 };
    let mut out = Vec::new();
    bars(&mut out, [1; 4]);
    for pair in d.chunks(2) {
        let (a, b) = (ITF[usize::from(pair[0])].bytes(), ITF[usize::from(pair[1])].bytes());
        bars(&mut out, a.zip(b).flat_map(|(a, b)| [width(a), width(b)]));
    }
    bars(&mut out, [3, 1, 1]);
    Ok(out)
}

#[rustfmt::skip]
const C128: [&str; 107] = ["212222", "222122", "222221", "121223", "121322", "131222", "122213", "122312", "132212", "221213", "221312", "231212", "112232", "122132", "122231", "113222", "123122", "123221", "223211", "221132", "221231", "213212", "223112", "312131", "311222", "321122", "321221", "312212", "322112", "322211", "212123", "212321", "232121", "111323", "131123", "131321", "112313", "132113", "132311", "211313", "231113", "231311", "112133", "112331", "132131", "113123", "113321", "133121", "313121", "211331", "231131", "213113", "213311", "213131", "311123", "311321", "331121", "312113", "312311", "332111", "314111", "221411", "431111", "111224", "111422", "121124", "121421", "141122", "141221", "112214", "112412", "122114", "122411", "142112", "142211", "241211", "221114", "413111", "241112", "134111", "111242", "121142", "121241", "114212", "124112", "124211", "411212", "421112", "421211", "212141", "214121", "412121", "111143", "111341", "131141", "114113", "114311", "411113", "411311", "113141", "114131", "311141", "411131", "211412", "211214", "211232", "2331112"];
#[rustfmt::skip]
const C39: [(char, &str); 44] = [('0', "nnnwwnwnn"), ('1', "wnnwnnnnw"), ('2', "nnwwnnnnw"), ('3', "wnwwnnnnn"), ('4', "nnnwwnnnw"), ('5', "wnnwwnnnn"), ('6', "nnwwwnnnn"), ('7', "nnnwnnwnw"), ('8', "wnnwnnwnn"), ('9', "nnwwnnwnn"), ('A', "wnnnnwnnw"), ('B', "nnwnnwnnw"), ('C', "wnwnnwnnn"), ('D', "nnnnwwnnw"), ('E', "wnnnwwnnn"), ('F', "nnwnwwnnn"), ('G', "nnnnnwwnw"), ('H', "wnnnnwwnn"), ('I', "nnwnnwwnn"), ('J', "nnnnwwwnn"), ('K', "wnnnnnnww"), ('L', "nnwnnnnww"), ('M', "wnwnnnnwn"), ('N', "nnnnwnnww"), ('O', "wnnnwnnwn"), ('P', "nnwnwnnwn"), ('Q', "nnnnnnwww"), ('R', "wnnnnnwwn"), ('S', "nnwnnnwwn"), ('T', "nnnnwnwwn"), ('U', "wwnnnnnnw"), ('V', "nwwnnnnnw"), ('W', "wwwnnnnnn"), ('X', "nwnnwnnnw"), ('Y', "wwnnwnnnn"), ('Z', "nwwnwnnnn"), ('-', "nwnnnnwnw"), ('.', "wwnnnnwnn"), (' ', "nwwnnnwnn"), ('$', "nwnwnwnnn"), ('/', "nwnwnnnwn"), ('+', "nwnnnwnwn"), ('%', "nnnwnwnwn"), ('*', "nwnnwnwnn")];
#[rustfmt::skip]
const EAN_L: [&str; 10] = ["0001101", "0011001", "0010011", "0111101", "0100011", "0110001", "0101111", "0111011", "0110111", "0001011"];
#[rustfmt::skip]
const EAN_G: [&str; 10] = ["0100111", "0110011", "0011011", "0100001", "0011101", "0111001", "0000101", "0010001", "0001001", "0010111"];
#[rustfmt::skip]
const EAN_R: [&str; 10] = ["1110010", "1100110", "1101100", "1000010", "1011100", "1001110", "1010000", "1000100", "1001000", "1110100"];
#[rustfmt::skip]
const EAN_PARITY: [&str; 10] = ["LLLLLL", "LLGLGG", "LLGGLG", "LLGGGL", "LGLLGG", "LGGLLG", "LGGGLL", "LGLGLG", "LGLGGL", "LGGLGL"];
#[rustfmt::skip]
const ITF: [&str; 10] = ["nnwwn", "wnnnw", "nwnnw", "wwnnn", "nnwnw", "wnwnn", "nwwnn", "nnnww", "wnnwn", "nwnwn"];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn check_digits() {
        assert_eq!(check_digit(&digits("400638133393")), 1);
        assert!(encode("EAN13", "4006381333932", "").is_err());
        assert_eq!(encode("EAN13", "400638133393", "").unwrap()[0].len(), 95);
        assert_eq!(encode("EAN8", "7351353", "").unwrap()[0].len(), 67);
    }

    #[test]
    fn wrong_content_is_refused() {
        assert!(encode("Code39", "a#b", "").is_err());
        assert!(encode("Code128", "\u{645}", "").is_err());
        assert!(encode("QR", "", "M").is_err());
    }
}
