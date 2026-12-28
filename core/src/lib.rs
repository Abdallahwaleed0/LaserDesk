//! LaserDesk engine: drawing model, text, hatching and laser control.
//! It has no user interface, so everything here can be tested without a window or a laser.

pub mod backup;
pub mod barcode;
pub mod cad;
pub mod calibration;
pub mod camera;
pub mod document;
pub mod drafting;
pub mod entity;
pub mod ezd;
pub mod geometry;
pub mod hatch;
pub mod history;
pub mod import;
pub mod inbox;
pub mod jig;
pub mod laser;
pub mod pens;
pub mod presets;
pub mod raster;
pub mod session;
pub mod sharp;
pub mod strokefont;
pub mod templates;
pub mod trace;
pub mod text;
pub mod union;
pub mod variable;

/// Every user-facing failure carries a sentence that can be shown as it is.
#[derive(Debug, Clone, PartialEq, thiserror::Error)]
#[error("{0}")]
pub struct Error(pub String);

pub type Result<T, E = Error> = std::result::Result<T, E>;

pub(crate) fn err<T>(msg: impl Into<String>) -> Result<T> {
    Err(Error(msg.into()))
}
