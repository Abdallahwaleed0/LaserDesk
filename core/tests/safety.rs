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
