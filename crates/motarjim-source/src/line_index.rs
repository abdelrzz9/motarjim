//! Fast line/column index with exact UTF-8 ↔ UTF-16 position conversion.
//!
//! Designed for both compiler diagnostics (UTF-8 byte offsets and 1-based
//! line/column coordinates) and Language Server Protocol (LSP) consumers
//! (0-based line and UTF-16 code unit columns).
//!
//! ASCII-only lines take an O(1) zero-allocation fast path; non-ASCII lines
//! store a compact list of wide characters to convert between UTF-8 byte
//! columns and UTF-16 code units accurately, including astral-plane surrogate
//! pairs.

use std::collections::HashMap;
use std::ops::Range;

/// Zero-based `(line, col)` coordinate where `col` is a UTF-8 byte offset
/// from the start of the line.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
#[cfg_attr(feature = "serialize", derive(serde::Serialize, serde::Deserialize))]
pub struct LineCol {
    /// Zero-based line index.
    pub line: u32,
    /// Zero-based UTF-8 byte column within the line.
    pub col: u32,
}

impl LineCol {
    /// Creates a new UTF-8 [`LineCol`].
    #[must_use]
    pub const fn new(line: u32, col: u32) -> Self {
        Self { line, col }
    }
}

/// Zero-based `(line, col)` coordinate where `col` is measured in UTF-16 code
/// units (as required by the Language Server Protocol and JavaScript/WASM).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
#[cfg_attr(feature = "serialize", derive(serde::Serialize, serde::Deserialize))]
pub struct LineColUtf16 {
    /// Zero-based line index.
    pub line: u32,
    /// Zero-based UTF-16 code unit column within the line.
    pub col: u32,
}

impl LineColUtf16 {
    /// Creates a new UTF-16 [`LineColUtf16`].
    #[must_use]
    pub const fn new(line: u32, col: u32) -> Self {
        Self { line, col }
    }
}

/// A non-ASCII character recorded within a single line.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct WideChar {
    /// Start byte offset relative to the start of the line.
    start: u32,
    /// End byte offset relative to the start of the line.
    end: u32,
}

impl WideChar {
    /// Number of UTF-8 bytes occupied by this character.
    #[inline]
    const fn utf8_len(self) -> u32 {
        self.end - self.start
    }

    /// Number of UTF-16 code units occupied by this character.
    ///
    /// - 2-byte or 3-byte UTF-8 (BMP) → 1 UTF-16 code unit.
    /// - 4-byte UTF-8 (astral plane, e.g. emoji) → 2 UTF-16 code units (surrogate pair).
    #[inline]
    const fn utf16_len(self) -> u32 {
        if self.utf8_len() == 4 {
            2
        } else {
            1
        }
    }
}

/// Precomputed index of line start offsets and non-ASCII character spans for
/// fast offset ↔ line/column and UTF-8 ↔ UTF-16 conversions.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LineIndex {
    /// Byte offset of the start of each line. Always contains at least `[0]`.
    newlines: Vec<usize>,
    /// Total byte length of the indexed text.
    len: usize,
    /// Map from 0-based line number to wide (non-ASCII) characters on that line.
    /// Pure-ASCII lines are omitted so common source files allocate almost nothing.
    utf16_lines: HashMap<u32, Vec<WideChar>>,
}

impl LineIndex {
    /// Builds a [`LineIndex`] for the given source text in a single linear pass.
    #[must_use]
    pub fn new(text: &str) -> Self {
        let mut newlines = vec![0usize];
        let mut utf16_lines: HashMap<u32, Vec<WideChar>> = HashMap::new();

        let mut line: u32 = 0;
        let mut line_start: usize = 0;
        let mut wide_chars: Vec<WideChar> = Vec::new();

        for (idx, ch) in text.char_indices() {
            if ch == '\n' {
                if !wide_chars.is_empty() {
                    utf16_lines.insert(line, std::mem::take(&mut wide_chars));
                }
                line += 1;
                line_start = idx + 1;
                newlines.push(line_start);
            } else if !ch.is_ascii() {
                let start = (idx - line_start) as u32;
                let end = start + ch.len_utf8() as u32;
                wide_chars.push(WideChar { start, end });
            }
        }

        if !wide_chars.is_empty() {
            utf16_lines.insert(line, wide_chars);
        }

        Self {
            newlines,
            len: text.len(),
            utf16_lines,
        }
    }

    /// Returns the byte offsets of the start of every line.
    #[must_use]
    #[inline]
    pub fn line_starts(&self) -> &[usize] {
        &self.newlines
    }

    /// Returns the total number of lines.
    #[must_use]
    #[inline]
    pub fn line_count(&self) -> usize {
        self.newlines.len()
    }

    /// Returns the total byte length of the indexed text.
    #[must_use]
    #[inline]
    pub const fn text_len(&self) -> usize {
        self.len
    }

    /// Returns the byte range `[start, end)` for a 0-based line index
    /// (including any trailing newline).
    #[must_use]
    pub fn line_range(&self, line: usize) -> Option<Range<usize>> {
        let start = *self.newlines.get(line)?;
        let end = self.newlines.get(line + 1).copied().unwrap_or(self.len);
        Some(start..end)
    }

    /// Converts a UTF-8 byte offset to a 0-based [`LineCol`].
    ///
    /// Offsets past the end of the text are clamped to the end of the text.
    #[must_use]
    pub fn line_col(&self, offset: usize) -> LineCol {
        let offset = offset.min(self.len);
        let line = self.newlines.partition_point(|&start| start <= offset) - 1;
        let col = offset - self.newlines[line];
        LineCol {
            line: line as u32,
            col: col as u32,
        }
    }

    /// Converts a 0-based UTF-8 [`LineCol`] to a byte offset, returning `None`
    /// if the line or column is out of bounds.
    #[must_use]
    pub fn offset(&self, line_col: LineCol) -> Option<usize> {
        let range = self.line_range(line_col.line as usize)?;
        let offset = range.start + line_col.col as usize;
        if offset <= range.end {
            Some(offset)
        } else {
            None
        }
    }

    /// Converts a UTF-8 [`LineCol`] to a UTF-16 [`LineColUtf16`].
    #[must_use]
    pub fn to_utf16(&self, line_col: LineCol) -> LineColUtf16 {
        let Some(wide_chars) = self.utf16_lines.get(&line_col.line) else {
            // Pure-ASCII fast path: UTF-8 byte column == UTF-16 code unit column.
            return LineColUtf16 {
                line: line_col.line,
                col: line_col.col,
            };
        };

        let mut col = line_col.col;
        for &wc in wide_chars {
            if wc.start >= line_col.col {
                break;
            }
            // If offset lands inside a multi-byte char, count up to its start.
            if wc.end > line_col.col {
                col = col.saturating_sub(line_col.col - wc.start);
                break;
            }
            // Replace utf8_len bytes with utf16_len code units.
            col = col - wc.utf8_len() + wc.utf16_len();
        }

        LineColUtf16 {
            line: line_col.line,
            col,
        }
    }

    /// Converts a UTF-16 [`LineColUtf16`] to a UTF-8 [`LineCol`].
    #[must_use]
    pub fn to_utf8(&self, line_col: LineColUtf16) -> LineCol {
        let Some(wide_chars) = self.utf16_lines.get(&line_col.line) else {
            // Pure-ASCII fast path.
            return LineCol {
                line: line_col.line,
                col: line_col.col,
            };
        };

        let mut utf8_col = line_col.col;
        let mut utf16_seen: u32 = 0;
        let mut prev_utf8_end: u32 = 0;

        for &wc in wide_chars {
            // ASCII bytes between previous wide char and this one have 1:1 mapping.
            let ascii_gap = wc.start - prev_utf8_end;
            if utf16_seen + ascii_gap >= line_col.col {
                break;
            }
            utf16_seen += ascii_gap;

            let wc_u16 = wc.utf16_len();
            if utf16_seen + wc_u16 > line_col.col {
                // Target points into the middle of a surrogate pair: snap to char start.
                return LineCol {
                    line: line_col.line,
                    col: wc.start,
                };
            }
            utf16_seen += wc_u16;
            utf8_col = utf8_col - wc_u16 + wc.utf8_len();
            prev_utf8_end = wc.end;
        }

        LineCol {
            line: line_col.line,
            col: utf8_col,
        }
    }

    /// Converts a UTF-8 byte offset directly to a 0-based UTF-16 [`LineColUtf16`].
    #[must_use]
    pub fn offset_to_utf16(&self, offset: usize) -> LineColUtf16 {
        self.to_utf16(self.line_col(offset))
    }

    /// Converts a 0-based UTF-16 [`LineColUtf16`] directly to a UTF-8 byte offset.
    #[must_use]
    pub fn utf16_to_offset(&self, line_col: LineColUtf16) -> Option<usize> {
        self.offset(self.to_utf8(line_col))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ascii_line_col_and_roundtrip() {
        let text = "hello\nworld\nfoo";
        let idx = LineIndex::new(text);

        assert_eq!(idx.line_count(), 3);
        assert_eq!(idx.line_starts(), &[0, 6, 12]);
        assert_eq!(idx.line_col(0), LineCol::new(0, 0));
        assert_eq!(idx.line_col(5), LineCol::new(0, 5));
        assert_eq!(idx.line_col(6), LineCol::new(1, 0));
        assert_eq!(idx.line_col(14), LineCol::new(2, 2));

        for offset in 0..=text.len() {
            let lc = idx.line_col(offset);
            assert_eq!(idx.offset(lc), Some(offset));
            let u16_lc = idx.offset_to_utf16(offset);
            assert_eq!(u16_lc, LineColUtf16::new(lc.line, lc.col));
            assert_eq!(idx.utf16_to_offset(u16_lc), Some(offset));
        }
    }

    #[test]
    fn bmp_utf8_to_utf16_arabic_and_cjk() {
        // "مرحبا" — 5 Arabic letters, each 2 bytes in UTF-8, 1 code unit in UTF-16
        // "世界" — 2 CJK chars, each 3 bytes in UTF-8, 1 code unit in UTF-16
        let text = "aمرحباb\n世界!";
        let idx = LineIndex::new(text);

        // 'a' at byte 0 -> utf16 col 0
        assert_eq!(idx.offset_to_utf16(0), LineColUtf16::new(0, 0));
        // 'م' at byte 1 -> utf16 col 1
        assert_eq!(idx.offset_to_utf16(1), LineColUtf16::new(0, 1));
        // 'b' at byte 1 + 10 = 11 -> utf16 col 1 + 5 = 6
        assert_eq!(idx.offset_to_utf16(11), LineColUtf16::new(0, 6));
        assert_eq!(idx.utf16_to_offset(LineColUtf16::new(0, 6)), Some(11));

        // Line 1: "世界!"
        let line1_start = idx.line_starts()[1];
        // '!' is at line1_start + 6 bytes -> utf16 col 2
        assert_eq!(idx.offset_to_utf16(line1_start + 6), LineColUtf16::new(1, 2));
        assert_eq!(
            idx.utf16_to_offset(LineColUtf16::new(1, 2)),
            Some(line1_start + 6)
        );
    }

    #[test]
    fn astral_emoji_surrogate_pair_roundtrip() {
        // "🦀" is 4 bytes UTF-8, 2 code units UTF-16 (surrogate pair)
        let text = "hi 🦀 ok";
        let idx = LineIndex::new(text);

        // 'h'=0, 'i'=1, ' '=2, '🦀'=3..7, ' '=7, 'o'=8, 'k'=9
        assert_eq!(idx.offset_to_utf16(3), LineColUtf16::new(0, 3));
        // After 🦀: byte 7 -> utf16 col 5 (3 + 2)
        assert_eq!(idx.offset_to_utf16(7), LineColUtf16::new(0, 5));
        assert_eq!(idx.offset_to_utf16(8), LineColUtf16::new(0, 6));
        assert_eq!(idx.utf16_to_offset(LineColUtf16::new(0, 5)), Some(7));
        assert_eq!(idx.utf16_to_offset(LineColUtf16::new(0, 6)), Some(8));
        // Middle of surrogate pair (utf16 col 4) snaps to start of emoji (byte 3)
        assert_eq!(idx.utf16_to_offset(LineColUtf16::new(0, 4)), Some(3));
    }

    #[test]
    fn empty_file() {
        let idx = LineIndex::new("");
        assert_eq!(idx.line_count(), 1);
        assert_eq!(idx.line_col(0), LineCol::new(0, 0));
        assert_eq!(idx.offset_to_utf16(0), LineColUtf16::new(0, 0));
        assert_eq!(idx.utf16_to_offset(LineColUtf16::new(0, 0)), Some(0));
    }
}
