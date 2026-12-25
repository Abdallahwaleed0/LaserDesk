//! Looks for new tags on a thread of its own, and tells the website what happened to them.

use super::{InboxSettings, Item, Source, Store, Trouble, source};
use std::sync::mpsc::{RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Online {
    #[default]
    Off,
    Checking,
    Yes,
    No,
    /// Wrong token or password.
    Refused,
}

#[derive(Debug, Clone)]
pub enum Event {
    State(Online, String),
    New(Box<Item>),
    /// Something the user should read once.
    Trouble(String),
}

/// Dropping it ends the checks.
pub struct Worker {
    wake: Sender<()>,
}

pub fn lock(store: &Mutex<Store>) -> MutexGuard<'_, Store> {
    store.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Worker {
    pub fn start(s: InboxSettings, secret: String, store: Arc<Mutex<Store>>, tell: impl Fn(Event) + Send + 'static) -> Self {
        let (wake, rx) = channel();
        std::thread::spawn(move || {
            let every = if s.interval_s.is_finite() { s.interval_s.clamp(2.0, 3600.0) } else { 10.0 };
            let mut link: Option<Box<dyn Source>> = None;
            let mut fails = 0u32;
            loop {
                tell(Event::State(Online::Checking, String::new()));
                let result = match &mut link {
                    Some(l) => check(l.as_mut(), &store, &tell),
                    None => source(&s, &secret).and_then(|l| check(link.insert(l).as_mut(), &store, &tell)),
                };
                let wait = match result {
                    Ok(()) => {
                        fails = 0;
                        tell(Event::State(Online::Yes, String::new()));
                        every
                    }
                    Err(e) => {
                        fails += 1;
                        let (state, why, wait) = match e {
                            Trouble::Refused(w) => (Online::Refused, w, every.max(60.0)),
                            Trouble::Failed(w) => (Online::No, w, (every * f64::from(1 + fails.min(6))).min(120.0)),
                        };
                        if fails == 1 {
                            tell(Event::Trouble(why.clone()));
                        }
                        tell(Event::State(state, why));
                        // sign in again and forget old connections, but remember files that cannot be read
                        if s.mode != "folder" {
                            link = None;
                        }
                        wait
                    }
                };
                match rx.recv_timeout(Duration::from_secs_f64(wait)) {
                    Err(RecvTimeoutError::Disconnected) => return,
                    _ => while rx.try_recv().is_ok() {},
                }
            }
        });
        Self { wake }
    }

    /// Check at once, for example after a mark.
    pub fn wake(&self) {
        let _ = self.wake.send(());
    }
}

fn check(link: &mut dyn Source, store: &Mutex<Store>, tell: &impl Fn(Event)) -> Result<(), Trouble> {
    let stored = |r: crate::Result<()>| r.map_err(|e| Trouble::Failed(e.0));
    let unsent = lock(store).unsent(link.name());
    for item in unsent {
        let status = item.unsent.clone().unwrap_or_default();
        match link.report(&item.remote_id, &status, &item.meta, item.marks) {
            Ok(()) => stored(lock(store).sent(&item))?,
            // no longer known there, or a file that cannot be moved: say so, and do not ask for ever
            Err(Trouble::Failed(w)) if link.test().is_ok() => {
                tell(Event::Trouble(format!("\"{}\": {w}", item.title)));
                stored(lock(store).sent(&item))?;
            }
            Err(e) => return Err(e),
        }
    }
    for tag in link.list()? {
        let known = lock(store).has(&tag.key());
        if !known {
            let data = match link.fetch(&tag) {
                Err(Trouble::Failed(w)) if link.skips_bad() => {
                    tell(Event::Trouble(w));
                    continue;
                }
                d => d?,
            };
            let item = lock(store).add(&tag, &data).map_err(|e| Trouble::Failed(e.0))?;
            tell(Event::New(Box::new(item)));
        }
        // also when it is known: the website still lists it, so it missed this the first time
        if link.name() == "api" {
            link.report(&tag.id, "received", &tag.meta, 0)?;
        }
    }
    Ok(())
}

/// For the "Test" button: the name of the site or folder, and how many tags wait there.
pub fn test(s: &InboxSettings, secret: &str) -> crate::Result<(String, usize)> {
    let mut l = source(s, secret)?;
    let site = l.test()?;
    Ok((site, l.list()?.len()))
}
