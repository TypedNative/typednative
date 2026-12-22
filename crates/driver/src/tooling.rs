//! Argument and identity helpers shared by the `tn` CLI surfaces (CR-driver-10).
//!
//! `translate-c` and `gen-c-header` are standalone grammars (Phase 49 §6.1/§8)
//! and the main CLI parses `-D` specs too, so the three shapes had drifted into
//! byte-identical copies in three modules. They live here once instead.

/// The host target triple, falling back to the Windows profile (the default of
/// the integrated C-import stage, `build::cimport`).
pub(crate) fn host_triple() -> String {
    pkg::native::TargetAbi::host()
        .map(|abi| abi.triple().to_string())
        .unwrap_or_else(|| "x86_64-pc-windows-msvc".to_string())
}

/// Consumes the value of a `--flag value` pair, or reports a missing argument.
pub(crate) fn take_value<'a>(
    args: &'a [String],
    i: &mut usize,
    flag: &str,
) -> Result<&'a str, String> {
    *i += 1;
    args.get(*i)
        .map(String::as_str)
        .ok_or_else(|| format!("`{flag}` requires a value"))
}

/// Renders diagnostics in the frozen Phase 00 §5.2 form (CR-driver-05).
///
/// Every surface that reports diagnostics renders them through this one choice:
/// the human renderer by default, the frozen JSON schema under `--json`. The
/// result always ends with a newline, so a caller prints it with `eprint!`.
pub(crate) fn render_diagnostics(
    diagnostics: &[diag::Diagnostic],
    sm: &span::SourceMap,
    json: bool,
) -> String {
    let mut out = if json {
        diag::render_json(diagnostics, sm)
    } else {
        diag::render_human(diagnostics, sm)
    };
    if !out.is_empty() && !out.ends_with('\n') {
        out.push('\n');
    }
    out
}

/// Splits a `-D NAME[=VALUE]` spec into the name and its optional value.
pub(crate) fn parse_define(spec: &str) -> (String, Option<String>) {
    match spec.split_once('=') {
        Some((name, value)) => (name.to_string(), Some(value.to_string())),
        None => (spec.to_string(), None),
    }
}
