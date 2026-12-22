//! Phase 40 P40.4.10 / design `address-pinning-relocation.md` §13: every
//! consuming form of a live `@fixed_address` value is **E4010**.
//!
//! The checker reports the forms whose consuming position is visible in the
//! AST (`let` initializer, `move` argument, `return`, aggregate element). A
//! closure capture is different: whether it consumes the value depends on the
//! capture kind, which `hir::lower` decides after the escape analysis
//! (Phase 17 §5.2): a non-escaping closure of a non-`Copy` value captures by
//! reference, while an escaping closure captures by value/move. The lowering
//! records the by-move captures of `@fixed_address` values, and this pass turns
//! them into diagnostics.

use diag::Diagnostic;

use crate::data::Hir;

/// `E4010` for every closure literal that captures a live `@fixed_address`
/// value by move.
pub fn check(hir: &Hir) -> Vec<Diagnostic> {
    hir.fixed_address_moves
        .iter()
        .map(|span| {
            diag::cancel::checkpoint();
            Diagnostic::error("E4010", "a live `@fixed_address` value cannot be moved")
                .with_primary(
                    *span,
                    "a by-value closure capture moves the value into its environment",
                )
        })
        .collect()
}
