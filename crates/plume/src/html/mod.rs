//! WHATWG HTML parsing: tokenizer (§13.2.5) and tree construction (§13.2.6).
pub mod entities;
pub mod encoding;
pub mod svg_names;
pub mod tokenizer;
pub mod tree;
pub mod serialize;
pub mod xml;

pub use tree::{parse, parse_fragment, Parser, Step};
