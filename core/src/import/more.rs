//! Plotter files (PLT, HPGL) and Adobe Illustrator files (AI).
use super::Drawing;
use crate::geometry::{self as g, Matrix, Poly, Pt};
use crate::{Error, Result, err};
use lopdf::{Dictionary, Document, Object};

// ---------------------------------------------------------------- PLT (HPGL)

/// Plotter units: 40 to the millimetre.
const PLOTTER_UNIT: f64 = 0.025;

pub fn plt(data: &[u8]) -> Result<Drawing> {
    let mut out = Drawing::default();
    let mut pen = 1u32;
    let mut at: Pt = [0.0, 0.0];
    let (mut down, mut relative) = (false, false);
    let mut line: Poly = Vec::new();
    let mut seen = false;
    let layer = |pen: u32| format!("pen {pen}");
    let mut i = 0;
    while i < data.len() {
        let c = data[i];
        if c == 0x1b {
            // device control: ESC . letter, with numbers up to a colon
            i += 3;
            while i < data.len() && (data[i].is_ascii_digit() || data[i] == b';') {
                i += 1;
            }
            if data.get(i) == Some(&b':') {
                i += 1;
            }
            continue;
        }
        if !c.is_ascii_alphabetic() {
            i += 1;
            continue;
        }
        let Some(second) = data.get(i + 1).filter(|b| b.is_ascii_alphabetic()) else {
            i += 1;
            continue;
        };
        let name = [c.to_ascii_uppercase(), second.to_ascii_uppercase()];
        i += 2;
        if &name == b"LB" {
            // a label ends with the ETX sign
            while i < data.len() && data[i] != 3 {
                i += 1;
            }
            out.skip("text labels");
            continue;
        }
        let start = i;
        while i < data.len() && data[i] != b';' && !data[i].is_ascii_alphabetic() && data[i] != 0x1b {
            i += 1;
        }
        let numbers: Vec<f64> = String::from_utf8_lossy(&data[start..i])
            .split(|c: char| c == ',' || c.is_whitespace())
            .filter_map(|n| n.trim().parse::<f64>().ok())
            .filter(|n| n.is_finite())
            .collect();
        let mm = |v: f64| v * PLOTTER_UNIT;
        let flush = |line: &mut Poly, pen: u32, out: &mut Drawing| {
            if line.len() > 1 {
                out.add(&layer(pen), std::mem::take(line));
            } else {
                line.clear();
            }
        };
        match &name {
            b"IN" | b"DF" => {
                flush(&mut line, pen, &mut out);
                (down, relative) = (false, false);
                seen = true;
            }
            b"SP" => {
                flush(&mut line, pen, &mut out);
                pen = numbers.first().map_or(pen, |n| n.clamp(0.0, 255.0) as u32);
                seen = true;
            }
            b"PA" | b"PR" | b"PU" | b"PD" => {
                seen = true;
                match &name {
                    b"PA" => relative = false,
                    b"PR" => relative = true,
                    b"PU" => {
                        flush(&mut line, pen, &mut out);
                        down = false;
                    }
                    _ => down = true,
                }
                for xy in numbers.chunks_exact(2) {
                    let to = if relative { [at[0] + mm(xy[0]), at[1] + mm(xy[1])] } else { [mm(xy[0]), mm(xy[1])] };
                    if down {
                        if line.is_empty() {
                            line.push(at);
                        }
                        line.push(to);
                    }
                    at = to;
                }
            }
            b"CI" => {
                if let Some(r) = numbers.first().map(|r| mm(r.abs())).filter(|r| *r > 0.0) {
                    flush(&mut line, pen, &mut out);
                    out.add(&layer(pen), g::ellipse(at[0], at[1], r, r, g::TOLERANCE));
                }
            }
            b"AA" | b"AR" if numbers.len() >= 3 => {
                let center = if &name == b"AR" { [at[0] + mm(numbers[0]), at[1] + mm(numbers[1])] } else { [mm(numbers[0]), mm(numbers[1])] };
                let r = g::dist(center, at);
                let from = (at[1] - center[1]).atan2(at[0] - center[0]);
                let sweep = numbers[2].to_radians();
                let steps = ((sweep.abs() / (2.0 * (1.0 - (g::TOLERANCE / r.max(g::TOLERANCE)).min(1.0)).acos().max(0.01))).ceil() as usize).clamp(2, 2000);
                if down && line.is_empty() {
                    line.push(at);
                }
                for k in 1..=steps {
                    let a = from + sweep * k as f64 / steps as f64;
                    at = [center[0] + r * a.cos(), center[1] + r * a.sin()];
                    if down {
                        line.push(at);
                    }
                }
            }
            _ => {}
        }
    }
    if line.len() > 1 {
        out.add(&layer(pen), line);
    }
    if !seen {
        return err("This is not a plotter (HPGL) file");
    }
    Ok(out)
}

// ---------------------------------------------------------------- AI (Adobe Illustrator)

/// Points (1/72 inch) to millimetres.
const POINT: f64 = 25.4 / 72.0;

pub fn ai(data: &[u8]) -> Result<Drawing> {
    let head = &data[..data.len().min(1024)];
    let has = |what: &[u8]| head.windows(what.len()).any(|w| w == what);
    let out = if has(b"%PDF-") {
        ai_pdf(data)?
    } else if has(b"%!PS-Adobe") {
        ai_postscript(data)
    } else {
        return err("This is not an Adobe Illustrator file");
    };
    if out.layers.is_empty() {
        return err("No outlines were found in this Illustrator file. Save it in Illustrator with \"Create PDF Compatible File\" switched on, and turn text into outlines first");
    }
    Ok(out)
}

/// One path that is being built, in the units of the file.
#[derive(Default)]
struct Outline {
    done: Vec<Poly>,
    now: Poly,
}

impl Outline {
    fn move_to(&mut self, p: Pt) {
        self.end(false);
        self.now.push(p);
    }

    fn end(&mut self, close: bool) {
        let mut p = std::mem::take(&mut self.now);
        if close && p.len() > 2 {
            p = g::close(p);
        }
        if p.len() > 1 {
            self.done.push(p);
        }
    }

    fn paint(&mut self, close: bool, layer: &str, out: &mut Drawing) {
        self.end(close);
        for p in self.done.drain(..) {
            out.add(layer, p);
        }
    }

    fn drop_it(&mut self) {
        self.now.clear();
        self.done.clear();
    }
}

fn hex(rgb: [f64; 3]) -> String {
    let [r, g, b] = rgb.map(|v| (v.clamp(0.0, 1.0) * 255.0).round() as u8);
    format!("#{r:02x}{g:02x}{b:02x}")
}

fn colour(n: &[f64]) -> Option<[f64; 3]> {
    match n {
        [v] => Some([*v; 3]),
        [r, g, b] => Some([*r, *g, *b]),
        [c, m, y, k] => Some([(1.0 - c) * (1.0 - k), (1.0 - m) * (1.0 - k), (1.0 - y) * (1.0 - k)]),
        _ => None,
    }
}

// ---- the old kind (up to Illustrator 8): PostScript text

fn ai_postscript(data: &[u8]) -> Drawing {
    let mut out = Drawing::default();
    let text = String::from_utf8_lossy(data);
    let m = Matrix::scale(POINT, POINT);
    let mut path = Outline::default();
    let (mut stroke, mut fill) = ([0.0; 3], [0.0; 3]);
    let mut stack: Vec<f64> = Vec::new();
    let mut inside = true;
    for line in text.lines() {
        let line = line.trim();
        if line.starts_with("%%BeginSetup") || line.starts_with("%%BeginProlog") || line.starts_with("%%BeginResource") || line.starts_with("%%BeginData") || line.starts_with("%%BeginBinary") {
            inside = false;
        } else if line.starts_with("%%EndSetup") || line.starts_with("%%EndProlog") || line.starts_with("%%EndResource") || line.starts_with("%%EndData") || line.starts_with("%%EndBinary") {
            inside = true;
        }
        if !inside || line.starts_with('%') {
            continue;
        }
        // names in brackets, such as the name of a layer, are no commands
        let mut plain = String::with_capacity(line.len());
        let mut depth = 0;
        for c in line.chars() {
            match c {
                '(' => depth += 1,
                ')' if depth > 0 => depth -= 1,
                _ if depth == 0 => plain.push(c),
                _ => {}
            }
        }
        for word in plain.split_whitespace() {
            if let Ok(n) = word.parse::<f64>() {
                stack.push(n);
                continue;
            }
            let n = stack.len();
            let pt = |i: usize| m.apply([stack[i], stack[i + 1]]);
            match word {
                "m" if n >= 2 => path.move_to(pt(n - 2)),
                "l" | "L" if n >= 2 && !path.now.is_empty() => path.now.push(pt(n - 2)),
                "c" | "C" if n >= 6 && !path.now.is_empty() => g::cubic_to(&mut path.now, pt(n - 6), pt(n - 4), pt(n - 2), g::TOLERANCE),
                "v" | "V" if n >= 4 && !path.now.is_empty() => {
                    let first = path.now[path.now.len() - 1];
                    g::cubic_to(&mut path.now, first, pt(n - 4), pt(n - 2), g::TOLERANCE);
                }
                "y" | "Y" if n >= 4 && !path.now.is_empty() => g::cubic_to(&mut path.now, pt(n - 4), pt(n - 2), pt(n - 2), g::TOLERANCE),
                "S" => path.paint(false, &hex(stroke), &mut out),
                "s" => path.paint(true, &hex(stroke), &mut out),
                "f" | "F" => path.paint(true, &hex(fill), &mut out),
                "B" => path.paint(false, &hex(stroke), &mut out),
                "b" => path.paint(true, &hex(stroke), &mut out),
                "n" | "N" | "h" | "H" | "W" => path.drop_it(),
                "g" if n >= 1 => fill = [stack[n - 1]; 3],
                "G" if n >= 1 => stroke = [stack[n - 1]; 3],
                "k" if n >= 4 => fill = colour(&stack[n - 4..]).unwrap_or(fill),
                "K" if n >= 4 => stroke = colour(&stack[n - 4..]).unwrap_or(stroke),
                "Xa" if n >= 3 => fill = [stack[n - 3], stack[n - 2], stack[n - 1]],
                "XA" if n >= 3 => stroke = [stack[n - 3], stack[n - 2], stack[n - 1]],
                "TO" | "To" => out.skip("text (turn it into outlines in Illustrator)"),
                _ => {}
            }
            stack.clear();
        }
    }
    out
}

// ---- the new kind (Illustrator 9 and later): a PDF file

#[derive(Clone, Copy)]
struct Look {
    m: Matrix,
    stroke: [f64; 3],
    fill: [f64; 3],
}

fn ai_pdf(data: &[u8]) -> Result<Drawing> {
    let doc = Document::load_mem(data).map_err(|e| Error(format!("This Illustrator file could not be read: {e}")))?;
    if doc.is_encrypted() {
        return err("This Illustrator file is protected with a password");
    }
    let mut out = Drawing::default();
    let pages = doc.get_pages();
    if pages.len() > 1 {
        out.skip("further pages (only the first page was imported)");
    }
    let Some(&page) = pages.values().next() else { return Ok(out) };
    let content = doc.get_page_content(page);
    let resources = match doc.get_page_resources(page) {
        Ok((Some(own), _)) => Some(own.clone()),
        Ok((None, ids)) => ids.first().and_then(|id| doc.get_dictionary(*id).ok()).cloned(),
        Err(_) => None,
    };
    let look = Look { m: Matrix::scale(POINT, POINT), stroke: [0.0; 3], fill: [0.0; 3] };
    pdf_content(&doc, &content, resources.as_ref(), look, 0, &mut out);
    Ok(out)
}

fn number(o: &Object) -> Option<f64> {
    match o {
        Object::Integer(i) => Some(*i as f64),
        Object::Real(r) => Some(*r),
        _ => None,
    }
}

fn plain<'a>(doc: &'a Document, o: &'a Object) -> &'a Object {
    doc.dereference(o).map_or(o, |(_, o)| o)
}

fn pdf_content(doc: &Document, content: &[u8], resources: Option<&Dictionary>, start: Look, depth: usize, out: &mut Drawing) {
    let Ok(content) = lopdf::content::Content::decode(content) else {
        out.skip("a part that could not be read");
        return;
    };
    let mut look = start;
    let mut kept: Vec<Look> = Vec::new();
    let mut path = Outline::default();
    for op in &content.operations {
        let n: Vec<f64> = op.operands.iter().filter_map(number).collect();
        let pt = |i: usize| look.m.apply([n[i], n[i + 1]]);
        match op.operator.as_str() {
            "q" => kept.push(look),
            "Q" => look = kept.pop().unwrap_or(look),
            "cm" if n.len() == 6 => look.m = look.m.then_inner(Matrix::new(n[0], n[1], n[2], n[3], n[4], n[5])),
            "m" if n.len() == 2 => path.move_to(pt(0)),
            "l" if n.len() == 2 && !path.now.is_empty() => path.now.push(pt(0)),
            "c" if n.len() == 6 && !path.now.is_empty() => g::cubic_to(&mut path.now, pt(0), pt(2), pt(4), g::TOLERANCE),
            "v" if n.len() == 4 && !path.now.is_empty() => {
                let first = path.now[path.now.len() - 1];
                g::cubic_to(&mut path.now, first, pt(0), pt(2), g::TOLERANCE);
            }
            "y" if n.len() == 4 && !path.now.is_empty() => g::cubic_to(&mut path.now, pt(0), pt(2), pt(2), g::TOLERANCE),
            "h" => {
                let first = path.now.first().copied();
                path.end(true);
                if let Some(p) = first {
                    path.now.push(p);
                }
            }
            "re" if n.len() == 4 => {
                path.end(false);
                let (x, y, w, h) = (n[0], n[1], n[2], n[3]);
                let corners = [[x, y], [x + w, y], [x + w, y + h], [x, y + h], [x, y]];
                path.done.push(corners.iter().map(|p| look.m.apply(*p)).collect());
            }
            "S" => path.paint(false, &hex(look.stroke), out),
            "s" => path.paint(true, &hex(look.stroke), out),
            "f" | "F" | "f*" => path.paint(true, &hex(look.fill), out),
            "B" | "B*" => path.paint(false, &hex(look.stroke), out),
            "b" | "b*" => path.paint(true, &hex(look.stroke), out),
            "n" => path.drop_it(),
            "W" | "W*" => out.skip("clipping (hidden parts may show)"),
            "g" | "rg" | "k" | "sc" | "scn" => look.fill = colour(&n).unwrap_or(look.fill),
            "G" | "RG" | "K" | "SC" | "SCN" => look.stroke = colour(&n).unwrap_or(look.stroke),
            "BT" => out.skip("text (turn it into outlines in Illustrator)"),
            "BI" => out.skip("pictures inside the drawing"),
            "Do" => {
                let Some(Object::Name(name)) = op.operands.first() else { continue };
                let found = resources
                    .and_then(|r| r.get(b"XObject").ok())
                    .map(|o| plain(doc, o))
                    .and_then(|o| if let Object::Dictionary(d) = o { d.get(name).ok() } else { None })
                    .map(|o| plain(doc, o));
                let Some(Object::Stream(form)) = found else { continue };
                let is_form = matches!(form.dict.get(b"Subtype"), Ok(Object::Name(kind)) if kind == b"Form");
                if !is_form {
                    out.skip("pictures inside the drawing");
                    continue;
                }
                if depth >= 12 {
                    continue;
                }
                let mut inner = look;
                if let Ok(Object::Array(a)) = form.dict.get(b"Matrix").map(|o| plain(doc, o)) {
                    let v: Vec<f64> = a.iter().filter_map(number).collect();
                    if v.len() == 6 {
                        inner.m = inner.m.then_inner(Matrix::new(v[0], v[1], v[2], v[3], v[4], v[5]));
                    }
                }
                let own = match form.dict.get(b"Resources").map(|o| plain(doc, o)) {
                    Ok(Object::Dictionary(d)) => Some(d),
                    _ => resources,
                };
                let bytes = form.decompressed_content().unwrap_or_else(|_| form.content.clone());
                pdf_content(doc, &bytes, own, inner, depth + 1, out);
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geometry::Bounds;

    fn size(d: &Drawing) -> (f64, f64) {
        let b = Bounds::of(d.layers.iter().flat_map(|(_, s)| s.iter().flatten())).unwrap();
        (b.width(), b.height())
    }

    #[test]
    fn plotter_file() {
        let d = plt(b"IN;SP1;PU0,0;PD4000,0,4000,2000,0,2000,0,0;PU;SP2;PA1000,1000;CI400;PU100,100PR;PD400,0;").unwrap();
        assert_eq!(d.layers.len(), 2);
        assert_eq!(d.layers[0].0, "pen 1");
        let (w, h) = size(&d);
        assert!((w - 100.0).abs() < 1e-9 && (h - 50.0).abs() < 1e-9, "{w} {h}");
        // the circle: 10 mm radius around 25, 25, then a relative line of 10 mm
        let b = Bounds::of(d.layers[1].1[0].iter()).unwrap();
        assert!((b.width() - 20.0).abs() < 0.05);
        assert_eq!(d.layers[1].1[1], vec![[2.5, 2.5], [12.5, 2.5]]);
        assert!(plt(b"hello world").is_err());
    }

    #[test]
    fn old_illustrator_file() {
        let file = b"%!PS-Adobe-3.0\n%%Creator: Adobe Illustrator(TM) 8.0\n%%EndSetup\n(Layer 1) Ln\n0 0 0 1 K\n0 0 m\n72 0 L\n72 72 L\n0 72 L\ns\n1 0 0 0 k\n100 100 m\n100 150 150 150 150 100 c\nf\n%%EOF\n";
        let d = ai(file).unwrap();
        assert_eq!(d.layers.len(), 2);
        assert_eq!(d.layers[0].0, "#000000");
        assert_eq!(d.layers[1].0, "#00ffff");
        let square = &d.layers[0].1[0];
        assert_eq!(square.len(), 5);
        assert!((square[2][0] - 25.4).abs() < 1e-9 && (square[2][1] - 25.4).abs() < 1e-9);
        assert!(ai(b"just text").is_err());
    }

    #[test]
    fn new_illustrator_file() {
        // a small PDF, as Illustrator writes it when "Create PDF Compatible File" is on
        let content = "q 1 0 0 1 10 10 cm 1 0 0 RG 0 0 m 72 0 l 72 72 l h S Q 0 0 1 rg 0 0 144 72 re f BT ET";
        let parts = [
            "<< /Type /Catalog /Pages 2 0 R >>".to_string(),
            "<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_string(),
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 200 200] /Contents 4 0 R >>".to_string(),
            format!("<< /Length {} >>\nstream\n{content}\nendstream", content.len()),
        ];
        let mut file = String::from("%PDF-1.4\n");
        let mut places = Vec::new();
        for (i, part) in parts.iter().enumerate() {
            places.push(file.len());
            file += &format!("{} 0 obj\n{part}\nendobj\n", i + 1);
        }
        let table = file.len();
        file += &format!("xref\n0 {}\n0000000000 65535 f \n", parts.len() + 1);
        for p in places {
            file += &format!("{p:010} 00000 n \n");
        }
        file += &format!("trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{table}\n%%EOF\n", parts.len() + 1);
        let d = ai(file.as_bytes()).unwrap();
        assert_eq!(d.layers.len(), 2, "{:?}", d.layers.iter().map(|l| &l.0).collect::<Vec<_>>());
        assert_eq!(d.layers[0].0, "#ff0000");
        let triangle = &d.layers[0].1[0];
        assert_eq!(triangle.len(), 4);
        assert!((triangle[0][0] - 10.0 * POINT).abs() < 1e-9);
        assert_eq!(d.layers[1].0, "#0000ff");
        assert!((size(&d).0 - 144.0 * POINT).abs() < 1e-6);
        assert!(d.skipped.keys().any(|k| k.starts_with("text")));
    }
}
