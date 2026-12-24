//! Phase 53 I4b-1 (section 2.22): the dynamic-library provider. A shared library
//! built with `--shared` is loaded by path, its descriptor validated and a public
//! symbol called, from a C host (the runtime's `tn_dl_*`) and from a TypedNative
//! host (`std.dynlib`).

use std::path::{Path, PathBuf};
use std::process::Command;

const SOURCE: &str = include_str!("public_abi_host/lib.tn");
const LOADER: &str = include_str!("public_abi_host/loader.c");

fn clang_available() -> bool {
    Command::new("clang")
        .arg("--version")
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false)
}

fn scratch(tag: &str) -> test_support::scratch::Scratch {
    test_support::scratch::Scratch::new(&format!("tn_loader_{tag}"))
}

fn lib_ext() -> &'static str {
    if cfg!(target_os = "windows") {
        "dll"
    } else if cfg!(target_os = "macos") {
        "dylib"
    } else {
        "so"
    }
}

fn tn(args: &[&std::ffi::OsStr]) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_tn"))
        .args(args)
        .output()
        .expect("run tn")
}

/// Runs `tn` with `dir` as the working directory: `tn run` publishes `<stem>.exe` there,
/// so two tests that both run a `host.tn` must not share a directory.
fn tn_in(dir: &Path, args: &[&std::ffi::OsStr]) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_tn"))
        .current_dir(dir)
        .args(args)
        .output()
        .expect("run tn")
}

/// Builds `source` as a shared library; returns its path and fingerprint (hex).
fn build_library(dir: &Path, name: &str, source: &str) -> (PathBuf, String) {
    let src = dir.join(format!("{name}.tn"));
    std::fs::write(&src, source).unwrap();
    let lib = dir.join(format!("{name}.{}", lib_ext()));
    let built = tn(&[
        "build".as_ref(),
        "--shared".as_ref(),
        src.as_os_str(),
        "-o".as_ref(),
        lib.as_os_str(),
    ]);
    assert!(
        built.status.success(),
        "{}",
        String::from_utf8_lossy(&built.stderr)
    );
    let dumped = tn(&["abi".as_ref(), "dump".as_ref(), lib.as_os_str()]);
    let fingerprint = if dumped.status.success() {
        String::from_utf8_lossy(&dumped.stdout)
            .lines()
            .find_map(|l| l.strip_prefix("fingerprint ").map(str::to_string))
            .unwrap_or_default()
    } else {
        String::new()
    };
    (lib, fingerprint)
}

#[test]
fn a_c_host_loads_validates_and_calls_a_shared_library() {
    if !clang_available() {
        eprintln!("skipped: clang is required");
        return;
    }
    let dir = scratch("c");
    let (lib, fingerprint) = build_library(&dir, "lib", SOURCE);
    let runtime = dir.join("tn_runtime.c");
    std::fs::write(&runtime, codegen_llvm::runtime_source()).unwrap();
    let loader = dir.join("loader.c");
    std::fs::write(&loader, LOADER).unwrap();
    let exe = dir.join("loader.exe");
    let compiled = Command::new("clang")
        .current_dir(&dir)
        .arg(&loader)
        .arg(&runtime)
        .args(test_support::runtime_link_args())
        .arg("-o")
        .arg(&exe)
        .output()
        .expect("run clang");
    assert!(
        compiled.status.success(),
        "{}",
        String::from_utf8_lossy(&compiled.stderr)
    );
    let run = |lib: &str, family: &str, major: &str, fp: &str, mode: &str| -> String {
        let out = Command::new(&exe)
            .args([lib, family, major, fp, mode])
            .output()
            .expect("run loader");
        String::from_utf8_lossy(&out.stdout).to_string()
    };
    let path = lib.to_string_lossy().to_string();
    let ok = run(&path, "demo.logic", "1", &fingerprint, "call");
    assert!(ok.contains("open=1 check=0"), "{ok}");
    assert!(ok.contains("add=5"), "{ok}");
    assert!(ok.contains("nope=0"), "{ok}");
    // The typed member lookup: whole-line comparison of the required text (section 2.26).
    let member = run(&path, "demo.logic", "1", "0", "member");
    for (i, want) in [
        "address",
        "mismatch",
        "undeclared",
        "address",
        "mismatch",
        "address",
    ]
    .iter()
    .enumerate()
    {
        assert!(member.contains(&format!("case{i}={want}")), "{member}");
    }
    // A zero fingerprint skips the signature comparison.
    assert!(run(&path, "demo.logic", "1", "0", "x").contains("check=0"));
    assert!(run(&path, "demo.other", "1", &fingerprint, "x").contains("check=3"));
    assert!(run(&path, "demo.logic", "2", &fingerprint, "x").contains("check=4"));
    assert!(run(&path, "demo.logic", "1", "1234", "x").contains("check=6"));
    assert!(run("no/such/library.dll", "demo.logic", "1", "0", "x").contains("open=0"));
    // A library with no public function has no descriptor.
    let (plain, _) = build_library(&dir, "plain", "function main() { print(1); }\n");
    let missing = run(&plain.to_string_lossy(), "demo.logic", "1", "0", "x");
    assert!(missing.contains("open=1 check=1"), "{missing}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_typednative_host_loads_through_std_dynlib() {
    if !clang_available() {
        eprintln!("skipped: clang is required");
        return;
    }
    let dir = scratch("tn");
    let (lib, _) = build_library(&dir, "lib", SOURCE);
    let bytes = |s: &str| {
        s.bytes()
            .map(|b| b.to_string())
            .collect::<Vec<_>>()
            .join(", ")
    };
    let path = lib.to_string_lossy().replace('\\', "/");
    let host = format!(
        r#"import std.dynlib;
import std.dynlib.LoadError;

function show(read r: Result<std.dynlib.Library, std.dynlib.LoadError>): void {{
    match (r) {{
        Ok(lib) => {{ print(1); }},
        Err(e) => {{
            match (e) {{
                .NotFound() => {{ print(2); }},
                .MissingDescriptor() => {{ print(3); }},
                .FamilyMismatch() => {{ print(4); }},
                .MajorMismatch() => {{ print(5); }},
                .SignatureMismatch() => {{ print(6); }},
                _ => {{ print(9); }},
            }}
        }},
    }}
}}

trusted function probe(): void {{
    let path: [u8; {plen}] = [{pbytes}];
    let missing: [u8; 6] = [110, 111, 112, 101, 46, 120];
    let family: [u8; 10] = [{fbytes}];
    let other: [u8; 10] = [{obytes}];
    show(std.dynlib.Library.load(address_of(path), {plen}, address_of(family), 10, 1, 0));
    show(std.dynlib.Library.load(address_of(missing), 6, address_of(family), 10, 1, 0));
    show(std.dynlib.Library.load(address_of(path), {plen}, address_of(other), 10, 1, 0));
    show(std.dynlib.Library.load(address_of(path), {plen}, address_of(family), 10, 2, 0));
    show(std.dynlib.Library.load(address_of(path), {plen}, address_of(family), 10, 1, 7));
}}

function main(): void {{
    probe();
}}
"#,
        plen = path.len(),
        pbytes = bytes(&path),
        fbytes = bytes("demo.logic"),
        obytes = bytes("demo.other"),
    );
    let host_src = dir.join("host.tn");
    std::fs::write(&host_src, host).unwrap();
    let ran = tn_in(&dir, &["run".as_ref(), host_src.as_os_str()]);
    let stdout = String::from_utf8_lossy(&ran.stdout).to_string();
    assert!(
        ran.status.success(),
        "{}{}",
        stdout,
        String::from_utf8_lossy(&ran.stderr)
    );
    assert_eq!(stdout.trim(), "12456");
    let _ = std::fs::remove_dir_all(&dir);
}

const ALLOC_SOURCE: &str = r#"class Node {
    v: i32,
    next: Node?,
}

@abi("demo.alloc", major = 1)
extern(public) function churn(read n: i32): i32 {
    let head: Node? = none;
    let i = 0;
    while (i < n) {
        head = Node(i, head);
        i = i + 1;
    }
    let count = 0;
    let cur = head;
    while (let c = cur) {
        count = count + 1;
        cur = c.next;
    }
    return count;
}
"#;

/// Phase 53 section 2.23: a library that allocates managed memory is called from
/// a host thread its runtime has never seen. The thunk initializes the library's
/// runtime on the first entry and registers the thread for the call, so the
/// collector scans the host thread's stack: with a collection at every
/// allocation (`TN_GC_THRESHOLD=1`) the live list survives.
#[test]
fn a_library_that_allocates_runs_on_an_unregistered_host_thread() {
    if !clang_available() {
        eprintln!("skipped: clang is required");
        return;
    }
    let dir = scratch("alloc");
    let (lib, _) = build_library(&dir, "churnlib", ALLOC_SOURCE);
    let runtime = dir.join("tn_runtime.c");
    std::fs::write(&runtime, codegen_llvm::runtime_source()).unwrap();
    let loader = dir.join("loader.c");
    std::fs::write(&loader, LOADER).unwrap();
    let exe = dir.join("loader.exe");
    let compiled = Command::new("clang")
        .current_dir(&dir)
        .arg(&loader)
        .arg(&runtime)
        .args(test_support::runtime_link_args())
        .arg("-o")
        .arg(&exe)
        .output()
        .expect("run clang");
    assert!(
        compiled.status.success(),
        "{}",
        String::from_utf8_lossy(&compiled.stderr)
    );
    // (threshold, n): a small pinned threshold collects at every allocation once the live list exceeds it; no
    // threshold uses the default pacing, which still collects at this size.
    for (threshold, n) in [(Some("4096"), 3000), (None, 100000)] {
        let mut command = Command::new(&exe);
        if let Some(threshold) = threshold {
            command.env("TN_GC_THRESHOLD", threshold);
        }
        let out = command
            .args([&*lib.to_string_lossy(), "demo.alloc", "1", "0", "churn"])
            .arg(n.to_string())
            .output()
            .expect("run loader");
        let stdout = String::from_utf8_lossy(&out.stdout).to_string();
        assert!(
            out.status.success(),
            "{stdout}{}",
            String::from_utf8_lossy(&out.stderr)
        );
        assert!(
            stdout.contains(&format!("churn={n}")),
            "{threshold:?}: {stdout}"
        );
        assert!(
            stdout.contains(&format!("again={}", n / 2)),
            "{threshold:?}: {stdout}"
        );
    }
    let _ = std::fs::remove_dir_all(&dir);
}

const DETACH: &str = include_str!("public_abi_host/detach.c");

/// Phase 53 section 2.25: a C host that loads the library with the platform loader
/// (no TypedNative runtime in the host), hands it objects by `move` and unloads it.
/// Each scenario returns 0 and prints a summary line, or `FAIL <line>` and a code.
fn remove_stale_detach_dirs() {
    let root = test_support::scratch::root();
    let Ok(entries) = std::fs::read_dir(&root) else {
        return;
    };
    let day = std::time::Duration::from_secs(60 * 60);
    for entry in entries.flatten() {
        let stale = entry
            .file_name()
            .to_string_lossy()
            .starts_with("tn_loader_detach-")
            && entry
                .metadata()
                .and_then(|m| m.modified())
                .ok()
                .and_then(|t| t.elapsed().ok())
                .is_some_and(|age| age > day);
        if stale {
            let _ = std::fs::remove_dir_all(entry.path());
        }
    }
}

fn run_detach(scenario: &str) -> String {
    use std::sync::OnceLock;
    static BUILT: OnceLock<Option<(PathBuf, PathBuf)>> = OnceLock::new();
    let built = BUILT.get_or_init(|| {
        if !clang_available() {
            return None;
        }
        // The build is shared by every scenario of this test process, so its
        // directory must outlive this closure. It is named by the pid because
        // `cargo nextest` runs each scenario in its own process: a shared
        // directory emptied at start would be deleted under a sibling that is
        // still using it. A directory left by an earlier run is removed once it
        // is old enough that no process can still be using it.
        remove_stale_detach_dirs();
        let dir = test_support::scratch::Scratch::new("tn_loader_detach").keep();
        let (lib, _) = build_library(&dir, "detach_lib", SOURCE);
        let src = dir.join("detach.c");
        std::fs::write(&src, DETACH).unwrap();
        let exe = dir.join("detach.exe");
        let mut cmd = Command::new("clang");
        cmd.current_dir(&dir).arg(&src).arg("-o").arg(&exe);
        if cfg!(unix) {
            cmd.args(["-ldl", "-lpthread"]);
        }
        let out = cmd.output().expect("run clang");
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        Some((lib, exe))
    });
    let Some((lib, exe)) = built else {
        return String::from("skipped");
    };
    let out = Command::new(exe)
        .env("TN_GC_THRESHOLD", "65536")
        .arg(lib)
        .arg(scenario)
        .output()
        .expect("run detach host");
    let stdout = String::from_utf8_lossy(&out.stdout).to_string();
    assert!(
        out.status.success(),
        "{scenario}: {:?}\n{stdout}{}",
        out.status.code(),
        String::from_utf8_lossy(&out.stderr)
    );
    stdout
}

#[test]
fn shutdown_releases_held_objects_newest_first_and_the_library_unloads() {
    let out = run_detach("shutdown_unload");
    assert!(
        out == "skipped" || out.contains("releases=3 order=3,2,1"),
        "{out}"
    );
}

#[test]
fn unloading_without_shutdown_releases_nothing_and_does_not_crash() {
    let out = run_detach("unload_without_shutdown");
    assert!(out == "skipped" || out.contains("releases=0"), "{out}");
}

#[test]
fn a_process_may_end_with_a_held_object_and_the_library_loaded() {
    let out = run_detach("exit_with_pending");
    assert!(out == "skipped" || out.contains("releases=0"), "{out}");
}

#[test]
fn a_library_unloaded_and_loaded_again_starts_fresh() {
    let out = run_detach("reload");
    assert!(out == "skipped" || out.contains("releases=6"), "{out}");
}

#[test]
fn the_deferred_policy_follows_the_collector_and_the_owned_policy_does_not() {
    let out = run_detach("policies");
    assert!(out == "skipped" || out.contains("owned_order=3,2"), "{out}");
}

#[test]
fn a_host_release_may_call_back_into_the_library_during_shutdown() {
    let out = run_detach("reentrant");
    assert!(out == "skipped" || out.contains("releases=4"), "{out}");
}

#[test]
fn host_threads_hand_objects_over_and_another_thread_shuts_down() {
    let out = run_detach("threads");
    assert!(out == "skipped" || out.contains("releases=880"), "{out}");
}

/// Section 2.28: a bodyless `extern(public)` function is an import resolved by the native
/// linker. The library leaves an import library beside it (Windows) and the host links it
/// with `--link`; scalars, `bool`, a record, an optional, a `Result`, a slice and an
/// interface cross through the wire projection of a public function.
#[test]
fn a_bodyless_public_import_is_linked_and_called() {
    if !clang_available() {
        eprintln!("skipped: clang is required");
        return;
    }
    let dir = scratch("import");
    let (lib, _) = build_library(&dir, "implib", SOURCE);
    // The import library of a Windows shared library; a POSIX host links the object itself.
    let import = if cfg!(windows) {
        let lib_file = lib.with_extension("lib");
        assert!(
            lib_file.exists(),
            "no import library beside {}",
            lib.display()
        );
        lib_file
    } else {
        lib.clone()
    };
    let host = r###"@repr(public)
struct Pair { a: i32, b: i64 }

@abi("demo.logic", major = 1)
extern(public) function add(read a: i32, read b: i32): i32;
@abi("demo.logic", major = 1)
extern(public) function both(read a: bool, read b: bool): bool;
@abi("demo.logic", major = 1)
extern(public) function pair_sum(read p: Pair): i64;
@abi("demo.logic", major = 1)
extern(public) function positive(read x: i32): i32?;
@abi("demo.logic", major = 1)
extern(public) function half(read x: i32): Result<i32, u8>;
@abi("demo.logic", major = 1)
extern(public) function total(read xs: Slice<i32>): i32;
@abi("demo.logic", major = 1)
extern(public) function peek_it(read c: Counter): i32;

interface Counter { @effect_ceiling("may_suspend,opaque_io", "may_suspend,opaque_io")
    function bump(write self, read by: i32): i32; @effect_ceiling("may_suspend,opaque_io", "may_suspend,opaque_io")
    function peek(read self): i32; @effect_ceiling("may_suspend,opaque_io", "may_suspend,opaque_io")
    function ready(read self): bool;
}
class Ctr implements Counter {
    n: i32,
    function bump(write self, read by: i32): i32 { self.n = self.n + by; return self.n; }
    function peek(read self): i32 { return self.n; }
    function ready(read self): bool { return self.n > 0; }
}

function main(): void {
    print(add(40, 2)); print(" "); print(both(true, false)); print(" ");
    print(pair_sum(Pair(3, 4))); print(" ");
    if (let v = positive(5)) { print(v); }
    if (let v = positive(-5)) { print("wrong"); } else { print("none"); }
    print(" ");
    match (half(8)) { Ok(v) => { print(v); }, Err(e) => { print("e"); }, }
    print(" ");
    let xs: [i32] = [1, 2, 3, 4];
    print(total(xs)); print(" ");
    let c: Counter = Ctr(9);
    print(peek_it(c));
    print("\n");
}
"###;
    let host_src = dir.join("importer.tn");
    std::fs::write(&host_src, host).unwrap();
    let ran = tn_in(
        &dir,
        &[
            "run".as_ref(),
            host_src.as_os_str(),
            "--link".as_ref(),
            import.as_os_str(),
        ],
    );
    let stdout = String::from_utf8_lossy(&ran.stdout).to_string();
    assert!(
        ran.status.success(),
        "{}{}",
        stdout,
        String::from_utf8_lossy(&ran.stderr)
    );
    assert_eq!(stdout.trim(), "42 false 7 5none 4 10 9");
    // An import whose family or major the library does not have is a link error: the
    // symbol name carries both.
    let wrong = host.replace("major = 1", "major = 2");
    let host_src = dir.join("importer_wrong.tn");
    std::fs::write(&host_src, wrong).unwrap();
    let ran = tn_in(
        &dir,
        &[
            "build".as_ref(),
            host_src.as_os_str(),
            "--link".as_ref(),
            import.as_os_str(),
        ],
    );
    assert!(!ran.status.success());
    let _ = std::fs::remove_dir_all(&dir);
}

/// Phase 53 section 2.26: the typed member lookup (`std.dynlib.bind`) and the public
/// function value built from an address (`function_at`), from a TypedNative host. Each
/// bound member is checked against the library's canonical text (the `fn` line and the
/// definitions the signature reaches) before its address becomes a callable value.
#[test]
fn a_typednative_host_binds_members_by_type_and_calls_them() {
    if !clang_available() {
        eprintln!("skipped: clang is required");
        return;
    }
    let dir = scratch("bind");
    let (lib, _) = build_library(&dir, "bindlib", SOURCE);
    let path = lib.to_string_lossy().replace('\\', "/");
    let host = format!(
        r#"import std.dynlib;
import std.dynlib.Library;
import std.dynlib.bind;
import std.dynlib.LoadError;

@repr(public, i32)
enum Mode {{ Off = 0, On = 5, Auto = 7 }}

@repr(public, i32)
enum Other {{ Off = 0, On = 6, Auto = 7 }}

function code(read e: LoadError): i32 {{
    match (e) {{
        .NotFound() => {{ return 2; }},
        .MissingDescriptor() => {{ return 3; }},
        .FamilyMismatch() => {{ return 4; }},
        .MajorMismatch() => {{ return 5; }},
        .SignatureMismatch() => {{ return 6; }},
        _ => {{ return 9; }},
    }}
}}

trusted function probe(): void {{
    match (Library.open("{path}", "demo.other", 1)) {{
        Ok(l) => {{ print(1); }},
        Err(e) => {{ print(code(e)); }},
    }}
    match (Library.open("{path}", "demo.logic", 2)) {{
        Ok(l) => {{ print(1); }},
        Err(e) => {{ print(code(e)); }},
    }}
    match (Library.open("{path}", "demo.logic", 1)) {{
        Ok(lib) => {{
            match (bind<extern(public) function(i32, i32) -> i32>(lib, "add")) {{
                Ok(f) => {{ print(f(40, 2)); }},
                Err(e) => {{ print("E"); print(code(e)); }},
            }}
            print(" ");
            match (bind<extern(public) function(i32) -> i32>(lib, "add")) {{
                Ok(f) => {{ print("wrong"); }},
                Err(e) => {{ print(code(e)); }},
            }}
            match (bind<extern(public) function(i32, i32) -> i32>(lib, "nope")) {{
                Ok(f) => {{ print("wrong"); }},
                Err(e) => {{ print(code(e)); }},
            }}
            print(" ");
            match (bind<extern(public) function(bool, bool) -> bool>(lib, "both")) {{
                Ok(f) => {{ print(f(true, true)); print(f(true, false)); }},
                Err(e) => {{ print("E"); print(code(e)); }},
            }}
            print(" ");
            match (bind<extern(public) function(Mode) -> i32>(lib, "mode_code")) {{
                Ok(f) => {{ print(f(Mode.On)); }},
                Err(e) => {{ print("E"); print(code(e)); }},
            }}
            match (bind<extern(public) function(Other) -> i32>(lib, "mode_code")) {{
                Ok(f) => {{ print("wrong"); }},
                Err(e) => {{ print(code(e)); }},
            }}
        }},
        Err(e) => {{ print("open"); print(code(e)); }},
    }}
    print("\n");
}}

function main(): void {{
    probe();
}}
"#
    );
    let host_src = dir.join("host.tn");
    std::fs::write(&host_src, host).unwrap();
    let ran = tn_in(&dir, &["run".as_ref(), host_src.as_os_str()]);
    let stdout = String::from_utf8_lossy(&ran.stdout).to_string();
    assert!(
        ran.status.success(),
        "{}{}",
        stdout,
        String::from_utf8_lossy(&ran.stderr)
    );
    // family mismatch (4), major mismatch (5); add = 42; arity mismatch (6), unknown
    // member (2); both = true then false; mode_code(On) = 1 and a different enum
    // definition (6).
    assert_eq!(stdout.trim(), "4542 62 truefalse 16");

    // Composite members (section 2.19, rev 31): a record, an optional, a `Result` and a
    // slice cross a pointer. A host that spells `Pair` with other fields is refused by the
    // record definition line, not by the arity.
    let composite = |pair_b: &str| {
        format!(
            r#"import std.dynlib;
import std.dynlib.Library;
import std.dynlib.bind;
import std.dynlib.LoadError;

@repr(public)
struct Pair {{ a: i32, b: {pair_b} }}

function code(read e: LoadError): i32 {{
    match (e) {{
        .NotFound() => {{ return 2; }},
        .SignatureMismatch() => {{ return 6; }},
        _ => {{ return 9; }},
    }}
}}

trusted function probe(): void {{
    match (Library.open("{path}", "demo.logic", 1)) {{
        Ok(lib) => {{
            match (bind<extern(public) function(Pair) -> {pair_b}>(lib, "pair_sum")) {{
                Ok(f) => {{ print(f(Pair(3, 4))); }},
                Err(e) => {{ print("E"); print(code(e)); }},
            }}
            print(" ");
            match (bind<extern(public) function(i32) -> i32?>(lib, "positive")) {{
                Ok(f) => {{
                    if (let v = f(5)) {{ print(v); }}
                    if (let v = f(-5)) {{ print("wrong"); }} else {{ print("none"); }}
                }},
                Err(e) => {{ print("E"); print(code(e)); }},
            }}
            print(" ");
            match (bind<extern(public) function(i32) -> Result<i32, u8>>(lib, "half")) {{
                Ok(f) => {{
                    match (f(8)) {{ Ok(v) => {{ print(v); }}, Err(e) => {{ print("e"); }}, }}
                }},
                Err(e) => {{ print("E"); print(code(e)); }},
            }}
            print(" ");
            match (bind<extern(public) function(Slice<i32>) -> i32>(lib, "total")) {{
                Ok(f) => {{ let xs: [i32] = [1, 2, 3, 4]; print(f(xs)); }},
                Err(e) => {{ print("E"); print(code(e)); }},
            }}
        }},
        Err(e) => {{ print("open"); print(code(e)); }},
    }}
    print("
");
}}

function main(): void {{
    probe();
}}
"#
        )
    };
    let ok = composite("i64");
    let host_src = dir.join("composite.tn");
    std::fs::write(&host_src, ok).unwrap();
    let ran = tn_in(&dir, &["run".as_ref(), host_src.as_os_str()]);
    let stdout = String::from_utf8_lossy(&ran.stdout).to_string();
    assert!(
        ran.status.success(),
        "{}{}",
        stdout,
        String::from_utf8_lossy(&ran.stderr)
    );
    assert_eq!(stdout.trim(), "7 5none 4 10");
    // `Pair { a: i32, b: i32 }` is another definition under the same name.
    let wrong = composite("i32");
    let host_src = dir.join("composite_wrong.tn");
    std::fs::write(&host_src, wrong).unwrap();
    let ran = tn_in(&dir, &["run".as_ref(), host_src.as_os_str()]);
    let stdout = String::from_utf8_lossy(&ran.stdout).to_string();
    assert!(
        ran.status.success(),
        "{}{}",
        stdout,
        String::from_utf8_lossy(&ran.stderr)
    );
    assert!(stdout.starts_with("E6 "), "{stdout}");

    // An interface as a borrowed parameter of a pointer (section 2.19, rev 32): the host
    // builds the pair from its own class, the library calls back through the host's
    // vtable, and the pin taken for the call is given back.
    let iface = format!(
        r#"import std.dynlib;
import std.dynlib.Library;
import std.dynlib.bind;
import std.dynlib.LoadError;

interface Counter {{
    @effect_ceiling("may_suspend,opaque_io", "may_suspend,opaque_io") function bump(write self, read by: i32): i32;
    @effect_ceiling("may_suspend,opaque_io", "may_suspend,opaque_io") function peek(read self): i32;
    @effect_ceiling("may_suspend,opaque_io", "may_suspend,opaque_io") function ready(read self): bool;
}}

class Ctr implements Counter {{
    n: i32,
    function bump(write self, read by: i32): i32 {{
        self.n = self.n + by;
        return self.n;
    }}
    function peek(read self): i32 {{ return self.n; }}
    function ready(read self): bool {{ return self.n > 0; }}
}}

trusted function probe(): void {{
    match (Library.open("{path}", "demo.logic", 1)) {{
        Ok(lib) => {{
            let c: Counter = Ctr(7);
            match (bind<extern(public) function(Counter) -> i32>(lib, "peek_it")) {{
                Ok(f) => {{ print(f(c)); }},
                Err(e) => {{ print("E"); }},
            }}
            print(" ");
            match (bind<extern(public) function(write Counter, i32) -> i32>(lib, "bump_it")) {{
                Ok(f) => {{ print(f(c, 5)); print(" "); print(c.peek()); }},
                Err(e) => {{ print("E"); }},
            }}
        }},
        Err(e) => {{ print("open"); }},
    }}
    print("
");
}}

function main(): void {{
    probe();
}}
"#
    );
    let host_src = dir.join("iface.tn");
    std::fs::write(&host_src, iface).unwrap();
    let ran = tn_in(&dir, &["run".as_ref(), host_src.as_os_str()]);
    let stdout = String::from_utf8_lossy(&ran.stdout).to_string();
    assert!(
        ran.status.success(),
        "{}{}",
        stdout,
        String::from_utf8_lossy(&ran.stderr)
    );
    assert_eq!(stdout.trim(), "7 12 12");

    // The automatic typed load (section 2.27): one call binds every field of a struct of
    // public function pointers; a wrong signature or an unknown member fails the whole load.
    let api = |add_sig: &str, add_call: &str, extra: &str| {
        format!(
            r#"import std.dynlib;
import std.dynlib.load;
import std.dynlib.LoadError;

struct Api {{
    add: extern(public) function({add_sig}) -> i32,
    both: extern(public) function(bool, bool) -> bool,{extra}
}}

function code(read e: LoadError): i32 {{
    match (e) {{
        .NotFound() => {{ return 2; }},
        .SignatureMismatch() => {{ return 6; }},
        _ => {{ return 9; }},
    }}
}}

trusted function probe(): void {{
    match (load<Api>("{path}", "demo.logic", 1)) {{
        Ok(api) => {{
            let add = api.add;
            let both = api.both;
            print(add({add_call})); print(" "); print(both(true, true));
        }},
        Err(e) => {{ print("E"); print(code(e)); }},
    }}
    print("
");
}}

function main(): void {{
    probe();
}}
"#
        )
    };
    for (name, src, want) in [
        ("api_ok", api("i32, i32", "40, 2", ""), "42 true"),
        ("api_sig", api("i32", "40", ""), "E6"),
        (
            "api_missing",
            api(
                "i32, i32",
                "40, 2",
                "
    nope: extern(public) function(i32) -> i32,",
            ),
            "E2",
        ),
    ] {
        let host_src = dir.join(format!("{name}.tn"));
        std::fs::write(&host_src, src).unwrap();
        let ran = tn_in(&dir, &["run".as_ref(), host_src.as_os_str()]);
        let stdout = String::from_utf8_lossy(&ran.stdout).to_string();
        assert!(
            ran.status.success(),
            "{name}: {}{}",
            stdout,
            String::from_utf8_lossy(&ran.stderr)
        );
        assert_eq!(stdout.trim(), want, "{name}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}
