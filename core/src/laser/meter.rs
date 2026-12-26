//! How far a mark is. The board does not tell which line it draws, so this is worked out from the time
//! every line needs, and kept between what the board has certainly done and what it was sent.

use super::compiler::Job;
use std::collections::VecDeque;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// The board holds fewer packets than this; older ones are certainly marked.
const BUFFERED: usize = 8;
const EVERY: Duration = Duration::from_millis(100);

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Progress {
    /// 0.0 to 1.0, by time
    pub share: f32,
    /// Seconds left of this mark.
    pub left: f64,
    /// The object that is marked now.
    pub id: String,
}

pub struct Meter {
    tell: Arc<dyn Fn(Progress) + Send + Sync>,
    /// Object, and when it is finished, in seconds from the start of the mark.
    blocks: Vec<(String, f64)>,
    total: f64,
    /// Seconds of work given to the list so far.
    given: f64,
    /// The same at the end of each of the last packets.
    packets: VecDeque<f64>,
    done: f64,
    last: Instant,
    told: Option<Instant>,
}

impl Meter {
    pub fn new(job: &Job, tell: Arc<dyn Fn(Progress) + Send + Sync>) -> Self {
        let mut at = 0.0;
        let mut pos = [0.0, 0.0];
        let mut blocks = Vec::new();
        for b in job.blocks() {
            for l in b.lines.iter().filter(|l| !l.is_empty()) {
                at += b.seconds(pos, l);
                pos = l[l.len() - 1];
            }
            blocks.push((b.id.clone(), at));
        }
        Self { tell, blocks, total: at, given: 0.0, packets: VecDeque::new(), done: 0.0, last: Instant::now(), told: None }
    }

    /// One more line was given to the list.
    pub fn give(&mut self, seconds: f64) {
        self.given += seconds;
    }

    pub(super) fn packet(&mut self) {
        self.packets.push_back(self.given);
        if self.packets.len() > BUFFERED {
            self.packets.pop_front();
        }
    }

    /// The board starts to work now: at the start, after a turn of the rotary, after a pause.
    pub(super) fn started(&mut self) {
        self.last = Instant::now();
    }

    /// Everything given is marked.
    pub fn all_done(&mut self) {
        self.done = self.given;
        self.packets.clear();
        self.say();
    }

    pub(super) fn tick(&mut self) {
        let now = Instant::now();
        let sure = if self.packets.len() == BUFFERED { self.packets[0] } else { 0.0 };
        self.done = (self.done + now.duration_since(self.last).as_secs_f64()).max(sure).min(self.given);
        self.last = now;
        if self.told.is_none_or(|t| now.duration_since(t) >= EVERY) {
            self.told = Some(now);
            self.say();
        }
    }

    fn say(&self) {
        let id = self.blocks.iter().find(|b| b.1 > self.done).or(self.blocks.last()).map(|b| b.0.clone()).unwrap_or_default();
        let share = if self.total > 0.0 { (self.done / self.total).clamp(0.0, 1.0) as f32 } else { 0.0 };
        (self.tell)(Progress { share, left: (self.total - self.done).max(0.0), id });
    }
}
