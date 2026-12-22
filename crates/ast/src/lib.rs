//! Abstract syntax tree for TypedNative.
//!
//! The AST mirrors surface syntax: it preserves sugar and every node carries a
//! [`NodeId`] (for later resolution maps) and a [`Span`]. Semantic desugaring
//! happens in HIR (Phase 4).
//!
//! See `docs/plans/phase-01-lexer-parser-ast.md`.

pub mod node;
pub mod residual;
pub mod rewrite;
pub mod visit;

pub use node::*;
pub use rewrite::expand_body;
pub use visit::int_literal_value;
