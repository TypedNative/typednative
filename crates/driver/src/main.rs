//! `tn` — the TypedNative compiler driver.

mod abi_tool;
mod build_analysis;
mod cache_tool;
mod cli;
mod daemon;
mod doctor;
mod explain_tool;
mod gen_c_header;
mod global_allocator;
mod init_tool;
mod install;
mod lint;
mod native_artifact;
mod native_tests;
mod pipeline;
mod session;
mod test_runner;
mod tooling;
mod translate_c;

use std::fs;
use std::process::ExitCode;
use std::sync::Mutex;

/// The compiler's recursive passes (constant folding, type checking, HIR/MIR
/// lowering) recurse in proportion to the nesting and dependency depth of the
/// user's program. The default main-thread stack (1 MiB on Windows) was
/// exhausted by a chain of ~60 dependent globals, aborting the process; the
/// work runs on a thread with an explicit, much larger stack instead.
const COMPILER_STACK_BYTES: usize = 256 * 1024 * 1024;

/// The panic location captured by the ICE hook (A00-03 / phase-00 §7).
static PANIC_LOCATION: Mutex<Option<String>> = Mutex::new(None);

fn main() -> ExitCode {
    // A00-03: an internal panic must become a structured E9000 diagnostic and
    // exit 101, not the raw Rust panic message. The hook records the location
    // and suppresses the default print; `join` below reports the ICE.
    std::panic::set_hook(Box::new(|info| {
        let location = info
            .location()
            .map(|l| format!("{}:{}:{}", l.file(), l.line(), l.column()));
        if let Ok(mut slot) = PANIC_LOCATION.lock() {
            *slot = location;
        }
    }));
    // CR-driver-15: `std::env::args()` panics on a non-UTF-8 argument. The
    // compiler only needs a best-effort path, so lossily decode instead.
    let args = lossy_argv(std::env::args_os().skip(1));
    let worker = std::thread::Builder::new()
        .name("tn".to_string())
        .stack_size(COMPILER_STACK_BYTES)
        .spawn(move || run(&args));
    match worker {
        Ok(handle) => match handle.join() {
            Ok(code) => ExitCode::from(code),
            Err(payload) => {
                let detail = panic_detail(payload.as_ref());
                let location = PANIC_LOCATION.lock().ok().and_then(|slot| slot.clone());
                report_ice(&detail, location.as_deref());
                ExitCode::from(101)
            }
        },
        Err(error) => {
            eprintln!("error: cannot start the compiler thread: {error}");
            ExitCode::from(101)
        }
    }
}

/// Decodes the process arguments lossily: a non-UTF-8 byte is replaced with
/// U+FFFD instead of panicking inside `std::env::args()` (CR-driver-15).
fn lossy_argv<I: IntoIterator<Item = std::ffi::OsString>>(args: I) -> Vec<String> {
    args.into_iter()
        .map(|arg| arg.to_string_lossy().into_owned())
        .collect()
}

/// The message carried by a panic payload, for the E9000 detail.
fn panic_detail(payload: &(dyn std::any::Any + Send)) -> String {
    if let Some(text) = payload.downcast_ref::<&str>() {
        (*text).to_string()
    } else if let Some(text) = payload.downcast_ref::<String>() {
        text.clone()
    } else {
        "non-string panic payload".to_string()
    }
}

/// Emits the phase-00 §7 ICE convention: `E9000 internal compiler error:
/// <detail>` plus the report note. The caller exits 101.
fn report_ice(detail: &str, location: Option<&str>) {
    match location {
        Some(location) => {
            eprintln!("error[E9000]: internal compiler error: {detail} (at {location})")
        }
        None => eprintln!("error[E9000]: internal compiler error: {detail}"),
    }
    eprintln!("  = note: this is a bug in the TypedNative compiler; please report it");
}

fn run(args: &[String]) -> u8 {
    daemon::begin_request();
    // Test seam for the ICE path (A00-03): an integration test forces a panic
    // without needing a malformed source that really breaks the compiler.
    if std::env::var_os("TN_ICE_TEST").is_some() {
        panic!("forced internal compiler error (TN_ICE_TEST)");
    }
    // Phase 49B/49D standalone surfaces own their own argument grammars
    // (spec §6.1 / §8). They are dispatched before the shared `tn <COMMAND>`
    // parser so their short flags (`-I`/`-D`/`-U`/`-o`) do not collide with
    // the compiler command-line surface.
    match args.first().map(String::as_str) {
        Some("daemon") => return daemon::run(&args[1..]),
        Some("cache") => return cache_tool::run(&args[1..]),
        Some("abi") => return abi_tool::run(&args[1..]),
        Some("sdk") => {
            eprintln!("Use the managed tn launcher for SDK commands. Run install.ps1 or install.sh with install (new) or migrate (existing managed SDK).");
            return 2;
        }
        Some("doctor") => return doctor::run(&args[1..]),
        Some("init") => return init_tool::run(&args[1..]),
        Some("translate-c") => return translate_c::run(&args[1..]),
        Some("explain") => return explain_tool::run(&args[1..]),
        Some("gen-c-header") | Some("emit-c-header") => return gen_c_header::run(&args[1..]),
        _ => {}
    }

    let opts = match cli::parse(args) {
        Ok(opts) => opts,
        Err(message) => {
            if message == "help requested" {
                print!("{}", cli::USAGE);
                return 0;
            }
            if message == "version requested" {
                println!("tn {}", env!("CARGO_PKG_VERSION"));
                return 0;
            }
            eprintln!("error: {message}");
            if args.is_empty() {
                eprint!("{}", cli::USAGE);
            } else {
                eprintln!("Run `tn --help` for usage.");
            }
            return 2;
        }
    };

    if let Some(status) = daemon::auto::submit(args, &opts) {
        return status;
    }
    // CR-driver-13: say so when a flag cannot take effect for this command.
    for warning in cli::compatibility_warnings(&opts) {
        eprintln!("warning: {warning}");
    }

    if opts.command == cli::Command::Test {
        return test_runner::run(&opts);
    }

    // `cli::parse` rejects a missing input for every command that reaches here
    // (`test` returned above, and the standalone subcommands parse their own
    // arguments), so this branch is defensive only. Keep the exit-2 shape for a
    // future command rather than panicking on an internal invariant.
    let path = match &opts.input {
        Some(path) => path.clone(),
        None => {
            eprintln!("error: no input file given");
            return 2;
        }
    };

    let text = match fs::read_to_string(&path) {
        Ok(text) => text,
        Err(err) => {
            eprintln!("error: cannot read `{path}`: {err}");
            return 2;
        }
    };

    // Single-file invocations use a fresh session per process, so behavior is
    // identical to the pre-incremental pipeline. The on-disk snapshot
    // (`target/tn_incr/session.json`) restores fingerprints and generation
    // keys best-effort; any load failure starts empty with no error.
    link::cache::anchor_to_target(&pkg::target_dir_for(Some(std::path::Path::new(&path))));
    let mut session = session::Session::new();
    session.load_from_disk();
    let mut src = session.sm.add(path.clone(), text.clone());

    // Native tests (Phase 32 section 5.6): validate `@test`/`expect_abort`, then
    // strip test functions unless the caller explicitly requested their bodies.
    // Formatting consumes the complete source AST; test elision is only for
    // compilation. Filtering here would make `fmt --write` delete tests.
    if opts.command != cli::Command::Fmt && native_tests::may_have_native_tests(&text) {
        let module = std::path::Path::new(&path)
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default();
        let scanned = native_tests::scan(&session.sm, src, &module);
        for diagnostic in scanned.diagnostics.iter().cloned() {
            session.handler.emit(diagnostic);
        }
        if !opts.keep_native_tests {
            let stripped = native_tests::for_build(&text, &scanned);
            if stripped != text {
                src = session.sm.add(path, stripped);
            }
        }
    }

    pipeline::run(&mut session, src, &opts);

    let diagnostics = session.handler.diagnostics();
    if !diagnostics.is_empty() {
        if opts.json {
            eprintln!("{}", diag::render_json(&diagnostics, &session.sm));
        } else {
            eprint!("{}", diag::render_human(&diagnostics, &session.sm));
        }
    }

    if session.handler.error_count() > 0 {
        1
    } else {
        0
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::ffi::OsString;

    #[test]
    fn panic_payloads_become_the_ice_detail() {
        assert_eq!(panic_detail(&"boom" as &(dyn std::any::Any + Send)), "boom");
        assert_eq!(
            panic_detail(&String::from("bang") as &(dyn std::any::Any + Send)),
            "bang"
        );
        assert_eq!(
            panic_detail(&42u8 as &(dyn std::any::Any + Send)),
            "non-string panic payload"
        );
    }

    /// CR-driver-15: a non-UTF-8 argv entry is decoded lossily, not panicked on.
    #[test]
    fn non_unicode_argv_is_lossy_not_a_panic() {
        #[cfg(windows)]
        let raw = {
            use std::os::windows::ffi::OsStringExt;
            OsString::from_wide(&[0xD800u16])
        };
        #[cfg(unix)]
        let raw = {
            use std::os::unix::ffi::OsStringExt;
            OsString::from_vec(vec![0xFFu8])
        };
        let args = lossy_argv([OsString::from("check"), raw]);
        assert_eq!(args[0], "check");
        assert!(
            args[1].contains('\u{FFFD}'),
            "expected the replacement character: {:?}",
            args[1]
        );
    }
}
