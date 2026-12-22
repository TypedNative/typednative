//! Source management: files, byte positions, spans, and line/column mapping.
//!
//! This crate is intentionally dependency-free and stable: every later phase
//! threads [`Span`] values through its IR and diagnostics.

pub mod hash;

use std::collections::HashMap;
use std::fmt;

/// Identifies a file registered with a [`SourceMap`].
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct SourceId(pub u32);

impl fmt::Debug for SourceId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "src{}", self.0)
    }
}

/// A byte offset into a source file.
///
/// `u32` gives a hard 4 GiB ceiling: every span and line start must fit. A
/// larger source is rejected when it is registered (see [`SourceMap::add`])
/// rather than silently truncating line starts (CR-span-03).
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct BytePos(pub u32);

impl BytePos {
    pub fn to_usize(self) -> usize {
        self.0 as usize
    }
}

impl fmt::Debug for BytePos {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}

/// A half-open byte range `[lo, hi)` within a single source file.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct Span {
    pub lo: BytePos,
    pub hi: BytePos,
    pub src: SourceId,
}

impl Span {
    /// Constructs a span. `lo` must not be greater than `hi`.
    pub fn new(src: SourceId, lo: BytePos, hi: BytePos) -> Span {
        debug_assert!(lo <= hi, "span lo must be <= hi");
        Span { lo, hi, src }
    }

    /// The smallest span covering both inputs (same file only).
    ///
    /// CR-span-01: the same-file precondition used to be a `debug_assert!`, so a
    /// release build merged a span from another file and returned a range into
    /// the wrong text. A cross-file merge is a compiler bug, so it is rejected
    /// in every profile (the driver's panic hook reports it as E9000).
    pub fn merge(self, other: Span) -> Span {
        assert_eq!(
            self.src, other.src,
            "cannot merge spans from different files"
        );
        Span {
            src: self.src,
            lo: self.lo.min(other.lo),
            hi: self.hi.max(other.hi),
        }
    }

    /// The byte length. CR-span-02: an inverted span (possible without the
    /// debug-only `Span::new` assertion) used to wrap to a near-`u32::MAX`
    /// value; the caret renderer repeats `len()` spaces, so it must clamp.
    pub fn len(self) -> u32 {
        self.hi.0.saturating_sub(self.lo.0)
    }

    pub fn is_empty(self) -> bool {
        self.len() == 0
    }
}

impl fmt::Debug for Span {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}..{}@{}", self.lo.0, self.hi.0, self.src.0)
    }
}

/// A one-based line/column pair. Columns are byte-based.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct LineCol {
    pub line: u32,
    pub col: u32,
}

/// A registered source file and its precomputed line index.
#[derive(Clone)]
pub struct SourceFile {
    id: SourceId,
    name: String,
    text: String,
    line_starts: Vec<BytePos>,
}

impl SourceFile {
    fn new(id: SourceId, name: String, text: String) -> SourceFile {
        let mut line_starts = vec![BytePos(0)];
        for (i, byte) in text.bytes().enumerate() {
            if byte == b'\n' {
                // CR-span-03: `BytePos` is `u32`; a file at or above 4 GiB
                // would truncate every later line start. Fail loudly instead.
                let start = u32::try_from(i + 1)
                    .expect("source files are limited to 4 GiB (BytePos is u32)");
                line_starts.push(BytePos(start));
            }
        }
        SourceFile {
            id,
            name,
            text,
            line_starts,
        }
    }

    pub fn id(&self) -> SourceId {
        self.id
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    pub fn line_count(&self) -> u32 {
        self.line_starts.len() as u32
    }

    /// Maps a byte position to a one-based line/column pair.
    ///
    /// CR-span-04: a position past the end (an out-of-range span) is clamped to
    /// the file length, so the column never runs past the last line.
    pub fn line_col(&self, pos: BytePos) -> LineCol {
        let end = u32::try_from(self.text.len()).unwrap_or(u32::MAX);
        let p = pos.0.min(end);
        let idx = match self.line_starts.binary_search(&BytePos(p)) {
            Ok(i) => i,
            Err(i) => i.saturating_sub(1),
        };
        let line_start = self.line_starts[idx].0;
        LineCol {
            line: idx as u32 + 1,
            col: p.saturating_sub(line_start) + 1,
        }
    }

    /// The byte offset where a one-based line starts. A line past the end is
    /// clamped to the last registered line (CR-span-04); line 0 maps to 0.
    pub fn line_start(&self, line: u32) -> BytePos {
        if line == 0 {
            return BytePos(0);
        }
        let index = ((line - 1) as usize).min(self.line_starts.len().saturating_sub(1));
        self.line_starts.get(index).copied().unwrap_or(BytePos(0))
    }

    /// Returns the text of a one-based line, without its trailing newline.
    pub fn line_text(&self, line: u32) -> &str {
        if line == 0 {
            return "";
        }
        let idx = (line - 1) as usize;
        let start = self
            .line_starts
            .get(idx)
            .map(|b| b.0 as usize)
            .unwrap_or(self.text.len());
        let end = self
            .line_starts
            .get(idx + 1)
            .map(|b| b.0 as usize)
            .unwrap_or(self.text.len());
        let slice = self.text.get(start..end).unwrap_or("");
        slice.trim_end_matches(['\n', '\r'])
    }
}

/// The result of [`SourceMap::intern`].
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Interned {
    /// The name was not registered; a new id was allocated.
    Fresh,
    /// The name and text were already registered; the existing id is returned.
    Unchanged,
    /// The name was registered with other text; the text was replaced in place
    /// and the id stayed the same.
    Changed,
}

/// Owns all registered source files.
#[derive(Clone, Default)]
pub struct SourceMap {
    files: Vec<SourceFile>,
    by_name: HashMap<String, SourceId>,
}

impl SourceMap {
    pub fn new() -> SourceMap {
        SourceMap {
            files: Vec::new(),
            by_name: HashMap::new(),
        }
    }

    /// Registers a file and returns its fresh id.
    /// Registers a file and returns its id.
    ///
    /// # Panics
    ///
    /// A source larger than 4 GiB panics: [`BytePos`] is `u32`, so line starts
    /// and spans cannot address it (CR-span-03).
    pub fn add(&mut self, name: impl Into<String>, text: impl Into<String>) -> SourceId {
        let name = name.into();
        let id = SourceId(self.files.len() as u32);
        self.by_name.insert(name.clone(), id);
        self.files.push(SourceFile::new(id, name, text.into()));
        id
    }

    /// Registers a source, reusing its id when the name is already present.
    ///
    /// This is what a persistent parse cache needs: an unchanged file keeps its
    /// [`SourceId`] (so a cached AST's spans stay valid), and a changed file
    /// keeps its id while its text and line table are replaced. The caller
    /// treats a `Changed` result as a cache miss and reparses it.
    pub fn intern(
        &mut self,
        name: impl Into<String>,
        text: impl Into<String>,
    ) -> (SourceId, Interned) {
        let name = name.into();
        let text = text.into();
        if let Some(id) = self.by_name.get(&name).copied() {
            let index = id.0 as usize;
            if self.files[index].text == text {
                return (id, Interned::Unchanged);
            }
            self.files[index] = SourceFile::new(id, name, text);
            return (id, Interned::Changed);
        }
        let id = self.add(name, text);
        (id, Interned::Fresh)
    }

    /// Every registered file, in registration order.
    pub fn files(&self) -> impl Iterator<Item = &SourceFile> {
        self.files.iter()
    }

    /// # Panics
    /// Panics if `id` was not produced by this map.
    pub fn file(&self, id: SourceId) -> &SourceFile {
        &self.files[id.0 as usize]
    }

    /// The file registered under `id`, if any. Renderers use this instead of
    /// [`SourceMap::file`] so a diagnostic carrying an unregistered source id
    /// cannot panic inside the renderer.
    pub fn try_file(&self, id: SourceId) -> Option<&SourceFile> {
        self.files.get(id.0 as usize)
    }

    /// Like [`SourceMap::lookup`], but `None` for an unregistered file.
    pub fn try_lookup(&self, src: SourceId, pos: BytePos) -> Option<LineCol> {
        self.try_file(src).map(|file| file.line_col(pos))
    }

    /// Like [`SourceMap::span_to_string`], but `None` when the span's source is
    /// not registered.
    pub fn try_span_to_string(&self, span: Span) -> Option<String> {
        let file = self.try_file(span.src)?;
        let lc = file.line_col(span.lo);
        Some(format!("{}:{}:{}", file.name(), lc.line, lc.col))
    }

    pub fn span(&self, src: SourceId, lo: u32, hi: u32) -> Span {
        Span::new(src, BytePos(lo), BytePos(hi))
    }

    /// Maps a byte position within a known file to a line/column pair.
    pub fn lookup(&self, src: SourceId, pos: BytePos) -> LineCol {
        self.file(src).line_col(pos)
    }

    /// Formats a span as `file:line:col`.
    pub fn span_to_string(&self, span: Span) -> String {
        let lc = self.lookup(span.src, span.lo);
        format!("{}:{}:{}", self.file(span.src).name(), lc.line, lc.col)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn line_starts_and_lookup_lf() {
        let mut sm = SourceMap::new();
        let src = sm.add("a.tn", "one\ntwo\nthree");
        assert_eq!(sm.file(src).line_count(), 3);
        assert_eq!(sm.lookup(src, BytePos(0)), LineCol { line: 1, col: 1 });
        assert_eq!(sm.lookup(src, BytePos(4)), LineCol { line: 2, col: 1 });
        assert_eq!(sm.lookup(src, BytePos(5)), LineCol { line: 2, col: 2 });
        assert_eq!(sm.lookup(src, BytePos(8)), LineCol { line: 3, col: 1 });
    }

    #[test]
    fn line_starts_crlf() {
        let mut sm = SourceMap::new();
        let src = sm.add("a.tn", "one\r\ntwo\r\n");
        assert_eq!(sm.file(src).line_count(), 3);
        assert_eq!(sm.file(src).line_text(1), "one");
        assert_eq!(sm.file(src).line_text(2), "two");
        assert_eq!(sm.file(src).line_text(3), "");
        assert_eq!(sm.lookup(src, BytePos(5)), LineCol { line: 2, col: 1 });
    }

    #[test]
    fn intern_keeps_the_id_and_replaces_the_text() {
        let mut sm = SourceMap::new();
        let (first, outcome) = sm.intern("a.tn", "one");
        assert_eq!(outcome, Interned::Fresh);
        assert_eq!(sm.file(first).text(), "one");
        let (again, outcome) = sm.intern("a.tn", "one");
        assert_eq!(outcome, Interned::Unchanged);
        assert_eq!(again, first);
        let (changed, outcome) = sm.intern("a.tn", "one\ntwo");
        assert_eq!(outcome, Interned::Changed);
        assert_eq!(changed, first);
        assert_eq!(sm.file(changed).text(), "one\ntwo");
        assert_eq!(sm.file(changed).line_count(), 2);
        let (other, outcome) = sm.intern("b.tn", "three");
        assert_eq!(outcome, Interned::Fresh);
        assert_ne!(other, first);
        assert_eq!(sm.files().count(), 2);
    }

    #[test]
    fn empty_file() {
        let mut sm = SourceMap::new();
        let src = sm.add("e.tn", "");
        assert_eq!(sm.file(src).line_count(), 1);
        assert_eq!(sm.lookup(src, BytePos(0)), LineCol { line: 1, col: 1 });
        assert_eq!(sm.file(src).line_text(1), "");
    }

    #[test]
    fn last_line_without_newline() {
        let mut sm = SourceMap::new();
        let src = sm.add("a.tn", "a\nb");
        assert_eq!(sm.file(src).line_text(2), "b");
        assert_eq!(sm.lookup(src, BytePos(2)), LineCol { line: 2, col: 1 });
    }

    #[test]
    fn span_to_string_uses_file_name() {
        let mut sm = SourceMap::new();
        let src = sm.add("sample.tn", "x\n  @\n");
        let span = Span::new(src, BytePos(4), BytePos(5));
        assert_eq!(sm.span_to_string(span), "sample.tn:2:3");
    }

    #[test]
    fn merge_spans() {
        let mut sm = SourceMap::new();
        let src = sm.add("a.tn", "hello world");
        let a = Span::new(src, BytePos(0), BytePos(2));
        let b = Span::new(src, BytePos(5), BytePos(7));
        let m = a.merge(b);
        assert_eq!((m.lo.0, m.hi.0), (0, 7));
    }
}

/// CR-span-01: a cross-file merge is a compiler bug and is rejected in every
/// build profile, not only under `debug_assert`.
#[test]
#[should_panic(expected = "cannot merge spans from different files")]
fn a_cross_file_merge_is_rejected() {
    let a = Span::new(SourceId(0), BytePos(0), BytePos(4));
    let b = Span::new(SourceId(1), BytePos(2), BytePos(8));
    let _ = a.merge(b);
}

/// CR-span-02: an inverted span has zero length instead of wrapping to a
/// near-`u32::MAX` caret count.
#[test]
fn an_inverted_span_has_zero_length() {
    let inverted = Span {
        src: SourceId(0),
        lo: BytePos(10),
        hi: BytePos(4),
    };
    assert_eq!(inverted.len(), 0);
    assert!(inverted.is_empty());
}

/// CR-span-04: a position past the end clamps to the file length.
#[test]
fn line_col_clamps_a_position_past_the_end() {
    let mut sm = SourceMap::new();
    let src = sm.add("t.tn".to_string(), "ab\ncd".to_string());
    let file = sm.file(src);
    let col = file.line_col(BytePos(999));
    assert_eq!(col, LineCol { line: 2, col: 3 });
    assert_eq!(file.line_text(2), "cd");
}
