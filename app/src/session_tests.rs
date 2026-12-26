//! Safety copies, recent projects, pause, preview, history and the Arabic window, driven with messages.

use crate::extra::{Extra, Ribbon, Small, commands};
use crate::extra_tests::{app, go, rectangle};
use crate::fields::{Flag, Num};
use crate::history::Hist;
use crate::preview::Prev;
use crate::session::Sess;
use crate::tools::{More, Sure};
use crate::{App, Do, LaserEvent, Message, Modal, Pick, Then, tr};
use iced::futures::{StreamExt, executor::block_on};
use iced::Task;
use iced_runtime::{Action, task::into_stream};
use laserdesk_core::entity::Kind;
use laserdesk_core::history::Record;
use laserdesk_core::laser::runner::State;
use std::time::{Duration, Instant};

/// Do the work of a task here and hand its answers to the window.
fn finish(app: &mut App, task: Task<Message>) {
    let Some(mut stream) = into_stream(task) else { return };
    // everything else, such as moving the focus, needs a real window
    while let Some(a) = block_on(stream.next()) {
        if let Action::Output(m) = a {
            let next = app.update(m);
            finish(app, next);
        }
    }
}

fn send(app: &mut App, m: Message) {
    let t = app.update(m);
    finish(app, t);
}

#[test]
fn unsaved_work_comes_back() {
    let (mut first, _lock) = app();
    first.session.found.clear();
    // nothing changed: nothing is written
    send(&mut first, Message::Session(Sess::Tick));
    assert!(laserdesk_core::session::unsaved().is_empty());
    rectangle(&mut first);
    send(&mut first, Message::Session(Sess::Tick));
    // this one still runs, so its work is not offered to another window
    assert!(laserdesk_core::session::unsaved().is_empty());
    // as after a power cut: the program is gone, its last words were never said
    drop(first);
    let mut next = App::new().0;
    next.modal = None;
    assert_eq!(next.session.found.len(), 1);
    next.offer_unsaved();
    assert_eq!(next.modal, Some(Modal::Unsaved));
    drop(next.view());
    send(&mut next, Message::Session(Sess::Recover(0)));
    assert_eq!(next.editor.doc.entities.len(), 1);
    assert!(next.editor.changed && next.modal.is_none());
    // saving it ends the matter
    let file = crate::extra_tests::folder().join("came back.gfm");
    next.editor.doc.path = Some(file.clone());
    send(&mut next, Message::Do(Do::Save));
    assert!(!next.editor.changed && file.exists());
    drop(next);
    let last = App::new().0;
    assert!(last.session.found.is_empty());
    // and the project stands first in the list
    assert_eq!(last.session.recent.first(), Some(&file));
}

#[test]
fn unsaved_work_can_be_deleted() {
    let (mut first, _lock) = app();
    rectangle(&mut first);
    send(&mut first, Message::Session(Sess::Tick));
    drop(first);
    let mut next = App::new().0;
    let n = next.session.found.len();
    assert!(n > 0);
    for _ in 0..n {
        next.modal = Some(Modal::Unsaved);
        send(&mut next, Message::More(More::Ask(Sure::Unsaved(0))));
        assert_eq!(next.modal, Some(Modal::Sure(Sure::Unsaved(0))));
        drop(next.view());
        send(&mut next, Message::More(More::Yes));
    }
    assert!(next.modal.is_none() && laserdesk_core::session::unsaved().is_empty());
}

#[test]
fn recent_projects() {
    let (mut app, _lock) = app();
    rectangle(&mut app);
    let file = crate::extra_tests::folder().join("recent.gfm");
    app.editor.doc.path = Some(file.clone());
    send(&mut app, Message::Do(Do::Save));
    assert_eq!(app.session.recent[0], file);
    // changes are asked about first
    rectangle(&mut app);
    send(&mut app, Message::Session(Sess::Recent(file.clone())));
    assert_eq!(app.modal, Some(Modal::Save(Then::Path(file.clone()))));
    app.modal = None;
    app.editor.changed = false;
    send(&mut app, Message::Session(Sess::Recent(file.clone())));
    assert_eq!(app.editor.doc.entities.len(), 1);
    go(&mut app, Extra::Ribbon(Ribbon::File));
    drop(app.view());
    // a file that is gone says so and leaves the list
    std::fs::remove_file(&file).unwrap();
    send(&mut app, Message::Session(Sess::Recent(file.clone())));
    assert!(matches!(app.modal, Some(Modal::Note(_))));
    assert!(!app.session.recent.contains(&file));
    app.modal = None;
    // never while the laser works
    app.state = State::Marking;
    send(&mut app, Message::Session(Sess::Recent(file)));
    assert!(app.modal.is_none());
}

#[test]
fn preview_plays_to_the_end() {
    let (mut app, _lock) = app();
    // an empty field has nothing to play
    send(&mut app, Message::Preview(Prev::Open));
    assert!(matches!(app.modal, Some(Modal::Note(_))));
    app.modal = None;
    rectangle(&mut app);
    send(&mut app, Message::Preview(Prev::Open));
    let total = app.preview.plan.as_ref().expect("a plan").total;
    assert!(app.preview.playing && total > 0.0);
    drop(app.view());
    let mut now = Instant::now();
    for _ in 0..10_000 {
        now += Duration::from_millis(50);
        send(&mut app, Message::Preview(Prev::Frame(now)));
    }
    assert!(!app.preview.playing && app.preview.at == total);
    // again from the start, at real speed, and to the middle by hand
    send(&mut app, Message::Preview(Prev::Speed(1.0)));
    send(&mut app, Message::Preview(Prev::Play));
    assert!(app.preview.playing && app.preview.at == 0.0);
    send(&mut app, Message::Preview(Prev::Seek(total / 2.0)));
    assert!(!app.preview.playing && app.preview.at == total / 2.0);
    send(&mut app, Message::Do(Do::Close));
    assert!(app.modal.is_none());
    // the laser comes first
    app.state = State::Marking;
    send(&mut app, Message::Preview(Prev::Open));
    assert!(app.modal.is_none());
}

fn record() -> Record {
    let mut r = Record { when: "2026-12-26 10:00:00".into(), project: "Ring".into(), number: 7, words: vec!["SN-0042".into()], seconds: 3.2, simulated: true, ..Default::default() };
    let pen = laserdesk_core::pens::Pen { speed: 321.0, power: 43.0, ..Default::default() };
    r.pens.insert(2, pen);
    r
}

#[test]
fn history_gives_the_pens_back() {
    let (mut app, _lock) = app();
    laserdesk_core::history::add(&record()).unwrap();
    send(&mut app, Message::History(Hist::Open));
    assert_eq!(app.history.all[0].words, ["SN-0042"]);
    drop(app.view());
    let file = crate::extra_tests::folder().join("history.csv");
    app.history.find = "0042".into();
    send(&mut app, Message::History(Hist::ExportTo(Some(file.clone()))));
    assert!(std::fs::read_to_string(&file).unwrap().contains("SN-0042"));
    send(&mut app, Message::History(Hist::UsePens));
    assert_eq!((app.editor.doc.pens[2].speed, app.editor.doc.pens[2].power), (321.0, 43.0));
    send(&mut app, Message::Do(Do::Undo));
    assert_ne!(app.editor.doc.pens[2].speed, 321.0);
}

#[test]
fn sound_only_when_wanted() {
    use std::sync::atomic::Ordering::Relaxed;
    let (mut app, _lock) = app();
    let played = || crate::sound::PLAYED.load(Relaxed);
    app.extra.sound = true;
    let before = played();
    // once at the end of three marks, not after each one
    app.batch = (0, 3);
    for ring in [0, 0, 1] {
        let n = app.editor.doc.mark_count + 1;
        send(&mut app, Message::Laser(LaserEvent::Marked(n)));
        assert_eq!(played() - before, ring);
    }
    let _ = app.update(Message::Flag(Flag::Sound, false));
    let before = played();
    app.batch = (0, 1);
    send(&mut app, Message::Laser(LaserEvent::Marked(9)));
    assert_eq!(played(), before);
    assert!(!crate::extra::Extras::default().sound);
    let _ = app.update(Message::Flag(Flag::Sound, true));
}

/// Every text of the window has its Arabic words.
#[test]
fn the_window_is_arabic() {
    let (mut app, _lock) = app();
    tr::tests::MISSED.lock().unwrap().clear();
    send(&mut app, Message::Flag(Flag::Arabic, true));
    assert!(tr::is_arabic());
    assert_eq!(tr::sentence("\"أحمد\" is outside the 110 mm field"), "\"أحمد\" خارج مساحة العمل 110 مم");
    assert_eq!(tr::sentence("Something new"), "Something new");

    let mut looks = 0;
    let mut look = |app: &App| {
        drop(app.view());
        looks += 1;
    };
    // one object of each kind, with every tab and every small window
    let shapes = crate::extra_tests::one_of_each();
    app.editor.edit("", |d| d.entities = shapes);
    let count = app.editor.doc.entities.len();
    for i in 0..count {
        let id = app.editor.doc.entities[i].id.clone();
        app.editor.select_only([id]);
        for r in [Ribbon::File, Ribbon::Home, Ribbon::Draw, Ribbon::Modify, Ribbon::Laser, Ribbon::View, Ribbon::Object] {
            go(&mut app, Extra::Ribbon(r));
            look(&app);
        }
        if let Kind::Image(p) = &mut app.editor.doc.entities[i].kind {
            p.dither = "grey".into();
            look(&app);
        }
        for s in [Small::Trace, Small::Fill, Small::Offset, Small::Round, Small::Array, Small::Serial, Small::GridSnap] {
            app.modal = Some(Modal::Small(s));
            look(&app);
        }
        app.modal = None;
    }
    // panels
    for tab in [crate::Tab::Pens, crate::Tab::Inbox] {
        app.tab = tab;
        for simple in [true, false] {
            app.extra.simple = simple;
            app.extra.open = [true; 4];
            look(&app);
        }
    }
    // the laser in every state
    for s in [State::Disconnected, State::Connecting, State::Idle, State::Light, State::Waiting, State::Marking, State::Paused, State::Turning] {
        app.state = s;
        look(&app);
    }
    app.state = State::Disconnected;
    // windows
    app.history.all = vec![record()];
    app.history.chosen = Some(0);
    let mut all = vec![
        Modal::Machine, Modal::Save(Then::New), Modal::Danger("USB".into()), Modal::Note("1".into()), Modal::Templates, Modal::Jig, Modal::Calibrate, Modal::Inbox,
        Modal::Grid, Modal::Commands, Modal::Help, Modal::About, Modal::Camera, Modal::Parts, Modal::Unsaved, Modal::Preview, Modal::History,
    ];
    all.extend([Sure::Tags, Sure::Template("1".into()), Sure::Replace("1".into()), Sure::Jig("1".into()), Sure::Preset("1".into())].map(Modal::Sure));
    for m in all {
        app.modal = Some(m);
        look(&app);
    }
    app.modal = Some(Modal::Machine);
    for (flag, on) in [(Flag::Rotary, true), (Flag::Simulate, true)] {
        send(&mut app, Message::Flag(flag, on));
        look(&app);
    }
    app.modal = None;
    for (name, _, _) in commands() {
        tr::tr(name);
    }
    assert!(looks > 100);
    // names, keys and units that are the same in both languages, and texts that hold both
    let same = |t: &str| t.starts_with("Ctrl+") || t.contains("  /  ") || t.starts_with("Fly ") || t.starts_with("FPK2 ")
        || ["%", "°", "DPI", "H", "W", "X", "Y", "kHz", "ms", "ns", "µs", "LaserDesk", "CO2", "UV", "QR", "Del"].contains(&t);
    for t in in_the_code() {
        tr::tr(&t);
    }
    let missed: Vec<_> = std::mem::take(&mut *tr::tests::MISSED.lock().unwrap()).into_iter().filter(|t| !same(t)).collect();
    assert!(missed.is_empty(), "{} without Arabic:\n{}", missed.len(), missed.join("\n"));
    send(&mut app, Message::Flag(Flag::Arabic, false));
    assert!(!tr::is_arabic());
}

/// The words of every `tr("...")` in the source, also those that only show after something went wrong.
fn in_the_code() -> Vec<String> {
    let mut out = vec![];
    for f in std::fs::read_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/src")).unwrap() {
        let path = f.unwrap().path();
        if path.ends_with("tr.rs") || path.ends_with("session_tests.rs") {
            continue;
        }
        let code = std::fs::read_to_string(&path).unwrap();
        for part in code.split("tr(\"").skip(1) {
            let mut words = String::new();
            let mut chars = part.chars();
            while let Some(c) = chars.next().filter(|&c| c != '"') {
                words.push(if c == '\\' { if chars.next() == Some('n') { '\n' } else { '"' } } else { c });
            }
            out.push(words);
        }
    }
    assert!(out.len() > 150);
    out
}

#[test]
fn grey_pictures_get_a_fitting_resolution() {
    let (mut app, _lock) = app();
    let shapes = crate::extra_tests::one_of_each();
    app.editor.edit("", |d| d.entities = shapes.into_iter().filter(|e| matches!(e.kind, Kind::Image(_))).collect());
    let id = app.editor.doc.entities[0].id.clone();
    app.editor.select_only([id]);
    if let Kind::Image(p) = &mut app.editor.doc.entities[0].kind {
        p.dpi = 1200.0;
    }
    send(&mut app, Message::Pick(Pick::Dither("grey".into())));
    let get = |app: &App| match &app.editor.doc.entities[0].kind {
        Kind::Image(p) => (p.dither.clone(), p.dpi, p.grey_min_power),
        _ => panic!(),
    };
    assert_eq!(get(&app), ("grey".into(), 500.0, 10.0));
    send(&mut app, Message::Num(Num::GreyLeast, "22".into()));
    assert_eq!(get(&app).2, 22.0);
}

/// Centred Arabic words in a row that can be scrolled: they have to stand inside their own space.
#[test]
fn arabic_words_stay_where_they_belong() {
    use iced::advanced::graphics::text::Paragraph;
    use iced::advanced::text::{Alignment, LineHeight, Paragraph as _, Shaping, Text, Wrapping};
    for align_x in [Alignment::Default, Alignment::Left, Alignment::Center, Alignment::Right] {
        let p = Paragraph::with_text(Text {
            content: "استيراد", bounds: iced::Size::INFINITE, size: 13.0.into(), line_height: LineHeight::default(), font: iced::Font::DEFAULT,
            align_x, align_y: iced::alignment::Vertical::Top, shaping: Shaping::Advanced, wrapping: Wrapping::Word,
        });
        let width = p.min_bounds().width;
        for run in p.buffer().layout_runs() {
            assert!(run.glyphs.iter().all(|g| g.x >= -1.0 && g.x <= width + 1.0), "{align_x:?}");
        }
    }
}
