//! Machine settings. The file and its names are shared with the Python version.

use crate::document::write_safely;
use crate::entity::params;
use crate::{Error, Result, err};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Source {
    #[default]
    Fiber,
    Co2,
    Uv,
}

params!(DeviceSettings {
    machine_index: usize = 0,
    /// connect only to the board with this serial number
    serial_lock: String = String::new(),
    simulate: bool = false,

    source: Source = Source::Fiber,
    mopa: bool = false,
    /// ms the fiber oscillator needs before the first mark
    delay_openmo_ms: f64 = 8.0,

    /// mm covered by the full travel of the mirrors (calibration value)
    field_size: f64 = 110.0,
    /// mm that the lens can really mark, 0 = same as `field_size`
    lens_area: f64 = 0.0,
    /// mm that one laser line is wide on the part; filled shapes are marked half of it further inside, 0 = off
    line_width: f64 = 0.1,
    offset_x: f64 = 0.0,
    offset_y: f64 = 0.0,
    rotate: f64 = 0.0,
    scale_x: f64 = 100.0,
    scale_y: f64 = 100.0,
    flip_x: bool = false,
    flip_y: bool = false,
    swap_xy: bool = false,
    /// EZCAD .cor file
    correction_file: String = String::new(),

    light_pin: u16 = 8,
    light_speed: f64 = 4000.0,
    light_offset_x: f64 = 0.0,
    light_offset_y: f64 = 0.0,
    /// bbox | outline
    light_mode: String = "bbox".into(),

    footswitch_enabled: bool = false,
    footswitch_pin: u16 = 15,
    footswitch_active_low: bool = true,

    travel_speed: f64 = 4000.0,
    optimize_paths: bool = true,

    first_pulse_killer: u16 = 200,
    pwm_half_period: u16 = 125,
    pwm_pulse_width: u16 = 125,
    standby_param_1: u16 = 2000,
    standby_param_2: u16 = 20,
    timing_mode: u16 = 1,
    delay_mode: u16 = 1,
    laser_mode: u16 = 1,
    control_mode: u16 = 0,
    fpk2_p1: u16 = 0xFFB,
    fpk2_p2: u16 = 1,
    fpk2_p3: u16 = 409,
    fpk2_p4: u16 = 100,
    fly_res_p1: u16 = 0,
    fly_res_p2: u16 = 99,
    fly_res_p3: u16 = 1000,
    fly_res_p4: u16 = 25,

    image_real_size: bool = true,
    image_fallback_dpi: f64 = 96.0,
    image_dpi: f64 = 2000.0,
    image_keep_file_dpi: bool = true,

    rotary_enabled: bool = false,
    rotary_diameter: f64 = 50.0,
    rotary_pulses_per_rev: f64 = 3200.0,
    rotary_segment: f64 = 5.0,
    rotary_invert: bool = false,
    /// "chuck": the motor turns the part itself. "rollers": the part lies on two driven rollers.
    rotary_kind: String = "chuck".into(),
    rotary_roller_diameter: f64 = 40.0,
    /// "cylinder" for rings and pipes, "cone" for cups that are wider at one end.
    rotary_shape: String = "cylinder".into(),
    /// Cups: the diameter at the right end of the marked part (`rotary_diameter` is the left end).
    rotary_diameter2: f64 = 50.0,
    /// Cups: the distance between the two places where the diameters were measured.
    rotary_length: f64 = 80.0,
    /// Stretch the design so that it goes exactly once around the part.
    rotary_fill: bool = false,
});

impl DeviceSettings {
    pub fn rotary_cone(&self) -> bool {
        self.rotary_shape == "cone"
    }

    /// The diameter that counts for the turn: of a cup, the middle between its two ends.
    pub fn rotary_mean_diameter(&self) -> f64 {
        if self.rotary_cone() { (self.rotary_diameter + self.rotary_diameter2) / 2.0 } else { self.rotary_diameter }
    }

    /// Motor pulses that move the surface of the part by one millimetre.
    pub fn rotary_pulses_per_mm(&self) -> f64 {
        let turned = if self.rotary_kind == "rollers" { self.rotary_roller_diameter } else { self.rotary_mean_diameter() };
        if turned > 0.0 { self.rotary_pulses_per_rev / (std::f64::consts::PI * turned) } else { 0.0 }
    }

    /// The position of the motor after the part has turned by this angle.
    pub fn rotary_pulses_for(&self, degrees: f64) -> f64 {
        self.rotary_pulses_per_mm() * std::f64::consts::PI * self.rotary_mean_diameter() * degrees / 360.0
    }
}

static OTHER_DIR: std::sync::RwLock<Option<PathBuf>> = std::sync::RwLock::new(None);

/// Keep the settings in another folder from now on. The tests use it, so they never touch the real settings.
pub fn set_config_dir(dir: PathBuf) {
    *OTHER_DIR.write().unwrap_or_else(std::sync::PoisonError::into_inner) = Some(dir);
}

pub fn config_dir() -> PathBuf {
    if let Some(dir) = OTHER_DIR.read().unwrap_or_else(std::sync::PoisonError::into_inner).clone() {
        return dir;
    }
    static DIR: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();
    DIR.get_or_init(|| {
        let env = |k: &str| std::env::var_os(k).map(PathBuf::from);
        let home = || env("HOME").unwrap_or_default();
        let (base, lower) = if cfg!(windows) {
            (env("APPDATA").unwrap_or_default(), false)
        } else if cfg!(target_os = "macos") {
            (home().join("Library/Application Support"), false)
        } else {
            (env("XDG_CONFIG_HOME").unwrap_or_else(|| home().join(".config")), true)
        };
        let (new, old) = if lower { ("laserdesk", "galvoforge") } else { ("LaserDesk", "GalvoForge") };
        take_over(&base.join(old), base.join(new))
    })
    .clone()
}

/// LaserDesk was called GalvoForge before, and kept its settings under that name. On the first start the
/// old folder is copied to the new name. It is copied and not moved, so LaserDesk 0.23 keeps working.
/// When the copy fails the old folder stays in use: starting with empty machine settings would be worse.
pub fn take_over(old: &Path, new: PathBuf) -> PathBuf {
    if new.exists() || !old.is_dir() {
        return new;
    }
    let part = new.with_extension("copying");
    let _ = std::fs::remove_dir_all(&part);
    if copy_all(old, &part).and_then(|()| std::fs::rename(&part, &new)).is_ok() {
        return new;
    }
    let _ = std::fs::remove_dir_all(&part);
    old.to_path_buf()
}

fn copy_all(from: &Path, to: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(to)?;
    for entry in std::fs::read_dir(from)? {
        let entry = entry?;
        let target = to.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            copy_all(&entry.path(), &target)?;
        } else {
            std::fs::copy(entry.path(), target)?;
        }
    }
    Ok(())
}

impl DeviceSettings {
    pub fn pictures(&self) -> crate::raster::PictureOptions {
        crate::raster::PictureOptions {
            real_size: self.image_real_size,
            fallback_dpi: self.image_fallback_dpi,
            marking_dpi: self.image_dpi,
            keep_file_dpi: self.image_keep_file_dpi,
        }
    }

    pub fn galvo_per_mm(&self) -> f64 {
        65535.0 / self.field_size
    }

    /// Side of the square that may be marked, in mm.
    pub fn markable(&self) -> f64 {
        if self.lens_area > 0.0 {
            self.lens_area
        } else {
            self.field_size
        }
    }

    pub fn check(&self) -> Result<()> {
        if !(self.field_size.is_finite() && self.field_size >= 1.0) {
            return err("The field size in the machine settings must be at least 1 mm");
        }
        if self.scale_x <= 0.0 || self.scale_y <= 0.0 {
            return err("The scale in the machine settings must be above zero");
        }
        if self.light_pin > 15 || self.footswitch_pin > 15 {
            return err("Port numbers in the machine settings go from 0 to 15");
        }
        Ok(())
    }

    fn file() -> PathBuf {
        config_dir().join("device.json")
    }

    /// No file gives the defaults. A damaged file is an error: starting quietly with the
    /// wrong field size would mark everything at the wrong size.
    pub fn load() -> Result<Self> {
        let path = Self::file();
        let text = match std::fs::read_to_string(&path) {
            Ok(t) => t,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Self::default()),
            Err(e) => return err(format!("{} could not be read: {e}", path.display())),
        };
        let s: Self = serde_json::from_str(&text)
            .map_err(|e| Error(format!("The machine settings in {} are damaged: {e}", path.display())))?;
        s.check()?;
        Ok(s)
    }

    pub fn save(&self) -> Result<()> {
        self.check()?;
        std::fs::create_dir_all(config_dir())
            .map_err(|e| Error(format!("The settings folder could not be created: {e}")))?;
        let text = serde_json::to_string_pretty(self).map_err(|e| Error(e.to_string()))?;
        write_safely(&Self::file(), &text)
    }
}

#[cfg(test)]
mod name_tests {
    use super::take_over;

    #[test]
    fn settings_from_before_the_new_name_are_copied_once() {
        let base = std::env::temp_dir().join(format!("laserdesk-name-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let (old, new) = (base.join("GalvoForge"), base.join("LaserDesk"));
        // nothing from before: the new folder is used, and not made here
        assert_eq!(take_over(&old, new.clone()), new);
        assert!(!new.exists());
        std::fs::create_dir_all(old.join("templates")).unwrap();
        std::fs::write(old.join("device.json"), b"{\"field_size\": 175.0}").unwrap();
        std::fs::write(old.join("templates").join("tag.gfm"), b"tag").unwrap();
        assert_eq!(take_over(&old, new.clone()), new);
        assert_eq!(std::fs::read(new.join("device.json")).unwrap(), b"{\"field_size\": 175.0}");
        assert_eq!(std::fs::read(new.join("templates").join("tag.gfm")).unwrap(), b"tag");
        assert!(old.join("device.json").exists(), "the old version keeps its settings");
        // later changes in the new folder are never overwritten
        std::fs::write(new.join("device.json"), b"{}").unwrap();
        assert_eq!(take_over(&old, new.clone()), new);
        assert_eq!(std::fs::read(new.join("device.json")).unwrap(), b"{}");
        let _ = std::fs::remove_dir_all(&base);
    }
}
