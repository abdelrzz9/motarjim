//! Source file representation backed by [`LineIndex`].

use std::path::PathBuf;

use motarjim_span::{SourceLocation, SourceSpan};

use crate::line_index::{LineCol, LineColUtf16, LineIndex};

/// Represents a source file with its path, full content, and precomputed [`LineIndex`].
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serialize", derive(serde::Serialize, serde::Deserialize))]
pub struct SourceFile {
    /// The path to this source file.
    pub path: PathBuf,
    /// The full source text.
    pub content: String,
    /// Precomputed line and UTF-16 index.
    #[cfg_attr(feature = "serialize", serde(skip, default = "empty_line_index"))]
    line_index: LineIndex,
}

#[cfg(feature = "serialize")]
fn empty_line_index() -> LineIndex {
    LineIndex::new("")
}

impl SourceFile {
    /// Creates a new source file from path and content.
    #[must_use]
    pub fn new(path: impl Into<PathBuf>, content: String) -> Self {
        let path = path.into();
        let line_index = LineIndex::new(&content);
        Self {
            path,
            content,
            line_index,
        }
    }

    /// Returns a reference to the precomputed [`LineIndex`].
    #[must_use]
    #[inline]
    pub fn line_index(&self) -> &LineIndex {
        &self.line_index
    }

    /// Returns the byte offsets of the start of each line.
    #[must_use]
    #[inline]
    pub fn line_starts(&self) -> &[usize] {
        self.line_index.line_starts()
    }

    /// Returns the 1-based [`SourceLocation`] for a given UTF-8 byte offset.
    #[must_use]
    pub fn location(&self, offset: usize) -> Option<SourceLocation> {
        if offset > self.content.len() {
            return None;
        }
        let lc = self.line_index.line_col(offset);
        Some(SourceLocation::new(lc.line + 1, lc.col + 1, offset))
    }

    /// Converts a UTF-8 byte offset to a 0-based UTF-16 [`LineColUtf16`] position.
    #[must_use]
    pub fn offset_to_utf16(&self, offset: usize) -> Option<LineColUtf16> {
        if offset > self.content.len() {
            return None;
        }
        Some(self.line_index.offset_to_utf16(offset))
    }

    /// Converts a 0-based UTF-16 [`LineColUtf16`] position to a UTF-8 byte offset.
    #[must_use]
    pub fn utf16_to_offset(&self, pos: LineColUtf16) -> Option<usize> {
        self.line_index.utf16_to_offset(pos)
    }

    /// Converts a 0-based UTF-8 [`LineCol`] to a 0-based UTF-16 [`LineColUtf16`].
    #[must_use]
    pub fn utf8_to_utf16(&self, pos: LineCol) -> LineColUtf16 {
        self.line_index.to_utf16(pos)
    }

    /// Converts a 0-based UTF-16 [`LineColUtf16`] to a 0-based UTF-8 [`LineCol`].
    #[must_use]
    pub fn utf16_to_utf8(&self, pos: LineColUtf16) -> LineCol {
        self.line_index.to_utf8(pos)
    }

    /// Returns the source text slice for a given [`SourceSpan`].
    #[must_use]
    pub fn text(&self, span: &SourceSpan) -> Option<&str> {
        if span.end.offset > self.content.len() || span.start.offset > span.end.offset {
            return None;
        }
        Some(&self.content[span.start.offset..span.end.offset])
    }

    /// Returns a formatted source snippet for a span.
    #[must_use]
    pub fn snippet(&self, span: &SourceSpan, padding: usize) -> String {
        let lines = self.context(span, padding);
        let mut result = String::new();
        for (line_num, text, _is_active) in &lines {
            result.push_str(&format!("{line_num:4} | {text}\n"));
        }
        result
    }

    /// Returns context lines around a span for diagnostic display.
    ///
    /// Each tuple is `(1_based_line_number, line_text, is_highlighted)`.
    #[must_use]
    pub fn context(&self, span: &SourceSpan, padding: usize) -> Vec<(usize, String, bool)> {
        let start_line = span
            .start
            .line
            .saturating_sub(1)
            .saturating_sub(padding as u32);
        let end_line = span
            .end
            .line
            .saturating_sub(1)
            .saturating_add(padding as u32);
        let mut lines = Vec::new();
        for line in start_line..=end_line {
            let idx = line as usize;
            if let Some(range) = self.line_index.line_range(idx) {
                let text = &self.content[range];
                let is_active = line >= span.start.line.saturating_sub(1)
                    && line <= span.end.line.saturating_sub(1);
                lines.push((
                    idx + 1,
                    text.trim_end_matches(['\r', '\n']).to_string(),
                    is_active,
                ));
            }
        }
        lines
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn source_file_location_and_utf16() {
        let sf = SourceFile::new("index.html", "<div>مرحبا</div>\n<p>🦀</p>".to_string());
        let loc = sf.location(5).unwrap();
        assert_eq!(loc.line, 1);
        assert_eq!(loc.column, 6);
        assert_eq!(sf.offset_to_utf16(15), Some(LineColUtf16::new(0, 10)));
        assert_eq!(sf.utf16_to_offset(LineColUtf16::new(0, 10)), Some(15));
    }

    #[test]
    fn source_file_snippet_and_context() {
        let sf = SourceFile::new("a.html", "line1\nline2\nline3\n".to_string());
        let start = sf.location(6).unwrap();
        let end = sf.location(11).unwrap();
        let span = SourceSpan::new(start, end);
        assert_eq!(sf.text(&span), Some("line2"));
        let ctx = sf.context(&span, 1);
        assert_eq!(ctx.len(), 3);
        assert!(!ctx[0].2);
        assert!(ctx[1].2);
        assert!(!ctx[2].2);
    }
}
