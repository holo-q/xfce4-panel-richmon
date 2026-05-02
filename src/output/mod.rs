//! Output parsing and element types
//!
//! Parses genmon-compatible XML tags and new richmon extensions.

mod elements;
mod parser;

pub use elements::*;
pub use parser::Parser;
