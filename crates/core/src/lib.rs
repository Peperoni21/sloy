//! Everything the shell decides without asking Windows. All of it is unit-tested.
pub mod agents;
pub mod appearance;
pub mod calc;
pub mod codes;
pub mod config;
pub mod date;
pub mod edit;
pub mod feeds;
pub mod i18n;
pub mod ics;
pub mod layout;
pub mod mods;
pub mod quickadd;
pub mod release;
pub mod removal;
pub mod search;
pub mod spaces;
pub mod start;
pub mod stash;
pub mod store;
pub mod tasks;
pub mod toast;
pub mod tray_menu;
pub mod usage;

pub use smooth_shapes::{color, geom, rect, Rect};

/// The name shown to people throughout the interface.
pub const APP: &str = "Layers";
/// Stable identity retained for existing profiles, update assets and mod contracts.
pub const LEGACY_APP: &str = "SLOY";

pub mod charge;
pub mod media;
pub mod microphone;
