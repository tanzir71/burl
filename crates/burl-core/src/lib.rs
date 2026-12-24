//! Pure request, skill and risk rules. No I/O.
mod input;
pub use input::{InputMode, Programs};

pub const FOLD_AFTER: usize = 200;
pub const SKILL_FILES: &[&str] = include!(concat!(env!("OUT_DIR"), "/catalog.rs"));
