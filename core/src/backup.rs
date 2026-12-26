//! All settings in one file, to carry them to another PC or to keep them safe.
//!
//! The file holds the machine settings, material presets, jigs, templates, the camera setup, the
//! look of the window, the website address and added fonts. The password of the website is left
//! out on purpose: a backup file is easily passed on.
use crate::laser::settings::config_dir;
use crate::{Error, Result, err};
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

pub const EXTENSION: &str = "ldbackup";
const FILES: [&str; 7] = ["history.jsonl", "device.json", "presets.json", "jig.json", "camera.json", "panels.json", "website.json"];
const FOLDERS: [&str; 3] = ["templates", "jigs", "fonts"];
/// Larger files are left out (a font or a template is far smaller).
const LARGEST: u64 = 40 * 1024 * 1024;

#[derive(Serialize, Deserialize)]
struct Backup {
    laserdesk_backup: u32,
    version: String,
    made: String,
    /// Name inside the settings folder (with `/`), and the file as base64.
    files: BTreeMap<String, String>,
}

/// Today's date, for the name of the file.
pub fn today() -> String {
    chrono::Local::now().format("%Y-%m-%d").to_string()
}

fn bad(what: &str, path: &Path, e: impl std::fmt::Display) -> Error {
    Error(format!("{what} {}: {e}", path.display()))
}

fn collect(dir: &Path, name: &str, out: &mut BTreeMap<String, String>, left_out: &mut Vec<String>) {
    let Ok(list) = std::fs::read_dir(dir) else { return };
    for entry in list.flatten() {
        let path = entry.path();
        let inner = format!("{name}/{}", entry.file_name().to_string_lossy());
        if path.is_dir() {
            collect(&path, &inner, out, left_out);
        } else if entry.metadata().is_ok_and(|m| m.len() <= LARGEST) {
            if let Ok(bytes) = std::fs::read(&path) {
                out.insert(inner, STANDARD.encode(bytes));
            }
        } else {
            left_out.push(inner);
        }
    }
}

/// Write the backup. Returns how many files it holds and the names that were too large.
pub fn save(to: &Path) -> Result<(usize, Vec<String>)> {
    let home = config_dir();
    let mut files = BTreeMap::new();
    let mut left_out = Vec::new();
    for name in FILES {
        if let Ok(bytes) = std::fs::read(home.join(name)) {
            files.insert(name.to_string(), STANDARD.encode(bytes));
        }
    }
    for name in FOLDERS {
        collect(&home.join(name), name, &mut files, &mut left_out);
    }
    if files.is_empty() {
        return err("There are no settings to save yet");
    }
    let n = files.len();
    let backup = Backup {
        laserdesk_backup: 1,
        version: env!("CARGO_PKG_VERSION").into(),
        made: chrono::Local::now().format("%Y-%m-%d %H:%M").to_string(),
        files,
    };
    let text = serde_json::to_vec(&backup).map_err(|e| Error(e.to_string()))?;
    std::fs::write(to, text).map_err(|e| bad("The backup could not be written to", to, e))?;
    Ok((n, left_out))
}

/// A name from a backup file is only used when it stays inside the settings folder.
fn place(home: &Path, name: &str) -> Option<PathBuf> {
    let parts: Vec<&str> = name.split('/').collect();
    let plain = |p: &&str| !p.is_empty() && *p != "." && *p != ".." && !p.contains(['\\', ':']) && !p.starts_with(' ');
    if !parts.iter().all(plain) {
        return None;
    }
    let known = match parts[..] {
        [one] => FILES.contains(&one),
        [folder, ..] => FOLDERS.contains(&folder),
        [] => false,
    };
    known.then(|| parts.iter().fold(home.to_path_buf(), |p, part| p.join(part)))
}

/// Put the settings of a backup in place. What was there before is kept in a folder
/// `before-restore-…` inside the settings folder. Returns the number of files and that folder.
pub fn restore(from: &Path) -> Result<(usize, PathBuf)> {
    let text = std::fs::read(from).map_err(|e| bad("The backup could not be opened:", from, e))?;
    let backup: Backup = serde_json::from_slice(&text).map_err(|_| Error("This is not a LaserDesk backup file".into()))?;
    if backup.laserdesk_backup != 1 {
        return err("This backup was made by a newer LaserDesk. Update LaserDesk first");
    }
    let home = config_dir();
    let mut ready = Vec::new();
    for (name, data) in &backup.files {
        let Some(to) = place(&home, name) else {
            return err(format!("The backup holds a file that does not belong to LaserDesk: {name}"));
        };
        let bytes = STANDARD.decode(data).map_err(|_| Error(format!("The backup is damaged ({name})")))?;
        ready.push((name, to, bytes));
    }
    if ready.is_empty() {
        return err("This backup is empty");
    }
    // nothing is changed before the whole file was read and checked
    let kept = home.join(format!("before-restore-{}", chrono::Local::now().format("%Y%m%d-%H%M%S")));
    for (name, to, bytes) in &ready {
        if to.exists() {
            let old = name.split('/').fold(kept.clone(), |p, part| p.join(part));
            if let Some(dir) = old.parent() {
                std::fs::create_dir_all(dir).map_err(|e| bad("Could not keep the old settings in", dir, e))?;
            }
            std::fs::copy(to, &old).map_err(|e| bad("Could not keep the old settings in", &old, e))?;
        }
        if let Some(dir) = to.parent() {
            std::fs::create_dir_all(dir).map_err(|e| bad("Could not create", dir, e))?;
        }
        std::fs::write(to, bytes).map_err(|e| bad("Could not write", to, e))?;
    }
    Ok((ready.len(), kept))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_stay_inside_the_settings_folder() {
        let home = Path::new("/home/settings");
        assert_eq!(place(home, "device.json"), Some(home.join("device.json")));
        assert_eq!(place(home, "templates/tags/round.gfm"), Some(home.join("templates").join("tags").join("round.gfm")));
        for name in ["../device.json", "templates/../../x", "/etc/passwd", "C:\\x", "templates\\x", "website.secret", "inbox/1.json", "", "templates//x", "unknown.json"] {
            assert_eq!(place(home, name), None, "{name}");
        }
    }
}
