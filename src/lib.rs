//! Filesystem inventory and reversible local changes. No harness processes are run.
#![forbid(unsafe_code)]

pub mod access;
pub mod history;
pub mod model;
pub mod scan;
mod settings;
pub mod usage;

pub use model::*;
pub use scan::{Locations, scan};

pub const APP_NAME: &str = "Loadout";
