#![deny(missing_docs)]
#![forbid(unsafe_code)]
#![warn(clippy::all)]

//! Source management for the Motarjim compiler.
//!
//! Provides [`LineIndex`] (with UTF-8 ↔ UTF-16 conversions), [`SourceFile`],
//! and [`SourceMap`] for managing source texts and resolving spans.

pub mod line_index;
pub mod source_file;
pub mod source_map;

pub use line_index::{LineCol, LineColUtf16, LineIndex};
pub use source_file::SourceFile;
pub use source_map::{FileId, SourceMap};
