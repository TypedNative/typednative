//! Phase 44 section 24: the program's global allocator declaration.
//!
//! The rule moved to `analysis` in LSP F0b so the compiler and the editor share
//! one implementation. This module keeps the driver's historical path.

pub use analysis::global_allocator::{validate, Inputs};
