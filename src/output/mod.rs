//! Output parsing and element types
//!
//! Parses genmon-compatible XML tags and new richmon extensions.

mod parser;
mod elements;

pub use parser::Parser;
pub use elements::*;
