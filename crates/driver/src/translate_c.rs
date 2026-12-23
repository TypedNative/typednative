//! `tn translate-c` — the standalone Phase 49B C-translation CLI (spec §6.1).
//!
//! This module is a thin, deterministic wrapper over the `ffi-c` library: it
//! parses the §6.1 argument grammar, resolves the target profile (**E4909** on
//! an unsupported one), invokes [`ffi_c::translate_header`], renders the
//! translation diagnostics through `diag` (the frozen phase-00 §5.2 form, with
//! `--json` selecting the JSON schema), and writes the generated TypedNative
//! source to `-o` (beside the header by default; `-o -` writes to stdout).
//!
//! # Recorded limitations
//!
//! The bounded 49B frontend does not consume every §6.1 flag. `-U` and
//! `--clang` are accepted for CLI parity and reported as inert; `--sysroot` is
//! honoured only as an extra quoted-include search root (not Clang sysroot
//! semantics); and `-D`/`-U` are not preprocessed (defines and undefines are
//! carried as metadata only). These are the spec's recorded follow-ups
//! (§6.1, Plan P49-13); the CLI warns instead of pretending they took effect.

use std::fs;
use std::path::{Path, PathBuf};

use crate::tooling::{host_triple, parse_define, render_diagnostics, take_value};
use ffi_c::{resolve_target, translate_header, TranslateOptions};
use span::SourceMap;

pub const USAGE: &str = "\
tn translate-c — translate a C header to auditable TypedNative source (Phase 49B)

USAGE:
    tn translate-c HEADER [OPTIONS]

OPTIONS:
    --target <TARGET>    Target profile (default: host); one of
                         `x86_64-pc-windows-msvc`, `x86_64-w64-windows-gnu`, `x86_64-unknown-linux-gnu`,
                         `x86_64-unknown-linux-musl`
    -I <DIR>             Add a quoted-include search directory (repeatable)
    -D <NAME[=VALUE]>    Define a preprocessor macro (repeatable; recorded,
                         not evaluated by the bounded 49B frontend)
    -U <NAME>            Undefine a macro (accepted for CLI parity; inert)
    --sysroot <DIR>      Add a system header search root
    --std <STD>          C standard metadata (default: c11)
    --lang <LANG>        C language mode metadata (default: c)
    --clang <TOOL>       C frontend tool (accepted for parity; inert)
    -o <PATH>            Output path; `-o -` writes to stdout
                         (default: a `.tn` file beside HEADER)
    --json               Render diagnostics as the frozen JSON schema
                         (phase-00 §5.2)
    -h, --help           Print this help
";

/// The parsed `translate-c` command line.
#[derive(Default)]
struct Parsed {
    header: Option<String>,
    target: Option<String>,
    includes: Vec<String>,
    defines: Vec<(String, Option<String>)>,
    undefines: Vec<String>,
    sysroot: Option<String>,
    std: Option<String>,
    lang: Option<String>,
    clang: Option<String>,
    output: Option<String>,
    json: bool,
}

/// Parses the `translate-c` argument list (excluding the subcommand).
fn parse(args: &[String]) -> Result<Parsed, String> {
    let mut p = Parsed::default();
    let mut i = 0;
    while i < args.len() {
        let arg = args[i].as_str();
        match arg {
            "-h" | "--help" => return Err("help requested".to_string()),
            _ if arg == "--target" => {
                p.target = Some(take_value(args, &mut i, "--target")?.to_string())
            }
            _ if arg.starts_with("--target=") => {
                p.target = Some(arg["--target=".len()..].to_string());
            }
            _ if arg == "-I" => p.includes.push(take_value(args, &mut i, "-I")?.to_string()),
            _ if arg.starts_with("-I") => p.includes.push(arg["-I".len()..].to_string()),
            _ if arg == "-D" => p
                .defines
                .push(parse_define(take_value(args, &mut i, "-D")?)),
            _ if arg.starts_with("-D") => p.defines.push(parse_define(&arg["-D".len()..])),
            _ if arg == "-U" => p
                .undefines
                .push(take_value(args, &mut i, "-U")?.to_string()),
            _ if arg.starts_with("-U") => p.undefines.push(arg["-U".len()..].to_string()),
            _ if arg == "--sysroot" => {
                p.sysroot = Some(take_value(args, &mut i, "--sysroot")?.to_string());
            }
            _ if arg.starts_with("--sysroot=") => {
                p.sysroot = Some(arg["--sysroot=".len()..].to_string());
            }
            _ if arg == "--std" => p.std = Some(take_value(args, &mut i, "--std")?.to_string()),
            _ if arg.starts_with("--std=") => p.std = Some(arg["--std=".len()..].to_string()),
            _ if arg == "--lang" => p.lang = Some(take_value(args, &mut i, "--lang")?.to_string()),
            _ if arg.starts_with("--lang=") => p.lang = Some(arg["--lang=".len()..].to_string()),
            _ if arg == "--clang" => {
                p.clang = Some(take_value(args, &mut i, "--clang")?.to_string())
            }
            _ if arg.starts_with("--clang=") => {
                p.clang = Some(arg["--clang=".len()..].to_string());
            }
            _ if arg == "-o" => p.output = Some(take_value(args, &mut i, "-o")?.to_string()),
            _ if arg == "--json" => p.json = true,
            _ if arg.starts_with('-') => return Err(format!("unknown option `{arg}`")),
            _ => {
                if p.header.is_some() {
                    return Err(format!("unexpected extra input `{arg}`"));
                }
                p.header = Some(arg.to_string());
            }
        }
        i += 1;
    }
    if p.header.is_none() {
        return Err("no header given".to_string());
    }
    Ok(p)
}

/// The default output path: a `.tn` file beside the header.
fn default_output(header: &str) -> String {
    PathBuf::from(header)
        .with_extension("tn")
        .to_string_lossy()
        .into_owned()
}

/// Runs `tn translate-c` and returns the process exit code.
pub fn run(args: &[String]) -> u8 {
    let parsed = match parse(args) {
        Ok(parsed) => parsed,
        Err(message) => {
            if message == "help requested" {
                print!("{USAGE}");
                return 0;
            }
            eprintln!("error: {message}");
            eprintln!();
            eprint!("{USAGE}");
            return 2;
        }
    };

    // §6.1: `--target` is required by the grammar; a missing value defaults to
    // the host profile, matching the integrated 49C stage. An unsupported
    // profile is E4909 (spec §3.8) with a non-zero exit.
    //
    // Phase 00 §5.2 (CR-driver-05): both failures below are rendered by `diag`.
    // The bounded 49B frontend reports no span, so every diagnostic is
    // `unlocated`; the offending declaration's origin stays in the message
    // rather than being invented as a source location.
    let sm = SourceMap::new();
    let triple = parsed.target.clone().unwrap_or_else(host_triple);
    let target = match resolve_target(&triple) {
        Ok(target) => target,
        Err(diagnostic) => {
            let diagnostic =
                diag::Diagnostic::error(diagnostic.code, diagnostic.message).unlocated();
            eprint!(
                "{}",
                render_diagnostics(std::slice::from_ref(&diagnostic), &sm, parsed.json)
            );
            return 1;
        }
    };

    // Recorded limitations: accepted for parity but not consumed by the
    // bounded 49B frontend. `-D` is the common case and is carried silently as
    // metadata in `TranslateOptions::defines` (recorded in the report); the
    // rarer `-U`/`--clang`/`--sysroot` forms are reported so the caller is
    // never misled.
    if !parsed.undefines.is_empty() {
        eprintln!(
            "warning: -U is accepted for CLI parity but the bounded 49B frontend does not \
             preprocess; undefines are inert (§6.1)"
        );
    }
    if parsed.clang.is_some() {
        eprintln!(
            "warning: --clang is accepted for CLI parity but the bounded 49B frontend is \
             in-process; the tool is not invoked (§6.1)"
        );
    }
    if parsed.sysroot.is_some() {
        eprintln!(
            "warning: --sysroot is used as an additional quoted-include search root; Clang \
             sysroot semantics are not implemented (§6.1)"
        );
    }

    let mut options = TranslateOptions::new(target);
    options.include_paths = parsed.includes.iter().map(PathBuf::from).collect();
    if let Some(sysroot) = &parsed.sysroot {
        options.include_paths.push(PathBuf::from(sysroot));
    }
    options.defines = parsed.defines.clone();
    options.std = parsed.std.clone();
    options.lang = parsed.lang.clone();

    let header = parsed.header.clone().expect("checked in parse");
    let translation = translate_header(Path::new(&header), &options);

    if !translation.is_ok() {
        let diagnostics: Vec<diag::Diagnostic> = translation
            .diagnostics
            .iter()
            .map(|diagnostic| {
                // `ffi-c` carries the declaration's origin, not a span, so the
                // origin is part of the message and the diagnostic is unlocated.
                diag::Diagnostic::error(
                    diagnostic.code,
                    format!("{} ({})", diagnostic.message, diagnostic.origin.describe()),
                )
                .unlocated()
            })
            .collect();
        eprint!("{}", render_diagnostics(&diagnostics, &sm, parsed.json));
        // E4916-E4922 (and E4909/E4915): no source is produced for a failed
        // translation (49B is strict, §6.5).
        return 1;
    }

    let output = parsed
        .output
        .clone()
        .unwrap_or_else(|| default_output(&header));
    let write_result = if output == "-" {
        print!("{}", translation.source);
        Ok(())
    } else {
        if let Some(parent) = Path::new(&output).parent() {
            if !parent.as_os_str().is_empty() {
                if let Err(err) = fs::create_dir_all(parent) {
                    eprintln!("error: cannot create `{}`: {err}", parent.display());
                    return 2;
                }
            }
        }
        fs::write(&output, &translation.source)
    };
    if let Err(err) = write_result {
        eprintln!("error: cannot write `{output}`: {err}");
        return 2;
    }
    0
}
