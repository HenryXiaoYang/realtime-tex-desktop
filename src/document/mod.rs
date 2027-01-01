// The document model, apart from any UI: what rtex has typeset where, the blocks that edit as
// source, the outline, and the map between typeset glyphs and source characters.
pub mod academic;
mod blocks;
pub mod caret;
pub mod classes;
mod columns;
pub mod command;
pub mod element;
pub mod file_refs;
pub mod find;
pub mod format;
pub mod front;
#[cfg(test)]
mod fuzz;
pub mod glyphmap;
pub mod html;
pub mod insert;
mod main_file;
pub mod math;
mod outline;
pub mod page_object;
pub mod pagelayout;
pub mod preamble;
mod preview;
pub mod refer;
pub mod review;
pub mod scan;
pub mod search;
pub mod spell;
pub mod styles;
pub mod table;
pub mod table_lines;
pub mod tikz;
pub mod whose;
mod wrapped;

pub use blocks::*;
pub use main_file::*;
pub use outline::*;
pub use preview::*;
