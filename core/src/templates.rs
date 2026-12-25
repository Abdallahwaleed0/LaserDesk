//! Saved designs that values from a website are filled into. Plain `.gfm` files in one folder.

use crate::document::Document;
use crate::laser::settings::config_dir;
use crate::{Error, Result, err};
use std::path::{Path, PathBuf};

/// `folder` empty = the usual place in the settings folder.
pub fn folder(folder: &str) -> PathBuf {
    if folder.trim().is_empty() { config_dir().join("templates") } else { folder.trim().into() }
}

/// Names (without the ending) of the files of one type in a folder.
pub(crate) fn files(dir: &Path, ending: &str) -> Vec<String> {
    let mut out: Vec<String> = std::fs::read_dir(dir).into_iter().flatten().flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case(ending)))
        .filter_map(|p| Some(p.file_stem()?.to_string_lossy().into_owned()))
        .collect();
    out.sort_by_key(|n| n.to_lowercase());
    out
}

/// A name made safe for a file. Slashes and the like become `_`, so it cannot leave its folder.
pub(crate) fn file_name(name: &str) -> Result<String> {
    let clean: String = name.chars().map(|c| if c.is_control() || r#"\/:*?"<>|"#.contains(c) { '_' } else { c }).collect();
    let clean: String = clean.trim_matches([' ', '.']).chars().take(80).collect();
    let clean = clean.trim_end_matches([' ', '.']);
    if clean.is_empty() { err("Type a name first") } else { Ok(clean.into()) }
}

pub fn names(dir: &Path) -> Vec<String> {
    files(dir, "gfm")
}

pub fn path(dir: &Path, name: &str) -> Result<PathBuf> {
    Ok(dir.join(format!("{}.gfm", file_name(name)?)))
}

pub fn save(dir: &Path, name: &str, doc: &Document) -> Result<()> {
    std::fs::create_dir_all(dir).map_err(|e| Error(format!("The templates folder could not be created: {e}")))?;
    let mut d = doc.clone();
    d.mark_count = 0;
    d.save(&path(dir, name)?)
}

/// The template a tag asks for; without a name the usual one, or the only one there is.
pub fn find(dir: &Path, wanted: &str, usual: &str) -> Result<PathBuf> {
    let all = names(dir);
    let is = |want: &str| all.iter().find(|n| n.to_lowercase() == want.trim().to_lowercase()).cloned();
    let name = if !wanted.trim().is_empty() {
        // never another design than the one asked for
        is(wanted).ok_or_else(|| Error(format!("There is no template named \"{wanted}\". Design the tag, then save it as a template with this name")))?
    } else if let Some(n) = is(usual) {
        n
    } else if let [only] = &all[..] {
        only.clone()
    } else {
        return err("The website did not say which template to use. Choose the usual template in the inbox settings");
    };
    path(dir, &name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_stay_inside_the_folder() {
        assert_eq!(file_name("../../etc/passwd").unwrap(), "_.._etc_passwd");
        assert_eq!(file_name(" شهادة 1. ").unwrap(), "شهادة 1");
        assert!(file_name(" .. ").is_err());
    }

    #[test]
    fn finds_the_right_template() {
        let d = std::env::temp_dir().join(format!("ld-tpl-{}", std::process::id()));
        save(&d, "Standard", &Document::default()).unwrap();
        assert!(find(&d, "", "").is_ok());
        save(&d, "gold", &Document::default()).unwrap();
        assert!(find(&d, "", "").is_err());
        assert!(find(&d, "standard", "gold").unwrap().ends_with("Standard.gfm"));
        assert!(find(&d, "", "GOLD").unwrap().ends_with("gold.gfm"));
        assert!(find(&d, "silver", "gold").is_err());
        std::fs::remove_dir_all(&d).unwrap();
    }
}
