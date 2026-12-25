//! Renders Arabic and mixed text with every font on this PC, to find fonts that break the text engine.
use laserdesk_core::text::{TextParams, fonts, missing_letters, render};

fn main() {
    let samples = ["م", "مر", "مرحبا بك 123 لا", "TEXTم", "اللّٰه ﷺ ﷲ", "ABC مرحبا 2026\nسطر ثان", "ـــ،؛؟ ٠١٢٣", "لالالا لأ لإ لآ", "\u{200f}\u{200d}م\u{200c}", " ", "ئ", "گچپژ کی"];
    let all = fonts();
    let mut bad = 0;
    let only = std::env::args().nth(1);
    for f in all.iter().filter(|f| only.as_ref().is_none_or(|o| f.label().contains(o.as_str()))) {
        let name = f.label();
        for s in samples {
            for end in s.char_indices().map(|(i, c)| i + c.len_utf8()) {
                let part = &s[..end];
                for (arc, slant) in [(0.0, 0.0), (20.0, 12.0)] {
                    let p = TextParams { font: name.clone(), arc_radius: arc, arc_angle: slant, ..Default::default() };
                    let r = std::panic::catch_unwind(|| {
                        let _ = render(part, &p, 0.01);
                        let _ = missing_letters(part, &p.font);
                    });
                    if r.is_err() {
                        bad += 1;
                        println!("PANIC font {name:?} text {part:?} arc {arc}");
                    }
                }
            }
        }
    }
    println!("{} fonts, {bad} panics", all.len());
}
