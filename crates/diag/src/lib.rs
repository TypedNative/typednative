//! Diagnostics: levels, labels, collection, and human/JSON rendering.
//!
//! No phase may `panic!` on user input; user-facing problems are emitted here.

use std::cell::{Cell, RefCell};

use span::{SourceMap, Span};

pub mod cancel;
pub mod explain;

/// Severity of a diagnostic. `PerfNote` is a first-class advisory level
/// (design §38) used by memory/storage analysis.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Level {
    Error,
    Warning,
    Note,
    PerfNote,
}

impl Level {
    /// Stable single-token prefix used by the JSON contract (CR-diag-04).
    /// Every level is one token; the human renderer spells out a perf note.
    pub fn prefix(self) -> &'static str {
        match self {
            Level::Error => "error",
            Level::Warning => "warning",
            Level::Note => "note",
            Level::PerfNote => "perf-note",
        }
    }

    /// The human renderer's prefix; only a perf note has prose (CR-diag-04).
    pub fn human_prefix(self) -> &'static str {
        match self {
            Level::PerfNote => "performance note",
            other => other.prefix(),
        }
    }

    /// Whether this level is a reported problem, which must carry a label
    /// (P00.6.2). A note is an explanatory child and may have none.
    pub fn reports(self) -> bool {
        matches!(self, Level::Error | Level::Warning)
    }
}

/// A span-anchored annotation attached to a diagnostic.
#[derive(Clone, Debug)]
pub struct Label {
    pub span: Span,
    pub text: Option<String>,
    pub primary: bool,
}

impl Label {
    pub fn primary(span: Span) -> Label {
        Label {
            span,
            text: None,
            primary: true,
        }
    }

    pub fn secondary(span: Span) -> Label {
        Label {
            span,
            text: None,
            primary: false,
        }
    }

    pub fn with_text(mut self, text: impl Into<String>) -> Label {
        self.text = Some(text.into());
        self
    }
}

/// A single compiler message with optional child notes.
#[derive(Clone, Debug)]
pub struct Diagnostic {
    pub level: Level,
    pub code: String,
    pub message: String,
    pub labels: Vec<Label>,
    pub children: Vec<Diagnostic>,
    /// Set by [`Diagnostic::unlocated`]: the message is about the invocation
    /// (a flag value, a missing tool) rather than a source location, so having no
    /// label is correct (P00.6.2 covers source diagnostics).
    pub unlocated: bool,
}

impl Diagnostic {
    pub fn new(level: Level, code: impl Into<String>, message: impl Into<String>) -> Diagnostic {
        Diagnostic {
            level,
            code: code.into(),
            message: message.into(),
            labels: Vec::new(),
            children: Vec::new(),
            unlocated: false,
        }
    }

    pub fn error(code: impl Into<String>, message: impl Into<String>) -> Diagnostic {
        Diagnostic::new(Level::Error, code, message)
    }

    pub fn warning(code: impl Into<String>, message: impl Into<String>) -> Diagnostic {
        Diagnostic::new(Level::Warning, code, message)
    }

    /// An explanatory note with the shared placeholder code. Use
    /// [`Diagnostic::note_with`] when a consumer needs to distinguish notes by
    /// code (CR-diag-03).
    pub fn note(message: impl Into<String>) -> Diagnostic {
        Diagnostic::new(Level::Note, "N0000", message)
    }

    /// An explanatory note carrying its own code (CR-diag-03).
    pub fn note_with(code: impl Into<String>, message: impl Into<String>) -> Diagnostic {
        Diagnostic::new(Level::Note, code, message)
    }

    pub fn perf_note(code: impl Into<String>, message: impl Into<String>) -> Diagnostic {
        Diagnostic::new(Level::PerfNote, code, message)
    }

    /// Adds a primary label (the main anchor).
    pub fn with_primary(mut self, span: Span, text: impl Into<String>) -> Diagnostic {
        self.labels.push(Label::primary(span).with_text(text));
        self
    }

    /// Adds a secondary label without text.
    pub fn with_secondary(mut self, span: Span) -> Diagnostic {
        self.labels.push(Label::secondary(span));
        self
    }

    /// Marks the message as about the invocation rather than the source, so it
    /// carries no label by design (P00.6.2, A00-04).
    pub fn unlocated(mut self) -> Diagnostic {
        self.unlocated = true;
        self
    }

    /// Adds a child note.
    pub fn with_note(mut self, note: Diagnostic) -> Diagnostic {
        self.children.push(note);
        self
    }

    /// The span renderers use for the header location: the first primary label,
    /// or the first label, or `None` if there are no labels.
    pub fn anchor(&self) -> Option<Span> {
        self.labels
            .iter()
            .find(|l| l.primary)
            .or_else(|| self.labels.first())
            .map(|l| l.span)
    }
}

/// Whether `code` is a reserved diagnostic code: one upper-case letter
/// (`E` error, `W` warning, `N` note, `P` perf note) and four digits
/// (Phase 00 §3, P00.3.6/P00.6.3).
pub fn is_reserved_code(code: &str) -> bool {
    let bytes = code.as_bytes();
    bytes.len() == 5
        && bytes[0].is_ascii_uppercase()
        && bytes[1..].iter().all(|b| b.is_ascii_digit())
}

/// Collects diagnostics during compilation.
#[derive(Default)]
pub struct Handler {
    diagnostics: RefCell<Vec<Diagnostic>>,
    error_count: Cell<usize>,
}

impl Handler {
    pub fn new() -> Handler {
        Handler::default()
    }

    pub fn emit(&self, diagnostic: Diagnostic) {
        // P00.6.2/P00.6.3 (A00-04): a reported error or warning must anchor at
        // least one label, and every code is a reserved `E`/`W`/`N`/`P` plus four
        // digits. Both are compiler invariants, so they are checked in every
        // development build; a release build still records rather than panics
        // (P00.4.4).
        debug_assert!(
            !diagnostic.labels.is_empty() || !diagnostic.level.reports() || diagnostic.unlocated,
            "{}[{}]: {} has no label and is not marked `unlocated` (P00.6.2)",
            diagnostic.level.human_prefix(),
            diagnostic.code,
            diagnostic.message
        );
        debug_assert!(
            is_reserved_code(&diagnostic.code),
            "diagnostic code {:?} is not `E`/`W`/`N`/`P` plus four digits (P00.6.3)",
            diagnostic.code
        );
        if diagnostic.level == Level::Error {
            self.error_count.set(self.error_count.get() + 1);
        }
        self.diagnostics.borrow_mut().push(diagnostic);
    }

    pub fn error_count(&self) -> usize {
        self.error_count.get()
    }

    pub fn diagnostic_count(&self) -> usize {
        self.diagnostics.borrow().len()
    }

    pub fn diagnostics(&self) -> Vec<Diagnostic> {
        self.diagnostics.borrow().clone()
    }
}

/// Renders diagnostics as human-readable text with caret underlines.
pub fn render_human(diagnostics: &[Diagnostic], sm: &SourceMap) -> String {
    let mut out = String::new();
    for diagnostic in diagnostics {
        render_one_human(&mut out, diagnostic, sm, 0);
    }
    out
}

fn render_one_human(out: &mut String, d: &Diagnostic, sm: &SourceMap, indent: usize) {
    let pad = " ".repeat(indent);
    // An unlocated diagnostic (about the invocation, not the source) prints no
    // location prefix at all; a label whose source is unknown still says so
    // (CR-diag-02, A00-04).
    let location = d.anchor().map(|s| {
        sm.try_span_to_string(s)
            .unwrap_or_else(|| "<unknown>".to_string())
    });
    match location {
        Some(location) => out.push_str(&format!(
            "{pad}{location}: {}[{}]: {}\n",
            d.level.human_prefix(),
            d.code,
            d.message
        )),
        None => out.push_str(&format!(
            "{pad}{}[{}]: {}\n",
            d.level.human_prefix(),
            d.code,
            d.message
        )),
    }

    for label in &d.labels {
        let Some(file) = sm.try_file(label.span.src) else {
            // An unregistered source id must not panic the renderer (CR-diag-02).
            if let Some(text) = &label.text {
                out.push_str(&format!("{pad}  = {text}\n"));
            }
            continue;
        };
        let lc = file.line_col(label.span.lo);
        let line_text = file.line_text(lc.line);
        let gutter = format!("{}", lc.line);
        let gutter_pad = " ".repeat(gutter.len());
        out.push_str(&format!("{pad}  {} |\n", gutter_pad));
        out.push_str(&format!("{pad}  {} | {}\n", gutter, line_text));
        let col = lc.col.max(1) as usize;
        // CR-diag-01: clamp the underline to the line being printed. A span that
        // crosses a newline (or starts past the line end) must not paint one
        // caret per byte of the whole span.
        let line_len = line_text.chars().count();
        let remaining = line_len.saturating_sub(col.saturating_sub(1));
        let caret_len = (label.span.len() as usize).min(remaining).max(1);
        let marker = if label.primary { '^' } else { '-' };
        let underline: String = std::iter::repeat_n(marker, caret_len).collect();
        out.push_str(&format!(
            "{pad}  {} | {}{}",
            gutter_pad,
            " ".repeat(col.saturating_sub(1)),
            underline
        ));
        if let Some(text) = &label.text {
            out.push(' ');
            out.push_str(text);
        }
        out.push('\n');
    }

    for child in &d.children {
        render_one_human(out, child, sm, indent + 2);
    }
}

/// Renders diagnostics as a JSON array.
pub fn render_json(diagnostics: &[Diagnostic], sm: &SourceMap) -> String {
    let mut out = String::from("[");
    for (i, d) in diagnostics.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        render_json_one(d, sm, &mut out);
    }
    out.push(']');
    out
}

/// One diagnostic object: `level`, `code`, `message`, `spans` and `children` (the notes,
/// rendered recursively; Phase 00 §5.2, A00-05).
fn render_json_one(d: &Diagnostic, sm: &SourceMap, out: &mut String) {
    out.push('{');
    out.push_str(&format!("\"level\":\"{}\",", d.level.prefix()));
    out.push_str(&format!("\"code\":{},", json_string(&d.code)));
    out.push_str(&format!("\"message\":{},", json_string(&d.message)));
    out.push_str("\"spans\":[");
    for (j, label) in d.labels.iter().enumerate() {
        if j > 0 {
            out.push(',');
        }
        // An unregistered source id renders as <unknown> instead of
        // panicking (CR-diag-02).
        let (file_name, line, col) = match sm.try_file(label.span.src) {
            Some(file) => {
                let lc = file.line_col(label.span.lo);
                (file.name().to_string(), lc.line, lc.col)
            }
            None => ("<unknown>".to_string(), 0, 0),
        };
        out.push_str(&format!(
            "{{\"file\":{},\"line\":{},\"col\":{},\"lo\":{},\"hi\":{},\"primary\":{}}}",
            json_string(&file_name),
            line,
            col,
            label.span.lo.0,
            label.span.hi.0,
            label.primary
        ));
    }
    out.push_str("],\"children\":[");
    for (k, child) in d.children.iter().enumerate() {
        if k > 0 {
            out.push(',');
        }
        render_json_one(child, sm, out);
    }
    out.push_str("]}");
}

pub fn json_string(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use span::{BytePos, SourceId, SourceMap};

    fn sample() -> (SourceMap, Span) {
        let mut sm = SourceMap::new();
        let src = sm.add("sample.tn", "let x = 1;\n@\n");
        let span = Span::new(src, BytePos(11), BytePos(12));
        (sm, span)
    }

    #[test]
    fn collects_and_counts_errors() {
        let handler = Handler::new();
        let (_, span) = sample();
        handler.emit(Diagnostic::error("E0001", "unexpected character").with_primary(span, "here"));
        handler.emit(Diagnostic::warning("W0001", "careful").with_primary(span, "here"));
        assert_eq!(handler.error_count(), 1);
        assert_eq!(handler.diagnostic_count(), 2);
    }

    #[test]
    fn human_render_has_location_and_caret() {
        let (sm, span) = sample();
        let d = Diagnostic::error("E0001", "unexpected character `@`").with_primary(span, "here");
        let out = render_human(&[d], &sm);
        assert!(out.contains("error[E0001]: unexpected character `@`"));
        assert!(out.contains("sample.tn:2:1"));
        assert!(out.contains("^"));
    }

    #[test]
    fn json_render_escapes() {
        let (sm, span) = sample();
        let d = Diagnostic::error("E0001", "quote \" and newline\n").with_primary(span, "x");
        let out = render_json(&[d], &sm);
        assert!(out.contains("\\\""));
        assert!(out.contains("\\n"));
        assert!(out.starts_with('['));
        assert!(out.ends_with(']'));
    }

    #[test]
    fn json_render_carries_the_notes_as_children() {
        // A00-05 (Phase 00 §5.2): the child notes of a diagnostic are in the JSON, with
        // their own spans, and a diagnostic without notes has an empty `children`.
        let (sm, span) = sample();
        let plain = Diagnostic::error("E0001", "plain").with_primary(span, "x");
        let with_note = Diagnostic::error("E0002", "has a note")
            .with_primary(span, "here")
            .with_note(Diagnostic::note("the note").with_primary(span, "there"));
        let out = render_json(&[plain, with_note], &sm);
        assert!(out.contains("\"children\":[]"), "{out}");
        assert!(out.contains("\"children\":[{\"level\":\"note\""), "{out}");
        assert!(out.contains("\"message\":\"the note\""), "{out}");
    }

    #[test]
    fn anchor_prefers_primary() {
        let (_, span) = sample();
        let d = Diagnostic::error("E0001", "m")
            .with_secondary(span)
            .with_primary(span, "primary");
        assert_eq!(d.anchor(), Some(span));
    }

    #[test]
    fn caret_is_clamped_to_the_printed_line() {
        // CR-diag-01: a span that crosses the newline must not repeat one caret
        // per byte of the whole span.
        let (sm, _) = sample();
        let span = Span::new(SourceId(0), BytePos(0), BytePos(12));
        let d = Diagnostic::error("E0001", "multi-line").with_primary(span, "here");
        let out = render_human(&[d], &sm);
        let longest = out
            .lines()
            .map(|line| line.chars().filter(|c| *c == '^').count())
            .max()
            .unwrap_or(0);
        assert_eq!(longest, 10, "the first line is 10 columns long:\n{out}");
    }

    #[test]
    fn unregistered_source_renders_unknown_instead_of_panicking() {
        // CR-diag-02: a label whose SourceId this map never produced must
        // render, not panic inside the renderer.
        let sm = SourceMap::new();
        let span = Span::new(SourceId(7), BytePos(0), BytePos(1));
        let d = Diagnostic::error("E9000", "boom").with_primary(span, "here");
        let human = render_human(std::slice::from_ref(&d), &sm);
        assert!(human.contains("error[E9000]: boom"), "{human}");
        assert!(human.contains("<unknown>"), "{human}");
        assert!(human.contains("here"), "{human}");
        let json = render_json(std::slice::from_ref(&d), &sm);
        assert!(json.contains("\"file\":\"<unknown>\""), "{json}");
        assert!(json.contains("\"line\":0"), "{json}");
    }

    /// CR-diag-03: a note may carry its own code; `note` keeps the placeholder.
    #[test]
    fn a_note_can_carry_its_own_code() {
        let note = Diagnostic::note_with("N4401", "install the tool");
        assert_eq!(note.level, Level::Note);
        assert_eq!(note.code, "N4401");
        assert_eq!(Diagnostic::note("generic").code, "N0000");
    }

    /// A00-04 / P00.6.3: a diagnostic code is one upper-case letter and four
    /// digits; anything else is not a reserved code.
    #[test]
    fn only_reserved_codes_are_accepted() {
        for code in ["E0001", "W1234", "N0000", "P3401"] {
            assert!(is_reserved_code(code), "{code}");
        }
        for code in ["", "E001", "E00011", "e0001", "EE001", "E00x1", "9000"] {
            assert!(!is_reserved_code(code), "{code}");
        }
    }

    /// A00-04 / P00.6.2: development builds reject an unlabelled error.
    /// Release builds must still count and record it (P00.4.4).
    #[test]
    #[cfg_attr(debug_assertions, should_panic(expected = "has no label"))]
    fn an_unlabelled_error_obeys_the_build_profile() {
        let handler = Handler::new();
        handler.emit(Diagnostic::error("E0001", "boom"));
        assert_eq!(handler.error_count(), 1);
        assert_eq!(handler.diagnostic_count(), 1);
    }

    /// A00-04: an invocation-level message may declare itself unlocated, and a
    /// labelled error is accepted as-is.
    #[test]
    fn unlocated_and_labelled_diagnostics_are_accepted() {
        let handler = Handler::new();
        handler.emit(Diagnostic::error("E3301", "unknown target CPU").unlocated());
        let (_, span) = sample();
        handler.emit(Diagnostic::error("E0001", "boom").with_primary(span, "here"));
        assert_eq!(handler.error_count(), 2);
        // A note is an explanatory child and needs no label either.
        handler.emit(Diagnostic::note("see the flag reference"));
        assert_eq!(handler.diagnostic_count(), 3);
    }

    /// CR-diag-04: the JSON level is one token; the human renderer keeps the
    /// prose spelling.
    #[test]
    fn a_perf_note_uses_a_single_json_token() {
        let (sm, span) = sample();
        let diagnostic =
            Diagnostic::perf_note("W3401", "loop not vectorized").with_primary(span, "here");
        let json = render_json(std::slice::from_ref(&diagnostic), &sm);
        assert!(json.contains("\"level\":\"perf-note\""), "{json}");
        let human = render_human(std::slice::from_ref(&diagnostic), &sm);
        assert!(human.contains("performance note"), "{human}");
    }
}
