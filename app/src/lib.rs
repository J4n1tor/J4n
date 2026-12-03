//! The J4n desktop app as a library: the binary (`main.rs`) parses its arguments and opens the window; everything else is here,
//! so the parts and models a screen step has not used yet are still part of the crate's surface.

pub mod fonts;
pub mod icons;
pub mod model;
pub mod parts;
pub mod private;
pub mod remember;
pub mod screens;
pub mod shell;
pub mod source;
pub mod theme;

use std::time::{SystemTime, UNIX_EPOCH};

/// Milliseconds since the epoch, as the wire's `*_ms` fields count.
pub fn now_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}
