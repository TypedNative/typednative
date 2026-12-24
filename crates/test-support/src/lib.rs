//! Shared test harness support for TypedNative.
//!
//! Currently owns the directive language shared by the `tn test` runner
//! (`driver/src/test_runner.rs`, compile-only and in-process) and the UI
//! integration harness (`driver/tests/ui.rs`, which shells out to the `tn`
//! binary and can additionally verify stdout), and the scratch directory a
//! test writes into (`scratch`).

pub mod directives;
pub mod dns_stub;
pub mod par;
pub mod scratch;

/// Host libraries needed when a test links the C runtime directly with Clang.
/// Append after the sources and objects so --as-needed retains the libraries.
pub fn runtime_link_args() -> &'static [&'static str] {
    if cfg!(target_os = "linux") {
        &["-pthread", "-lm", "-ldl"]
    } else {
        &[]
    }
}
