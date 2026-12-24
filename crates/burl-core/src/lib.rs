//! Pure request, skill and risk rules. No I/O.
pub mod catalog;
#[cfg(test)]
mod fixtures;
mod input;
pub use input::{InputMode, Programs};

pub const FOLD_AFTER: usize = 200;
pub const SKILL_FILES: &[&str] = include!(concat!(env!("OUT_DIR"), "/catalog.rs"));
pub mod answers;
pub mod model;
pub mod release;
pub mod risk;
pub mod taste;
pub mod template;
pub mod written;
