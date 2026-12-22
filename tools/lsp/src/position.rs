//! Byte offsets <-> LSP UTF-16 positions (Phase 56 section 5.4).
//!
//! The compiler uses byte offsets and one-based byte columns. LSP positions
//! are zero-based lines and UTF-16 code-unit characters. A position inside a
//! surrogate pair (or inside a multi-byte character) maps to that character's
//! first byte/unit; positions past the line end clamp to the line end.

use analysis::{BytePos, SourceFile};

/// An LSP position: zero-based line, UTF-16 code-unit character.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct Position {
    pub line: u32,
    pub character: u32,
}

/// An LSP range (start inclusive, end exclusive).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct Range {
    pub start: Position,
    pub end: Position,
}

impl Range {
    /// A zero-width range at the start of a file.
    pub fn zero() -> Range {
        Range {
            start: Position {
                line: 0,
                character: 0,
            },
            end: Position {
                line: 0,
                character: 0,
            },
        }
    }
}

/// The LSP position of a byte offset.
pub fn position_of(file: &SourceFile, offset: BytePos) -> Position {
    let line_col = file.line_col(offset);
    let text = file.line_text(line_col.line);
    let target = line_col.col.saturating_sub(1) as usize;
    let mut bytes = 0usize;
    let mut units = 0u32;
    for ch in text.chars() {
        if bytes >= target {
            break;
        }
        let next = bytes + ch.len_utf8();
        if next > target {
            // The byte offset is inside this character; map to its start.
            break;
        }
        bytes = next;
        units += ch.len_utf16() as u32;
    }
    Position {
        line: line_col.line.saturating_sub(1),
        character: units,
    }
}

/// The byte offset of an LSP position, clamped to the line/file end.
pub fn byte_of(file: &SourceFile, position: Position) -> u32 {
    let line = position.line.saturating_add(1);
    let start = file.line_start(line).0;
    let text = file.line_text(line);
    let mut units = 0u32;
    let mut bytes = 0u32;
    for ch in text.chars() {
        if units >= position.character {
            break;
        }
        let next = units + ch.len_utf16() as u32;
        if next > position.character {
            // The requested unit is inside a surrogate pair; use its start.
            break;
        }
        units = next;
        bytes += ch.len_utf8() as u32;
    }
    start.saturating_add(bytes)
}
