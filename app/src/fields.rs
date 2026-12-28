//! Which box on the screen changes which value. One table serves for showing and for changing.

use laserdesk_core::document::Document;
use laserdesk_core::entity::{Entity, Kind};
use laserdesk_core::inbox::InboxSettings;
use laserdesk_core::jig::Jig;
use laserdesk_core::laser::settings::DeviceSettings;
use laserdesk_core::pens::Pen;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Num {
    // place of the selection
    X, Y, W, H, Turn,
    // object
    Corner, ArcStart, ArcSweep, Sides, StarDepth, Pitch, Inner,
    TextHeight, LetterGap, LineGap, TextWidth, Slant, RingRadius, RingAngle,
    Module, BarHeight, Quiet, Shrink, LabelHeight,
    PictureWidth, Dpi, Threshold, Brightness, Contrast, Gamma, GreyLeast,
    HatchAngle, HatchGap, HatchEdge, HatchEnds, HatchTurn, HatchLoops,
    // pen
    Speed, Power, Frequency, Pulse, Passes, OnDelay, OffDelay, EndDelay, CornerDelay, JumpSpeed, JumpMin, JumpMax, JumpLimit, DotTime, WobbleSize, WobbleStep,
    // machine
    Field, Lens, OffsetX, OffsetY, Rotate, ScaleX, ScaleY, Travel, LightSpeed, LightPin, LightX, LightY, FootPin, OpenMo,
    RotaryDiameter, RotaryPulses, RotaryStep, RotaryRoller, RotaryDiameter2, RotaryLength,
    // project and job
    Count, SerialStart, SerialStep, SerialWidth, Copies, Pause,
    // CAD tools
    OffsetBy, RoundBy, Columns, Rows, StepX, StepY, Grid,
    // jig
    JigCols, JigRows, JigPitchX, JigPitchY, JigX, JigY, JigW, JigH,
    // lens calibration
    CalLens, CalSize, CalX, CalY,
    // inbox
    InboxEvery, InboxGap, InboxAngle,
    // more of the fill, the pens and the machine
    HatchStart, LineWidth, PenNo, BoardNo, PicFallbackDpi, PicDpi,
    Fpk, PwmHalf, PwmWidth, Standby1, Standby2, TimingMode, DelayMode, LaserMode, ControlMode,
    Fpk2a, Fpk2b, Fpk2c, Fpk2d, Fly1, Fly2, Fly3, Fly4,
    // material test grid
    GridPowerFrom, GridPowerTo, GridCols, GridSpeedFrom, GridSpeedTo, GridRows, GridFreq, GridPulse,
    PartWidth, PartHeight,
    GridCell, GridGap, GridLine, GridAngle, GridFirst, GridLabelPen, GridLabelHeight,
}

/// Which of the up to four fills of an object the boxes show.
pub static FILL: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

pub fn fill() -> usize {
    FILL.load(std::sync::atomic::Ordering::Relaxed)
}

pub enum NumRef<'a> {
    F(&'a mut f64),
    U(&'a mut u32),
    W(&'a mut u16),
    I(&'a mut i64),
}

impl NumRef<'_> {
    pub fn get(&self) -> f64 {
        match self {
            Self::F(v) => **v,
            Self::U(v) => f64::from(**v),
            Self::W(v) => f64::from(**v),
            Self::I(v) => **v as f64,
        }
    }

    pub fn set(self, x: f64) {
        match self {
            Self::F(v) => *v = x,
            Self::U(v) => *v = x as u32,
            Self::W(v) => *v = x as u16,
            Self::I(v) => *v = x as i64,
        }
    }

    pub fn whole(&self) -> bool {
        !matches!(self, Self::F(_))
    }
}

/// How much one press on the small arrows of a number box changes it.
pub fn step(n: Num) -> f64 {
    use Num::*;
    match n {
        HatchGap | HatchEdge | HatchStart | HatchEnds | WobbleStep | Shrink | LineWidth => 0.01,
        Module | StarDepth | WobbleSize => 0.05,
        LetterGap | LineGap | Corner | Pitch | Inner | Gamma | Brightness | Contrast | DotTime | OffsetBy | RoundBy | ScaleX | ScaleY => 0.1,
        TextHeight | LabelHeight | BarHeight | Grid => 0.5,
        TextWidth | RingAngle | HatchAngle | ArcStart | ArcSweep | HatchTurn => 5.0,
        OnDelay | OffDelay | EndDelay | CornerDelay | JumpMin | JumpMax | Threshold => 10.0,
        Speed | Dpi | PicDpi | PicFallbackDpi | GridSpeedFrom | GridSpeedTo => 50.0,
        JumpSpeed | Travel | LightSpeed => 100.0,
        _ => 1.0,
    }
}

/// Lowest and highest value that makes sense. Anything else is shown in red and not used.
pub fn range(n: Num) -> (f64, f64) {
    use Num::*;
    match n {
        W | H | TextHeight | Module | BarHeight | PictureWidth | LabelHeight | Pitch => (0.01, 2000.0),
        HatchGap => (0.001, 100.0),
        Corner | Inner | RingRadius | HatchEdge | HatchEnds | Shrink | Lens => (0.0, 2000.0),
        Sides => (3.0, 200.0),
        StarDepth => (0.0, 0.99),
        TextWidth | ScaleX | ScaleY => (1.0, 1000.0),
        Slant => (-60.0, 60.0),
        Quiet => (0.0, 50.0),
        Dpi => (20.0, 12000.0),
        Threshold => (0.0, 255.0),
        Brightness | Contrast | Gamma => (0.05, 10.0),
        HatchLoops | Passes => (1.0, 1000.0),
        Speed | JumpSpeed | Travel | LightSpeed => (0.1, 100_000.0),
        Power | GreyLeast => (0.0, 100.0),
        Frequency => (0.31, 5000.0),
        Pulse | EndDelay | OffDelay | CornerDelay | JumpMin | JumpMax => (0.0, 100_000.0),
        JumpLimit => (0.0, 1000.0),
        OnDelay => (-100_000.0, 100_000.0),
        DotTime | OpenMo => (0.0, 60_000.0),
        WobbleSize | WobbleStep => (0.001, 100.0),
        LineWidth => (0.0, 1.0),
        Field | PartWidth | PartHeight => (1.0, 2000.0),
        LightPin | FootPin => (0.0, 15.0),
        RotaryDiameter | RotaryStep | RotaryRoller | RotaryDiameter2 | RotaryLength => (0.1, 5000.0),
        RotaryPulses => (1.0, 1e7),
        Count | SerialStart => (0.0, 1e12),
        SerialWidth => (0.0, 30.0),
        Copies => (1.0, 1e6),
        Pause => (0.0, 3600.0),
        OffsetBy | RoundBy | Grid => (0.001, 1000.0),
        Columns | Rows | JigCols | JigRows => (1.0, 100.0),
        JigPitchX | JigPitchY | JigW | JigH => (0.1, 1000.0),
        CalLens => (10.0, 2000.0),
        CalSize => (5.0, 1500.0),
        CalX | CalY => (0.1, 3000.0),
        InboxEvery => (2.0, 3600.0),
        InboxGap => (0.001, 100.0),
        HatchStart => (0.0, 2000.0),
        PenNo | GridLabelPen | GridFirst => (0.0, 255.0),
        BoardNo => (0.0, 15.0),
        PicFallbackDpi => (1.0, 5000.0),
        PicDpi => (25.0, 5080.0),
        Fpk | PwmHalf | PwmWidth | Standby1 | Standby2 | TimingMode | DelayMode | LaserMode | ControlMode
        | Fpk2a | Fpk2b | Fpk2c | Fpk2d | Fly1 | Fly2 | Fly3 | Fly4 => (0.0, 65535.0),
        GridPowerFrom | GridPowerTo => (0.0, 100.0),
        GridSpeedFrom | GridSpeedTo => (0.1, 100_000.0),
        GridCols | GridRows => (1.0, 16.0),
        GridFreq => (0.31, 5000.0),
        GridPulse => (0.0, 100_000.0),
        GridCell | GridLabelHeight => (0.2, 200.0),
        GridGap => (0.0, 200.0),
        GridLine => (0.001, 100.0),
        _ => (-1e6, 1e6),
    }
}

pub fn entity(e: &mut Entity, n: Num) -> Option<NumRef<'_>> {
    use NumRef::{F, U};
    if matches!(n, Num::HatchAngle | Num::HatchGap | Num::HatchEdge | Num::HatchEnds | Num::HatchStart | Num::HatchTurn | Num::HatchLoops) {
        if !e.can_hatch() {
            return None;
        }
        let h = e.hatch.sets.get_mut(fill())?;
        return Some(match n {
            Num::HatchStart => F(&mut h.start_offset),
            Num::HatchAngle => F(&mut h.angle),
            Num::HatchGap => F(&mut h.spacing),
            Num::HatchEdge => F(&mut h.edge_offset),
            Num::HatchEnds => F(&mut h.end_offset),
            Num::HatchTurn => F(&mut h.auto_rotate),
            _ => U(&mut h.loops),
        });
    }
    Some(match (&mut e.kind, n) {
        (Kind::Rect(r), Num::Corner) => F(&mut r.corner_radius),
        (Kind::Ellipse(r), Num::ArcStart) => F(&mut r.start),
        (Kind::Ellipse(r), Num::ArcSweep) => F(&mut r.sweep),
        (Kind::Polygon(p), Num::Sides) => U(&mut p.sides),
        (Kind::Polygon(p), Num::StarDepth) => F(&mut p.star_ratio),
        (Kind::Spiral(p), Num::Pitch) => F(&mut p.pitch),
        (Kind::Spiral(p), Num::Inner) => F(&mut p.r_inner),
        (Kind::Text(t), Num::TextHeight) => F(&mut t.height),
        (Kind::Text(t), Num::LetterGap) => F(&mut t.char_spacing),
        (Kind::Text(t), Num::LineGap) => F(&mut t.line_spacing),
        (Kind::Text(t), Num::TextWidth) => F(&mut t.width_ratio),
        (Kind::Text(t), Num::Slant) => F(&mut t.italic),
        (Kind::Text(t), Num::RingRadius) => F(&mut t.arc_radius),
        (Kind::Text(t), Num::RingAngle) => F(&mut t.arc_angle),
        (Kind::Barcode(b), Num::Module) => F(&mut b.module),
        (Kind::Barcode(b), Num::BarHeight) => F(&mut b.bar_height),
        (Kind::Barcode(b), Num::Quiet) => U(&mut b.quiet_zone),
        (Kind::Barcode(b), Num::Shrink) => F(&mut b.module_shrink),
        (Kind::Barcode(b), Num::LabelHeight) => F(&mut b.text_height),
        (Kind::Image(i), Num::PictureWidth) => F(&mut i.width_mm),
        (Kind::Image(i), Num::Dpi) => F(&mut i.dpi),
        (Kind::Image(i), Num::Threshold) => F(&mut i.threshold),
        (Kind::Image(i), Num::GreyLeast) => F(&mut i.grey_min_power),
        (Kind::Image(i), Num::Brightness) => F(&mut i.brightness),
        (Kind::Image(i), Num::Contrast) => F(&mut i.contrast),
        (Kind::Image(i), Num::Gamma) => F(&mut i.gamma),
        _ => return None,
    })
}

pub fn pen(p: &mut Pen, n: Num) -> Option<NumRef<'_>> {
    use NumRef::{F, U};
    Some(match n {
        Num::Speed => F(&mut p.speed),
        Num::Power => F(&mut p.power),
        Num::Frequency => F(&mut p.frequency),
        Num::Pulse => F(&mut p.pulse_width),
        Num::Passes => U(&mut p.loop_count),
        Num::OnDelay => F(&mut p.laser_on_delay),
        Num::OffDelay => F(&mut p.laser_off_delay),
        Num::EndDelay => F(&mut p.end_delay),
        Num::CornerDelay => F(&mut p.polygon_delay),
        Num::JumpSpeed => F(&mut p.jump_speed),
        Num::JumpMin => F(&mut p.jump_delay_min),
        Num::JumpMax => F(&mut p.jump_delay_max),
        Num::JumpLimit => F(&mut p.jump_distance_limit),
        Num::DotTime => F(&mut p.point_time),
        Num::WobbleSize => F(&mut p.wobble_diameter),
        Num::WobbleStep => F(&mut p.wobble_spacing),
        _ => return None,
    })
}

pub fn machine(s: &mut DeviceSettings, n: Num) -> Option<NumRef<'_>> {
    use NumRef::{F, W};
    Some(match n {
        Num::Field => F(&mut s.field_size),
        Num::Lens => F(&mut s.lens_area),
        Num::LineWidth => F(&mut s.line_width),
        Num::OffsetX => F(&mut s.offset_x),
        Num::OffsetY => F(&mut s.offset_y),
        Num::Rotate => F(&mut s.rotate),
        Num::ScaleX => F(&mut s.scale_x),
        Num::ScaleY => F(&mut s.scale_y),
        Num::Travel => F(&mut s.travel_speed),
        Num::LightSpeed => F(&mut s.light_speed),
        Num::LightPin => W(&mut s.light_pin),
        Num::LightX => F(&mut s.light_offset_x),
        Num::LightY => F(&mut s.light_offset_y),
        Num::FootPin => W(&mut s.footswitch_pin),
        Num::OpenMo => F(&mut s.delay_openmo_ms),
        Num::RotaryDiameter => F(&mut s.rotary_diameter),
        Num::RotaryPulses => F(&mut s.rotary_pulses_per_rev),
        Num::RotaryStep => F(&mut s.rotary_segment),
        Num::RotaryRoller => F(&mut s.rotary_roller_diameter),
        Num::RotaryDiameter2 => F(&mut s.rotary_diameter2),
        Num::RotaryLength => F(&mut s.rotary_length),
        Num::PicFallbackDpi => F(&mut s.image_fallback_dpi),
        Num::PicDpi => F(&mut s.image_dpi),
        Num::Fpk => W(&mut s.first_pulse_killer),
        Num::PwmHalf => W(&mut s.pwm_half_period),
        Num::PwmWidth => W(&mut s.pwm_pulse_width),
        Num::Standby1 => W(&mut s.standby_param_1),
        Num::Standby2 => W(&mut s.standby_param_2),
        Num::TimingMode => W(&mut s.timing_mode),
        Num::DelayMode => W(&mut s.delay_mode),
        Num::LaserMode => W(&mut s.laser_mode),
        Num::ControlMode => W(&mut s.control_mode),
        Num::Fpk2a => W(&mut s.fpk2_p1),
        Num::Fpk2b => W(&mut s.fpk2_p2),
        Num::Fpk2c => W(&mut s.fpk2_p3),
        Num::Fpk2d => W(&mut s.fpk2_p4),
        Num::Fly1 => W(&mut s.fly_res_p1),
        Num::Fly2 => W(&mut s.fly_res_p2),
        Num::Fly3 => W(&mut s.fly_res_p3),
        Num::Fly4 => W(&mut s.fly_res_p4),
        _ => return None,
    })
}

pub fn jig(j: &mut Jig, n: Num) -> Option<NumRef<'_>> {
    use NumRef::{F, U};
    Some(match n {
        Num::JigCols => U(&mut j.cols),
        Num::JigRows => U(&mut j.rows),
        Num::JigPitchX => F(&mut j.pitch_x),
        Num::JigPitchY => F(&mut j.pitch_y),
        Num::JigX => F(&mut j.offset_x),
        Num::JigY => F(&mut j.offset_y),
        Num::JigW => F(&mut j.slot_w),
        Num::JigH => F(&mut j.slot_h),
        _ => return None,
    })
}

pub fn inbox(s: &mut InboxSettings, n: Num) -> Option<NumRef<'_>> {
    use NumRef::F;
    Some(match n {
        Num::InboxEvery => F(&mut s.interval_s),
        Num::InboxGap => F(&mut s.hatch_spacing),
        Num::InboxAngle => F(&mut s.hatch_angle),
        _ => return None,
    })
}

pub fn inbox_flag(s: &mut InboxSettings, f: Flag) -> Option<&mut bool> {
    Some(match f {
        Flag::InboxOn => &mut s.enabled,
        Flag::Subfolders => &mut s.watch_subfolders,
        Flag::OldFiles => &mut s.watch_existing,
        Flag::AutoOpen => &mut s.auto_open,
        Flag::AutoFill => &mut s.auto_hatch,
        Flag::Report => &mut s.report_marked,
        Flag::CheckSite => &mut s.verify_tls,
        _ => return None,
    })
}

pub fn inbox_text(s: &mut InboxSettings, t: Txt) -> Option<&mut String> {
    Some(match t {
        Txt::Site => &mut s.base_url,
        Txt::LoginPage => &mut s.login_url,
        Txt::ListPage => &mut s.list_url,
        Txt::User => &mut s.username,
        Txt::UserBox => &mut s.user_field,
        Txt::PassBox => &mut s.pass_field,
        Txt::Links => &mut s.link_pattern,
        Txt::Folder => &mut s.watch_folder,
        Txt::Types => &mut s.watch_types,
        Txt::ThisPc => &mut s.machine_name,
        Txt::Frame => &mut s.template_path,
        Txt::Templates => &mut s.templates_dir,
        _ => return None,
    })
}

pub fn project(d: &mut Document, n: Num) -> Option<NumRef<'_>> {
    use NumRef::I;
    Some(match n {
        Num::SerialStart => I(&mut d.serial_defaults.start),
        Num::SerialStep => I(&mut d.serial_defaults.step),
        Num::SerialWidth => I(&mut d.serial_defaults.width),
        _ => return None,
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Flag {
    // object
    Fill, Outline, OutlineFirst, Cross, AsOne, RingBottom, CodeInvert, CodeLabel, PictureInvert, PictureBothWays, Marked,
    // pen
    PenOn, Wobble,
    // machine
    Simulate, Mopa, FlipX, FlipY, SwapXy, FootLow, Rotary, RotaryInvert, RotaryFill, Optimize,
    // job
    Continuous, SelectedOnly, Footswitch, KeepShape,
    // CAD tools
    CountOn, Snap, GridSnap,
    // jig
    JigShow, JigByColumns,
    // inbox
    InboxOn, Subfolders, OldFiles, MoveMarked, AutoOpen, KeepPlace, AutoFill, Report, CheckSite,
    // more
    SetOn, Locked, Hidden, PicRealSize, PicKeepDpi, GridLabels, ShowGrid, ShowFill, Guides,
    // the program itself
    Sound, Arabic,
}

pub fn entity_flag(e: &mut Entity, f: Flag) -> Option<&mut bool> {
    let fill = e.can_hatch();
    Some(match (&mut e.kind, f) {
        (_, Flag::Marked) => &mut e.mark_enabled,
        (_, Flag::Fill) if fill => &mut e.hatch.enabled,
        (_, Flag::Outline) if fill => &mut e.hatch.mark_outline,
        (_, Flag::OutlineFirst) if fill => &mut e.hatch.outline_first,
        (_, Flag::Cross) if fill => &mut e.hatch.sets.get_mut(self::fill())?.cross,
        (_, Flag::SetOn) if fill => &mut e.hatch.sets.get_mut(self::fill())?.enabled,
        (_, Flag::Locked) => &mut e.locked,
        (Kind::Group(g), Flag::AsOne) => &mut g.hatch_as_one,
        (Kind::Text(t), Flag::RingBottom) => &mut t.arc_bottom,
        (Kind::Barcode(b), Flag::CodeInvert) => &mut b.invert,
        (Kind::Barcode(b), Flag::CodeLabel) => &mut b.human_readable,
        (Kind::Image(i), Flag::PictureInvert) => &mut i.invert,
        (Kind::Image(i), Flag::PictureBothWays) => &mut i.bidirectional,
        _ => return None,
    })
}

pub fn machine_flag(s: &mut DeviceSettings, f: Flag) -> Option<&mut bool> {
    Some(match f {
        Flag::Simulate => &mut s.simulate,
        Flag::Mopa => &mut s.mopa,
        Flag::FlipX => &mut s.flip_x,
        Flag::FlipY => &mut s.flip_y,
        Flag::SwapXy => &mut s.swap_xy,
        Flag::FootLow => &mut s.footswitch_active_low,
        Flag::Rotary => &mut s.rotary_enabled,
        Flag::RotaryInvert => &mut s.rotary_invert,
        Flag::RotaryFill => &mut s.rotary_fill,
        Flag::Optimize => &mut s.optimize_paths,
        Flag::PicRealSize => &mut s.image_real_size,
        Flag::PicKeepDpi => &mut s.image_keep_file_dpi,
        _ => return None,
    })
}

pub fn pen_flag(p: &mut Pen, f: Flag) -> Option<&mut bool> {
    match f {
        Flag::PenOn => Some(&mut p.enabled),
        Flag::Wobble => Some(&mut p.wobble),
        _ => None,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Txt {
    Name,
    CodeData,
    PenName,
    SerialLock,
    LensFile,
    TemplateName, JigName,
    PresetName, PresetMaterial, Search, Command, History,
    Site, LoginPage, ListPage, User, UserBox, PassBox, Links, Secret, Folder, Types, ThisPc, Frame, Templates,
}

pub fn entity_text(e: &mut Entity, t: Txt) -> Option<&mut String> {
    match (t, &mut e.kind) {
        (Txt::Name, _) => Some(&mut e.name),
        (Txt::CodeData, Kind::Barcode(b)) => Some(&mut b.data),
        _ => None,
    }
}

/// "12.50" is shown as "12.5".
pub fn show(v: f64) -> String {
    let s = format!("{v:.3}");
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s == "-0" { "0".into() } else { s.into() }
}

/// Reads "12.5" and "12,5", and Arabic digits.
pub fn read(s: &str) -> Option<f64> {
    let plain: String = s.trim().chars().map(|c| match c {
        ',' | '٫' => '.',
        '٠'..='٩' => char::from(b'0' + (c as u32 - '٠' as u32) as u8),
        '۰'..='۹' => char::from(b'0' + (c as u32 - '۰' as u32) as u8),
        '−' => '-',
        c => c,
    }).collect();
    plain.parse().ok().filter(|v: &f64| v.is_finite())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers() {
        assert_eq!(read(" 12,5 "), Some(12.5));
        assert_eq!(read("١٢٫٥"), Some(12.5));
        assert_eq!(read("abc"), None);
        assert_eq!(read("inf"), None);
        assert_eq!((show(12.5), show(100.0), show(-0.0001)), ("12.5".into(), "100".into(), "0".into()));
    }
}
