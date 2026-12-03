//! HTML-to-block rendering model (headless, UI-free).

pub mod blocks;
pub mod html_to_blocks;

pub use blocks::{Block, RenderedDocument, TableCell, TableRow, TextSpan};
pub use html_to_blocks::html_to_blocks;
