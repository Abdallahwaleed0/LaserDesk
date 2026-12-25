//! The inbox against real websites and a folder. The website tests need Python with Flask:
//! PYTHON=python3 cargo test --test inbox -- --include-ignored

use laserdesk_core::document::Document;
use laserdesk_core::entity::{Entity, Kind};
use laserdesk_core::inbox::{self, Event, InboxSettings, Item, Online, Store, Worker, lock};
use laserdesk_core::laser::settings::DeviceSettings;
use laserdesk_core::templates;
use laserdesk_core::text::TextParams;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdout, Command, Stdio};
use std::sync::mpsc::{Receiver, channel};
use std::sync::{Arc, Mutex};
use std::time::Duration;

const TOKEN: &str = "t0k3n-for-tests-123";

struct Dir(PathBuf);

impl Dir {
    fn new(name: &str) -> Self {
        let d = std::env::temp_dir().join(format!("laserdesk-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        Self(d)
    }

    fn at(&self, s: &str) -> String {
        self.0.join(s).to_string_lossy().into_owned()
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

struct Site(Child, String, #[allow(dead_code)] BufReader<ChildStdout>);

impl Site {
    fn start(folder: &str) -> Self {
        Self::start_as(folder, false)
    }

    /// `old`: the add-on only answers at the address it had before the name LaserDesk.
    fn start_as(folder: &str, old: bool) -> Self {
        let python = std::env::var("PYTHON").unwrap_or_else(|_| "python3".into());
        let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/site.py");
        let mut c = Command::new(python).arg(script).arg(folder).args(old.then_some("old")).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().unwrap();
        let mut out = BufReader::new(c.stdout.take().unwrap());
        let mut url = String::new();
        out.read_line(&mut url).unwrap();
        assert!(url.starts_with("http"), "Python with Flask is needed");
        Self(c, url.trim().into(), out)
    }

    fn publish(&self, what: &str) {
        ureq::get(format!("{}/do/{what}", self.1)).call().unwrap();
    }

    fn api(&self) -> InboxSettings {
        InboxSettings { enabled: true, mode: "api".into(), base_url: self.1.clone(), interval_s: 2.0, machine_name: "Laser 1".into(), ..Default::default() }
    }
}

impl Drop for Site {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn start(s: &InboxSettings, secret: &str, folder: &Dir) -> (Worker, Arc<Mutex<Store>>, Receiver<Event>) {
    let store = Arc::new(Mutex::new(Store::open(Some(folder.0.join("inbox"))).0));
    let (tx, rx) = channel();
    let w = Worker::start(s.clone(), secret.into(), store.clone(), move |e| drop(tx.send(e)));
    (w, store, rx)
}

fn wait<T>(rx: &Receiver<Event>, want: impl Fn(Event) -> Option<T>) -> T {
    loop {
        let e = rx.recv_timeout(Duration::from_secs(20)).expect("nothing came");
        if let Some(t) = want(e) {
            return t;
        }
    }
}

fn tag(rx: &Receiver<Event>) -> Item {
    wait(rx, |e| if let Event::New(t) = e { Some(*t) } else { None })
}

fn state(rx: &Receiver<Event>, s: Online) -> String {
    wait(rx, |e| if let Event::State(now, why) = e && now == s { Some(why) } else { None })
}

fn status_file(d: &Dir, id: &str) -> serde_json::Value {
    serde_json::from_slice(&std::fs::read(d.0.join("site").join(format!("{id}.json"))).unwrap()).unwrap()
}

#[test]
#[ignore = "needs Python with Flask"]
fn website_with_the_addon_at_its_old_address() {
    let d = Dir::new("old");
    let site = Site::start_as(&d.at("site"), true);
    site.publish("dxf/CERT-1");
    let s = site.api();
    assert_eq!(inbox::test(&s, TOKEN).unwrap(), ("Certificates".to_string(), 1));
    let (_w, _store, rx) = start(&s, TOKEN, &d);
    assert_eq!(tag(&rx).title, "Tag CERT-1");
    state(&rx, Online::Yes);
    assert_eq!(status_file(&d, "CERT-1")["status"].as_str(), Some("received"));
}

#[test]
#[ignore = "needs Python with Flask"]
fn website_with_the_addon() {
    let d = Dir::new("api");
    let site = Site::start(&d.at("site"));
    site.publish("dxf/CERT-1");
    let mut s = site.api();
    assert_eq!(inbox::test(&s, TOKEN).unwrap(), ("Certificates".to_string(), 1));

    let (w, store, rx) = start(&s, TOKEN, &d);
    let t = tag(&rx);
    assert_eq!((t.title.as_str(), t.meta["customer"].as_str()), ("Tag CERT-1", Some("ACME")));
    state(&rx, Online::Yes);
    let seen = status_file(&d, "CERT-1");
    assert_eq!((seen["status"].as_str(), seen["history"][1]["machine"].as_str()), (Some("received"), Some("Laser 1")));

    // opened, marked twice: each is reported
    lock(&store).set_status(&t.id, "opened", true).unwrap();
    lock(&store).set_status(&t.id, "marked", true).unwrap();
    lock(&store).set_status(&t.id, "marked", true).unwrap();
    w.wake();
    state(&rx, Online::Yes);
    let seen = status_file(&d, "CERT-1");
    let last = seen["history"].as_array().unwrap().last().unwrap().clone();
    assert_eq!((seen["status"].as_str(), last["count"].to_string().trim_matches('"')), (Some("marked"), "2"));

    // a template filled with values
    let mut doc = Document::default();
    let text = "No {cert_no} {customer} {serial}";
    doc.entities.push(Entity::new(Kind::Text(TextParams { text: text.into(), ..Default::default() }), "Text", 0));
    s.templates_dir = d.at("templates");
    templates::save(Path::new(&s.templates_dir), "standard", &doc).unwrap();
    site.publish("data/C-7");
    w.wake();
    let t = tag(&rx);
    let o = inbox::open(&t, &s, &DeviceSettings::default(), &doc.pens).unwrap();
    let Kind::Text(p) = &o.doc.entities[0].kind else { panic!() };
    assert_eq!((p.text.as_str(), o.notes.len(), o.doc.path), ("No C-7 شركة {{بغداد}} {serial}", 0, None));

    // removed by hand: does not come back, also after a restart
    lock(&store).remove(&t.id).unwrap();
    assert!(!Path::new(&t.path).exists());
    drop(w);
    let again = Store::open(Some(d.0.join("inbox"))).0;
    assert!(again.has(&t.key) && again.items().len() == 1 && again.items()[0].marks == 2);
}

#[test]
#[ignore = "needs Python with Flask"]
fn wrong_token_no_addon_and_no_network() {
    let d = Dir::new("bad");
    let site = Site::start(&d.at("site"));
    let mut s = site.api();
    let (_w, _, rx) = start(&s, "wrong", &d);
    assert!(state(&rx, Online::Refused).to_lowercase().contains("token"));
    s.base_url += "/nothing-here";
    assert!(inbox::test(&s, TOKEN).unwrap_err().0.contains("add-on"));
    s.base_url = "http://127.0.0.1:9".into();
    assert!(inbox::test(&s, TOKEN).unwrap_err().0.contains("cannot be reached"));
}

#[test]
#[ignore = "needs Python with Flask"]
fn website_with_a_login_page() {
    let d = Dir::new("web");
    let site = Site::start(&d.at("site"));
    let s = InboxSettings {
        mode: "web".into(),
        login_url: format!("{}/login", site.1),
        list_url: format!("{}/certificates", site.1),
        username: "office".into(),
        interval_s: 2.0,
        ..Default::default()
    };
    assert!(inbox::test(&s, "wrong").unwrap_err().0.contains("did not accept"));
    let (_w, store, rx) = start(&s, "s3cret! ä&=", &d);
    state(&rx, Online::Yes);
    let mut titles: Vec<_> = lock(&store).items().into_iter().map(|t| t.title).collect();
    titles.sort();
    assert_eq!(titles, ["Tag 18 (DXF)", "tag.dxf"]); // nothing from another site
    let t = lock(&store).items()[0].clone();
    let o = inbox::open(&t, &s, &DeviceSettings::default(), &Document::default().pens).unwrap();
    assert!(!o.doc.entities.is_empty());
}

#[test]
fn folder() {
    let d = Dir::new("folder");
    let watched = d.0.join("watched");
    std::fs::create_dir_all(watched.join("Marked")).unwrap();
    std::fs::write(watched.join("Marked/a.svg"), "x").unwrap();
    let svg = r#"<svg xmlns="http://www.w3.org/2000/svg" width="10mm" height="10mm" viewBox="0 0 10 10"><rect x="1" y="1" width="8" height="4"/></svg>"#;
    std::fs::write(watched.join("a.svg"), svg).unwrap();
    std::fs::write(watched.join("bad.dxf"), "hello").unwrap();
    std::fs::write(watched.join("notes.txt"), "hello").unwrap();
    let s = InboxSettings { watch_folder: watched.to_string_lossy().into(), watch_existing: true, watch_after_mark: "move".into(), interval_s: 2.0, auto_hatch: true, pen: 2, ..Default::default() };
    let (w, store, rx) = start(&s, "", &d);
    let t = tag(&rx);
    assert_eq!(t.title, "a");
    let o = inbox::open(&t, &s, &DeviceSettings::default(), &Document::default().pens).unwrap();
    assert!(o.doc.entities.iter().all(|e| e.pen == 2 && e.hatch.enabled));

    lock(&store).set_status(&t.id, "marked", true).unwrap();
    w.wake();
    while lock(&store).items()[0].unsent.is_some() {
        state(&rx, Online::Yes);
    }
    // the file that was in "Marked" before is still there
    assert_eq!(std::fs::read_to_string(watched.join("Marked/a.svg")).unwrap(), "x");
    assert!(!watched.join("a.svg").exists() && watched.join("Marked/a (2).svg").exists());
    assert_eq!(lock(&store).items().len(), 1);

    std::fs::remove_dir_all(&watched).unwrap();
    w.wake();
    assert!(state(&rx, Online::No).contains("cannot be found"));
}
