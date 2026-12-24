//! Command-line parsing for the `tn` driver.
//!
//! Phase 0 recognizes every flag the roadmap will eventually use so that the
//! CLI surface is stable; unimplemented stages are accepted but inert.

use crate::tooling::parse_define;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Command {
    Build,
    Run,
    Check,
    Fmt,
    Test,
    /// `tn lint <LINT> <FILE>` (Phase 40: `trusted`).
    Lint,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Backend {
    C,
    Llvm,
}

#[derive(Clone, Debug)]
pub struct Options {
    pub command: Command,
    pub backend: Backend,
    pub toolchain: link::toolchain::Toolchain,
    pub input: Option<String>,
    pub output: Option<String>,
    pub emit_tokens: bool,
    pub emit_ast: bool,
    pub emit_hir: bool,
    pub emit_mir: bool,
    /// `--emit-resolution`: print the resolved module/definition map (A02-08).
    pub emit_resolution: bool,
    /// `--emit-alias`: print the alias analysis' effect summaries (A23-04).
    pub emit_alias: bool,
    pub emit_loops: bool,
    /// `--explain-parallel`: print each `parallel` region's static DAG (Phase 47
    /// increment J, design §55).
    pub explain_parallel: bool,
    /// `--parallel=<mode>`: the executor mode (Phase 47 §40, increment J). v1 names one
    /// mode, `deterministic`, which asks for the canonical deterministic schedule:
    /// source-order topological execution with one accumulation view per reducer, run on
    /// **one** participating slot (design §46). The default build already takes that
    /// schedule because concurrent dispatch is opt-in through `TN_PARALLEL_WORKERS`; the
    /// flag makes the request explicit and overrides an ambient `TN_PARALLEL_WORKERS`, so
    /// `tn run --parallel=deterministic` is serial even on a host that opted in (A47-03).
    /// A mode the build does not name is a command-line error rather than an ignored
    /// request (contrast E4713, where a requested capability cannot be provided at all).
    pub parallel_deterministic: bool,
    pub emit_c: bool,
    pub emit_llvm: bool,
    /// Phase 53 I4a: print the `.tnabi` manifest of the public library; a
    /// build also writes it beside the product.
    pub emit_abi: bool,
    /// `--abi-baseline PATH` (Phase 53 §2.29): the baseline manifest the build compares with.
    pub abi_baseline: Option<String>,
    /// Phase 53: link a shared library (no `main`; the public thunks and the
    /// descriptor are exported). LLVM backend only.
    pub shared: bool,
    /// `--emit-build-graph`: print the default Phase 44 `BuildGraph` dump.
    pub emit_build_graph: bool,
    /// `--emit-namespace-roots`: print the finalized Phase 44 `NamespaceRootTable`.
    pub emit_namespace_roots: bool,
    pub explain_memory: bool,
    pub strict_memory: bool,
    /// `--no-gc` (Phase 20 §13): the build has no collector; every construct
    /// that needs collector-managed storage is a compile error and the runtime
    /// links the `TN_NO_GC` variant. The package `semantics.no_gc` switch is the
    /// source declaration; this flag turns the mode on for the whole build.
    pub no_gc: bool,
    /// `--partial-moves`: enable Phase 28 partial field moves (`let move f =
    /// obj.f`). Default off; the form is rejected with E0012 when disabled.
    pub partial_moves: bool,
    pub opt_level: u8,
    /// `-g`: keep the debug information in an optimized build (an unoptimized build always
    /// has it); the executable gets a PDB on Windows.
    pub debug_info: bool,
    pub json: bool,
    /// `--target-cpu=<name>` (e.g. `native`).
    pub target_cpu: Option<String>,
    /// `--target-feature=+feat` / `-feat`, in order.
    pub target_features: Vec<(String, bool)>,
    /// `--target-triple=<triple>` for the emitted LLVM module.
    pub target_triple: Option<String>,
    /// `--deny-unknown-attrs`: reject attributes the compiler does not know.
    pub deny_unknown_attrs: bool,
    /// `--trusted-report`: print every `trusted` declaration (Phase 40).
    pub trusted_report: bool,
    /// `--deny-trusted`: reject any `trusted` declaration (E4013).
    pub deny_trusted: bool,
    /// `--trusted-budget <N>`: cap the number of `trusted` declarations (E4014).
    pub trusted_budget: Option<u32>,
    /// `--locked`: require `tn.lock` to match the resolved package graph
    /// (E4408/E4409).
    pub locked: bool,
    /// `--write-lock`: write/refresh `tn.lock` from the resolved graph. Only
    /// valid for `build`/`run`; `check` and the other read-only commands reject
    /// it because they must not write.
    pub write_lock: bool,
    /// `--require-hermetic`: reject non-hermetic build actions (E4428).
    pub require_hermetic: bool,
    /// `--allow-dependency-actions`: run the build actions declared by
    /// dependency packages (default: only the root package's actions run;
    /// a dependency's action is E4434).
    pub allow_dependency_actions: bool,
    /// `tn lint <LINT>`: the lint name (Phase 40: `trusted`).
    pub lint: Option<String>,
    /// `tn fmt --write`: rewrite the input file in place.
    pub write: bool,
    /// `--c-include <DIR>`: include root for integrated C imports (Phase 49C
    /// §7.5, repeatable).
    pub c_include_paths: Vec<String>,
    /// `--link <PATH>`: an extra input for the native link (an import library, shared
    /// object, archive or object file; Phase 53 section 2.28, repeatable).
    pub link_inputs: Vec<String>,
    /// `--c-define NAME[=VALUE]`: preprocessor define for integrated C imports
    /// (Phase 49C §7.6, repeatable).
    pub c_defines: Vec<(String, Option<String>)>,
    /// `--c-std <STD>`: C language standard metadata for integrated C imports.
    pub c_std: Option<String>,
    /// `--c-lang <LANG>`: C language mode metadata for integrated C imports.
    pub c_lang: Option<String>,
    /// `--c-sysroot <DIR>`: an additional declared header root (a system
    /// include root) for integrated C imports (Phase 49C §7.5/§7.6). It is both
    /// a capability (headers under it are declared inputs) and a quoted-include
    /// search root, and it participates in the generator cache key.
    pub c_sysroot: Option<String>,
    /// The flags of `tn test` for native tests (Phase 44 section 25 item 5).
    pub test: TestOptions,
    /// Keep `@test` bodies during analysis, as the native test runner does.
    pub keep_native_tests: bool,
}

/// `tn test` options for native tests.
#[derive(Clone, Debug, Default)]
pub struct TestOptions {
    /// An implicit package falls back to its tests directory for directive tests.
    pub implicit_package: bool,
    /// Compiler-owned identity of source bytes before appending a native harness.
    pub coverage_origin: Option<codegen_llvm::CoverageOrigin>,
    /// `--coverage <report>`: measured LLVM/O0 executable-line coverage.
    pub coverage: Option<String>,
    /// `--list`: print the selected tests and exit.
    pub list: bool,
    /// `--filter <text>`: substring of the display name.
    pub filter: Option<String>,
    /// `--exact`: the filter is the whole display name.
    pub exact: bool,
    /// `--skip <text>` (repeatable).
    pub skip: Vec<String>,
    /// `--test-jobs <n>`.
    pub jobs: Option<usize>,
    /// `--test-timeout <seconds>`.
    pub timeout: Option<u64>,
    /// `--no-capture`: stream the child output (serializes the run).
    pub no_capture: bool,
    /// `--no-run`: build the tests and stop.
    pub no_run: bool,
    /// `tests.timeout` of the package manifest (Phase 44 rev 32); below the flag and the variable.
    pub manifest_timeout: Option<u64>,
    /// The worker count the manifest asks for (`tests.test_mode` / `tests.max_threads`); below
    /// the flag and `TN_TEST_JOBS`.
    pub manifest_jobs: Option<usize>,
}

impl Default for Options {
    fn default() -> Options {
        Options {
            command: Command::Check,
            backend: Backend::Llvm,
            toolchain: link::toolchain::Toolchain::Clang,
            input: None,
            output: None,
            emit_tokens: false,
            emit_ast: false,
            emit_hir: false,
            emit_mir: false,
            emit_resolution: false,
            emit_alias: false,
            emit_loops: false,
            explain_parallel: false,
            parallel_deterministic: false,
            emit_c: false,
            emit_llvm: false,
            emit_abi: false,
            abi_baseline: None,
            shared: false,
            emit_build_graph: false,
            emit_namespace_roots: false,
            explain_memory: false,
            strict_memory: false,
            no_gc: false,
            partial_moves: false,
            opt_level: 0,
            debug_info: false,
            json: false,
            target_cpu: None,
            target_features: Vec::new(),
            target_triple: None,
            deny_unknown_attrs: false,
            trusted_report: false,
            deny_trusted: false,
            trusted_budget: None,
            locked: false,
            write_lock: false,
            require_hermetic: false,
            allow_dependency_actions: false,
            lint: None,
            write: false,
            c_include_paths: Vec::new(),
            link_inputs: Vec::new(),
            c_defines: Vec::new(),
            c_std: None,
            c_lang: None,
            c_sysroot: None,
            test: TestOptions::default(),
            keep_native_tests: false,
        }
    }
}

pub const USAGE: &str = "\
tn — the TypedNative compiler

USAGE:
    tn <COMMAND> [OPTIONS] [FILE]
    Inside a package, omit FILE to use src/main.tn or src/lib.tn.

COMMANDS:
    doctor   Check the native toolchain (tn doctor [--json] [--verbose])
    cache    Inspect or clear incremental entries (tn cache stats | clean [--dry-run])
    check    Type-check and analyze without producing an executable
    build    Compile to a native executable
    daemon   Keep the compiler warm for build and check requests on stdin
    run      Compile and run
    fmt      Format the source (`--write` to rewrite in place)
    lint     Run a lint (`tn lint trusted <FILE>`)
    test     Run package tests (outside a package, defaults to `tests`)
    translate-c   Translate a C header to TypedNative source (see below)
    gen-c-header  Emit a C header from selected `extern(C)` declarations (alias: emit-c-header)
    abi           Dump or diff Public ABI manifests (`tn abi dump|diff`)
    init          Create a package (`tn init [--lib | --template ID] [--minimal] [--name NAME] [DIR]`)
    explain       Explain a diagnostic code (`tn explain E0301` or `--list`)

C INTEROPERABILITY (own argument grammars):
    tn translate-c HEADER [--target TARGET] [-I DIR] [-D NAME[=VALUE]] [-U NAME]
                     [--sysroot DIR] [--std C11] [--lang c] [--clang TOOL] [-o out.tn]
                     [--json]
    tn gen-c-header FILE [--target TARGET] [-o out.h] [--json]
        (selection: every top-level `extern(C)` declaration in FILE, reported on stderr)

OPTIONS:
    --release            Compile with -O2
    -o <PATH>            Output path for the produced executable
                         (default: <package>/target/<debug|release>/<stem>.exe;
                         <stem>.exe in the working directory outside a package)
    --write              (fmt) rewrite the input file in place
    --emit-tokens        Print the token stream
    --emit-ast           Print the abstract syntax tree
    --emit-hir           Print the high-level IR
    --emit-mir           Print the mid-level IR
    --emit-resolution    Print the resolved module/definition map
    --emit-alias         Print the alias analysis' effect summaries
    --emit-loops         Print the loop analysis (loops + vectorization verdict)
    --explain-parallel   Explain each `parallel` region's static DAG
    --parallel=<mode>     Executor mode; v1 names `deterministic` (one slot, overrides
                          TN_PARALLEL_WORKERS)
    --emit-c             Print generated C
    --emit-llvm          Print generated LLVM IR
    --shared             Build a shared library (.dll/.so/.dylib) with no `main` (LLVM)
    --emit-abi           Print the Public ABI manifest (`.tnabi`); `build` also writes it
                          beside the product
    --abi-baseline <PATH>  Compare the built library's Public ABI with a baseline `.tnabi`; the same
                          family and major with any difference is E5314
    --emit-build-graph   Print the default `BuildGraph` (debug)
    --emit-namespace-roots  Print the finalized `NamespaceRootTable` (debug)
    --explain-memory     Explain storage decisions
    --keep-native-tests  Include native test bodies in check, build or run
    --strict-memory      Forbid implicit GC fallback
    --no-gc              Collector-free mode: E2004/E2005 for collector-backed constructs
    --partial-moves      Enable partial field moves (`let move f = obj.f`)
    --backend <c|llvm>   Code generation backend (default: llvm; c is frozen and may diverge)
    -O[0-2]              Optimization level
    --target-cpu <CPU>   Target CPU (e.g. `native`)
    --target-feature <+F|-F>  Enable/disable a target feature (repeatable)
    --toolchain <NAME>   Native compiler for build/run/test: clang, zig or llvm-mingw
    --target-triple <T>  LLVM target triple for the emitted module (x86_64/aarch64)
    --deny-unknown-attrs Reject attributes the compiler does not know (E3204)
    --trusted-report     List every `trusted` declaration
    --deny-trusted       Reject any `trusted` declaration (E4013)
    --trusted-budget <N> Cap the number of `trusted` declarations (E4014)
    --locked             Require `tn.lock` to match the resolved graph (E4408/E4409)
    --write-lock         Write/refresh `tn.lock` (only `build`/`run`)
    --require-hermetic   Reject non-hermetic build actions (E4428)
    --allow-dependency-actions
                         Run build actions declared by dependency packages
                         (default: only the root package's actions run, E4434)
    --link <PATH>        Extra native link input: import library, shared object, archive
                         or object (repeatable)
    --c-include <DIR>    Include root for integrated C imports (repeatable)
    --c-define <NAME[=V]>  Preprocessor define for integrated C imports (repeatable)
    --c-std <STD>        C standard metadata for integrated C imports
    --c-lang <LANG>      C language mode metadata for integrated C imports
    --c-sysroot <DIR>    System header root for integrated C imports
    --list               (`tn test`) List the native tests and exit
    --filter <TEXT>      (`tn test`) Run the native tests whose name contains TEXT
    --exact              (`tn test`) --filter must equal the whole name
    --skip <TEXT>        (`tn test`) Skip the tests whose name contains TEXT (repeatable)
    --test-jobs <N>      (`tn test`) Parallel test processes (default: TN_TEST_JOBS or min(cores, 16))
    --test-timeout <S>   (`tn test`) Per-test timeout in seconds (default 60; TN_TEST_TIMEOUT)
    --no-capture         (`tn test`) Stream the child output; runs the tests serially
    --no-run             (`tn test`) Build the native tests and stop
    --coverage <REPORT>  (`tn test`) Measure LLVM/O0 executable-line coverage
    --json               Render diagnostics as JSON
    -h, --help           Print this help
    -V, --version        Print the version
";

// Splits a `NAME` or `NAME=VALUE` C define (Phase 49C §7.6).

/// Flags the chosen command never consumes (CR-driver-13). `parse` validates
/// flag *shape*, not flag/command compatibility, so a run used to accept
/// `tn check -o out.exe` and never mention that the path was ignored. These are
/// warnings: the run's result is still meaningful, but the user asked for
/// something that cannot take effect.
pub fn compatibility_warnings(opts: &Options) -> Vec<String> {
    let emit_flags = [
        (opts.emit_tokens, "--emit-tokens"),
        (opts.emit_ast, "--emit-ast"),
        (opts.emit_hir, "--emit-hir"),
        (opts.emit_mir, "--emit-mir"),
        (opts.emit_resolution, "--emit-resolution"),
        (opts.emit_alias, "--emit-alias"),
        (opts.emit_loops, "--emit-loops"),
        (opts.emit_c, "--emit-c"),
        (opts.emit_llvm, "--emit-llvm"),
        (opts.emit_abi, "--emit-abi"),
        (opts.emit_build_graph, "--emit-build-graph"),
        (opts.emit_namespace_roots, "--emit-namespace-roots"),
        (opts.explain_parallel, "--explain-parallel"),
        (opts.explain_memory, "--explain-memory"),
    ];
    let emit_requested: Vec<&str> = emit_flags
        .iter()
        .filter(|(set, _)| *set)
        .map(|(_, name)| *name)
        .collect();
    let mut warnings = Vec::new();
    match opts.command {
        Command::Fmt => {
            if !emit_requested.is_empty() {
                warnings.push(format!("{} ignored by `tn fmt`", emit_requested.join(", ")));
            }
            if opts.output.is_some() {
                warnings.push(
                    "`-o` is ignored by `tn fmt`; use `--write` to rewrite the input".to_string(),
                );
            }
        }
        Command::Check => {
            if opts.abi_baseline.is_some() {
                warnings.push(
                    "`--abi-baseline` is ignored by `tn check` (the major bump is enforced by a build)"
                        .to_string(),
                );
            }
            if opts.output.is_some() {
                warnings
                    .push("`-o` is ignored by `tn check` (it writes no executable)".to_string());
            }
            if opts.backend == Backend::C && !opts.emit_c {
                warnings.push(
                    "`--backend c` has no effect on `tn check` without `--emit-c`".to_string(),
                );
            }
        }
        Command::Lint => {
            if opts.json {
                warnings.push(
                    "`--json` has no effect on `tn lint` (its report is plain text)".to_string(),
                );
            }
        }
        Command::Test => {
            if !emit_requested.is_empty() {
                warnings.push(format!(
                    "{} ignored by `tn test`",
                    emit_requested.join(", ")
                ));
            }
        }
        Command::Build | Command::Run => {}
    }
    warnings
}

/// Resolve only omitted inputs. Stay in the owning package, even in a workspace.
fn default_input(opts: &mut Options) -> Result<String, String> {
    let root = pkg::package_root_for(None);
    if !root.join("package.tn.json").is_file() {
        return if opts.command == Command::Test {
            Ok("tests".into())
        } else {
            Err("no input file given. Pass a .tn file or create a package with `tn init`".into())
        };
    }
    let input = if opts.command == Command::Test {
        opts.test.implicit_package = true;
        root
    } else {
        if opts.command == Command::Lint && opts.lint.is_none() {
            opts.lint = Some("trusted".into());
        }
        let main = root.join("src/main.tn");
        let lib = root.join("src/lib.tn");
        if main.is_file() {
            main
        } else if lib.is_file() {
            if opts.command == Command::Run {
                return Err("library package has no src/main.tn. Use `tn check` or pass an executable .tn file".into());
            }
            lib
        } else {
            return Err(format!(
                "no src/main.tn or src/lib.tn in `{}`. Pass the entry file explicitly",
                root.display()
            ));
        }
    };
    input
        .into_os_string()
        .into_string()
        .map_err(|_| "package path is not UTF-8".into())
}

/// Parses `args` (excluding the program name). Returns `Err(message)` on a
/// malformed command line.
pub fn parse(args: &[String]) -> Result<Options, String> {
    let mut selection = None;
    let mut opts = Options::default();
    let mut command_seen = false;
    let mut i = 0;

    while i < args.len() {
        let arg = args[i].as_str();
        match arg {
            "-h" | "--help" => return Err("help requested".to_string()),
            "-V" | "--version" => return Err("version requested".to_string()),
            "check" | "build" | "run" | "fmt" | "test" | "lint" if !command_seen => {
                opts.command = match arg {
                    "check" => Command::Check,
                    "build" => Command::Build,
                    "run" => Command::Run,
                    "fmt" => Command::Fmt,
                    "test" => Command::Test,
                    "lint" => Command::Lint,
                    _ => unreachable!(),
                };
                command_seen = true;
            }
            "--write" => opts.write = true,
            "--coverage" => {
                i += 1;
                opts.test.coverage = Some(
                    args.get(i)
                        .ok_or("`--coverage` requires a report path")?
                        .clone(),
                );
            }
            "-o" => {
                i += 1;
                let value = args
                    .get(i)
                    .ok_or_else(|| "`-o` requires a path argument".to_string())?;
                opts.output = Some(value.clone());
            }
            "--emit-tokens" => opts.emit_tokens = true,
            "--emit-ast" => opts.emit_ast = true,
            "--emit-hir" => opts.emit_hir = true,
            "--emit-mir" => opts.emit_mir = true,
            "--emit-resolution" => opts.emit_resolution = true,
            "--emit-alias" => opts.emit_alias = true,
            "--emit-loops" => opts.emit_loops = true,
            "--explain-parallel" => opts.explain_parallel = true,
            "--emit-c" => opts.emit_c = true,
            "--emit-llvm" => opts.emit_llvm = true,
            "--emit-abi" => opts.emit_abi = true,
            "--shared" => opts.shared = true,
            "--emit-build-graph" => opts.emit_build_graph = true,
            "--emit-namespace-roots" => opts.emit_namespace_roots = true,
            "--explain-memory" => opts.explain_memory = true,
            "--keep-native-tests" => opts.keep_native_tests = true,
            "--strict-memory" => opts.strict_memory = true,
            "--no-gc" => opts.no_gc = true,
            "--partial-moves" => opts.partial_moves = true,
            "--json" => opts.json = true,
            "--deny-unknown-attrs" => opts.deny_unknown_attrs = true,
            "--trusted-report" => opts.trusted_report = true,
            "--deny-trusted" => opts.deny_trusted = true,
            "--locked" => opts.locked = true,
            "--write-lock" => opts.write_lock = true,
            "--require-hermetic" => opts.require_hermetic = true,
            "--allow-dependency-actions" => opts.allow_dependency_actions = true,
            "--list" => opts.test.list = true,
            "--exact" => opts.test.exact = true,
            "--no-capture" => opts.test.no_capture = true,
            "--no-run" => opts.test.no_run = true,
            "--filter" | "--skip" | "--test-jobs" | "--test-timeout" => {
                i += 1;
                let value = args
                    .get(i)
                    .ok_or_else(|| format!("`{arg}` requires a value"))?;
                match arg {
                    "--filter" => opts.test.filter = Some(value.clone()),
                    "--skip" => opts.test.skip.push(value.clone()),
                    "--test-jobs" => {
                        opts.test.jobs =
                            Some(value.parse().map_err(|_| {
                                "`--test-jobs` takes a positive integer".to_string()
                            })?)
                    }
                    _ => {
                        opts.test.timeout = Some(value.parse().map_err(|_| {
                            "`--test-timeout` takes a number of seconds".to_string()
                        })?)
                    }
                }
            }
            _ if arg.starts_with("--parallel=") => {
                let mode = &arg["--parallel=".len()..];
                // Design §40 names one mode. An unknown one is rejected rather than
                // ignored: the schedule it asks for is the only mode this build names.
                if mode != "deterministic" {
                    return Err(format!(
                        "unknown `--parallel` mode `{mode}` (this build names `deterministic`)"
                    ));
                }
                opts.parallel_deterministic = true;
            }
            _ if arg.starts_with("--abi-baseline=") => {
                opts.abi_baseline = Some(arg["--abi-baseline=".len()..].to_string());
            }
            "--abi-baseline" => {
                i += 1;
                let value = args
                    .get(i)
                    .ok_or_else(|| "`--abi-baseline` requires a path".to_string())?;
                opts.abi_baseline = Some(value.clone());
            }
            _ if arg.starts_with("--link=") => {
                opts.link_inputs.push(arg["--link=".len()..].to_string());
            }
            "--link" => {
                i += 1;
                let value = args
                    .get(i)
                    .ok_or_else(|| "`--link` requires a path".to_string())?;
                opts.link_inputs.push(value.clone());
            }
            _ if arg.starts_with("--c-include=") => {
                opts.c_include_paths
                    .push(arg["--c-include=".len()..].to_string());
            }
            "--c-include" => {
                i += 1;
                let value = args
                    .get(i)
                    .ok_or_else(|| "`--c-include` requires a directory".to_string())?;
                opts.c_include_paths.push(value.clone());
            }
            _ if arg.starts_with("--c-define=") => {
                opts.c_defines
                    .push(parse_define(&arg["--c-define=".len()..]));
            }
            "--c-define" => {
                i += 1;
                let value = args
                    .get(i)
                    .ok_or_else(|| "`--c-define` requires a value".to_string())?;
                opts.c_defines.push(parse_define(value));
            }
            _ if arg.starts_with("--c-std=") => {
                opts.c_std = Some(arg["--c-std=".len()..].to_string());
            }
            "--c-std" => {
                i += 1;
                let value = args
                    .get(i)
                    .ok_or_else(|| "`--c-std` requires a value".to_string())?;
                opts.c_std = Some(value.clone());
            }
            _ if arg.starts_with("--c-lang=") => {
                opts.c_lang = Some(arg["--c-lang=".len()..].to_string());
            }
            "--c-lang" => {
                i += 1;
                let value = args
                    .get(i)
                    .ok_or_else(|| "`--c-lang` requires a value".to_string())?;
                opts.c_lang = Some(value.clone());
            }
            _ if arg.starts_with("--c-sysroot=") => {
                opts.c_sysroot = Some(arg["--c-sysroot=".len()..].to_string());
            }
            "--c-sysroot" => {
                i += 1;
                let value = args
                    .get(i)
                    .ok_or_else(|| "`--c-sysroot` requires a directory".to_string())?;
                opts.c_sysroot = Some(value.clone());
            }
            "--trusted-budget" => {
                i += 1;
                let value = args
                    .get(i)
                    .ok_or_else(|| "`--trusted-budget` requires a value".to_string())?;
                opts.trusted_budget = Some(
                    value
                        .parse::<u32>()
                        .map_err(|_| format!("invalid `--trusted-budget` value `{value}`"))?,
                );
            }
            "--backend" => {
                i += 1;
                let value = args
                    .get(i)
                    .ok_or_else(|| "`--backend` requires a value (`c` or `llvm`)".to_string())?;
                opts.backend = match value.as_str() {
                    "c" => Backend::C,
                    "llvm" => Backend::Llvm,
                    other => return Err(format!("unknown backend `{other}`")),
                };
            }
            "-g" => opts.debug_info = true,
            "-O" | "--release" => opts.opt_level = 2,
            "-O0" => opts.opt_level = 0,
            "-O1" => opts.opt_level = 1,
            "-O2" => opts.opt_level = 2,
            _ if arg == "--toolchain" || arg.starts_with("--toolchain=") => {
                let value = if let Some(name) = arg.strip_prefix("--toolchain=") {
                    name
                } else {
                    i += 1;
                    args.get(i).ok_or("--toolchain requires a value")?.as_str()
                };
                if selection.replace(value).is_some() {
                    return Err("duplicate --toolchain".into());
                }
            }
            _ if arg.starts_with("--target-triple=") => {
                opts.target_triple = Some(arg["--target-triple=".len()..].to_string());
            }
            "--target-triple" => {
                i += 1;
                let value = args
                    .get(i)
                    .ok_or_else(|| "`--target-triple` requires a value".to_string())?;
                opts.target_triple = Some(value.clone());
            }
            _ if arg.starts_with("--target-cpu=") => {
                opts.target_cpu = Some(arg["--target-cpu=".len()..].to_string());
            }
            "--target-cpu" => {
                i += 1;
                let value = args
                    .get(i)
                    .ok_or_else(|| "`--target-cpu` requires a value".to_string())?;
                opts.target_cpu = Some(value.clone());
            }
            _ if arg.starts_with("--target-feature=") => {
                let value = &arg["--target-feature=".len()..];
                let (enabled, name) = match value.strip_prefix('+') {
                    Some(n) => (true, n),
                    None => match value.strip_prefix('-') {
                        Some(n) => (false, n),
                        None => (true, value),
                    },
                };
                opts.target_features.push((name.to_string(), enabled));
            }
            "--target-feature" => {
                i += 1;
                let value = args
                    .get(i)
                    .ok_or_else(|| "`--target-feature` requires a value".to_string())?;
                let (enabled, name) = match value.strip_prefix('+') {
                    Some(n) => (true, n),
                    None => match value.strip_prefix('-') {
                        Some(n) => (false, n),
                        None => (true, value.as_str()),
                    },
                };
                opts.target_features.push((name.to_string(), enabled));
            }
            _ if arg.starts_with('-') => {
                return Err(format!("unknown option `{arg}`"));
            }
            _ => {
                if opts.command == Command::Lint && opts.lint.is_none() {
                    opts.lint = Some(arg.to_string());
                } else if opts.input.is_some() {
                    return Err(format!("unexpected extra input `{arg}`"));
                } else {
                    opts.input = Some(arg.to_string());
                }
            }
        }
        i += 1;
    }

    if opts.keep_native_tests
        && !matches!(opts.command, Command::Check | Command::Build | Command::Run)
    {
        return Err("`--keep-native-tests` is only valid for `check`, `build` or `run`".into());
    }
    if opts.input.is_none() {
        if !command_seen {
            return Err("no input file given".to_string());
        }
        opts.input = Some(default_input(&mut opts)?);
    }
    if opts.write_lock && !matches!(opts.command, Command::Build | Command::Run) {
        return Err(
            "`--write-lock` is only valid for `build`/`run` (it writes the filesystem)".to_string(),
        );
    }
    if opts.test.coverage.is_some() && opts.command != Command::Test {
        return Err("`--coverage` is only valid for `test`".into());
    }
    if matches!(opts.command, Command::Build | Command::Run | Command::Test) {
        opts.toolchain = link::toolchain::Toolchain::select(selection)?;
        opts.target_triple = opts.toolchain.target(opts.target_triple.as_deref())?;
        if opts.toolchain != link::toolchain::Toolchain::Clang {
            if opts.shared {
                return Err("shared libraries require --toolchain clang in this SDK".into());
            }
            if matches!(opts.command, Command::Run | Command::Test)
                && !opts
                    .target_triple
                    .as_deref()
                    .unwrap_or_default()
                    .contains(std::env::consts::OS)
            {
                return Err(format!(
                    "tn {} requires a native target. Use tn build to cross-compile",
                    if opts.command == Command::Test {
                        "test"
                    } else {
                        "run"
                    }
                ));
            }
        }
    } else if selection.is_some() {
        return Err("--toolchain requires build, run or test".into());
    }
    Ok(opts)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn parses_target_and_opt() {
        let opts = parse(&args(&[
            "build",
            "-O2",
            "--target-cpu=native",
            "--target-feature=+avx2",
            "--target-feature=-fma",
            "a.tn",
        ]))
        .unwrap();
        assert_eq!(opts.opt_level, 2);
        assert_eq!(opts.target_cpu.as_deref(), Some("native"));
        assert_eq!(
            opts.target_features,
            vec![("avx2".to_string(), true), ("fma".to_string(), false)]
        );
    }

    #[test]
    fn parses_the_parallel_mode() {
        // Phase 47 §40: v1 names one executor mode, and a mode the build does not name is
        // a command-line error rather than a silently ignored request.
        let opts = parse(&args(&["check", "--parallel=deterministic", "a.tn"])).unwrap();
        assert!(opts.parallel_deterministic);

        let plain = parse(&args(&["check", "a.tn"])).unwrap();
        assert!(!plain.parallel_deterministic);

        let err = parse(&args(&["check", "--parallel=work-stealing", "a.tn"])).unwrap_err();
        assert!(err.contains("unknown `--parallel` mode"), "{err}");
    }

    #[test]
    fn parses_c_import_options() {
        let opts = parse(&args(&[
            "check",
            "--c-include=headers",
            "--c-include",
            "vendor/include",
            "--c-define",
            "FOO=1",
            "--c-define=BAR",
            "--c-std",
            "c17",
            "--c-lang=c",
            "--c-sysroot=/opt/sysroot",
            "a.tn",
        ]))
        .unwrap();
        assert_eq!(
            opts.c_include_paths,
            vec!["headers".to_string(), "vendor/include".to_string()]
        );
        assert_eq!(
            opts.c_defines,
            vec![
                ("FOO".to_string(), Some("1".to_string())),
                ("BAR".to_string(), None),
            ]
        );
        assert_eq!(opts.c_std.as_deref(), Some("c17"));
        assert_eq!(opts.c_lang.as_deref(), Some("c"));
        assert_eq!(opts.c_sysroot.as_deref(), Some("/opt/sysroot"));
    }

    #[test]
    fn parses_deny_unknown_attrs() {
        let opts = parse(&args(&["check", "--deny-unknown-attrs", "a.tn"])).unwrap();
        assert!(opts.deny_unknown_attrs);
    }

    #[test]
    fn parses_lint_trusted() {
        let opts = parse(&args(&["lint", "trusted", "a.tn"])).unwrap();
        assert_eq!(opts.command, Command::Lint);
        assert_eq!(opts.lint.as_deref(), Some("trusted"));
        assert_eq!(opts.input.as_deref(), Some("a.tn"));
    }

    #[test]
    fn parses_trusted_tooling() {
        let opts = parse(&args(&[
            "check",
            "--trusted-report",
            "--deny-trusted",
            "--trusted-budget",
            "3",
            "a.tn",
        ]))
        .unwrap();
        assert!(opts.trusted_report);
        assert!(opts.deny_trusted);
        assert_eq!(opts.trusted_budget, Some(3));
    }

    #[test]
    fn rejects_bad_trusted_budget() {
        assert!(parse(&args(&["check", "--trusted-budget", "x", "a.tn"])).is_err());
    }

    #[test]
    fn parses_locked() {
        let opts = parse(&args(&["build", "--locked", "a.tn"])).unwrap();
        assert!(opts.locked);
        let opts = parse(&args(&["check", "a.tn"])).unwrap();
        assert!(!opts.locked);
    }

    #[test]
    fn write_lock_requires_build_or_run() {
        let opts = parse(&args(&["build", "--write-lock", "a.tn"])).unwrap();
        assert!(opts.write_lock);
        let opts = parse(&args(&["run", "--write-lock", "a.tn"])).unwrap();
        assert!(opts.write_lock);
        // `check` and the other commands must not write the filesystem.
        assert!(parse(&args(&["check", "--write-lock", "a.tn"])).is_err());
        assert!(parse(&args(&["test", "--write-lock"])).is_err());
        assert!(parse(&args(&["fmt", "--write-lock", "a.tn"])).is_err());
    }

    #[test]
    fn parses_emit_build_graph() {
        let opts = parse(&args(&["check", "--emit-build-graph", "a.tn"])).unwrap();
        assert!(opts.emit_build_graph);
        let opts = parse(&args(&["check", "a.tn"])).unwrap();
        assert!(!opts.emit_build_graph);
    }

    #[test]
    fn parses_emit_namespace_roots() {
        let opts = parse(&args(&["check", "--emit-namespace-roots", "a.tn"])).unwrap();
        assert!(opts.emit_namespace_roots);
        let opts = parse(&args(&["check", "a.tn"])).unwrap();
        assert!(!opts.emit_namespace_roots);
    }

    #[test]
    fn parses_require_hermetic() {
        let opts = parse(&args(&["build", "--require-hermetic", "a.tn"])).unwrap();
        assert!(opts.require_hermetic);
        let opts = parse(&args(&["check", "a.tn"])).unwrap();
        assert!(!opts.require_hermetic);
    }

    #[test]
    fn tests_select_the_native_toolchain() {
        let opts = parse(&args(&["test", "--toolchain=zig", "a.tn"])).unwrap();
        assert_eq!(opts.toolchain, link::toolchain::Toolchain::Zig);
        assert!(opts.target_triple.unwrap().contains(std::env::consts::OS));
        let foreign = if cfg!(windows) {
            "x86_64-unknown-linux-gnu"
        } else {
            "x86_64-w64-windows-gnu"
        };
        assert!(parse(&args(&[
            "test",
            "--toolchain=zig",
            "--target-triple",
            foreign,
            "a.tn"
        ]))
        .is_err());
    }

    #[test]
    fn toolchain_selects_abi_before_analysis() {
        let windows = "x86_64-w64-windows-gnu";
        for kind in ["zig", "llvm-mingw"] {
            let opts = parse(&args(&[
                "build",
                "--target-triple",
                windows,
                "--toolchain",
                kind,
                "a.tn",
            ]))
            .unwrap();
            assert_eq!(opts.target_triple.as_deref(), Some(windows));
        }
        let opts = parse(&args(&["build", "--toolchain=clang", "a.tn"])).unwrap();
        assert!(opts.target_triple.is_none());
        for invalid in [
            &[
                "build",
                "--toolchain=zig",
                "--target-triple=x86_64-pc-windows-msvc",
                "a.tn",
            ][..],
            &[
                "build",
                "--toolchain=llvm-mingw",
                "--target-triple=x86_64-unknown-linux-gnu",
                "a.tn",
            ],
            &["build", "--toolchain=clang", "--toolchain=zig", "a.tn"],
            &["check", "--toolchain=zig", "a.tn"],
            &["build", "a.tn", "--toolchain"],
        ] {
            assert!(parse(&args(invalid)).is_err(), "{invalid:?}");
        }
    }

    #[test]
    fn parses_target_triple() {
        let opts = parse(&args(&[
            "check",
            "--target-triple=x86_64-unknown-linux-gnu",
            "a.tn",
        ]))
        .unwrap();
        assert_eq!(
            opts.target_triple.as_deref(),
            Some("x86_64-unknown-linux-gnu")
        );
    }

    #[test]
    fn parses_check_with_file() {
        let opts = parse(&args(&["check", "a.tn"])).unwrap();
        assert_eq!(opts.command, Command::Check);
        assert_eq!(opts.input.as_deref(), Some("a.tn"));
    }

    #[test]
    fn parses_flags() {
        let opts = parse(&args(&[
            "build",
            "--strict-memory",
            "-O2",
            "--json",
            "a.tn",
        ]))
        .unwrap();
        assert_eq!(opts.command, Command::Build);
        assert!(opts.strict_memory);
        assert_eq!(opts.opt_level, 2);
        assert!(opts.json);
    }

    #[test]
    fn parses_partial_moves() {
        let opts = parse(&args(&["check", "--partial-moves", "a.tn"])).unwrap();
        assert!(opts.partial_moves);
        let opts = parse(&args(&["check", "a.tn"])).unwrap();
        assert!(!opts.partial_moves);
    }

    #[test]
    fn keeping_native_test_bodies_is_opt_in() {
        for command in ["check", "build", "run"] {
            assert!(!parse(&args(&[command, "a.tn"])).unwrap().keep_native_tests);
            assert!(
                parse(&args(&[command, "--keep-native-tests", "a.tn"]))
                    .unwrap()
                    .keep_native_tests
            );
        }
        for command in ["fmt", "lint", "test"] {
            let err = parse(&args(&[command, "--keep-native-tests", "a.tn"])).unwrap_err();
            assert!(err.contains("--keep-native-tests"), "{err}");
        }
    }

    #[test]
    fn parses_no_gc() {
        let opts = parse(&args(&["build", "--no-gc", "a.tn"])).unwrap();
        assert!(opts.no_gc);
        let opts = parse(&args(&["check", "a.tn"])).unwrap();
        assert!(!opts.no_gc);
    }

    #[test]
    fn parses_backend_flag() {
        let opts = parse(&args(&["build", "--backend", "c", "a.tn"])).unwrap();
        assert_eq!(opts.backend, Backend::C);
        let opts = parse(&args(&["build", "--backend", "llvm", "a.tn"])).unwrap();
        assert_eq!(opts.backend, Backend::Llvm);
        assert!(parse(&args(&["build", "--backend", "wat", "a.tn"])).is_err());
    }

    #[test]
    fn parses_fmt() {
        let opts = parse(&args(&["fmt", "a.tn"])).unwrap();
        assert_eq!(opts.command, Command::Fmt);
        let opts = parse(&args(&["fmt", "--write", "a.tn"])).unwrap();
        assert!(opts.write);
    }

    #[test]
    fn test_command_defaults_to_tests_dir() {
        let opts = parse(&args(&["test"])).unwrap();
        assert_eq!(opts.command, Command::Test);
        assert_eq!(opts.input.as_deref(), Some("tests"));
        let opts = parse(&args(&["test", "my/tests"])).unwrap();
        assert_eq!(opts.input.as_deref(), Some("my/tests"));
    }

    #[test]
    fn output_flag_requires_value() {
        assert!(parse(&args(&["build", "a.tn", "-o"])).is_err());
    }

    #[test]
    fn unknown_flag_rejected() {
        assert!(parse(&args(&["check", "--nope", "a.tn"])).is_err());
    }

    /// CR-driver-13: a flag the command never consumes is reported, and a
    /// compatible combination is not.
    #[test]
    fn incompatible_flags_are_reported() {
        let mut opts = parse(&args(&["check", "-o", "out.exe", "a.tn"])).unwrap();
        let warnings = compatibility_warnings(&opts);
        assert!(
            warnings
                .iter()
                .any(|warning| warning.contains("`-o` is ignored by `tn check`")),
            "{warnings:?}"
        );
        // `--backend c` only matters for an emit; with `--emit-c` it is silent.
        opts.backend = Backend::C;
        assert!(compatibility_warnings(&opts)
            .iter()
            .any(|warning| warning.contains("--backend c")));
        opts.emit_c = true;
        assert!(!compatibility_warnings(&opts)
            .iter()
            .any(|warning| warning.contains("--backend c")));

        let fmt_opts = parse(&args(&["fmt", "--emit-mir", "a.tn"])).unwrap();
        assert!(compatibility_warnings(&fmt_opts)
            .iter()
            .any(|warning| warning.contains("--emit-mir ignored by `tn fmt`")));

        let lint = parse(&args(&["lint", "trusted", "--json", "a.tn"])).unwrap();
        assert!(compatibility_warnings(&lint)
            .iter()
            .any(|warning| warning.contains("--json")));

        // A build consumes both `-o` and `--backend`, so it is clean.
        let build = parse(&args(&["build", "-o", "out.exe", "a.tn"])).unwrap();
        assert!(compatibility_warnings(&build).is_empty());
    }

    #[test]
    fn missing_input_rejected() {
        assert!(parse(&args(&["check"])).is_err());
    }
}
