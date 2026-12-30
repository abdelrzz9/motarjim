#![deny(missing_docs)]
#![forbid(unsafe_code)]
#![warn(clippy::all)]

//! Source management for the Motarjim compiler.
//!
//! Provides [`LineIndex`] (with UTF-8 ↔ UTF-16 conversions), [`SourceFile`],
//! and [`SourceMap`] for managing source texts and resolving spans.

pub mod line_index;

pub use line_index::{LineCol, LineColUtf16, LineIndex};
