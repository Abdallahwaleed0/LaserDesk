//! Bytes to and from the board: real USB, or a simulated board.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

pub const VENDOR: u16 = 0x9588;
pub const PRODUCT: u16 = 0x9899;
const LOADER_V2: u16 = 0x9980;
const LOADER_V1: u16 = 0x9990;
const WRITE_ENDPOINT: u8 = 0x02;
const READ_ENDPOINT: u8 = 0x88;

/// One immediate command, and one packet of 256 list commands.
pub const COMMAND: usize = 12;
pub const PACKET: usize = 0xC00;

pub const BUSY: u16 = 0x04;
pub const READY: u16 = 0x20;
pub const AXIS: u16 = 0x40;

/// The connection to the board failed; what the board does now is unknown.
#[derive(Debug, Clone, thiserror::Error)]
#[error("{0}")]
pub struct Lost(pub String);

pub trait Transport: Send {
    fn open(&mut self, index: usize) -> Result<(), Lost>;
    fn close(&mut self);
    fn write(&mut self, data: &[u8]) -> Result<(), Lost>;
    fn read(&mut self) -> Result<[u8; 8], Lost>;
    fn describe(&self) -> String;
}

// ---------------------------------------------------------------- USB

#[derive(Default)]
pub struct Usb {
    handle: Option<rusb::DeviceHandle<rusb::GlobalContext>>,
    index: usize,
}

const LOADER_HELP: &str = "The laser board is waiting for its firmware, which the original EZCAD driver loads.\n\n\
    1. In Device Manager, install the EZCAD driver from the \"Driver\" folder of EZCAD.\n\
    2. Unplug the board and plug it in again.\n\
    3. In Zadig, choose Options > List All Devices, pick USB ID 9588 9899 and install WinUSB.\n\
    4. Press Connect again.";

impl Transport for Usb {
    fn open(&mut self, index: usize) -> Result<(), Lost> {
        self.close();
        let devices = rusb::devices().map_err(|e| Lost(format!("USB is not available: {e}")))?;
        let ids = |p: u16| {
            devices.iter().filter(move |d| {
                d.device_descriptor().is_ok_and(|d| d.vendor_id() == VENDOR && d.product_id() == p)
            })
        };
        let Some(device) = ids(PRODUCT).nth(index) else {
            return Err(Lost(if ids(LOADER_V2).next().is_some() {
                LOADER_HELP.into()
            } else if ids(LOADER_V1).next().is_some() {
                "This is an old V1 laser board (USB 9588:9990). LaserDesk works with V2 and V4 boards.".into()
            } else if ids(PRODUCT).next().is_some() {
                format!("Board number {index} was not found")
            } else {
                "No laser board was found (USB 9588:9899). Check that it is plugged in, switched on and uses the WinUSB driver.".into()
            }));
        };
        let handle = device.open().map_err(|e| Lost(format!("The laser board could not be opened: {e}")))?;
        let _ = handle.set_auto_detach_kernel_driver(true); // Linux only
        handle
            .claim_interface(0)
            .map_err(|e| Lost(format!("The laser board is in use by another program (is EZCAD open?): {e}")))?;
        self.handle = Some(handle);
        self.index = index;
        Ok(())
    }

    fn close(&mut self) {
        if let Some(h) = self.handle.take() {
            let _ = h.release_interface(0);
        }
    }

    /// Never sends anything twice: if the board had received the first copy, the same lines
    /// would be marked again.
    fn write(&mut self, data: &[u8]) -> Result<(), Lost> {
        let h = self.handle.as_ref().ok_or_else(|| Lost("Not connected".into()))?;
        match h.write_bulk(WRITE_ENDPOINT, data, Duration::from_secs(1)) {
            Ok(n) if n == data.len() => Ok(()),
            Ok(n) => Err(Lost(format!("only {n} of {} bytes were sent", data.len()))),
            Err(e) => Err(Lost(format!("USB write: {e}"))),
        }
    }

    fn read(&mut self) -> Result<[u8; 8], Lost> {
        let h = self.handle.as_ref().ok_or_else(|| Lost("Not connected".into()))?;
        let mut buf = [0; 8];
        let mut tries = 0;
        loop {
            // waiting longer for an answer is safe, nothing is sent
            match h.read_bulk(READ_ENDPOINT, &mut buf, Duration::from_millis(100)) {
                Ok(8) => return Ok(buf),
                Ok(n) => return Err(Lost(format!("the board answered with {n} bytes instead of 8"))),
                Err(rusb::Error::Timeout) if tries < 4 => tries += 1,
                Err(e) => return Err(Lost(format!("USB read: {e}"))),
            }
        }
    }

    fn describe(&self) -> String {
        format!("USB board {}", self.index)
    }
}

// ---------------------------------------------------------------- simulator

/// What the simulated board received, for tests and for the program.
#[derive(Default)]
pub struct Recording {
    /// Every command in order: (true = inside a list packet, six words).
    pub commands: Vec<(bool, [u16; 6])>,
    pub inputs: u16,
    pub port: u16,
    /// Break the connection after this many more writes.
    pub fail_after: Option<usize>,
    /// The board cannot be opened again after it broke.
    pub stay_dead: bool,
}

impl Recording {
    pub fn list(&self) -> impl Iterator<Item = &[u16; 6]> {
        self.commands.iter().filter(|c| c.0).map(|c| &c.1)
    }

    pub fn has(&self, op: u16) -> bool {
        self.commands.iter().any(|c| c.1[0] == op)
    }
}

/// Pretends to be a board. It takes as long as a real one and reports "busy" and "not ready",
/// so Stop and long jobs behave as they would on the machine.
pub struct Simulator {
    pub log: Arc<Mutex<Recording>>,
    open: bool,
    /// 1.0 = real time, 0 = everything finishes at once
    pub pace: f64,
    galvo_per_mm: f64,
    record: bool,
    waiting: VecDeque<f64>,
    /// After "execute", packets run as soon as they arrive, until the list is reset.
    executing: bool,
    /// When the first waiting packet started.
    since: Instant,
    last: u16,
    pos: [f64; 2],
    mark_speed: f64,
    jump_speed: f64,
}

impl Simulator {
    pub fn new(pace: f64, galvo_per_mm: f64) -> Self {
        Self {
            log: Arc::new(Mutex::new(Recording {
                inputs: 0xFFFF,
                ..Default::default()
            })),
            open: false,
            pace,
            galvo_per_mm,
            record: false,
            waiting: VecDeque::new(),
            executing: false,
            since: Instant::now(),
            last: 0,
            pos: [32768.0; 2],
            mark_speed: 500.0,
            jump_speed: 4000.0,
        }
    }

    /// Keep every command (tests). The program does not need them.
    pub fn recording(mut self) -> Self {
        self.record = true;
        self
    }

    fn seconds(&mut self, c: [u16; 6]) -> f64 {
        let speed = |v: u16| (f64::from(v) * 1000.0 / self.galvo_per_mm).max(0.1);
        match c[0] {
            0x8001 | 0x8005 => {
                let to = [f64::from(c[1]), f64::from(c[2])];
                let mm = crate::geometry::dist(self.pos, to) / self.galvo_per_mm;
                self.pos = to;
                mm / if c[0] == 0x8001 { self.jump_speed } else { self.mark_speed }
            }
            0x8006 => {
                self.jump_speed = speed(c[1]);
                0.0
            }
            0x800C => {
                self.mark_speed = speed(c[1]);
                0.0
            }
            0x8004 => f64::from(c[1]) * 1e-5,
            _ => 0.0,
        }
    }

    /// Drop the packets that are done by now.
    fn advance(&mut self) {
        while let (true, Some(&first)) = (self.executing, self.waiting.front()) {
            let took = Duration::from_secs_f64(first * self.pace);
            if self.since.elapsed() < took {
                return;
            }
            self.waiting.pop_front();
            self.since += took;
        }
    }

    fn log(&self) -> std::sync::MutexGuard<'_, Recording> {
        self.log.lock().unwrap_or_else(|e| e.into_inner())
    }
}

impl Transport for Simulator {
    fn open(&mut self, _: usize) -> Result<(), Lost> {
        if self.log().stay_dead {
            return Err(Lost("No laser board was found".into()));
        }
        self.open = true;
        Ok(())
    }

    fn close(&mut self) {
        self.open = false;
    }

    fn write(&mut self, data: &[u8]) -> Result<(), Lost> {
        if !self.open {
            return Err(Lost("Not connected".into()));
        }
        {
            let mut log = self.log();
            match &mut log.fail_after {
                Some(0) => {
                    log.fail_after = None;
                    drop(log);
                    self.open = false;
                    return Err(Lost("USB write: No such device".into()));
                }
                Some(n) => *n -= 1,
                None => {}
            }
        }
        self.advance();
        let is_list = data.len() == PACKET;
        let mut time = 0.0;
        for c in data.chunks_exact(COMMAND) {
            let mut words = [0; 6];
            for (w, b) in words.iter_mut().zip(c.chunks_exact(2)) {
                *w = u16::from_le_bytes([b[0], b[1]]);
            }
            if self.record {
                self.log().commands.push((is_list, words));
            }
            if is_list {
                time += self.seconds(words);
                continue;
            }
            self.last = words[0];
            match words[0] {
                0x0005 if !self.executing => {
                    self.executing = true;
                    self.since = Instant::now();
                }
                0x0012 | 0x001F => {
                    self.waiting.clear();
                    self.executing = false;
                }
                0x0021 => self.log().port = words[1],
                _ => {}
            }
        }
        if is_list {
            if self.waiting.is_empty() {
                self.since = Instant::now();
            }
            self.waiting.push_back(time);
        }
        Ok(())
    }

    fn read(&mut self) -> Result<[u8; 8], Lost> {
        if !self.open {
            return Err(Lost("Not connected".into()));
        }
        self.advance();
        let mut status = 0;
        if self.executing && !self.waiting.is_empty() {
            status |= BUSY;
        }
        if self.waiting.len() < 4 {
            status |= READY;
        }
        let answer = match self.last {
            0x0009 => [0, 0x5349, 0x4D00, status],
            0x0031 => [0, self.log().inputs, 0, status],
            _ => [0, 0, 0, status],
        };
        let mut out = [0; 8];
        for (o, v) in out.chunks_exact_mut(2).zip(answer) {
            o.copy_from_slice(&v.to_le_bytes());
        }
        Ok(out)
    }

    fn describe(&self) -> String {
        "simulator (no laser)".into()
    }
}
