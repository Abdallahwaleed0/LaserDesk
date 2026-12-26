//! Runs jobs on a thread of its own, so the window never freezes and Stop always gets through.

use super::board::{Board, Halt, StopFlag, check_pen};
use super::compiler::{Block, Item, Job, Mapping};
use super::meter::{Meter, Progress};
use super::settings::DeviceSettings;
use super::transport::{Simulator, Transport, Usb};
use crate::document::Document;
use crate::entity::Lines;
use crate::geometry::{Bounds, Pt};
use crate::history::Record;
use crate::pens::Pen;
use crate::{Error, Result, err};
use std::collections::BTreeSet;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum State {
    #[default]
    Disconnected,
    Connecting,
    Idle,
    Light,
    Waiting,
    Marking,
    /// Marking rests: the laser is off and the job goes on when the operator wants.
    Paused,
    /// The rotary turns for a test; the laser is off.
    Turning,
}

impl State {
    pub fn is_busy(self) -> bool {
        matches!(self, Self::Light | Self::Waiting | Self::Marking | Self::Paused | Self::Turning)
    }

    pub fn is_connected(self) -> bool {
        self == Self::Idle || self.is_busy()
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    State(State),
    Progress(Progress),
    /// One part of a large design is marked.
    PartMarked,
    Message(String),
    /// One mark is complete; the new count of this project.
    Marked(i64),
    /// What was marked and how, for the history. Comes just before `Marked`.
    Recorded(Box<Record>),
    Error(String),
    /// The stop command did not reach the board: the laser may still be firing.
    Danger(String),
}

#[derive(Debug, Clone)]
pub struct MarkOptions {
    pub count: u32,
    pub continuous: bool,
    pub pause: Duration,
    pub footswitch: bool,
    pub only: Option<BTreeSet<String>>,
    /// A test, such as the calibration square: it is not reported as a finished mark.
    pub test: bool,
    /// One part of a design that is larger than the field: only this window, moved to the middle.
    pub part: Option<Bounds>,
}

impl Default for MarkOptions {
    fn default() -> Self {
        Self {
            count: 1,
            continuous: false,
            pause: Duration::ZERO,
            footswitch: false,
            only: None,
            test: false,
            part: None,
        }
    }
}

enum Command {
    Connect(Box<DeviceSettings>, Option<Box<dyn Transport>>),
    Disconnect,
    Light(Box<Document>, Option<BTreeSet<String>>, Option<Bounds>, StopFlag),
    /// The two flags are stop and pause.
    Mark(Box<Document>, MarkOptions, StopFlag, StopFlag),
    Turn(u16, bool, StopFlag),
}

/// Handle for the window. Dropping it stops the laser and closes the connection.
pub struct Laser {
    commands: Option<Sender<Command>>,
    current: StopFlag,
    pause: StopFlag,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl Laser {
    /// `on_event` is called from the laser thread.
    pub fn start(on_event: impl Fn(Event) + Send + Sync + 'static) -> Self {
        let (tx, rx) = channel();
        let worker = Worker {
            board: None,
            settings: DeviceSettings::default(),
            tell: Arc::new(on_event),
        };
        let thread = std::thread::Builder::new()
            .name("laser".into())
            .spawn(move || worker.run(&rx))
            .ok();
        Self {
            commands: Some(tx),
            current: StopFlag::default(),
            pause: StopFlag::default(),
            thread,
        }
    }

    fn send(&self, c: Command) -> Result<()> {
        let sent = self.commands.as_ref().is_some_and(|tx| tx.send(c).is_ok());
        if sent { Ok(()) } else { err("The laser part of LaserDesk has stopped. Restart LaserDesk") }
    }

    pub fn connect(&self, s: &DeviceSettings) -> Result<()> {
        self.send(Command::Connect(Box::new(s.clone()), None))
    }

    /// Connect through a given transport (tests).
    pub fn connect_with(&self, s: &DeviceSettings, link: Box<dyn Transport>) -> Result<()> {
        self.send(Command::Connect(Box::new(s.clone()), Some(link)))
    }

    pub fn disconnect(&self) -> Result<()> {
        self.stop();
        self.send(Command::Disconnect)
    }

    /// Stops what runs now; a job queued after this has a flag of its own.
    pub fn stop(&self) {
        self.current.stop();
    }

    /// Let the mark rest, or go on. It rests after the lines that the board has already; Stop is
    /// what ends it at once.
    pub fn pause(&self, on: bool) {
        self.pause.set(on);
    }

    /// A pause was asked for.
    pub fn is_pausing(&self) -> bool {
        self.pause.is_set()
    }

    fn next_flag(&mut self) -> StopFlag {
        self.current.stop();
        self.current = StopFlag::default();
        self.current.clone()
    }

    /// Red light until `stop`. The laser gets its own copy of the project.
    pub fn light(&mut self, doc: &Document, only: Option<BTreeSet<String>>) -> Result<()> {
        self.light_part(doc, only, None)
    }

    /// Red light for one part of a design that is larger than the field.
    pub fn light_part(&mut self, doc: &Document, only: Option<BTreeSet<String>>, part: Option<Bounds>) -> Result<()> {
        let flag = self.next_flag();
        self.send(Command::Light(Box::new(doc.clone()), only, part, flag))
    }

    /// Mark. Changes made to the project afterwards do not touch the running job.
    pub fn mark(&mut self, doc: &Document, options: MarkOptions) -> Result<()> {
        let flag = self.next_flag();
        self.pause = StopFlag::default();
        self.send(Command::Mark(Box::new(doc.clone()), options, flag, self.pause.clone()))
    }
}

impl Laser {
    /// Turn the rotary to this angle from its start, without the laser. Zero brings it back.
    pub fn turn(&mut self, s: &DeviceSettings, degrees: f64) -> Result<()> {
        let pulses = s.rotary_pulses_for(degrees).round();
        if !(0.0..=65535.0).contains(&pulses) {
            return err("The rotary cannot turn that far (the board counts to 65535 pulses)");
        }
        let flag = self.next_flag();
        self.send(Command::Turn(pulses as u16, s.rotary_invert, flag))
    }
}

impl Drop for Laser {
    fn drop(&mut self) {
        self.stop();
        self.commands = None; // ends the worker, which switches the laser off
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

struct Worker {
    board: Option<Board>,
    settings: DeviceSettings,
    tell: Arc<dyn Fn(Event) + Send + Sync>,
}

impl Worker {
    fn run(mut self, rx: &Receiver<Command>) {
        while let Ok(command) = rx.recv() {
            match command {
                Command::Connect(s, link) => self.connect(*s, link),
                Command::Disconnect => self.disconnect(),
                Command::Light(doc, only, part, stop) => {
                    self.job(&stop, |w, board| w.light(board, &doc, only.as_ref(), part.as_ref()));
                }
                Command::Mark(doc, options, stop, pause) => {
                    self.job(&stop, |w, board| {
                        board.pause = pause;
                        w.mark(board, *doc, &options)
                    });
                }
                Command::Turn(pulses, invert, stop) => {
                    self.job(&stop, |w, board| {
                        w.state(State::Turning);
                        board.move_axis(pulses, invert)?;
                        w.say(format!("The rotary is at {pulses} pulses"));
                        Ok(())
                    });
                }
            }
        }
        self.disconnect();
    }

    fn state(&self, s: State) {
        (self.tell)(Event::State(s));
    }

    fn say(&self, text: impl Into<String>) {
        (self.tell)(Event::Message(text.into()));
    }

    fn connect(&mut self, s: DeviceSettings, link: Option<Box<dyn Transport>>) {
        self.disconnect();
        self.state(State::Connecting);
        let link = link.unwrap_or_else(|| {
            if s.simulate {
                Box::new(Simulator::new(1.0, s.galvo_per_mm()))
            } else {
                Box::<Usb>::default()
            }
        });
        let mut board = Board::new(link, s.clone());
        match board.connect() {
            Ok(()) => {
                self.say(format!("Connected to {}, serial number {}", board.link.describe(), board.serial));
                self.settings = s;
                self.board = Some(board);
                self.state(State::Idle);
            }
            Err(e) => {
                (self.tell)(Event::Error(e.to_string()));
                self.state(State::Disconnected);
            }
        }
    }

    fn disconnect(&mut self) {
        if let Some(mut b) = self.board.take() {
            b.disconnect();
        }
        self.state(State::Disconnected);
    }

    /// Run a job and, however it ends, leave the laser off.
    fn job(&mut self, stop: &StopFlag, run: impl FnOnce(&Self, &mut Board) -> Result<(), Halt>) {
        let Some(mut board) = self.board.take() else {
            (self.tell)(Event::Error("The laser is not connected".into()));
            return;
        };
        board.stop = stop.clone();
        let end = catch_unwind(AssertUnwindSafe(|| run(self, &mut board)))
            .unwrap_or_else(|_| Err(Error("LaserDesk had an internal error, so the job was stopped".into()).into()));
        board.pause = StopFlag::default();
        board.meter = None;
        let keep = match end {
            Ok(()) => true,
            Err(halt) => self.shut_down(&mut board, &halt),
        };
        if keep {
            self.board = Some(board);
            self.state(State::Idle);
        } else {
            board.link.close();
            self.state(State::Disconnected);
        }
    }

    /// Switch the laser off after a stop or a failure. True = still connected.
    fn shut_down(&self, board: &mut Board, halt: &Halt) -> bool {
        let first = board.abort();
        if let (Ok(()), Halt::Stopped | Halt::Failed(_)) = (&first, halt) {
            match halt {
                Halt::Stopped => self.say("Stopped"),
                _ => (self.tell)(Event::Error(halt.to_string())),
            }
            return true;
        }
        // The connection broke. Open it once more, only to send the stop command.
        let off = first.is_ok()
            || board.link.open(self.settings.machine_index).is_ok() && board.abort().is_ok();
        let why = match (halt, first) {
            (Halt::Stopped, Err(e)) => e.to_string(),
            _ => halt.to_string(),
        };
        if off {
            (self.tell)(Event::Error(format!(
                "The connection to the laser board was interrupted ({why}). The laser was told to stop and the job \
                 was cancelled. Check that the laser is off and check the USB cable, then press Connect."
            )));
        } else {
            (self.tell)(Event::Danger(format!(
                "The connection to the laser board was lost ({why}). The stop command did not reach the board."
            )));
        }
        false
    }

    fn light(&self, board: &mut Board, doc: &Document, only: Option<&BTreeSet<String>>, part: Option<&Bounds>) -> Result<(), Halt> {
        self.state(State::Light);
        let mut s = self.settings.clone();
        s.rotary_enabled = false;
        let job = Job::compile(doc, &s, only)?;
        let path = match part {
            // the frame of the part, then its lines: the lines must meet what is marked already
            Some(w) => job.part(w).light_lines(w),
            None => job.light_path(&s),
        };
        if path.is_empty() {
            self.say("There is nothing to show");
            return Ok(());
        }
        let map = Mapping::new(&s, true);
        loop {
            board.begin(s.light_speed, true)?;
            for &p in path.iter().flatten() {
                board.jump(map.clamped(p), 50.0)?;
            }
            board.finish(true)?;
        }
    }

    fn mark(&self, board: &mut Board, mut doc: Document, o: &MarkOptions) -> Result<(), Halt> {
        let mut done = 0;
        loop {
            if o.footswitch {
                self.wait_footswitch(board)?;
            }
            self.state(State::Marking);
            let mut job = Job::compile(&doc, &self.settings, o.only.as_ref())?;
            if let Some(w) = &o.part {
                if self.settings.rotary_enabled {
                    return Err(Error("Marking in parts does not work together with the rotary".into()).into());
                }
                job = job.part(w);
            }
            if job.is_empty() {
                return Err(Error("There is nothing to mark".into()).into());
            }
            let st = job.stats();
            self.say(format!(
                "Marking number {}: {:.0} mm, about {:.1} s",
                doc.mark_count + 1,
                st.mark_mm,
                st.seconds
            ));
            let start = Instant::now();
            let tell = self.tell.clone();
            board.meter = Some(Meter::new(&job, Arc::new(move |p| tell(Event::Progress(p)))));
            execute(board, &job, &self.settings, &mut |rests| self.state(if rests { State::Paused } else { State::Marking }))?;
            let record = Record::new(&doc, o.only.as_ref(), start.elapsed().as_secs_f64(), self.settings.simulate);
            done += 1;
            doc.mark_count += 1;
            if o.part.is_some() {
                (self.tell)(Event::PartMarked);
            }
            if !o.test {
                (self.tell)(Event::Recorded(Box::new(record)));
                (self.tell)(Event::Marked(doc.mark_count));
            }
            self.say(format!("Mark {} finished in {:.1} s", doc.mark_count, start.elapsed().as_secs_f64()));
            if !o.continuous && done >= o.count {
                return Ok(());
            }
            let pause = Instant::now();
            while pause.elapsed() < o.pause {
                board.stop.check()?;
                std::thread::sleep(Duration::from_millis(20));
            }
            if board.pause.is_set() {
                self.state(State::Paused);
                rest(board)?;
            }
            board.stop.check()?;
        }
    }

    fn wait_footswitch(&self, board: &mut Board) -> Result<(), Halt> {
        self.state(State::Waiting);
        self.say("Waiting for the footswitch");
        let bit = 1 << self.settings.footswitch_pin;
        // it has to be released first, so holding it down marks only once
        for want in [false, true] {
            while ((board.inputs()? & bit == 0) == self.settings.footswitch_active_low) != want {
                board.stop.check()?;
                std::thread::sleep(Duration::from_millis(10));
            }
        }
        Ok(())
    }
}

/// Wait until the pause is over. The laser is off already.
fn rest(board: &mut Board) -> Result<(), Halt> {
    let mut asked = Instant::now();
    while board.pause.is_set() {
        board.stop.check()?;
        if asked.elapsed() > Duration::from_secs(1) {
            board.check_link()?;
            asked = Instant::now();
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    board.stop.check()
}

/// Rest here if a pause was asked for: let the board finish what it has, switch the laser off, wait,
/// and set everything up again. Only used where the next command is a jump. True = it did rest.
fn rest_here(board: &mut Board, pen: &Pen, s: &DeviceSettings, rests: &mut dyn FnMut(bool)) -> Result<bool, Halt> {
    if !board.pause.is_set() {
        return Ok(false);
    }
    board.finish(false)?;
    rests(true);
    rest(board)?;
    rests(false);
    board.begin(s.travel_speed, false)?;
    board.use_pen(pen)?;
    Ok(true)
}

/// A long line can be interrupted after this many points; shorter ones are finished before a pause.
const LONG_LINE: usize = 512;

/// The power changes at every dot of a grey picture. When the dots come faster than USB can bring
/// them, the laser would stand still with the beam on, so such a job is refused.
fn check_grey(b: &Block) -> Result<()> {
    let Lines::Grey(g) = &b.lines else { return Ok(()) };
    const DOTS: usize = 128; // dots in one packet
    const LEAST: f64 = 0.008; // seconds a packet has to last
    let quickest = g.rows.iter().flat_map(|r| r.points.windows(DOTS + 1).step_by(DOTS)).map(crate::geometry::length).fold(f64::INFINITY, f64::min);
    let most = quickest / LEAST;
    if b.pen.speed > most {
        return err(format!(
            "\"{}\": {:.0} mm/s is too fast for a picture in true grey with this resolution. Use at most {:.0} mm/s, or a lower DPI",
            b.name, b.pen.speed, most.floor()
        ));
    }
    Ok(())
}

/// Send a job and wait for its end. Everything is checked before the first line is marked.
/// `rests` hears when a pause begins (true) and ends (false).
pub fn execute(board: &mut Board, job: &Job, s: &DeviceSettings, rests: &mut dyn FnMut(bool)) -> Result<(), Halt> {
    let map = Mapping::new(s, false);
    for b in job.blocks() {
        check_pen(s, &b.pen)?;
        check_grey(b)?;
        if b.lines.iter().flatten().any(|&p| map.get(p).is_none()) {
            return Err(Error(format!("\"{}\" is outside the {:.0} mm field", b.name, s.field_size)).into());
        }
    }
    let mut place = [0.0, 0.0];
    let mut started = false;
    for item in &job.items {
        let b = match item {
            Item::Axis(pos) => {
                if std::mem::take(&mut started) {
                    board.finish(false)?;
                }
                board.move_axis(*pos, s.rotary_invert)?;
                continue;
            }
            Item::Mark(b) => b,
        };
        if !std::mem::replace(&mut started, true) {
            board.begin(s.travel_speed, false)?;
        }
        // the dots of a grey row lie on one line: they are no corners to wait at
        let pen = if matches!(b.lines, Lines::Grey(_)) { Pen { polygon_delay: 0.0, ..b.pen.clone() } } else { b.pen.clone() };
        let p = &pen;
        board.use_pen(p)?;
        let long = p.jump_distance_limit * s.galvo_per_mm();
        for (i, l) in b.lines.iter().enumerate().filter(|(_, l)| !l.is_empty()) {
            board.stop.check()?;
            rest_here(board, p, s, rests)?;
            let marking = |a: Pt, q: Pt| crate::geometry::dist(a, q) / p.speed.max(0.1);
            if let Some(m) = &mut board.meter {
                m.give(b.seconds(place, l) - crate::geometry::length(l) / p.speed.max(0.1));
            }
            place = l[0];
            let start = map.clamped(l[0]);
            let far = crate::geometry::dist(start.map(f64::from), board.at.map(f64::from)) > long;
            board.jump(start, if far { p.jump_delay_max } else { p.jump_delay_min })?;
            let beside = [start[0].saturating_add(1), start[1]];
            if l.len() == 1 {
                board.mark(beside)?;
                board.dwell(p.point_time * 1000.0)?;
            } else if let Lines::Grey(g) = &b.lines {
                let mut last = start;
                for (&q, &level) in l[1..].iter().zip(&g.rows[i].levels) {
                    if let Some(m) = &mut board.meter {
                        m.give(marking(place, q));
                    }
                    place = q;
                    let q = map.clamped(q);
                    if q != last {
                        board.use_power(&Pen { power: g.power(level, p.power), ..p.clone() })?;
                        board.mark(q)?;
                        last = q;
                    }
                }
            } else {
                let mut last = start;
                for (n, &q) in l[1..].iter().enumerate() {
                    if n > 0 && n % LONG_LINE == 0 && rest_here(board, p, s, rests)? {
                        board.jump(last, p.jump_delay_max)?; // go on where it stopped
                    }
                    if let Some(m) = &mut board.meter {
                        m.give(marking(place, q));
                    }
                    place = q;
                    let q = map.clamped(q);
                    if q != last {
                        board.mark(q)?;
                        last = q;
                    }
                }
                if matches!(b.lines, Lines::Raster(_)) && last == start {
                    board.mark(beside)?; // a picture dot smaller than one mirror step
                }
            }
            board.dwell(p.end_delay)?;
        }
    }
    if started {
        board.finish(false)?;
    }
    if let Some(m) = &mut board.meter {
        m.all_done();
    }
    Ok(())
}
