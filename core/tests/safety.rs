//! What must hold whatever happens: the laser is told to stop, nothing is sent twice, nothing is lost silently.

use laserdesk_core::document::Document;
use laserdesk_core::entity::{Entity, Kind, RectParams};
use laserdesk_core::laser::board::{list, now};
use laserdesk_core::laser::runner::{Event, Laser, MarkOptions, State};
use laserdesk_core::laser::settings::DeviceSettings;
use laserdesk_core::laser::transport::{Recording, Simulator};
use std::sync::mpsc::{Receiver, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

struct Rig {
    laser: Laser,
    events: Receiver<Event>,
    log: Arc<Mutex<Recording>>,
    s: DeviceSettings,
}

impl Rig {
    fn new(pace: f64, s: DeviceSettings) -> Self {
        let link = Simulator::new(pace, s.galvo_per_mm()).recording();
        let log = link.log.clone();
        let (tx, events) = channel();
        let laser = Laser::start(move |e| drop(tx.send(e)));
        laser.connect_with(&s, Box::new(link)).unwrap();
        let rig = Self { laser, events, log, s };
        rig.until(|e| *e == Event::State(State::Idle));
        rig
    }

    /// All events up to and including the first that fits.
    fn until(&self, fits: impl Fn(&Event) -> bool) -> Vec<Event> {
        let mut seen = vec![];
        let end = Instant::now() + Duration::from_secs(20);
        while let Ok(e) = self.events.recv_timeout(end.saturating_duration_since(Instant::now())) {
            seen.push(e);
            if fits(seen.last().unwrap()) {
                return seen;
            }
        }
        panic!("did not happen; events: {seen:?}");
    }

    fn mark(&mut self, doc: &Document, o: MarkOptions) {
        self.laser.mark(doc, o).unwrap();
    }

    fn count(&self, op: u16) -> usize {
        self.log.lock().unwrap().commands.iter().filter(|c| c.1[0] == op).count()
    }
}

fn square(side: f64, speed: f64) -> Document {
    let mut d = Document::default();
    d.entities.push(rect(-side / 2.0, -side / 2.0, side, side));
    d.pens[0].speed = speed;
    d
}

fn done(e: &Event) -> bool {
    matches!(e, Event::State(State::Idle | State::Disconnected))
}

#[test]
fn stop_ends_a_long_job_at_once() {
    let mut r = Rig::new(1.0, DeviceSettings::default());
    r.mark(&square(100.0, 1.0), MarkOptions::default()); // 400 s of marking
    r.until(|e| *e == Event::State(State::Marking));
    std::thread::sleep(Duration::from_millis(300));
    let t = Instant::now();
    r.laser.stop();
    let seen = r.until(done);
    assert!(t.elapsed() < Duration::from_millis(500), "{:?}", t.elapsed());
    assert!(!seen.iter().any(|e| matches!(e, Event::Marked(_))), "a stopped mark is not counted");
    assert!(r.count(now::STOP_EXECUTE) >= 1);
}

#[test]
fn stop_before_the_job_starts_is_kept() {
    let mut r = Rig::new(1.0, DeviceSettings::default());
    r.mark(&square(100.0, 1.0), MarkOptions::default());
    r.laser.stop();
    let seen = r.until(done);
    assert!(!seen.iter().any(|e| matches!(e, Event::Marked(_))), "{seen:?}");
}

#[test]
fn a_mark_longer_than_the_old_limit_finishes() {
    // 0.23.4 gave up after 30 s of one packet; here the board is busy for 40 s on a clock ten times as fast
    let mut r = Rig::new(0.1, DeviceSettings::default());
    r.mark(&square(100.0, 10.0), MarkOptions::default());
    let seen = r.until(done);
    assert!(seen.contains(&Event::Marked(1)), "{seen:?}");
}

#[test]
fn broken_cable_is_reported_as_danger_and_nothing_is_sent_twice() {
    let mut r = Rig::new(0.0, DeviceSettings::default());
    {
        let mut l = r.log.lock().unwrap();
        l.commands.clear();
        l.fail_after = Some(1);
        l.stay_dead = true;
    }
    let mut d = square(60.0, 500.0);
    d.entities = (0..200).map(|i| rect(0.0, 0.0, 1.0 + f64::from(i) * 0.1, 10.0)).collect();
    r.mark(&d, MarkOptions::default());
    let seen = r.until(|e| *e == Event::State(State::Disconnected));
    assert!(seen.iter().any(|e| matches!(e, Event::Danger(_))), "{seen:?}");
    let marks = r.count(list::MARK_TO);
    assert!(marks < 800, "{marks} mark commands for less than one whole job");
}

#[test]
fn short_usb_fault_sends_stop_and_does_not_continue_marking() {
    let mut r = Rig::new(0.0, DeviceSettings::default());
    {
        let mut l = r.log.lock().unwrap();
        l.commands.clear();
        l.fail_after = Some(1);
        l.stay_dead = false;
    }
    r.mark(&square(60.0, 500.0), MarkOptions { count: 3, ..Default::default() });
    let seen = r.until(|e| *e == Event::State(State::Disconnected));
    assert!(seen.iter().any(|e| matches!(e, Event::Error(m) if m.contains("told to stop"))), "{seen:?}");
    assert!(!seen.iter().any(|e| matches!(e, Event::Marked(_))));
    assert!(r.count(now::STOP_EXECUTE) >= 1);
}

#[test]
fn wrong_pens_and_places_are_refused_before_marking() {
    for (side, frequency) in [(200.0, 30.0), (20.0, 0.1)] {
        let mut r = Rig::new(0.0, DeviceSettings::default());
        r.log.lock().unwrap().commands.clear();
        let mut d = square(side, 500.0);
        d.pens[0].frequency = frequency;
        r.mark(&d, MarkOptions::default());
        let seen = r.until(done);
        assert!(seen.iter().any(|e| matches!(e, Event::Error(_))), "{seen:?}");
        assert_eq!(r.count(list::MARK_TO), 0);
    }
}

#[test]
fn red_light_never_marks() {
    let mut r = Rig::new(0.0, DeviceSettings::default());
    r.log.lock().unwrap().commands.clear();
    r.laser.light(&square(20.0, 500.0), None).unwrap();
    std::thread::sleep(Duration::from_millis(200));
    r.laser.stop();
    r.until(done);
    assert_eq!(r.count(list::MARK_TO), 0);
    assert!(r.count(list::JUMP_TO) > 4);
}

#[test]
fn footswitch_held_down_marks_once() {
    let mut r = Rig::new(0.0, DeviceSettings::default());
    let pressed = 1 << r.s.footswitch_pin;
    let (up, down) = if r.s.footswitch_active_low { (pressed, 0) } else { (0, pressed) };
    r.log.lock().unwrap().inputs = down; // already held when the job is started
    r.mark(&square(20.0, 500.0), MarkOptions { footswitch: true, continuous: true, ..Default::default() });
    r.until(|e| *e == Event::State(State::Waiting));
    std::thread::sleep(Duration::from_millis(150));
    assert!(!r.events.try_iter().any(|e| matches!(e, Event::Marked(_))));
    r.log.lock().unwrap().inputs = up;
    std::thread::sleep(Duration::from_millis(100));
    r.log.lock().unwrap().inputs = down;
    r.until(|e| matches!(e, Event::Marked(1)));
    std::thread::sleep(Duration::from_millis(300));
    assert!(!r.events.try_iter().any(|e| matches!(e, Event::Marked(_))));
    r.laser.stop();
    r.until(done);
}

#[test]
fn numbers_and_count_go_up_with_each_mark() {
    let mut r = Rig::new(0.0, DeviceSettings::default());
    let mut d = square(20.0, 500.0);
    d.mark_count = 7;
    r.mark(&d, MarkOptions { count: 3, ..Default::default() });
    let seen = r.until(done);
    let counts: Vec<_> = seen.iter().filter_map(|e| if let Event::Marked(n) = e { Some(*n) } else { None }).collect();
    assert_eq!(counts, [8, 9, 10]);
}

fn rect(x: f64, y: f64, w: f64, h: f64) -> Entity {
    Entity::new(Kind::Rect(RectParams { x, y, w, h, corner_radius: 0.0 }), "Rectangle", 0)
}

#[test]
fn large_design_is_marked_part_by_part_inside_the_field() {
    use laserdesk_core::laser::compiler::Job;
    let mut r = Rig::new(0.0, DeviceSettings::default());
    let doc = square(200.0, 500.0);
    let parts = Job::compile(&doc, &r.s, None).unwrap().parts(100.0, 100.0).unwrap();
    assert_eq!(parts.len(), 4);
    // as a whole it does not fit, and nothing is marked
    r.mark(&doc, MarkOptions::default());
    let seen = r.until(|e| *e == Event::State(State::Idle));
    assert!(seen.iter().any(|e| matches!(e, Event::Error(_))), "{seen:?}");
    // parts as large as the whole field are fine too
    let big = square(220.0, 500.0);
    for part in Job::compile(&big, &r.s, None).unwrap().parts(110.0, 110.0).unwrap() {
        r.mark(&big, MarkOptions { part: Some(part), test: true, ..Default::default() });
        let seen = r.until(|e| *e == Event::State(State::Idle));
        assert!(seen.contains(&Event::PartMarked), "{seen:?}");
    }
    for (i, part) in parts.iter().enumerate() {
        let last = i + 1 == parts.len();
        r.mark(&doc, MarkOptions { part: Some(*part), test: !last, ..Default::default() });
        let seen = r.until(|e| *e == Event::State(State::Idle));
        assert!(seen.contains(&Event::PartMarked), "{seen:?}");
        // the whole piece counts once, with its last part
        assert_eq!(seen.iter().any(|e| matches!(e, Event::Marked(_))), last, "{seen:?}");
    }
}

/// Every mark command with where it starts, and the power that is set there.
fn marked(log: &Recording) -> Vec<([u16; 2], [u16; 2], u16)> {
    let (mut at, mut power, mut out) = ([0; 2], 0, vec![]);
    for c in log.list() {
        match c[0] {
            list::JUMP_TO => at = [c[1], c[2]],
            list::MARK_TO => {
                out.push((at, [c[1], c[2]], power));
                at = [c[1], c[2]];
            }
            list::CURRENT => power = c[1],
            _ => {}
        }
    }
    out
}

#[test]
fn pause_rests_with_the_laser_off_and_goes_on_without_losing_a_line() {
    let entities = (0..60).map(|i| rect(-40.0, -40.0 + f64::from(i), 60.0, 0.5)).collect();
    let mut d = Document { entities, ..Default::default() };
    // one long line too, which can be interrupted inside
    d.entities.push(Entity::new(Kind::Spiral(laserdesk_core::entity::SpiralParams { r_outer: 20.0, pitch: 0.2, ..Default::default() }), "Spiral", 0));
    d.pens[0].speed = 1500.0;
    let whole = {
        let mut r = Rig::new(0.0, DeviceSettings::default());
        r.mark(&d, MarkOptions::default());
        r.until(done);
        marked(&r.log.lock().unwrap())
    };
    let mut r = Rig::new(1.0, DeviceSettings::default());
    r.mark(&d, MarkOptions::default());
    r.until(|e| *e == Event::State(State::Marking));
    for wait in [300, 400] {
        std::thread::sleep(Duration::from_millis(wait));
        r.laser.pause(true);
        r.until(|e| *e == Event::State(State::Paused));
        let l = r.log.lock().unwrap();
        assert_eq!(l.port, 0, "laser and red light are off");
        let before = l.commands.iter().filter(|c| c.1[0] == list::MARK_TO).count();
        assert!(before > 0 && before < whole.len(), "{before}");
        drop(l);
        std::thread::sleep(Duration::from_millis(300));
        assert_eq!(r.count(list::MARK_TO), before, "nothing is marked during the pause");
        r.laser.pause(false);
        r.until(|e| *e == Event::State(State::Marking));
    }
    let seen = r.until(done);
    assert_eq!(seen.iter().filter(|e| matches!(e, Event::Marked(_))).count(), 1);
    assert_eq!(marked(&r.log.lock().unwrap()), whole, "the same lines, each once, in the same order");
}

#[test]
fn stop_works_during_a_pause_and_the_next_mark_is_not_paused() {
    let mut r = Rig::new(1.0, DeviceSettings::default());
    let d = square(20.0, 2000.0);
    r.mark(&d, MarkOptions { count: 2, ..Default::default() });
    r.laser.pause(true);
    r.until(|e| *e == Event::State(State::Paused));
    let t = Instant::now();
    r.laser.stop();
    let seen = r.until(done);
    assert!(t.elapsed() < Duration::from_millis(500));
    assert!(!seen.iter().any(|e| matches!(e, Event::Marked(_))));
    r.mark(&d, MarkOptions::default());
    let seen = r.until(done);
    assert!(seen.contains(&Event::Marked(1)) && !seen.contains(&Event::State(State::Paused)), "{seen:?}");
}

#[test]
fn a_cable_pulled_during_a_pause_is_noticed() {
    let mut r = Rig::new(1.0, DeviceSettings::default());
    // one mark after the other, so that the job cannot end before the pause begins
    r.mark(&square(20.0, 2000.0), MarkOptions { continuous: true, ..Default::default() });
    r.laser.pause(true);
    r.until(|e| *e == Event::State(State::Paused));
    {
        let mut l = r.log.lock().unwrap();
        l.fail_after = Some(0);
        l.stay_dead = true;
    }
    let seen = r.until(|e| *e == Event::State(State::Disconnected));
    assert!(seen.iter().any(|e| matches!(e, Event::Danger(_))), "{seen:?}");
}

#[test]
fn progress_goes_up_and_names_the_object() {
    let mut r = Rig::new(1.0, DeviceSettings::default());
    let mut d = square(20.0, 100.0);
    d.entities.push(rect(-5.0, -5.0, 10.0, 10.0)); // 0.8 s, then 0.4 s
    r.mark(&d, MarkOptions::default());
    let seen = r.until(done);
    let p: Vec<_> = seen.iter().filter_map(|e| if let Event::Progress(p) = e { Some(p) } else { None }).collect();
    assert!(p.len() > 5, "{}", p.len());
    assert!(p.windows(2).all(|w| w[0].share <= w[1].share && w[0].left >= w[1].left));
    let half = p.iter().find(|p| p.share > 0.4).unwrap();
    assert!(half.share < 0.6 && (half.left - 0.65).abs() < 0.2, "{half:?}");
    assert_eq!((&half.id, &p[p.len() - 2].id), (&d.entities[0].id, &d.entities[1].id));
    assert!((p[p.len() - 1].share - 1.0).abs() < 1e-6);
}

fn grey_picture(dpi: f64) -> Entity {
    use laserdesk_core::raster::ImageParams;
    // black on the left to white on the right
    let img = image::GrayImage::from_fn(64, 4, |x, _| image::Luma([(x * 4) as u8]));
    let mut png = Vec::new();
    img.write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png).unwrap();
    let p = ImageParams { width_mm: 20.0, dpi, dither: "grey".into(), grey_min_power: 10.0, ..ImageParams::from_file(&png, dpi).unwrap() };
    Entity::new(Kind::Image(p), "Photo", 0)
}

#[test]
fn grey_picture_changes_the_power_along_the_line() {
    let mut r = Rig::new(0.0, DeviceSettings::default());
    let mut d = Document::default();
    d.entities.push(grey_picture(254.0));
    d.entities.push(rect(-20.0, -20.0, 5.0, 5.0));
    d.pens[0].power = 60.0;
    d.pens[0].speed = 400.0;
    r.mark(&d, MarkOptions::default());
    let seen = r.until(done);
    assert!(seen.contains(&Event::Marked(1)), "{seen:?}");
    let marks = marked(&r.log.lock().unwrap());
    let full = (0.6f64 * 4095.0).round() as u16;
    let (photo, square) = marks.split_at(marks.len() - 4);
    let powers: std::collections::BTreeSet<u16> = photo.iter().map(|m| m.2).collect();
    assert!(powers.len() > 20, "{powers:?}");
    assert!(*powers.first().unwrap() >= 409 && *powers.last().unwrap() == full, "{powers:?}");
    // darker, further left: more power
    assert!(photo.iter().all(|a| photo.iter().all(|b| a.0[0].min(a.1[0]) >= b.0[0].min(b.1[0]) || a.2 >= b.2)));
    assert!(square.iter().all(|m| m.2 == full), "the next object has its own power again: {square:?}");
}

#[test]
fn grey_picture_that_is_too_fast_for_usb_is_refused() {
    let mut r = Rig::new(0.0, DeviceSettings::default());
    r.log.lock().unwrap().commands.clear();
    let mut d = Document::default();
    // a picture with a change at every dot
    use laserdesk_core::raster::ImageParams;
    let img = image::GrayImage::from_fn(800, 2, |x, _| image::Luma([if x % 2 == 0 { 40 } else { 160 }]));
    let mut png = Vec::new();
    img.write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png).unwrap();
    let p = ImageParams { width_mm: 40.0, dpi: 508.0, dither: "grey".into(), ..ImageParams::from_file(&png, 508.0).unwrap() };
    d.entities.push(Entity::new(Kind::Image(p), "Photo", 0));
    d.pens[0].speed = 3000.0;
    r.mark(&d, MarkOptions::default());
    let seen = r.until(done);
    assert!(seen.iter().any(|e| matches!(e, Event::Error(m) if m.contains("true grey") && m.contains("mm/s"))), "{seen:?}");
    assert_eq!(r.count(list::MARK_TO), 0);
}
