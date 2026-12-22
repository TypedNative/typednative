//! Identifier strings (`Symbol`): a reference-counted string, **not** an
//! interner.
//!
//! The MVP uses a reference-counted string as a `Symbol`: cheap to clone,
//! compared by content, and trivially printable. Later phases may swap in an
//! integer-backed interner without changing call sites that use `Symbol`.
//!
//! Recorded decision (CR-symbol-01, updated by F0b): `Symbol` is now an
//! `Arc<str>`, so every `Symbol`-holding type is `Send + Sync`. The swap is
//! behind the same alias; an integer-backed interner remains a later
//! optimization with the same call-site contract.

use std::sync::Arc;

/// A name (identifier, keyword spelling, field, etc.).
pub type Symbol = Arc<str>;

/// Convenience constructor.
pub fn sym(text: &str) -> Symbol {
    Arc::from(text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn equality_is_by_content() {
        assert_eq!(sym("user"), sym("user"));
        assert_ne!(sym("user"), sym("other"));
    }

    #[test]
    fn symbols_are_cheap_to_clone() {
        let a = sym("name");
        let b = a.clone();
        assert_eq!(a, b);
    }
}
