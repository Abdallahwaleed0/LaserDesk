//! The website token or password: in the Windows credential store, elsewhere in a file only the user can read.

use crate::laser::settings::config_dir;
use crate::{Error, Result};
use base64::{Engine, engine::general_purpose::STANDARD};
use std::collections::BTreeMap;

/// The file the Python version uses when it finds no credential store.
fn file() -> BTreeMap<String, String> {
    let read = || serde_json::from_slice(&STANDARD.decode(std::fs::read(config_dir().join("website.secret")).ok()?.trim_ascii()).ok()?).ok();
    read().unwrap_or_default()
}

#[cfg(windows)]
mod store {
    use super::{Error, Result};
    use keyring::Entry;

    const SERVICE: &str = "LaserDesk website";
    /// The name from before LaserDesk. Secrets saved under it are still found, and the Python version uses it.
    const OLD_SERVICE: &str = "GalvoForge website";

    fn entry(target: &str, service: &str, name: &str) -> Result<Entry> {
        Entry::new_with_target(target, service, name).map_err(|e| Error(format!("The Windows credential store does not answer: {e}")))
    }

    /// The Python version stores the last secret under the service alone and older ones as `name@service`.
    fn own(service: &str, name: &str) -> String {
        format!("{name}@{service}")
    }

    fn read_from(service: &str, name: &str) -> Option<String> {
        let shared = entry(service, service, name).ok()?;
        let mine = shared.get_attributes().ok().is_some_and(|a| a.get("username").is_some_and(|u| u == name));
        let shared = if mine { shared.get_password().ok() } else { None };
        shared.or_else(|| entry(&own(service, name), service, name).ok()?.get_password().ok())
    }

    pub fn read(name: &str) -> Option<String> {
        read_from(SERVICE, name).or_else(|| read_from(OLD_SERVICE, name))
    }

    pub fn write(name: &str, value: &str) -> Result<()> {
        let shared = entry(SERVICE, SERVICE, name)?;
        if shared.get_attributes().ok().is_some_and(|a| a.get("username").is_some_and(|u| u == name)) {
            let _ = shared.delete_credential();
        }
        let e = entry(&own(SERVICE, name), SERVICE, name)?;
        let done = if value.is_empty() { e.delete_credential() } else { e.set_password(value) };
        match done {
            Err(keyring::Error::NoEntry) => Ok(()),
            r => r.map_err(|e| Error(format!("The token or password could not be stored in Windows: {e}"))),
        }
    }
}

#[cfg(not(windows))]
mod store {
    use super::{BTreeMap, Engine, Error, Result, STANDARD, config_dir};

    pub fn read(_: &str) -> Option<String> {
        None
    }

    pub fn write(name: &str, value: &str) -> Result<()> {
        use std::io::Write;
        use std::os::unix::fs::OpenOptionsExt;
        let mut all: BTreeMap<String, String> = super::file();
        if value.is_empty() { all.remove(name); } else { all.insert(name.into(), value.into()); }
        let text = STANDARD.encode(serde_json::to_vec(&all).unwrap_or_default());
        let bad = |e: std::io::Error| Error(format!("The token or password could not be stored: {e}"));
        std::fs::create_dir_all(config_dir()).map_err(bad)?;
        let mut f = std::fs::OpenOptions::new().write(true).create(true).truncate(true).mode(0o600)
            .open(config_dir().join("website.secret")).map_err(bad)?;
        f.write_all(text.as_bytes()).map_err(bad)
    }
}

pub fn read(name: &str) -> String {
    store::read(name).or_else(|| file().remove(name)).unwrap_or_default()
}

pub fn write(name: &str, value: &str) -> Result<()> {
    store::write(name, value)
}
