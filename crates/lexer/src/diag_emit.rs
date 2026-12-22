//! Diagnostic emission for the lexer (pure move from `lib.rs`).

use diag::Diagnostic;

use super::cursor::Lexer;

impl<'a> Lexer<'a> {
    pub(crate) fn error_span(
        &mut self,
        code: &str,
        message: &str,
        start: usize,
        end: usize,
        label: &str,
    ) {
        self.errors
            .push(Diagnostic::error(code, message).with_primary(self.span(start, end), label));
    }
}
