//! The language of the window. Every sentence and label goes through `tr`; the Arabic ones are in `ar.rs`.

use crate::ar;
use std::collections::HashMap;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};

static ARABIC: AtomicBool = AtomicBool::new(false);

pub fn set_arabic(on: bool) {
    ARABIC.store(on, Ordering::Relaxed);
}

pub fn is_arabic() -> bool {
    ARABIC.load(Ordering::Relaxed)
}

fn find(english: &str) -> Option<&'static str> {
    static TABLE: OnceLock<HashMap<&str, &str>> = OnceLock::new();
    TABLE.get_or_init(|| ar::WORDS.iter().copied().collect()).get(english).copied()
}

/// The words in the language of the window. What has no translation stays English.
pub fn tr(english: &str) -> &str {
    if !is_arabic() {
        return english;
    }
    let found = find(english);
    #[cfg(test)]
    if found.is_none() && !english.is_empty() {
        tests::MISSED.lock().unwrap().insert(english.to_owned());
    }
    found.unwrap_or(english)
}

/// A whole sentence from the engine, such as an error. It can hold names and numbers: `{}` in the
/// table stands for them.
pub fn sentence(english: &str) -> String {
    if !is_arabic() {
        return english.to_owned();
    }
    if let Some(s) = find(english) {
        return s.to_owned();
    }
    for (pattern, arabic) in ar::SENTENCES {
        if let Some(values) = fits(pattern, english) {
            let mut out = String::new();
            let mut values = values.into_iter();
            for (i, part) in arabic.split("{}").enumerate() {
                if i > 0 {
                    // a value can be a sentence of its own
                    out += &sentence(values.next().unwrap_or_default());
                }
                out += part;
            }
            return out;
        }
    }
    english.to_owned()
}

/// What stands at each `{}` of the pattern, or `None` when the text is a different one.
fn fits<'a>(pattern: &str, text: &'a str) -> Option<Vec<&'a str>> {
    let mut parts = pattern.split("{}");
    let mut rest = text.strip_prefix(parts.next()?)?;
    let mut out = Vec::new();
    let mut parts = parts.peekable();
    while let Some(part) = parts.next() {
        let at = if parts.peek().is_none() { rest.ends_with(part).then(|| rest.len() - part.len())? } else { rest.find(part)? };
        out.push(&rest[..at]);
        rest = &rest[at + part.len()..];
    }
    rest.is_empty().then_some(out)
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use std::collections::BTreeSet;
    use std::sync::Mutex;

    /// Words that were asked for in Arabic and are not in the table.
    pub static MISSED: Mutex<BTreeSet<String>> = Mutex::new(BTreeSet::new());

    #[test]
    fn sentences_with_values() {
        assert_eq!(fits("\"{}\" is outside the {} mm field", "\"Text 1\" is outside the 110 mm field"), Some(vec!["Text 1", "110"]));
        assert_eq!(fits("{}: {}", "a: b: c"), Some(vec!["a", "b: c"]));
        assert_eq!(fits("Stop {}", "Go on"), None);
    }

    #[test]
    fn the_table_is_sound() {
        let mut seen = BTreeSet::new();
        for (english, arabic) in ar::WORDS.iter().chain(ar::SENTENCES) {
            assert!(seen.insert(english), "twice: {english}");
            assert!(!arabic.trim().is_empty(), "{english}");
            assert_eq!(english.matches("{}").count(), arabic.matches("{}").count(), "{english}");
        }
    }
}
