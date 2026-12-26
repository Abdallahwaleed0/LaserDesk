//! Commands of the LMC board. The protocol follows the open work of the Balor project
//! and MeerK40t's balormk driver.

use super::settings::{DeviceSettings, Source};
use super::transport::{AXIS, BUSY, COMMAND, Lost, PACKET, READY, Transport};
use super::correction;
use crate::pens::Pen;
use crate::{Error, err};
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

/// Commands inside a list, run in order by the board.
pub mod list {
    pub const JUMP_TO: u16 = 0x8001;
    pub const END: u16 = 0x8002;
    pub const DELAY: u16 = 0x8004;
    pub const MARK_TO: u16 = 0x8005;
    pub const JUMP_SPEED: u16 = 0x8006;
    pub const LASER_ON_DELAY: u16 = 0x8007;
    pub const LASER_OFF_DELAY: u16 = 0x8008;
    pub const FREQUENCY: u16 = 0x800A;
    pub const POWER_RATIO: u16 = 0x800B;
    pub const MARK_SPEED: u16 = 0x800C;
    pub const JUMP_DELAY: u16 = 0x800D;
    pub const POLYGON_DELAY: u16 = 0x800F;
    pub const WRITE_PORT: u16 = 0x8011;
    pub const CURRENT: u16 = 0x8012;
    pub const Q_PERIOD: u16 = 0x801B;
    pub const CO2_FPK: u16 = 0x801E;
    pub const PULSE_WIDTH: u16 = 0x8026;
    pub const READY_MARK: u16 = 0x8051;
}

/// Commands that the board answers at once.
pub mod now {
    pub const ENABLE_LASER: u16 = 0x0004;
    pub const EXECUTE_LIST: u16 = 0x0005;
    pub const SET_PWM_PULSE_WIDTH: u16 = 0x0006;
    pub const GET_VERSION: u16 = 0x0007;
    pub const GET_SERIAL: u16 = 0x0009;
    pub const WRITE_COR_LINE: u16 = 0x0010;
    pub const RESET_LIST: u16 = 0x0012;
    pub const WRITE_COR_TABLE: u16 = 0x0015;
    pub const SET_CONTROL_MODE: u16 = 0x0016;
    pub const SET_DELAY_MODE: u16 = 0x0017;
    pub const SET_END_OF_LIST: u16 = 0x0019;
    pub const SET_FIRST_PULSE_KILLER: u16 = 0x001A;
    pub const SET_LASER_MODE: u16 = 0x001B;
    pub const SET_TIMING: u16 = 0x001C;
    pub const SET_STANDBY: u16 = 0x001D;
    pub const SET_PWM_HALF_PERIOD: u16 = 0x001E;
    pub const STOP_EXECUTE: u16 = 0x001F;
    pub const WRITE_PORT: u16 = 0x0021;
    pub const WRITE_ANALOG_1: u16 = 0x0022;
    pub const MOVE_AXIS_TO: u16 = 0x0029;
    pub const SET_FPK_2: u16 = 0x002E;
    pub const INPUT_PORT: u16 = 0x0031;
    pub const SET_FLY_RES: u16 = 0x0032;
    pub const FIBER_SET_MO: u16 = 0x0033;
    pub const ENABLE_Z: u16 = 0x003A;
    pub const RESET: u16 = 0x0040;
}

/// Why a job ended early.
#[derive(Debug, Clone, thiserror::Error)]
pub enum Halt {
    #[error("Stopped")]
    Stopped,
    /// The connection failed, so the laser may still be on.
    #[error("{0}")]
    Lost(#[from] Lost),
    #[error("{0}")]
    Failed(#[from] Error),
}

/// Can be set from any thread, at any time.
#[derive(Debug, Clone, Default)]
pub struct StopFlag(Arc<AtomicBool>);

impl StopFlag {
    pub fn stop(&self) {
        self.0.store(true, Ordering::SeqCst);
    }

    pub fn set(&self, on: bool) {
        self.0.store(on, Ordering::SeqCst);
    }

    pub fn is_set(&self) -> bool {
        self.0.load(Ordering::SeqCst)
    }

    pub fn check(&self) -> Result<(), Halt> {
        if self.is_set() { Err(Halt::Stopped) } else { Ok(()) }
    }
}

/// How long the board may be neither ready nor busy.
const PATIENCE: Duration = Duration::from_secs(30);

/// Values that are only sent when they change.
#[derive(Default)]
struct Sent {
    mark_speed: Option<u16>,
    jump_speed: Option<u16>,
    on_delay: Option<i64>,
    off_delay: Option<i64>,
    jump_delay: Option<i64>,
    polygon_delay: Option<u16>,
    power: Option<u16>,
    frequency: Option<u16>,
    pulse_width: Option<u16>,
}

fn changed<T: PartialEq + Copy>(old: &mut Option<T>, new: T) -> bool {
    old.replace(new) != Some(new)
}

pub struct Board {
    pub link: Box<dyn Transport>,
    s: DeviceSettings,
    pub serial: String,
    pub stop: StopFlag,
    /// While set, marking rests at the next good place, with the laser off.
    pub pause: StopFlag,
    /// Tells how far the job is.
    pub meter: Option<super::meter::Meter>,
    list: Vec<u8>,
    packets: usize,
    executing: bool,
    port: u16,
    sent: Sent,
    /// Mirror position after the last list command.
    pub at: [u16; 2],
}

fn whole(v: f64) -> i64 {
    v.round_ties_even() as i64
}

/// The frequency word for this laser, or why it cannot be sent.
fn frequency_word(source: Source, khz: f64) -> crate::Result<u16> {
    let clock = if source == Source::Fiber { 20_000.0 } else { 10_000.0 };
    let word = (clock / khz).round_ties_even();
    if khz > 0.0 && (1.0..=65535.0).contains(&word) {
        return Ok(word as u16);
    }
    err(format!(
        "The frequency {khz} kHz cannot be used. This laser needs {:.2} to {clock:.0} kHz",
        (clock / 65535.0 * 100.0).ceil() / 100.0
    ))
}

fn power_word(source: Source, pen: &Pen) -> crate::Result<u16> {
    let percent = pen.power.clamp(0.0, 100.0);
    let word = if source == Source::Fiber {
        percent * 4095.0 / 100.0
    } else {
        200.0 * percent / pen.frequency
    };
    if word.is_finite() && word <= 65535.0 {
        return Ok(word.round_ties_even() as u16);
    }
    err(format!("{percent}% power cannot be sent at {} kHz. Use a higher frequency", pen.frequency))
}

/// Refuse a pen before anything is marked, instead of sending a wrong value.
pub fn check_pen(s: &DeviceSettings, pen: &Pen) -> crate::Result<()> {
    let problem = |e: Error| Error(format!("{}: {e}", pen.name));
    frequency_word(s.source, pen.frequency).map_err(problem)?;
    power_word(s.source, pen).map_err(problem)?;
    if !(pen.speed > 0.0 && pen.jump_speed > 0.0) {
        return Err(problem(Error("the speeds must be above zero".into())));
    }
    Ok(())
}

impl Board {
    pub fn new(link: Box<dyn Transport>, settings: DeviceSettings) -> Self {
        Self {
            link,
            s: settings,
            serial: String::new(),
            stop: StopFlag::default(),
            pause: StopFlag::default(),
            meter: None,
            list: Vec::with_capacity(PACKET),
            packets: 0,
            executing: false,
            port: 0,
            sent: Sent::default(),
            at: [0x8000; 2],
        }
    }

    fn send(&mut self, op: u16, args: &[u16]) -> Result<(), Lost> {
        self.link.write(&words(op, args))
    }

    /// Send one command and return the four words of the answer.
    pub fn command(&mut self, op: u16, args: &[u16]) -> Result<[u16; 4], Lost> {
        self.send(op, args)?;
        let r = self.link.read()?;
        Ok([0, 2, 4, 6].map(|i| u16::from_le_bytes([r[i], r[i + 1]])))
    }

    fn status(&mut self) -> Result<u16, Lost> {
        Ok(self.command(now::GET_VERSION, &[])?[3])
    }

    pub fn inputs(&mut self) -> Result<u16, Lost> {
        Ok(self.command(now::INPUT_PORT, &[])?[1])
    }

    /// Open the connection and set the board up.
    pub fn connect(&mut self) -> Result<(), Halt> {
        self.s.check()?;
        // read the lens file first: marking without it would distort every job
        let table = match self.s.correction_file.as_str() {
            "" => None,
            file => Some(correction::read(Path::new(file))?),
        };
        self.link.open(self.s.machine_index)?;
        let done = self.set_up(table.as_deref());
        if done.is_err() {
            self.link.close();
        }
        done
    }

    fn set_up(&mut self, table: Option<&[[u16; 2]]>) -> Result<(), Halt> {
        let s = self.s.clone();
        let sn = self.command(now::GET_SERIAL, &[])?;
        self.serial = format!("{:04X}{:04X}", sn[1], sn[2]);
        if !s.serial_lock.is_empty() && !s.serial_lock.eq_ignore_ascii_case(&self.serial) {
            return Err(Error(format!(
                "This board has serial number {}, but the settings only allow {}",
                self.serial, s.serial_lock
            ))
            .into());
        }
        self.command(now::GET_VERSION, &[])?;
        self.command(now::RESET, &[])?;
        self.command(now::WRITE_COR_TABLE, &[u16::from(table.is_some())])?;
        for (i, &[dx, dy]) in table.unwrap_or_default().iter().enumerate() {
            self.send(now::WRITE_COR_LINE, &[dx, dy, u16::from(i > 0)])?;
        }
        for (op, args) in [
            (now::ENABLE_LASER, &[][..]),
            (now::SET_CONTROL_MODE, &[s.control_mode]),
            (now::SET_LASER_MODE, &[s.laser_mode]),
            (now::SET_DELAY_MODE, &[s.delay_mode]),
            (now::SET_TIMING, &[s.timing_mode]),
            (now::SET_STANDBY, &[s.standby_param_1, s.standby_param_2]),
            (now::SET_FIRST_PULSE_KILLER, &[s.first_pulse_killer]),
            (now::SET_PWM_HALF_PERIOD, &[s.pwm_half_period]),
            (now::SET_PWM_PULSE_WIDTH, &[s.pwm_pulse_width]),
            (now::FIBER_SET_MO, &[0]),
            (now::SET_FPK_2, &[s.fpk2_p1, s.fpk2_p2, s.fpk2_p3, s.fpk2_p4]),
            (now::SET_FLY_RES, &[s.fly_res_p1, s.fly_res_p2, s.fly_res_p3, s.fly_res_p4]),
            (now::ENABLE_Z, &[]),
            (now::WRITE_ANALOG_1, &[0x7FF]),
            (now::ENABLE_Z, &[]),
        ] {
            self.command(op, args)?;
        }
        Ok(())
    }

    pub fn disconnect(&mut self) {
        self.port = 0;
        let _ = self.write_port();
        self.link.close();
    }

    fn write_port(&mut self) -> Result<(), Lost> {
        self.command(now::WRITE_PORT, &[self.port]).map(drop)
    }

    fn set_pin(&mut self, pin: u16, on: bool) {
        if on {
            self.port |= 1 << pin;
        } else {
            self.port &= !(1 << pin);
        }
    }

    // ------------------------------------------------------------ waiting

    /// Wait until the board can take another packet. While it is busy marking there is no
    /// time limit: 256 slow lines can take minutes.
    fn wait_ready(&mut self) -> Result<(), Halt> {
        let mut silent_since = Instant::now();
        loop {
            self.stop.check()?;
            self.tick();
            let status = self.status()?;
            if status & READY != 0 {
                return Ok(());
            }
            if status & BUSY != 0 {
                silent_since = Instant::now();
            } else if silent_since.elapsed() > PATIENCE {
                return Err(Lost("the board did not get ready".into()).into());
            }
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    fn tick(&mut self) {
        if let Some(m) = self.meter.as_mut().filter(|_| self.executing) {
            m.tick();
        }
    }

    fn wait_while(&mut self, bit: u16, limit: Option<Duration>) -> Result<(), Halt> {
        let start = Instant::now();
        while self.status()? & bit != 0 {
            self.stop.check()?;
            self.tick();
            if limit.is_some_and(|l| start.elapsed() > l) {
                return Err(Error("The rotary axis did not reach its position".into()).into());
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        Ok(())
    }

    // ------------------------------------------------------------ list

    fn push(&mut self, op: u16, args: &[u16]) -> Result<(), Halt> {
        if self.list.len() >= PACKET {
            self.flush()?;
        }
        self.list.extend(words(op, args));
        Ok(())
    }

    fn flush(&mut self) -> Result<(), Halt> {
        if self.list.is_empty() {
            return Ok(());
        }
        while self.list.len() < PACKET {
            self.list.extend(words(list::END, &[]));
        }
        self.wait_ready()?;
        self.link.write(&self.list)?;
        self.list.clear();
        self.command(now::SET_END_OF_LIST, &[0])?;
        self.packets += 1;
        if let Some(m) = &mut self.meter {
            m.packet();
        }
        if self.packets > 2 {
            self.execute()?;
        }
        Ok(())
    }

    fn execute(&mut self) -> Result<(), Halt> {
        if !self.executing {
            self.stop.check()?;
            self.command(now::EXECUTE_LIST, &[])?;
            self.executing = true;
            if let Some(m) = &mut self.meter {
                m.started();
            }
        }
        Ok(())
    }

    fn speed(&self, mm_s: f64) -> u16 {
        (mm_s * self.s.galvo_per_mm() / 1000.0).clamp(1.0, 65535.0) as u16
    }

    pub fn jump_speed(&mut self, mm_s: f64) -> Result<(), Halt> {
        let v = self.speed(mm_s);
        if changed(&mut self.sent.jump_speed, v) {
            self.push(list::JUMP_SPEED, &[v])?;
        }
        Ok(())
    }

    /// Microseconds; the sign goes into a word of its own.
    fn delay(&mut self, op: u16, us: i64) -> Result<(), Halt> {
        let size = us.unsigned_abs().min(65535) as u16;
        self.push(op, &[size, if us < 0 { 0x8000 } else { 0 }])
    }

    /// Only the power of this pen; it may change from one line to the next.
    pub fn use_power(&mut self, p: &Pen) -> Result<(), Halt> {
        let v = power_word(self.s.source, p)?;
        if changed(&mut self.sent.power, v) {
            self.push(if self.s.source == Source::Fiber { list::CURRENT } else { list::POWER_RATIO }, &[v])?;
        }
        Ok(())
    }

    pub fn use_pen(&mut self, p: &Pen) -> Result<(), Halt> {
        let fiber = self.s.source == Source::Fiber;
        let v = self.speed(p.speed);
        if changed(&mut self.sent.mark_speed, v) {
            self.push(list::MARK_SPEED, &[v])?;
        }
        let v = frequency_word(self.s.source, p.frequency)?;
        if changed(&mut self.sent.frequency, v) {
            if fiber {
                self.push(list::Q_PERIOD, &[v])?;
            } else {
                self.push(list::FREQUENCY, &[v])?;
                let fpk = whole(2000.0 / p.frequency) as u16;
                self.push(list::CO2_FPK, &[fpk, fpk])?;
            }
        }
        self.use_power(p)?;
        let v = p.pulse_width.clamp(0.0, 65535.0) as u16;
        if self.s.mopa && v > 0 && changed(&mut self.sent.pulse_width, v) {
            self.push(list::PULSE_WIDTH, &[v])?;
        }
        let v = whole(p.laser_on_delay);
        if changed(&mut self.sent.on_delay, v) {
            self.delay(list::LASER_ON_DELAY, v)?;
        }
        let v = whole(p.laser_off_delay);
        if changed(&mut self.sent.off_delay, v) {
            self.delay(list::LASER_OFF_DELAY, v)?;
        }
        let v = (p.polygon_delay / 10.0).clamp(0.0, 65535.0) as u16;
        if changed(&mut self.sent.polygon_delay, v) {
            self.push(list::POLYGON_DELAY, &[v])?;
        }
        self.jump_speed(p.jump_speed)
    }

    fn go(&mut self, op: u16, to: [u16; 2]) -> Result<(), Halt> {
        let d = crate::geometry::dist(self.at.map(f64::from), to.map(f64::from));
        self.push(op, &[to[0], to[1], 0, d.min(65535.0) as u16])?;
        self.at = to;
        Ok(())
    }

    pub fn jump(&mut self, to: [u16; 2], delay_us: f64) -> Result<(), Halt> {
        let us = whole(delay_us);
        if us != 0 && changed(&mut self.sent.jump_delay, us) {
            self.delay(list::JUMP_DELAY, us)?;
        }
        self.go(list::JUMP_TO, to)
    }

    pub fn mark(&mut self, to: [u16; 2]) -> Result<(), Halt> {
        self.go(list::MARK_TO, to)
    }

    /// Wait inside the list. One command holds at most 0.65 s, so longer waits use several.
    pub fn dwell(&mut self, us: f64) -> Result<(), Halt> {
        let mut units = (us / 10.0).max(0.0) as u64;
        while units > 0 {
            let part = units.min(65535);
            self.push(list::DELAY, &[part as u16])?;
            units -= part;
        }
        Ok(())
    }

    // ------------------------------------------------------------ jobs

    pub fn begin(&mut self, travel_speed: f64, light: bool) -> Result<(), Halt> {
        self.stop.check()?;
        let fiber_mark = !light && self.s.source == Source::Fiber;
        self.list.clear();
        self.packets = 0;
        self.executing = false;
        self.sent = Sent::default();
        self.command(now::RESET_LIST, &[])?;
        self.set_pin(self.s.light_pin, light);
        if !light {
            self.set_pin(0, true);
        }
        self.write_port()?;
        if fiber_mark {
            self.command(now::FIBER_SET_MO, &[1])?;
        }
        self.push(list::READY_MARK, &[])?;
        if fiber_mark {
            self.dwell(self.s.delay_openmo_ms * 1000.0)?;
        }
        self.push(list::WRITE_PORT, &[self.port])?;
        self.jump_speed(travel_speed)
    }

    /// Send the rest, wait until the board is done and switch the laser off.
    pub fn finish(&mut self, light: bool) -> Result<(), Halt> {
        self.push(list::END, &[])?;
        self.flush()?;
        self.execute()?;
        self.wait_while(BUSY, None)?;
        self.executing = false;
        if !light && self.s.source == Source::Fiber {
            self.command(now::FIBER_SET_MO, &[0])?;
        }
        self.set_pin(0, false);
        self.set_pin(self.s.light_pin, false);
        self.write_port()?;
        Ok(())
    }

    /// Ask the board for a sign of life, so a pulled cable is noticed while nothing is marked.
    pub fn check_link(&mut self) -> Result<(), Halt> {
        self.status()?;
        Ok(())
    }

    /// Stop at once and switch everything off. Every command is tried, even if one fails;
    /// `Ok` means that the board confirmed all of them.
    pub fn abort(&mut self) -> Result<(), Lost> {
        self.list.clear();
        self.executing = false;
        self.port = 0;
        let steps = [
            self.command(now::STOP_EXECUTE, &[]),
            self.command(now::RESET_LIST, &[]),
            self.command(now::FIBER_SET_MO, &[0]),
            self.command(now::WRITE_PORT, &[0]),
        ];
        steps.into_iter().collect::<Result<Vec<_>, _>>().map(drop)
    }

    pub fn move_axis(&mut self, position: u16, invert: bool) -> Result<(), Halt> {
        self.command(now::MOVE_AXIS_TO, &[position, u16::from(invert)])?;
        self.wait_while(AXIS, Some(Duration::from_secs(60)))
    }
}

fn words(op: u16, args: &[u16]) -> [u8; COMMAND] {
    let mut out = [0; COMMAND];
    for (o, w) in out.chunks_exact_mut(2).zip(std::iter::once(&op).chain(args)) {
        o.copy_from_slice(&w.to_le_bytes());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn low_frequencies_are_refused() {
        assert!(frequency_word(Source::Fiber, 0.3).is_err());
        assert!(frequency_word(Source::Fiber, 0.0).is_err());
        assert_eq!(frequency_word(Source::Fiber, 0.31).unwrap(), 64516);
        assert_eq!(frequency_word(Source::Fiber, 30.0).unwrap(), 667);
        assert!(frequency_word(Source::Co2, 0.15).is_err());
        assert_eq!(frequency_word(Source::Co2, 20.0).unwrap(), 500);
    }

    #[test]
    fn co2_power_cannot_overflow() {
        let pen = |frequency, power| Pen { frequency, power, ..Default::default() };
        assert!(power_word(Source::Co2, &pen(0.2, 100.0)).is_err());
        assert_eq!(power_word(Source::Co2, &pen(20.0, 50.0)).unwrap(), 500);
        assert_eq!(power_word(Source::Fiber, &pen(20.0, 100.0)).unwrap(), 4095);
    }
}
