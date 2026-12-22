//! Strict 49B translation diagnostics (Phase 49 §6.5, §9).
//!
//! The C-translation surface owns **E4916**–**E4922** and reuses **E4909**
//! (unsupported `TargetAbi`) and **E4915** (foreign global misuse) from 49A.
//! Codes emitted later by the 49A validator (`ty::abi`) are forwarded verbatim.

/// Unsupported `TargetAbi` profile for an FFI boundary (reused, 49A §3.8).
pub const E_UNSUPPORTED_TARGET: &str = "E4909";
/// Foreign global misuse: by-value aggregate/lifecycle access (reused, 49A §2.7).
pub const E_FOREIGN_GLOBAL: &str = "E4915";
/// C union unsupported by strict 49B translation.
pub const E_UNION: &str = "E4916";
/// C bitfield unsupported by strict 49B translation.
pub const E_BITFIELD: &str = "E4917";
/// C variadic function unsupported by strict 49B translation.
pub const E_VARIADIC: &str = "E4918";
/// C++ declaration unsupported by strict 49B translation.
pub const E_CPP: &str = "E4919";
/// Anonymous C struct unsupported by strict 49B translation.
pub const E_ANON_STRUCT: &str = "E4920";
/// Function-like or unrepresentable macro not translated by strict 49B.
pub const E_MACRO: &str = "E4921";
/// Selected translation declaration requires an unsupported type (reachability).
pub const E_REQUIRED_UNSUPPORTED: &str = "E4922";

use crate::ir::Origin;

/// One translation diagnostic: the primary E49xx code, a human message, and the
/// origin of the offending declaration (primary header vs transitive include).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TranslationDiagnostic {
    pub code: &'static str,
    pub message: String,
    pub origin: Origin,
}

impl TranslationDiagnostic {
    pub fn new(code: &'static str, message: impl Into<String>, origin: Origin) -> Self {
        TranslationDiagnostic {
            code,
            message: message.into(),
            origin,
        }
    }
}

impl std::fmt::Display for TranslationDiagnostic {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "{}: {} ({})",
            self.code,
            self.message,
            self.origin.describe()
        )
    }
}
