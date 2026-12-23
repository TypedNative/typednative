//! End-to-end codegen tests: compile with the LLVM backend via `clang` and run.
//!
//! The C backend is frozen (`docs/design/backend-strategy.md`): the differential
//! is opt-in (`TN_C_DIFFERENTIAL=1`), which builds/runs C and compares it with
//! LLVM. Without the opt-in only LLVM runs, and C-emission assertions are
//! skipped.
//!
//! `clang` is required (`clang_is_required_for_the_llvm_gate`): most tests used
//! to return early when it was absent, which reported the whole suite green
//! without building anything (A07-06).

mod common;
use common::{kept_on_error, Tree};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// Serializes codegen tests within the test binary. Each test invokes `clang`
/// and runs an executable; running many concurrently is slow and flaky on
/// Windows (antivirus scanning, file locks), so we run them one at a time.
static CODEGEN_LOCK: Mutex<()> = Mutex::new(());

/// The LLVM backend gate needs `clang`; a machine without it must fail loudly
/// instead of reporting every codegen test green through the early returns
/// (A07-06). This test is the one guard that cannot skip.
#[test]
fn clang_is_required_for_the_llvm_gate() {
    assert!(
        clang_available(),
        "clang is required for the LLVM backend tests; install clang (LLVM 22)          so the codegen suite actually builds and runs the emitted IR"
    );
}

/// Where the test builds keep the compiled C runtime (`TN_RUNTIME_CACHE_DIR`).
/// Every program links the same runtime object, so the first build compiles it
/// and the rest reuse it. Scratch, never the temp root (see `test_support::scratch`).
fn runtime_cache_dir() -> &'static Path {
    static DIR: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();
    // Shared by every test process and never emptied: the key names the content, so
    // an entry is valid whenever it exists, and a process that wiped the directory
    // would delete an object another process is linking (`cargo nextest` runs one
    // process per test). It lives in the scratch root, which `TN_TEST_SCRATCH` moves.
    DIR.get_or_init(|| {
        let dir = test_support::scratch::root().join("tn-runtime-cache");
        let _ = std::fs::create_dir_all(&dir);
        dir
    })
}

/// Makes every build/run artifact name unique so a stale image left mapped by a
/// previous (possibly stuck) run can never block a new one.
static RUN_COUNTER: AtomicU64 = AtomicU64::new(0);

/// Hard time limit for a generated program, after which it is killed.
const RUN_TIMEOUT: Duration = Duration::from_secs(30);

/// True when the frozen C backend's side of the differential is enabled.
///
/// The C backend is frozen (`docs/design/backend-strategy.md`): the LLVM half of
/// every codegen test always runs, while the C build/run/compare half and the
/// C-emission assertions run only under `TN_C_DIFFERENTIAL=1` - the way the
/// differential is replayed against the recorded baseline.
fn c_differential() -> bool {
    std::env::var_os("TN_C_DIFFERENTIAL").is_some_and(|v| v != "0")
}

/// Runs a C-only assertion/probe only when the differential is enabled.
fn with_c_differential(f: impl FnOnce()) {
    if c_differential() {
        f();
    }
}

/// The backends a codegen test exercises: LLVM always, C only with the frozen
/// differential opt-in (docs/design/backend-strategy.md). Direct backend loops
/// and the sidecar suite used to bypass the gate.
fn backends() -> Vec<&'static str> {
    if c_differential() {
        vec!["c", "llvm"]
    } else {
        vec!["llvm"]
    }
}

/// `assert!` for the frozen C backend's emitted output: a no-op unless the
/// differential is enabled, so C drift cannot block LLVM work.
macro_rules! assert_c {
    ($cond:expr, $($arg:tt)*) => {
        if c_differential() {
            assert!($cond, $($arg)*);
        }
    };
}

/// `assert_eq!` for the frozen C backend's emitted output, gated like
/// [`assert_c`].
macro_rules! assert_eq_c {
    ($a:expr, $b:expr, $($arg:tt)*) => {
        if c_differential() {
            assert_eq!($a, $b, $($arg)*);
        }
    };
}

fn clang_available() -> bool {
    Command::new("clang")
        .arg("--version")
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false)
}

/// True when an LLVM command-line tool (e.g. `opt`) is on PATH (G02).
fn llvm_tool_available(tool: &str) -> bool {
    Command::new(tool)
        .arg("--version")
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false)
}

/// Runs `name` on the given backend (`c` or `llvm`) and returns stdout.
///
/// The program is **built** with `tn build` and then executed **directly by the
/// test** (not via `tn run`), so the test owns the process: it can apply a
/// timeout and kill it. This avoids leaving orphaned grandchild processes if a
/// generated program hangs or the harness is torn down.
fn run_program(name: &str, backend: &str, source: &str) -> Result<String, String> {
    let build_dir = Tree::new(name);
    std::fs::create_dir_all(&build_dir).map_err(|e| e.to_string())?;
    let src_path = build_dir.join(format!("{name}.tn"));
    std::fs::write(&src_path, source).map_err(|e| e.to_string())?;
    run_built(name, backend, &build_dir, &src_path)
}

/// Like [`run_program`], but executes with extra environment variables (e.g.
/// `TN_GC_THRESHOLD=1` to force collection on every allocation).
fn run_program_env(
    name: &str,
    backend: &str,
    source: &str,
    env: &[(&str, &str)],
) -> Result<String, String> {
    let build_dir = Tree::new(name);
    std::fs::create_dir_all(&build_dir).map_err(|e| e.to_string())?;
    let src_path = build_dir.join(format!("{name}.tn"));
    std::fs::write(&src_path, source).map_err(|e| e.to_string())?;
    run_built_env(name, backend, &build_dir, &src_path, env, &[])
}

/// Like [`run_program`], but passes extra `tn build` flags (e.g.
/// `--partial-moves`).
fn run_program_flags(
    name: &str,
    backend: &str,
    source: &str,
    flags: &[&str],
) -> Result<String, String> {
    let build_dir = Tree::new(name);
    std::fs::create_dir_all(&build_dir).map_err(|e| e.to_string())?;
    let src_path = build_dir.join(format!("{name}.tn"));
    std::fs::write(&src_path, source).map_err(|e| e.to_string())?;
    run_built_env(name, backend, &build_dir, &src_path, &[], flags)
}

/// Builds a program at a specific optimization level on one backend and runs
/// it, returning `(stdout, stderr, exit_code)`. A deliberate abort is a valid
/// outcome here, so `run_program` (which treats a nonzero exit as a failure)
/// cannot be used.
fn run_opt(
    build_dir: &Path,
    backend: &str,
    opt: &str,
    source: &str,
) -> (String, String, Option<i32>) {
    let uniq = RUN_COUNTER.fetch_add(1, Ordering::Relaxed);
    // The source stem must be a valid module segment (alphanumeric/`_`), so
    // `-O0` becomes `_O0`.
    let tag: String = format!("{backend}{opt}")
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
        .collect();
    let src_path = build_dir.join(format!("prog_{tag}_{uniq}.tn"));
    std::fs::write(&src_path, source).expect("write source");
    let exe = build_dir.join(format!("prog_{tag}_{uniq}_{}.exe", std::process::id()));
    let build = Command::new(env!("CARGO_BIN_EXE_tn"))
        .current_dir(build_dir)
        .arg("build")
        .arg(opt)
        .arg("--backend")
        .arg(backend)
        .arg(&src_path)
        .arg("-o")
        .arg(&exe)
        .output()
        .expect("launch tn");
    assert!(
        build.status.success(),
        "tn build ({backend} {opt}) failed:\n{}",
        String::from_utf8_lossy(&build.stderr)
    );
    let run = Command::new(&exe)
        .current_dir(build_dir)
        .stdin(Stdio::null())
        .output()
        .expect("run program");
    (
        String::from_utf8_lossy(&run.stdout).into_owned(),
        String::from_utf8_lossy(&run.stderr).into_owned(),
        run.status.code(),
    )
}

/// Writes a multi-file source tree under `target/tn_tests/<name>`.
fn write_tree(name: &str, files: &[(&str, &str)]) -> Tree {
    let root = Tree::new(name);
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).expect("create tree");
    for (relative, text) in files {
        let path = root.join(relative);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).expect("create tree dir");
        }
        std::fs::write(&path, text).expect("write tree file");
    }
    root
}

/// Builds and runs an already-written source file. `src_path` must live under
/// `build_dir`.
fn run_built(
    name: &str,
    backend: &str,
    build_dir: &Path,
    src_path: &Path,
) -> Result<String, String> {
    run_built_env(name, backend, build_dir, src_path, &[], &[])
}

/// Like [`run_built`], but executes with extra environment variables.
fn run_built_env(
    name: &str,
    backend: &str,
    build_dir: &Path,
    src_path: &Path,
    env: &[(&str, &str)],
    flags: &[&str],
) -> Result<String, String> {
    let uniq = RUN_COUNTER.fetch_add(1, Ordering::Relaxed);
    let stem = format!("{name}_{backend}_{}_{uniq}", std::process::id());
    let exe = build_dir.join(format!("{stem}.exe"));

    // Build only (no execution).
    let build = Command::new(env!("CARGO_BIN_EXE_tn"))
        .current_dir(build_dir)
        .env("TN_RUNTIME_CACHE_DIR", runtime_cache_dir())
        .envs(env.iter().copied())
        .arg("build")
        .args(flags)
        .arg("--backend")
        .arg(backend)
        .arg(src_path)
        .arg("-o")
        .arg(&exe)
        .output()
        .map_err(|e| format!("failed to launch tn: {e}"))?;
    if !build.status.success() {
        let stdout = String::from_utf8_lossy(&build.stdout);
        let stderr = String::from_utf8_lossy(&build.stderr);
        return Err(format!(
            "tn build ({backend}) failed:\nstdout:\n{stdout}\nstderr:\n{stderr}"
        ));
    }

    // Execute with stdout/stderr redirected to files (never a pipe we might stop
    // reading) and stdin closed, under a hard timeout.
    let out_path = build_dir.join(format!("{stem}.out"));
    let err_path = build_dir.join(format!("{stem}.err"));
    let out_file = std::fs::File::create(&out_path).map_err(|e| e.to_string())?;
    let err_file = std::fs::File::create(&err_path).map_err(|e| e.to_string())?;
    let mut child = Command::new(&exe);
    for (key, value) in env {
        child.env(key, value);
    }
    let mut child = child
        .current_dir(build_dir)
        .stdin(Stdio::null())
        .stdout(Stdio::from(out_file))
        .stderr(Stdio::from(err_file))
        .spawn()
        .map_err(|e| format!("failed to run {stem}: {e}"))?;

    let deadline = Instant::now() + RUN_TIMEOUT;
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) => {
                if Instant::now() >= deadline {
                    kill_tree(&mut child);
                    let stdout = std::fs::read_to_string(&out_path).unwrap_or_default();
                    return Err(format!(
                        "program `{stem}` exceeded {:?} and was killed\nstdout:\n{stdout}",
                        RUN_TIMEOUT
                    ));
                }
                std::thread::sleep(Duration::from_millis(10));
            }
            Err(e) => return Err(format!("waiting for {stem} failed: {e}")),
        }
    };

    let stdout = std::fs::read_to_string(&out_path).unwrap_or_default();
    if !status.success() {
        let stderr = std::fs::read_to_string(&err_path).unwrap_or_default();
        return Err(format!(
            "program `{stem}` exited with {:?}\nstdout:\n{stdout}\nstderr:\n{stderr}",
            status.code()
        ));
    }
    Ok(stdout)
}

/// Kills a child and any descendants (best effort), then reaps it.
fn kill_tree(child: &mut std::process::Child) {
    #[cfg(windows)]
    {
        let _ = Command::new("taskkill")
            .args(["/F", "/T", "/PID", &child.id().to_string()])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }
    let _ = child.kill();
    let _ = child.wait();
}

/// Builds and runs a program that is expected to **fail** at runtime (a
/// `//@ runtime-fail` fixture, Phase 00 §5.4 / P00.5.17). Returns the captured
/// stderr on a non-zero exit; a clean exit is an error. Uses the same hard
/// timeout as [`run_built_env`] so a hanging fixture cannot wedge the suite.
fn run_expect_failure(
    name: &str,
    backend: &str,
    source: &str,
    flags: &[&str],
) -> Result<String, String> {
    let build_dir = Tree::new(name);
    std::fs::create_dir_all(&build_dir).map_err(|e| e.to_string())?;
    let src_path = build_dir.join(format!("{name}.tn"));
    std::fs::write(&src_path, source).map_err(|e| e.to_string())?;
    let uniq = RUN_COUNTER.fetch_add(1, Ordering::Relaxed);
    let stem = format!("{name}_{backend}_{}_{uniq}", std::process::id());
    let exe = build_dir.join(format!("{stem}.exe"));
    let build = Command::new(env!("CARGO_BIN_EXE_tn"))
        .current_dir(&build_dir)
        .arg("build")
        .args(flags)
        .arg("--backend")
        .arg(backend)
        .arg(&src_path)
        .arg("-o")
        .arg(&exe)
        .output()
        .map_err(|e| format!("failed to launch tn: {e}"))?;
    if !build.status.success() {
        return Err(format!(
            "tn build ({backend}) failed:\n{}",
            String::from_utf8_lossy(&build.stderr)
        ));
    }
    let err_path = build_dir.join(format!("{stem}.err"));
    let err_file = std::fs::File::create(&err_path).map_err(|e| e.to_string())?;
    let mut child = Command::new(&exe)
        .current_dir(&build_dir)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::from(err_file))
        .spawn()
        .map_err(|e| format!("failed to run {stem}: {e}"))?;
    let deadline = Instant::now() + RUN_TIMEOUT;
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) => {
                if Instant::now() >= deadline {
                    kill_tree(&mut child);
                    return Err(format!(
                        "program `{stem}` exceeded {RUN_TIMEOUT:?} and was killed"
                    ));
                }
                std::thread::sleep(Duration::from_millis(10));
            }
            Err(e) => return Err(format!("waiting for {stem} failed: {e}")),
        }
    };
    let stderr = std::fs::read_to_string(&err_path).unwrap_or_default();
    if status.success() {
        return Err("expected a non-zero exit, but the program exited 0".to_string());
    }
    Ok(stderr)
}

fn check_both(name: &str, source: &str) -> String {
    let _guard = CODEGEN_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let llvm = run_program(name, "llvm", source).expect("llvm backend");
    if c_differential() {
        let c = run_program(name, "c", source).expect("c backend");
        assert_eq!(llvm, c, "backends disagree for `{name}`");
    }
    llvm
}

/// Differential test with extra execution environment variables (e.g.
/// `TN_GC_THRESHOLD=1` to force a collection on every allocation).
fn check_both_env(name: &str, source: &str, env: &[(&str, &str)]) -> String {
    let _guard = CODEGEN_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let llvm = run_program_env(name, "llvm", source, env).expect("llvm backend");
    if c_differential() {
        let c = run_program_env(name, "c", source, env).expect("c backend");
        assert_eq!(llvm, c, "backends disagree for `{name}`");
    }
    llvm
}

/// Differential test passing extra `tn build` flags (e.g. `--partial-moves`).
fn check_both_flags(name: &str, source: &str, flags: &[&str]) -> String {
    let _guard = CODEGEN_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let llvm = run_program_flags(name, "llvm", source, flags).expect("llvm backend");
    if c_differential() {
        let c = run_program_flags(name, "c", source, flags).expect("c backend");
        assert_eq!(llvm, c, "backends disagree for `{name}`");
    }
    llvm
}

/// Differential multi-file test: writes a tree whose root is `main.tn`, builds
/// and runs it on both backends, and asserts equal output (Phase 43).
fn check_both_tree(name: &str, files: &[(&str, &str)]) -> String {
    let _guard = CODEGEN_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let run = |backend: &str| -> Result<String, String> {
        let root = write_tree(name, files);
        run_built(name, backend, &root, &root.join("main.tn"))
    };
    let llvm = run("llvm").expect("llvm backend");
    if c_differential() {
        let c = run("c").expect("c backend");
        assert_eq!(llvm, c, "backends disagree for `{name}`");
    }
    llvm
}

/// Like [`check_both_tree`], but executes with extra environment variables
/// (e.g. `TN_GC_THRESHOLD=1` to force a collection on every allocation).
fn check_both_tree_env(name: &str, files: &[(&str, &str)], env: &[(&str, &str)]) -> String {
    let _guard = CODEGEN_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let run = |backend: &str| -> Result<String, String> {
        let root = write_tree(name, files);
        run_built_env(name, backend, &root, &root.join("main.tn"), env, &[])
    };
    let llvm = run("llvm").expect("llvm backend");
    if c_differential() {
        let c = run("c").expect("c backend");
        assert_eq!(llvm, c, "backends disagree for `{name}`");
    }
    llvm
}

#[test]
fn imported_function_named_main_is_not_the_program_entry() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    let files = [
        (
            "main.tn",
            "import util;\nfunction main(): void { print(1); }\n",
        ),
        (
            "util.tn",
            "let db: i32 = undefined;\n\
             function main(): void requires db is live { print(db); }\n",
        ),
    ];
    assert_eq!(check_both_tree("only_first_main_is_entry", &files), "1");
}

#[test]
fn non_entry_main_with_a_foreign_signature_is_accepted() {
    // Phase 51 §2.1 scopes E5101 to the entry point (the first `main` in
    // emission order, i.e. the root module's). A `main` declared by an imported
    // module is never the entry when the root declares one, so its signature is
    // not the bootstrap boundary and must not fail an unrelated `tn build`.
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    let files = [
        (
            "main.tn",
            "import util;\nfunction main(): void { print(1); }\n",
        ),
        ("util.tn", "function main(x: i32): void { print(x); }\n"),
    ];
    assert_eq!(check_both_tree("non_entry_main_signature", &files), "1");
}

#[test]
fn cross_module_imports() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    // Root imports a module (`geometry.point`) and an item
    // (`geometry.point.Point`), uses the item bare as a constructor and the
    // module through a qualified type path, plus a qualified function call and
    // an alias. All in one whole-program lowering.
    let files = [
        (
            "geometry/point.tn",
            "export struct Point { x: i32, y: i32 }\n\
             export function make(x: i32, y: i32): Point { return Point(x, y); }\n\
             function hidden(): i32 { return 9; }\n",
        ),
        (
            "geometry/scale.tn",
            "import geometry.point;\n\
             import geometry.point.Point;\n\
             export function scaled(p: point.Point, k: i32): Point {\n\
                 return Point(p.x * k, p.y * k);\n\
             }\n",
        ),
        (
            "main.tn",
            "import geometry.point as geo;\n\
             import geometry.scale;\n\
             import geometry.scale.scaled;\n\
             function main(): void {\n\
                 let a: geo.Point = geo.make(2, 3);\n\
                 let b: geo.Point = scaled(a, 4);\n\
                 print(b.x + b.y);\n\
             }\n",
        ),
    ];
    assert_eq!(check_both_tree("tn_cross_module", &files), "20");
}

#[test]
fn extension_method_via_direct_import() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    // An `extension` method defined in another module is activated by an explicit
    // `import` of the named exported extension (Phase 48 §5.6), on both
    // backends. Importing the containing module alone does not activate it.
    let files = [
        (
            "extensions/vector.tn",
            "export struct Vec2 { x: i32, y: i32 }\n\
             export extension VecMath for Vec2 {\n\
                 function sum(read self): i32 { return self.x + self.y; }\n\
             }\n",
        ),
        (
            "main.tn",
            "import extensions.vector;\n\
             import extensions.vector.Vec2;\n\
             import extensions.vector.VecMath;\n\
             function main(): void {\n\
                 let v: Vec2 = Vec2(3, 4);\n\
                 print(v.sum());\n\
             }\n",
        ),
    ];
    assert_eq!(check_both_tree("tn_extend_visibility", &files), "7");
}

#[test]
fn qualified_extension_call_and_alias_activation() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    // Phase 48 I2: a qualified `Name.method(receiver, …)` call selects a named
    // extension without activating receiver-dot lookup, and two aliases of the
    // same explicit import contribute one declaration identity (no ambiguity).
    // Both backends agree.
    let files = [
        (
            "extensions/vector.tn",
            "export struct Vec2 { x: i32, y: i32 }\n\
             export extension VecMath for Vec2 {\n\
                 function sum(read self): i32 { return self.x + self.y; }\n\
             }\n",
        ),
        (
            "main.tn",
            "import extensions.vector;\n\
             import extensions.vector.Vec2;\n\
             import extensions.vector.VecMath as A;\n\
             import extensions.vector.VecMath as B;\n\
             function main(): void {\n\
                 let v: Vec2 = Vec2(3, 4);\n\
                 print(v.sum());\n\
                 print(A.sum(v));\n\
                 print(B.sum(v));\n\
                 print(extensions.vector.VecMath.sum(v));\n\
             }\n",
        ),
    ];
    assert_eq!(check_both_tree("tn_qualified_extend_call", &files), "7777");
}

#[test]
fn for_protocol_extension_via_explicit_import() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    // Phase 48 I2: the `for...of` protocol hook (`next`) is an ordinary
    // extension method and is activated by the explicit import of the named
    // exported extension, exactly like a receiver-dot call. Both backends agree.
    let files = [
        (
            "iter.tn",
            "export struct Stepper { i: i32 }\n\
             export extension StepperIter for Stepper {\n\
                 function next(write self): i32? {\n\
                     if (self.i >= 3) { return none; }\n\
                     let v = self.i;\n\
                     self.i = self.i + 1;\n\
                     return v;\n\
                 }\n\
             }\n",
        ),
        (
            "main.tn",
            "import iter;\n\
             import iter.Stepper;\n\
             import iter.StepperIter;\n\
             function main(): void {\n\
                 let s = Stepper(0);\n\
                 for x of s { print(x); }\n\
             }\n",
        ),
    ];
    assert_eq!(check_both_tree("tn_for_protocol_extend", &files), "012");
}

#[test]
fn class_method_via_module_import() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    // Class methods belong to the class declaration, not to an `extension` block:
    // importing the class's module keeps them visible (Phase 43 §25 applies to
    // extension methods only).
    let files = [
        (
            "shapes.tn",
            "export class Circle {\n\
                 r: i32,\n\
                 function area(read self): i32 { return self.r * self.r; }\n\
             }\n",
        ),
        (
            "main.tn",
            "import shapes;\n\
             function main(): void {\n\
                 let c: shapes.Circle = shapes.Circle(6);\n\
                 print(c.area());\n\
             }\n",
        ),
    ];
    assert_eq!(check_both_tree("tn_class_method_visibility", &files), "36");
}

#[test]
fn chained_fully_qualified_paths() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    // `main.tn` has no `import`: fully-qualified paths name their modules
    // directly (`engine.world`, `engine.physics`), and discovery loads those
    // modules from the path references. `engine.physics` additionally imports
    // `engine.world` and uses a chained type path of its own.
    let files = [
        (
            "engine/world.tn",
            "export struct World { id: i32 }\n\
             export function spawn(id: i32): World { return World(id); }\n",
        ),
        (
            "engine/physics.tn",
            "import engine.world;\n\
             import engine.world.World;\n\
             export function step(w: engine.world.World): i32 { return w.id + 1; }\n",
        ),
        (
            "main.tn",
            "function main(): void {\n\
                 let w: engine.world.World = engine.world.World(41);\n\
                 let s: engine.world.World = engine.world.spawn(1);\n\
                 print(engine.physics.step(w) + s.id);\n\
             }\n",
        ),
    ];
    assert_eq!(check_both_tree("tn_chained_paths", &files), "43");
}

#[test]
fn self_qualified_path() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    // A module may name its own logical path (`main.Helper` inside `main.tn`);
    // this is not an import cycle.
    let files = [(
        "main.tn",
        "export struct Helper { v: i32 }\n\
         function main(): void { let h: main.Helper = main.Helper(5); print(h.v); }\n",
    )];
    assert_eq!(check_both_tree("tn_self_qualified", &files), "5");
}

#[test]
fn qualified_path_shadowed_by_local() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    // A local binding named like an imported module must shadow the import, so
    // `point.x` is field access (7), not the module's exported `x` const (999).
    let files = [
        (
            "geometry/point.tn",
            "export struct Point { x: i32, y: i32 }\n\
             export const x: i32 = 999;\n",
        ),
        (
            "main.tn",
            "import geometry.point;\n\
             import geometry.point.Point;\n\
             function main(): void {\n\
                 let point: Point = Point(7, 2);\n\
                 print(point.x);\n\
             }\n",
        ),
    ];
    assert_eq!(check_both_tree("tn_qualified_shadow", &files), "7");
}

#[test]
fn hello_world() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    let out = check_both("tn_hello", "function main(): void { print(\"hello\"); }");
    assert!(out.contains("hello"), "stdout was {out:?}");
}

#[test]
fn arithmetic_and_loop() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    let source = "\
function add(a: i32, b: i32): i32 { return a + b; }\n\
function main(): void {\n\
    print(add(2, 39));\n\
    let n = 0;\n\
    while (true) { if (n > 3) { break; } print(n); n += 1; }\n\
}\n";
    assert_eq!(check_both("tn_arith", source), "410123");
}

#[test]
fn struct_fields() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    let source = "\
struct Point { x: i32, y: i32 }\n\
function main(): void {\n\
    let p = Point(3, 4);\n\
    print(p.x);\n\
    print(p.y);\n\
}\n";
    assert_eq!(check_both("tn_struct", source), "34");
}

#[test]
fn partial_field_move_differential() {
    // Phase 28 I2/I3/I4: move a non-`Copy` field out of a local aggregate,
    // read another field, reinitialize the moved field, and move a second
    // field. The moved value's buffer must be freed exactly once: the source
    // sub-place is neutralized so the aggregate's type-directed drop is safe.
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    let source = "\
struct User { name: string, age: i32 }\n\
function main(): void {\n\
    let n = 7;\n\
    let user = User(`name=${n}`, 42);\n\
    let move name = user.name;\n\
    print(user.age);\n\
    print(name);\n\
    user.name = `re=${n}`;\n\
    print(user.name);\n\
    let move again = user.name;\n\
    print(again);\n\
}\n";
    assert_eq!(
        check_both_flags("tn_partial_field_move", source, &["--partial-moves"]),
        "42name=7re=7re=7"
    );
}

#[test]
fn partial_field_move_expression_differential() {
    // Phase 28 I2: the `move(obj.f)` expression form neutralizes the source
    // exactly like the `let move` binding form.
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    let source = "\
struct User { name: string, age: i32 }\n\
function main(): void {\n\
    let n = 5;\n\
    let user = User(`n=${n}`, 9);\n\
    let name = move(user.name);\n\
    print(user.age);\n\
    print(name);\n\
}\n";
    assert_eq!(
        check_both_flags("tn_partial_field_move_expr", source, &["--partial-moves"]),
        "9n=5"
    );
}

#[test]
fn partial_field_move_conditional_differential() {
    // §5.8 CFG join: the field is moved on one branch only; the aggregate's
    // drop must free it on the branch where it stayed live, and the moved
    // binding is dropped on the branch where it moved.
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    let source = "\
struct User { name: string, age: i32 }\n\
function main(): void {\n\
    let n = 7;\n\
    let user = User(`name=${n}`, 42);\n\
    if (n > 0) {\n\
        let move name = user.name;\n\
        print(name);\n\
    }\n\
    print(user.age);\n\
}\n";
    assert_eq!(
        check_both_flags("tn_partial_field_move_cond", source, &["--partial-moves"]),
        "name=742"
    );
}

#[test]
fn pattern_payload_move_differential() {
    // Phase 28 I7 / Phase 46 pattern-level `move`: moving an owned payload out
    // of an owned local enum and using it. The source payload field is
    // neutralized, so both backends must agree byte-for-byte and must not
    // double-free the payload.
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    let source = "\
enum Token { Word(string), Number(i32) }\n\
function main(): void {\n\
    let t = Token.Word(\"hello\");\n\
    match (t) {\n\
        .Word(move s) => { print(s); },\n\
        .Number(n) => { print(n); },\n\
    }\n\
    let u = Token.Number(42);\n\
    match (u) {\n\
        .Word(move s) => { print(s); },\n\
        .Number(n) => { print(n); },\n\
    }\n\
}\n";
    assert_eq!(
        check_both_flags("tn_pattern_move", source, &["--partial-moves"]),
        "hello42"
    );
}

#[test]
fn pattern_payload_move_conditional_differential() {
    // Phase 28 I7: conditional (`Optional`/`Result`) payload move. The
    // rejection path leaves the scrutinee unchanged; the success path moves the
    // payload into the binding, which is dropped exactly once on both backends.
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    let source = "\
struct User { name: string }\n\
function maybe(ok: bool): User? {\n\
    if (ok) { return User(\"hi\"); }\n\
    return none;\n\
}\n\
function load(ok: bool): Result<User, string> {\n\
    if (ok) { return Ok(User(\"ok\")); }\n\
    return Err(\"bad\");\n\
}\n\
function main(): void {\n\
    let m = maybe(true);\n\
    if (let move u = m) { print(u.name); } else { print(\"none\"); }\n\
    let r = load(true);\n\
    if (let Ok(move u) = r) { print(u.name); } else { print(\"err\"); }\n\
    let e = load(false);\n\
    if (let Err(move s) = e) { print(s); } else { print(\"ok\"); }\n\
}\n";
    assert_eq!(
        check_both_flags("tn_pattern_move_cond", source, &["--partial-moves"]),
        "hiokbad"
    );
}

#[test]
fn result_map_error_differential() {
    // Phase 48 I4 (§5.12): the standard-library `Result.map_error` extension
    // maps only the residual (`.Ok(v) -> .Ok(v)`, `.Err(e) -> .Err(mapper(e))`).
    // The non-`Copy` residual path runs with a collection forced on every
    // allocation to prove exactly-once movement and no double drop. Both
    // backends must agree.
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    let source = "\
struct User { name: string }\n\
function main(): void {\n\
    let ok: Result<i32, i32> = Ok(7);\n\
    let ok_mapped = ok.map_error((move e) => { return e + 1; });\n\
    match (ok_mapped) { Ok(v) => { print(v); }, Err(e) => { print(e); }, }\n\
    let err: Result<i32, i32> = Err(4);\n\
    let err_mapped = err.map_error((move e) => { return e * 10; });\n\
    match (err_mapped) { Ok(v) => { print(v); }, Err(e) => { print(e); }, }\n\
    let a: Result<i32, User> = Err(User(\"bob\"));\n\
    let b = a.map_error((move u) => { return u.name; });\n\
    match (b) { Ok(v) => { print(v); }, Err(s) => { print(s); }, }\n\
    let e: Result<User, string> = Ok(User(\"dave\"));\n\
    let f = e.map_error((move s) => { return s; });\n\
    match (f) { Ok(v) => { print(v.name); }, Err(s) => { print(s); }, }\n\
}\n";
    assert_eq!(
        check_both_env("tn_result_map_error", source, &[("TN_GC_THRESHOLD", "1")]),
        "740bobdave"
    );
}

#[test]
fn result_map_error_prelude_is_available_across_modules() {
    // Phase 48 I4: the injected `Result.map_error` prelude extension is active
    // in every module (it is a prelude method), so a submodule can call it
    // without importing anything. Both backends must agree.
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    let files = [
        (
            "util.tn",
            "export function load(ok: bool): Result<i32, string> {\n\
                 if (ok) { return Ok(1); }\n\
                 return Err(\"bad\");\n\
             }\n\
             export function mapped(ok: bool): Result<i32, string> {\n\
                 let r = load(ok);\n\
                 return r.map_error((move e) => { return e; });\n\
             }\n",
        ),
        (
            "main.tn",
            "import util;\n\
             import util.mapped;\n\
             function main(): void {\n\
                 let a = mapped(true);\n\
                 match (a) { Ok(v) => { print(v); }, Err(e) => { print(e); }, }\n\
                 let b = mapped(false);\n\
                 match (b) { Ok(v) => { print(v); }, Err(e) => { print(e); }, }\n\
             }\n",
        ),
    ];
    assert_eq!(check_both_tree("tn_result_map_error_mm", &files), "1bad");
}

#[test]
fn generic_extension_builtin_result_differential() {
    // Phase 48: a user-level `extension<T,E> Result<T,E>` extension over the
    // builtin `Result` dispatches like a struct/class receiver — generic method
    // parameter `F` inferred from the argument, `read self` receiver. Replaces
    // the removed I1-B declaration probe with end-to-end coverage.
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    let source = "\
extension<T, E> Result<T, E> {\n\
    function ok_marker<F>(read self, read marker: F): i32 {\n\
        match (self) {\n\
            Ok(_) => { return 1; },\n\
            Err(_) => { return 0; },\n\
        }\n\
    }\n\
}\n\
function main(): void {\n\
    let a: Result<i32, i32> = Ok(9);\n\
    print(a.ok_marker(\"ignored\"));\n\
    let b: Result<i32, i32> = Err(3);\n\
    print(b.ok_marker(0));\n\
}\n";
    assert_eq!(check_both("tn_generic_ext_builtin_result", source), "10");
}

#[test]
fn sequential_loops_over_same_collection() {
    // G08 / Phase 13 rev 2: a completed default `for...of` read loop must not
    // conflict with a later `for write ... of` loop over the same collection.
    // This previously failed access analysis with a spurious E1101; both
    // backends must agree on the program's output.
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    // G22: the `for write` loop now stores its mutated elements back, so the
    // second loop sees ages 11/12/13 (first loop sum 6 + second sum 36 = 42).
    let source = "\
struct User { age: i32 }\n\
function f(write users: [User]): i32 {\n\
    let total = 0;\n\
    for user of users { total += user.age; }\n\
    for write w of users { w.age = w.age + 10; }\n\
    for user of users { total += user.age; }\n\
    return total;\n\
}\n\
function main(): void {\n\
    let users: [User] = [User(1), User(2), User(3)];\n\
    print(f(users));\n\
}\n";
    assert_eq!(check_both("tn_two_loops_sequential", source), "42");
}

#[test]
fn for_write_element_store_back_mutates_collection() {
    // G22 (design §53 / Phase 13 §5.4): a `for write x of coll` element binding
    // must be written back to the collection so mutations are observable after
    // the loop. `check_both` is the C/LLVM differential: both backends must
    // produce byte-identical output.
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    let source = "\
struct User { age: i32, name: i32 }\n\
function main(): void {\n\
    let users: [User] = [User(1, 7), User(2, 8), User(3, 9)];\n\
    for write w of users {\n\
        w.age = w.age + 10;\n\
        w.name = w.name * 2;\n\
    }\n\
    for u of users { print(u.age); print(u.name); }\n\
}\n";
    assert_eq!(
        check_both("tn_for_write_store_back", source),
        "111412161318"
    );
}

#[test]
fn for_write_break_stores_current_element() {
    // Phase 13 §5.4b rev 4 (A13-02): the store-back runs on every exit of the
    // body, so a `break` writes the breaking iteration's mutation back too
    // (previously it was discarded). Both backends must agree.
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    let source = "\
struct User { age: i32 }\n\
function main(): void {\n\
    let users: [User] = [User(1), User(2), User(3)];\n\
    for write w of users {\n\
        w.age = w.age + 10;\n\
        if (w.age > 11) { break; }\n\
    }\n\
    for u of users { print(u.age); }\n\
}\n";
    assert_eq!(check_both("tn_for_write_break", source), "11123");
}

#[test]
fn for_write_over_range_is_e1301() {
    // Phase 13 §5.2/§7 (A13-01): a `Range` produces its elements and has no
    // mutable element place, so `for write` over it is E1301 — it used to be
    // accepted as a silent no-op.
    let source = "\
function main(): void {\n\
    for write x of 0..3 { x = 5; }\n\
    print(\"ok\");\n\
}\n";
    let (success, output) = check_with_target_flags("tn_for_write_range", source, &[]);
    assert!(!success, "{output}");
    assert!(output.contains("E1301"), "{output}");
}

#[test]
fn for_write_over_custom_iterator_is_e2402() {
    // Phase 24 rev 16 §5.6.3 (A24-02), rev 27: a `for write` needs the mutable
    // iteration protocol (`has_next` + a place-returning `next`, or `iter_mut`); a
    // custom iterator whose `next` yields `Optional<E>` by value does not have it,
    // so it is E2402 — it used to be accepted with the mutation silently discarded
    // (no store-back).
    let source = "\
struct Stepper { i: i32 }\n\
extension Stepper {\n\
    function next(write self): i32? {\n\
        if (self.i >= 3) { return none; }\n\
        let v = self.i;\n\
        self.i = self.i + 1;\n\
        return v;\n\
    }\n\
}\n\
function main(): void {\n\
    let s = Stepper(0);\n\
    for write x of s { x = x + 1; }\n\
}\n";
    let (success, output) = check_with_target_flags("tn_for_write_custom_iter", source, &[]);
    assert!(!success, "{output}");
    assert!(output.contains("E2402"), "{output}");
}

#[test]
fn llvm_direct_local_struct_fields_use_inbounds_gep() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    let source = "struct Point { x: i32, y: i32 }\n\
        function main(): void {\n\
            let p = Point(3, 4);\n\
            p.x = 8;\n\
            print(p.x);\n\
        }\n";
    assert_eq!(check_both("direct_struct_field_gep", source), "8");

    let dir = Tree::new("direct_struct_field_gep_ir");
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("main.tn");
    std::fs::write(&path, source).unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_tn"))
        .arg("check")
        .arg("--emit-llvm")
        .arg(&path)
        .output()
        .expect("launch tn");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let ir = String::from_utf8(output.stdout).unwrap();
    assert!(
        ir.lines()
            .filter(|line| {
                line.contains("getelementptr inbounds %tn_s") && line.contains("ptr %l0,")
            })
            .count()
            >= 2,
        "expected inbounds GEPs for direct field store and load: {ir}"
    );
}

#[test]
fn owned_heap_string() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    let source = "function main(): void { let msg = `Hi ${\"world\"}!`; print(msg); }\n";
    assert_eq!(check_both("tn_heap", source), "Hi world!");
}

#[test]
fn closures_make_counter() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    let source = "\
function makeCounter(): function() -> i32 {\n\
    let count = 0;\n\
    return () => { count += 1; return count; };\n\
}\n\
function main(): void {\n\
    let c = makeCounter();\n\
    print(c());\n\
    print(c());\n\
    print(c());\n\
}\n";
    assert_eq!(check_both("tn_closure", source), "123");
}

#[test]
fn closure_capture_through_escaping_closure() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    // Phase 17 rev 3: `f` is only ever called, but from escaping `g`, so it
    // captures by value/move. Must print `x`, not crash on a frame address.
    let source = "\
struct Big { s: string }\n\
function outer(): function() -> void {\n\
    let big = Big(\"x\");\n\
    let f = () => { print(big.s); };\n\
    let g = () => { f(); };\n\
    return g;\n\
}\n\
function main(): void {\n\
    let g = outer();\n\
    g();\n\
}\n";
    assert_eq!(check_both("tn_closure_escape_transitive", source), "x");
}

/// Phase 17 §6.6 (A17-01): a closure's environment owns its by-value captures,
/// and the environment's descriptor carries the destructor that releases them.
/// The capture's destructor must run exactly once at the end of the scope on
/// both backends — and the collector must never run it, so the result is
/// unchanged when a collection happens on every allocation
/// (`TN_GC_THRESHOLD=1`). A moved closure must not drop its environment twice.
#[test]
fn closure_capture_drop_is_once_and_gc_safe() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    let source = "\
import core.ops;\n\
struct H { id: i32 }\n\
H implements ops.Drop {\n\
    function drop(read self): void { print(self.id); }\n\
}\n\
function outer(): function() -> void {\n\
    let h = H(7);\n\
    return () => { print(h.id); };\n\
}\n\
function main(): void {\n\
    let f = outer();\n\
    f();\n\
    print(0);\n\
}\n";
    // `f()` prints 7, `print(0)` prints 0, and the environment's capture drops
    // at the end of `main` — one destructor call.
    assert_eq!(check_both("tn_closure_capture_drop", source), "707");
    assert_eq!(
        check_both_env(
            "tn_closure_capture_drop_gc",
            source,
            &[("TN_GC_THRESHOLD", "1")]
        ),
        "707"
    );

    // A closure value is not `Copy`, so `let g = f` moves it: exactly one
    // environment, one destructor call.
    let moved = "\
import core.ops;\n\
struct H { id: i32 }\n\
H implements ops.Drop {\n\
    function drop(read self): void { print(self.id); }\n\
}\n\
function outer(): function() -> void {\n\
    let h = H(7);\n\
    return () => { print(h.id); };\n\
}\n\
function main(): void {\n\
    let f = outer();\n\
    let g = f;\n\
    g();\n\
    print(0);\n\
}\n";
    assert_eq!(check_both("tn_closure_capture_drop_moved", moved), "707");
}

#[test]
fn extern_c_function_item_value_differential() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    // Phase 49 §2.6: an `extern(C)` function item materializes as its
    // function-pointer address. It binds to a function-pointer local (called
    // indirectly through the local), passes as an outbound callback argument,
    // and the inbound callback parameter is invoked indirectly through the
    // pointer. Both functions are TypedNative definitions, so no external C
    // provider is required.
    let source = "\
extern(C) function inc(read x: i32): i32 { return x + 1; }\n\
extern(C) function apply(read cb: extern(C) function(i32) -> i32, read x: i32): i32 {\n\
    return cb(x);\n\
}\n\
function main(): void {\n\
    let f: extern(C) function(i32) -> i32 = inc;\n\
    print(f(41));\n\
    print(apply(f, 40));\n\
    print(apply(inc, 9));\n\
}\n";
    assert_eq!(check_both("tn_fnptr_value_c", source), "424110");
}

#[test]
fn extern_native_function_item_value_differential() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    // Phase 49 §2.6/§5.4: an `extern(native)` function pointer is in the narrow
    // v1 native direct set and materializes the same way as `extern(C)` (the
    // native import is emitted with the C convention per the recorded
    // SPEC-GAP).
    let source = "\
extern(native) function dec(read x: i32): i32 { return x - 1; }\n\
extern(native) function apply(read cb: extern(native) function(i32) -> i32, read x: i32): i32 {\n\
    return cb(x);\n\
}\n\
function main(): void {\n\
    let f: extern(native) function(i32) -> i32 = dec;\n\
    print(apply(f, 41));\n\
    print(apply(dec, 10));\n\
}\n";
    assert_eq!(check_both("tn_fnptr_value_native", source), "409");
}

#[test]
fn gc_allocates_and_collects() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    let source = "\
function main(): void {\n\
    let i = 0;\n\
    while (true) { if (i > 5000) { break; } let s = `a${\"b\"}c`; i += 1; }\n\
    let end = `done`;\n\
    print(end);\n\
}\n";
    assert_eq!(check_both("tn_gc", source), "done");
}

#[test]
fn region_scope_frees_arena() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    let source = "\
function main(): void {\n\
    region {\n\
        let s = `a${\"b\"}c`;\n\
        print(s);\n\
    }\n\
    print(\"done\");\n\
}\n";
    assert_eq!(check_both("tn_region", source), "abcdone");
}

#[test]
fn monomorphized_generics() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    let source = "\
struct User { name: string }\n\
function identity<T>(value: T): T { return value; }\n\
function main(): void {\n\
    let x = identity(5);\n\
    let s = identity(\"hi\");\n\
    let u = identity(User(\"dan\"));\n\
    print(x);\n\
    print(s);\n\
    print(u.name);\n\
}\n";
    assert_eq!(check_both("tn_generics", source), "5hidan");
}

#[test]
fn generic_extend_method() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    let out = check_both(
        "generic_extend_method",
        "struct Box { value: i32 }\n\
         extension Box {\n\
             function pair<A, B>(read self, read a: A, read b: B): A { return a; }\n\
         }\n\
         function main(): void {\n\
             let b = Box(7);\n\
             print(b.pair(42, \"x\"));\n\
         }\n",
    );
    assert_eq!(out, "42");
}

#[test]
fn generic_extend_method_where() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    let out = check_both(
        "generic_extend_method_where",
        r###"interface Show { @effect_ceiling("may_suspend,opaque_io", "may_suspend,opaque_io")  function show(read self): i32; }
struct Yes { v: i32 }
Yes implements Show { function show(read self): i32 { return self.v; } }
struct Box { value: i32 }
extension Box {
function pick<T>(read self, read x: T): T where T.Implements(Show) { return x; }
}
function main(): void {
let b = Box(1);
let y = b.pick(Yes(7));
print(y.show());
}
"###,
    );
    assert_eq!(out, "7");
}

#[test]
fn generic_extension_block_generics() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    let out = check_both(
        "generic_extension_block_generics",
        "struct Box<T> { value: T }\n\
         extension<T> Box<T> {\n\
             function get(read self): T { return self.value; }\n\
             function map<U>(read self, read u: U): U { return u; }\n\
         }\n\
         function main(): void {\n\
             let b = Box(21);\n\
             print(b.get());\n\
             print(\":\");\n\
             print(b.map(\"hi\"));\n\
         }\n",
    );
    assert_eq!(out, "21:hi");
}

#[test]
fn generic_extension_repeated_pattern() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    let out = check_both(
        "generic_extension_repeated_pattern",
        "struct Pair<A, B> { first: A, second: B }\n\
         extension<T> Pair<T, T> {\n\
             function same(read self): T { return self.first; }\n\
         }\n\
         function main(): void {\n\
             let p = Pair(4, 5);\n\
             print(p.same());\n\
             print(\":\");\n\
             let q = Pair(\"a\", \"b\");\n\
             print(q.same());\n\
         }\n",
    );
    assert_eq!(out, "4:a");
}

#[test]
fn generic_extension_predicate() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    let out = check_both(
        "generic_extension_predicate",
        r###"interface Drawable { @effect_ceiling("may_suspend,opaque_io", "may_suspend,opaque_io")  function draw(read self): i32; }
struct Shape { v: i32 }
Shape implements Drawable { function draw(read self): i32 { return self.v; } }
struct Wrap<T> { value: T }
extension<T: Drawable> Wrap<T> {
function render(read self): i32 { return self.value.draw(); }
}
function main(): void {
let w = Wrap(Shape(7));
print(w.render());
}
"###,
    );
    assert_eq!(out, "7");
}

#[test]
fn generic_extension_where_predicate() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    let out = check_both(
        "generic_extension_where_predicate",
        r###"interface Marker { @effect_ceiling("may_suspend,opaque_io", "may_suspend,opaque_io")  function mark(read self): i32; }
struct Yes { v: i32 }
Yes implements Marker { function mark(read self): i32 { return self.v; } }
struct Wrap<T> { value: T }
extension<T> Wrap<T> where T.Implements(Marker) {
function tag(read self): i32 { return 1; }
}
function main(): void {
let w = Wrap(Yes(1));
print(w.tag());
}
"###,
    );
    assert_eq!(out, "1");
}

#[test]
fn generic_extend_method_overload_rank() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    let out = check_both(
        "generic_extend_method_overload_rank",
        r###"interface Drawable { @effect_ceiling("may_suspend,opaque_io", "may_suspend,opaque_io")  function draw(read self): i32; }
struct Shape { v: i32 }
Shape implements Drawable { function draw(read self): i32 { return self.v; } }
struct Widget { v: i32 }
extension Widget {
function pick_c<T: Drawable>(read self, read x: T): i32 { return x.draw(); }
function pick_u<U>(read self, read x: U): i32 { return 2; }
function pick = overload { pick_c, pick_u };
}
function main(): void {
let w = Widget(1);
print(w.pick(Shape(7)));
}
"###,
    );
    assert_eq!(out, "7");
}

#[test]
fn generic_class_method() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    let out = check_both(
        "generic_class_method",
        r###"interface Show { @effect_ceiling("may_suspend,opaque_io", "may_suspend,opaque_io")  function show(read self): i32; }
struct Yes { v: i32 }
Yes implements Show { function show(read self): i32 { return self.v; } }
class Wrap {
base: i32,
function pair<A, B>(read self, read a: A, read b: B): A { return a; }
function pick<T>(read self, read x: T): T where T.Implements(Show) { return x; }
}
function main(): void {
let w = Wrap(1);
print(w.pick(Yes(7)).show());
print(":");
print(w.pair(42, "x"));
}
"###,
    );
    assert_eq!(out, "7:42");
}

#[test]
fn generic_interface_method_impl() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    let out = check_both(
        "generic_interface_method_impl",
        r###"interface Mapper { @effect_ceiling("may_suspend,opaque_io", "may_suspend,opaque_io")  function map<U>(read self, read x: U): U; }
struct Id { v: i32 }
Id implements Mapper { function map<U>(read self, read x: U): U { return x; } }
function main(): void {
let id = Id(0);
print(id.map(9));
print(":");
print(id.map("hi"));
}
"###,
    );
    assert_eq!(out, "9:hi");
}

#[test]
fn generic_interface_default_method() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    let out = check_both(
        "generic_interface_default_method",
        r###"interface Tagged { @effect_ceiling("may_suspend,opaque_io", "may_suspend,opaque_io")  function tag<U>(read self, read x: U): U { return x; } }
struct Item { v: i32 }
Item implements Tagged {}
function main(): void {
let it = Item(1);
print(it.tag(5));
print(":");
print(it.tag("z"));
}
"###,
    );
    assert_eq!(out, "5:z");
}

#[test]
fn extension_receiver_access_filter() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    let out = check_both(
        "extension_receiver_access_filter",
        "struct Counter { v: i32 }\n\
         extension Counter { function peek(read self): i32 { return 1; } }\n\
         extension Counter { function peek(write self): i32 { return 2; } }\n\
         function inspect(read c: Counter): i32 { return c.peek(); }\n\
         function main(): void {\n\
             let c = Counter(1);\n\
             print(inspect(c));\n\
         }\n",
    );
    assert_eq!(out, "1");
}

#[test]
fn monomorphized_generic_structs() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    let source = "\
struct Pair<T> { first: T, second: T }\n\
function main(): void {\n\
    let n = Pair(1, 2);\n\
    let w = Pair(\"a\", \"b\");\n\
    print(n.first);\n\
    print(n.second);\n\
    print(w.first);\n\
    print(w.second);\n\
}\n";
    assert_eq!(check_both("tn_pairs", source), "12ab");
}

/// Parses `(def, body)` for every generic struct typedef in emitted C
/// (`typedef struct tn_s<def>_<index> { … } …;`).
fn c_generic_struct_bodies(c: &str) -> Vec<(u32, String)> {
    let lines: Vec<&str> = c.lines().collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < lines.len() {
        if let Some(rest) = lines[i].trim_start().strip_prefix("typedef struct tn_s") {
            if let Some((head, _)) = rest.split_once(' ') {
                if let Some((def, _index)) = head.split_once('_') {
                    if let Ok(def) = def.parse::<u32>() {
                        let mut body = String::new();
                        i += 1;
                        while i < lines.len() && !lines[i].trim_start().starts_with("} ") {
                            body.push_str(lines[i].trim());
                            body.push('\n');
                            i += 1;
                        }
                        out.push((def, body));
                    }
                }
            }
        }
        i += 1;
    }
    out
}

/// Parses `(def, body)` for every `%tn_s<def>_<index> = type …` in emitted
/// LLVM IR.
fn llvm_generic_struct_bodies(ir: &str) -> Vec<(u32, String)> {
    let mut out = Vec::new();
    for line in ir.lines() {
        if let Some(rest) = line.trim().strip_prefix("%tn_s") {
            if let Some((head, body)) = rest.split_once(" = type ") {
                if let Some((def, _index)) = head.split_once('_') {
                    if let Ok(def) = def.parse::<u32>() {
                        out.push((def, body.trim().to_string()));
                    }
                }
            }
        }
    }
    out
}

/// Asserts no concrete generic struct def has two distinct instances with the
/// same body (the G05 duplicate-instance signature; before the fix
/// `tn_s102_1` and `tn_s102_2` were byte-identical).
fn assert_generic_struct_instances_unique(name: &str, llvm: &str, c: &str) {
    let llvm_bodies = llvm_generic_struct_bodies(llvm);
    for i in 0..llvm_bodies.len() {
        for j in (i + 1)..llvm_bodies.len() {
            assert!(
                !(llvm_bodies[i].0 == llvm_bodies[j].0 && llvm_bodies[i].1 == llvm_bodies[j].1),
                "`{name}`: duplicate LLVM generic struct instance for def {}: {}",
                llvm_bodies[i].0,
                llvm_bodies[i].1
            );
        }
    }
    let c_bodies = c_generic_struct_bodies(c);
    for i in 0..c_bodies.len() {
        for j in (i + 1)..c_bodies.len() {
            assert!(
                !(c_bodies[i].0 == c_bodies[j].0 && c_bodies[i].1 == c_bodies[j].1),
                "`{name}`: duplicate C generic struct instance for def {}:\n{}",
                c_bodies[i].0,
                c_bodies[i].1
            );
        }
    }
}

#[test]
fn generic_struct_over_generic_enum_instance_dedup() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    // G05: `Pair<Box<i32>, string>` reached through an explicit annotation
    // and an inferred constructor must be one concrete instance on both
    // backends (previously `tn_s<def>_1` vs `_2` -> E0702/E0803).
    let source = "\
enum Box<T> { Empty, Full(T), }\n\
struct Pair<A, B> { a: A, b: B }\n\
function first_of(read p: Pair<Box<i32>, string>): i32 {\n\
    match (p.a) {\n\
        .Full(n) => { return n; },\n\
        _ => { return -1; },\n\
    }\n\
}\n\
function main(): void {\n\
    let p: Pair<Box<i32>, string> = Pair(Box.Full(1), \"hi\");\n\
    let q: Pair<Box<i32>, string> = Pair(Box.Full(2), \"yo\");\n\
    print(first_of(p));\n\
    print(first_of(q));\n\
    print(p.b);\n\
    print(q.b);\n\
}\n";
    assert_eq!(check_both("tn_generic_instance_dedup", source), "12hiyo");
    let (llvm, c) = emit_backends("tn_generic_instance_dedup_emit", source);
    assert_generic_struct_instances_unique("tn_generic_instance_dedup", &llvm, &c);
}

#[test]
fn generic_struct_generic_enum_managed_gc_trace() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    // G05: a generic struct holding a generic enum holding a managed value.
    // Forcing a collection on every allocation after construction proves the
    // per-instance trace walks the nested enum payload, and the emitted glue
    // is unique.
    let source = "\
enum Box<T> { Empty, Full(T), }\n\
struct Wrap<T> { inner: Box<T> }\n\
function make(move s: string): Wrap<string> { return Wrap(Box.Full(s)); }\n\
function main(): void {\n\
    let w: Wrap<string> = make(\"survives\");\n\
    let i = 0;\n\
    while (i < 1000) {\n\
        let churn: Wrap<string> = make(\"junk\");\n\
        i = i + 1;\n\
    }\n\
    match (w.inner) {\n\
        .Full(s) => { print(s); },\n\
        _ => { print(-1); },\n\
    }\n\
}\n";
    assert_eq!(
        check_both_env("tn_generic_managed_gc", source, &[("TN_GC_THRESHOLD", "1")]),
        "survives"
    );
    let (llvm, c) = emit_backends("tn_generic_managed_gc_emit", source);
    assert_generic_struct_instances_unique("tn_generic_managed_gc", &llvm, &c);
}

#[test]
fn nested_generic_field_only_instantiation() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    // G20: a nested generic instantiation used only as a field type must be
    // registered identically for both backends. Lowering the generic
    // declaration's field type used to register the un-substituted
    // `Pair<Box<T>, i32>`; the C backend then reported E0701 for the missing
    // nested `Box<T>` while LLVM compiled it silently.
    let source = "\
enum Box<T> { Empty, Full(T), }\n\
struct Pair<A, B> { a: A, b: B }\n\
struct Outer<T> { inner: Pair<Box<T>, i32> }\n\
function main(): void {\n\
    let o: Outer<i32> = Outer(Pair(Box.Full(7), 42));\n\
    match (o.inner.a) {\n\
        .Full(n) => { print(n); },\n\
        _ => { print(-1); },\n\
    }\n\
    print(o.inner.b);\n\
}\n";
    assert_eq!(check_both("tn_nested_generic_field_only", source), "742");
}

#[test]
fn generic_struct_generic_enum_managed_slice_gc() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    // G19: a heap slice of a generic struct containing a generic enum with
    // managed payloads. The slice element stride must use the concrete instance
    // layout; the parametric layout undersized the buffer, so LLVM wrote past
    // the allocation (0xC0000374 heap corruption) and read the wrong element.
    // Forcing a collection on every allocation proves the array-of-element
    // trace walks the nested enum payloads of the live slice under churn.
    let source = "\
enum Box<T> { Empty, Full(T), }\n\
struct Wrap<T> { value: Box<T> }\n\
function make(move s: string): Wrap<string> { return Wrap(Box.Full(s)); }\n\
function main(): void {\n\
    let xs: [Wrap<string>] = [make(\"alpha\"), make(\"beta\"), make(\"gamma\")];\n\
    let i = 0;\n\
    while (i < 1000) {\n\
        let junk: [Wrap<string>] = [make(\"junk-a\"), make(\"junk-b\")];\n\
        i = i + 1;\n\
    }\n\
    match (xs[0].value) {\n\
        .Full(s) => { print(s); },\n\
        _ => { print(-1); },\n\
    }\n\
    match (xs[2].value) {\n\
        .Full(s) => { print(s); },\n\
        _ => { print(-2); },\n\
    }\n\
}\n";
    assert_eq!(
        check_both_env(
            "tn_generic_slice_managed_gc",
            source,
            &[("TN_GC_THRESHOLD", "1")]
        ),
        "alphagamma"
    );
}

#[test]
fn nested_generic_struct_field_only_slice() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    // G19 closure: a heap slice whose element is a generic struct with a nested
    // generic struct field. `Inner<string>` is never spelled, so it must be
    // registered by closing the instance registry under field substitution;
    // otherwise the C backend names an unregistered type and LLVM under-sizes
    // the slice element stride.
    let source = "\
struct Inner<T> { x: T }\n\
struct Outer2<T> { y: Inner<T> }\n\
function main(): void {\n\
    let xs: [Outer2<string>] = [];\n\
    print(\"ok\");\n\
}\n";
    assert_eq!(
        check_both("tn_nested_generic_struct_field_only_slice", source),
        "ok"
    );
}

#[test]
fn cross_module_generic_instantiation() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    // G05 remainder (rev 4): a generic function, generic struct, generic enum,
    // and a nested generic instantiation reached only across a module boundary
    // must monomorphize to one concrete instance and run identically on both
    // backends. `Outer<i32>` is instantiated only in `main`; its nested
    // `Pair<Box<i32>, i32>` is never spelled in `lib`.
    let files = [
        (
            "lib.tn",
            "export enum Box<T> {\n\
                 Empty,\n\
                 Full(T),\n\
             }\n\
             export struct Pair<A, B> {\n\
                 a: A,\n\
                 b: B,\n\
             }\n\
             export struct Outer<T> {\n\
                 inner: Pair<Box<T>, i32>,\n\
             }\n\
             export function identity<T>(value: T): T { return value; }\n\
             export function wrap<T>(x: T): Box<T> { return Box.Full(x); }\n\
             export function make(move s: string): Outer<string> {\n\
                 return Outer(Pair(Box.Full(s), 7));\n\
             }\n",
        ),
        (
            "main.tn",
            "import lib;\n\
             import lib.Box;\n\
             import lib.Pair;\n\
             import lib.Outer;\n\
             import lib.identity;\n\
             import lib.wrap;\n\
             function main(): void {\n\
                 let x = identity(41);\n\
                 print(x);\n\
                 let s = identity(\"hi\");\n\
                 print(s);\n\
                 let b = wrap(9);\n\
                 match (b) {\n\
                     .Full(n) => { print(n); },\n\
                     _ => { print(-1); },\n\
                 }\n\
                 let o = lib.make(\"mod\");\n\
                 match (o.inner.a) {\n\
                     .Full(t) => { print(t); },\n\
                     _ => { print(-2); },\n\
                 }\n\
                 print(o.inner.b);\n\
                 let o2: Outer<i32> = Outer(Pair(Box.Full(5), 6));\n\
                 match (o2.inner.a) {\n\
                     .Full(n) => { print(n); },\n\
                     _ => { print(-3); },\n\
                 }\n\
                 print(o2.inner.b);\n\
             }\n",
        ),
    ];
    assert_eq!(
        check_both_tree("tn_cross_module_generics", &files),
        "41hi9mod756"
    );
}

#[test]
fn per_instance_gc_metadata_across_modules() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    // G05 remainder (rev 4): each generic instance with a managed field keeps
    // its live payloads alive under a collection forced on every allocation,
    // including instances declared and constructed across a module boundary.
    let files = [
        (
            "lib.tn",
            "export struct Box<T> { value: T }\n\
             export enum Maybe<T> { Nothing, Just(T) }\n\
             export function mk(n: i32): Box<string> { return Box(`v=${n}`); }\n\
             export function just(n: i32): Maybe<string> {\n\
                 return Maybe.Just(`j=${n}`);\n\
             }\n",
        ),
        (
            "main.tn",
            "import lib;\n\
             import lib.Box;\n\
             import lib.Maybe;\n\
             import lib.mk;\n\
             import lib.just;\n\
             function main(): void {\n\
                 let xs: [Box<string>] = [mk(1), mk(2)];\n\
                 let ys: [Box<i32>] = [Box(10), Box(20)];\n\
                 let es: [Maybe<string>] = [just(3), Maybe.Nothing, just(4)];\n\
                 let i = 0;\n\
                 while (i < 1000) {\n\
                     let junk: [Box<string>] = [mk(7), mk(8)];\n\
                     let junk2: [Maybe<string>] = [just(9)];\n\
                     i = i + 1;\n\
                 }\n\
                 print(xs[0].value);\n\
                 print(xs[1].value);\n\
                 print(ys[0].value + ys[1].value);\n\
                 match (es[0]) {\n\
                     .Just(s) => { print(s); },\n\
                     _ => { print(-1); },\n\
                 }\n\
                 match (es[2]) {\n\
                     .Just(s) => { print(s); },\n\
                     _ => { print(-2); },\n\
                 }\n\
             }\n",
        ),
    ];
    assert_eq!(
        check_both_tree_env(
            "tn_per_instance_gc_modules",
            &files,
            &[("TN_GC_THRESHOLD", "1")]
        ),
        "v=1v=230j=3j=4"
    );
}

#[test]
fn generic_slice_of_type_param() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    // G05 remainder (rev 4): a slice whose element is a generic parameter. The
    // generic body's `[T]` is a parametric `Slice(Param)`; it must never seed a
    // descriptor, while each monomorphized instance still gets its concrete
    // element descriptor. LLVM previously reported E9003 for `T`.
    let source = "\
function collect<T>(a: T, b: T): [T] {\n\
    let v: [T] = [a, b];\n\
    return v;\n\
}\n\
function first<T>(read v: [T]): T { return v[0]; }\n\
function main(): void {\n\
    let s: [string] = collect(\"a\", \"b\");\n\
    print(first(s));\n\
    print(first(collect(\"x\", \"y\")));\n\
    let n: [i32] = collect(1, 2);\n\
    print(first(n));\n\
}\n";
    assert_eq!(check_both("tn_generic_slice_param", source), "ax1");
    // Exactly the two concrete element descriptors (`string`, `i32`); no
    // parametric element descriptor is emitted. The frozen C backend spells the
    // owned-slice type `tn_oslice_<id>`; its descriptor model is a recorded
    // divergence, so the descriptor assertions are LLVM-only (ENG-5.3;
    // phase 54 design ?12).
    let (llvm, _c) = emit_backends("tn_generic_slice_param_emit", source);
    assert_eq!(
        llvm.matches("define internal void @tn_trace_slice").count(),
        2,
        "{llvm}"
    );
    // The managed `string` element trace marks its buffer pointer.
    let bodies: Vec<&str> = llvm
        .split("define internal void @tn_trace_slice")
        .skip(1)
        .collect();
    assert_eq!(bodies.len(), 2, "{llvm}");
    assert_eq!(
        bodies.iter().filter(|b| b.contains("marker(")).count(),
        1,
        "only the `string` element trace marks a managed pointer:\n{llvm}"
    )
}

#[test]
fn generic_struct_slice_field() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    // G05 remainder (rev 4): a generic struct whose field is a slice of its
    // type parameter. The declared `items: [T]` is parametric; only the
    // substituted field types of `Bag<string>` / `Bag<i32>` may reach codegen.
    // Both backends previously reported E0701/E9003 for `T`.
    let source = "\
struct Bag<T> {\n\
    items: [T],\n\
}\n\
function bag<T>(a: T): Bag<T> { return Bag([a]); }\n\
function main(): void {\n\
    let b: Bag<string> = bag(\"z\");\n\
    print(b.items[0]);\n\
    let c: Bag<i32> = bag(5);\n\
    print(c.items[0]);\n\
}\n";
    assert_eq!(check_both("tn_generic_struct_slice_field", source), "z5");
    let (llvm, c) = emit_backends("tn_generic_struct_slice_field_emit", source);
    assert_eq_c!(c.matches("tn_typedesc tn_desc_slice").count(), 2, "{c}");
    assert_eq!(
        llvm.matches("define internal void @tn_trace_slice").count(),
        2,
        "{llvm}"
    );
}

#[test]
fn per_instance_gc_metadata_distinct_descriptors() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    // G05 remainder (rev 4): a generic struct and enum with a managed field
    // instantiated at two substitutions each. Every concrete instance emits
    // its own element-buffer descriptor exactly once; the managed substitution
    // traces its field and the scalar substitution traces nothing.
    let source = "\
struct Wrap<T> { value: T }\n\
enum Maybe<T> { Nothing, Just(T) }\n\
function mk(n: i32): Wrap<string> { return Wrap(`v=${n}`); }\n\
function just(n: i32): Maybe<string> { return Maybe.Just(`j=${n}`); }\n\
function main(): void {\n\
    let xs: [Wrap<string>] = [mk(1), mk(2)];\n\
    let ys: [Wrap<i32>] = [Wrap(10), Wrap(20)];\n\
    let es: [Maybe<string>] = [just(3), Maybe.Nothing];\n\
    let i = 0;\n\
    while (i < 1000) {\n\
        let junk: [Wrap<string>] = [mk(7)];\n\
        i = i + 1;\n\
    }\n\
    print(xs[1].value);\n\
    print(ys[0].value + ys[1].value);\n\
    match (es[0]) {\n\
        .Just(s) => { print(s); },\n\
        _ => { print(-1); },\n\
    }\n\
}\n";
    assert_eq!(
        check_both_env(
            "tn_per_instance_gc_metadata",
            source,
            &[("TN_GC_THRESHOLD", "1")]
        ),
        "v=230j=3"
    );
    let (llvm, c) = emit_backends("tn_per_instance_gc_metadata_emit", source);
    // One descriptor per concrete slice element instance: `Wrap<string>`,
    // `Wrap<i32>`, `Maybe<string>`.
    assert_eq_c!(c.matches("tn_typedesc tn_desc_slice").count(), 3, "{c}");
    assert_eq_c!(
        llvm.matches("define internal void @tn_trace_slice").count(),
        3,
        "{llvm}"
    );
    with_c_differential(|| {
        let bodies: Vec<&str> = c.split("static void tn_trace_slice").skip(1).collect();
        assert_eq!(bodies.len(), 3, "{c}");
        assert_eq_c!(
            bodies
                .iter()
                .filter(|b| b.contains("marker((void*)"))
                .count(),
            2,
            "Wrap<string> and Maybe<string> mark managed payloads; Wrap<i32> does not:\n{c}"
        );
        // The managed substitutions carry a drop obligation; drop glue is
        // emitted on both backends (the runtime dealloc is a nop, so this
        // asserts emission).
        assert_c!(
            c.contains("tn_dealloc((void*)("),
            "C drop glue missing for managed generic instances:\n{c}"
        );
    });
    assert!(
        llvm.contains("call void @tn_dealloc(ptr"),
        "LLVM drop glue missing for managed generic instances:\n{llvm}"
    );
}

#[test]
fn optional_if_let() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    let source = "\
struct User { name: string }\n\
function wrap(move u: User): User? { return u; }\n\
function use(m: User?): void {\n\
    if (let u = m) { print(u.name); }\n\
}\n\
function main(): void {\n\
    let u = User(\"dan\");\n\
    use(wrap(u));\n\
}\n";
    assert_eq!(check_both("tn_optional", source), "dan");
}

#[test]
fn enum_fieldless_round_trip() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    // G07 core: fieldless `Color.Red` construction, `match` over fieldless
    // patterns with a binding fallback, and a bare `if let` binding.
    let source = "\
enum Color { Red, Green, Blue, }\n\
function tag(c: Color): i32 {\n\
    match (c) {\n\
        .Red() => { return 0; },\n\
        .Green() => { return 1; },\n\
        _ => { return 2; },\n\
    }\n\
}\n\
function tag_binding(c: Color): i32 {\n\
    match (c) {\n\
        .Red() => { return 0; },\n\
        other => { return tag(other) + 10; },\n\
    }\n\
}\n\
function main(): void {\n\
    print(tag(Color.Red));\n\
    print(tag(Color.Green));\n\
    print(tag(Color.Blue));\n\
    print(tag_binding(Color.Blue));\n\
    if (let c = Color.Green) {\n\
        print(tag(c));\n\
    }\n\
}\n";
    assert_eq!(check_both("tn_enum_fieldless", source), "012121");
}

#[test]
fn enum_match_exhaustive_without_wildcard() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    // G07 rev 4: a `match` with no `_` fallback is accepted when every
    // variant is covered; the final arm lowers as the fallback branch, so
    // both backends must agree on dispatch. Fieldless and multi-payload
    // variants are all matched explicitly.
    let source = "\
enum Shape { Dot, Line(i32), Pair(i32, i32), }\n\
function area(s: Shape): i32 {\n\
    match (s) {\n\
        .Dot() => { return 0; },\n\
        .Line(n) => { return n; },\n\
        .Pair(a, b) => { return a + b; },\n\
    }\n\
    return -1;\n\
}\n\
function main(): void {\n\
    print(area(Shape.Dot));\n\
    print(area(Shape.Line(3)));\n\
    print(area(Shape.Pair(4, 5)));\n\
}\n";
    assert_eq!(check_both("tn_enum_match_exhaustive", source), "039");
}

#[test]
fn enum_or_pattern_dispatch() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    // G07 rev 6: an or-pattern arm `A() | B()` dispatches to the shared body
    // for either alternative, and an exhaustive or-only match needs no
    // wildcard. Both backends must agree byte-for-byte.
    let source = "\
enum C { A, B, D, }\n\
function tag(c: C): i32 {\n\
    match (c) {\n\
        .A() | .B() => { return 1; },\n\
        .D() => { return 2; },\n\
    }\n\
}\n\
function only_or(c: C): i32 {\n\
    match (c) {\n\
        .A() | .D() => { return 7; },\n\
        .B() => { return 8; },\n\
    }\n\
}\n\
function main(): void {\n\
    print(tag(C.A));\n\
    print(tag(C.B));\n\
    print(tag(C.D));\n\
    print(only_or(C.D));\n\
    print(only_or(C.B));\n\
}\n";
    assert_eq!(check_both("tn_enum_or_pattern", source), "11278");
}

#[test]
fn enum_nested_or_pattern() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    // G07 rev 12: or-patterns at nested and conditional positions. A nested or
    // inside a variant payload, an or as a tuple sub-pattern, and an or at the
    // `if (let …)` conditional all route through the recursive decision tree.
    // Both backends must agree byte-for-byte.
    let source = "\
enum Inner { IA, IB, }\n\
enum Outer { Foo(Inner), Bar, }\n\
function tag(o: Outer): i32 {\n\
    match (o) {\n\
        .Foo(.IA() | .IB()) => { return 1; },\n\
        .Bar() => { return 2; },\n\
    }\n\
}\n\
enum Num { One(i32), Two(i32), Other, }\n\
function value(n: Num): i32 {\n\
    match (n) {\n\
        .One(v) | .Two(v) => { return v + 10; },\n\
        .Other() => { return 0; },\n\
    }\n\
}\n\
enum C { CA(i32), CB(i32), CD(i32), }\n\
function pair(p: (C, i32)): i32 {\n\
    match (p) {\n\
        (.CA(n) | .CB(n), x) => { return n + x; },\n\
        (.CD(n), x) => { return n - x; },\n\
    }\n\
}\n\
function cond(e: Num): i32 {\n\
    if (let .One(n) | .Two(n) = e) { return n; }\n\
    return 0;\n\
}\n\
function main(): void {\n\
    print(tag(Outer.Foo(Inner.IA)));\n\
    print(tag(Outer.Foo(Inner.IB)));\n\
    print(tag(Outer.Bar));\n\
    print(value(Num.One(1)));\n\
    print(value(Num.Two(2)));\n\
    print(value(Num.Other));\n\
    print(pair((C.CA(10), 1)));\n\
    print(pair((C.CB(20), 2)));\n\
    print(pair((C.CD(30), 3)));\n\
    print(cond(Num.One(5)));\n\
    print(cond(Num.Other));\n\
}\n";
    assert_eq!(check_both("tn_enum_nested_or", source), "1121112011222750");
}

#[test]
fn enum_guard_dispatch() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    // G07 rev 7: a guard is checked with the arm's pattern bindings in scope
    // (`v > 5` reads the bound payload) and a false guard falls through to the
    // remaining arms. The guarded `Small` arm does not contribute coverage, so
    // the unguarded `Small` arm is the reachable one. Both backends must agree.
    let source = "\
enum N { Small(i32), Large(i32), }\n\
function classify(n: N): i32 {\n\
    match (n) {\n\
        .Small(v) if v > 5 => { return 100; },\n\
        .Small(v) => { return v; },\n\
        .Large(v) => { return 200 + v; },\n\
    }\n\
    return -1;\n\
}\n\
function main(): void {\n\
    print(classify(N.Small(3)));\n\
    print(classify(N.Small(9)));\n\
    print(classify(N.Large(1)));\n\
}\n";
    assert_eq!(check_both("tn_enum_guard", source), "3100201");
}

#[test]
fn enum_else_dispatch() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    // G07 rev 8: `else => block` is the fallback arm. The fallback body runs
    // for any variant not selected by an earlier arm; a trailing `else` after
    // full explicit coverage is permitted and is never taken. Both backends
    // must agree byte-for-byte.
    let source = "\
enum N { Small(i32), Large(i32), }\n\
function classify(n: N): i32 {\n\
    match (n) {\n\
        .Small(v) => { return v; },\n\
        else => { return 100; },\n\
    }\n\
}\n\
function full(c: N): i32 {\n\
    match (c) {\n\
        .Small(v) => { return v; },\n\
        .Large(v) => { return 200 + v; },\n\
        else => { return -1; },\n\
    }\n\
}\n\
function main(): void {\n\
    print(classify(N.Small(3)));\n\
    print(classify(N.Large(9)));\n\
    print(full(N.Small(1)));\n\
    print(full(N.Large(2)));\n\
}\n";
    assert_eq!(check_both("tn_enum_else", source), "31001202");
}

#[test]
fn enum_payload_if_let() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    // G07 core: payload construction plus payload read via `if let` and
    // `match`. The largest payload (`string`) sizes the shared payload area
    // on both backends.
    let source = "\
enum Token { Word(string), Number(i32), }\n\
function show(t: Token): void {\n\
    if (let .Word(s) = t) {\n\
        print(s);\n\
    } else {\n\
        print(0);\n\
    }\n\
    match (t) {\n\
        .Number(n) => { print(n); },\n\
        _ => { print(-1); },\n\
    }\n\
}\n\
function main(): void {\n\
    show(Token.Word(\"hi\"));\n\
    show(Token.Number(42));\n\
}\n";
    assert_eq!(check_both("tn_enum_payload", source), "hi-1042");
}

#[test]
fn enum_extraction_target() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    // G07 rev 13: `@extraction_target` canonical extraction and the
    // `@must_handle` rejection obligation. A bare conditional binding extracts
    // the target variant's payload after generic substitution, the rejection
    // path is taken on the other variant, and `while (let …)` extracts each
    // iteration and terminates on a non-`@must_handle` non-target variant.
    // Both backends must agree.
    let source = "\
enum Outcome<T, E> {\n\
    @extraction_target Success(T),\n\
    @must_handle Failure(E),\n\
}\n\
enum Step {\n\
    @extraction_target Take(i32),\n\
    Done,\n\
}\n\
function produce(ok: bool): Outcome<i32, string> {\n\
    if (ok) { return Outcome.Success(42); }\n\
    return Outcome.Failure(\"bad\");\n\
}\n\
class Source {\n\
    remaining: i32,\n\
    function next(write self): Step {\n\
        if (self.remaining <= 0) { return Step.Done; }\n\
        self.remaining = self.remaining - 1;\n\
        return Step.Take(self.remaining);\n\
    }\n\
}\n\
function main(): void {\n\
    let ok = produce(true);\n\
    if (let value = ok) {\n\
        print(value);\n\
    } else {\n\
        print(-1);\n\
    }\n\
    let bad = produce(false);\n\
    if (let value = bad) {\n\
        print(value);\n\
    } else {\n\
        print(-2);\n\
    }\n\
    let s = Source(2);\n\
    while (let value = s.next()) {\n\
        print(value);\n\
    }\n\
}\n";
    assert_eq!(check_both("tn_enum_extraction_target", source), "42-210");
}

#[test]
fn parenthesized_conditional_binding_dispatch() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    // G07 rev 9: the target parenthesized conditional-extraction grammar
    // `if (let …)` / `while (let …)` lowers to the same `IfLet`/`WhileLet`
    // AST as the legacy unparenthesized shim, so both backends must dispatch
    // identically (payload variant, absence fallback, and re-evaluated
    // `while` scrutinee).
    let source = "\
enum Token { Word(string), Number(i32), }\n\
enum Step { More(i32), Done, }\n\
function show(t: Token): void {\n\
    if (let .Word(s) = t) {\n\
        print(s);\n\
    } else {\n\
        print(\"other\");\n\
    }\n\
    if (let .Number(n) = t) {\n\
        print(n);\n\
    }\n\
}\n\
class Counter {\n\
    remaining: i32,\n\
    function next(write self): i32? {\n\
        if (self.remaining <= 0) { return none; }\n\
        self.remaining = self.remaining - 1;\n\
        return self.remaining;\n\
    }\n\
}\n\
class Source {\n\
    remaining: i32,\n\
    function next(write self): Step {\n\
        if (self.remaining <= 0) { return Step.Done; }\n\
        self.remaining = self.remaining - 1;\n\
        return Step.More(self.remaining);\n\
    }\n\
}\n\
function main(): void {\n\
    show(Token.Word(\"hi\"));\n\
    show(Token.Number(42));\n\
    let c = Counter(2);\n\
    while (let v = c.next()) {\n\
        print(v);\n\
    }\n\
    let s = Source(2);\n\
    while (let .More(v) = s.next()) {\n\
        print(v);\n\
    }\n\
}\n";
    assert_eq!(check_both("tn_parenthesized_cond", source), "hiother421010");
}

#[test]
fn leading_dot_variant_dispatch() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    // G07 rev 10: leading-`.` fieldless and payload `match` arms (including an
    // or-pattern of leading-`.` alternatives) plus the conditional
    // `if (let .Variant(…))` / `while (let .Variant(…))` forms lower to the same
    // `PatKind::Enum` machinery as the legacy bare form, so both backends must
    // agree byte-for-byte.
    let source = "\
enum Color { Red, Green, Blue, }\n\
enum Step { More(i32), Done, }\n\
function tag(c: Color): i32 {\n\
    match (c) {\n\
        .Red => { return 0; },\n\
        .Green | .Blue => { return 1; },\n\
    }\n\
}\n\
class Source {\n\
    remaining: i32,\n\
    function next(write self): Step {\n\
        if (self.remaining <= 0) { return Step.Done; }\n\
        self.remaining = self.remaining - 1;\n\
        return Step.More(self.remaining);\n\
    }\n\
}\n\
function main(): void {\n\
    print(tag(Color.Red));\n\
    print(tag(Color.Green));\n\
    print(tag(Color.Blue));\n\
    let first = Source(1);\n\
    if (let .More(v) = first.next()) {\n\
        print(v);\n\
    } else {\n\
        print(-1);\n\
    }\n\
    let s = Source(2);\n\
    while (let .More(v) = s.next()) {\n\
        print(v);\n\
    }\n\
}\n";
    assert_eq!(check_both("tn_leading_dot_variant", source), "011010");
}

#[test]
fn contextual_enum_value_differential() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    // Phase 51 section 7.1 (P51-09): a leading-dot contextual enum value is
    // resolved by the enum its position *expects*, so two enums that share a
    // variant name stay distinct, where a bare name would name whichever enum
    // bound it first. Covers a let annotation, a call argument, a return, and an
    // assignment target's type. Both backends must agree.
    let source = "\
enum Color { Red, Green, Blue, }\n\
enum Hue { Red, Cyan, }\n\
function code(c: Color): i32 {\n\
    match (c) {\n\
        .Red => { return 1; },\n\
        .Green => { return 2; },\n\
        .Blue => { return 3; },\n\
    }\n\
}\n\
function hue(h: Hue): i32 {\n\
    match (h) {\n\
        .Red => { return 10; },\n\
        .Cyan => { return 20; },\n\
    }\n\
}\n\
function pick(): Hue {\n\
    return .Cyan;\n\
}\n\
function main(): void {\n\
    let a: Color = .Red;\n\
    let b: Hue = .Red;\n\
    print(code(a));\n\
    print(hue(b));\n\
    print(hue(pick()));\n\
    let write c: Color = .Green;\n\
    c = .Blue;\n\
    print(code(c));\n\
}\n";
    assert_eq!(check_both("tn_contextual_enum_value", source), "110203");
}

#[test]
fn interface_value_bound_differential() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    // Phase 24 5.5 (rev 13): an interface *value* type satisfies its own bound,
    // and a bound call whose monomorphization instantiates the parameter with it
    // dispatches through the value's itable. One instantiation of show_twice
    // therefore serves both implementers, so the two results (42 and 210) can only
    // come from the value's runtime identity. Both backends must agree.
    let source = r###"interface Show { @effect_ceiling("may_suspend,opaque_io", "may_suspend,opaque_io")
function show(read self): i32;
}
struct Num {
n: i32,
}
Num implements Show {
function show(read self): i32 {
return self.n;
}
}
struct Wide {
n: i32,
}
Wide implements Show {
function show(read self): i32 {
return self.n + 100;
}
}
function show_twice<S: Show>(read s: S): i32 {
return s.show() * 2;
}
function main(): void {
let a: Show = Num(21);
let b: Show = Wide(5);
print(show_twice(a));
print(show_twice(b));
}
"###;
    assert_eq!(check_both("tn_interface_value_bound", source), "42210");
}

#[test]
fn bound_receiver_access_satisfied_differential() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    // Phase 24 §5.5 (G08): a bound call whose call-site access satisfies the
    // contract method's declared receiver access monomorphizes to the concrete
    // implementation on both backends. A `write`-bound `T: Mover` receiver
    // calls the `write self` method: the single bump (41 -> 42) is visible in
    // both the return value and the caller's variable, proving the mutation
    // lands through the bound receiver.
    // The flipped `read`-bound form is E2803
    // (`tests/interfaces/bound_receiver_access_denied.tn`).
    let source = r###"interface Mover { @effect_ceiling("may_suspend,opaque_io", "may_suspend,opaque_io")
function bump(write self): i32;
}
struct Box2 {
v: i32,
}
Box2 implements Mover {
function bump(write self): i32 {
self.v = self.v + 1;
return self.v;
}
}
function poke<T: Mover>(write x: T): i32 {
return x.bump();
}
function main(): void {
let b = Box2(41);
print(poke(b));
print(b.v);
}
"###;
    assert_eq!(check_both("tn_bound_receiver_access", source), "4242");
}

#[test]
fn interface_value_generic_arg_differential() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    // Phase 22 rev 8: an aggregate whose type argument is an interface *value* type
    // registers a real instance (the field is the contract's fat pointer), and a call
    // through it dispatches dynamically. One instantiation of Wrap<Show> therefore
    // serves both implementers. Both backends must agree.
    let source = r###"interface Show { @effect_ceiling("may_suspend,opaque_io", "may_suspend,opaque_io")
function show(read self): i32;
}
struct Num {
n: i32,
}
Num implements Show {
function show(read self): i32 {
return self.n;
}
}
struct Wide {
n: i32,
}
Wide implements Show {
function show(read self): i32 {
return self.n + 100;
}
}
struct Wrap<C: Show> {
inner: C,
}
function main(): void {
let a = Wrap<Show>(Num(21));
let b = Wrap<Show>(Wide(5));
print(a.inner.show());
print(b.inner.show());
}
"###;
    assert_eq!(
        check_both("tn_interface_value_generic_arg", source),
        "21105"
    );
}

#[test]
fn interface_value_by_ref_differential() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    // A dynamic call through an interface value passes a by-reference (write)
    // argument as the argument's *address*. Before this the callee received the
    // slice value where its parameter is a pointer, so on LLVM it read a slice's
    // first word as the slice and saw an empty buffer; C was right only through
    // the MSVC ABI's by-reference passing of a 16-byte aggregate. Both backends
    // must now agree: 3 (the caller's length), 3 (the callee's view), 3 (the
    // tally), 7 (the element the callee wrote back).
    let source = r###"interface Sink { @effect_ceiling("may_suspend,opaque_io", "may_suspend,opaque_io")
function put(write self, write buf: Slice<u8>): usize;
}
struct Tally {
n: usize,
}
Tally implements Sink {
function put(write self, write buf: Slice<u8>): usize {
print(buf.len());
buf[0] = 7;
self.n = self.n + buf.len();
return self.n;
}
}
function main(): void {
let write t: Sink = Tally(0);
let __owner_buf: [u8] = [1, 2, 3]; let write buf: Slice<u8> = __owner_buf;
print(buf.len());
print(t.put(buf));
print(buf[0]);
}
"###;
    assert_eq!(check_both("tn_interface_value_by_ref", source), "3337");
}

#[test]
fn extension_receiver_interface_value_differential() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    // Phase 24 §5.2/§5.3 with Phase 48 §5.5: an extension declared on an
    // interface receiver pattern resolves through an interface-typed binding,
    // exactly as through a concrete binding or a temporary. `read self` is
    // callable through plain and `write` bindings alike; `write self`
    // through a `write` binding, mutating the value behind the interface
    // (the final 23 proves the two bumps landed, not a constant).
    let source = r###"interface Box { @effect_ceiling("may_suspend,opaque_io", "may_suspend,opaque_io")
function get(read self): usize; @effect_ceiling("may_suspend,opaque_io", "may_suspend,opaque_io")
function bump(write self): usize;
}
struct T {
n: usize,
}
T implements Box {
function get(read self): usize {
return self.n;
}
function bump(write self): usize {
self.n = self.n + 1;
return self.n;
}
}
extension Helpers for Box {
function once(read self): usize {
return self.get();
}
function twice(write self): usize {
self.bump();
return self.bump();
}
}
function control_temp(): usize {
return T(21).once() + T(21).twice();
}
function control_concrete(): usize {
let t = T(21);
let write w = T(21);
return t.once() + w.twice();
}
function control_dispatch(): usize {
let t: Box = T(21);
return t.get();
}
function iface_plain_read(): usize {
let t: Box = T(21);
return t.once();
}
function iface_write_read(): usize {
let write t: Box = T(21);
return t.once();
}
function iface_write_write(): usize {
let write t: Box = T(21);
return t.twice();
}
function main(): void {
print(control_temp());
print(control_concrete());
print(control_dispatch());
print(iface_plain_read());
print(iface_write_read());
print(iface_write_write());
}
"###;
    assert_eq!(
        check_both("tn_extension_receiver_interface_value", source),
        "444421212123"
    );
}

#[test]
fn interface_value_write_local_differential() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    // Phase 27 §5.6: initializing an interface-typed `write` local from a
    // concrete-typed named local flows through the single MIR coercion point,
    // so the binding references the coerced `{data, itable}` fat pointer and
    // dynamic calls dispatch. Before this the binding aliased the source place
    // (`l1 = (&l0)`), which clang rejects and LLVM miscompiled into a fault.
    // Temporary and already-interface sources are unaffected (same output).
    let source = r###"interface R { @effect_ceiling("may_suspend,opaque_io", "may_suspend,opaque_io")
function get(read self): usize;
}
struct S {
v: i32,
}
class C {
v: i32,
}
S implements R {
function get(read self): usize {
return 7;
}
}
C implements R {
function get(read self): usize {
return 105;
}
}
function use_it(read r: R): usize {
return r.get();
}
function main(): void {
let s = S(6);
let write r: R = s;
print(r.get());
print(use_it(r));
let c = C(5);
let write q: R = c;
print(q.get());
print(use_it(q));
}
"###;
    assert_eq!(
        check_both("tn_interface_value_write_local", source),
        "77105105"
    );
}

#[test]
fn interface_value_read_projection_differential() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    // Phase 51 §7.3 residual: initializing an interface-typed `read` local
    // from a concrete-typed projected place flows through the single MIR
    // coercion point into a temp, so the binding references the coerced
    // `{data, itable}` fat pointer and dynamic calls dispatch. Before this
    // the binding aliased the concrete field in place, which clang rejects
    // and LLVM miscompiled into a fault. Identity (interface-typed field)
    // projections keep the in-place alias; `write` projections that would
    // re-type the place are rejected (E0301, checked by
    // `interface_value_write_projection.tn`).
    let source = r###"interface R { @effect_ceiling("may_suspend,opaque_io", "may_suspend,opaque_io")
function get(read self): usize;
}
struct S {
v: i32,
}
class C {
v: i32,
}
struct Holder {
s_field: S,
c_field: C,
}
S implements R {
function get(read self): usize {
return 7;
}
}
C implements R {
function get(read self): usize {
return 105;
}
}
function use_it(read r: R): usize {
return r.get();
}
function main(): void {
let h = Holder(S(6), C(5));
let read r: R = h.s_field;
print(r.get());
print(use_it(r));
let read q: R = h.c_field;
print(q.get());
print(use_it(q));
}
"###;
    assert_eq!(
        check_both("tn_interface_value_read_projection", source),
        "77105105"
    );
}

#[test]
fn encoding_dynamic_codec_differential() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    // The landed step engine driven by a codec *value*: the codec contract's
    // by-reference output parameter has to reach the callee as the output
    // region's address, or no decoded byte is written.
    let source = "\
import alloc.encoding.Base64Decoder;\n\
import core.encoding.Bytes;\n\
import core.encoding.DecodeCodec;\n\
import core.encoding.DecodeError;\n\
import core.encoding.decode_into;\n\
function main(): void {\n\
    let __owner_text: [u8] = [90, 109, 57, 118, 89, 109, 70, 121]; let text: Slice<u8> = __owner_text;\n\
    let write codec: DecodeCodec<DecodeError, Bytes> = Base64Decoder(0, 0, 0, 0, 0, 0, false);\n\
    let __owner_out: [u8] = [0, 0, 0, 0, 0, 0, 0, 0]; let write out: Slice<u8> = __owner_out;\n\
    match (decode_into<DecodeCodec<DecodeError, Bytes>, DecodeError, Bytes>(codec, text, out)) {\n\
        Ok(step) => {\n\
            print(step.produced);\n\
            print(out[0]);\n\
            print(out[5]);\n\
        },\n\
        Err(e) => {\n\
            print(9);\n\
        },\n\
    }\n\
}\n";
    assert_eq!(check_both("tn_encoding_dynamic_codec", source), "6102114");
}

#[test]
fn encoding_codec_constructors_differential() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    // The shipped codecs' default constructors, used through the owning adapter
    // (base64: 6 bytes, first byte 102), directly (hex encoder: 4 bytes, first
    // byte 54) and through the step engine (utf8: 2 bytes, first byte 104).
    let source = include_str!("../../../tests/layers/encoding_codec_constructors.tn");
    assert_eq!(
        check_both("tn_encoding_codec_constructors", source),
        "61024542104"
    );
}

#[test]
fn encoding_decode_all_differential() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    // The inventory's fluent entry: the contextual value names the codec and one
    // call decodes into the caller's region. Four entries, each printing the
    // produced count and the first decoded byte: base64 6/102, hex 3/102,
    // utf8 2/104, utf16_le 2/104.
    let source = "\
import alloc.encoding.ReaderDecoding;\n\
import core.encoding.DecodeError;\n\
import core.io;\n\
struct Drip {\n\
    data: Slice<u8>,\n\
    at: usize,\n\
}\n\
Drip implements io.Reader<DecodeError> {\n\
    function read_bytes(write self, write buffer: Slice<u8>): Result<usize, DecodeError> {\n\
        if (buffer.len() == 0 || self.at >= self.data.len()) { return Ok(0); }\n\
        buffer[0] = self.data[self.at];\n\
        self.at = self.at + 1;\n\
        return Ok(1);\n\
    }\n\
    function read_vectored(write self, write buffers: Slice<Slice<u8>>): Result<usize, DecodeError> {\n\
        return Ok(0);\n\
    }\n\
}\n\
function main(): void {\n\
    let __owner_out: [u8] = [0, 0, 0, 0, 0, 0, 0, 0]; let write out: Slice<u8> = __owner_out;\n\
    let __owner_b64: [u8] = [90, 109, 57, 118, 89, 109, 70, 121]; let b64: Slice<u8> = __owner_b64;\n\
    match (Drip(b64, 0).decode_all(.base64, 4, out)) {\n\
        Ok(n) => { print(n); print(out[0]); },\n\
        Err(e) => { print(9); },\n\
    }\n\
    let __owner_hex: [u8] = [54, 54, 54, 102, 54, 102]; let hex: Slice<u8> = __owner_hex;\n\
    match (Drip(hex, 0).decode_all(.hex, 4, out)) {\n\
        Ok(n) => { print(n); print(out[0]); },\n\
        Err(e) => { print(9); },\n\
    }\n\
    let __owner_text: [u8] = [104, 105]; let text: Slice<u8> = __owner_text;\n\
    match (Drip(text, 0).decode_all(.utf8, 4, out)) {\n\
        Ok(n) => { print(n); print(out[0]); },\n\
        Err(e) => { print(9); },\n\
    }\n\
    let __owner_units: [u8] = [104, 0, 105, 0]; let units: Slice<u8> = __owner_units;\n\
    match (Drip(units, 0).decode_all(.utf16_le, 4, out)) {\n\
        Ok(n) => { print(n); print(out[0]); },\n\
        Err(e) => { print(9); },\n\
    }\n\
}\n";
    assert_eq!(
        check_both("tn_encoding_decode_all", source),
        "6102310221042104"
    );
}

#[test]
fn encoding_encode_all_differential() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    // The write side of the inventory: the contextual value names the codec and
    // one call encodes into the writer. "foobar" produces 8 (base64), 12 (hex),
    // 6 (utf8) and 12 (utf16_le) bytes.
    let source = "\
import alloc.encoding.WriterEncoding;\n\
import core.encoding.EncodeError;\n\
import core.io;\n\
struct Sink {\n\
    n: usize,\n\
}\n\
Sink implements io.Writer<EncodeError> {\n\
    function write_bytes(write self, read data: Slice<u8>): Result<usize, EncodeError> {\n\
        self.n = self.n + data.len();\n\
        return Ok(data.len());\n\
    }\n\
    function write_vectored(write self, read buffers: Slice<Slice<u8>>): Result<usize, EncodeError> {\n\
        return Ok(0);\n\
    }\n\
}\n\
function main(): void {\n\
    let __owner_payload: [u8] = [102, 111, 111, 98, 97, 114]; let payload: Slice<u8> = __owner_payload;\n\
    match (Sink(0).encode_all(.base64, 8, payload)) {\n\
        Ok(n) => { print(n); },\n\
        Err(e) => { print(9); },\n\
    }\n\
    match (Sink(0).encode_all(.hex, 8, payload)) {\n\
        Ok(n) => { print(n); },\n\
        Err(e) => { print(9); },\n\
    }\n\
    match (Sink(0).encode_all(.utf8, 8, payload)) {\n\
        Ok(n) => { print(n); },\n\
        Err(e) => { print(9); },\n\
    }\n\
    match (Sink(0).encode_all(.utf16_le, 8, payload)) {\n\
        Ok(n) => { print(n); },\n\
        Err(e) => { print(9); },\n\
    }\n\
}\n";
    assert_eq!(check_both("tn_encoding_encode_all", source), "812612");
}

#[test]
fn enum_generic_instantiation() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    // G07 core: generic enums through the existing monomorphization path —
    // inferred `Box.Full(x)` and explicit `Box<string>.Full(s)`.
    let source = "\
enum Box<T> { Empty, Full(T), }\n\
function wrap<T>(x: T): Box<T> { return Box.Full(x); }\n\
function main(): void {\n\
    let a = wrap(7);\n\
    match (a) {\n\
        .Full(n) => { print(n); },\n\
        _ => { print(-1); },\n\
    }\n\
    let b: Box<string> = Box<string>.Full(\"s\");\n\
    if (let .Full(s) = b) {\n\
        print(s);\n\
    }\n\
    let e: Box<i32> = Box.Empty;\n\
    match (e) {\n\
        .Empty() => { print(0); },\n\
        _ => { print(-1); },\n\
    }\n\
}\n";
    assert_eq!(check_both("tn_enum_generic", source), "7s0");
}

#[test]
fn enum_variant_introspection() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    // phase-46 rev 14: the compile-time `variant_count` / `variant_index_of`
    // queries read the lexical declaration order (not any runtime tag), an
    // unknown variant name reports -1, and a generic enum counts/indexes
    // independently of its substitution. Both backends must agree
    // byte-for-byte.
    let source = "\
enum Color { Red, Green, Blue, }\n\
enum Shape { Dot, Line(i32), Pair(i32, i32), }\n\
enum Box<T> { Empty, Full(T), }\n\
function main(): void {\n\
    print(Color.variant_count());\n\
    print(Shape.variant_count());\n\
    print(Color.variant_index_of(\"Red\"));\n\
    print(Color.variant_index_of(\"Green\"));\n\
    print(Color.variant_index_of(\"Blue\"));\n\
    print(Shape.variant_index_of(\"Pair\"));\n\
    print(Color.variant_index_of(\"missing\"));\n\
    print(Box<i32>.variant_count());\n\
    print(Box<i32>.variant_index_of(\"Full\"));\n\
}\n";
    assert_eq!(
        check_both("tn_enum_variant_introspection", source),
        "330122-121"
    );
}

#[test]
fn enum_literal_patterns() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    // phase-46 rev 15: literal patterns are explicit constant-equality tests in
    // the flat matcher, or-pattern alternatives, nested enum payloads, and the
    // `if (let …)` conditional. Both backends must agree byte-for-byte.
    let source = "\
enum Code { Num(i32), Text(string), }\n\
function classify(x: i32): i32 {\n\
    match (x) {\n\
        0 => { return 100; },\n\
        1 => { return 200; },\n\
        2 | 3 => { return 300; },\n\
        _ => { return 400; },\n\
    }\n\
}\n\
function describe(c: Code): i32 {\n\
    match (c) {\n\
        .Num(0) => { return 10; },\n\
        .Num(1) => { return 11; },\n\
        .Num(_) => { return 12; },\n\
        .Text(_) => { return 13; },\n\
    }\n\
}\n\
function flag(b: bool): i32 {\n\
    if (let true = b) { return 1; }\n\
    return 0;\n\
}\n\
function probe(x: i32): i32 {\n\
    if (let 0 | 1 = x) { return 7; }\n\
    if (let 2 = x) { return 8; }\n\
    return 9;\n\
}\n\
function main(): void {\n\
    print(classify(0));\n\
    print(classify(1));\n\
    print(classify(3));\n\
    print(classify(9));\n\
    print(describe(Code.Num(0)));\n\
    print(describe(Code.Num(1)));\n\
    print(describe(Code.Num(7)));\n\
    print(describe(Code.Text(\"x\")));\n\
    print(flag(true));\n\
    print(flag(false));\n\
    print(probe(0));\n\
    print(probe(1));\n\
    print(probe(2));\n\
    print(probe(5));\n\
}\n";
    assert_eq!(
        check_both("tn_enum_literal_patterns", source),
        "10020030040010111213107789"
    );
}

#[test]
fn enum_tuple_payload() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    // G07 core fix round 1: tuple sub-patterns destructure through the
    // existing HIR helper (no silent zeros).
    let source = "\
enum Token { Word((i32, i32)), Number(i32), }\n\
function main(): void {\n\
    let t = Token.Word((1, 2));\n\
    if (let .Word((a, b)) = t) {\n\
        print(a);\n\
        print(b);\n\
    }\n\
}\n";
    assert_eq!(check_both("tn_enum_tuple", source), "12");
}

#[test]
fn enum_payload_gc_pressure() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    // G07 core: string payloads inside a heap array survive collection —
    // the tag-switched `tn_trace` marks the active variant's fields.
    let source = "\
enum Token { Word(string), Number(i32), }\n\
function main(): void {\n\
    let xs = [Token.Word(\"a\"), Token.Number(1), Token.Word(\"b\")];\n\
    for x of xs {\n\
        match (x) {\n\
            .Word(s) => { print(s); },\n\
            .Number(n) => { print(n); },\n\
        }\n\
    }\n\
}\n";
    assert_eq!(
        check_both_env("tn_enum_gc", source, &[("TN_GC_THRESHOLD", "1")]),
        "a1b"
    );
}

#[test]
fn enum_drop_glue_emit() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    // G07 rev 11: an enum with an owned payload is a drop obligation; both
    // backends must emit a tag-dispatching drop of the active variant's payload
    // (the runtime `tn_dealloc` is currently a no-op, so this asserts the
    // emitted glue and the byte-identical run output). No `match` is present,
    // so the only payload-field dealloc in the emitted code is the drop.
    let source = "\
enum Holder { S([i32]), N }\n\
function make(): [i32] { let n = 7; return [n, n]; }\n\
function main(): void {\n\
    let h = Holder.S(make());\n\
    print(0);\n\
}\n";
    assert_eq!(check_both("tn_enum_drop", source), "0");
    let (llvm, c) = emit_backends("tn_enum_drop_emit", source);
    assert_c!(
        c.contains(".payload.v0.f0).ptr)") && c.contains("tn_dealloc((void*)("),
        "C drop glue missing tag-dispatching payload drop:\n{c}"
    );
    assert!(
        llvm.contains("call void @tn_dealloc(ptr"),
        "LLVM drop glue missing payload dealloc:\n{llvm}"
    );
}

#[test]
fn enum_nested_drop_glue() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    // G07 rev 11: drop obligations compose through nesting — a struct holding a
    // droppable enum, and an enum holding a struct with a heap `string`.
    let source = "\
enum Holder { S([i32]), N }\n\
struct Wrap { h: Holder }\n\
struct Inner { name: [i32] }\n\
enum Outer { Body(Inner), Empty }\n\
function make(n: i32): [i32] { return [n, n]; }\n\
function main(): void {\n\
    let w = Wrap(Holder.S(make(1)));\n\
    let o = Outer.Body(Inner(make(2)));\n\
    match (w.h) {\n\
        .S(s) => { print(s[0]); },\n\
        .N => { print(-1); },\n\
    }\n\
    match (o) {\n\
        .Body(inner) => { print(inner.name[0]); },\n\
        .Empty() => { print(-2); },\n\
    }\n\
}\n";
    assert_eq!(check_both("tn_enum_nested_drop", source), "12");
    let (llvm, c) = emit_backends("tn_enum_nested_drop_emit", source);
    assert_c!(
        c.contains("tn_dealloc((void*)("),
        "C nested drop glue missing payload dealloc:\n{c}"
    );
    assert!(
        llvm.contains("call void @tn_dealloc(ptr"),
        "LLVM nested drop glue missing payload dealloc:\n{llvm}"
    );
}

#[test]
fn enum_heap_payload_gc_survival() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    // G07 rev 11: with a collection forced on every allocation, an array of
    // enums whose active variants carry *heap* strings (produced by `concat`,
    // not literals) must keep those strings alive through the precise,
    // tag-switched per-enum trace of the slice element descriptor.
    let source = "\
enum Token { Word(string), Number(i32) }\n\
function mk(n: i32): string { return `w=${n}`; }\n\
function main(): void {\n\
    let xs = [Token.Word(mk(1)), Token.Number(2), Token.Word(mk(3))];\n\
    let i = 0;\n\
    while (i < 1000) {\n\
        let junk = [Token.Word(mk(9)), Token.Number(8)];\n\
        i = i + 1;\n\
    }\n\
    match (xs[0]) {\n\
        .Word(s) => { print(s); },\n\
        .Number(n) => { print(n); },\n\
    }\n\
    match (xs[1]) {\n\
        .Word(s) => { print(s); },\n\
        .Number(n) => { print(n); },\n\
    }\n\
    match (xs[2]) {\n\
        .Word(s) => { print(s); },\n\
        .Number(n) => { print(n); },\n\
    }\n\
}\n";
    assert_eq!(
        check_both_env("tn_enum_heap_gc", source, &[("TN_GC_THRESHOLD", "1")]),
        "w=12w=3"
    );
}

#[test]
fn enum_nested_heap_payload_gc_survival() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    // G07 rev 11: the same survival through a struct wrapping the enum, in a
    // heap slice, under forced collection (locks the nested precise trace).
    let source = "\
enum Holder { S(string), N }\n\
struct Wrap { h: Holder }\n\
function make(n: i32): Wrap { return Wrap(Holder.S(`v=${n}`)); }\n\
function main(): void {\n\
    let xs: [Wrap] = [make(1), make(2)];\n\
    let i = 0;\n\
    while (i < 1000) {\n\
        let junk: [Wrap] = [make(7), make(8)];\n\
        i = i + 1;\n\
    }\n\
    match (xs[0].h) {\n\
        .S(s) => { print(s); },\n\
        .N => { print(-1); },\n\
    }\n\
    match (xs[1].h) {\n\
        .S(s) => { print(s); },\n\
        .N => { print(-2); },\n\
    }\n\
}\n";
    assert_eq!(
        check_both_env("tn_enum_nested_gc", source, &[("TN_GC_THRESHOLD", "1")]),
        "v=1v=2"
    );
}

#[test]
fn enum_class_payload_gc_survival() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    // G07 rev 11: an enum payload holding a directly-managed class handle in a
    // heap slice stays alive under a forced collection on every allocation; the
    // per-enum, tag-switched trace marks the active variant's handle. This also
    // covers the LLVM opaque-pointer enum ctor/payload path (a class payload is
    // a `ptr`, which the old `bitcast ptr … to ptr*` rejected).
    let source = "\
class Box { n: i32 }\n\
enum Slot { Filled(Box), Empty }\n\
function mk(n: i32): Slot { return Slot.Filled(Box(n)); }\n\
function main(): void {\n\
    let xs: [Slot] = [mk(11), Slot.Empty, mk(33)];\n\
    let i = 0;\n\
    while (i < 1000) {\n\
        let junk: [Slot] = [mk(1), mk(2)];\n\
        i = i + 1;\n\
    }\n\
    match (xs[0]) {\n\
        .Filled(b) => { print(b.n); },\n\
        .Empty => { print(-1); },\n\
    }\n\
    match (xs[2]) {\n\
        .Filled(b) => { print(b.n); },\n\
        .Empty => { print(-2); },\n\
    }\n\
}\n";
    assert_eq!(
        check_both_env("tn_enum_class_gc", source, &[("TN_GC_THRESHOLD", "1")]),
        "1133"
    );
}

#[test]
fn extend_methods() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    let source = "\
struct User { name: string }\n\
extension User {\n\
    function greeted(read self): string { return `hi ${self.name}`; }\n\
    function label(read self, tag: string): string { return `${tag}:${self.name}`; }\n\
}\n\
function main(): void {\n\
    let u = User(\"dan\");\n\
    print(u.greeted());\n\
    print(u.label(\"id\"));\n\
}\n";
    assert_eq!(check_both("tn_methods", source), "hi danid:dan");
}

#[test]
fn interface_implements() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    let source = r###"interface Printable { @effect_ceiling("may_suspend,opaque_io", "may_suspend,opaque_io")  function print(read self): void; }
struct User { name: string }
User implements Printable {
function print(read self): void { print(self.name); }
}
function main(): void { let u = User("dan"); u.print(); }
"###;
    assert_eq!(check_both("tn_iface", source), "dan");
}

#[test]
fn explicit_overload() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    let source = "\
struct User { name: string }\n\
struct Vec3 { x: i32, y: i32, z: i32 }\n\
function show_user(read value: User): void { print(value.name); }\n\
function show_vec3(read value: Vec3): void { print(value.x); }\n\
function show_string(read value: string): void { print(value); }\n\
function show = overload { show_user, show_vec3, show_string };\n\
function main(): void {\n\
    show(User(\"dan\"));\n\
    show(Vec3(1, 2, 3));\n\
    show(\"hi\");\n\
}\n";
    assert_eq!(check_both("tn_overload", source), "dan1hi");
}

#[test]
fn overload_access_filter() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    // Phase 24 rev 4 (G08): the read-bound receiver selects the `read self`
    // member and the read-bound argument selects the `read` free member.
    let source = "\
struct S { v: i32 }\n\
extension S {\n\
    function get_ro(read self): i32 { return self.v; }\n\
    function get_rw(write self): i32 { self.v = self.v + 100; return self.v; }\n\
    function get = overload { get_ro, get_rw };\n\
}\n\
function free_pick(read x: S): i32 { return x.v; }\n\
function free_pickw(write x: S): i32 { return x.v + 1000; }\n\
function free = overload { free_pick, free_pickw };\n\
function main(): void {\n\
    let s = S(5);\n\
    let read r = s;\n\
    print(r.get());\n\
    print(free(r));\n\
}\n";
    assert_eq!(check_both("tn_overload_access", source), "55");
}

#[test]
fn constrained_generic_overload_ranking() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    // Phase 24 rev 7 (G08): the constrained generic outranks the unconstrained
    // one for a `Drawable` argument, and an unmet bound is filtered before
    // ordering so the unconstrained member wins for a non-implementer. The
    // chosen member is observable in the output on both backends.
    let source = r###"interface Drawable { @effect_ceiling("may_suspend,opaque_io", "may_suspend,opaque_io")  function draw(read self): i32; }
struct Shape { v: i32 }
struct Plain { v: i32 }
Shape implements Drawable { function draw(read self): i32 { return self.v; } }
function pick_c<T: Drawable>(read x: T): i32 { return 1; }
function pick_u<U>(read x: U): i32 { return 2; }
function pick = overload { pick_c, pick_u };
function main(): void {
let s = Shape(7);
print(pick(s));
let p = Plain(9);
print(pick(p));
}
"###;
    assert_eq!(check_both("tn_constrained_generic_rank", source), "12");
}

#[test]
fn loop_element_receiver_access() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    // Phase 24 rev 7 (G08): a default `for` element binding is `read`, so a
    // `read self` method call through it is accepted; a `for write` element is
    // `write`, so a `write self` call is accepted. Both dispatch statically and
    // agree byte-for-byte across backends.
    let source = "\
struct Item { v: i32 }\n\
extension Item {\n\
    function peek(read self): i32 { return self.v; }\n\
    function bump(write self): i32 { self.v = self.v + 1; return self.v; }\n\
}\n\
function main(): void {\n\
    let items: [Item] = [Item(1), Item(2)];\n\
    let sum = 0;\n\
    for it of items { sum = sum + it.peek(); }\n\
    print(sum);\n\
    let mutables: [Item] = [Item(10), Item(20)];\n\
    for write item of mutables { print(item.bump()); }\n\
}\n";
    assert_eq!(check_both("tn_loop_element_access", source), "31121");
}

#[test]
fn single_method_receiver_access_satisfied() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    // Phase 24 rev 5 (G08): the single (non-overload) method path must accept
    // every access combination the method's declared `self` access allows:
    // read -> read self, write -> read/write self, owned -> read/write/move.
    let source = "\
class Data {\n\
    v: i32,\n\
    function read_v(read self): i32 { return self.v; }\n\
    function bump(write self): void { self.v = self.v + 1; }\n\
}\n\
struct Token { id: i32 }\n\
extension Token {\n\
    function read_id(read self): i32 { return self.id; }\n\
    function consume(move self): i32 { return self.id; }\n\
}\n\
function read_read(read d: Data): i32 { return d.read_v(); }\n\
function write_read(write d: Data): i32 { return d.read_v(); }\n\
function write_write(write d: Data): void { d.bump(); }\n\
function owned_rw(d: Data): i32 { d.bump(); return d.read_v(); }\n\
function read_token(read t: Token): i32 { return t.read_id(); }\n\
function owned_move(t: Token): i32 { return t.consume(); }\n\
function main(): void {\n\
    print(read_read(Data(1)));\n\
    print(write_read(Data(2)));\n\
    write_write(Data(3));\n\
    print(owned_rw(Data(4)));\n\
    print(read_token(Token(5)));\n\
    print(owned_move(Token(6)));\n\
}\n";
    assert_eq!(check_both("tn_single_method_access", source), "12556");
}

#[test]
fn generic_bounds_static_dispatch() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    let source = r###"interface Drawable { @effect_ceiling("may_suspend,opaque_io", "may_suspend,opaque_io")  function draw(read self): void; }
struct Circle { r: i32 }
struct Square { s: i32 }
Circle implements Drawable { function draw(read self): void { print("circle"); } }
Square implements Drawable { function draw(read self): void { print("square"); } }
function render<T: Drawable>(read value: T): void { value.draw(); }
function main(): void { render(Circle(1)); render(Square(2)); }
"###;
    assert_eq!(check_both("tn_bounds", source), "circlesquare");
}

#[test]
fn interface_default_methods() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    let source = r###"interface Display { @effect_ceiling("may_suspend,opaque_io", "may_suspend,opaque_io")
function display(read self): string; @effect_ceiling("may_suspend,opaque_io", "may_suspend,opaque_io")
function describe(read self, prefix: string): string { return `${prefix}${self.display()}`; }
}
struct A { v: string }
struct B { v: string }
A implements Display { function display(read self): string { return self.v.clone(); } }
B implements Display {
function display(read self): string { return self.v.clone(); }
function describe(read self, prefix: string): string { return `${prefix}B:${self.v}`; }
}
function main(): void {
let a = A("a");
let b = B("b");
print(a.describe("x"));
print(b.describe("y"));
}
"###;
    assert_eq!(check_both("tn_defaults", source), "xayB:b");
}

#[test]
fn dynamic_interface_default_method() {
    if !clang_available() {
        return;
    }
    let source = r###"interface Value { @effect_ceiling("may_suspend,opaque_io", "may_suspend,opaque_io")
function base(read self): i64; @effect_ceiling("may_suspend,opaque_io", "may_suspend,opaque_io")
function get(read self, n: i64): i64 { return self.base() + n; }
}
interface More extends Value {}
struct A {}
struct B {}
class C {}
struct D {}
A implements Value { function base(read self): i64 { return 6; } }
B implements Value {
function base(read self): i64 { return 8; }
function get(read self, n: i64): i64 { return 8 + n; }
}
C implements Value { function base(read self): i64 { return 10; } }
D implements More { function base(read self): i64 { return 12; } }
function get(read v: Value): i64 { return v.get(1); }
function main(): void { print(get(A())); print(get(B())); print(get(C())); print(get(D())); }
"###;
    assert_eq!(check_both("tn_dynamic_default", source), "791113");
}

#[test]
fn projected_read_write_bindings() {
    if !clang_available() {
        return;
    }
    let source = "\
struct Pair { a: i64, b: i64 }\n\
struct Bag { xs: [i32] }\n\
function main(): void {\n\
    let p = Pair(3, 5);\n\
    let read x = p.a;\n\
    let write y = p.b;\n\
    y = y + x;\n\
    p.b = y;\n\
    print(p.b);\n\
    let bag = Bag([1, 2, 3]);\n\
    let sum = 0;\n\
    for v of bag.xs { sum = sum + v; }\n\
    print(sum);\n\
}\n";
    assert_eq!(check_both("tn_projected_access", source), "86");
}

#[test]
fn write_binding_updates_source_place() {
    if !clang_available() {
        return;
    }
    let source = "\
struct Inner { value: i64 }\n\
struct Outer { inner: Inner }\n\
class Box { value: i64 }\n\
function main(): void {\n\
    let x = 1;\n\
    let write y = x;\n\
    y = 7;\n\
    print(x);\n\
    let outer = Outer(Inner(2));\n\
    let write z = outer.inner;\n\
    z.value = 9;\n\
    print(outer.inner.value);\n\
    let write leaf = outer.inner.value;\n\
    leaf = 11;\n\
    print(outer.inner.value);\n\
    let box = Box(4);\n\
    let write class_field = box.value;\n\
    class_field = 13;\n\
    print(box.value);\n\
}\n";
    assert_eq!(check_both("tn_write_binding_source", source), "791113");
}

#[test]
fn class_runtime() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    // Classes run on both backends: GC-allocated handles, fields, methods, and
    // write-receiver mutation propagate through the shared object.
    let source = "\
class Counter {\n\
    n: i32,\n\
    function inc(write self): void { self.n = self.n + 1; }\n\
    function get(read self): i32 { return self.n; }\n\
}\n\
function main(): void {\n\
    let c = Counter(0);\n\
    c.inc();\n\
    c.inc();\n\
    print(c.get());\n\
}\n";
    assert_eq!(check_both("tn_class_run", source), "2");
}

#[test]
fn virtual_dispatch() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    // Dynamic dispatch: a virtual call on an `Animal` receiver selects the
    // implementation by the object's runtime vtable.
    let source = r###"class Animal {
name: string,
 @effect_ceiling("may_suspend,opaque_io", "may_suspend,opaque_io") virtual function speak(read self): string { return "animal"; }
}
class Dog extends Animal {
breed: string,
override function speak(read self): string { return "dog"; }
}
function onAnimal(read a: Animal): string { return a.speak(); }
function main(): void {
let a = Animal("a");
let d = Dog("d", "lab");
print(onAnimal(a));
print(onAnimal(d));
}
"###;
    assert_eq!(check_both("tn_vdispatch", source), "animaldog");
}

#[test]
fn class_handle_aliasing() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    // Reference semantics (Phase 25 rev 3): a `read` binding aliases the object
    // for shared reads; moving the handle (`move a`) transfers ownership and
    // preserves object identity.
    let source = "\
class Counter {\n\
    n: i32,\n\
    function inc(write self): void { self.n = self.n + 1; }\n\
    function get(read self): i32 { return self.n; }\n\
}\n\
function main(): void {\n\
    let a = Counter(0);\n\
    let read view = a;\n\
    print(view.get());\n\
    let b = move(a);\n\
    b.inc();\n\
    b.inc();\n\
    print(b.get());\n\
}\n";
    assert_eq!(check_both("tn_alias", source), "02");
}

#[test]
fn class_composition() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    // Classes may hold other class handles as fields; nested field access and
    // method access work.
    let source = "\
class Point { x: i32, y: i32 }\n\
class Line {\n\
    a: Point,\n\
    b: Point,\n\
    function sum(read self): i32 { return self.a.x + self.b.y; }\n\
}\n\
function main(): void {\n\
    let p = Point(1, 2);\n\
    let q = Point(3, 4);\n\
    let l = Line(p, q);\n\
    print(l.a.x);\n\
    print(l.b.y);\n\
    print(l.sum());\n\
}\n";
    assert_eq!(check_both("tn_compose", source), "145");
}

#[test]
fn interface_values() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    // An interface used as a value type: `describe(shape: Shape)` receives a fat
    // pointer and dispatches `shape.area()` through its itable.
    let source = r###"interface Shape { @effect_ceiling("may_suspend,opaque_io", "may_suspend,opaque_io")  function area(read self): i32; }
class Rect {
w: i32,
h: i32,
function area(read self): i32 { return self.w * self.h; }
}
class Square {
s: i32,
function area(read self): i32 { return self.s * self.s; }
}
Rect implements Shape { }
Square implements Shape { }
function describe(read shape: Shape): i32 { return shape.area(); }
function main(): void {
let r = Rect(3, 4);
let s = Square(5);
print(describe(r));
print(describe(s));
}
"###;
    assert_eq!(check_both("tn_iface_val", source), "1225");
}

#[test]
fn interface_write_receiver_struct_dispatch() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    let source = r###"interface Counter { @effect_ceiling("may_suspend,opaque_io", "may_suspend,opaque_io")  function bump(write self): i32; }
struct Value { n: i32 }
Value implements Counter {
    function bump(write self): i32 { self.n = self.n + 1; return self.n; }
}
function main(): void {
    let write c: Counter = Value(2);
    print(c.bump());
    print(c.bump());
}
"###;
    assert_eq!(check_both("tn_iface_write_receiver", source), "34");
}

#[test]
fn interface_values_struct_and_class() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    // A heterogeneous interface value: struct and class implementers coexist,
    // dispatched at runtime through their itables (struct receivers via a
    // trampoline).
    let source = r###"interface Shape { @effect_ceiling("may_suspend,opaque_io", "may_suspend,opaque_io")  function area(read self): i32; }
struct Rect { w: i32, h: i32 }
class Circle { r: i32 }
Rect implements Shape { function area(read self): i32 { return self.w * self.h; } }
Circle implements Shape { function area(read self): i32 { return 3 * self.r * self.r; } }
function describe(read s: Shape): i32 { return s.area(); }
function main(): void {
print(describe(Rect(2, 3)));
print(describe(Circle(2)));
}
"###;
    assert_eq!(check_both("tn_iface_mixed", source), "612");
}

#[test]
fn single_value_interface_coercion() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    // Single-value interface coercion (Phase 27 rev 4, G08): `let x: I = v`,
    // assignment `x = v`, and `return v` from a function returning `I` build
    // the `{data, itable}` fat pointer and dispatch through the itable on both
    // backends, as does assigning a *different* implementer to an
    // interface-typed field (the itable must not go stale). Class implementers
    // may escape the frame (heap-stable `data`); a struct implementer is
    // confined to it (returning one is E0301, checked by
    // interface_value_struct_return.tn).
    let source = r###"interface Shape { @effect_ceiling("may_suspend,opaque_io", "may_suspend,opaque_io")  function area(read self): i32; }
class Circle { r: i32 }
class Square { s: i32 }
struct Rect { w: i32, h: i32 }
struct Holder { shape: Shape }
Circle implements Shape { function area(read self): i32 { return 3 * self.r * self.r; } }
Square implements Shape { function area(read self): i32 { return 10 + self.s; } }
Rect implements Shape { function area(read self): i32 { return self.w * self.h; } }
function area_of(s: Shape): i32 { return s.area(); }
function make(): Shape { return Circle(2); }
function class_let_and_assign(): i32 {
let s: Shape = Circle(1);
s = Circle(2);
return area_of(s);
}
function struct_confined(): i32 {
let r = Rect(2, 3);
let s: Shape = r;
return area_of(s);
}
function struct_assign(): i32 {
let s: Shape = Rect(1, 1);
s = Rect(2, 2);
return s.area();
}
function field_reassign(): i32 {
let h = Holder(Circle(1));
let first = h.shape.area();
h.shape = Square(5);
return first * 100 + h.shape.area();
}
function main(): void {
print(area_of(make()));
print(class_let_and_assign());
print(struct_confined());
print(struct_assign());
print(area_of(Rect(2, 5)));
print(field_reassign());
}
"###;
    assert_eq!(check_both("tn_iface_single", source), "12126410315");
}

#[test]
fn result_type() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    // `Result<T, E>` construction and `if let` on Ok/Err.
    let source = "\
function load(ok: bool): Result<i32, string> {\n\
    if (ok) { return Ok(1); }\n\
    return Err(\"bad\");\n\
}\n\
function main(): void {\n\
    let a = load(true);\n\
    if (let Ok(v) = a) { print(v); }\n\
    let b = load(false);\n\
    if (let Ok(v) = b) { print(v); } else { print(\"err\"); }\n\
}\n";
    assert_eq!(check_both("tn_result", source), "1err");
}

#[test]
fn try_else_result() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    // `try … else return` yields the Ok payload or returns the Err early.
    let source = "\
function parse(ok: bool): Result<i32, string> {\n\
    if (ok) { return Ok(7); }\n\
    return Err(\"bad\");\n\
}\n\
function run(ok: bool): Result<i32, string> {\n\
    let v = try parse(ok) else return;\n\
    return Ok(v + 1);\n\
}\n\
function main(): void {\n\
    let a = run(true);\n\
    if (let Ok(v) = a) { print(v); } else { print(\"err\"); }\n\
    let b = run(false);\n\
    if (let Ok(v) = b) { print(v); } else { print(\"err\"); }\n\
}\n";
    assert_eq!(check_both("tn_try", source), "8err");
}

#[test]
fn try_else_result_bind() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    // `else (let error)` binds the Result residual payload.
    let source = "\
function parse(ok: bool): Result<i32, string> {\n\
    if (ok) { return Ok(7); }\n\
    return Err(\"bad\");\n\
}\n\
function run(ok: bool): i32 {\n\
    let v = try parse(ok) else (let error) { print(error); return -1; };\n\
    return v;\n\
}\n\
function main(): void {\n\
    print(run(true));\n\
    print(run(false));\n\
}\n";
    assert_eq!(check_both("tn_try_bind", source), "7bad-1");
}

#[test]
fn try_else_result_fallback() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    // A fallback `else` unifies with the success payload type.
    let source = "\
function parse(ok: bool): Result<i32, string> {\n\
    if (ok) { return Ok(7); }\n\
    return Err(\"bad\");\n\
}\n\
function run(ok: bool): i32 {\n\
    let v = try parse(ok) else { 0 };\n\
    return v;\n\
}\n\
function main(): void {\n\
    print(run(true));\n\
    print(run(false));\n\
}\n";
    assert_eq!(check_both("tn_try_fallback", source), "70");
}

#[test]
fn try_else_owned_payload() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    // A non-`Copy` success payload is moved out of the operand exactly once,
    // and a non-`Copy` residual error is moved into the handler (no double
    // drop, no leak).
    let source = "\
function parse(ok: bool): Result<string, string> {\n\
    if (ok) { return Ok(\"good\"); }\n\
    return Err(\"bad\");\n\
}\n\
function run(ok: bool): Result<string, string> {\n\
    let s = try parse(ok) else (let error) { return Err(error); };\n\
    return Ok(s);\n\
}\n\
function main(): void {\n\
    let a = run(true);\n\
    if (let Ok(s) = a) { print(s); } else { print(\"err\"); }\n\
    let b = run(false);\n\
    if (let Err(e) = b) { print(e); } else { print(\"ok\"); }\n\
}\n";
    assert_eq!(check_both("tn_try_owned", source), "goodbad");
}

#[test]
fn try_else_handler_capture_mutation() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    // A captured `Copy` variable mutated *only* inside a `try … else` handler
    // must still be captured by reference, so the mutation is observable.
    let source = "\
function find(ok: bool): i32? {\n\
    if (ok) { return 5; }\n\
    return none;\n\
}\n\
function main(): void {\n\
    let count = 0;\n\
    let bump = () => {\n\
        let v = try find(false) else {\n\
            count += 1;\n\
            return 0;\n\
        };\n\
        return v;\n\
    };\n\
    bump();\n\
    print(count);\n\
}\n";
    assert_eq!(check_both("tn_try_capture", source), "1");
}

#[test]
fn try_else_optional_return() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    // `try … else return` on `T?` propagates `none`.
    let source = "\
function find(ok: bool): i32? {\n\
    if (ok) { return 5; }\n\
    return none;\n\
}\n\
function run(ok: bool): i32? {\n\
    let v = try find(ok) else return;\n\
    return v + 1;\n\
}\n\
function main(): void {\n\
    let a = run(true);\n\
    if (let x = a) { print(x); } else { print(\"none\"); }\n\
    let b = run(false);\n\
    if (let x = b) { print(x); } else { print(\"none\"); }\n\
}\n";
    assert_eq!(check_both("tn_try_opt", source), "6none");
}

#[test]
fn try_else_optional_fallback() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    // A fallback `else` on `T?` unifies with the payload type.
    let source = "\
function find(ok: bool): i32? {\n\
    if (ok) { return 5; }\n\
    return none;\n\
}\n\
function run(ok: bool): i32 {\n\
    let v = try find(ok) else { -1 };\n\
    return v;\n\
}\n\
function main(): void {\n\
    print(run(true));\n\
    print(run(false));\n\
}\n";
    assert_eq!(check_both("tn_try_opt_fb", source), "5-1");
}

#[test]
fn optional_none() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    // `none` constructs the empty Optional; `if let` distinguishes it.
    let source = "\
struct User { name: string }\n\
function find(ok: bool): User? {\n\
    if (ok) { return User(\"dan\"); }\n\
    return none;\n\
}\n\
function main(): void {\n\
    let a = find(true);\n\
    if (let u = a) { print(u.name); } else { print(\"none\"); }\n\
    let b = find(false);\n\
    if (let u = b) { print(u.name); } else { print(\"none\"); }\n\
}\n";
    assert_eq!(check_both("tn_none", source), "dannone");
}

#[test]
fn while_let_stateful() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    // `while let` over a stateful class iterator yielding `none` to terminate.
    let source = "\
class Counter {\n\
    remaining: i32,\n\
    function next(write self): i32? {\n\
        if (self.remaining <= 0) { return none; }\n\
        self.remaining = self.remaining - 1;\n\
        return self.remaining;\n\
    }\n\
}\n\
function main(): void {\n\
    let c = Counter(3);\n\
    while (let v = c.next()) { print(v); }\n\
}\n";
    assert_eq!(check_both("tn_whilelet", source), "210");
}

#[test]
fn slice_literals() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    // Slice literals: indexing, passing to a function, and `for...of`.
    let source = "\
function second(read xs: [i32]): i32 { return xs[1]; }\n\
function main(): void {\n\
    let xs = [10, 20, 30];\n\
    print(xs[0]);\n\
    print(xs[2]);\n\
    print(second(xs));\n\
    for v of [1, 2, 3] { print(v); }\n\
}\n";
    assert_eq!(check_both("tn_slice", source), "103020123");
}

#[test]
fn interface_value_collections() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    // Heterogeneous interface-value collections (Phase 27 rev 3, G08):
    // struct and class implementers share one `[Shape]` slice; indexing,
    // `for...of`/`for...in`, slice parameters, reassignment, literal call
    // arguments, and literal returns dispatch through each element's itable.
    // Loop bodies dispatch through a static helper: direct dynamic dispatch
    // inside a `for` body over the same collection is E1101 under Phase 23
    // rev 2's conservative unknown-effect rule (recorded follow-up).
    let source = r###"interface Shape { @effect_ceiling("may_suspend,opaque_io", "may_suspend,opaque_io")
function area(read self): i32;
}
struct Rect {
w: i32,
h: i32,
}
class Circle {
r: i32,
}
Rect implements Shape {
function area(read self): i32 { return self.w * self.h; }
}
Circle implements Shape {
function area(read self): i32 { return 3 * self.r * self.r; }
}
function area_of(s: Shape): i32 { return s.area(); }
function total(read shapes: [Shape]): i32 {
let sum = 0;
for s of shapes { sum = sum + area_of(s); }
return sum;
}
function make(): [Shape] { return [Circle(1), Circle(2)]; }
function indexed(read shapes: [Shape]): void {
let j = 0;
while (j < 2) { print(shapes[j].area()); j = j + 1; }
}
function main(): void {
let shapes: [Shape] = [Rect(2, 3), Circle(2)];
print(shapes[0].area());
print(shapes[1].area());
print(total(shapes));
print(total([Rect(1, 2), Circle(1)]));
print(total(make()));
shapes = [Circle(3), Rect(1, 1)];
indexed(shapes);
for s of shapes { print(area_of(s)); }
for i in shapes { print(area_of(shapes[i])); }
}
"###;
    assert_eq!(
        check_both("tn_iface_collection", source),
        "61218515271271271"
    );
}

#[test]
fn interface_slice_literal_overload_ranking() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    // Phase 24 rev 6 (G08): per-element interface-slice literal ranking in both
    // overload resolvers. `[Circle(2), Rect(3)]` ranks against `[Shape]` (an
    // allowed per-element conversion) while `[7, 8]` keeps its exact `[i32]`
    // match; the chosen member observes the same result on both backends.
    let source = r###"interface Shape { @effect_ceiling("may_suspend,opaque_io", "may_suspend,opaque_io")
function area(read self): i32;
}
class Circle {
r: i32,
function area(read self): i32 { return self.r * self.r; }
}
class Rect {
w: i32,
function area(read self): i32 { return self.w; }
}
Circle implements Shape {
}
Rect implements Shape {
}
function show_shapes(read xs: [Shape]): i32 { return xs[0].area(); }
function show_ints(read xs: [i32]): i32 { return xs[0]; }
function show = overload { show_shapes, show_ints };
struct Canvas {
n: i32,
}
extension Canvas {
function draw_shapes(read self, xs: [Shape]): i32 { return xs[0].area(); }
function draw_ints(read self, xs: [i32]): i32 { return xs[0]; }
function draw = overload { draw_shapes, draw_ints };
}
function main(): void {
print(show([Circle(2), Rect(3)]));
print(show([7, 8]));
let c = Canvas(1);
print(c.draw([Circle(2), Rect(3)]));
print(c.draw([9, 10]));
}
"###;
    assert_eq!(check_both("tn_iface_slice_overload", source), "4749");
}

#[test]
fn forbody_dynamic_dispatch() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    // Phase 27 rev 6 / Phase 23 rev 3 (G08): dynamic dispatch lexically inside
    // a `for` body over the same collection is accepted when the dispatch
    // contract does not mutate iteration state (a `read self` method is
    // read-only). Covers struct and class interface implementers over
    // `for...of`/`for...in` and a virtual call with an overriding subclass;
    // both backends must agree byte-for-byte.
    let source = r###"interface Shape { @effect_ceiling("may_suspend,opaque_io", "may_suspend,opaque_io")
function area(read self): i32;
}
struct Rect {
w: i32,
h: i32,
}
class Circle {
r: i32,
}
Rect implements Shape {
function area(read self): i32 { return self.w * self.h; }
}
Circle implements Shape {
function area(read self): i32 { return 3 * self.r * self.r; }
}
class Base {
 @effect_ceiling("may_suspend,opaque_io", "may_suspend,opaque_io") virtual function label(read self): i32 { return 0; }
}
class Tagged extends Base {
n: i32,
override function label(read self): i32 { return self.n + 10; }
}
function main(): void {
let shapes: [Shape] = [Rect(2, 3), Circle(2), Rect(1, 1)];
let sum = 0;
for s of shapes { sum = sum + s.area(); }
print(sum);
for i in shapes { print(shapes[i].area()); }
let t0: Base = Tagged(1);
let t1: Base = Tagged(2);
let tags: [Base] = [t0, t1];
for t of tags { print(t.label()); }
}
"###;
    assert_eq!(check_both("tn_forbody_dispatch", source), "1961211112");
}

#[test]
fn interface_collection_gc_survival() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    // Storage/GC (Phase 27 rev 3, G08): `data` pointers are traced through
    // interface-slice elements by the existing per-type `tn_trace_*`
    // generation. Forcing a collection on every allocation must not collect
    // the class objects reachable only through a live interface slice.
    let source = r###"interface Shape { @effect_ceiling("may_suspend,opaque_io", "may_suspend,opaque_io")
function area(read self): i32;
}
struct Rect {
w: i32,
h: i32,
}
class Circle {
r: i32,
}
Rect implements Shape {
function area(read self): i32 { return self.w * self.h; }
}
Circle implements Shape {
function area(read self): i32 { return 3 * self.r * self.r; }
}
function area_of(s: Shape): i32 { return s.area(); }
function main(): void {
let shapes: [Shape] = [Circle(2), Rect(1, 1), Circle(3)];
let i = 0;
while (true) { if (i > 5000) { break; } let s = `a${"b"}c`; i += 1; }
print(shapes[0].area());
print(shapes[1].area());
print(shapes[2].area());
for s of shapes { print(area_of(s)); }
}
"###;
    assert_eq!(
        check_both_env(
            "tn_iface_collection_gc",
            source,
            &[("TN_GC_THRESHOLD", "1")]
        ),
        "1212712127"
    );
}

#[test]
fn class_handle_stack_root_gc_survival() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    // Phase 27 rev 5 (G08): a class handle held only in a frame local (storage
    // classification `Heap + Traced`) is a conservative stack root, and the
    // class object is traced by the Phase 18 precise class descriptor. Forcing
    // a collection on every allocation must not collect the object reachable
    // only through the live handle.
    let source = "\
class Counter {\n\
    n: i32,\n\
}\n\
function make(v: i32): Counter { return Counter(v); }\n\
function main(): void {\n\
    let c = make(7);\n\
    let i = 0;\n\
    while (true) { if (i > 5000) { break; } let s = `x${\"y\"}z`; i += 1; }\n\
    print(c.n);\n\
    print(c.n);\n\
}\n";
    assert_eq!(
        check_both_env(
            "tn_class_handle_stack_root_gc",
            source,
            &[("TN_GC_THRESHOLD", "1")]
        ),
        "77"
    );
}

#[test]
fn range_iteration() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    // Range literals: `for...of` yields elements, `for...in` yields indices,
    // and `..=` is inclusive.
    let source = "\
function main(): void {\n\
    let r = 1..4;\n\
    for i in r { print(i); }\n\
    for x of 0..=2 { print(x); }\n\
}\n";
    assert_eq!(check_both("tn_range", source), "012012");
}

#[test]
fn write_params_by_reference() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    // `write` parameters and `write self` receivers mutate the caller's value.
    let source = "\
struct Counter { n: i32 }\n\
function bump(write c: Counter): void { c.n = c.n + 1; }\n\
extension Counter { function inc(write self): void { self.n = self.n + 1; } }\n\
function main(): void {\n\
    let c = Counter(0);\n\
    bump(c);\n\
    c.inc();\n\
    c.inc();\n\
    print(c.n);\n\
}\n";
    assert_eq!(check_both("tn_write_ref", source), "3");
}

#[test]
fn custom_iterator() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    // `for...of` over a custom type via a `next(write self): E?` protocol.
    let source = "\
class Countdown {\n\
    n: i32,\n\
    function next(write self): i32? {\n\
        if (self.n <= 0) { return none; }\n\
        self.n = self.n - 1;\n\
        return self.n;\n\
    }\n\
}\n\
struct Stepper { i: i32 }\n\
extension Stepper {\n\
    function next(write self): i32? {\n\
        if (self.i >= 3) { return none; }\n\
        let v = self.i;\n\
        self.i = self.i + 1;\n\
        return v;\n\
    }\n\
}\n\
function main(): void {\n\
    let c = Countdown(3);\n\
    for v of c { print(v); }\n\
    let s = Stepper(0);\n\
    for x of s { print(x); }\n\
}\n";
    assert_eq!(check_both("tn_custom_iter", source), "210012");
}

#[test]
fn tuples() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    // Tuple construction, `t.0` access, and returning a tuple.
    let source = "\
function pair(): (i32, i32) { return (4, 5); }\n\
function main(): void {\n\
    let t = (1, \"hi\", 3);\n\
    print(t.0);\n\
    print(t.1);\n\
    print(t.2);\n\
    let p = pair();\n\
    print(p.0 + p.1);\n\
}\n";
    assert_eq!(check_both("tn_tuples", source), "1hi39");
}

#[test]
fn custom_index_protocol() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    // `for...in` over a custom type via a `len(read self): i32` protocol.
    let source = "\
struct Row { n: i32 }\n\
extension Row { function len(read self): i32 { return self.n; } }\n\
class Grid {\n\
    n: i32,\n\
    function len(read self): i32 { return self.n; }\n\
}\n\
function main(): void {\n\
    let r = Row(3);\n\
    for i in r { print(i); }\n\
    let g = Grid(2);\n\
    for j in g { print(j); }\n\
}\n";
    assert_eq!(check_both("tn_custom_idx", source), "01201");
}

#[test]
fn match_statement() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    let source = "\
function label(read o: i32?): i32 {\n\
    match (o) { x => { return x; }, none => { return 0; }, }\n\
}\n\
function load(ok: bool): Result<i32, string> {\n\
    if (ok) { return Ok(1); }\n\
    return Err(\"bad\");\n\
}\n\
function show(r: Result<i32, string>): void {\n\
    match (r) { Ok(v) => { print(v); }, Err(e) => { print(e); }, }\n\
}\n\
function main(): void {\n\
    let a: i32? = 7;\n\
    let b: i32? = none;\n\
    print(label(a));\n\
    print(label(b));\n\
    show(load(true));\n\
    show(load(false));\n\
}\n";
    assert_eq!(check_both("tn_match", source), "701bad");
}

#[test]
fn is_check() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    let source = r###"interface Pet { @effect_ceiling("may_suspend,opaque_io", "may_suspend,opaque_io")  function pet_id(read self): i32; }
class Animal { name: i32,  @effect_ceiling("may_suspend,opaque_io", "may_suspend,opaque_io") virtual function speak(read self): i32 { return 0; } }
class Dog extends Animal { override function speak(read self): i32 { return 1; } }
class Cat extends Animal implements Pet {
function pet_id(read self): i32 { return 9; }
}
function describe(read a: Animal): void {
if (a is Dog) { print("dog"); }
else if (a is Pet) { print("pet"); }
else { print("animal"); }
}
function main(): void {
describe(Animal(1));
describe(Dog(2));
describe(Cat(3));
}
"###;
    assert_eq!(check_both("tn_is", source), "animaldogpet");
}

#[test]
fn template_primitives() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    let source = "\
function main(): void {\n\
    let n = 5;\n\
    let ok = true;\n\
    let x = 1.5;\n\
    print(`n=${n} ok=${ok} x=${x}`);\n\
}\n";
    assert_eq!(check_both("tn_fmt_prim", source), "n=5 ok=true x=1.5");
}

/// Phase 03 §5.11: `string.len()`/`is_empty()` and byte equality of `string`
/// agree on both backends, and a collection on every allocation keeps the
/// heap operands live.
#[test]
fn string_len_and_equality() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    let source = "\
function main(): void {\n\
    let a: string = \"abc\";\n\
    let b: string = \"abc\";\n\
    let e: string = \"\";\n\
    print(a.len());\n\
    print(e.is_empty());\n\
    print(a == b);\n\
    print(a != b);\n\
    print(e == a);\n\
}\n";
    assert_eq!(check_both("tn_str_len_eq", source), "3truetruefalsefalse");
    let gc = "\
function main(): void {\n\
    let i = 0;\n\
    let same = 0;\n\
    while (i < 20) {\n\
        let x: string = `k${i}`;\n\
        if (x == `k${i}`) {\n\
            same = same + 1;\n\
        }\n\
        i = i + 1;\n\
    }\n\
    print(same);\n\
}\n";
    assert_eq!(
        check_both_env("tn_str_gc_eq", gc, &[("TN_GC_THRESHOLD", "1")]),
        "20"
    );
}

#[test]
fn template_f32_matches_both_backends() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    let source = "function main(): void {\n\
        let x: f32 = 1.5;\n\
        print(`x=${x}`);\n\
    }\n";
    assert_eq!(check_both("tn_fmt_f32", source), "x=1.5");
}

#[test]
fn template_u64_preserves_unsigned_range() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    let source = "function main(): void {\n\
        let half: u64 = 9223372036854775807;\n\
        let n = half + half + 1;\n\
        print(`n=${n}`);\n\
        let small: u32 = 4294967295;\n\
        print(` s=${small}`);\n\
        let negative: i64 = -1;\n\
        print(` i=${negative}`);\n\
    }\n";
    assert_eq!(
        check_both("tn_fmt_u64", source),
        "n=18446744073709551615 s=4294967295 i=-1"
    );
}

#[test]
fn template_struct_interpolation_matches_both_backends() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    // G01 / Phases 7+8 rev 4: a struct renders `{ name: value, ... }` in
    // declaration order, with scalar and string fields, on both backends.
    // The parameter path exercises the by-reference (indirect) aggregate.
    let source = "\
struct Point { x: i32, y: i32 }\n\
struct Mixed { name: string, i: i64, big: u64, d: f64, ok: bool, p: Point }\n\
function show(c: Mixed): string { return `c=${c}`; }\n\
function main(): void {\n\
    let half: u64 = 9223372036854775807;\n\
    let huge = half + half + 1;\n\
    print(show(Mixed(\"bob\", -5, huge, 2.5, true, Point(1, 2))));\n\
    print(` again=${Point(3, 4)}`);\n\
}\n";
    assert_eq!(
        check_both("tn_fmt_struct", source),
        "c={ name: bob, i: -5, big: 18446744073709551615, d: 2.5, ok: true, p: { x: 1, y: 2 } } \
         again={ x: 3, y: 4 }"
    );
}

#[test]
fn template_composite_nested_interpolation_matches_both_backends() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    // Tuples, slices (including a slice of structs inside a tuple), string
    // slices, and mixed scalar/composite parts render per frozen §4.8.
    let source = "\
struct Point { x: i32, y: i32 }\n\
function main(): void {\n\
    let t = (7, \"s\", true);\n\
    print(`t=${t}`);\n\
    let xs = [1, 2, 3];\n\
    print(` xs=${xs}`);\n\
    let strs = [\"a\", \"b\"];\n\
    print(` strs=${strs}`);\n\
    let nested = ((1, 2), [Point(5, 6)]);\n\
    print(` n=${nested}`);\n\
}\n";
    assert_eq!(
        check_both("tn_fmt_nested", source),
        "t=(7, s, true) xs=[1, 2, 3] strs=[a, b] n=((1, 2), [{ x: 5, y: 6 }])"
    );
}

#[test]
fn template_empty_composite_interpolation_matches_both_backends() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    // Empty composites: struct `{}`, tuple `()`, slice `[]` (frozen §4.8).
    let source = "\
struct Empty { }\n\
function main(): void {\n\
    let e: [i32] = [];\n\
    let u = ();\n\
    print(`s=${Empty()} t=${u} a=${e}`);\n\
}\n";
    assert_eq!(
        check_both("tn_fmt_empty_composite", source),
        "s={} t=() a=[]"
    );
}

#[test]
fn direct_integer_literal_boundaries_match_both_backends() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    let source = "function main(): void {\n\
        let high: u64 = 18446744073709551615;\n\
        print(`u=${high}`);\n\
        let low: i64 = -9223372036854775808;\n\
        print(` i=${low}`);\n\
        let hex: u64 = 0xFFFF_FFFF_FFFF_FFFF;\n\
        print(` h=${hex}`);\n\
        let small: i8 = -128;\n\
        print(` b=${small}`);\n\
    }\n";
    assert_eq!(
        check_both("direct_integer_boundaries", source),
        "u=18446744073709551615 i=-9223372036854775808 h=18446744073709551615 b=-128"
    );
}

#[test]
fn unsigned_64_bit_print_full_range() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    // G18: `print` of a `u64` emits unsigned decimal through the new
    // `tn_print_u64` helper — never truncated to 32 bits, never read as
    // signed. Both backends must agree byte-for-byte.
    let source = "function main(): void {\n\
        let max: u64 = 18446744073709551615;\n\
        let mid: u64 = 9223372036854775808;\n\
        print(max); print(\" \"); print(mid);\n\
    }\n";
    assert_eq!(
        check_both("wide_u64_print", source),
        "18446744073709551615 9223372036854775808"
    );
}

#[test]
fn unsigned_32_bit_print_full_range() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    // G18: narrower unsigned integers zero-extend to the 64-bit printer, so
    // `u32::MAX` prints `4294967295` (not `-1`) and `u16`/`u8` stay unsigned.
    let source = "function main(): void {\n\
        let max32: u32 = 4294967295;\n\
        let max16: u16 = 65535;\n\
        let max8: u8 = 255;\n\
        print(max32); print(\" \"); print(max16); print(\" \"); print(max8);\n\
    }\n";
    assert_eq!(check_both("wide_u32_print", source), "4294967295 65535 255");
}

#[test]
fn signed_64_bit_print_full_range() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    // G18: signed integers keep signed decimal — `i64` above `i32::MAX` and
    // `i64::MIN` must not be narrowed to 32 bits by the C backend, and
    // `i32`/`i8` minima stay signed.
    let source = "function main(): void {\n\
        let big: i64 = 5000000000;\n\
        let min: i64 = -9223372036854775808;\n\
        let min32: i32 = -2147483648;\n\
        let min8: i8 = -128;\n\
        print(big); print(\" \"); print(min); print(\" \"); print(min32); print(\" \"); print(min8);\n\
    }\n";
    assert_eq!(
        check_both("wide_i64_print", source),
        "5000000000 -9223372036854775808 -2147483648 -128"
    );
}

#[test]
fn const_u64_literal_uses_full_range() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    let source = "const MAX: u64 = 18446744073709551615;\n\
        function identity<T>(value: T): T { return value; }\n\
        function main(): void { print(`c=${MAX}`); print(` g=${identity(MAX)}`); }\n";
    assert_eq!(
        check_both("const_u64_literal", source),
        "c=18446744073709551615 g=18446744073709551615"
    );
}

#[test]
fn global_u64_literal_uses_full_range() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    let source = "let high: u64 = 18446744073709551615;\n\
        function main(): void { print(`g=${high}`); }\n";
    assert_eq!(
        check_both("global_u64_literal", source),
        "g=18446744073709551615"
    );
}

#[test]
fn const_u64_arithmetic_folds_unsigned() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    let source = "const H: u64 = 18446744073709551615;\n\
        const Q: u64 = H / 2;\n\
        const BIG: u64 = H - 1;\n\
        function main(): void { print(`q=${Q} big=${BIG} cmp=${H > 5}`); }\n";
    assert_eq!(
        check_both("const_u64_arithmetic", source),
        "q=9223372036854775807 big=18446744073709551614 cmp=true"
    );
}

#[test]
fn contextual_unsigned_folded_arithmetic_preserves_range() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    // G17 rev 13: a folded unsigned expression whose operands are literals
    // keeps the destination `u64` signedness instead of the evaluator's `i64`
    // (rev 12 and earlier reported `9223372036854775807 + 1` as E0314).
    let source = "const HIGH: u64 = 9223372036854775807 + 1;\n\
        const SUM: u64 = 18446744073709551614 + 1;\n\
        const DIFF: u64 = 18446744073709551615 - 1;\n\
        function main(): void { print(`h=${HIGH} s=${SUM} d=${DIFF}`); }\n";
    assert_eq!(
        check_both("contextual_unsigned_arithmetic", source),
        "h=9223372036854775808 s=18446744073709551615 d=18446744073709551614"
    );
}

#[test]
fn generic_u64_substitution_preserves_range() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    // G17 rev 13: a high `u64` through a generic function and a generic
    // struct field keeps the full range on both backends.
    let source = "struct Box<T> { value: T }\n\
        function identity<T>(x: T): T { return x; }\n\
        let HIGH: u64 = 18446744073709551615;\n\
        let BOXED: Box<u64> = Box(18446744073709551615);\n\
        function main(): void { print(`i=${identity(HIGH)} b=${BOXED.value}`); }\n";
    assert_eq!(
        check_both("generic_u64_substitution", source),
        "i=18446744073709551615 b=18446744073709551615"
    );
}

#[test]
fn vector_math() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    let source = "\
function main(): void {\n\
    let a = vec3(1.0, 2.0, 3.0);\n\
    let b = vec3(4.0, 5.0, 6.0);\n\
    let c = a + b;\n\
    print(c.x); print(c.y); print(c.z);\n\
    let d = a * 2.0;\n\
    print(d.x); print(d.y); print(d.z);\n\
    let s = c.zyx;\n\
    print(s.x); print(s.y); print(s.z);\n\
    let w = vec4(2.0) + vec4(1.0, 2.0, 3.0, 4.0);\n\
    print(w[0]); print(w[3]);\n\
    let i = ivec3(1, 2, 3) + ivec3(10, 20, 30);\n\
    print(i.x); print(i.y); print(i.z);\n\
}\n";
    assert_eq!(check_both("tn_vec_math", source), "57924697536112233");
}

#[test]
fn vector_math_builtins() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    let source = "\
function main(): void {\n\
    let a = vec3(3.0, 4.0, 0.0);\n\
    print(dot(a, a));\n\
    print(length_squared(a));\n\
    print(length(a));\n\
    let n = normalize(a);\n\
    print(n.x); print(n.y); print(n.z);\n\
    print(dot(vec2(1.0, 2.0), vec2(1.0, 2.0)));\n\
    let z = cross(vec3(1.0, 0.0, 0.0), vec3(0.0, 1.0, 0.0));\n\
    print(z.x); print(z.y); print(z.z);\n\
}\n";
    assert_eq!(check_both("tn_vec_builtins", source), "252550.60.805001");
}

#[test]
fn matrix_math() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    let source = "\
function main(): void {\n\
    let m = mat3(vec3(1.0, 0.0, 0.0), vec3(0.0, 2.0, 0.0), vec3(0.0, 0.0, 3.0));\n\
    let v = vec3(2.0, 3.0, 4.0);\n\
    let r = m * v; print(r.x); print(r.y); print(r.z);\n\
    let s = transpose(m) * vec3(1.0, 1.0, 1.0); print(s.x); print(s.y); print(s.z);\n\
    let q = (m * m) * vec3(1.0, 1.0, 1.0); print(q.x); print(q.y); print(q.z);\n\
    let r2 = (m * 2.0) * v; print(r2.x); print(r2.y); print(r2.z);\n\
}\n";
    assert_eq!(check_both("tn_mat_math", source), "261212314941224");
}

#[test]
fn component_math() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    let source = "\
function main(): void {\n\
    let a = abs(vec3(-1.5, 2.5, -3.5));\n\
    print(a.x); print(a.y); print(a.z);\n\
    let f = floor(vec2(1.7, -1.2));\n\
    print(f.x); print(f.y);\n\
    let m = max(vec2(3.0, 1.0), vec2(2.0, 5.0));\n\
    print(m.x); print(m.y);\n\
    let c = clamp(vec2(-1.0, 10.0), vec2(0.0, 0.0), vec2(5.0, 5.0));\n\
    print(c.x); print(c.y);\n\
    print(abs(-2.5));\n\
    print(min(3.0, 1.0));\n\
    print(clamp(4.0, 0.0, 2.0));\n\
    print(sqrt(9.0));\n\
    print(round(2.5));\n\
}\n";
    assert_eq!(check_both("tn_cmath", source), "1.52.53.51-235052.51233");
}

#[test]
fn simd_ops() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    let source = "\
function main(): void {\n\
    let a = simd(1.0, 2.0, 3.0, 4.0);\n\
    let b = simd(10.0, 20.0, 30.0, 40.0);\n\
    let c = a + b;\n\
    print(c[0]); print(c[1]); print(c[2]); print(c[3]);\n\
    let m = a > b;\n\
    print(any(m)); print(all(m)); print(none(m));\n\
    let d = select(a > simd(2.0, 2.0, 2.0, 2.0), a, b);\n\
    print(d[0]); print(d[1]); print(d[2]); print(d[3]);\n\
    print(reduce_add(a)); print(reduce_min(a)); print(reduce_max(a));\n\
}\n";
    assert_eq!(
        check_both("tn_simd", source),
        "11223344falsefalsetrue1020341014"
    );
}

#[test]
fn llvm_integer_simd_reductions_use_intrinsics() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    let source = "function main(): void {\n\
        let s = simd<i32, 4>(-2, 9, 3, -5);\n\
        print(reduce_min(s)); print(reduce_max(s));\n\
        let u = simd<u32, 4>(3, 7, 1, 5);\n\
        print(reduce_min(u)); print(reduce_max(u));\n\
        print(reduce_add(u)); print(reduce_and(u)); print(reduce_or(u));\n\
    }\n";
    assert_eq!(check_both("integer_simd_reductions", source), "-59171617");

    let dir = Tree::new("llvm_integer_reductions_ir");
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("main.tn");
    std::fs::write(&path, source).unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_tn"))
        .arg("check")
        .arg("--emit-llvm")
        .arg(&path)
        .output()
        .expect("launch tn");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let ir = String::from_utf8(output.stdout).unwrap();
    for intrinsic in ["smin", "smax", "umin", "umax", "add", "and", "or"] {
        assert!(
            ir.contains(&format!("call i32 @llvm.vector.reduce.{intrinsic}.v4i32(")),
            "missing {intrinsic} intrinsic"
        );
    }
}

#[test]
fn integer_minmax_compares_in_its_own_type() {
    // Phase 47 increment E gap-fill: `min`/`max` over an *integral* type used to
    // take the float path — the LLVM backend emitted `llvm.minnum.f32(i32, i32)`
    // (invalid IR, so the program failed to build) and the C backend rounded both
    // operands through `float`, losing precision near `i32::MAX`. Both backends
    // now compare in the operand's own type.
    if !clang_available() {
        return;
    }
    let source = "\
function main(): void {\n\
    print(min(3, 5));\n\
    print(max(3, 5));\n\
    print(min(2147483645, 2147483646));\n\
    print(max(-5, -9));\n\
}\n";
    assert_eq!(check_both("int_minmax_semantics", source), "352147483645-5");
}

#[test]
fn llvm_float_minmax_intrinsics_match_c_backend() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    let source = "function main(): void {\n\
        let nan = sqrt(-1.0);\n\
        print(min(4.0, nan)); print(max(4.0, nan));\n\
        let values = simd(4.0, 3.0, 2.0, nan);\n\
        print(reduce_min(values)); print(reduce_max(values));\n\
        let nan_first = simd(nan, 4.0, 3.0, 2.0);\n\
        print(reduce_min(nan_first)); print(reduce_max(nan_first));\n\
        print(1.0 / min(-0.0, 0.0));\n\
        print(1.0 / max(0.0, -0.0));\n\
        let zeros = simd(-0.0, 0.0, -0.0, 0.0);\n\
        print(1.0 / reduce_min(zeros));\n\
        print(1.0 / reduce_max(zeros));\n\
        let neg: f32 = -0.0; let pos: f32 = 0.0;\n\
        print(1.0 / min(neg, pos)); print(1.0 / max(neg, pos));\n\
        let zeros32 = simd<f32, 4>(neg, pos, neg, pos);\n\
        print(1.0 / reduce_min(zeros32));\n\
        print(1.0 / reduce_max(zeros32));\n\
    }\n";
    assert_eq!(
        check_both("float_minmax_semantics", source),
        "442424-infinf-infinf-infinf-infinf"
    );

    let dir = Tree::new("float_minmax_ir");
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("main.tn");
    std::fs::write(&path, source).unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_tn"))
        .arg("check")
        .arg("--emit-llvm")
        .arg(&path)
        .output()
        .expect("launch tn");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let ir = String::from_utf8(output.stdout).unwrap();
    for intrinsic in [
        "llvm.minnum.f64",
        "llvm.maxnum.f64",
        "llvm.vector.reduce.fmin.v4f64",
        "llvm.vector.reduce.fmax.v4f64",
    ] {
        assert!(
            ir.contains(&format!("call double @{intrinsic}(")),
            "missing {intrinsic}"
        );
    }
    for intrinsic in [
        "llvm.minnum.f32",
        "llvm.maxnum.f32",
        "llvm.vector.reduce.fmin.v4f32",
        "llvm.vector.reduce.fmax.v4f32",
    ] {
        assert!(
            ir.contains(&format!("call float @{intrinsic}(")),
            "missing {intrinsic}"
        );
    }
}

#[test]
fn simd_shuffle_load_store() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    let source = "\
function main(): void {\n\
    let a = simd(1.0, 2.0, 3.0, 4.0);\n\
    let r = shuffle(a, [3, 2, 1, 0]);\n\
    print(r[0]); print(r[1]); print(r[2]); print(r[3]);\n\
    let xs = [1.0, 2.0, 3.0, 4.0, 5.0, 6.0];\n\
    let v = simd_load(xs, 1, 4);\n\
    simd_store(xs, 0, v * simd(2.0, 2.0, 2.0, 2.0));\n\
    for i in 0..6 { print(xs[i]); }\n\
}\n";
    assert_eq!(check_both("tn_simd_ls", source), "43214681056");
}

#[test]
fn alignment() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    let source = "\
@repr(C)\n\
@align(32)\n\
struct Block { v: i32 }\n\
function main(): void {\n\
    let b = Block(7);\n\
    print(b.v);\n\
    print(address_of(b) % 32 == 0);\n\
    @align(64) let c = Block(9);\n\
    print(c.v);\n\
    print(address_of(c) % 64 == 0);\n\
}\n";
    assert_eq!(check_both("tn_align", source), "7true9true");
}

#[test]
fn repr_c_simd_without_repr() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    // Phase 32 E3203 control: the same SIMD field types lower identically on
    // both backends when the record does NOT carry `@repr(C)`.
    let source = "\
struct HoldsSimd { v: vec<f32, 4>, s: simd<i32, 4>, m: mat<f32, 2, 2>, k: mask<4> }\n\
function main(): void {\n\
    let v = vec<f32, 4>(1.0, 2.0, 3.0, 4.0);\n\
    let s = simd<i32, 4>(1, 2, 3, 4);\n\
    let m = mat<f32, 2, 2>(1.0, 2.0, 3.0, 4.0);\n\
    let k = s > simd<i32, 4>(2, 2, 2, 2);\n\
    let h = HoldsSimd(v, s, m, k);\n\
    print(h.v.x);\n\
    print(h.s[0]);\n\
    print(reduce_add(h.s));\n\
    print(any(h.k));\n\
}\n";
    assert_eq!(check_both("tn_repr_c_simd_ok", source), "1110true");
}

#[test]
fn llvm_explicitly_aligned_local_load_store() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    let source = "function main(): void { @align(64) let value: i32 = 7; print(value); }\n";
    assert_eq!(check_both("aligned_local_ir", source), "7");

    let dir = Tree::new("aligned_local_ir_emit");
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("main.tn");
    std::fs::write(&path, source).unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_tn"))
        .arg("check")
        .arg("--emit-llvm")
        .arg(&path)
        .output()
        .expect("launch tn");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let ir = String::from_utf8(output.stdout).unwrap();
    let alloca = ir
        .lines()
        .find(|line| line.contains(" = alloca i32, align 64"))
        .expect("explicitly aligned local alloca");
    let slot = alloca.trim().split_once(' ').unwrap().0;
    assert!(
        ir.lines()
            .any(|line| line.contains("store i32")
                && line.contains(&format!("ptr {slot}, align 64"))),
        "aligned store missing for {slot}"
    );
    assert!(
        ir.lines().any(
            |line| line.contains("load i32") && line.contains(&format!("ptr {slot}, align 64"))
        ),
        "aligned load missing for {slot}"
    );
}

#[test]
fn layout_of() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    let source = "\
@repr(packed)\n\
struct Packed { a: i8, b: i32 }\n\
struct Normal { a: i8, b: i32 }\n\
@align(16)\n\
struct Aligned { v: i32 }\n\
function main(): void {\n\
    let p = Packed(1, 2);\n\
    let n = Normal(3, 4);\n\
    let a = Aligned(5);\n\
    print(size_of(p)); print(align_of(p));\n\
    print(size_of(n)); print(align_of(n));\n\
    print(size_of(a)); print(align_of(a));\n\
}\n";
    assert_eq!(check_both("tn_layout", source), "51841616");
}

#[test]
fn typeid_of() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    let source = "\
struct Position { x: i32, y: i32 }\n\
struct Velocity { dx: i32, dy: i32 }\n\
function main(): void {\n\
    print(Position.typeid() == Position.typeid());\n\
    print(Position.typeid() == Velocity.typeid());\n\
    print(i32.typeid() == i32.typeid());\n\
    print(i32.typeid() == f64.typeid());\n\
    print(Position.typeid() > 0);\n\
}\n";
    assert_eq!(check_both("tn_typeid", source), "truefalsetruefalsetrue");
}

#[test]
fn type_name_of() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    let source = "\
struct Position { x: i32, y: i32 }\n\
struct Wrapper<T> { v: T }\n\
function main(): void {\n\
    print(Position.type_name());\n\
    print(i32.type_name());\n\
    print(f64.type_name());\n\
    print(bool.type_name());\n\
    print(Wrapper<i32>.type_name());\n\
}\n";
    assert_eq!(
        check_both("tn_type_name", source),
        "Positioni32f64boolWrapper<i32>"
    );
}

#[test]
fn explicit_type_args() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    let source = "\
struct Position { x: i32, y: i32 }\n\
function main(): void {\n\
    print(Position.typeid() == Position.typeid());\n\
    print(Position.type_name());\n\
    print(i32.type_name());\n\
    print(Position.Size);\n\
    print(Position.Align);\n\
}\n";
    assert_eq!(check_both("tn_turbofish", source), "truePositioni3284");
}

#[test]
fn comptime_for() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    let source = "\
struct Position { x: i32 }\n\
struct Velocity { dx: i32, dy: i32 }\n\
function main(): void {\n\
    for type T of [Position, Velocity, i32, f64] {\n\
        print(T.type_name());\n\
        print(T.Size);\n\
    }\n\
}\n";
    assert_eq!(
        check_both("tn_comptime_for", source),
        "Position4Velocity8i324f648"
    );
}

#[test]
fn type_packs() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    let source = "\
struct Query<...Ts> {}\n\
struct Position { x: i32, y: i32 }\n\
struct Big { a: i64, b: i64, c: i64 }\n\
function names<...Ts>(q: Query<Ts>): void {\n\
    for type T of Ts { print(T.type_name()); }\n\
}\n\
function total<...Ts>(q: Query<Ts>): i64 {\n\
    let n = 0;\n\
    for type T of Ts { n = n + T.Size; }\n\
    return n;\n\
}\n\
function main(): void {\n\
    let q = Query<Position, Big, i32>();\n\
    names(q);\n\
    print(total(q));\n\
}\n";
    assert_eq!(check_both("tn_pack", source), "PositionBigi3236");
}

#[test]
fn pack_access_qualifiers() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    let source = "\
struct Query<...Ts> {}\n\
struct Position { x: i32, y: i32 }\n\
struct Velocity { dx: i32 }\n\
function describe<...Ts>(q: Query<Ts>): void {\n\
    for type T of Ts { print(T.type_name()); print(pack_access()); }\n\
}\n\
function main(): void {\n\
    let q = Query<read Position, write Velocity, move i32>();\n\
    describe(q);\n\
}\n";
    assert_eq!(
        check_both("tn_pack_access", source),
        "Position1Velocity2i323"
    );
}

#[test]
fn type_meta_fields() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    let source = r###"struct Entity { id: i64, name: i32 }
struct Wrap<T> { v: T }
interface Tagged { @effect_ceiling("may_suspend,opaque_io", "may_suspend,opaque_io")  function tag(read self): i32; }
struct Sprite { tex: i32 }
Sprite implements Tagged { function tag(read self): i32 { return self.tex; } }
function describe<...Ts>(q: Query<Ts>): void {
for type T of Ts {
print(T.type_name()); print(T.field_count());
print(T.field_name(0)); print(T.field_type_name(0));
}
}
struct Query<...Ts> {}
function main(): void {
let q = Query<Entity, Sprite, i32>();
describe(q);
print(Wrap<i32>.field_type_name(0));
print(Wrap<Wrap<i32>>.field_count());
print(Sprite.interface_count());
print(Sprite.interface_name(0));
}
"###;
    assert_eq!(
        check_both("tn_type_meta", source),
        "Entity2idi64Sprite1texi32i320i3211Tagged"
    );
}

#[test]
fn type_meta_attrs() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    let source = "\
@component(storage = sparse, replicate = true)\n\
@networked(reliable = true)\n\
struct Position { x: i32, y: i32 }\n\
struct Plain { v: i32 }\n\
function describe<...Ts>(q: Query<Ts>): void {\n\
    for type T of Ts {\n\
        print(T.type_name()); print(T.attr_count());\n\
        print(T.attr_name(0)); print(T.attr_arg_count(0));\n\
        print(T.attr_name(1)); print(T.attr_arg_count(1));\n\
    }\n\
}\n\
struct Query<...Ts> {}\n\
function main(): void {\n\
    let q = Query<Position, Plain>();\n\
    describe(q);\n\
}\n";
    assert_eq!(
        check_both("tn_type_meta_attrs", source),
        "Position2component2networked1Plain000"
    );
}

#[test]
fn type_meta_attr_args() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    let source = "\
@component(storage = sparse, replicate = true)\n\
@networked(reliable = true, channel = 3, ratio = 1.5)\n\
@marker\n\
@type_arg(Position)\n\
struct Position { x: i32 }\n\
function describe<...Ts>(q: Query<Ts>): void {\n\
    for type T of Ts {\n\
        print(T.attr_count()); print(T.attr_arg_name(0, 0));\n\
        print(T.attr_arg_value(0, 0)); print(T.attr_arg_value(0, 1));\n\
        print(T.attr_arg_value(1, 2)); print(T.attr_arg_value(1, 3));\n\
        print(T.attr_arg_value(3, 0));\n\
    }\n\
}\n\
struct Query<...Ts> {}\n\
function main(): void {\n\
    let q = Query<Position>();\n\
    describe(q);\n\
}\n";
    assert_eq!(
        check_both("tn_type_meta_attr_args", source),
        "4storagesparsetrue1.5Position"
    );
}

#[test]
fn pack_expansion() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    let source = "\
struct Bundle<...Ts> { items: (i32, Ts...) }\n\
struct Query<...Ts> {}\n\
function forward<...Ts>(x: Query<Ts>): void {\n\
    let y = Query<Ts...>();\n\
    let z: Query<Ts...> = y;\n\
    print(1);\n\
}\n\
function main(): void {\n\
    let b = Bundle<i32, f64>((1, 2, 3.5));\n\
    print(b.items.2);\n\
    let q = Query<i32, f64>();\n\
    forward(q);\n\
}\n";
    assert_eq!(check_both("tn_pack_expansion", source), "3.51");
}

#[test]
fn type_properties() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    let source = "\
@fixed_after_pin\n\
struct PinnedValue { v: i32 }\n\
@fixed_address\n\
@type_guid(\"9f1c0a2e\")\n\
@reflect\n\
struct Handle { id: i64 }\n\
struct Plain { v: i32 }\n\
struct Owns { f: function(i32) -> i32 }\n\
function main(): void {\n\
    print(PinnedValue.FixedAfterPin);\n\
    print(PinnedValue.FixedAddress);\n\
    print(PinnedValue.Movable);\n\
    print(Handle.FixedAddress);\n\
    print(Handle.Movable);\n\
    print(Plain.NeedsDrop);\n\
    print(Plain.Movable);\n\
    print(Owns.NeedsDrop);\n\
    print(Owns.Movable);\n\
    print(Handle.type_guid());\n\
}\n";
    assert_eq!(
        check_both("tn_type_properties", source),
        "truefalsetruetruefalsefalsetruetruetrue9f1c0a2e"
    );
}

#[test]
fn type_meta_layout() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    let source = "\
struct Position { x: i32, y: i32 }\n\
@fixed_after_pin\n\
struct PinnedValue { v: i32 }\n\
@fixed_address\n\
struct Fixed { v: i32 }\n\
function main(): void {\n\
    print(Position.Size);\n\
    print(Position.Align);\n\
    print(Position.Copyable);\n\
    print(Position.Movable);\n\
    print(Position.TriviallyRelocatable);\n\
    print(Position.NeedsDrop);\n\
    print(Position.FixedAddress);\n\
    print(Position.FixedAfterPin);\n\
    print(PinnedValue.FixedAfterPin);\n\
    print(Fixed.FixedAddress);\n\
}\n";
    assert_eq!(
        check_both("tn_type_meta_layout", source),
        "84truetruetruefalsefalsefalsetruetrue"
    );
}

#[test]
fn attr_lookup() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    let source = "\
@component(storage = sparse)\n\
@networked(reliable = true)\n\
struct Position { x: i32 }\n\
struct Plain { v: i32 }\n\
function main(): void {\n\
    print(Position.has_attr(\"component\"));\n\
    print(Position.has_attr(\"missing\"));\n\
    print(Plain.has_attr(\"component\"));\n\
    print(Position.attr_index_of(\"networked\"));\n\
    print(Position.attr_index_of(\"missing\"));\n\
}\n";
    assert_eq!(check_both("tn_attr_lookup", source), "truefalsefalse1-1");
}

#[test]
fn relocation() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    let source = "\
struct Plain { v: i32 }\n\
@fixed_after_pin\n\
struct PinnedValue { v: i32 }\n\
@fixed_address\n\
struct Fixed { v: i32 }\n\
struct HoldsPinned { p: PinnedValue }\n\
function main(): void {\n\
    print(Plain.TriviallyRelocatable);\n\
    print(PinnedValue.TriviallyRelocatable);\n\
    print(PinnedValue.Movable);\n\
    print(Fixed.TriviallyRelocatable);\n\
    print(Fixed.Movable);\n\
    print(HoldsPinned.TriviallyRelocatable);\n\
    print(HoldsPinned.Movable);\n\
    let p = Plain(5);\n\
    print(relocate(p).v);\n\
}\n";
    assert_eq!(
        check_both("tn_relocation", source),
        "truefalsetruefalsefalsefalsetrue5"
    );
}

#[test]
fn enum_relocation() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    // G21: an enum's relocation properties combine its per-variant payload
    // types, matching the equivalent struct; a movable non-trivial enum
    // relocates through generated tag-dispatching move glue.
    let source = "\
@fixed_address\n\
struct Fixed { v: i32 }\n\
@fixed_after_pin\n\
struct PinnedValue { v: i32 }\n\
struct SHolderFixed { f: Fixed }\n\
struct SHolderPinned { p: PinnedValue }\n\
enum HolderFixed { F(Fixed), EmptyF }\n\
enum HolderPinned { P(PinnedValue), EmptyP }\n\
function main(): void {\n\
    print(SHolderFixed.Movable);\n\
    print(SHolderFixed.TriviallyRelocatable);\n\
    print(HolderFixed.Movable);\n\
    print(HolderFixed.TriviallyRelocatable);\n\
    print(SHolderPinned.Movable);\n\
    print(SHolderPinned.TriviallyRelocatable);\n\
    print(HolderPinned.Movable);\n\
    print(HolderPinned.TriviallyRelocatable);\n\
    let h = HolderPinned.P(PinnedValue(7));\n\
    let g = relocate(h);\n\
    match (g) {\n\
        .P(p) => { print(p.v); },\n\
        .EmptyP => { print(0); },\n\
    }\n\
}\n";
    assert_eq!(
        check_both("tn_enum_relocation", source),
        "falsefalsefalsefalsetruefalsetruefalse7"
    );
}

#[test]
fn relocation_move() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    let source = "\
@fixed_after_pin\n\
struct PinnedValue { v: i32 }\n\
struct Outer { a: i32, p: PinnedValue }\n\
struct Plain { v: i32 }\n\
function main(): void {\n\
    print(PinnedValue.Movable);\n\
    print(PinnedValue.TriviallyRelocatable);\n\
    let p = Plain(5);\n\
    let q = relocate(p);\n\
    print(q.v);\n\
    let o = Outer(1, PinnedValue(2));\n\
    let r = relocate(o);\n\
    print(r.a);\n\
    print(r.p.v);\n\
}\n";
    assert_eq!(check_both("tn_relocation_move", source), "truefalse512");
}

#[test]
fn relocation_move_helpers() {
    let dir = Tree::new("relocmove");
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("relocmove.tn");
    std::fs::write(
        &path,
        "@fixed_after_pin\n\
         struct PinnedValue { v: i32 }\n\
         struct Outer { a: i32, p: PinnedValue }\n\
         function main(): void {\n\
             let o = Outer(1, PinnedValue(2));\n\
             let r = relocate(o);\n\
             print(r.p.v);\n\
         }\n",
    )
    .unwrap();

    let emit = |flag: &str| -> String {
        let out = Command::new(env!("CARGO_BIN_EXE_tn"))
            .arg("check")
            .arg(flag)
            .arg(&path)
            .output()
            .expect("launch tn");
        String::from_utf8_lossy(&out.stdout).into_owned()
    };

    let llvm = emit("--emit-llvm");
    assert!(llvm.contains("define internal void @tn_move_"), "{llvm}");
    assert!(llvm.contains("call void @tn_move_"), "{llvm}");

    with_c_differential(|| {
        let c = emit("--emit-c");
        assert_c!(c.contains("static void tn_move_"), "{c}");
    });
}

#[test]
fn relocation_move_value_kinds() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    // A movable-but-non-trivial pinned struct nested in every inline aggregate
    // kind reachable today: `Result`, slice, tuple, optional, `distinct`, and a
    // struct of structs. Both backends must move each recursively and agree.
    let source = "\
@fixed_after_pin\n\
struct PinnedValue { v: i32 }\n\
struct Outer { a: i32, p: PinnedValue }\n\
struct Deep { o: Outer, q: PinnedValue }\n\
distinct DPinned = PinnedValue;\n\
function main(): void {\n\
    let r: Result<PinnedValue, i32> = Ok(PinnedValue(11));\n\
    let rp = relocate(r);\n\
    if (let Ok(p) = rp) { print(p.v); }\n\
    let arr = [PinnedValue(1), PinnedValue(2), PinnedValue(3)];\n\
    let arrp = relocate(arr);\n\
    print(arrp[0].v);\n\
    print(arrp[2].v);\n\
    let t = (PinnedValue(4), Outer(5, PinnedValue(6)));\n\
    let tp = relocate(t);\n\
    print(tp.0.v);\n\
    print(tp.1.p.v);\n\
    let o: Outer? = Outer(7, PinnedValue(8));\n\
    let op = relocate(o);\n\
    if (let x = op) { print(x.p.v); }\n\
    let d = DPinned.distinct(PinnedValue(9));\n\
    let dp = relocate(d);\n\
    print(dp.underlying().v);\n\
    let z = Deep(Outer(10, PinnedValue(11)), PinnedValue(12));\n\
    let zp = relocate(z);\n\
    print(zp.o.a);\n\
    print(zp.o.p.v);\n\
    print(zp.q.v);\n\
}\n";
    assert_eq!(
        check_both("tn_relocation_move_kinds", source),
        "11134689101112"
    );
}

#[test]
fn relocation_move_helpers_transitive_and_deduped() {
    let dir = Tree::new("relocmoveglue");
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("relocmoveglue.tn");
    std::fs::write(
        &path,
        "@fixed_after_pin\n\
         struct PinnedValue { v: i32 }\n\
         struct Outer { p: PinnedValue }\n\
         struct Deep { o: Outer, q: PinnedValue }\n\
         function main(): void {\n\
             let d = Deep(Outer(PinnedValue(1)), PinnedValue(2));\n\
             let m = relocate(d);\n\
             print(m.q.v);\n\
         }\n",
    )
    .unwrap();

    let emit = |flag: &str| -> String {
        let out = Command::new(env!("CARGO_BIN_EXE_tn"))
            .arg("check")
            .arg(flag)
            .arg(&path)
            .output()
            .expect("launch tn");
        String::from_utf8_lossy(&out.stdout).into_owned()
    };

    let llvm = emit("--emit-llvm");
    // Helper defs are named `@tn_move_<id>`; each reachable type gets exactly one.
    let llvm_defs: Vec<&str> = llvm
        .lines()
        .filter(|l| l.trim_start().starts_with("define internal void @tn_move_"))
        .collect();
    assert_eq!(
        llvm_defs.len(),
        3,
        "PinnedValue/Outer/Deep helpers:\n{llvm}"
    );
    let unique: std::collections::BTreeSet<&str> = llvm_defs.iter().copied().collect();
    assert_eq!(
        unique.len(),
        llvm_defs.len(),
        "duplicate move helper:\n{llvm}"
    );
    // `Deep` calls `Outer`, `Outer` calls `PinnedValue`, and `main` calls `Deep`.
    assert_c!(
        llvm.matches("call void @tn_move_").count() >= 3,
        "missing transitive helper calls:\n{llvm}"
    );

    with_c_differential(|| {
        let c = emit("--emit-c");
        // Match definitions only (the forward declarations end in `;`).
        let c_defs: Vec<&str> = c
            .lines()
            .filter(|l| l.starts_with("static void tn_move_") && !l.trim_end().ends_with(';'))
            .collect();
        assert_eq!(c_defs.len(), 3, "PinnedValue/Outer/Deep helpers:\n{c}");
        let unique: std::collections::BTreeSet<&str> = c_defs.iter().copied().collect();
        assert_eq!(unique.len(), c_defs.len(), "duplicate move helper:\n{c}");
        assert_c!(
            c.matches("    tn_move_").count() >= 3,
            "missing transitive helper calls:\n{c}"
        );
    });
}

#[test]
fn relocate_consumes_non_copy_source() {
    let dir = Tree::new("relocmovesrc");
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("rel.tn");
    std::fs::write(
        &path,
        "struct User { name: string }\n\
         function main(): void {\n\
             let u = User(`x=${1}`);\n\
             let v = relocate(u);\n\
             print(v.name);\n\
         }\n",
    )
    .unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_tn"))
        .arg("check")
        .arg("--emit-mir")
        .arg(&path)
        .output()
        .expect("launch tn");
    let mir = String::from_utf8_lossy(&out.stdout);
    assert!(mir.contains("relocate("), "{mir}");
    assert!(
        mir.contains(", move %"),
        "relocate must consume a non-Copy source (else its drop flag is not cleared):\n{mir}"
    );
}

#[test]
fn typeinfo() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    let source = "\
@reflect\n\
struct Entity { id: i64, name: i32 }\n\
struct Plain { v: i32 }\n\
@fixed_after_pin\n\
struct PinnedValue { v: i32 }\n\
@fixed_address\n\
struct Fixed { v: i32 }\n\
trusted function ti_field(p: Ptr<i64>, i: i64): i64 {\n\
    return p.raw_offset(i).raw_read();\n\
}\n\
function main(): void {\n\
    let info = Entity.typeinfo();\n\
    print(ti_field(info, 0) > 0);\n\
    print(ti_field(info, 1));\n\
    print(ti_field(info, 2));\n\
    print(ti_field(info, 3));\n\
    print(Plain.typeinfo_flags());\n\
    print(PinnedValue.typeinfo_flags());\n\
    print(Fixed.typeinfo_flags());\n\
    print(Entity.reflection_field_count());\n\
    print(Entity.reflection_field_name(1));\n\
    print(Entity.reflection_field_type_name(0));\n\
}\n";
    assert_eq!(check_both("tn_typeinfo", source), "true168353541162namei64");
}

#[test]
fn thread_properties() {
    // Phase 47 increment A: derived `ThreadTransferable` / `ThreadShareable`
    // (design §§28–29) fold to identical constants on both backends.
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    let source = "\
@thread_bound\n\
struct UiContext { id: i64 }\n\
struct Plain { a: i32, s: string }\n\
struct HoldsBound { ui: UiContext }\n\
struct HoldsPtr { p: Ptr<i32> }\n\
enum Payload { Value(i32), Empty }\n\
function main(): void {\n\
    print(UiContext.ThreadTransferable);\n\
    print(UiContext.ThreadShareable);\n\
    print(Plain.ThreadTransferable);\n\
    print(Plain.ThreadShareable);\n\
    print(HoldsBound.ThreadTransferable);\n\
    print(HoldsPtr.ThreadTransferable);\n\
    print(HoldsPtr.ThreadShareable);\n\
    print(Payload.ThreadTransferable);\n\
}\n";
    assert_eq!(
        check_both("tn_thread_properties", source),
        "falsefalsetruetruefalsetruefalsetrue"
    );
}

/// Emits `--emit-llvm` / `--emit-c` for a source snippet, returning each.
fn emit_backends(name: &str, source: &str) -> (String, String) {
    let dir = Tree::new(name);
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join(format!("{name}.tn"));
    std::fs::write(&path, source).unwrap();
    let emit = |flag: &str| -> String {
        let out = Command::new(env!("CARGO_BIN_EXE_tn"))
            .arg("check")
            .arg(flag)
            .arg(&path)
            .output()
            .expect("launch tn");
        String::from_utf8_lossy(&out.stdout).into_owned()
    };
    (emit("--emit-llvm"), emit("--emit-c"))
}

/// Phase 54 rev 17 (54-B1): a non-empty owned `[T]` literal allocates exactly one
/// block through `tn_alloc_desc`, and its drop pairs it with exactly one
/// `tn_dealloc` (a real free under `TN_NO_GC`, a no-op in the collecting runtime).
#[test]
fn a_non_empty_owned_slice_pairs_its_allocation() {
    let source = "\
function main(): void {
    let xs = [1, 2, 3];
    print(xs[0]);
}
";
    let (llvm, _c) = emit_backends("tn_owned_slice_alloc", source);
    assert_eq!(
        llvm.matches("call ptr @tn_alloc_desc(").count(),
        1,
        "expected one owned-slice allocation:\n{llvm}"
    );
    assert_eq!(
        llvm.matches("call void @tn_dealloc(ptr").count(),
        1,
        "expected one paired release:\n{llvm}"
    );
}

/// Phase 54 rev 17 (54-B1): an empty owned `[T]` is `null`/`0` and allocates
/// nothing (the drop glue's release is guarded by `len > 0`).
#[test]
fn an_empty_owned_slice_does_not_allocate() {
    let source = "\
function main(): void {
    let xs: [i32] = [];
    print(xs.len());
}
";
    let (llvm, _c) = emit_backends("tn_empty_owned_slice", source);
    assert!(
        !llvm.contains("call ptr @tn_alloc_desc(") && !llvm.contains("call ptr @tn_alloc("),
        "an empty owned slice must not allocate:\n{llvm}"
    );
    assert!(
        llvm.contains("ptr null"),
        "an empty owned slice is the null pointer with length 0:\n{llvm}"
    );
    assert!(
        !llvm.contains("call void @tn_dealloc(ptr"),
        "an empty owned slice has no block to release:\n{llvm}"
    );
}

/// Phase 54 rev 17 (54-B1): a zero-sized element with `len > 0` uses a non-null
/// sentinel and allocates nothing; the element drop still runs.
#[test]
fn a_zst_owned_slice_does_not_allocate() {
    let source = "\
import core.ops;
struct Z { }
Z implements ops.Drop { function drop(read self): void { print(\"d\"); } }
function main(): void {
    let xs = [Z(), Z(), Z()];
    print(xs.len());
}
";
    let (llvm, _c) = emit_backends("tn_zst_owned_slice", source);
    assert!(
        !llvm.contains("call ptr @tn_alloc_desc(") && !llvm.contains("call ptr @tn_alloc("),
        "a zero-sized owned slice must not allocate:\n{llvm}"
    );
    assert!(
        !llvm.contains("call void @tn_dealloc(ptr"),
        "a zero-sized owned slice has no block to release:\n{llvm}"
    );
    assert!(
        llvm.contains("inttoptr i64"),
        "a non-empty zero-sized slice uses a non-null sentinel:\n{llvm}"
    );
    assert!(
        llvm.contains("icmp sge i64"),
        "expected the reverse element-drop loop:\n{llvm}"
    );
}

/// Phase 54 rev 17 (54-B1): a `Slice<T>` view stored in an aggregate has no drop
/// glue. Before the guard in `emit_drop_value`, the shared `Slice | OwnedSlice`
/// arm released the owner's block a second time (four static releases for two
/// owners); the view must not add one.
#[test]
fn a_slice_view_field_does_not_release_the_owners_block() {
    let source = "\
struct S { a: [i32], v: Slice<i32> }
function main(): void {
    let xs = [1, 2, 3];
    let s = S { a: [4, 5], v: xs };
    println(s.v[0]);
}
";
    let (llvm, _c) = emit_backends("tn_slice_view_field", source);
    // Two real owners (`xs` and `s.a`) plus the moved `s.a` temporary's
    // flag-guarded glue; the `v` view must not add a fourth release.
    assert_eq!(
        llvm.matches("call void @tn_dealloc(ptr").count(),
        3,
        "the view field must not release the owner's block:\n{llvm}"
    );
}

#[test]
fn typeinfo_descriptor_on_demand() {
    // Program A: uses `TypeMeta` only; never requests `typeinfo`. No runtime
    // `TypeInfo` descriptor (and no generated move/drop glue) may be emitted.
    let meta_only = "\
struct Plain { v: i32, f: function(i32) -> i32 }\n\
function main(): void {\n\
    print(Plain.Size);\n\
    print(Plain.Movable);\n\
    print(Plain.NeedsDrop);\n\
}\n";
    let (llvm, c) = emit_backends("tn_typeinfo_meta_only", meta_only);
    assert!(
        !llvm.contains("@tn_typeinfo_"),
        "Program A must not emit a TypeInfo descriptor:\n{llvm}"
    );
    assert_c!(
        !c.contains("tn_typeinfo_"),
        "Program A must not emit a TypeInfo descriptor:\n{c}"
    );

    // Program B: requests `typeinfo`; exactly one deduplicated descriptor is
    // emitted, reused across sites.
    let requests = "\
struct Plain { v: i32, f: function(i32) -> i32 }\n\
trusted function ti_field(p: Ptr<i64>, i: i64): i64 {\n\
    return p.raw_offset(i).raw_read();\n\
}\n\
function main(): void {\n\
    let a = Plain.typeinfo();\n\
    let b = Plain.typeinfo();\n\
    print(ti_field(a, 1));\n\
    print(ti_field(b, 1));\n\
}\n";
    let (llvm, c) = emit_backends("tn_typeinfo_requested", requests);
    assert_eq!(
        llvm.matches("internal global { i64, i64, i64, i64, ptr, ptr }")
            .count(),
        1,
        "expected exactly one deduplicated descriptor:\n{llvm}"
    );
    assert_c!(
        llvm.contains("ptr @tn_drop_"),
        "a NeedsDrop type should wire its drop_fn:\n{llvm}"
    );
    assert_eq_c!(
        c.matches("static tn_typeinfo tn_typeinfo_").count(),
        1,
        "C: exactly one deduplicated descriptor:\n{c}"
    );

    // Program B': a movable-but-not-trivially-relocatable type wires `move_fn`
    // to the Phase 37 helper.
    let movable = "\
@fixed_after_pin\n\
struct Movable { v: i32, f: function(i32) -> i32 }\n\
function main(): void {\n\
    let m = Movable.typeinfo();\n\
    print(m.address() > 0);\n\
}\n";
    let (llvm, _) = emit_backends("tn_typeinfo_move_fn", movable);
    assert!(
        llvm.contains("ptr @tn_move_") && llvm.contains("ptr @tn_drop_"),
        "Movable+NeedsDrop descriptor should wire move_fn/drop_fn:\n{llvm}"
    );
}

#[test]
fn typeinfo_no_reflection_without_reflect() {
    // `ReflectionData` is emitted only when `T.reflection()` is requested on a
    // `@reflect` type: a program without `@reflect`, or with `@reflect` but no
    // runtime accessor, retains no `tn_reflection_*` metadata. The compact
    // `TypeInfo` descriptor is pulled in only by field references.
    let plain = "\
struct Plain { v: i32 }\n\
function main(): void { print(Plain.Size); }\n";
    let (llvm, _) = emit_backends("tn_reflection_absent", plain);
    assert!(
        !llvm.contains("ReflectionData") && !llvm.contains("@tn_reflection_"),
        "no reflection metadata without `@reflect`:\n{llvm}"
    );

    let reflected = "\
@reflect\n\
struct Plain { v: i32 }\n\
function main(): void { print(Plain.reflection_field_count()); }\n";
    let (llvm, _) = emit_backends("tn_reflection_marked", reflected);
    assert!(
        !llvm.contains("ReflectionData") && !llvm.contains("@tn_reflection_"),
        "`@reflect` alone must not emit rich reflection metadata:\n{llvm}"
    );
    assert!(
        !llvm.contains("@tn_typeinfo_"),
        "reflection queries alone must not emit a TypeInfo descriptor:\n{llvm}"
    );

    // Requesting `reflection()` for a `@reflect` type emits exactly one
    // deduplicated descriptor plus the field `TypeInfo`s it references.
    let requested = "\
@reflect\n\
struct Plain { v: i32, s: string }\n\
function main(): void { let d = Plain.reflection(); print(d.address() > 0); }\n";
    let (llvm, c) = emit_backends("tn_reflection_requested", requested);
    assert_eq!(
        llvm.matches("internal global %tn_reflection {").count(),
        1,
        "expected exactly one reflection descriptor:\n{llvm}"
    );
    assert_c!(
        llvm.contains("@tn_reflection_types_") && llvm.contains("@tn_typeinfo_"),
        "reflection descriptor must reference field TypeInfos:\n{llvm}"
    );
    assert_eq_c!(
        c.matches("static tn_reflection tn_reflection_").count(),
        1,
        "C: exactly one reflection descriptor:\n{c}"
    );
}

#[test]
fn reflection_descriptor() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    let source = "\
@reflect\n\
struct Entity { id: i64, name: i32 }\n\
trusted function rf(p: Ptr<i64>, i: i64): usize { return Ptr<usize>.from_ptr(p.raw_offset(i)).raw_read(); }\n\
trusted function rf_name(p: usize, i: usize): string { return string.raw_read(p + i * 16); }\n\
trusted function rf_size(ptr: usize): usize { return Ptr<usize>.from_address(ptr).raw_offset(1).raw_read(); }\n\
trusted function rf_elem(p: usize, i: i64): usize { return Ptr<usize>.from_address(p).raw_offset(i).raw_read(); }\n\
function main(): void {\n\
    let d = Entity.reflection();\n\
    print(rf(d, 0));\n\
    let names = rf(d, 1);\n\
    print(rf_name(names, 0));\n\
    print(rf_name(names, 1));\n\
    let types = rf(d, 2);\n\
    let field0 = rf_elem(types, 0);\n\
    print(rf_size(field0));\n\
    print(rf(d, 3));\n\
}\n";
    assert_eq!(check_both("tn_reflection", source), "2idname80");
}

#[test]
fn distinct_types() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    let source = "\
distinct Entity = u64;\n\
distinct Handle = u64;\n\
function main(): void {\n\
    let x: u64 = 5;\n\
    let e = Entity.distinct(x);\n\
    print(e.underlying());\n\
    print(Entity.Size);\n\
    print(Entity.Align);\n\
    print(Entity.type_name());\n\
    print(Entity.typeid() == Handle.typeid());\n\
    print(Entity.typeid() == u64.typeid());\n\
}\n";
    assert_eq!(check_both("tn_distinct", source), "588Entityfalsefalse");
}

#[test]
fn zero_sized_types() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    let source = "\
@component(storage = sparse)\n\
@type_guid(\"zst-player\")\n\
struct Player {}\n\
struct Plain { v: i32 }\n\
function main(): void {\n\
    print(Player.Size);\n\
    print(Player.Align);\n\
    print(Player.type_name());\n\
    print(Player.type_guid());\n\
    print(Player.has_attr(\"component\"));\n\
    print(Player.typeid() == Plain.typeid());\n\
    let p = Player();\n\
    print(size_of(p));\n\
}\n";
    assert_eq!(check_both("tn_zst", source), "01Playerzst-playertruefalse0");
}

#[test]
fn tuple_destructuring() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    let source = "\
function main(): void {\n\
    let t = (1, 2.5);\n\
    let (a, b) = t;\n\
    print(a);\n\
    print(b);\n\
    let ((c, d), e) = ((7, 8), 9);\n\
    print(c);\n\
    print(d);\n\
    print(e);\n\
    let (_, f) = (10, 11);\n\
    print(f);\n\
}\n";
    assert_eq!(check_both("tn_destructure", source), "12.578911");
}

#[test]
fn for_destructuring() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    let source = "\
struct Zipper { i: i32 }\n\
extension Zipper {\n\
    function next(write self): (i32, i32)? {\n\
        if (self.i >= 2) { return none; }\n\
        let v = self.i;\n\
        self.i = self.i + 1;\n\
        return (v, v * 10);\n\
    }\n\
}\n\
function main(): void {\n\
    let xs = [(1, 2), (3, 4), (5, 6)];\n\
    for (a, b) of xs { print(a); print(b); }\n\
    let z = Zipper(0);\n\
    for (a, b) of z { print(a); print(b); }\n\
    for (_, last) of xs { print(last); }\n\
}\n";
    assert_eq!(check_both("tn_for_destructure", source), "12345600110246");
}

#[test]
fn trusted_raw_memory() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    let source = "\
trusted function read_i32(addr: usize): i32 { return i32.raw_read(addr); }\n\
trusted function write_i32(addr: usize, v: i32): void { i32.raw_write(addr, v); }\n\
trusted function read_slice(xs: [i32], i: i32): i32 { return xs.get_unchecked(i); }\n\
trusted function at(addr: usize, n: i64): i32 { return i32.raw_read(i32.raw_offset(addr, n)); }\n\
function main(): void {\n\
    let x = 41;\n\
    print(read_i32(address_of(x)));\n\
    let y = 0;\n\
    write_i32(address_of(y), 7);\n\
    print(y);\n\
    let xs = [10, 20, 30];\n\
    print(read_slice(xs, 1));\n\
    let z = 55;\n\
    print(at(address_of(z), 0));\n\
}\n";
    assert_eq!(check_both("tn_trusted", source), "4172055");
}

#[test]
fn trusted_pointers() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    let source = "\
trusted function peek(addr: usize): i32 { let p = Ptr<i32>.from_address(addr); return p.raw_read(); }\n\
trusted function poke(addr: usize, v: i32): void { let p = Ptr<i32>.from_address(addr); p.raw_write(v); }\n\
trusted function roundtrip(addr: usize): bool { let p = NonNull<i32>.from_address(addr); return p.address() == addr; }\n\
trusted function offset_zero(addr: usize): i32 { let p = Ptr<i32>.from_address(addr); return p.raw_offset(0).raw_read(); }\n\
function main(): void {\n\
    let x = 5;\n\
    print(peek(address_of(x)));\n\
    poke(address_of(x), 99);\n\
    print(peek(address_of(x)));\n\
    print(roundtrip(address_of(x)));\n\
    print(offset_zero(address_of(x)));\n\
}\n";
    assert_eq!(check_both("tn_ptr", source), "599true99");
}

#[test]
fn pointer_is_null_on_both_backends() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    let source = "\
function null_ptr(p: Ptr<i32>): bool { return p.is_null(); }\n\
function null_nonnull(p: NonNull<i32>): bool { return p.is_null(); }\n\
trusted function main(): void {\n\
    let x = 1;\n\
    let null = Ptr<i32>.from_address(0);\n\
    let present = Ptr<i32>.from_address(address_of(x));\n\
    let nonnull = NonNull<i32>.from_address(address_of(x));\n\
    print(null_ptr(null));\n\
    print(null_ptr(present));\n\
    print(null_nonnull(nonnull));\n\
    print(null == null);\n\
    print(null != present);\n\
}\n";
    assert_eq!(
        check_both("tn_pointer_is_null", source),
        "truefalsefalsetruetrue"
    );
}

#[test]
fn alloc_layout_validation_on_both_backends() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    let source = "\
import alloc.allocator;\n\
function align_or_zero(size: usize, align: usize): usize {\n\
    let r = alloc.allocator.Layout.new(size, align);\n\
    match (r) {\n\
        Ok(l) => { return l.align; },\n\
        Err(e) => { return 0; },\n\
    }\n\
}\n\
function main(): void {\n\
    print(align_or_zero(16, 8));\n\
    print(align_or_zero(16, 0));\n\
    print(align_or_zero(16, 3));\n\
    print(align_or_zero(0, 4));\n\
}\n";
    assert_eq!(check_both("tn_alloc_layout_validation", source), "8004");
}

#[test]
fn explicit_type_args_on_both_backends() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    let source = "\
function ident<T>(x: T): T {\n\
    return x;\n\
}\n\
function main(): void {\n\
    print(ident<i32>(5));\n\
    print(size_of<i32>());\n\
    print(align_of<u64>());\n\
}\n";
    assert_eq!(check_both("tn_explicit_type_args", source), "548");
}

#[test]
fn layout_of_array_on_both_backends() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    let source = "\
import alloc.allocator;\n\
function of_size(): usize {\n\
    let l = alloc.allocator.Layout.of<i32>();\n\
    return l.size;\n\
}\n\
function arr(count: usize): usize {\n\
    let r = alloc.allocator.Layout.array<u64>(count);\n\
    match (r) {\n\
        Ok(l) => { return l.size; },\n\
        Err(e) => { return 0; },\n\
    }\n\
}\n\
function main(): void {\n\
    print(of_size());\n\
    print(arr(3));\n\
    print(arr(0));\n\
}\n";
    assert_eq!(check_both("tn_layout_of_array", source), "4240");
}

#[test]
fn short_circuit_on_both_backends() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    let source = "\
function guard(x: i64): i64 {\n\
    if (x == 0 || 10 / x > 1) {\n\
        return 1;\n\
    }\n\
    return 2;\n\
}\n\
function and_only(a: bool, b: bool): i32 {\n\
    if (a && b) {\n\
        return 1;\n\
    }\n\
    return 0;\n\
}\n\
function mixed(a: bool, b: bool, c: bool): i32 {\n\
    if (a && (b || c)) {\n\
        return 7;\n\
    }\n\
    return 3;\n\
}\n\
function main(): void {\n\
    print(guard(0));\n\
    print(guard(5));\n\
    print(guard(100));\n\
    print(and_only(true, false));\n\
    print(and_only(true, true));\n\
    print(mixed(true, false, true));\n\
    print(mixed(false, true, true));\n\
}\n";
    assert_eq!(check_both("tn_short_circuit", source), "1120173");
}

#[test]
fn alloc_string_slice_on_both_backends() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    let source = "\
import alloc.string;\n\
function main(): void {\n\
    let ok: [u8] = [0x41, 0xC3, 0xA9];\n\
    let empty: [u8] = [];\n\
    let bad: [u8] = [0xC0, 0xAF];\n\
    let r = alloc.string.StringSlice.from_utf8(ok);\n\
    match (r) {\n\
        Ok(s) => { print(s.len()); print(s.is_empty()); print(s.as_bytes()[0]); },\n\
        Err(e) => { print(0); },\n\
    }\n\
    let r0 = alloc.string.StringSlice.from_utf8(empty);\n\
    match (r0) {\n\
        Ok(s) => { print(s.len()); print(s.is_empty()); },\n\
        Err(e) => { print(9); },\n\
    }\n\
    let r2 = alloc.string.StringSlice.from_utf8(bad);\n\
    match (r2) {\n\
        Ok(s) => { print(0); },\n\
        Err(e) => { print(1); },\n\
    }\n\
}\n";
    assert_eq!(
        check_both("tn_alloc_string_slice", source),
        "3false650true1"
    );
}

#[test]
fn ordinary_ptr_cast_on_both_backends() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    let source = "\
function to_i64_ptr(p: Ptr<i32>): Ptr<i64> {\n\
    return p.cast<i64>();\n\
}\n\
trusted function main(): void {\n\
    let x = 7;\n\
    let p = Ptr<i32>.from_address(address_of(x));\n\
    let q = to_i64_ptr(p);\n\
    print(q.address() == p.address());\n\
    let n = NonNull<i32>.from_address(address_of(x));\n\
    let m = n.cast<u8>();\n\
    print(m.address() == n.address());\n\
}\n";
    assert_eq!(check_both("tn_ordinary_ptr_cast", source), "truetrue");
}

#[test]
fn ptr_cast_field_path_differential() {
    // Phase 50 P50-I3-R1: a receiver written as a field path
    // (`self.inner.p.cast<U>()`). The parser reads the dotted path as a type
    // receiver, so the checker resolves the intermediate fields — substituting
    // the enclosing parameters — and the lowering reads the projected place
    // rather than the base binding.
    if !clang_available() {
        return;
    }
    let source = include_str!("../../../tests/trusted/ptr_cast_field_path.tn");
    assert_eq!(check_both("tn_ptr_cast_field_path", source), "truetrue");
}

#[test]
fn core_mem_swap_replace_on_both_backends() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    let source = "\
struct Pair {\n\
    a: i32,\n\
    b: i32,\n\
}\n\
function main(): void {\n\
    let write p = Pair(1, 2);\n\
    let write q = Pair(3, 4);\n\
    core.mem.swap(p, q);\n\
    print(p.a);\n\
    print(q.a);\n\
    let old = core.mem.replace(p, Pair(9, 9));\n\
    print(old.a);\n\
    print(p.a);\n\
}\n";
    assert_eq!(check_both("tn_core_mem_swap_replace", source), "3139");
}

#[test]
fn allocator_handle_roundtrip_on_both_backends() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    let source = include_str!("../../../tests/layers/alloc_interface_parts.tn");
    assert_eq!(
        check_both("tn_allocator_handle_roundtrip", source),
        "10false"
    );
}

#[test]
fn pinned_values() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    // `unpin(move pinned)` consumes the handle (Phase 40 §4), so the address is
    // read before it; reading `p` after `unpin(p)` is a use-after-move.
    let source = "\
@fixed_after_pin\n\
struct Future { v: i32 }\n\
function main(): void {\n\
    let p = pin(7);\n\
    print(p.get());\n\
    p.set(8);\n\
    print(p.get());\n\
    let addressed = p.address() > 0;\n\
    let y = unpin(p);\n\
    print(y);\n\
    let f = pin(Future(3));\n\
    print(f.get().v);\n\
    print(addressed);\n\
}\n";
    assert_eq!(check_both("tn_pinned", source), "7883true");
}

#[test]
fn trusted_raw_ops() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    let source = "\
trusted function one(v: i32): i32 { let p = pin(v); let s = i32.raw_slice_from_parts(p.address(), 1); return s[0]; }\n\
trusted function copied(): i32 { let a = pin(11); let b = pin(0); i32.raw_copy(b.address(), a.address(), 8); return b.get(); }\n\
trusted function casted(addr: usize): bool { let p = Ptr<u8>.from_ptr(Ptr<i32>.from_address(addr)); let q = Ptr<u8>.assume_aligned(addr, 4); return p.address() == addr && q.address() == addr; }\n\
function main(): void {\n\
    print(one(42));\n\
    print(copied());\n\
    let x = 5;\n\
    print(casted(address_of(x)));\n\
}\n";
    assert_eq!(check_both("tn_raw_ops", source), "4211true");
}

#[test]
fn aligned_ptr_differential() {
    // Phase 54 §2.11: `assume_aligned` discharges its obligation into the *type*
    // `AlignedPtr<T, N>`, so the returned value can be held in an annotated
    // `AlignedPtr<i32, 16>` binding. The ABI stays a machine pointer (both
    // backends must agree).
    if !clang_available() {
        return;
    }
    let source = "\
trusted function f(addr: usize): usize {\n\
    let p: AlignedPtr<i32, 16> = Ptr<i32>.assume_aligned(addr, 16);\n\
    return p.address();\n\
}\n\
function main(): void {\n\
    let x = 7;\n\
    print(f(address_of(x)) == address_of(x));\n\
}\n";
    assert_eq!(check_both("tn_aligned_ptr", source), "true");
}

#[test]
fn trusted_from_raw_parts() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    let source = "\
@fixed_address\n\
struct Fixed { v: i32 }\n\
trusted function one(v: i32): i32 { let p = pin(v); let np = Ptr<i32>.from_address(p.address()); let s = from_raw_parts(np, 1); return s[0]; }\n\
trusted function addr_eq(addr: usize): bool { let np = NonNull<i32>.from_ptr_unchecked(Ptr<i32>.from_address(addr)); return np.address() == addr; }\n\
function main(): void {\n\
    let f = pin(Fixed(7));\n\
    print(f.get().v);\n\
    print(one(42));\n\
    let x = 5;\n\
    print(addr_eq(address_of(x)));\n\
}\n";
    assert_eq!(check_both("tn_from_raw_parts", source), "742true");
}

#[test]
fn type_set() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    let source = "\
struct Position { x: i32 }\n\
struct Velocity { dx: i32 }\n\
function main(): void {\n\
    let s = TypeSet<Position, Velocity, i32>();\n\
    print(s.len());\n\
    print(s.contains(Position.typeid()));\n\
    print(s.contains(Velocity.typeid()));\n\
    print(s.contains(i64.typeid()));\n\
    let t = TypeSet<Velocity, f64>();\n\
    let u = s.union(t);\n\
    print(u.len());\n\
    print(u.contains(f64.typeid()));\n\
    let inter = s.intersection(t);\n\
    print(inter.len());\n\
    print(inter.contains(Velocity.typeid()));\n\
    let diff = s.difference(t);\n\
    print(diff.len());\n\
    print(diff.contains(Velocity.typeid()));\n\
    print(s.is_subset_of(u));\n\
    print(s.intersects(t));\n\
}\n";
    assert_eq!(
        check_both("tn_type_set", source),
        "3truetruefalse4true1true2falsetruetrue"
    );
}

#[test]
fn raw_column() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    let source = "\
struct Position { x: i32, y: i32 }\n\
trusted function unchecked_read(col: RawColumn<Position>, index: i64): i32 { return col.get_unchecked(index).x; }\n\
function main(): void {\n\
    let col = Position.allocate(3);\n\
    print(col.len());\n\
    print(col.capacity());\n\
    col.set(0, Position(1, 2));\n\
    col.set(1, Position(3, 4));\n\
    let p = col.get(0);\n\
    let q = col.get(1);\n\
    print(p.x);\n\
    print(p.y);\n\
    print(q.x);\n\
    print(q.y);\n\
    print(unchecked_read(col, 1));\n\
}\n";
    assert_eq!(check_both("tn_raw_column", source), "3312343");
}

#[test]
fn range_helpers() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    let source = "\
trusted function sum_of(base: usize, n: usize): i32 { let s = i32.raw_slice_from_parts(base, n); let total = 0; let i = 0; while (i < n) { total = total + s.get_unchecked(i); i = i + 1; } return total; }\n\
trusted function demo(): i32 { let src = pin((7, 8, 9)); let dst = pin((0, 0, 0)); i32.move_range(dst.address(), src.address(), 3); i32.relocate_range(dst.address(), src.address(), 3); i32.drop_range(dst.address(), 3); return sum_of(dst.address(), 3); }\n\
function main(): void { print(demo()); }\n";
    assert_eq!(check_both("tn_range_helpers", source), "24");
}

#[test]
fn range_helpers_element_aware() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    // The element type is `Movable` but not `TriviallyRelocatable`, so both
    // `move_range` and `relocate_range` must use the generated per-element move
    // helper rather than a bulk `memmove`.
    let source = "\
@fixed_after_pin\n\
struct Slot { v: i32 }\n\
trusted function sum_of(base: usize, n: usize): i32 { let s = i32.raw_slice_from_parts(base, n); let total = 0; let i = 0; while (i < n) { total = total + s.get_unchecked(i); i = i + 1; } return total; }\n\
trusted function demo(): i32 { let src = pin((Slot(7), Slot(8), Slot(9))); let dst = pin((Slot(0), Slot(0), Slot(0))); Slot.move_range(dst.address(), src.address(), 3); Slot.relocate_range(dst.address(), src.address(), 3); return sum_of(dst.address(), 3); }\n\
function main(): void { print(demo()); }\n";
    assert_eq!(check_both("tn_range_helpers_element_aware", source), "24");
}

#[test]
fn nested_export_flattens() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    // Nested `export` wrappers must fully flatten (else the declaration is
    // silently dropped before HIR).
    let source = "\
export export function f(): i32 { return 7; }\n\
function main(): void { print(f()); }\n";
    assert_eq!(check_both("tn_nested_export", source), "7");
}

#[test]
fn overlap_safe_range_move() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    // Overlapping per-element move must behave like `memmove` (backward when
    // the destination is above the source).
    let source = "\
@fixed_after_pin\n\
struct Slot { v: i32 }\n\
trusted function sum_of(base: usize, n: usize): i32 { let s = i32.raw_slice_from_parts(base, n); let total = 0; let i = 0; while (i < n) { total = total + s.get_unchecked(i); i = i + 1; } return total; }\n\
trusted function demo(): i32 {\n\
    let base = pin((Slot(1), Slot(2), Slot(3), Slot(4)));\n\
    Slot.move_range(base.address() + 4, base.address(), 3);\n\
    return sum_of(base.address() + 4, 3);\n\
}\n\
function main(): void { print(demo()); }\n";
    assert_eq!(check_both("tn_overlap_range_move", source), "6");
}

#[test]
fn tuple_size_align_pin() {
    let dir = Tree::new("tupalign");
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("tupalign.tn");
    std::fs::write(
        &path,
        "@fixed_after_pin\n\
         struct Slot { v: i32 }\n\
         trusted function demo(): usize { let p = pin((Slot(7), Slot(8), Slot(9))); return p.address(); }\n\
         function main(): void { print(demo()); }\n",
    )
    .unwrap();
    let emit = |flag: &str| -> String {
        let out = Command::new(env!("CARGO_BIN_EXE_tn"))
            .arg("check")
            .arg(flag)
            .arg(&path)
            .output()
            .expect("launch tn");
        String::from_utf8_lossy(&out.stdout).into_owned()
    };
    // A `(Slot, Slot, Slot)` tuple is 12 bytes; pinning it must allocate all 12.
    with_c_differential(|| {
        let c = emit("--emit-c");
        assert_c!(
            c.contains("tn_alloc((int64_t)12"),
            "tuple under-allocated:\n{c}"
        );
    });
    let llvm = emit("--emit-llvm");
    assert!(
        llvm.contains("@tn_alloc(i64 12"),
        "tuple under-allocated:\n{llvm}"
    );
}

#[test]
fn range_move_helper_selection() {
    let dir = Tree::new("rangemove");
    std::fs::create_dir_all(&dir).unwrap();
    let emit = |file: &str, source: &str, flag: &str| -> String {
        let path = dir.join(file);
        std::fs::write(&path, source).unwrap();
        let out = Command::new(env!("CARGO_BIN_EXE_tn"))
            .arg("check")
            .arg(flag)
            .arg(&path)
            .output()
            .expect("launch tn");
        String::from_utf8_lossy(&out.stdout).into_owned()
    };

    let nontrivial = "@fixed_after_pin\n\
         struct Slot { v: i32 }\n\
         trusted function demo(dst: usize, src: usize): void { Slot.move_range(dst, src, 3); Slot.relocate_range(dst, src, 3); }\n\
         function main(): void {}\n";
    let trivial = "trusted function demo(dst: usize, src: usize): void { i32.move_range(dst, src, 3); i32.relocate_range(dst, src, 3); }\n\
         function main(): void {}\n";

    let llvm = emit("nontrivial.tn", nontrivial, "--emit-llvm");
    assert!(
        llvm.contains("define internal void @tn_move_range_"),
        "{llvm}"
    );
    assert!(llvm.contains("call void @tn_move_range_"), "{llvm}");
    with_c_differential(|| {
        let c = emit("nontrivial.tn", nontrivial, "--emit-c");
        assert_c!(c.contains("static void tn_move_range_"), "{c}");
    });

    let llvm_trivial = emit("trivial.tn", trivial, "--emit-llvm");
    assert_c!(
        !llvm_trivial.contains("tn_move_range_"),
        "trivial element must use bulk memmove:\n{llvm_trivial}"
    );
    with_c_differential(|| {
        let c_trivial = emit("trivial.tn", trivial, "--emit-c");
        assert_c!(
            !c_trivial.contains("tn_move_range_"),
            "trivial element must use bulk memmove:\n{c_trivial}"
        );
    });
}

#[test]
fn column_push() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    let source = "\
struct Position { x: i32, y: i32 }\n\
function main(): void {\n\
    let col = Position.allocate(1);\n\
    col.set(0, Position(1, 2));\n\
    let col2 = col.push(Position(3, 4));\n\
    let col3 = col2.push(Position(5, 6));\n\
    print(col3.len());\n\
    print(col3.get(0).x);\n\
    print(col3.get(1).y);\n\
    print(col3.get(2).x);\n\
    print(col3.get(2).y);\n\
}\n";
    assert_eq!(check_both("tn_column_push", source), "31456");
}

#[test]
fn type_predicates() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    let source = "\
type predicate PlainData<T> = T.Copyable && T.TriviallyRelocatable && !T.NeedsDrop;\n\
type predicate DenseCompatible<T> = PlainData<T> && !T.FixedAddress;\n\
struct Position { x: i32, y: i32 }\n\
struct Velocity { dx: i32 }\n\
function store<T>(value: T) where DenseCompatible<T> { let keep = value; print(T.type_name()); }\n\
function main(): void { store(Position(1, 2)); store(5); store(Velocity(3)); }\n";
    assert_eq!(
        check_both("tn_type_predicates", source),
        "Positioni32Velocity"
    );
}

#[test]
fn when_selection() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    let source = "\
struct Position { x: i32 }\n\
@fixed_after_pin\n\
struct Slot { v: i32 }\n\
function describe<T>(value: T) where T.Movable {\n\
    let keep = value;\n\
    when (T.TriviallyRelocatable) { print(1); }\n\
    else when (T.FixedAfterPin) { print(2); }\n\
    else { print(3); }\n\
}\n\
function main(): void {\n\
    describe(Position(1));\n\
    describe(Slot(2));\n\
    when (Position.Copyable) { print(10); } else { print(20); }\n\
}\n";
    assert_eq!(check_both("tn_when_selection", source), "1210");
}

#[test]
fn when_const_compare() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    let source = "\
type predicate Small<T> = T.Size <= 8;\n\
struct Tiny { a: i32 }\n\
struct Big { a: i64, b: i64 }\n\
function keep<T>(value: T) where Small<T> { let v = value; print(T.type_name()); }\n\
function classify<T>(value: T) { let v = value; when (T.Align >= 8) { print(100); } else { print(200); } }\n\
function main(): void { keep(Tiny(1)); classify(Big(1, 2)); classify(Tiny(3)); }\n";
    assert_eq!(check_both("tn_when_const_compare", source), "Tiny100200");
}

#[test]
fn when_in_for_type() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    let source = "\
struct Big { a: i64, b: i64 }\n\
struct Tiny { a: i32 }\n\
function classify_all(): void {\n\
    for type T of [i32, Big, Tiny] {\n\
        when (T.Size <= 8) { print(1); } else { print(2); }\n\
    }\n\
}\n\
function main(): void { classify_all(); }\n";
    assert_eq!(check_both("tn_when_in_for_type", source), "121");
}

#[test]
fn const_items() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    let source = "\
const BUFFER_SIZE: i64 = 1024;\n\
const DOUBLE: i64 = BUFFER_SIZE + BUFFER_SIZE;\n\
const FLAG: bool = !false;\n\
function main(): void { print(BUFFER_SIZE); print(DOUBLE); print(FLAG); }\n";
    assert_eq!(check_both("tn_const_items", source), "10242048true");
}

#[test]
fn meta_functions() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    let source = "\
meta function double(x: i64): i64 { return x * 2; }\n\
meta function sum3(a: i64, b: i64, c: i64): i64 { return a + b + c; }\n\
const TWICE: i64 = double(21);\n\
const TOTAL: i64 = sum3(TWICE, 1, 2);\n\
function main(): void { print(TWICE); print(TOTAL); }\n";
    assert_eq!(check_both("tn_meta_functions", source), "4245");
}

#[test]
fn meta_unsigned_compound_assignment_preserves_u64_range() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    let source = "\
meta function increment(n: u64): u64 {
    let m = n;
    m += 1;
    return m;
}
const ALMOST: u64 = 18446744073709551614;
const MAX: u64 = increment(ALMOST);
function main(): void { print(`max=${MAX}`); }
";
    assert_eq!(
        check_both("tn_meta_unsigned_compound", source),
        "max=18446744073709551615"
    );
}

#[test]
fn meta_folded_argument_preserves_u64_boundary() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    let source = "\
meta function identity(n: u64): u64 { return n; }
const VALUE: u64 = identity(18446744073709551615 - 1);
function main(): void { print(`value=${VALUE}`); }
";
    assert_eq!(
        check_both("tn_meta_folded_u64_argument", source),
        "value=18446744073709551614"
    );
}

#[test]
fn meta_body() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    let source = "\
meta function clamp100(v: i64): i64 {\n\
    let doubled = v * 2;\n\
    if (doubled > 100) { return 100; } else { return doubled; }\n\
}\n\
const A: i64 = clamp100(10);\n\
const B: i64 = clamp100(90);\n\
function main(): void { print(A); print(B); }\n";
    assert_eq!(check_both("tn_meta_body", source), "20100");
}

#[test]
fn const_staging() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    let source = "\
const COUNT: i64 = 4;\n\
struct Buffer { data: [i32; COUNT] }\n\
function main(): void { print(Buffer.Size); print(Buffer.field_type_name(0)); }\n";
    assert_eq!(check_both("tn_const_staging", source), "16[i32; 4]");
}

#[test]
fn for_fields() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    let source = "\
struct Position { x: i32, y: i64, z: u8 }\n\
function describe(): void {\n\
    print(Position.field_count());\n\
    for type F of Position.Fields { print(F.type_name()); print(F.Size); }\n\
}\n\
function describe_generic<T>(value: T): void {\n\
    let v = value;\n\
    for type F of T.Fields { print(F.type_name()); }\n\
}\n\
function main(): void { describe(); describe_generic(Position(1, 2, 3)); }\n";
    assert_eq!(check_both("tn_for_fields", source), "3i324i648u81i32i64u8");
}

#[test]
fn for_interfaces() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    let source = r###"interface Tagged { @effect_ceiling("may_suspend,opaque_io", "may_suspend,opaque_io")  function tag(read self): i32; }
interface Named { @effect_ceiling("may_suspend,opaque_io", "may_suspend,opaque_io")  function name(read self): i32; }
struct Sprite { tex: i32 }
Sprite implements Tagged { function tag(read self): i32 { return self.tex; } }
Sprite implements Named { function name(read self): i32 { return self.tex; } }
struct Plain { v: i32 }
struct Query<...Ts> {}
function describe<...Ts>(q: Query<Ts>): void {
for type T of Ts {
print(T.type_name());
for type I of T.Interfaces { print(I.type_name()); }
}
}
function main(): void {
let q = Query<Sprite, Plain>();
describe(q);
for type I of Sprite.Interfaces { print(I.type_name()); }
}
"###;
    assert_eq!(
        check_both("tn_for_interfaces", source),
        "SpriteTaggedNamedPlainTaggedNamed"
    );
}

#[test]
fn for_generic_args() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    let source = "\
struct Wrap<T> { v: T }\n\
struct Pair<A, B> { a: A, b: B }\n\
struct Query<...Ts> {}\n\
function describe<...Ts>(q: Query<Ts>): void {\n\
    for type T of Ts {\n\
        for type A of T.GenericArguments { print(A.type_name()); }\n\
    }\n\
}\n\
function main(): void {\n\
    let q = Query<Wrap<i32>, Pair<i32, u8>>();\n\
    describe(q);\n\
    for type A of Wrap<i32>.GenericArguments { print(A.type_name()); }\n\
}\n";
    assert_eq!(check_both("tn_for_generic_args", source), "i32i32u8i32");
}

#[test]
fn for_elements() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    let source = "\
struct Query<...Ts> {}\n\
function describe(): void {\n\
    for type E of (i32, i64, u8).Elements { print(E.type_name()); print(E.Size); }\n\
}\n\
function describe_generic<T>(value: T): void {\n\
    let v = value;\n\
    for type E of T.Elements { print(E.type_name()); }\n\
}\n\
function describe_pack<...Ts>(q: Query<Ts>): void {\n\
    for type E of Ts.Elements { print(E.type_name()); }\n\
}\n\
function main(): void { describe(); describe_generic((1, 2)); describe_pack(Query<i32, u8>()); }\n";
    assert_eq!(
        check_both("tn_for_elements", source),
        "i324i648u81i32i32i32u8"
    );
}

#[test]
fn build_input() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    let source = "\
build input commands = items_with_attribute(@command);\n\
@command\n\
function hello(): void { print(1); }\n\
@command\n\
function world(): void { print(2); }\n\
function main(): void { print(commands.count); }\n";
    assert_eq!(check_both("tn_build_input", source), "2");
}

#[test]
fn meta_loops() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    let source = "\
meta function factorial(n: i64): i64 {\n\
    let result = 1;\n\
    let i = 1;\n\
    while (i <= n) { result = result * i; i = i + 1; }\n\
    return result;\n\
}\n\
meta function sum_to(n: i64): i64 {\n\
    let total = 0;\n\
    let i = 0;\n\
    while (true) { if (i > n) { break; } total += i; i += 1; }\n\
    return total;\n\
}\n\
const F: i64 = factorial(5);\n\
const S: i64 = sum_to(10);\n\
function main(): void { print(F); print(S); }\n";
    assert_eq!(check_both("tn_meta_loops", source), "12055");
}

#[test]
fn stage_lanes() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    let source = "\
const LANES: i64 = 4;\n\
const R: i64 = 2;\n\
const C: i64 = 2;\n\
function first(v: vec<f32, LANES>): f32 { return v.x; }\n\
function area(m: mat<f32, R, C>): i64 { let keep = m; return R * C; }\n\
function main(): void {\n\
    print(first(vec4(1.0, 2.0, 3.0, 4.0)));\n\
    print(vec<f32, LANES>.type_name());\n\
    print(area(mat2(1.0)));\n\
}\n";
    assert_eq!(check_both("tn_stage_lanes", source), "1vec<f32, 4>4");
}

#[test]
fn explicit_vector_ctors() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    let source = "\
const LANES: i64 = 4;\n\
const R: i64 = 2;\n\
const C: i64 = 2;\n\
function main(): void {\n\
    let v = vec<f32, LANES>(1.0, 2.0, 3.0, 4.0);\n\
    let va = vec4(1.0, 2.0, 3.0, 4.0);\n\
    print(v.w - va.w);\n\
    let s = simd<i32, 4>(5, 6, 7, 8);\n\
    let sa = simd(5, 6, 7, 8);\n\
    print(s[0] - sa[0]);\n\
    print(reduce_add(s) - reduce_add(sa));\n\
    print(reduce_add(s));\n\
    let m = mat<f32, R, C>(1.0, 2.0, 3.0, 4.0);\n\
    let ma = mat2(vec2(1.0, 2.0), vec2(3.0, 4.0));\n\
    let x = m * vec2(1.0, 0.0);\n\
    let y = ma * vec2(1.0, 0.0);\n\
    print(x.x - y.x);\n\
    print(x.y - y.y);\n\
    print(x.x);\n\
    print(x.y);\n\
    let z = m * vec2(0.0, 1.0);\n\
    print(z.x);\n\
    print(z.y);\n\
}\n";
    assert_eq!(check_both("tn_explicit_ctors", source), "00026001234");
}

#[test]
fn predicate_implements() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    let source = r###"interface Drawable { @effect_ceiling("may_suspend,opaque_io", "may_suspend,opaque_io")  function draw(read self): i32; }
struct Sprite { tex: i32 }
Sprite implements Drawable { function draw(read self): i32 { return self.tex; } }
type predicate Renderable<T> = T.Implements(Drawable);
function render<T>(value: T) where Renderable<T> { let keep = value; print(T.type_name()); }
function main(): void { render(Sprite(7)); }
"###;
    assert_eq!(check_both("tn_predicate_implements", source), "Sprite");
}

#[test]
fn unsigned_integer_ops() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    // Values above i32::MAX distinguish unsigned (`udiv/urem/ult/lshr`) from
    // signed lowering on both backends.
    let source = "\
function main(): void {\n\
    let a: u32 = 3000000000;\n\
    print(a / 2);\n\
    print(a % 7);\n\
    print(a > 1000);\n\
    print(a >> 1);\n\
    let big: u64 = 9223372036854775807;\n\
    let big2: u64 = big + 1;\n\
    print(big2 > 100);\n\
}\n";
    assert_eq!(
        check_both("tn_unsigned_ops", source),
        "15000000004true1500000000true"
    );
}

#[test]
fn const_underscore() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    let source = "\
const N: i64 = 1_000;\n\
const HEX: i64 = 0xFF_FF;\n\
function main(): void { print(N); print(HEX); }\n";
    assert_eq!(check_both("tn_const_underscore", source), "100065535");
}

#[test]
fn optional_field_read() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    // Reading an `Optional` struct field via `if let` must project the field
    // (not treat the whole struct as the optional), and the constructor must
    // widen the argument into the optional field.
    let source = "\
struct S { o: i32? }\n\
function main(): void {\n\
    let s = S(5);\n\
    if (let v = s.o) { print(v); } else { print(0); }\n\
    let n = S(none);\n\
    if (let w = n.o) { print(w); } else { print(0); }\n\
}\n";
    assert_eq!(check_both("tn_optional_field_read", source), "50");
}

#[test]
fn nested_optional_widening() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    // `T?` widening to `T??` must insert an extra `Some` (not a raw copy).
    let source = "\
function main(): void {\n\
    let o: i32? = none;\n\
    if (let a = o) { print(a); } else { print(99); }\n\
    let p: i32?? = o;\n\
    if (let q = p) { if (let r = q) { print(r); } else { print(7); } } else { print(8); }\n\
}\n";
    assert_eq!(check_both("tn_nested_optional_widening", source), "997");
}

#[test]
fn native_simd_width() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    let src4 = "function main(): void {\n\
        let a: simd<i32, native> = simd(1, 2, 3, 4);\n\
        print(a[0] + a[3]);\n\
    }\n";
    assert_eq!(check_both("tn_native_simd4", src4), "5");

    // `--target-cpu=avx2` resolves `native` to 8 lanes.
    let dir = Tree::new("nativesimd");
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("n8.tn");
    std::fs::write(
        &path,
        "function main(): void {\n\
             let a: simd<i32, native> = simd(1, 2, 3, 4, 5, 6, 7, 8);\n\
             print(a[0] + a[7]);\n\
         }\n",
    )
    .unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_tn"))
        .arg("check")
        .arg("--emit-llvm")
        .arg("--target-cpu=avx2")
        .arg(&path)
        .output()
        .expect("launch tn");
    let ir = String::from_utf8_lossy(&out.stdout);
    assert!(ir.contains("<8 x i32>"), "{ir}");
}

#[test]
fn llvm_ir_preserves_target_cpu_and_feature_overrides() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    let dir = Tree::new("llvm_target_attrs");
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("main.tn");
    std::fs::write(&path, "function main(): void { print(1); }\n").unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_tn"))
        .arg("check")
        .arg("--emit-llvm")
        .arg("--target-cpu=haswell")
        .arg("--target-feature=+avx2")
        .arg("--target-feature=-avx512f")
        .arg(&path)
        .output()
        .expect("launch tn");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let ir = String::from_utf8(output.stdout).unwrap();
    let user_fn = ir
        .lines()
        .find(|line| line.starts_with("define dso_local void @tn_f"))
        .expect("user function in emitted IR");
    assert!(user_fn.contains("\"target-cpu\"=\"haswell\""), "{user_fn}");
    assert!(
        user_fn.contains("\"target-features\"=\"+avx2,-avx512f\""),
        "{user_fn}"
    );

    let ll = dir.join("main.ll");
    std::fs::write(&ll, ir).unwrap();
    let object = dir.join("main.obj");
    let clang = Command::new("clang")
        .arg("-x")
        .arg("ir")
        .arg("-c")
        .arg(&ll)
        .arg("-o")
        .arg(&object)
        .output()
        .expect("launch clang");
    assert!(
        clang.status.success(),
        "{}",
        String::from_utf8_lossy(&clang.stderr)
    );
}

#[test]
fn llvm_module_carries_the_configured_target_layout() {
    // Phase 33 §2 / A33-04: `--target-triple` replaces both the module triple
    // and the data layout with the target's real values. The layout used to be
    // x86 for every triple, and the default used to be Windows on every host.
    // `check --emit-llvm` only emits, so no cross-architecture clang is needed.
    let dir = Tree::new("llvm_target_layout");
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("main.tn");
    std::fs::write(&path, "function main(): void { print(1); }\n").unwrap();

    let emit = |args: &[&str]| -> String {
        let output = Command::new(env!("CARGO_BIN_EXE_tn"))
            .arg("check")
            .arg("--emit-llvm")
            .args(args)
            .arg(&path)
            .output()
            .expect("launch tn");
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        String::from_utf8(output.stdout).unwrap()
    };

    let ir = emit(&["--target-triple=aarch64-unknown-linux-gnu"]);
    assert!(
        ir.contains("target triple = \"aarch64-unknown-linux-gnu\""),
        "configured triple missing:\n{ir}"
    );
    assert!(
        ir.contains("i8:8:32-i16:16:32"),
        "AArch64 data layout missing:\n{ir}"
    );
    assert!(
        !ir.contains("n8:16:32:64-S128"),
        "x86-64 data layout leaked into an AArch64 module:\n{ir}"
    );

    // The no-option default is the host triple, not Windows everywhere.
    if cfg!(all(target_arch = "x86_64", target_os = "windows")) {
        let host = emit(&[]);
        assert!(
            host.contains("target triple = \"x86_64-pc-windows-msvc\""),
            "host default triple missing:\n{host}"
        );
    } else if cfg!(all(target_arch = "x86_64", target_os = "linux")) {
        let host = emit(&[]);
        assert!(
            host.contains(if cfg!(target_env = "musl") {
                "target triple = \"x86_64-unknown-linux-musl\""
            } else {
                "target triple = \"x86_64-unknown-linux-gnu\""
            }),
            "host default triple missing:\n{host}"
        );
    }
}

#[test]
fn llvm_emission_is_deterministic() {
    // Phase 08 §6.5 (A08-10): the same source at the same path must emit
    // byte-identical IR. Two separate processes exercise the hash seeds, and
    // the shared path keeps the embedded `!DIFile` directory equal.
    let dir = Tree::new("llvm_deterministic");
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("main.tn");
    let source = r###"interface Printable { @effect_ceiling("may_suspend,opaque_io", "may_suspend,opaque_io")
    function show(read self): void;
}

class User {
    name: string,

    function greet(read self): void {
        print(self.name);
    }
}

User implements Printable {
    function show(read self): void {
        print(self.name);
    }
}

enum Maybe<T> {
    Nothing,
    Just(T),
}

struct Wrap<T> {
    value: T,
}

function pick(n: i32): Maybe<string> {
    if (n > 0) {
        return Maybe.Just(`n=${n}`);
    }
    return Maybe.Nothing;
}

function main(): void {
    let u = User("dan");
    u.greet();
    u.show();
    let w = Wrap(7);
    print(w.value);
    let i = 0;
    while (i < 3) {
        match (pick(i)) {
            .Just(s) => { print(s); },
            .Nothing() => { print("none"); },
        }
        i = i + 1;
    }
}
"###;
    std::fs::write(&path, source).unwrap();
    let emit = || -> String {
        let output = Command::new(env!("CARGO_BIN_EXE_tn"))
            .arg("check")
            .arg("--emit-llvm")
            .arg(&path)
            .output()
            .expect("launch tn");
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        String::from_utf8(output.stdout).unwrap()
    };
    let first = emit();
    let second = emit();
    assert_eq!(first, second, "IR emission differs between two runs");
    assert!(
        first.contains("define dso_local") && first.contains("!DISubprogram"),
        "the determinism probe must emit a real module:\n{first}"
    );
}

/// CR-runtime-c-08: the LLVM descriptor type is built from
/// `runtime_c::TN_TYPEDESC_IR`, and the C runtime static-asserts the same
/// `{ size, align, trace, drop }` layout, so the two cannot drift.
#[test]
fn typedesc_layout_matches_the_runtime() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    let dir = Tree::new("tn_typedesc_layout");
    std::fs::create_dir_all(&dir).expect("create tree");
    let src = dir.join("main.tn");
    std::fs::write(
        &src,
        "class C { x: i32 }\nfunction main(): void { let c = C(1); print(c.x); }\n",
    )
    .expect("write source");
    let output = Command::new(env!("CARGO_BIN_EXE_tn"))
        .arg("check")
        .arg("--emit-llvm")
        .arg(&src)
        .output()
        .expect("launch tn");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let ir = String::from_utf8_lossy(&output.stdout);
    assert!(ir.contains("@tn_desc_class"), "no class descriptor:\n{ir}");
    let shape = format!("global {}", runtime_c::TN_TYPEDESC_IR);
    assert!(
        ir.contains(&shape),
        "descriptor shape `{shape}` missing:\n{ir}"
    );
}

/// CR-codegen-llvm-03: the synthetic `@main` calls the entry with its
/// declared return type and converts it to the i32 process exit code, mirroring
/// the C backend's `(int)` cast (previously it emitted `call i32` for an i64
/// entry, which only happened to work through the opaque-pointer ABI).
#[test]
fn entry_main_converts_a_non_i32_return() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    let dir = Tree::new("tn_main_i64");
    std::fs::create_dir_all(&dir).expect("create tree");
    let src = dir.join("main.tn");
    std::fs::write(&src, "function main(): i64 { return 7; }\n").expect("write source");
    let output = Command::new(env!("CARGO_BIN_EXE_tn"))
        .arg("check")
        .arg("--emit-llvm")
        .arg(&src)
        .output()
        .expect("launch tn");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let ir = String::from_utf8_lossy(&output.stdout);
    assert!(
        ir.contains("call i64 @tn_f"),
        "unexpected entry call:\n{ir}"
    );
    assert!(
        ir.contains("trunc i64 %r to i32"),
        "missing return conversion:\n{ir}"
    );
    assert!(
        !ir.contains("call i32 @tn_f"),
        "the i64 entry must not be called as i32:\n{ir}"
    );
}

#[test]
fn llvm_aggregate_abi_matches_c() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    // Phase 08 §4.1/§5.7 (A08-09): large aggregates are returned through the
    // target ABI (clang's sret lowering), `read` aggregates are passed by value
    // and `write` aggregates by pointer. The differential is the ABI oracle:
    // with TN_C_DIFFERENTIAL=1 it also builds and runs the C backend.
    let source = "\
struct Big {
    a: i64,
    b: i64,
    c: i64,
    d: i64,
    e: i64,
}

struct Nested {
    head: Big,
    tail: i32,
}

struct Owned {
    name: string,
    n: i64,
}

function make(n: i64): Big {
    return Big(n, n + 1, n + 2, n + 3, n + 4);
}

function sum(read b: Big): i64 {
    return b.a + b.b + b.c + b.d + b.e;
}

function bump(write b: Big): void {
    b.a = b.a + 100;
}

function make_nested(n: i64): Nested {
    return Nested(make(n), 7);
}

function total(read o: Owned): i64 {
    return o.n;
}

function main(): void {
    let b = make(10);
    print(sum(b));
    bump(b);
    print(b.a);
    print(sum(make(1)));
    let n = make_nested(2);
    print(sum(n.head));
    print(n.tail);
    print(total(Owned(\"x\", 5)));
}
";
    assert_eq!(check_both("tn_aggregate_abi", source), "60110152075");
}

#[test]
fn llvm_atomic_body_claims_no_memory_attribute() {
    // CR-codegen-llvm-02: an atomic RMW is both a read and a write. The §5.11
    // scanner used to leave `atomicrmw`/`cmpxchg` unclassified, so a body
    // whose only memory effect was an atomic on a by-reference place claimed
    // `memory(none)` — immediate UB for the write (LangRef `docs/llvm.txt`).
    let source = "\
import core.atomic.Atomic;

function bump(write a: Atomic<i64>): i64 {
    return a.fetch_add(1);
}

function cas(write a: Atomic<i64>): bool {
    return a.compare_exchange(0, 1);
}

function pure(): i64 {
    return 1;
}

function main(): void {
    let x = Atomic<i64>(0);
    print(bump(x));
    print(cas(x));
    print(pure());
}
";
    let ir = emit_llvm_ir("tn_atomic_memory", source);

    // Every `define` that owns an `atomicrmw` or `cmpxchg` must not promise a
    // memory tier; both operations read and write their location.
    let lines: Vec<&str> = ir.lines().collect();
    let mut checked = 0;
    for (at, line) in lines.iter().enumerate() {
        if line.contains("atomicrmw ") || line.contains("cmpxchg ") {
            let define = lines[..at]
                .iter()
                .rev()
                .find(|line| line.starts_with("define "))
                .expect("define before the atomic operation");
            assert!(
                !define.contains("memory("),
                "an atomic RMW body must not claim a memory tier:\n{define}"
            );
            checked += 1;
        }
    }
    assert!(checked >= 2, "expected both atomic forms:\n{ir}");

    // Control: a body with no memory effect still proves `memory(none)`.
    assert!(
        ir.lines()
            .filter(|line| line.starts_with("define "))
            .any(|line| line.contains("memory(none)")),
        "the pure body lost its proven memory(none):\n{ir}"
    );
}

#[test]
fn closure_captures_string() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    let source = "\
function make(): function() -> string {\n\
    let msg = `v=${7}`;\n\
    return () => { return msg; };\n\
}\n\
function main(): void { let f = make(); print(f()); }\n";
    assert_eq!(check_both("tn_closure_captures_string", source), "v=7");
}

#[test]
fn precise_heap_metadata() {
    let dir = Tree::new("gcmeta");
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("gcmeta.tn");
    std::fs::write(
        &path,
        "class User {\n\
             name: string,\n\
             function get(read self): string { return self.name.clone(); }\n\
         }\n\
         function make(): function() -> string {\n\
             let msg = `v=${7}`;\n\
             return () => { return msg; };\n\
         }\n\
         function main(): void {\n\
             let u = User(`n=${1}`);\n\
             print(u.get());\n\
             let a = [`x=${2}`, `y=${3}`];\n\
             print(a[0]);\n\
             print(make()());\n\
         }\n",
    )
    .unwrap();

    let emit = |flag: &str| -> String {
        let out = Command::new(env!("CARGO_BIN_EXE_tn"))
            .arg("check")
            .arg(flag)
            .arg(&path)
            .output()
            .expect("launch tn");
        String::from_utf8_lossy(&out.stdout).into_owned()
    };

    let llvm = emit("--emit-llvm");
    assert!(llvm.contains("@tn_desc_env0"), "{llvm}");
    assert!(llvm.contains("@tn_trace_env0"), "{llvm}");
    assert!(llvm.contains("@tn_trace_class"), "{llvm}");
    assert!(llvm.contains("@tn_desc_class"), "{llvm}");
    assert!(llvm.contains("@tn_trace_slice"), "{llvm}");
    assert!(llvm.contains("@tn_desc_slice"), "{llvm}");
    assert!(llvm.contains("@tn_alloc_desc"), "{llvm}");
    // CR-codegen-llvm-06: an env/class descriptor's `size` is the emitted
    // aggregate's size (`getelementptr … i32 1` from null), not a sum of the
    // field sizes that would ignore the aggregate's padding.
    let env_desc = llvm
        .lines()
        .find(|line| line.contains("@tn_desc_env0 ="))
        .unwrap_or_else(|| panic!("no env descriptor:\n{llvm}"));
    assert!(
        env_desc.contains("ptrtoint (ptr getelementptr (%tn_env0, ptr null, i32 1) to i64)"),
        "the env descriptor size must come from the emitted type:\n{env_desc}"
    );
    let class_desc = llvm
        .lines()
        .find(|line| line.contains("@tn_desc_class") && line.contains(" = internal global"))
        .unwrap_or_else(|| panic!("no class descriptor:\n{llvm}"));
    assert!(
        class_desc.contains("ptrtoint (ptr getelementptr (%tn_c"),
        "the class descriptor size must come from the emitted type:\n{class_desc}"
    );

    with_c_differential(|| {
        let c = emit("--emit-c");
        assert_c!(c.contains("tn_trace_env0"), "{c}");
        assert_c!(c.contains("tn_desc_env0"), "{c}");
        assert_c!(c.contains("tn_trace_class"), "{c}");
        assert_c!(c.contains("tn_desc_class"), "{c}");
        assert_c!(c.contains("tn_trace_slice"), "{c}");
        assert_c!(c.contains("tn_desc_slice"), "{c}");
        assert_c!(c.contains("tn_alloc_desc"), "{c}");
    });
}

#[test]
fn loop_vectorization_metadata() {
    let dir = Tree::new("loopmd");
    std::fs::create_dir_all(&dir).unwrap();

    let emit = |name: &str, source: &str| -> String {
        let path = dir.join(format!("{name}.tn"));
        std::fs::write(&path, source).unwrap();
        let out = Command::new(env!("CARGO_BIN_EXE_tn"))
            .arg("check")
            .arg("--emit-llvm")
            .arg(&path)
            .output()
            .expect("launch tn");
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8_lossy(&out.stdout).into_owned()
    };

    // A recognized reduction has no typed order/trap proof. Its old positive
    // expectation contradicted Phase 33 strict FP and Phase 34's trap contract.
    let reduction = emit(
        "reduction",
        "function sum(n: i32): i32 {\n\
         let total = 0;\n\
         let i = 0;\n\
         while (i < n) { total = total + i; i = i + 1; }\n\
         return total;\n\
         }\n\
         function main(): void { print(sum(5)); }\n",
    );
    assert!(
        reduction.contains("!llvm.loop"),
        "missing loop metadata:\n{reduction}"
    );
    assert!(
        reduction.contains("\"llvm.loop.vectorize.enable\", i1 false")
            && !reduction.contains("\"llvm.loop.vectorize.enable\", i1 true"),
        "expected only a Skip gate for the reduction:\n{reduction}"
    );

    let pointwise = emit(
        "pointwise",
        "function main(): void {
            let a: [f32;32] = [1.0;32];
            let b: [f32;32] = [2.0;32];
            let i: usize = 0;
            while (i < 17) { b[i] = a[i] * 0.5 + b[i]; i = i + 1; }
            println(b[16]);
        }",
    );
    assert!(
        pointwise.contains("!llvm.loop")
            && pointwise.contains("\"llvm.loop.vectorize.enable\", i1 true"),
        "expected a proven fixed-array Vectorize gate:\n{pointwise}"
    );

    let effectful = emit(
        "effectful",
        "function f(xs: [i32]): void {\n\
         let i = 0;\n\
         while (i < 3) { print(xs[i]); i = i + 1; }\n\
         }\n\
         function main(): void { f([1, 2, 3]); }\n",
    );
    assert!(
        effectful.contains("\"llvm.loop.vectorize.enable\", i1 false"),
        "expected a Skip gate:\n{effectful}"
    );
}

/// Uses the production typed query, independently of the native result oracle.
fn autovec_emit(name: &str, source: &str, flag: &str) -> String {
    let dir = test_support::scratch::Scratch::new(name);
    let path = dir.join("main.tn");
    std::fs::write(&path, source).expect("write autovec source");
    let output = Command::new(env!("CARGO_BIN_EXE_tn"))
        .args(["check", "--backend", "llvm", "--target-cpu", "native", flag])
        .arg(&path)
        .output()
        .expect("emit autovec analysis/IR");
    assert!(
        output.status.success(),
        "{name}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).expect("UTF-8 emitted IR")
}

#[test]
fn autovec_strict_fp_native_o0_o2_gc_no_gc() {
    let _guard = CODEGEN_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let dir = test_support::scratch::Scratch::new("autovec_strict_fp_native");
    for (name, source, expected) in [
        (
            "cancellation",
            include_str!("../../../tests/strict_reductions/strict_fp.tn"),
            include_str!("../../../tests/strict_reductions/strict_fp.expected"),
        ),
        (
            "constant_step",
            include_str!("../../../tests/strict_reductions/constant_step_fp.tn"),
            include_str!("../../../tests/strict_reductions/constant_step_fp.expected"),
        ),
    ] {
        let path = dir.join(format!("{name}.tn"));
        std::fs::write(&path, source).expect("write strict FP source");
        for opt in ["-O0", "-O2"] {
            for no_gc in [false, true] {
                let mut flags = vec![opt, "--target-cpu", "native"];
                if no_gc {
                    flags.push("--no-gc");
                }
                let actual = run_built_env(name, "llvm", &dir, &path, &[], &flags)
                    .unwrap_or_else(|e| panic!("{name}, {opt}, no_gc={no_gc}: {e}"));
                assert_eq!(
                    actual.replace("\r\n", "\n").trim_end(),
                    expected.replace("\r\n", "\n").trim_end(),
                    "{name}, {opt}, no_gc={no_gc}"
                );
            }
        }
    }
}

#[test]
fn autovec_constant_step_fp_induction_candidates_have_only_skip_gates() {
    let source = include_str!("../../../tests/strict_reductions/constant_step_fp.tn");
    let loops = autovec_emit("autovec_constant_step_loops", source, "--emit-loops");
    // Exactly two FP-carried loops, each rejected by the typed query even
    // though recurrence discovery calls both accumulators induction candidates.
    assert_eq!(loops.matches("loop header").count(), 2, "{loops}");
    assert_eq!(loops.matches(", Skip").count(), 2, "{loops}");
    assert!(!loops.contains("Vectorize"), "{loops}");
    let ir = autovec_emit("autovec_constant_step_ir", source, "--emit-llvm");
    assert!(
        ir.contains("\"llvm.loop.vectorize.enable\", i1 false")
            && !ir.contains("\"llvm.loop.vectorize.enable\", i1 true"),
        "strict invariant-step FP must not receive any positive metadata:\n{ir}"
    );
}

#[test]
fn autovec_typed_induction_requires_integer_loop_control() {
    for (name, declaration, update, print, legal) in [
        ("counter", "", "", "i", true),
        (
            "integer_accumulator",
            "let sum:i32=0;",
            "sum=sum+2;",
            "sum",
            false,
        ),
        (
            "f32_accumulator",
            "let sum:f32=16777216.0;",
            "sum=sum+1.0;",
            "sum",
            false,
        ),
        (
            "f64_accumulator",
            "let sum:f64=9007199254740992.0;",
            "sum=sum+1.0;",
            "sum",
            false,
        ),
    ] {
        let source = format!(
            "function main():void {{{declaration}let i:usize=0;
                while(i<8){{{update}i=i+1;}}println({print});}}"
        );
        let loops = autovec_emit(&format!("autovec_{name}_loops"), &source, "--emit-loops");
        assert_eq!(loops.matches("loop header").count(), 1, "{name}: {loops}");
        let verdict = if legal { ", Vectorize" } else { ", Skip" };
        assert_eq!(loops.matches(verdict).count(), 1, "{name}: {loops}");
        let ir = autovec_emit(&format!("autovec_{name}_ir"), &source, "--emit-llvm");
        assert!(ir.contains("!llvm.loop"), "{name}: {ir}");
        assert_eq!(
            ir.contains("\"llvm.loop.vectorize.enable\", i1 true"),
            legal,
            "{name}: {ir}"
        );
        assert_eq!(
            ir.contains("\"llvm.loop.vectorize.enable\", i1 false"),
            !legal,
            "{name}: {ir}"
        );
    }
}

#[test]
fn autovec_fixed_arrays_vectorize_pointwise_and_preserve_all_fields_and_tails() {
    let _guard = CODEGEN_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let dir = test_support::scratch::Scratch::new("autovec_pointwise_native");
    // Each element has an independent opaque value, so LLVM cannot replace
    // the arithmetic loop with a constant fill or a single broadcast result.
    let elements = |scale: usize, bias: usize| {
        (0..65)
            .map(|i| format!("mem.black_box<f32>({}.0)", i * scale + bias))
            .collect::<Vec<_>>()
            .join(",")
    };
    let prints = (0..65)
        .map(|i| format!("println(a[{i}]);println(b[{i}]);"))
        .collect::<String>();
    let source = |update: &str| {
        format!(
            "import core.mem;
             trusted function main():void {{
                 let a:[f32;65]=[{}]; let b:[f32;65]=[{}];
                 let i:usize=0; while(i<49){{{update};i=i+1;}}
                 {prints}
             }}",
            elements(1, 1),
            elements(2, 3),
        )
    };
    let pointwise = source("b[i]=a[i]*0.5+b[i]");
    let shifted = source("a[i+1]=a[i]+0.5");
    let loops = autovec_emit("autovec_pointwise_loops", &pointwise, "--emit-loops");
    assert_eq!(loops.matches("loop header").count(), 1, "{loops}");
    assert_eq!(loops.matches(", Vectorize").count(), 1, "{loops}");
    let negative = autovec_emit("autovec_shifted_loops", &shifted, "--emit-loops");
    assert_eq!(negative.matches("loop header").count(), 1, "{negative}");
    assert_eq!(negative.matches(", Skip").count(), 1, "{negative}");
    assert!(!negative.contains("Vectorize"), "{negative}");
    let negative_ir = autovec_emit("autovec_shifted_ir", &shifted, "--emit-llvm");
    assert!(
        negative_ir.contains("\"llvm.loop.vectorize.enable\", i1 false")
            && !negative_ir.contains("\"llvm.loop.vectorize.enable\", i1 true"),
        "shifted carried dependence must remain closed:\n{negative_ir}"
    );

    let ir = autovec_emit("autovec_pointwise_ir", &pointwise, "--emit-llvm");
    assert!(
        ir.contains("\"llvm.loop.vectorize.enable\", i1 true"),
        "pointwise loop lost its proven gate:\n{ir}"
    );
    let raw = dir.join("pointwise.ll");
    let optimized = dir.join("pointwise_optimized.ll");
    std::fs::write(&raw, &ir).expect("write emitted IR");
    let clang = Command::new("clang")
        .args(["-O2", "-S", "-emit-llvm", "-x", "ir"])
        .arg(&raw)
        .arg("-o")
        .arg(&optimized)
        .output()
        .expect("clang is required to verify actual optimized vector arithmetic");
    assert!(
        clang.status.success(),
        "{}",
        String::from_utf8_lossy(&clang.stderr)
    );
    let optimized = std::fs::read_to_string(optimized).expect("read optimized IR");
    assert!(
        optimized.contains("fmul <") && optimized.contains("fadd <"),
        "a positive gate must reach actual vector arithmetic:\n{optimized}"
    );

    for (name, text, shifted) in [("pointwise", pointwise, false), ("shifted", shifted, true)] {
        let path = dir.join(format!("{name}.tn"));
        std::fs::write(&path, text).expect("write pointwise source");
        let expected: Vec<f32> = (0..65)
            .flat_map(|i| {
                let a = if shifted && (1..=49).contains(&i) {
                    1.0 + i as f32 * 0.5
                } else {
                    (i + 1) as f32
                };
                let b = (i * 2 + 3) as f32;
                [a, if !shifted && i < 49 { a * 0.5 + b } else { b }]
            })
            .collect();
        for opt in ["-O0", "-O2"] {
            let actual = run_built_env(
                name,
                "llvm",
                &dir,
                &path,
                &[],
                &[opt, "--target-cpu", "native"],
            )
            .unwrap_or_else(|e| panic!("{name}, {opt}: {e}"));
            let actual: Vec<f32> = actual
                .lines()
                .map(|s| s.trim().parse().expect("printed f32 field"))
                .collect();
            assert_eq!(
                actual, expected,
                "{name}, {opt}: all 130 fields, tail included"
            );
        }
    }
}

#[test]
fn handle_move() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    let source = "\
class Counter { n: i32 }\n\
function main(): void { let a = Counter(0); a.n = 5; let b = move(a); print(b.n); }\n";
    assert_eq!(check_both("tn_handle_move", source), "5");
}

#[test]
fn method_overload() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    let source = "\
struct Shape { w: i32 }\n\
extension Shape {\n\
    function asInt(read self, n: i32): i32 { return n; }\n\
    function asBool(read self, b: bool): i32 { return 1; }\n\
    function describe = overload { asInt, asBool };\n\
}\n\
function main(): void { let s = Shape(1); print(s.describe(5)); print(s.describe(true)); }\n";
    assert_eq!(check_both("tn_method_overload", source), "51");
}

#[test]
fn devirtualization() {
    let dir = Tree::new("devirt");
    std::fs::create_dir_all(&dir).unwrap();
    let emit = |name: &str, source: &str| -> String {
        let path = dir.join(format!("{name}.tn"));
        std::fs::write(&path, source).unwrap();
        let out = Command::new(env!("CARGO_BIN_EXE_tn"))
            .arg("check")
            .arg("--emit-llvm")
            .arg(&path)
            .output()
            .expect("launch tn");
        String::from_utf8_lossy(&out.stdout).into_owned()
    };

    // No subclass overrides `area`: the call is devirtualized (direct call).
    let concrete = emit(
        "concrete",
        r###"class Base {
n: i32,
 @effect_ceiling("may_suspend,opaque_io", "may_suspend,opaque_io") virtual function area(read self): i32 { return self.n; }
}
function main(): void { let b = Base(3); print(b.area()); }
"###,
    );
    assert!(
        !concrete.contains("call i32 %"),
        "expected a direct (devirtualized) call:\n{concrete}"
    );

    // A subclass overrides `area`: the call goes through the vtable (indirect).
    let overridden = emit(
        "overridden",
        r###"class Base {
n: i32,
 @effect_ceiling("may_suspend,opaque_io", "may_suspend,opaque_io") virtual function area(read self): i32 { return self.n; }
}
class Sub extends Base {
m: i32,
override function area(read self): i32 { return self.n + self.m; }
}
function use(b: Base): void { print(b.area()); }
function main(): void { let s = Sub(1, 2); use(s); }
"###,
    );
    assert!(
        overridden.contains("call i32 %"),
        "expected an indirect (virtual) call:\n{overridden}"
    );

    // A26-05: CHA walks the whole hierarchy through `override_names`. An
    // override in a *grandchild* (an intermediate class that declares nothing)
    // must still stop devirtualization at the base. This is complete because
    // phase-26 rev 3 rejects an unmarked redefinition of a virtual (E2609), so
    // every valid override is explicit and therefore recorded.
    let deep = emit(
        "deep",
        r###"class Base {
n: i32,
 @effect_ceiling("may_suspend,opaque_io", "may_suspend,opaque_io") virtual function area(read self): i32 { return self.n; }
}
class Mid extends Base {
m: i32,
}
class Leaf extends Mid {
k: i32,
override function area(read self): i32 { return self.n + self.m + self.k; }
}
function use(b: Base): void { print(b.area()); }
function main(): void { let l = Leaf(1, 2, 3); use(l); }
"###,
    );
    assert!(
        deep.contains("call i32 %"),
        "a grandchild override must disable devirtualization at the base:\n{deep}"
    );

    // And an unmarked redefinition cannot hide from CHA: rev 3 rejects it, so
    // `override_names` is exactly the valid override set.
    let unmarked_path = dir.join("unmarked.tn");
    std::fs::write(
        &unmarked_path,
        r###"class Base {
 @effect_ceiling("may_suspend,opaque_io", "may_suspend,opaque_io") virtual function f(read self): i32 { return 0; }
}
class Sub extends Base {
function f(read self): i32 { return 1; }
}
function main(): void {}
"###,
    )
    .unwrap();
    let unmarked = Command::new(env!("CARGO_BIN_EXE_tn"))
        .arg("check")
        .arg(&unmarked_path)
        .output()
        .expect("launch tn");
    assert!(
        String::from_utf8_lossy(&unmarked.stderr).contains("E2609"),
        "an unmarked redefinition must be E2609:\n{}",
        String::from_utf8_lossy(&unmarked.stderr)
    );
}

#[test]
fn itable_dedup() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    let source = r###"interface A { @effect_ceiling("may_suspend,opaque_io", "may_suspend,opaque_io")  function f(read self): i32; }
interface B { @effect_ceiling("may_suspend,opaque_io", "may_suspend,opaque_io")  function f(read self): i32; }
struct S { n: i32 }
S implements A, B { function f(read self): i32 { return self.n; } }
function useA(a: A): i32 { return a.f(); }
function useB(b: B): i32 { return b.f(); }
function main(): void { let s = S(7); print(useA(s)); print(useB(s)); }
"###;
    assert_eq!(check_both("tn_itable_dedup", source), "77");

    // Only one itable global is emitted for the two identical interfaces.
    let dir = Tree::new("tn_itable_dedup");
    let path = dir.join("tn_itable_dedup.tn");
    std::fs::write(&path, source).expect("write itable source");
    let out = Command::new(env!("CARGO_BIN_EXE_tn"))
        .arg("check")
        .arg("--emit-llvm")
        .arg(&path)
        .output()
        .expect("launch tn");
    let ir = String::from_utf8_lossy(&out.stdout);
    let globals = ir
        .lines()
        .filter(|l| l.contains(" = internal global [") && l.contains("@tn_it_"))
        .count();
    assert_eq!(globals, 1, "expected one shared itable:\n{ir}");
}

#[test]
fn owned_slice_elements() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    let source = "\
function main(): void {\n\
    let n = 1;\n\
    let a = [`x=${n}`, `y=${n + 1}`];\n\
    print(a[0]);\n\
    print(a[1]);\n\
}\n";
    assert_eq!(check_both("tn_owned_slice_elements", source), "x=1y=2");
}

#[test]
fn owned_optional_result() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    let source = "\
struct User { name: string }\n\
function wrap(n: i32): User? { return User(`u=${n}`); }\n\
function main(): void {\n\
    let m = wrap(7);\n\
    if (let u = m) { print(u.name); }\n\
    let r: Result<i32, string> = Err(`e=${1}`);\n\
    if (let Err(msg) = r) { print(msg); }\n\
}\n";
    assert_eq!(check_both("tn_owned_optional_result", source), "u=7e=1");
}

#[test]
fn struct_optional_field() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    // A struct field whose type is an `Optional` references a `tn_opt_*`
    // typedef, which must be emitted before the struct definition.
    let source = "\
struct S { o: i32?, x: i32 }\n\
function main(): void {\n\
    let a = S(none, 1);\n\
    print(a.x);\n\
    let v: i32? = none;\n\
    let b = S(v, 2);\n\
    print(b.x);\n\
}\n";
    assert_eq!(check_both("tn_struct_optional_field", source), "12");
}

#[test]
fn struct_result_field() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    // A struct field whose type is a `Result` references a `tn_res_*` typedef.
    let source = "\
struct S { r: Result<i32, string>, x: i32 }\n\
function main(): void {\n\
    let v: Result<i32, string> = Ok(1);\n\
    let a = S(v, 3);\n\
    print(a.x);\n\
    let w: Result<i32, string> = Err(\"e\");\n\
    let b = S(w, 4);\n\
    print(b.x);\n\
}\n";
    assert_eq!(check_both("tn_struct_result_field", source), "34");
}

#[test]
fn struct_tuple_field() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    // A struct field whose type is a non-simple tuple references a `tn_tup_*`
    // typedef that carries an owned `string`.
    let source = "\
struct S { t: (i32, string) }\n\
function main(): void {\n\
    let s = S((7, \"hi\"));\n\
    print(s.t.0);\n\
    print(s.t.1);\n\
}\n";
    assert_eq!(check_both("tn_struct_tuple_field", source), "7hi");
}

#[test]
fn struct_slice_field() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    // A struct field whose type is a slice references a `tn_slice_*` typedef.
    let source = "\
struct S { xs: [i32] }\n\
function main(): void {\n\
    let s = S([1, 2, 3]);\n\
    print(s.xs[0]);\n\
    print(s.xs[2]);\n\
}\n";
    assert_eq!(check_both("tn_struct_slice_field", source), "13");
}

#[test]
fn struct_nested_optional_field() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    // Nested combination: a struct containing an optional-of-struct. The inner
    // struct must precede the `tn_opt_*`, which must precede the outer struct.
    let source = "\
struct Inner { v: i32 }\n\
struct Outer { inner: Inner?, x: i32 }\n\
function main(): void {\n\
    let i = Inner(4);\n\
    let oi: Inner? = i;\n\
    let o = Outer(oi, 9);\n\
    print(o.x);\n\
    let on = Outer(none, 8);\n\
    print(on.x);\n\
}\n";
    assert_eq!(check_both("tn_struct_nested_optional", source), "98");
}

#[test]
fn struct_optional_field_typedef_precedes_struct() {
    if !c_differential() {
        eprintln!("skipping: C backend is frozen (set TN_C_DIFFERENTIAL=1)");
        return;
    }
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    // Structural: the emitted C must place the optional typedef before the
    // struct that uses it, and must compile with clang.
    let dir = Tree::new("optfieldorder");
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("optfieldorder.tn");
    std::fs::write(
        &path,
        "struct S { o: i32? }\nfunction main(): void { let s = S(none); print(1); }\n",
    )
    .unwrap();

    let out = Command::new(env!("CARGO_BIN_EXE_tn"))
        .arg("check")
        .arg("--emit-c")
        .arg(&path)
        .output()
        .expect("launch tn");
    assert!(
        out.status.success(),
        "check failed:\n{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let c = String::from_utf8_lossy(&out.stdout).into_owned();

    let opt_line = c
        .lines()
        .position(|l| l.contains("uint8_t present;"))
        .expect("optional typedef emitted");
    let opt_line_text = c.lines().nth(opt_line).unwrap();
    let opt_name = opt_line_text
        .split("} ")
        .nth(1)
        .expect("optional typedef name")
        .trim_end_matches(';');
    let use_line = c
        .lines()
        .position(|l| l.trim_start().starts_with(&format!("{opt_name} f")))
        .expect("struct field using the optional typedef");
    assert!(
        opt_line < use_line,
        "optional typedef `{opt_name}` emitted after the struct that uses it:\n{c}"
    );

    let c_path = dir.join("optfieldorder.c");
    std::fs::write(&c_path, &c).unwrap();
    let status = Command::new("clang")
        .arg("-fsyntax-only")
        .arg(&c_path)
        .output()
        .expect("launch clang");
    assert!(
        status.status.success(),
        "emitted C failed to compile:\n{}",
        String::from_utf8_lossy(&status.stderr)
    );
}

#[test]
fn drop_flag_conditional_move() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    let source = "\
function main(): void {\n\
    let n = 1;\n\
    let s = `v=${n}`;\n\
    if (n > 0) { print(move s); } else { print(s); }\n\
}\n";
    assert_eq!(check_both("tn_drop_flag", source), "v=1");
}

#[test]
fn owned_tuple_field() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    let source = "\
function main(): void {\n\
    let n = 3;\n\
    let t = (1, `z=${n}`, 4);\n\
    print(t.1);\n\
}\n";
    assert_eq!(check_both("tn_owned_tuple_field", source), "z=3");
}

#[test]
fn owned_string_field() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    let source = "\
struct User { name: string }\n\
function make(n: i32): User { return User(`u=${n}`); }\n\
function main(): void {\n\
    let u = make(7);\n\
    print(u.name);\n\
    let v = User(`v=${1}`);\n\
    print(v.name);\n\
}\n";
    assert_eq!(check_both("tn_owned_string_field", source), "u=7v=1");
}

#[test]
fn by_ref_capture() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    let source = "\
struct Big { s: string }\n\
function main(): void {\n\
    let count = 0;\n\
    let inc = () => { count += 1; };\n\
    inc();\n\
    inc();\n\
    print(count);\n\
    let big = Big(\"x\");\n\
    let show = () => { print(big.s); };\n\
    show();\n\
}\n";
    assert_eq!(check_both("tn_by_ref_capture", source), "2x");
}

#[test]
fn heap_alignment() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    let source = "\
@align(32)\n\
struct Wide { a: i64, b: i64, c: i64, d: i64 }\n\
function main(): void {\n\
    let xs = [Wide(1, 2, 3, 4), Wide(5, 6, 7, 8)];\n\
    print(xs[0].a + xs[1].d);\n\
    print(align_of(xs[0]));\n\
}\n";
    let (llvm, _) = emit_backends("tn_heap_align_layout", source);
    assert!(
        llvm.contains("call ptr @tn_alloc_desc(i64 64, i64 32"),
        "two 32-byte elements need a 64-byte buffer:\n{llvm}"
    );
    assert!(
        llvm.contains("udiv i64 %size, 32"),
        "slice tracing must use the element stride:\n{llvm}"
    );
    assert_eq!(check_both("tn_heap_align", source), "932");
}

#[test]
fn class_with_generic_instance_field_is_fully_allocated() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    // A34-14 / RC-11: `Holder { a: Array<i32> }` is `{ ptr, Array<i32> }` =
    // 8 + 40 = 48 bytes. The checker's `class_size` is computed *before* the
    // generic-instance field's substituted fields are recorded (it would say 8),
    // so the LLVM backend derives the size from the class's field types at
    // emission time. Before the fix the descriptor and the allocation both
    // carried `i64 8, i64 8`, under-allocating the 48-byte object and
    // under-scanning its GC descriptor; the C backend used `sizeof(tn_cN)` and
    // was correct.
    let source = "\
import alloc.array;\n\
class Holder { a: alloc.array.Array<i32> }\n\
function main(): void {\n\
    let a = alloc.array.Array<i32>.new();\n\
    a.push(11);\n\
    let h = Holder(a);\n\
    print(h.a.slice()[0]);\n\
}\n";
    let (llvm, c) = emit_backends("tn_class_generic_instance_layout", source);
    assert!(
        llvm.contains("tn_alloc_desc(i64 48, i64 8"),
        "the class object is 48 bytes (vtable + `Array<i32>`):\n{llvm}"
    );
    // CR-codegen-llvm-06: the descriptor's `size` is the emitted `%tn_cN`
    // aggregate's own size (a GEP from null), so it cannot disagree with the
    // type the allocation carves out — and it can no longer carry the stale
    // `i64 8` that A34-14 fixed in the allocation only.
    let desc = llvm
        .lines()
        .find(|line| line.contains("@tn_desc_class") && line.contains(" = internal global"))
        .expect("class descriptor");
    assert!(
        desc.contains("ptrtoint (ptr getelementptr (%tn_c"),
        "the class descriptor must derive its size from the emitted object:\n{desc}"
    );
    assert!(
        !desc.contains("{ i64 8, i64 8"),
        "the class descriptor still carries the stale object size:\n{desc}"
    );
    assert_c!(c.contains("tn_alloc_desc"), "{c}");
    assert_eq!(check_both("tn_class_generic_instance", source), "11");
}

#[test]
fn simd_bit_reduce() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    let source = "\
function main(): void {\n\
    let a = simd(1, 1, 0, 1);\n\
    print(reduce_and(a));\n\
    print(reduce_or(a));\n\
    print(reduce_or(simd(3, 6, 12, 24)));\n\
}\n";
    assert_eq!(check_both("tn_simd_bit", source), "0131");
}

#[test]
fn row_major_matrix() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    let source = "\
@repr(row_major)\n\
struct Transform { m: mat3 }\n\
function main(): void {\n\
    let t = Transform(mat3(vec3(1.0, 2.0, 3.0), vec3(4.0, 5.0, 6.0), vec3(7.0, 8.0, 9.0)));\n\
    let v = t.m * vec3(1.0, 0.0, 0.0);\n\
    print(v.x); print(v.y); print(v.z);\n\
}\n";
    assert_eq!(check_both("tn_row_major", source), "123");
}

#[test]
fn simd_widen_narrow() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    let source = "\
function main(): void {\n\
    let a = simd(1, 2, 3, 4);\n\
    let b = widen(a);\n\
    print(b[0]); print(b[3]);\n\
    let c = narrow(b);\n\
    print(c[2]);\n\
    let f = simd(1.5, 2.5);\n\
    let g = narrow(f);\n\
    print(g[0]); print(g[1]);\n\
    print(widen(g)[0]);\n\
    print(widen(narrow(3.5)));\n\
}\n";
    assert_eq!(check_both("tn_simd_conv", source), "1431.52.51.53.5");
}

#[test]
fn simd_saturating() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    let source = "\
function main(): void {\n\
    let a = simd(100, 100, -100, 0);\n\
    let b = simd(100, -100, -100, 0);\n\
    let c = saturating_add(a, b);\n\
    print(c[0]); print(c[1]); print(c[2]); print(c[3]);\n\
    let big = saturating_add(simd(2147483647, -2147483648), simd(1, -1));\n\
    print(big[0]); print(big[1]);\n\
    let s = saturating_sub(simd(5, 5), simd(7, 7));\n\
    print(s[0]); print(s[1]);\n\
    print(saturating_add(2147483647, 1));\n\
}\n";
    assert_eq!(
        check_both("tn_saturating", source),
        "2000-20002147483647-2147483648-2-22147483647"
    );
}

#[test]
fn integer_arithmetic_trap_o0_o2_differential() {
    // Phase 03 rev 17 (D3/RC-10): runtime integer `+`/`-`/`*` overflow, `/`/`%`
    // by zero, `MIN / -1`, and a shift count >= the width **abort** — identically
    // on the C and LLVM backends at both `-O0` and `-O2`. A non-trapping program
    // produces the same values on all four combinations.
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    let _guard = CODEGEN_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let build_dir = Tree::new("tn_arith_trap");

    let ok = "\
function main(): void {\n\
    let a: i32 = 6; let b: i32 = 3;\n\
    print(a + b); print(a - b); print(a * b); print(a / b); print(a % b);\n\
    print(a << b); print(a >> b);\n\
    let u: u32 = 4000000000; print(u + 1);\n\
    let n: i32 = -8; print(n / 2); print(n % 3); print(n >> 1);\n\
}\n";
    let expected = "9318204804000000001-4-2-4";
    let mut ok_first: Option<(String, String, Option<i32>)> = None;
    for backend in backends() {
        for opt in ["-O0", "-O2"] {
            let r = run_opt(&build_dir, backend, opt, ok);
            assert_eq!(r.0, expected, "{backend}{opt} wrong value");
            assert_eq!(r.2, Some(0), "{backend}{opt} should not abort: {r:?}");
            match &ok_first {
                None => ok_first = Some(r),
                Some(f) => assert_eq!(f, &r, "{backend}{opt} disagrees"),
            }
        }
    }

    let cases: &[(&str, &str, &str)] = &[
        (
            "add",
            "let x: i32 = 2147483647; print(x + 1);",
            "arithmetic overflow",
        ),
        (
            "sub",
            "let x: i32 = -2147483648; print(x - 1);",
            "arithmetic overflow",
        ),
        (
            "mul",
            "let x: i32 = 100000; print(x * x);",
            "arithmetic overflow",
        ),
        (
            "uadd",
            "let x: u32 = 4294967295; print(x + 1);",
            "arithmetic overflow",
        ),
        (
            "div",
            "let a: i32 = 10; let b: i32 = 0; print(a / b);",
            "division by zero",
        ),
        (
            "rem",
            "let a: i32 = 10; let b: i32 = 0; print(a % b);",
            "division by zero",
        ),
        (
            "min",
            "let a: i32 = -2147483648; let b: i32 = -1; print(a / b);",
            "arithmetic overflow",
        ),
        (
            "shl",
            "let a: i32 = 1; let b: i32 = 40; print(a << b);",
            "shift count",
        ),
        (
            "shr",
            "let a: i32 = 1; let b: i32 = -1; print(a >> b);",
            "shift count",
        ),
    ];
    for &(tag, body, msg) in cases {
        let source = format!("function main(): void {{ {body} }}\n");
        let mut first: Option<(String, String, Option<i32>)> = None;
        for backend in backends() {
            for opt in ["-O0", "-O2"] {
                let r = run_opt(&build_dir, backend, opt, &source);
                assert!(
                    r.0.is_empty(),
                    "{tag} {backend}{opt} wrote stdout {:?}",
                    r.0
                );
                assert!(
                    r.1.contains(msg),
                    "{tag} {backend}{opt}: stderr {:?} lacks {msg:?}",
                    r.1
                );
                assert!(r.2 != Some(0), "{tag} {backend}{opt} did not abort: {r:?}");
                match &first {
                    None => first = Some(r),
                    Some(f) => assert_eq!(f, &r, "{tag} {backend}{opt} disagrees"),
                }
            }
        }
    }
}

#[test]
fn simd_gather_scatter() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    let source = "\
function main(): void {\n\
    let xs = [10, 20, 30, 40, 50, 60];\n\
    let g = gather(xs, simd(5, 0, 3, 2));\n\
    print(g[0]); print(g[1]); print(g[2]); print(g[3]);\n\
    scatter(xs, simd(0, 1, 2, 3), simd(7, 8, 9, 10));\n\
    for i in 0..6 { print(xs[i]); }\n\
}\n";
    assert_eq!(check_both("tn_gather", source), "60104030789105060");
}

#[test]
fn fast_math() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    let source = "\
@fast_math\n\
function poly(x: f64): f64 {\n\
    return x * x + x;\n\
}\n\
function main(): void {\n\
    print(poly(3.0));\n\
}\n";
    assert_eq!(check_both("tn_fastmath", source), "12");
}

/// CR-ast-05 / Phase 33 §2.9: `@fast_math` on a **method** is a function-item
/// attribute. It used to be parsed and silently ignored (the class loop only
/// rejected type attributes), so the backend never saw it; the method's `DefId`
/// is now recorded and the emitted `fmul` carries `fast`.
#[test]
fn fast_math_on_a_method_reaches_the_backend() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    let source = "\
class Scale {\n\
    value: f64,\n\
\n\
    @fast_math\n\
    function twice(read self, x: f64): f64 {\n\
        return x * 2.0;\n\
    }\n\
}\n\
function main(): void {\n\
    let s = Scale(1.0);\n\
    print(s.twice(3.0));\n\
}";
    assert_eq!(check_both("tn_fastmath_method", source), "6");
}

/// A33-06 (phase-33 §2.9, P33.2.13): `@fast_math` is per **function item**, and a
/// closure literal inside one is a separate function. The attribute is not
/// grammatically expressible on a closure (`@fast_math (x) => …` is a parse error),
/// so the closure must **not** silently inherit the enclosing function's fast
/// mode: the enclosing `fmul`/`fadd` carry `fast`, the closure's `fmul` does not.
/// Fast-math changes results, so an accidental inheritance is a miscompile.
#[test]
fn fast_math_does_not_leak_into_a_closure() {
    let source = "\
@fast_math\n\
function scale(x: f64): f64 {\n\
    let f = (y: f64) => { return y * 2.0; };\n\
    return f(x) + x * 3.0;\n\
}\n\
function main(): void {\n\
    print(scale(3.0));\n\
}";
    let ir = emit_llvm_ir("tn_fastmath_closure_ir", source);
    let fast_muls = ir.matches("fmul fast double").count();
    let strict_muls = ir.matches("fmul double").count();
    assert!(
        fast_muls >= 1,
        "the enclosing function's multiply must be fast:\n{ir}"
    );
    assert!(
        strict_muls >= 1,
        "the closure's multiply must stay strict (no inherited `fast`):\n{ir}"
    );
    // One of each, and the closure's is the strict one.
    assert_eq!(fast_muls, 1, "{ir}");
    assert_eq!(strict_muls, 1, "{ir}");
}

/// A33-09 (P33.2.13): `tables.fast_math` is keyed by the function's `DefId`, and every
/// instance of a generic function shares that owner, so each monomorphized copy of a
/// `@fast_math` generic carries `fast` (unlike a closure, which is a separate function).
#[test]
fn fast_math_reaches_every_generic_instance() {
    let source = "@fast_math
function scaled<T>(x: f64, tag: T): f64 {
    return x * 2.0;
}
function main(): void {
    print(scaled<i32>(3.0, 1));
    print(scaled<bool>(3.0, true));
}";
    let ir = emit_llvm_ir("tn_fastmath_generic_ir", source);
    assert_eq!(ir.matches("fmul fast double").count(), 2, "{ir}");
    assert_eq!(ir.matches("fmul double").count(), 0, "{ir}");
}

/// Runs `tn check` on `source` with extra CLI flags, returning
/// (success, combined stdout+stderr).
///
/// Phase 33 E3301/E3302/E3303 fire before any backend work, so these tests
/// need no `clang` (unlike the differential tests above) and take no
/// `CODEGEN_LOCK`.
fn check_with_target_flags(name: &str, source: &str, flags: &[&str]) -> (bool, String) {
    let dir = Tree::new(&format!("target_validation_{name}"));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join(format!("{name}.tn"));
    std::fs::write(&path, source).unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_tn"))
        .arg("check")
        .args(flags)
        .arg(&path)
        .output()
        .expect("launch tn");
    let combined = format!(
        "{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    (output.status.success(), combined)
}

#[test]
fn target_cpu_validation_rejects_malformed_cpu() {
    let source = "function main(): void { print(1); }\n";
    for bad in ["haswell!!", "has well", "", "-haswell"] {
        let (success, output) =
            check_with_target_flags("bad_cpu", source, &[&format!("--target-cpu={bad}")]);
        assert!(!success, "cpu `{bad}` should fail");
        assert!(output.contains("E3301"), "cpu `{bad}`:\n{output}");
        assert!(output.contains(bad), "cpu `{bad}`:\n{output}");
    }
}

/// A33-05: a well-formed CPU or feature the toolchain does not know used to surface as
/// the generic backend failure E0803; it is E3301/E3302 now (the toolchain still owns the
/// database, so this needs `clang`).
#[test]
fn an_unknown_cpu_or_feature_reaches_the_toolchain_and_keeps_its_own_code() {
    if !clang_available() {
        return;
    }
    let dir = Tree::new("target_unknown");
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("unknown_target.tn");
    std::fs::write(
        &path,
        "function main(): void { print(1); }
",
    )
    .unwrap();
    for (flag, code) in [
        ("--target-cpu=nosuchcpu", "E3301"),
        ("--target-feature=+nosuchfeat", "E3302"),
    ] {
        let output = Command::new(env!("CARGO_BIN_EXE_tn"))
            .arg("run")
            .arg(flag)
            .arg(&path)
            .current_dir(&dir)
            .output()
            .expect("launch tn");
        let combined = format!(
            "{}
{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        assert!(
            !output.status.success(),
            "{flag}:
{combined}"
        );
        assert!(
            combined.contains(code),
            "{flag}:
{combined}"
        );
        assert!(
            !combined.contains("E0803"),
            "{flag}:
{combined}"
        );
    }
}

#[test]
fn target_feature_validation_rejects_bad_feature() {
    let source = "function main(): void { print(1); }\n";
    // Empty name.
    let (success, output) = check_with_target_flags("bad_feat", source, &["--target-feature=+"]);
    assert!(!success, "{output}");
    assert!(output.contains("E3302"), "{output}");
    // Malformed name.
    let (success, output) =
        check_with_target_flags("bad_feat2", source, &["--target-feature=+avx!!2"]);
    assert!(!success, "{output}");
    assert!(output.contains("E3302"), "{output}");
    // Conflicting duplicate: both `+avx2` and `-avx2`.
    let (success, output) = check_with_target_flags(
        "conflict_feat",
        source,
        &["--target-feature=+avx2", "--target-feature=-avx2"],
    );
    assert!(!success, "{output}");
    assert!(output.contains("E3302"), "{output}");
    assert!(output.contains("avx2"), "{output}");
}

#[test]
fn target_validation_accepts_well_formed_options() {
    // Guard against rejecting valid configurations: every previously working
    // target selection still checks cleanly.
    let source = "function main(): void { print(1); }\n";
    let (success, output) = check_with_target_flags(
        "good_target",
        source,
        &[
            "--target-cpu=native",
            "--target-feature=+avx2",
            "--target-feature=-avx512f",
        ],
    );
    assert!(success, "{output}");
    let (success, output) =
        check_with_target_flags("good_target2", source, &["--target-cpu=x86-64-v3"]);
    assert!(success, "{output}");
}

#[test]
fn fast_math_misplaced_reports_e3303() {
    let source = "@fast_math\nstruct Bad {\n    v: i32,\n}\nfunction main(): void {}\n";
    let (success, output) = check_with_target_flags("bad_fast_math", source, &[]);
    assert!(!success, "{output}");
    assert!(output.contains("E3303"), "{output}");
}

#[test]
fn slice_bounds_check_aborts() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    // Out-of-range indexing aborts at runtime on both backends.
    let source = "function main(): void { let xs = [1, 2, 3]; print(xs[5]); }\n";
    let _guard = CODEGEN_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    for backend in backends() {
        let err = run_program("tn_oob", backend, source).expect_err("expected abort");
        assert!(err.contains("out of bounds"), "{backend}: {err}");
    }
}

#[test]
fn print_of_a_non_stringable_type_is_rejected() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    // The printable set is the frozen Phase 07 §4.8 textual-form surface
    // (§4.9): strings, primitives, and structural aggregates of stringable
    // values. A value without a textual form is E0313 at type check (checker
    // owned), not a codegen case; the backends' E9003 stays only as a safety
    // net for a type this classification should already have barred.
    let source = "enum Color { Red, Green }
function main(): void {
    print(Color.Red);
}
";
    let _guard = CODEGEN_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    for backend in backends() {
        let err = run_program("tn_print_non_stringable", backend, source)
            .expect_err("printing a non-stringable type must be rejected");
        assert!(err.contains("E0313"), "{backend}: {err}");
    }
}

#[test]
fn global_counter_mutation() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    // A top-level `let` is program storage: mutations persist across calls and
    // are visible to other functions (Phase 45).
    let source = "\
let counter: i32 = 0;\n\
function bump(): void { counter += 1; }\n\
function main(): void {\n\
    bump();\n\
    bump();\n\
    bump();\n\
    print(counter);\n\
}\n";
    assert_eq!(check_both("tn_global_counter", source), "3");
}

#[test]
fn global_const_folding_initializer() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    // The initial value is folded at compile time from a `const`; the global is
    // still storage-backed and can be reassigned.
    let source = "\
const BASE: i64 = 10;\n\
let scaled: i64 = BASE * 3;\n\
let flag: bool = true;\n\
function main(): void {\n\
    print(scaled);\n\
    print(flag);\n\
    scaled = scaled + BASE;\n\
    print(scaled);\n\
}\n";
    assert_eq!(check_both("tn_global_folding", source), "30true40");
}

#[test]
fn local_static_counter_persists() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    // A function-local `static let` is program storage: its value survives
    // function return and is observed across calls (Phase 45, design §22.3).
    let source = "\
function next_id(): i32 {\n\
    static let counter: i32 = 0;\n\
    counter += 1;\n\
    return counter;\n\
}\n\
function main(): void {\n\
    print(next_id());\n\
    print(next_id());\n\
    print(next_id());\n\
}\n";
    assert_eq!(check_both("tn_static_counter", source), "123");
}

#[test]
fn local_static_lexical_scopes_independent() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    // Local statics are lexically scoped: same-named statics in different
    // functions have independent storage (Phase 45).
    let source = "\
function first(): i32 {\n\
    static let n: i32 = 0;\n\
    n += 1;\n\
    return n;\n\
}\n\
function second(): i32 {\n\
    static let n: i32 = 10;\n\
    n += 1;\n\
    return n;\n\
}\n\
function main(): void {\n\
    print(first());\n\
    print(second());\n\
    print(first());\n\
    print(second());\n\
}\n";
    assert_eq!(check_both("tn_static_scopes", source), "111212");
}

#[test]
fn local_static_generic_is_per_substitution() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    // A `static` inside a generic function gets one distinct storage instance
    // per substitution (`StaticId = FunctionDefId + Substs + LocalStaticDefId`);
    // two instantiations are independent (Phase 45).
    let source = "\
struct A { v: i32 }\n\
struct B { v: i32 }\n\
function tick<T>(tag: T): i32 {\n\
    static let n: i32 = 0;\n\
    n += 1;\n\
    return n;\n\
}\n\
function main(): void {\n\
    print(tick(A(0)));\n\
    print(tick(B(0)));\n\
    print(tick(A(0)));\n\
    print(tick(B(0)));\n\
}\n";
    assert_eq!(check_both("tn_static_generic", source), "1122");
}

#[test]
fn undefined_global_is_setup_before_read() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    // A global initialized with `undefined` is `Uninitialized` program
    // storage; assigning it before the first read satisfies E4505, and both
    // backends materialize the slot zero-filled (Phase 45 increment 4).
    let source = "\
let counter: i32 = undefined;\n\
function main(): void {\n\
    counter = 42;\n\
    print(counter);\n\
}\n";
    assert_eq!(check_both("tn_undefined_global", source), "42");
}

#[test]
fn undefined_local_static_is_setup_before_read() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    // A local `static let` initialized with `undefined` must be set up in the
    // body before its first read (Phase 45 increment 4).
    let source = "\
function setup(): i32 {\n\
    static let cached: i32 = undefined;\n\
    cached = 7;\n\
    return cached;\n\
}\n\
function main(): void { print(setup()); }\n";
    assert_eq!(check_both("tn_undefined_static", source), "7");
}

#[test]
fn undefined_local_assigned_on_both_branches() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    // A local `let x: T = undefined;` assigned in both branches of an
    // `if`/`else` is definitely initialized at the join (design §22.4;
    // Phase 45 increment 4).
    let source = "\
function pick(condition: bool): i32 {\n\
    let result: i32 = undefined;\n\
    if (condition) {\n\
        result = 1;\n\
    } else {\n\
        result = 2;\n\
    }\n\
    return result;\n\
}\n\
function main(): void { print(pick(true)); print(pick(false)); }\n";
    assert_eq!(check_both("tn_undefined_local_branch", source), "12");
}

#[test]
fn resource_state_contract_ensures_establishes_storage() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    // A valid `requires`/`ensures` pair (Phase 45 increment 5): the
    // successful call establishes `db is live`, so `main`'s later reads
    // pass E4505 and the callee's read is discharged by the `requires` the
    // caller proved. Both backends observe the same program storage.
    let source = "\
let db: i32 = undefined;\n\
function init_db(): void ensures db is live {\n\
    db = 1;\n\
}\n\
function use_db(): i32 requires db is live {\n\
    return db;\n\
}\n\
function main(): void {\n\
    init_db();\n\
    print(use_db());\n\
    print(db);\n\
}\n";
    assert_eq!(check_both("tn_contract_ensures", source), "11");
}

#[test]
fn resource_state_contract_requires_uninitialized_at_program_start() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    // The design's canonical contract: `main`'s entry axiomatizes
    // program-start `Uninitialized` storage, so `requires db is
    // uninitialized` is dischargeable at the first call (Phase 45
    // increment 5).
    let source = "\
let db: i32 = undefined;\n\
function init_db(): void requires db is uninitialized ensures db is live {\n\
    db = 7;\n\
}\n\
function main(): void {\n\
    init_db();\n\
    print(db);\n\
}\n";
    assert_eq!(check_both("tn_contract_uninitialized", source), "7");
}

#[test]
fn phase45_move_lifecycle() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    // A `move` out of program storage transitions it to `Moved`; a
    // re-assignment restores `Live`, so the moved-from storage is readable
    // again (Phase 45 increment 6, design §11). State metadata stays elided,
    // so both backends emit the same plain loads/stores.
    let source = "\
let g: i32 = 1;\n\
function with_static(): i32 {\n\
    static let s: i32 = 5;\n\
    let taken: i32 = move s;\n\
    s = 6;\n\
    return s + taken;\n\
}\n\
function main(): void {\n\
    g = 41;\n\
    let taken: i32 = move g;\n\
    g = 42;\n\
    print(g);\n\
    print(taken);\n\
    print(with_static());\n\
}\n";
    assert_eq!(check_both("tn_move_lifecycle", source), "424111");
}

#[test]
fn phase45_struct_global_contents_and_field_projection() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    // A struct global folds at compile time; its fields are readable and a
    // later global may project a field of an earlier one (Phase 45
    // increment 8). Both backends materialize identical contents.
    let source = "\
struct P { v: i32, w: i32, }\n\
let origin = P(40, 2);\n\
let derived = origin.v + origin.w;\n\
function main(): void {\n\
    print(origin.v);\n\
    print(origin.w);\n\
    print(derived);\n\
}\n";
    assert_eq!(
        check_both("tn_phase45_struct_global", source),
        "40242",
        "struct global contents diverge or fold incorrectly"
    );
}

#[test]
fn folded_aggregate_integer_boundaries_match_both_backends() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    let source = "\
struct Inner { value: u8, }\n\
struct Outer { inner: Inner, }\n\
struct Signed { value: i8, }\n\
let good: Outer = Outer(Inner(254 + 1));\n\
let pair: (i16, (u8, i32)) = (32766 + 1, (254 + 1, 2));\n\
let negative: Signed = Signed(-127 - 1);\n\
function main(): void {\n\
    print(good.inner.value);\n\
    print(pair.0);\n\
    print((pair.1).0);\n\
    print(negative.value);\n\
}\n";
    assert_eq!(
        check_both("tn_folded_aggregate_bounds", source),
        "25532767255-128"
    );
}

#[test]
fn phase45_string_global_contents() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    // A `string` global materializes `{ ptr, len }` over a private constant
    // in the LLVM backend (the previous placeholder was unreachable `0`) and
    // the same compound literal in C (Phase 45 increment 8). The `move`
    // discharges the design §20 shutdown obligation for the `NeedsDrop`
    // storage (E4508).
    let source = "\
let greeting: string = \"hello\";\n\
function main(): void {\n\
    print(greeting);\n\
    let owned: string = move greeting;\n\
    print(owned);\n\
}\n";
    assert_eq!(
        check_both("tn_phase45_string_global", source),
        "hellohello",
        "string global contents diverge between backends"
    );
}

#[test]
fn phase45_tuple_and_slice_global_contents() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    // Tuple globals emit positional struct constants; array-literal globals
    // are slice-shaped (the language type of `[a, b, c]` is `[]T`) with a
    // private element buffer in both backends (Phase 45 increment 8).
    // Both storages are `NeedsDrop`, so `main` moves them out before exit.
    let source = "\
let pair = (7, \"seven\");\n\
let nums = [11, 22, 33];\n\
function main(): void {\n\
    print(pair.0);\n\
    print(pair.1);\n\
    print(nums[1]);\n\
    print(nums[2]);\n\
    let taken_pair = move pair;\n\
    let taken_nums = move nums;\n\
}\n";
    assert_eq!(
        check_both("tn_phase45_tuple_slice_globals", source),
        "7seven2233",
        "tuple/slice global contents diverge between backends"
    );
}

#[test]
fn phase45_global_initialization_order() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    // Globals fold on demand through `decl_inits`: a global may reference
    // one declared later, and derived globals see the declared initializer.
    // Order-independent evaluation (Phase 45 increment 8; CHANGELOG
    // "order-independent initializers").
    let source = "\
let first = second + 1;\n\
let second: i32 = 40;\n\
let third = first + second;\n\
let table = (first, third);\n\
function main(): void {\n\
    print(first);\n\
    print(second);\n\
    print(third);\n\
    print(table.0);\n\
    print(table.1);\n\
}\n";
    assert_eq!(
        check_both("tn_phase45_global_init_order", source),
        "4140814181",
        "initialization order or forward references diverge"
    );
}

#[test]
fn phase45_program_storage_field_writes() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    // `g.field = v` and `g.field op= v` lower as read-modify-write over
    // existing statements (Phase 45 increment 8); previously non-local bases
    // were silently dropped. Local statics take the same path.
    let source = "\
struct P { v: i32, w: i32, }\n\
let cell: P;\n\
function touch(): void {\n\
    static let s: P;\n\
    s = P(100, 200);\n\
    s.v += 1;\n\
    print(s.v);\n\
    print(s.w);\n\
}\n\
function main(): void {\n\
    cell = P(1, 2);\n\
    cell.v = 5;\n\
    cell.w += 10;\n\
    print(cell.v);\n\
    print(cell.w);\n\
    touch();\n\
}\n";
    assert_eq!(
        check_both("tn_phase45_field_writes", source),
        "512101200",
        "program-storage field writes diverge or lose stores"
    );
}

#[test]
fn phase45_address_of_program_storage() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    // `address_of(global)` and `address_of(static)` yield the stable address
    // of the persistent symbol (Phase 45 increment 9): stable across
    // evaluations, persistent per `StaticId` across calls, and the address
    // *aliases the storage* — a trusted raw write through it is observed by
    // the ordinary global read on both backends.
    let source = "\
let cell: i32 = 1;\n\
trusted function peek(addr: usize): i32 { return i32.raw_read(addr); }\n\
trusted function poke(addr: usize, v: i32): void { i32.raw_write(addr, v); }\n\
function probe(): usize {\n\
    static let slot: i64 = 5;\n\
    return address_of(slot);\n\
}\n\
function main(): void {\n\
    let a1: usize = address_of(cell);\n\
    let a2: usize = address_of(cell);\n\
    print(a1 == a2);\n\
    print(peek(a1));\n\
    poke(a1, 99);\n\
    print(cell);\n\
    print(probe() == probe());\n\
}\n";
    assert_eq!(
        check_both("tn_phase45_address_of_storage", source),
        "true199true",
        "storage addresses diverge or fail to alias program storage"
    );
}

#[test]
fn phase45_program_exit_contract_discharge() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    // E4508 discharge through declared contracts (design §22.6, Phase 45
    // increment 11): `retire` moves the `NeedsDrop` global out of program
    // storage and establishes `ensures … moved`, which settles the
    // synthetic normal-program-exit obligation — no implicit destructor
    // order, identical behavior on both backends.
    let source = "\
let handle: string = \"x\";\n\
function retire(): void requires handle is live ensures handle is moved {\n\
    let taken: string = move handle;\n\
    print(taken);\n\
}\n\
function main(): void {\n\
    retire();\n\
    print(\"done\");\n\
}\n";
    assert_eq!(
        check_both("tn_phase45_exit_contract", source),
        "xdone",
        "contract-discharged shutdown diverges between backends"
    );
}

#[test]
fn phase45_aggregate_local_statics() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    // Scalar-only struct/tuple local statics (the frozen ConstEligible gate
    // keeps `NeedsDrop` contents out, E4510) persist across calls in both
    // backends (Phase 45 increment 8).
    let source = "\
struct Point { x: i32, y: i32, }\n\
function bump(): i32 {\n\
    static let home = Point(3, 4);\n\
    static let bounds = (10, 20);\n\
    home.x += 1;\n\
    return home.x + home.y + bounds.0 + bounds.1;\n\
}\n\
function main(): void {\n\
    print(bump());\n\
    print(bump());\n\
}\n";
    assert_eq!(
        check_both("tn_phase45_aggregate_statics", source),
        "3839",
        "aggregate local statics diverge or lose persistence"
    );
}

/// Emits the LLVM IR for `source` via `tn check --emit-llvm` and returns it
/// (G02 IR-assertion tests).
fn emit_llvm_ir(name: &str, source: &str) -> String {
    let dir = Tree::new(name);
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("main.tn");
    std::fs::write(&path, source).unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_tn"))
        .arg("check")
        .arg("--emit-llvm")
        .arg(&path)
        .output()
        .expect("launch tn");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).unwrap()
}

/// The `define` lines of an emitted module.
fn define_lines(ir: &str) -> Vec<&str> {
    ir.lines().filter(|l| l.starts_with("define ")).collect()
}

#[test]
fn llvm_function_attributes_respect_concurrent_map_locks() {
    let ir = emit_llvm_ir("map-locks", include_str!("concurrent_map.tn"));
    let mut current = "";
    let mut locked = false;
    let mut dispatched = false;
    for line in ir.lines() {
        if line.starts_with("define ") {
            current = line;
        }
        if line.contains("call void @tn_mutex_") || line.contains("call void @tn_parallel_for(") {
            locked |= line.contains("@tn_mutex_lock(");
            dispatched |= line.contains("@tn_parallel_for(");
            assert!(!current.contains("nosync"), "{current}");
        }
        if line.starts_with("declare void @tn_parallel_for(") {
            assert!(!line.contains("nosync"), "{line}");
        }
    }
    assert!(locked && dispatched);
}

#[test]
fn llvm_function_attributes_proven_and_conservative() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    // Phase-08 §5.11: proven attributes land where the emitted module proves
    // them (pure leaf, global read, loop-free print) and stay absent where it
    // does not (loops, bounds-checked/indirect calls). `check_both` runs the
    // IR through `clang`, which verifies the attribute spellings.
    let source = "\
let gcount: i64 = 0;\n\
function pure2(a: i64, b: i64): i64 { return a + b; }\n\
function fadd(a: f64, b: f64): f64 { return a + b; }\n\
function spin(n: i64): i64 {\n\
    let s: i64 = 0;\n\
    let i: i64 = 0;\n\
    while (i < n) { s += i; i += 1; }\n\
    return s;\n\
}\n\
function indexed(xs: [i64]): i64 { return xs[0]; }\n\
function readglobal(): i64 { return gcount; }\n\
function main(): void {\n\
    print(pure2(1, 2));\n\
    print(spin(4));\n\
    print(readglobal());\n\
    print(indexed([7, 8, 9]));\n\
    print(fadd(1.5, 2.5));\n\
}\n";
    assert_eq!(check_both("tn_fn_attrs", source), "36074");

    let ir = emit_llvm_ir("tn_fn_attrs_ir", source);
    let defines = define_lines(&ir);
    // Float pure leaf: acyclic, no calls — fully proven. (An **integer** `+`
    // now calls `tn_arith_trap` (Phase 03 rev 17, D3), so an integer leaf is no
    // longer fully provable; the float path still is.)
    assert!(
        defines
            .iter()
            .any(|l| l.contains("(double %a0, double %a1)")
                && l.contains("nounwind nosync willreturn norecurse memory(none)")),
        "pure leaf missing attributes: {ir}"
    );
    // Integer arithmetic calls `tn_arith_trap`, whose failure path does not
    // return: `willreturn` is unprovable and the unknown runtime call denies any
    // `memory(...)` tier — the same shape as a bounds-checked index.
    let pure2 = defines
        .iter()
        .find(|l| l.contains("(i64 %a0, i64 %a1)"))
        .expect("pure2 define");
    assert!(pure2.contains("nounwind nosync norecurse"), "{pure2}");
    assert!(!pure2.contains("willreturn"), "{pure2}");
    assert!(!pure2.contains("memory("), "{pure2}");
    // Loop body: the CFG cycle disqualifies `willreturn`; the integer arithmetic
    // calls `tn_arith_trap`, so no `memory(...)` tier is provable either.
    let spin = defines
        .iter()
        .find(|l| l.contains("(i64 %a0)"))
        .expect("spin define");
    assert!(spin.contains("nounwind nosync norecurse"), "{spin}");
    assert!(!spin.contains("willreturn"), "{spin}");
    assert!(!spin.contains("memory("), "{spin}");
    // Bounds-checked slice index: the abort path disqualifies `willreturn`
    // and the unknown runtime call disqualifies any `memory(...)` tier.
    let indexed = defines
        .iter()
        .find(|l| l.contains("({ ptr, i64 } %a0)"))
        .expect("indexed define");
    assert!(indexed.contains("nounwind nosync norecurse"), "{indexed}");
    assert!(!indexed.contains("willreturn"), "{indexed}");
    assert!(!indexed.contains("memory("), "{indexed}");
    // Global read without calls: `memory(read)` proven, still `willreturn`.
    assert!(
        defines
            .iter()
            .any(|l| l.starts_with("define dso_local i64 @tn_f")
                && l.contains("() nounwind nosync willreturn norecurse memory(read)")),
        "global read missing memory(read): {ir}"
    );
    // The print-calling main body keeps `nounwind nosync norecurse` but no
    // `willreturn` (it calls the bounds-checked helper) and no memory tier.
    assert!(
        defines
            .iter()
            .any(|l| l.starts_with("define dso_local void @tn_f")
                && l.contains("() nounwind nosync norecurse")
                && !l.contains("willreturn")
                && !l.contains("memory(")),
        "main body missing base attributes: {ir}"
    );
    // Runtime declarations carry `nosync` (single-threaded runtime).
    assert!(
        ir.contains("declare void @tn_print_i32(i32) nounwind nosync"),
        "{ir}"
    );
    // G18: the unsigned 64-bit printer is declared with the same phase-08
    // §5.11 `nounwind nosync` attributes as the rest of the print family.
    assert!(
        ir.contains("declare void @tn_print_i64(i64) nounwind nosync"),
        "{ir}"
    );
    assert!(
        ir.contains("declare void @tn_print_u64(i64) nounwind nosync"),
        "{ir}"
    );
    // Synthetic `main` and generated glue stay unattributed beyond defaults.
    assert!(
        defines
            .iter()
            .any(|l| l.starts_with("define dso_local i32 @main(i32 %argc, ptr %argv) {")),
        "{ir}"
    );
}

#[test]
fn llvm_function_attributes_denied_on_recursion() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    // Phase-08 §5.11: a self-call is a non-intrinsic call through the
    // direct-call graph, so `willreturn`/`norecurse` are unprovable and the
    // unknown callee denies any `memory(...)` tier; only the whole-module
    // `nounwind nosync` facts remain.
    let source = "\
function down(n: i64): i64 {\n\
    if (n <= 0) { return 0; }\n\
    return down(n - 1);\n\
}\n\
function main(): void { print(down(3)); }\n";
    assert_eq!(check_both("tn_fn_attrs_rec", source), "0");

    let ir = emit_llvm_ir("tn_fn_attrs_rec_ir", source);
    let defines = define_lines(&ir);
    let down = defines
        .iter()
        .find(|l| l.contains("(i64 %a0)"))
        .expect("recursive define");
    assert!(down.contains("nounwind nosync"), "{down}");
    assert!(!down.contains("willreturn"), "{down}");
    assert!(!down.contains("norecurse"), "{down}");
    assert!(!down.contains("memory("), "{down}");
}

#[test]
fn llvm_packed_field_access_claims_align_1() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    // Phase-08 §5.3: `@repr(packed)` field offsets are not naturally
    // aligned, so user-body field loads/stores claim `align 1` instead of
    // the ABI-alignment default (LangRef: overestimating is UB).
    let source = "\
@repr(packed)\n\
struct Packed { a: i8, b: i32 }\n\
function main(): void {\n\
    let p = Packed(1, 2);\n\
    p.b = 9;\n\
    print(p.b);\n\
}\n";
    assert_eq!(check_both("tn_packed_align", source), "9");

    let ir = emit_llvm_ir("tn_packed_align_ir", source);
    assert!(
        ir.lines().any(|l| l.starts_with("  store i32 ")
            && (l.contains(", align 1,") || l.ends_with(", align 1"))),
        "packed field store missing align 1: {ir}"
    );
    assert!(
        ir.lines().any(|l| l.starts_with("  %t")
            && l.contains("load i32, ptr %t")
            && (l.contains(", align 1,") || l.ends_with(", align 1"))),
        "packed field load missing align 1: {ir}"
    );
}

#[test]
fn llvm_globals_carry_explicit_alignment() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    // Phase-08 §5.3: module globals and local statics declare their
    // alignment and whole-value accesses claim the same value.
    let source = "\
let counter: i32 = 0;\n\
function bump(): void {\n\
    static let hits: i64 = 5;\n\
    counter += 1;\n\
    print(hits);\n\
}\n\
function main(): void {\n\
    bump();\n\
    print(counter);\n\
}\n";
    assert_eq!(check_both("tn_global_align", source), "51");

    let ir = emit_llvm_ir("tn_global_align_ir", source);
    assert!(
        ir.contains("= internal global i32 0, align 4"),
        "global definition missing explicit align: {ir}"
    );
    assert!(
        ir.contains("= internal global i64 5, align 8"),
        "local static missing explicit align: {ir}"
    );
    assert!(
        ir.lines().any(|l| l.starts_with("  store i32 ")
            && l.contains("ptr @tn_g")
            && (l.contains(", align 4,") || l.ends_with(", align 4"))),
        "global store missing align claim: {ir}"
    );
    assert!(
        ir.lines().any(|l| l.starts_with("  %t")
            && l.contains("load i32, ptr @tn_g")
            && (l.contains(", align 4,") || l.ends_with(", align 4"))),
        "global load missing align claim: {ir}"
    );
}

#[test]
fn function_item_carries_explicit_alignment() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    // Phase 32 §2 (A32-12): `@align(N)` on a function item is the minimum
    // alignment of its entry address. `collect_alignments` used to validate and
    // discard it; both backends now emit it (C `__attribute__((aligned(N)))`,
    // LLVM `align N` on the `define`) and clang accepts both spellings.
    let source = "\
@align(64)
extern(C) function aligned_entry(): i32 {
    return 7;
}

@align(32)
function plain_entry(): i32 {
    return aligned_entry();
}

function unaligned_entry(): i32 {
    return 3;
}

function main(): void {
    print(plain_entry());
    print(unaligned_entry());
}
";
    assert_eq!(check_both("tn_fn_align", source), "73");

    let (llvm, c) = emit_backends("tn_fn_align_emit", source);
    for n in [64u32, 32] {
        assert!(
            define_lines(&llvm)
                .iter()
                .any(|l| l.contains(&format!(" align {n} "))),
            "LLVM define missing `align {n}`: {llvm}"
        );
        assert_c!(
            c.contains(&format!("__attribute__((aligned({n}))) static")),
            "C definition missing `aligned({n})`: {c}"
        );
    }
    // The unannotated function keeps the ABI's own placement: no explicit
    // alignment clause is invented for it.
    assert_eq!(
        define_lines(&llvm)
            .iter()
            .filter(|l| l.contains(" align "))
            .count(),
        2,
        "only the two annotated functions may carry an explicit entry alignment: {llvm}"
    );
}

#[test]
fn packed_c_layout_is_the_c_field_set_without_padding() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    // Phase 32 rev 7 (A32-08): `@repr(C)` + `@repr(packed)` is specified, not a
    // contradiction: the fields keep the C ABI types and only the padding is
    // removed. Both backends must agree on size (9), alignment (1), element
    // stride (9) and the field value across the array.
    let source = "\
@repr(C)
@repr(packed)
struct P {
    a: i8,
    b: i64,
}

function main(): void {
    print(P.Size);
    print(P.Align);
    let xs = [P(1, 11), P(2, 22)];
    print(address_of(xs[1]) - address_of(xs[0]));
    print(xs[1].b);
}
";
    assert_eq!(check_both("tn_packed_c", source), "91922");
}

#[test]
fn llvm_emit_llvm_carries_debug_line_tables() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    // Phase-08 §8 (debug row) / §9.5: `--emit-llvm` includes basic debug
    // metadata — always on, no flag (§5.8, frozen rev 5).
    let source = "\
function add(a: i32, b: i32): i32 { return a + b; }\n\
function main(): void { print(add(2, 3)); }\n";
    assert_eq!(check_both("tn_debug_meta", source), "5");

    let ir = emit_llvm_ir("tn_debug_meta_ir", source);
    assert!(ir.contains("!llvm.dbg.cu = !{!"), "missing dbg.cu: {ir}");
    assert!(
        ir.contains("emissionKind: FullDebug"),
        "missing FullDebug CU: {ir}"
    );
    assert!(
        ir.contains("distinct !DISubprogram("),
        "missing DISubprogram: {ir}"
    );
    assert!(
        ir.contains("!DILocation(line: "),
        "missing DILocation: {ir}"
    );
    assert!(
        ir.contains("\"Debug Info Version\", i32 3"),
        "missing Debug Info Version flag: {ir}"
    );
    // The user function's define line and its instructions carry `!dbg`.
    assert!(
        define_lines(&ir)
            .iter()
            .any(|l| l.starts_with("define dso_local i32 @tn_f") && l.contains("!dbg !")),
        "define line missing !dbg: {ir}"
    );
    assert!(
        ir.lines()
            .any(|l| l.starts_with("  %t") && l.contains(", !dbg !")),
        "instructions missing !dbg: {ir}"
    );
    // Synthetic `main` stays without debug info (frozen §5.8 rule).
    assert!(
        define_lines(&ir).contains(&"define dso_local i32 @main(i32 %argc, ptr %argv) {"),
        "{ir}"
    );
    // `opt -passes=verify` accepts the module (§9.4) when the tool exists.
    if llvm_tool_available("opt") {
        let dir = Tree::new("tn_debug_meta_opt");
        std::fs::create_dir_all(&dir).unwrap();
        let ll = dir.join("module.ll");
        std::fs::write(&ll, &ir).unwrap();
        let output = Command::new("opt")
            .args(["-passes=verify", "-disable-output"])
            .arg(&ll)
            .output()
            .expect("launch opt");
        assert!(
            output.status.success(),
            "opt -verify rejected the module:\n{}\n{ir}",
            String::from_utf8_lossy(&output.stderr)
        );
    }
}

#[test]
fn llvm_debug_info_has_statement_lines_variables_and_source_names() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    // Phase-08 rev 10: each statement owns its source line, a subprogram is named
    // by the source name (the codegen name is its linkage name), and a named scalar
    // local is a debugger variable.
    let source = "function add(a: i32, b: i32): i32 {
    let sum = a + b;
    return sum;
}

function main(): void {
    let x = 1;
    let y = add(x, 2);
    println(y);
}
";
    let ir = emit_llvm_ir("tn_debug_vars_ir", source);
    assert!(
        ir.contains("!DISubprogram(name: \"add\", linkageName: \"tn_f"),
        "subprogram not named by the source name: {ir}"
    );
    assert!(
        ir.contains("!DISubprogram(name: \"main\", linkageName: \"tn_f"),
        "{ir}"
    );
    for variable in ["a", "b", "sum", "x", "y"] {
        assert!(
            ir.contains(&format!("!DILocalVariable(name: \"{variable}\"")),
            "missing variable {variable}: {ir}"
        );
    }
    assert!(
        ir.contains("!DILocalVariable(name: \"a\", arg: 1,")
            && ir.contains("!DILocalVariable(name: \"b\", arg: 2,"),
        "parameters carry their position: {ir}"
    );
    assert!(
        ir.contains("!DIBasicType(name: \"i32\", size: 32, encoding: DW_ATE_signed)"),
        "{ir}"
    );
    assert_eq!(
        ir.matches("call void @llvm.dbg.declare(").count(),
        5,
        "{ir}"
    );
    assert!(
        ir.contains("declare void @llvm.dbg.declare(metadata, metadata, metadata)"),
        "{ir}"
    );
    // One source line per statement: the lines 2, 3, 7, 8 and 9 each own a location.
    for line in [2, 3, 7, 8, 9] {
        assert!(
            ir.contains(&format!("!DILocation(line: {line}, ")),
            "no location for line {line}: {ir}"
        );
    }
    // The statement markers the pass reads are not left in the module.
    assert!(!ir.contains("; @stmt"), "{ir}");
    if llvm_tool_available("opt") {
        let dir = Tree::new("tn_debug_vars_opt");
        std::fs::create_dir_all(&dir).unwrap();
        let ll = dir.join("module.ll");
        std::fs::write(&ll, &ir).unwrap();
        let output = Command::new("opt")
            .args(["-passes=verify", "-disable-output"])
            .arg(&ll)
            .output()
            .expect("launch opt");
        assert!(
            output.status.success(),
            "opt -verify rejected the module:
{}
{ir}",
            String::from_utf8_lossy(&output.stderr)
        );
    }
}

#[test]
fn llvm_target_cpu_native_remains_driver_resolved() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    // G02 slice 7 (phase-08 rev-5 CHANGELOG): `native` is filtered out of
    // the `target-cpu` IR attribute — LLVM does not resolve the driver
    // alias inside IR (`'native' is not a recognized processor`) — so the
    // mechanism stays `link::target_args`' `-march=native` clang flag.
    let dir = Tree::new("llvm_native_cpu");
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("main.tn");
    std::fs::write(&path, "function main(): void { print(7); }\n").unwrap();

    let output = Command::new(env!("CARGO_BIN_EXE_tn"))
        .arg("check")
        .arg("--emit-llvm")
        .arg("--target-cpu=native")
        .arg(&path)
        .output()
        .expect("launch tn");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let ir = String::from_utf8(output.stdout).unwrap();
    assert!(
        !ir.contains("\"target-cpu\""),
        "native must not become an IR attribute: {ir}"
    );

    // The end-to-end build through the clang driver still works with
    // `--target-cpu=native`.
    let exe = dir.join("native_run.exe");
    let build = Command::new(env!("CARGO_BIN_EXE_tn"))
        .arg("build")
        .arg("--target-cpu=native")
        .arg("-o")
        .arg(&exe)
        .arg(&path)
        .output()
        .expect("launch tn build");
    assert!(
        build.status.success(),
        "native build failed:\n{}\n{}",
        String::from_utf8_lossy(&build.stdout),
        String::from_utf8_lossy(&build.stderr)
    );
    let run = Command::new(&exe).output().expect("run native exe");
    assert_eq!(String::from_utf8_lossy(&run.stdout), "7");
}

#[test]
fn llvm_fast_math_flags_float_reduce_chain() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    // Phase-33 frozen banner: `@fast_math` flags all float arithmetic of the
    // function — including the ordered float `reduce_add` `fadd` chain —
    // while strict functions keep unflagged `fadd` (the default).
    let source = "\
@fast_math\n\
function totalFast(): f64 {\n\
    let a = simd(1.0, 2.0, 3.0, 4.0);\n\
    return reduce_add(a);\n\
}\n\
function totalStrict(): f64 {\n\
    let a = simd(1.0, 2.0, 3.0, 4.0);\n\
    return reduce_add(a);\n\
}\n\
function main(): void {\n\
    print(totalFast());\n\
    print(totalStrict());\n\
}\n";
    assert_eq!(check_both("tn_fastmath_reduce", source), "1010");

    let ir = emit_llvm_ir("tn_fastmath_reduce_ir", source);
    assert!(
        ir.lines().any(|l| l.contains("fadd fast double")),
        "fast function missing flagged fadd chain: {ir}"
    );
    assert!(
        ir.lines().any(|l| l.contains("fadd double")),
        "strict function must keep unflagged fadd: {ir}"
    );
}

#[test]
fn llvm_reductions_audit_reachable_surface() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    // Phase-30/31 reduction audit (G02): float `reduce_add`/`dot` lower to
    // the ordered scalar `fadd` chain (no `llvm.vector.reduce.fadd` under
    // strict FP — see the rev-5 CHANGELOG entry), `length` to
    // `llvm.sqrt`, with byte-identical results on both backends. Integer
    // reduce intrinsics and float min/max intrinsics are asserted by
    // `llvm_integer_simd_reductions_use_intrinsics` and
    // `llvm_float_minmax_intrinsics_match_c_backend`.
    let source = "\
function main(): void {\n\
    let b = vec2(3.0, 4.0);\n\
    print(dot(b, b));\n\
    print(length(b));\n\
    let a = simd(1.0, 2.0, 3.0, 4.0);\n\
    print(reduce_add(a));\n\
}\n";
    assert_eq!(check_both("tn_reduce_audit", source), "25510");

    let ir = emit_llvm_ir("tn_reduce_audit_ir", source);
    // `vec2`/`simd` with untyped literals default to `f32`/`f64` per lane
    // kind; `length` lowers to the `llvm.sqrt` intrinsic either way.
    assert!(
        ir.contains("call float @llvm.sqrt.f32(") || ir.contains("call double @llvm.sqrt.f64("),
        "length missing llvm.sqrt: {ir}"
    );
    let fadds = ir
        .lines()
        .filter(|l| l.starts_with("  %t") && l.contains("fadd double"))
        .count();
    assert!(
        fadds >= 3,
        "float reduce_add/dot missing the ordered fadd chain: {ir}"
    );
    assert!(
        !ir.contains("llvm.vector.reduce.fadd"),
        "float reduce_add must not use the order-agnostic intrinsic: {ir}"
    );
}

#[test]
fn extern_c_import_calls_a_real_c_function() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    // Phase 49 §2.2/§2.5: a bodyless `extern(C)` import is called through its
    // linker symbol (`abs` via `@symbol`), on both backends.
    let source = "\
@symbol(\"abs\")\n\
extern(C) function c_abs(read x: i32): i32;\n\
function main(): void {\n\
    print(c_abs(-5));\n\
    print(c_abs(7));\n\
}\n";
    assert_eq!(check_both("tn_extern_c_import", source), "57");
}

/// Phase 49C scope 2: an end-to-end `import c` of a small header whose
/// translated `extern(C)` call links against a real C symbol (`abs`) and runs
/// identically on both backends.
#[test]
fn c_import_call_links_and_runs_on_both_backends() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    let _guard = CODEGEN_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let run = |backend: &str| -> Result<String, String> {
        let root = write_tree(
            "tn_cimport_link",
            &[
                (
                    "app/package.tn.json",
                    "{ \"name\": \"app\", \"version\": \"0.1.0\" }",
                ),
                (
                    "app/src/main.tn",
                    "import c \"shim.h\" as shim;\n\
                     function main(): void { print(shim.tolower(65)); }\n",
                ),
                ("app/shim.h", "int tolower(int c);\n"),
            ],
        );
        run_built_env(
            "tn_cimport_link",
            backend,
            &root,
            &root.join("app").join("src").join("main.tn"),
            // Isolate the incremental session + Layer C cache under the tree so
            // a recorded generated-root key cannot leak into another test.
            &[("TN_INCR_DIR", root.join(".tn-incr").to_str().unwrap())],
            &[],
        )
    };
    let llvm = run("llvm").expect("llvm backend");
    if c_differential() {
        let c = run("c").expect("c backend");
        assert_eq!(llvm, c, "backends disagree for `tn_cimport_link`");
    }
    assert_eq!(llvm, "97");
}

#[test]
fn extern_c_bodyful_definition_is_callable() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    // Phase 49 §2.2 (P49-10a): a bodyful `extern(C)` definition is emitted
    // with the declared ABI and is internal by default; TypedNative calls it.
    let source = "\
extern(C) function add2(read x: i32): i32 {\n\
    return x + 2;\n\
}\n\
function main(): void {\n\
    print(add2(40));\n\
}\n";
    assert_eq!(check_both("tn_extern_c_definition", source), "42");
}

#[test]
fn enum_repr_differential() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    // Phase 46/Phase 49 §3.2: a fieldless `@repr(u8)` enum is stored as its
    // backing integer; construction, `match`, `size_of`/`align_of`, and an
    // outbound bodyful `extern(C)` return agree on both backends.
    let source = "\
@repr(u8)\n\
enum Color { Red, Green, Blue }\n\
function tag(c: Color): i32 {\n\
    match (c) {\n\
        .Red() => { return 0; },\n\
        .Green() => { return 1; },\n\
        .Blue() => { return 2; },\n\
    }\n\
}\n\
extern(C) function pick(read n: u8): Color {\n\
    if (n == 0) { return Color.Red; }\n\
    return Color.Blue;\n\
}\n\
function main(): void {\n\
    print(tag(Color.Green));\n\
    print(tag(pick(0)));\n\
    print(tag(pick(5)));\n\
    let c = Color.Blue;\n\
    print(size_of(c));\n\
    print(align_of(c));\n\
}\n";
    assert_eq!(check_both("tn_enum_repr", source), "10211");
}

#[test]
fn enum_repr_signed_differential() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    // Phase 46/Phase 49 §3.2: a signed `@repr(i8)` enum's lexical discriminants
    // are non-negative and in range, so the C cast and the LLVM literal agree.
    let source = "\
@repr(i8)\n\
enum Sign { Neg, Zero, Pos }\n\
function tag(s: Sign): i32 {\n\
    match (s) {\n\
        .Neg() => { return 0; },\n\
        .Zero() => { return 1; },\n\
        .Pos() => { return 2; },\n\
    }\n\
}\n\
extern(C) function pick(read n: u8): Sign {\n\
    if (n == 0) { return Sign.Neg; }\n\
    return Sign.Pos;\n\
}\n\
function main(): void {\n\
    print(tag(Sign.Pos));\n\
    print(tag(pick(0)));\n\
    print(tag(pick(9)));\n\
    let s = Sign.Pos;\n\
    print(size_of(s));\n\
    print(align_of(s));\n\
}\n";
    assert_eq!(check_both("tn_enum_repr_i8", source), "20211");
}

#[test]
fn enum_repr_total_inbound_differential() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    // Phase 49 §3.4 inbound `cond`: a `@repr(u8)` enum with all 256 variants is
    // **total over its representation**, so it is a valid direct inbound value
    // (a bodyful `extern(C)` parameter) as well as an outbound return.
    let mut variants = String::new();
    for i in 0..256 {
        variants.push_str(&format!("    V{i},\n"));
    }
    let source = format!(
        "@repr(u8)\n\
         enum Byte {{\n\
         {variants}}}\n\
         function is_v200(b: Byte): i32 {{\n\
             match (b) {{\n\
                 .V200() => {{ return 1; }},\n\
                 _ => {{ return 0; }},\n\
             }}\n\
         }}\n\
         extern(C) function echo(read b: Byte): Byte {{\n\
             return b;\n\
         }}\n\
         function main(): void {{\n\
             print(is_v200(echo(Byte.V200)));\n\
             print(is_v200(echo(Byte.V1)));\n\
         }}\n"
    );
    assert_eq!(check_both("tn_enum_repr_total", &source), "10");
}

#[test]
fn enum_repr_emits_backing_integer_on_both_backends() {
    // Phase 46/Phase 49 §3.2: the C backend emits a plain integer typedef and
    // the LLVM backend lowers the enum to the backing integer rather than the
    // canonical tag+payload struct.
    let source = "\
@repr(u8)\n\
enum Color { Red, Green, Blue }\n\
function tag(c: Color): i32 {\n\
    match (c) {\n\
        .Red() => { return 0; },\n\
        .Green() => { return 1; },\n\
        .Blue() => { return 2; },\n\
    }\n\
}\n\
function main(): void { print(tag(Color.Green)); }\n";
    let (llvm, c) = emit_backends("tn_enum_repr_emit", source);
    assert_c!(
        c.contains("typedef uint8_t tn_enum_"),
        "C must emit a uint8_t enum typedef:\n{c}"
    );
    assert_c!(
        !c.contains("int32_t tag; } tn_enum_"),
        "a `@repr(u8)` enum must not emit the tag struct:\n{c}"
    );
    assert!(
        llvm.contains("icmp eq i8"),
        "LLVM must test the enum as an i8 discriminant:\n{llvm}"
    );
}

#[test]
fn foreign_global_emits_external_declaration_and_routes_access() {
    // Phase 49 §2.7: an `extern(C) let` has foreign-owned storage. Both
    // backends must declare the external symbol and route loads through the
    // linker symbol rather than allocating internal TypedNative storage. The
    // end-to-end link needs a provider artifact (recorded gap); this asserts
    // the emitted surface on both backends without linking.
    let source = "\
@symbol(\"c_counter\")\n\
extern(C) let counter: i32;\n\
function read_counter(): i32 {\n\
    return counter;\n\
}\n\
function main(): void {\n\
    print(read_counter());\n\
}\n";
    let (llvm, c) = emit_backends("tn_foreign_global_emit", source);
    assert_c!(
        c.contains("extern int32_t c_counter;"),
        "C must declare the external foreign global:\n{c}"
    );
    assert_c!(
        c.contains("= c_counter;"),
        "C must load through the foreign global's linker symbol:\n{c}"
    );
    assert_c!(
        !c.contains("static int32_t tn_g"),
        "a foreign global must not allocate internal storage:\n{c}"
    );
    assert!(
        llvm.contains("@c_counter = external global i32"),
        "LLVM must declare the external foreign global:\n{llvm}"
    );
    assert!(
        llvm.contains("ptr @c_counter"),
        "LLVM must route the load through the foreign global's symbol:\n{llvm}"
    );
}

#[test]
fn missing_external_symbol_reports_e4904() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    // Phase 49 §2.9/§9: a required `extern(ABI)` import (function or foreign
    // global) with no definition at link is E4904, on both backends. The
    // symbol names are deliberately unique so no ambient library provides them.
    let dir = Tree::new("tn_e4904");
    std::fs::create_dir_all(&dir).unwrap();
    let fn_prog = dir.join("tn_e4904_fn.tn");
    std::fs::write(
        &fn_prog,
        "\
@symbol(\"tn_e4904_missing_function\")\n\
extern(C) function missing_4904(): i32;\n\
function main(): void {\n\
    print(missing_4904());\n\
}\n",
    )
    .unwrap();
    let global_prog = dir.join("tn_e4904_global.tn");
    std::fs::write(
        &global_prog,
        "\
@symbol(\"tn_e4904_missing_global\")\n\
extern(C) let missing_4904_global: i32;\n\
function main(): void {\n\
    print(missing_4904_global);\n\
}\n",
    )
    .unwrap();

    for backend in backends() {
        for prog in [&fn_prog, &global_prog] {
            let out = Command::new(env!("CARGO_BIN_EXE_tn"))
                .current_dir(&dir)
                .arg("build")
                .arg("--backend")
                .arg(backend)
                .arg(prog)
                .output()
                .expect("launch tn");
            let combined = format!(
                "{}{}",
                String::from_utf8_lossy(&out.stdout),
                String::from_utf8_lossy(&out.stderr)
            );
            assert!(
                !out.status.success(),
                "expected a link failure on {backend} for {}:\n{combined}",
                prog.display()
            );
            assert!(
                combined.contains("E4904"),
                "expected E4904 on {backend} for {}:\n{combined}",
                prog.display()
            );
        }
    }
}

/// Phase 50 I2 §3.5/§9.1: *execute* the `equals => equal hash` law through a
/// user `Hashable` implementer, plus the `-0.0`/`0.0` canonicalization and the
/// `NaN` policy. This is the runtime half of
/// `tests/layers/hash_protocols.tn` (which the directive harness only
/// type-checks).
///
/// **LLVM backend only.** The C backend cannot compile any call to a method
/// with an interface-typed parameter (`Hashable::hash(write hasher: Hasher)`);
/// it emits `passing 'tn_iface' to parameter of incompatible type 'tn_iface *'`
/// in the generated C. That is a `codegen-c` interface-parameter defect, outside
/// this increment's boundary, recorded in `.p50-i2r-report.md`.
#[test]
fn phase50_hash_equals_law_runtime() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    let source = "\
import core.hash;\n\
\n\
struct P {\n\
    x: i32,\n\
}\n\
\n\
P implements hash.Hashable {\n\
    function equals(read self, read other: Self): bool {\n\
        return self.x == other.x;\n\
    }\n\
\n\
    function hash(read self, write hasher: hash.Hasher): void {\n\
        hasher.write_i32(self.x);\n\
    }\n\
}\n\
\n\
function digest<T: hash.Hashable>(read value: T, write hasher: hash.Hasher): void {\n\
    value.hash(hasher);\n\
}\n\
\n\
function hash_i32(value: i32): u64 {\n\
    let h = hash.DefaultHasher(0);\n\
    h.write_i32(value);\n\
    return h.finish();\n\
}\n\
\n\
function hash_f64(value: f64): u64 {\n\
    let h = hash.DefaultHasher(0);\n\
    h.write_f64(value);\n\
    return h.finish();\n\
}\n\
\n\
function main(): void {\n\
    let a = P(7);\n\
    let b = P(7);\n\
    let ha = hash.DefaultHasher(0);\n\
    digest(a, ha);\n\
    let hb = hash.DefaultHasher(0);\n\
    digest(b, hb);\n\
    print(ha.finish() == hb.finish());\n\
    print(ha.finish() == hash_i32(7));\n\
    print(hash_f64(-0.0) == hash_f64(0.0));\n\
    print(hash_i32(3) == hash_i32(3));\n\
    let nan: f64 = 0.0 / 0.0;\n\
    print(nan == nan);\n\
    print(hash_f64(nan) == hash_f64(nan));\n\
}\n";
    let _guard = CODEGEN_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let out = run_program("tn_phase50_hash_law", "llvm", source).expect("llvm backend");
    assert_eq!(out, "truetruetruetruefalsetrue");
}

/// Phase 50 I2 §3.3/§9.4: *execute* the bounded range endpoint rules on both
/// backends — `Range<T>` is empty when `start >= end`, never reversed, and
/// `RangeInclusive<T>` reaches its endpoint. This is the runtime half of
/// `tests/collections/range_endpoints.tn`.
#[test]
fn phase50_range_endpoints_both_backends() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    let source = "\
function count_exclusive(lo: i32, hi: i32): i32 {\n\
    let n: i32 = 0;\n\
    for i in lo..hi {\n\
        n = n + 1;\n\
    }\n\
    return n;\n\
}\n\
\n\
function main(): void {\n\
    print(count_exclusive(0, 0));\n\
    print(count_exclusive(5, 1));\n\
    let n: i32 = 0;\n\
    for i in 0..=3 {\n\
        n = n + 1;\n\
    }\n\
    print(n);\n\
}\n";
    assert_eq!(check_both("tn_phase50_range_endpoints", source), "004");
}

/// Phase 50 I4: an `implements` block whose receiver is the implementing type
/// at its own declaration parameters (`Wrap<T> implements Deref<T>`) — the
/// block's methods are monomorphized per receiver instantiation, so the
/// protocol calls on `Wrap<i32>` resolve and dispatch on both backends.
#[test]
fn phase50_generic_implementer_protocol_differential() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    let source = "\
import core.ops;\n\
\n\
struct Wrap<T> {\n\
    ptr: NonNull<T>,\n\
    parts: Ptr<u8>,\n\
}\n\
\n\
Wrap<T> implements ops.Deref<T>, ops.DerefWrite<T>, ops.AsPtr<T> {\n\
    trusted function deref(read self): T {\n\
        return self.ptr.raw_read();\n\
    }\n\
    trusted function deref_write(write self): write T {\n\
        return place(Ptr<T>.from_ptr(self.ptr));\n\
    }\n\
    trusted function as_ptr(read self): Ptr<T> {\n\
        return Ptr<T>.from_ptr(self.ptr);\n\
    }\n\
    // A method that declares its own generics on top of the receiver's\n\
    // declaration parameters: the instance substitution order is the\n\
    // receiver's parameters first, then the method's.\n\
    function pick<U>(read self, read x: U): U {\n\
        return x;\n\
    }\n\
}\n\
\n\
trusted function main(): void {\n\
    let x = 41;\n\
    let p = NonNull<i32>.from_address(address_of(x));\n\
    let w = Wrap<i32>(p, Ptr<u8>.from_address(0));\n\
    print(w.deref());\n\
    let write wv = w.deref_write();\n\
    print(wv);\n\
    print(p.address() - w.as_ptr().address());\n\
    print(w.pick(3));\n\
}\n";
    assert_eq!(
        check_both("tn_phase50_generic_impl_protocols", source),
        "414103"
    );
}

/// Phase 50 I4 §5.2: the `alloc.unique.UniquePtr<T>` surface — the untraced
/// allocator capability beside the `NonNull<T>`, and the §4.3
/// `Deref`/`DerefWrite`/`AsPtr` protocols read/write and expose the pointee.
/// Both backends must agree on the values read through the pointer and on the
/// (address-identity) `as_ptr` result.
#[test]
fn phase50_unique_ptr_differential() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    let source = r###"import alloc.unique;
import alloc.allocator;

struct Bump {
used: usize,
}

Bump implements allocator.Allocator {
function allocate(write self, layout: allocator.Layout): Result<NonNull<u8>, allocator.AllocError> {
self.used = self.used + layout.size;
return Err(allocator.AllocError.OutOfMemory);
}
function deallocate(write self, ptr: NonNull<u8>, layout: allocator.Layout): void {
record(wrapping_cast<i64>(layout.size));
record(wrapping_cast<i64>(layout.align));
}
function reallocate(write self, ptr: NonNull<u8>, old: allocator.Layout, new: allocator.Layout): Result<NonNull<u8>, allocator.AllocError> {
return Err(allocator.AllocError.OutOfMemory);
}
}

trusted function recorded_work(): void {
let x = 41;
let p = NonNull<i32>.from_address(address_of(x));
let write bump = Bump(0);
let capability: allocator.Allocator = bump;
let handle = allocator.erase_allocator(capability);
let u = alloc.unique.UniquePtr<i32>(p, handle);
let v = u;
record(wrapping_cast<i64>(v.deref()));
let write vv = v.deref_write();
record(wrapping_cast<i64>(vv));
record(wrapping_cast<i64>(p.address() - v.as_ptr().address()));
let y: u64 = 7;
let q = NonNull<u64>.from_address(address_of(y));
let w = alloc.unique.UniquePtr<u64>(q, handle);
record(wrapping_cast<i64>(w.deref()));
}

// Allocator callbacks record scalar events; application output follows cleanup.
let recorded_events: [i64; 64] = [0; 64];
let recorded_count: usize = 0;
function record(read value: i64): void {
    recorded_events[recorded_count] = value;
    recorded_count += 1;
}
function main(): void {
    recorded_work();
    let index: usize = 0;
    while (index < recorded_count) { print(recorded_events[index]); index += 1; }
}
"###;
    // Phase 16: the two owned handles drop in reverse declaration order.
    assert_eq!(check_both("tn_phase50_unique_ptr", source), "4141078844");
}

/// Phase 50 I4 (**P50-07-R4**): the compiler-known destructor protocol
/// (`core.ops.Drop`). An owned value of a destructor-implementing type runs its
/// `drop` method exactly once at scope exit, a move transfers the obligation
/// (the moved-from value is not dropped), and both backends agree on the order.
#[test]
fn phase50_owning_value_destructor_differential() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    let source = "\
import core.ops;\n\
\n\
struct Handle {\n\
    id: i32,\n\
}\n\
\n\
Handle implements ops.Drop {\n\
    function drop(read self): void {\n\
        print(self.id);\n\
    }\n\
}\n\
\n\
function main(): void {\n\
    let a = Handle(1);\n\
    let b = Handle(2);\n\
    let c = b;\n\
    print(0);\n\
}\n";
    assert_eq!(
        check_both("tn_phase50_owning_value_destructor", source),
        // Phase 16: live locals drop in reverse declaration order (`c` then `a`).
        "021"
    );
}

/// Phase 50 I4: an **associated function** of a generic extension
/// (`extension<T> Wrap<T>`, no receiver) binds the block generic from the receiver
/// type written at the call site, so `Wrap<i32>.make(7)` monomorphizes for
/// `i32` on both backends — the §5.1/§5.2 constructor spelling.
#[test]
fn phase50_generic_extension_associated_fn_differential() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    let source = "\
struct Wrap<T> {\n\
    v: T,\n\
}\n\
\n\
extension<T> Wrap<T> {\n\
    function make(move value: T): Wrap<T> {\n\
        return Wrap<T>(value);\n\
    }\n\
}\n\
\n\
function main(): void {\n\
    let a = Wrap<i32>.make(7);\n\
    print(a.v);\n\
    let b = Wrap<u64>.make(9);\n\
    print(b.v);\n\
}\n";
    assert_eq!(check_both("tn_phase50_generic_ext_assoc", source), "79");
}

/// Phase 50 I4 (**P50-I4-R3**): a **module-qualified generic type receiver**
/// keeps the substitution written at the call site, so an associated function of
/// a generic extension declared in another module monomorphizes for that type
/// (`sub.wrap.Wrap<i32>.make(7)`). Before the Phase 22 transitive-instantiation
/// fix the receiver resolved to the declaration type and the emitted call had no
/// instance.
#[test]
fn phase50_qualified_generic_type_receiver_differential() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    let files = [
        (
            "main.tn",
            "import sub.wrap;\n\
\n\
function main(): void {\n\
    let w = sub.wrap.Wrap<i32>.make(7);\n\
    print(w.v);\n\
    let u = sub.wrap.Wrap<u64>.make(9);\n\
    print(u.v);\n\
}\n",
        ),
        (
            "sub/wrap.tn",
            "export struct Wrap<T> {\n\
    v: T,\n\
}\n\
\n\
extension<T> Wrap<T> {\n\
    function make(move value: T): Wrap<T> {\n\
        return Wrap<T>(value);\n\
    }\n\
}\n",
        ),
    ];
    assert_eq!(
        check_both_tree("tn_phase50_qualified_generic_receiver", &files),
        "79"
    );
}

/// Phase 50 I4 §5.2 (**P50-I4-R3**): the explicit-capability constructor
/// `UniquePtr<i32>.try_with_allocator(a, value)` — a module-qualified generic
/// type receiver whose body itself calls the generic `Layout.of<T>()`. It
/// allocates through the caller's capability, writes the moved value through it,
/// and the destructor deallocates through the same stored capability (`4` =
/// `Layout.of<i32>()` size, printed at scope exit). The second attempt reuses a
/// spent allocator, so the fallible path returns `Err` (`8`).
#[test]
fn phase50_unique_ptr_try_with_allocator_differential() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    let source = r###"import alloc.unique;
import alloc.allocator;

let arena: i64 = 0;

struct Once {
slot: NonNull<u8>,
calls: usize,
}

Once implements allocator.Allocator {
function allocate(write self, layout: allocator.Layout): Result<NonNull<u8>, allocator.AllocError> {
if (self.calls > 0) {
return Err(allocator.AllocError.OutOfMemory);
}
self.calls = self.calls + 1;
return Ok(self.slot);
}
function deallocate(write self, ptr: NonNull<u8>, layout: allocator.Layout): void {
record(wrapping_cast<i64>(layout.size));
}
function reallocate(write self, ptr: NonNull<u8>, old: allocator.Layout, new: allocator.Layout): Result<NonNull<u8>, allocator.AllocError> {
return Err(allocator.AllocError.OutOfMemory);
}
}

trusted function recorded_work(): void {
let write once = Once(NonNull<u8>.from_address(address_of(arena)), 0);
let r = alloc.unique.UniquePtr<i32>.try_with_allocator(once, 41);
match (r) {
Ok(u) => {
record(wrapping_cast<i64>(u.deref()));
let write uv = u.deref_write();
record(wrapping_cast<i64>(uv));
},
Err(e) => {
record(wrapping_cast<i64>(0));
},
}
let write spent = Once(NonNull<u8>.from_address(address_of(arena)), 1);
let r2 = alloc.unique.UniquePtr<i32>.try_with_allocator(spent, 7);
match (r2) {
Ok(u) => {
record(wrapping_cast<i64>(9));
},
Err(e) => {
record(wrapping_cast<i64>(8));
},
}
}

// Allocator callbacks record scalar events; application output follows cleanup.
let recorded_events: [i64; 64] = [0; 64];
let recorded_count: usize = 0;
function record(read value: i64): void {
    recorded_events[recorded_count] = value;
    recorded_count += 1;
}
function main(): void {
    recorded_work();
    let index: usize = 0;
    while (index < recorded_count) { print(recorded_events[index]); index += 1; }
}
"###;
    assert_eq!(
        check_both("tn_phase50_unique_ptr_try_with_allocator", source),
        "414184"
    );
}

/// Phase 22 (transitive monomorphization): a generic body's call to another
/// generic function with its own parameter argument is instantiated from the
/// instantiations that exist (`inner<T>(x)` inside `outer<T>`), on both
/// backends. Before the fix every call in a generic body was recorded with a
/// `Param` substitution, so a nested generic call had no emit-able instance.
#[test]
fn transitive_generic_instantiation_differential() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    let source = "\
function inner<T>(x: T): T {\n\
    return x;\n\
}\n\
\n\
function outer<T>(x: T): T {\n\
    return inner<T>(x);\n\
}\n\
\n\
function main(): void {\n\
    print(outer<i32>(7));\n\
    let v = inner<u64>(9);\n\
    print(v);\n\
}\n";
    assert_eq!(check_both("tn_transitive_instantiation", source), "79");
}

/// Phase 50 I4 §5.1 (**P50-07-R2**): `Allocator.reallocate` is a **default
/// method** — an implementer that declares only `allocate`/`deallocate` inherits
/// it, and the inherited body allocates the new extent, copies the shorter
/// extent byte-wise through the runtime byte copy, and deallocates the old
/// block. The preserved byte (`7`) and the release of the old block (`9`) are
/// both observable on both backends.
#[test]
fn phase50_reallocate_default_differential() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    let source = r###"import alloc.allocator;

let old_area: i64 = 0;
let new_area: i64 = 0;

struct TwoSlots {
first: Ptr<u8>,
second: Ptr<u8>,
calls: usize,
}

TwoSlots implements allocator.Allocator {
trusted function allocate(write self, layout: allocator.Layout): Result<NonNull<u8>, allocator.AllocError> {
if (self.calls == 0) {
self.calls = 1;
return Ok(NonNull<u8>.from_ptr(self.first));
}
if (self.calls == 1) {
self.calls = 2;
return Ok(NonNull<u8>.from_ptr(self.second));
}
return Err(allocator.AllocError.OutOfMemory);
}
trusted function deallocate(write self, ptr: NonNull<u8>, layout: allocator.Layout): void {
record(wrapping_cast<i64>(9));
}
}

trusted function recorded_work(): void {
let write slots = TwoSlots(
Ptr<u8>.from_address(address_of(old_area)),
Ptr<u8>.from_address(address_of(new_area)),
0,
);
let small = allocator.Layout(4, 4);
match (slots.allocate(small)) {
Ok(p) => {
Ptr<u8>.from_ptr(p).raw_write(7);
match (slots.reallocate(p, small, allocator.Layout(8, 4))) {
Ok(q) => {
record(wrapping_cast<i64>(Ptr<u8>.from_ptr(q).raw_read()));
},
Err(e) => {
record(wrapping_cast<i64>(0));
},
}
},
Err(e) => {
record(wrapping_cast<i64>(0));
},
}
}

// Allocator callbacks record scalar events; application output follows cleanup.
let recorded_events: [i64; 64] = [0; 64];
let recorded_count: usize = 0;
function record(read value: i64): void {
    recorded_events[recorded_count] = value;
    recorded_count += 1;
}
function main(): void {
    recorded_work();
    let index: usize = 0;
    while (index < recorded_count) { print(recorded_events[index]); index += 1; }
}
"###;
    assert_eq!(check_both("tn_phase50_reallocate_default", source), "97");
}

/// Phase 50 I4 §5.2 (**P50-07-R2**): the `DefaultAllocator`-bound constructors
/// and the infallible explicit-capability one. `new`/`try_new` allocate through
/// the runtime default capability and their destructor releases through that
/// same stored capability; `with_allocator` takes the caller capability and
/// returns a value that deallocates through it (`1`) at the caller-supplied
/// address (the trailing `0` is the address identity).
#[test]
fn phase50_unique_ptr_default_constructors_differential() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    let source = r###"import alloc.unique;
import alloc.allocator;

let arena: i64 = 0;

struct Once {
slot: NonNull<u8>,
calls: usize,
}

Once implements allocator.Allocator {
trusted function allocate(write self, layout: allocator.Layout): Result<NonNull<u8>, allocator.AllocError> {
if (self.calls > 0) {
return Err(allocator.AllocError.OutOfMemory);
}
self.calls = self.calls + 1;
return Ok(self.slot);
}
trusted function deallocate(write self, ptr: NonNull<u8>, layout: allocator.Layout): void {
record(wrapping_cast<i64>(1));
}
}

trusted function recorded_work(): void {
let a = alloc.unique.UniquePtr<i32>.new(41);
record(wrapping_cast<i64>(a.deref()));
let b = alloc.unique.UniquePtr<u64>.try_new(7);
match (b) {
Ok(v) => {
record(wrapping_cast<i64>(v.deref()));
},
Err(e) => {
record(wrapping_cast<i64>(0));
},
}
let write once = Once(NonNull<u8>.from_address(address_of(arena)), 0);
let c = alloc.unique.UniquePtr<i32>.with_allocator(once, 5);
record(wrapping_cast<i64>(c.deref()));
record(wrapping_cast<i64>(c.as_ptr().address() - Ptr<u8>.from_address(address_of(arena)).address()));
}

// Allocator callbacks record scalar events; application output follows cleanup.
let recorded_events: [i64; 64] = [0; 64];
let recorded_count: usize = 0;
function record(read value: i64): void {
    recorded_events[recorded_count] = value;
    recorded_count += 1;
}
function main(): void {
    recorded_work();
    let index: usize = 0;
    while (index < recorded_count) { print(recorded_events[index]); index += 1; }
}
"###;
    assert_eq!(
        check_both("tn_phase50_unique_ptr_default_ctors", source),
        "417501"
    );
}

/// Phase 50 I4 (§5.6, **P50-07-R1/R2**): the **owning** `String`. The §5.1
/// allocation model over the shipped runtime (an empty string holds a valid
/// zero-length allocation, so `base` is never a null `NonNull`), growth through
/// the byte-preserving §5.5 route with the stored capability, the validated
/// `as_slice` view, and the destructor releasing the buffer through the
/// originating capability — on both backends.
#[test]
fn phase50_owning_string_differential() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    let source = "\
import alloc.string;\n\
\n\
function main(): void {\n\
    let write s = alloc.string.String.new();\n\
    print(s.len());\n\
    print(s.is_empty());\n\
    print(s.capacity());\n\
    let hello: [u8] = [0x68, 0x69];\n\
    let v = try alloc.string.StringSlice.from_utf8(hello) else { print(9); return; };\n\
    s.push_str(v);\n\
    print(s.len());\n\
    print(s.as_slice().len());\n\
    print(s.as_slice().as_bytes()[0]);\n\
    print(s.as_slice().as_bytes()[1]);\n\
    s.clear();\n\
    print(s.is_empty());\n\
    let more: [u8] = [1, 2, 3, 4, 5, 6, 7, 8, 9];\n\
    let w = try alloc.string.StringSlice.from_utf8(more) else { print(9); return; };\n\
    match (s.try_push_str(w)) {\n\
        Ok(n) => { print(n); },\n\
        Err(e) => { print(8); },\n\
    }\n\
    print(s.capacity());\n\
    print(s.as_slice().as_bytes()[0]);\n\
    print(s.as_slice().as_bytes()[8]);\n\
}\n";
    assert_eq!(
        check_both("tn_phase50_owning_string", source),
        "0true022104105true91619"
    );
}

/// Phase 50 I4 (§5.6, **P50-07-R1/R2**): `StringSlice -> String` — the owning
/// conversion `to_string` (the §5.1 infallible form binding the
/// `DefaultAllocator`) and its explicit-capability companion `try_to_string`,
/// both reached through the nominal `StringSliceAccess` interface. This is also
/// the regression for the C backend's itable trampoline: a `write`-access
/// *interface* parameter (here the capability) is passed by reference, exactly
/// as the real function definition declares it.
#[test]
fn phase50_string_to_string_differential() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    let source = "\
import alloc.string;\n\
\n\
function main(): void {\n\
    let bytes: [u8] = [0x68, 0x69, 0x21];\n\
    match (alloc.string.StringSlice.from_utf8(bytes)) {\n\
        Ok(v) => {\n\
            let s = v.to_string();\n\
            print(s.len());\n\
            print(s.as_slice().as_bytes()[0]);\n\
            print(s.as_slice().as_bytes()[2]);\n\
        },\n\
        Err(e) => { print(9); },\n\
    }\n\
    let empty: [u8] = [];\n\
    match (alloc.string.StringSlice.from_utf8(empty)) {\n\
        Ok(v) => {\n\
            let t = v.to_string();\n\
            print(t.len());\n\
            print(t.is_empty());\n\
            print(t.capacity());\n\
        },\n\
        Err(e) => { print(9); },\n\
    }\n\
}\n";
    assert_eq!(
        check_both("tn_phase50_string_to_string", source),
        "3104330true0"
    );
}

/// Phase 52 52B (P52-03): the adopted **exact** conversion slice —
/// `try_cast<T>(value)` yields `some` exactly when the value is representable in
/// `T` and `none` otherwise, never a truncation. The slice covers the same-width
/// integer pair (`usize`/`i64`), the bridge the frozen Phase 40 §4 raw surface
/// needs; both backends must agree on the two `none` cases.
#[test]
fn phase52_try_cast_exact_differential() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    let source = "\
function main(): void {\n\
    let fits: usize = 5;\n\
    match (try_cast<i64>(fits)) {\n\
        some(v) => { print(v); },\n\
        none => { print(0); },\n\
    }\n\
    let too_big: usize = 18446744073709551615;\n\
    match (try_cast<i64>(too_big)) {\n\
        some(v) => { print(9); },\n\
        none => { print(1); },\n\
    }\n\
    let negative: i64 = -5;\n\
    match (try_cast<usize>(negative)) {\n\
        some(v) => { print(9); },\n\
        none => { print(2); },\n\
    }\n\
    let positive: i64 = 7;\n\
    match (try_cast<usize>(positive)) {\n\
        some(v) => { print(v); },\n\
        none => { print(0); },\n\
    }\n\
}\n";
    assert_eq!(check_both("tn_try_cast_exact", source), "5127");
}

/// Phase 50 I4 (§5.5, **P50-07-R1/R2**): the dynamic owning `Array<T>`. Typed
/// element storage: the fifth `push` grows 4 -> 8 and must *relocate* the four
/// live elements with the Phase 37 move glue through the stored capability, then
/// release the old block; `slice`, `pop` and `clear` follow, on both backends.
/// The separate scope-drop differential covers elements with destructors.
#[test]
fn phase50_owning_array_differential() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    let source = "\
import alloc.array;\n\
\n\
function main(): void {\n\
    let write a = alloc.array.Array<i32>.new();\n\
    print(a.len());\n\
    print(a.capacity());\n\
    a.push(1);\n\
    a.push(2);\n\
    print(a.capacity());\n\
    a.push(3);\n\
    a.push(4);\n\
    a.push(5);\n\
    print(a.capacity());\n\
    print(a.slice()[0] * 10000 + a.slice()[4]);\n\
    match (a.pop()) {\n\
        some(v) => { print(v); },\n\
        none => { print(0); },\n\
    }\n\
    print(a.len());\n\
    a.clear();\n\
    print(a.capacity());\n\
    print(a.is_empty());\n\
}\n";
    assert_eq!(
        check_both("tn_phase50_owning_array", source),
        "004810005548true"
    );
}

#[test]
fn write_owned_generic_destructor_differential() {
    if !clang_available() {
        return;
    }
    let source = "\
import core.ops;\n\
struct Triple<T> { ptr: NonNull<T>, length: usize, capacity: usize }\n\
Triple<T> implements ops.Drop {\n\
    function drop(read self): void { print(self.length); }\n\
}\n\
extension<T> Triple<T> {\n\
    trusted function new(): Triple<T> {\n\
        return Triple<T>(NonNull<T>.from_address(1), 2, 3);\n\
    }\n\
}\n\
trusted function main(): void {\n\
    let write a = Triple<i32>.new();\n\
    let read borrowed = a;\n\
    print(borrowed.length);\n\
    print(7);\n\
}\n";
    assert_eq!(check_both("tn_generic_three_field_drop", source), "272");
}

#[test]
fn owning_array_drops_elements_at_scope_end() {
    if !clang_available() {
        return;
    }
    let source = r###"import alloc.array;
import alloc.allocator;
import core.ops;
struct Element { id: i32 }
Element implements ops.Drop {
function drop(read self): void { record(wrapping_cast<i64>(self.id)); }
}
struct Probe {}
Probe implements allocator.Allocator {
trusted function allocate(write self, layout: allocator.Layout): Result<NonNull<u8>, allocator.AllocError> {
let write d = allocator.DefaultAllocator();
return d.allocate(layout);
}
trusted function deallocate(write self, ptr: NonNull<u8>, layout: allocator.Layout): void {
if (layout.size == 16) { record(wrapping_cast<i64>(8)); }
if (layout.size != 0 && layout.size != 16) { record(wrapping_cast<i64>(6)); }
let write d = allocator.DefaultAllocator();
d.deallocate(ptr, layout);
}
}
function recorded_work(): void {
let write provider = Probe();
let write a = alloc.array.Array<Element>.with_allocator(provider);
a.push(Element(4));
record(wrapping_cast<i64>(9));
}

// Allocator callbacks record scalar events; application output follows cleanup.
let recorded_events: [i64; 64] = [0; 64];
let recorded_count: usize = 0;
function record(read value: i64): void {
    recorded_events[recorded_count] = value;
    recorded_count += 1;
}
function main(): void {
    recorded_work();
    let index: usize = 0;
    while (index < recorded_count) { print(recorded_events[index]); index += 1; }
}
"###;
    assert_eq!(check_both("tn_array_element_scope_drop", source), "948");
}

#[test]
fn owning_array_pop_struct_payload() {
    if !clang_available() {
        return;
    }
    let source = "\
import alloc.array;\n\
struct Item { id: i32 }\n\
extension Item { function get(read self): i32 { return self.id; } }\n\
function main(): void {\n\
    let write a = alloc.array.Array<Item>.new();\n\
    a.push(Item(7));\n\
    match (a.pop()) {\n\
        some(v) => { print(v.id); print(v.get()); },\n\
        none => { print(0); },\n\
    }\n\
}\n";
    assert_eq!(check_both("tn_array_pop_struct", source), "77");
}

#[test]
fn owning_array_resize_copyable() {
    if !clang_available() {
        return;
    }
    let source = "\
import alloc.array;\n\
function main(): void {\n\
    let write a = alloc.array.Array<i32>.new();\n\
    a.resize(3, 7);\n\
    print(a.len());\n\
    print(a.slice()[2]);\n\
    a.resize(1, 9);\n\
    print(a.len());\n\
    print(a.slice()[0]);\n\
    match (a.try_resize(6, 5)) {\n\
        Ok(n) => { print(n); },\n\
        Err(e) => { print(0); },\n\
    }\n\
    print(a.capacity());\n\
    print(a.slice()[5]);\n\
}\n";
    assert_eq!(check_both("tn_array_resize_copyable", source), "3717685");
}

#[test]
fn rc_weak_counts_and_upgrade() {
    if !clang_available() {
        return;
    }
    let source = "\
import alloc.rc;\n\
function main(): void {\n\
    let write a = alloc.rc.Rc<i32>.new(7);\n\
    print(a.strong_count());\n\
    let write b = a.clone();\n\
    print(a.strong_count());\n\
    let write w = a.downgrade();\n\
    print(a.weak_count());\n\
    let up = w.upgrade();\n\
    print(a.strong_count());\n\
}\n";
    assert_eq!(check_both("tn_rc_weak_counts", source), "1213");
}

#[test]
fn rc_weak_drops_value_before_block() {
    if !clang_available() {
        return;
    }
    let source = "\
import alloc.rc;\n\
import core.ops;\n\
struct Handle { id: i32 }\n\
Handle implements ops.Drop { function drop(read self): void { print(self.id); } }\n\
function make(): alloc.rc.Weak<Handle> {\n\
    let write a = alloc.rc.Rc<Handle>.new(Handle(7));\n\
    return a.downgrade();\n\
}\n\
function main(): void {\n\
    let write w = make();\n\
    print(w.strong_count());\n\
    let up = w.upgrade();\n\
    print(w.weak_count());\n\
}\n";
    assert_eq!(check_both("tn_rc_weak_lifecycle", source), "701");
}

#[test]
fn rc_weak_releases_origin_block() {
    if !clang_available() {
        return;
    }
    let source = r###"import alloc.rc;
import alloc.allocator;
import core.ops;
struct Handle { id: i32 }
Handle implements ops.Drop { function drop(read self): void { record(wrapping_cast<i64>(self.id)); } }
struct Probe {}
Probe implements allocator.Allocator {
trusted function allocate(write self, layout: allocator.Layout): Result<NonNull<u8>, allocator.AllocError> {
let write d = allocator.DefaultAllocator();
return d.allocate(layout);
}
trusted function deallocate(write self, ptr: NonNull<u8>, layout: allocator.Layout): void {
record(wrapping_cast<i64>(layout.size));
let write d = allocator.DefaultAllocator();
d.deallocate(ptr, layout);
}
}
function recorded_work(): void {
let write provider = Probe();
let write a = alloc.rc.Rc<Handle>.with_allocator(provider, Handle(4));
let write w = a.downgrade();
}

// Allocator callbacks record scalar events; application output follows cleanup.
let recorded_events: [i64; 64] = [0; 64];
let recorded_count: usize = 0;
function record(read value: i64): void {
    recorded_events[recorded_count] = value;
    recorded_count += 1;
}
function main(): void {
    recorded_work();
    let index: usize = 0;
    while (index < recorded_count) { print(recorded_events[index]); index += 1; }
}
"###;
    assert_eq!(check_both("tn_rc_weak_origin", source), "424");
}

#[test]
fn arc_weak_counts_and_upgrade() {
    if !clang_available() {
        return;
    }
    let source = "\
import alloc.arc;\n\
function main(): void {\n\
    let write a = alloc.arc.Arc<i32>.new(7);\n\
    print(a.strong_count());\n\
    let write b = a.clone();\n\
    print(a.strong_count());\n\
    let write w = a.downgrade();\n\
    print(a.weak_count());\n\
    let up = w.upgrade();\n\
    print(a.strong_count());\n\
}\n";
    assert_eq!(check_both("tn_arc_weak_counts", source), "1213");
}

#[test]
fn arc_deref_and_provenance_differential() {
    // Phase 50 I4 (§5.4): `deref` reads the payload, `is_unique`/
    // `strong_count`/`weak_count` observe the atomic counts, and `allocator()`
    // reconstructs the capability that allocated the block — a zero-size
    // allocation round-trip (§5.1 invariant 5) proves the reconstruction.
    // `get_mut(write self) -> write T?` is absent: without the §4.3
    // return-access spelling its payload binding is an owned value whose
    // destructor runs on the borrowed view; the spelling landed at Phase 41
    // rev 8, and `rc_arc_get_mut_view_differential` covers `get_mut`.
    if !clang_available() {
        return;
    }
    let source = "\
import alloc.arc;\n\
import alloc.allocator;\n\
function layout_of(size: usize, align: usize): alloc.allocator.Layout {\n\
    match (alloc.allocator.Layout.new(size, align)) {\n\
        Ok(l) => { return l; },\n\
        Err(_) => { return alloc.allocator.Layout.of<u8>(); },\n\
    }\n\
}\n\
function main(): void {\n\
    let write a = alloc.arc.Arc<i32>.new(7);\n\
    print(a.deref());\n\
    print(a.is_unique());\n\
    let write b = a.clone();\n\
    print(a.is_unique());\n\
    print(a.strong_count());\n\
    print(b.deref());\n\
    let write w = a.downgrade();\n\
    print(w.weak_count());\n\
    let write prov = a.allocator();\n\
    let layout = layout_of(0, 1);\n\
    match (prov.allocate(layout)) {\n\
        Ok(p) => { prov.deallocate(p, layout); print(3); },\n\
        Err(e) => { print(4); },\n\
    }\n\
}\n";
    assert_eq!(
        check_both("tn_arc_deref_provenance", source),
        "7truefalse2713"
    );
}

#[test]
fn rc_arc_get_mut_view_differential() {
    // Phase 50 I4 (§5.3/§5.4) with the Phase 41 rev 8 view form: the
    // uniqueness-gated `get_mut` yields `some` only while the handle is the
    // unique owner (`strong == 1 && weak == 0`), and the yielded payload is a
    // *view* — never dropped — so the droppable pointee drops exactly once,
    // through the container. Without the view form each `some(v)` binding would
    // run the payload's destructor on borrowed storage.
    if !clang_available() {
        return;
    }
    let source = "\
import alloc.rc;\n\
import alloc.arc;\n\
import core.ops;\n\
struct Handle { id: i32 }\n\
Handle implements ops.Drop { function drop(read self): void { print(self.id); } }\n\
function main(): void {\n\
    let write r = alloc.rc.Rc<Handle>.new(Handle(4));\n\
    match (r.get_mut()) {\n\
        some(v) => { print(v.id); },\n\
        none => { print(0); },\n\
    }\n\
    let write r2 = r.clone();\n\
    match (r.get_mut()) {\n\
        some(v) => { print(9); },\n\
        none => { print(1); },\n\
    }\n\
    let write a = alloc.arc.Arc<Handle>.new(Handle(5));\n\
    match (a.get_mut()) {\n\
        some(v) => { print(v.id); },\n\
        none => { print(0); },\n\
    }\n\
    print(2);\n\
}\n";
    // Phase 16: the `Rc`/`Arc` handles drop in reverse declaration order.
    assert_eq!(check_both("tn_rc_arc_get_mut", source), "415254");
}

#[test]
fn array_borrowed_access_differential() {
    // Phase 50 I4 (§5.5) with the Phase 41 rev 8 view form: `get` is the
    // bounds-checked borrowed read and `iter` the borrowed cursor. Both yield
    // *views*, so the element bindings own nothing and the array's own drop
    // glue releases each element exactly once — the droppable element type
    // makes a leak or a double drop visible in the output.
    if !clang_available() {
        return;
    }
    let source = "\
import alloc.array;\n\
import core.ops;\n\
struct Item { id: i32 }\n\
Item implements ops.Drop { function drop(read self): void { print(self.id); } }\n\
function main(): void {\n\
    let write a = alloc.array.Array<Item>.new();\n\
    a.push(Item(4));\n\
    a.push(Item(5));\n\
    a.push(Item(6));\n\
    match (a.get(1)) {\n\
        some(v) => { print(v.id); },\n\
        none => { print(0); },\n\
    }\n\
    match (a.get(9)) {\n\
        some(v) => { print(9); },\n\
        none => { print(1); },\n\
    }\n\
    for v of a.iter() {\n\
        print(v.id);\n\
    }\n\
    let write it = a.iter();\n\
    while (let x = it.next()) {\n\
        print(x.id);\n\
    }\n\
    print(7);\n\
}\n";
    // Phase 16 (settled 2026-10-07): members drop in reverse declaration order.
    assert_eq!(check_both("tn_array_access", source), "514564567654");
}

#[test]
fn string_slice_byte_access_differential() {
    // Phase 50 I4 (§5.6): the byte-bounded `get`/`slice` accessors of a
    // validated `StringSlice`. `get` reads a byte (including a continuation byte
    // inside a multi-byte sequence) and is `none` out of bounds; `slice` yields a
    // borrowing sub-view only when both ends lie on UTF-8 character boundaries,
    // so a range that would split a sequence is rejected rather than returned
    // unvalidated. The `String` chain (`as_slice` -> `slice`/`get`) is covered
    // too, since the owning type re-exposes only this validated view.
    if !clang_available() {
        return;
    }
    let source = "\
import alloc.string;\n\
function main(): void {\n\
    let v = try alloc.string.StringSlice.from_utf8([0x68, 0x69, 0xC3, 0xA9]) else { print(9); return; };\n\
    match (v.get(0)) { some(b) => { print(b); }, none => { print(0); }, }\n\
    match (v.get(3)) { some(b) => { print(b); }, none => { print(0); }, }\n\
    match (v.get(4)) { some(b) => { print(b); }, none => { print(0); }, }\n\
    match (v.slice(0, 2)) { some(w) => { print(w.len()); }, none => { print(0); }, }\n\
    match (v.slice(2, 4)) { some(w) => { print(w.len()); }, none => { print(0); }, }\n\
    match (v.slice(1, 3)) { some(w) => { print(w.len()); }, none => { print(0); }, }\n\
    match (v.slice(0, 9)) { some(w) => { print(w.len()); }, none => { print(0); }, }\n\
    match (v.slice(4, 4)) { some(w) => { print(w.len()); }, none => { print(0); }, }\n\
    let write s = alloc.string.String.new();\n\
    s.push_str(v);\n\
    let sv = s.as_slice();\n\
    match (sv.slice(2, 4)) { some(w) => { print(w.len()); }, none => { print(0); }, }\n\
    match (sv.get(2)) { some(b) => { print(b); }, none => { print(0); }, }\n\
}\n";
    assert_eq!(
        check_both("tn_string_slice_bytes", source),
        "1041690220002195"
    );
}

#[test]
fn equatable_comparable_self_parameter_differential() {
    // Phase 50 §3.2/§3.5: a protocol method whose parameter is `Self`
    // (`Equatable.equals`, `Comparable.compare`) resolves through the
    // receiver's substitution — both for a concrete receiver and through a
    // `T: I` static bound, which previously mismatched the bound's own type
    // (`expected `T`, found `T``).
    if !clang_available() {
        return;
    }
    let source = "\
import core.cmp;\n\
struct P { x: i32 }\n\
P implements cmp.Equatable, cmp.Comparable {\n\
    function equals(read self, read other: Self): bool {\n\
        return self.x == other.x;\n\
    }\n\
    function compare(read self, read other: Self): cmp.Ordering {\n\
        if (self.x < other.x) { return cmp.Ordering.Less; }\n\
        if (self.x > other.x) { return cmp.Ordering.Greater; }\n\
        return cmp.Ordering.Equal;\n\
    }\n\
}\n\
function same<T: cmp.Equatable>(read a: T, read b: T): bool {\n\
    return a.equals(b);\n\
}\n\
function rank<T: cmp.Comparable>(read a: T, read b: T): cmp.Ordering {\n\
    return a.compare(b);\n\
}\n\
function main(): void {\n\
    print(P(7).equals(P(7)));\n\
    print(P(7).equals(P(8)));\n\
    print(same(P(3), P(3)));\n\
    match (rank(P(3), P(4))) {\n\
        .Less => { print(1); },\n\
        .Equal => { print(2); },\n\
        .Greater => { print(3); },\n\
    }\n\
}\n";
    assert_eq!(
        check_both("tn_self_param_protocols", source),
        "truefalsetrue1"
    );
}

#[test]
fn primitive_implementer_differential() {
    // Phase 50 §3.5: the shipped primitive implementer set resolves from both
    // call forms — the concrete value receiver (including an unannotated
    // integer literal, defaulted to `i32` before method lookup) and the
    // `T: Equatable` static bound, whose monomorphized body and itable
    // trampoline carry the receiver as the scalar rather than a nominal struct.
    if !clang_available() {
        return;
    }
    let source = "\
import core.cmp;\n\
function same<T: cmp.Equatable>(read a: T, read b: T): bool {\n\
    return a.equals(b);\n\
}\n\
function main(): void {\n\
    let x = 7;\n\
    let y = 8;\n\
    print(x.equals(y));\n\
    print(x.equals(x));\n\
    print(same(x, y));\n\
    print(same(x, x));\n\
}\n";
    assert_eq!(
        check_both("tn_primitive_implementers", source),
        "falsetruefalsetrue"
    );
}

#[test]
fn primitive_hashable_differential() {
    // Phase 50 §3.5: the shipped scalar `Hashable` implementer set, exercised
    // through a `T: Hashable` bound so the concrete `DefaultHasher` is passed
    // into a `write hasher: Hasher` parameter from inside a generic body (the
    // interface-argument coercion the 2026-09-29 slice fixed). `digest(-7)` is
    // non-zero, which proves the hasher was written through rather than
    // silently discarded, and `digest(7)` differs from `digest(-7)` because every
    // integer width reaches the hasher with its whole value (A50-owning-storage-07:
    // both used to collapse to a sign bit, `1099511628211` and `0`); signed zero is
    // canonicalized so `-0.0` and `0.0` agree on `equals` and on the digest.
    if !clang_available() {
        return;
    }
    let source = "\
import core.hash;\n\
import core.cmp;\n\
function digest<T: hash.Hashable>(read value: T): u64 {\n\
    let write h = hash.DefaultHasher(0);\n\
    value.hash(h);\n\
    return h.finish();\n\
}\n\
function main(): void {\n\
    print(digest(-7));\n\
    print(digest(7));\n\
    let z: f64 = 0.0;\n\
    let nz: f64 = -0.0;\n\
    print(z.equals(nz));\n\
    print(digest(z) == digest(nz));\n\
    let a: i32 = 3;\n\
    let b: i32 = 3;\n\
    print(a.equals(b));\n\
    print(digest(a) == digest(b));\n\
    let u: usize = 5;\n\
    let v: usize = 5;\n\
    print(u.equals(v));\n\
    print(digest(u) == digest(v));\n\
    let t: bool = true;\n\
    print(digest(t) == digest(t));\n\
}\n";
    assert_eq!(
        check_both("tn_primitive_hashable", source),
        "1429365116802315393162795466truetruetruetruetruetruetrue"
    );
}

#[test]
fn default_hasher_new_differential() {
    // Phase 50 §3.5: `DefaultHasher.new()` is the associated-function spelling
    // (Phase 48 rev 9) for the v1 zero state. It agrees with the positional
    // `DefaultHasher(0)` construction, and a `new()`-constructed hasher serves
    // a `value.hash(hasher)` call through a `T: Hashable` bound. This is the
    // runtime half of `tests/layers/core_default_hasher_new.tn`.
    if !clang_available() {
        return;
    }
    let source = "\
import core.hash;\n\
function digest<T: hash.Hashable>(read value: T): u64 {\n\
    let write h = hash.DefaultHasher.new();\n\
    value.hash(h);\n\
    return h.finish();\n\
}\n\
function main(): void {\n\
    let write a = hash.DefaultHasher.new();\n\
    let write b = hash.DefaultHasher(0);\n\
    print(a.finish() == b.finish());\n\
    a.write_u64(7);\n\
    b.write_u64(7);\n\
    print(a.finish() == b.finish());\n\
    print(digest(3) == digest(3));\n\
    let x: i32 = 3;\n\
    let write c = hash.DefaultHasher.new();\n\
    x.hash(c);\n\
    let write d = hash.DefaultHasher(0);\n\
    x.hash(d);\n\
    print(c.finish() == d.finish());\n\
}\n";
    assert_eq!(
        check_both("tn_default_hasher_new", source),
        "truetruetruetrue"
    );
}

#[test]
fn hashable_satisfies_equatable_bound_differential() {
    // Phase 50 §3.5 (P50-08-R7): one `implements Hashable` block satisfies a
    // `T: Equatable` bound through contract flattening. This is the runtime
    // half of `tests/layers/hashable_satisfies_equatable_bound.tn`.
    if !clang_available() {
        return;
    }
    let source = "\
import core.hash;\n\
import core.cmp;\n\
struct Q {\n\
    x: i32,\n\
}\n\
Q implements hash.Hashable {\n\
    function equals(read self, read other: Self): bool {\n\
        return self.x == other.x;\n\
    }\n\
    function hash(read self, write hasher: hash.Hasher): void {\n\
        hasher.write_i32(self.x);\n\
    }\n\
}\n\
function same<T: cmp.Equatable>(read a: T, read b: T): bool {\n\
    return a.equals(b);\n\
}\n\
function main(): void {\n\
    let a = Q(1);\n\
    let b = Q(1);\n\
    let c = Q(2);\n\
    print(same(a, b));\n\
    print(same(a, c));\n\
}\n";
    assert_eq!(
        check_both("tn_hashable_equatable_bound", source),
        "truefalse"
    );
}

#[test]
fn char_hashable_differential() {
    // Phase 50 §3.5: `char implements Hashable`. A `char` cannot name its
    // scalar value — no `char` -> integer/byte conversion exists and Phase 52
    // `try_cast` admits only numeric sources — so the block discriminates
    // through ordered comparisons into ranges that drive distinct `write_u64`
    // constants (`write_u64` xors the full value, so distinct ranges digest
    // distinctly). This is the runtime half of `tests/layers/hash_char.tn`.
    if !clang_available() {
        return;
    }
    let source = "\
import core.hash;\n\
import core.cmp;\n\
function digest<T: hash.Hashable>(read value: T): u64 {\n\
    let write h = hash.DefaultHasher(0);\n\
    value.hash(h);\n\
    return h.finish();\n\
}\n\
function main(): void {\n\
    let a: char = 'a';\n\
    let b: char = 'a';\n\
    print(a.equals(b));\n\
    print(digest(a) == digest(b));\n\
    let c: char = 'A';\n\
    print(a.equals(c));\n\
    print(digest(a) == digest(c));\n\
    let d: char = '0';\n\
    print(digest(c) == digest(d));\n\
    let e1: char = 'é';\n\
    let e2: char = 'é';\n\
    print(e1.equals(e2));\n\
    print(digest(e1) == digest(e2));\n\
    print(digest(a) == digest(e1));\n\
    let f: char = '中';\n\
    print(digest(e1) == digest(f));\n\
    print(digest(f) == digest(f));\n\
}\n";
    assert_eq!(
        check_both("tn_char_hashable", source),
        "truetruefalsefalsefalsetruetruefalsefalsetrue"
    );
}

#[test]
fn collections_map_differential() {
    // Phase 50 §5.8: the v1 `Map<K, V>` over the §3.5 `Hashable` key. The five
    // inserts cross the initial capacity of 4, so growth relocates the live
    // entries; re-inserting a key drops the replaced entry and `remove` drops
    // the removed one, both exactly once; the borrowed `keys`/`values`/`iter`
    // cursors yield views in slot order, and the destructor drops the four live
    // entries once at scope end.
    if !clang_available() {
        return;
    }
    let source = "\
import alloc.collections;\n\
import core.hash;\n\
import core.cmp;\n\
import core.ops;\n\
struct Handle {\n\
    id: i32,\n\
}\n\
Handle implements ops.Drop {\n\
    function drop(read self): void {\n\
        print(self.id);\n\
    }\n\
}\n\
function main(): void {\n\
    let write m = alloc.collections.Map<i32, Handle>.new();\n\
    m.insert(1, Handle(10));\n\
    m.insert(2, Handle(20));\n\
    m.insert(3, Handle(30));\n\
    m.insert(4, Handle(40));\n\
    m.insert(5, Handle(50));\n\
    print(m.len());\n\
    print(m.contains_key(3));\n\
    print(m.contains_key(9));\n\
    m.insert(3, Handle(31));\n\
    match (m.get(3)) {\n\
        some(v) => {\n\
            print(v.id);\n\
        },\n\
        none => {\n\
            print(0);\n\
        },\n\
    }\n\
    print(m.remove(1));\n\
    print(m.remove(1));\n\
    print(m.len());\n\
    for k of m.keys() {\n\
        print(k);\n\
    }\n\
    for v of m.values() {\n\
        print(v.id);\n\
    }\n\
    for e of m.iter() {\n\
        print(e.key);\n\
        print(e.value.id);\n\
    }\n\
    print(99);\n\
}\n";
    assert_eq!(
        check_both("tn_collections_map", source),
        // Phase 16 (settled 2026-10-07): members drop in reverse declaration order.
        "5truefalse303110truefalse45234502031405502203314409940312050"
    );
}

#[test]
fn collections_set_differential() {
    // Phase 50 §5.8: the v1 `Set<T>` over the §3.5 `Hashable` element. The fifth
    // insert crosses the initial capacity of 4 (growth relocates the live
    // entries); a duplicate insert reports `false` without disturbing the set;
    // `remove` drops the removed element and closes the gap with the last live
    // one; `iter` yields views in slot order; and the `with_capacity`/`try_new`
    // constructor spellings of the §5.1 split are exercised.
    if !clang_available() {
        return;
    }
    let source = "\
import alloc.collections;\n\
import core.hash;\n\
import core.cmp;\n\
import core.ops;\n\
function main(): void {\n\
    let write s = alloc.collections.Set<i32>.new();\n\
    print(s.insert(1));\n\
    print(s.insert(2));\n\
    print(s.insert(3));\n\
    print(s.insert(4));\n\
    print(s.insert(5));\n\
    print(s.insert(3));\n\
    print(s.len());\n\
    print(s.contains(4));\n\
    print(s.contains(9));\n\
    print(s.remove(1));\n\
    print(s.remove(1));\n\
    print(s.len());\n\
    for v of s.iter() {\n\
        print(v);\n\
    }\n\
    let write t = alloc.collections.Set<i32>.with_capacity(2);\n\
    print(t.is_empty());\n\
    print(t.capacity());\n\
    t.insert(7);\n\
    print(t.contains(7));\n\
    match (alloc.collections.Set<i32>.try_new()) {\n\
        Ok(u) => {\n\
            print(u.len());\n\
        },\n\
        Err(e) => {\n\
            print(9);\n\
        },\n\
    }\n\
    print(99);\n\
}\n";
    assert_eq!(
        check_both("tn_collections_set", source),
        "truetruetruetruetruefalse5truefalsetruefalse45234true2true099"
    );
}

#[test]
fn string_hashable_differential() {
    // Phase 50 §3.5: the string half of the v1 implementer set. Two views of the
    // same bytes are equal and hash alike, an owning `String` and its view agree
    // on both, and `String` is usable as a `Map` key — the lookup key is a
    // distinct allocation with equal bytes, so the map compares by content.
    if !clang_available() {
        return;
    }
    let source = "\
import alloc.string;\n\
import alloc.collections;\n\
import core.hash;\n\
import core.cmp;\n\
function main(): void {\n\
    match (alloc.string.StringSlice.from_utf8([0x61, 0x62])) {\n\
        Ok(a) => {\n\
            match (alloc.string.StringSlice.from_utf8([0x61, 0x62])) {\n\
                Ok(b) => {\n\
                    print(a.equals(b));\n\
                    let write h1 = hash.DefaultHasher(0);\n\
                    let write h2 = hash.DefaultHasher(0);\n\
                    a.hash(h1);\n\
                    b.hash(h2);\n\
                    print(h1.finish() == h2.finish());\n\
                    let sa = a.to_string();\n\
                    let sb = b.to_string();\n\
                    print(sa.equals(sb));\n\
                    let write h3 = hash.DefaultHasher(0);\n\
                    sa.hash(h3);\n\
                    print(h3.finish() == h1.finish());\n\
                    let write m = alloc.collections.Map<alloc.string.String, i32>.new();\n\
                    m.insert(sa, 10);\n\
                    print(m.contains_key(sb));\n\
                    match (m.get(sb)) {\n\
                        some(v) => {\n\
                            print(v);\n\
                        },\n\
                        none => {\n\
                            print(0);\n\
                        },\n\
                    }\n\
                },\n\
                Err(e) => {\n\
                    print(8);\n\
                },\n\
            }\n\
        },\n\
        Err(e) => {\n\
            print(9);\n\
        },\n\
    }\n\
}\n";
    assert_eq!(
        check_both("tn_string_hashable", source),
        "truetruetruetruetrue10"
    );
}

#[test]
fn scalar_comparable_differential() {
    // Phase 50 §3.2/§3.5: the `Comparable` half of the v1 scalar implementer
    // set, in both call forms (concrete receiver and `T: Comparable` bound):
    // integer Less/Greater, `char` by code point, float `Equal` on equal values,
    // and `false < true` for `bool`.
    if !clang_available() {
        return;
    }
    let source = "\
import core.cmp;\n\
function rank<T: cmp.Comparable>(read a: T, read b: T): cmp.Ordering {\n\
    return a.compare(b);\n\
}\n\
function show(value: cmp.Ordering): void {\n\
    match (value) {\n\
        .Less => {\n\
            print(1);\n\
        },\n\
        .Equal => {\n\
            print(2);\n\
        },\n\
        .Greater => {\n\
            print(3);\n\
        },\n\
    }\n\
}\n\
function main(): void {\n\
    let x: i32 = 3;\n\
    let y: i32 = 5;\n\
    show(x.compare(y));\n\
    show(rank(y, x));\n\
    let c: char = 'a';\n\
    let d: char = 'b';\n\
    show(c.compare(d));\n\
    let f: f64 = 2.0;\n\
    let g: f64 = 2.0;\n\
    show(f.compare(g));\n\
    let t: bool = true;\n\
    let u: bool = false;\n\
    show(t.compare(u));\n\
    let s: usize = 9;\n\
    let r: usize = 4;\n\
    show(rank(s, r));\n\
}\n";
    assert_eq!(check_both("tn_scalar_comparable", source), "131233");
}

#[test]
fn result_void_payload_differential() {
    // Phase 50 §6.3: a `Result<void, E>` signature (`Flush<E>::flush`) with the
    // failure arm constructed and the unit payload bound in a `match`. The unit
    // payload is an unused byte in the aggregate and in the local declaration on
    // both backends, so the C and LLVM paths agree. (A unit-payload *success*
    // still has no source spelling: `()` is the empty tuple type, and typing it
    // as the unit value perturbs unrelated programs.)
    if !clang_available() {
        return;
    }
    let source = "\
import core.io;\n\
import core.result;\n\
struct P {\n\
    n: i32,\n\
}\n\
struct Q {\n\
    n: i32,\n\
}\n\
P implements io.Flush<io.IoError> {\n\
    function flush(write self): Result<void, io.IoError> {\n\
        print(3);\n\
        return Err(io.IoError.Interrupted);\n\
    }\n\
}\n\
Q implements io.Flush<io.IoError> {\n\
    function flush(write self): Result<void, io.IoError> {\n\
        print(4);\n\
        return Ok(());\n\
    }\n\
}\n\
function main(): void {\n\
    match (P(0).flush()) {\n\
        Ok(v) => {\n\
            print(1);\n\
        },\n\
        Err(e) => {\n\
            print(2);\n\
        },\n\
    }\n\
    match (Q(0).flush()) {\n\
        Ok(v) => {\n\
            print(1);\n\
        },\n\
        Err(e) => {\n\
            print(2);\n\
        },\n\
    }\n\
}\n";
    assert_eq!(check_both("tn_result_void_payload", source), "3241");
}

#[test]
fn core_encoding_codec_differential() {
    // Phase 50 §6.3: the `core.encoding` codec protocols. A user codec implements
    // `DecodeCodec<DecodeError, Bytes>` (the domain marker is a static
    // constraint), a concrete call drives it, and the step/status/error surfaces
    // are exercised. `DecodeError` and `EncodeError` share variant names in one
    // module, which the resolver now tolerates (the first binding stands).
    if !clang_available() {
        return;
    }
    let source = "\
import core.encoding;\n\
import core.result;\n\
struct Echo {\n\
    seen: usize,\n\
}\n\
Echo implements encoding.DecodeCodec<encoding.DecodeError, encoding.Bytes> {\n\
    function decode(write self, read input: Slice<u8>, write output: Slice<u8>, final: bool): Result<encoding.DecodeStep, encoding.DecodeError> {\n\
        self.seen = self.seen + 1;\n\
        print(3);\n\
        return Err(encoding.DecodeError.IncompleteInput);\n\
    }\n\
}\n\
function main(): void {\n\
    let write codec = Echo(0);\n\
    let __owner_input: [u8] = [1, 2]; let input: Slice<u8> = __owner_input;\n\
    let __owner_output: [u8] = [0, 0]; let output: Slice<u8> = __owner_output;\n\
    match (codec.decode(input, output, true)) {\n\
        Ok(step) => {\n\
            print(step.consumed);\n\
        },\n\
        Err(e) => {\n\
            match (e) {\n\
                .InvalidInput => {\n\
                    print(1);\n\
                },\n\
                .IncompleteInput => {\n\
                    print(2);\n\
                },\n\
                .OutputTooSmall => {\n\
                    print(4);\n\
                },\n\
                .Unsupported => {\n\
                    print(5);\n\
                },\n\
            }\n\
        },\n\
    }\n\
    match (encoding.DecodeStatus.NeedOutput) {\n\
        .Continue => {\n\
            print(6);\n\
        },\n\
        .NeedInput => {\n\
            print(7);\n\
        },\n\
        .NeedOutput => {\n\
            print(8);\n\
        },\n\
        .Finished => {\n\
            print(9);\n\
        },\n\
    }\n\
    print(codec.seen);\n\
}\n";
    assert_eq!(check_both("tn_core_encoding_codec", source), "3281");
}

#[test]
fn core_io_reader_writer_differential() {
    // Phase 50 §6.3: the `core.io` borrowed byte protocols on a concrete receiver.
    // `Reader`/`Writer`'s required methods are the v1 spellings
    // `read_bytes`/`write_bytes` (§6.3.2's `read`/`write` are the reserved
    // receiver-access qualifiers); the `*_vectored` members keep the spec's names.
    if !clang_available() {
        return;
    }
    let source = "\
import core.io;\n\
import core.result;\n\
struct Store {\n\
    reads: usize,\n\
    writes: usize,\n\
}\n\
Store implements io.Reader<io.IoError> {\n\
    function read_bytes(write self, write buffer: Slice<u8>): Result<usize, io.IoError> {\n\
        self.reads = self.reads + 1;\n\
        return Ok(2);\n\
    }\n\
    function read_vectored(write self, write buffers: Slice<Slice<u8>>): Result<usize, io.IoError> {\n\
        return Ok(7);\n\
    }\n\
}\n\
Store implements io.Writer<io.IoError> {\n\
    function write_bytes(write self, read data: Slice<u8>): Result<usize, io.IoError> {\n\
        self.writes = self.writes + 1;\n\
        return Ok(1);\n\
    }\n\
    function write_vectored(write self, read buffers: Slice<Slice<u8>>): Result<usize, io.IoError> {\n\
        return Ok(5);\n\
    }\n\
}\n\
function main(): void {\n\
    let write s = Store(0, 0);\n\
    let __owner_buffer: [u8] = [0, 0]; let buffer: Slice<u8> = __owner_buffer;\n\
    match (s.read_bytes(buffer)) {\n\
        Ok(n) => {\n\
            print(n);\n\
        },\n\
        Err(e) => {\n\
            print(9);\n\
        },\n\
    }\n\
    let __e0 = [1]; let __e1 = [2]; let __v0: Slice<u8> = __e0; let __v1: Slice<u8> = __e1; let __owner_buffers: [Slice<u8>] = [__v0, __v1]; let buffers: Slice<Slice<u8>> = __owner_buffers;\n\
    match (s.read_vectored(buffers)) {\n\
        Ok(n) => {\n\
            print(n);\n\
        },\n\
        Err(e) => {\n\
            print(9);\n\
        },\n\
    }\n\
    let __owner_data: [u8] = [1, 2, 3]; let data: Slice<u8> = __owner_data;\n\
    match (s.write_bytes(data)) {\n\
        Ok(n) => {\n\
            print(n);\n\
        },\n\
        Err(e) => {\n\
            print(9);\n\
        },\n\
    }\n\
    let __e2 = [1]; let __e3 = [2]; let __v2: Slice<u8> = __e2; let __v3: Slice<u8> = __e3; let __owner_more: [Slice<u8>] = [__v2, __v3]; let more: Slice<Slice<u8>> = __owner_more;\n\
    match (s.write_vectored(more)) {\n\
        Ok(n) => {\n\
            print(n);\n\
        },\n\
        Err(e) => {\n\
            print(9);\n\
        },\n\
    }\n\
    print(s.reads);\n\
    print(s.writes);\n\
}\n";
    assert_eq!(check_both("tn_core_io_reader_writer", source), "271511");
}
#[test]
fn core_io_completion_differential() {
    // Phase 50 §6.3.3: the allocation-free completion algorithms drive a
    // partially-completing provider to completion through bounded sub-views, so
    // the same fixture the language suite runs is compared across both backends.
    if !clang_available() {
        return;
    }
    let source = include_str!("../../../tests/layers/core_io_completion.tn");
    assert_eq!(
        check_both("tn_core_io_completion", source),
        "42423342231316"
    );
}

#[test]
fn address_of_projection_differential() {
    // Phase 40 rev 7: §6.3.3's sub-view needs the interior address of a borrowed
    // buffer, and `address_of` on a *projected place* used to take the address of a
    // materialized copy. A direct field, a nested field path, and an indexed
    // element are all real places on both backends.
    if !clang_available() {
        return;
    }
    let source = include_str!("../../../tests/trusted/address_of_projection.tn");
    assert_eq!(check_both("tn_address_of_projection", source), "7855");
}

#[test]
fn alloc_io_buffer_differential() {
    // Phase 50 §6.3.1: the owning byte buffer, the uninitialized-capacity
    // write-region token (written only inside a trusted provider boundary and
    // committed by exactly the bytes it initialized), and the owned-buffer
    // write_buf completion over the shared Writer protocol.
    if !clang_available() {
        return;
    }
    let source = include_str!("../../../tests/layers/alloc_io_buffer.tn");
    assert_eq!(check_both("tn_alloc_io_buffer", source), "803733");
}

#[test]
fn projected_place_by_ref_differential() {
    // A by-reference receiver or argument must be a *place*: a write-self method
    // call (or a write parameter) on a projected place (x.field, x.a.b) used to
    // be handed a copy, so the callee wrote into the copy.
    if !clang_available() {
        return;
    }
    let source = include_str!("../../../tests/layers/projected_place_by_ref.tn");
    assert_eq!(check_both("tn_projected_place_by_ref", source), "4613");
}

#[test]
fn alloc_io_buffered_differential() {
    // Phase 50 §6.3.1: the buffered adapters. BufReader refills an owned
    // buffer from a partial inner reader and serves a short read; BufWriter
    // coalesces two small writes into one flush.
    if !clang_available() {
        return;
    }
    let source = include_str!("../../../tests/layers/alloc_io_buffered.tn");
    assert_eq!(check_both("tn_alloc_io_buffered", source), "2102340044");
}

#[test]
fn const_generic_call_differential() {
    // Phase 54 §27: the const-generic call path (`f<i32, 3>` and `f<i32, 4>`)
    // compiles and runs with identical output on both backends — no instance
    // collision in codegen. The instances' *distinctness* is pinned by the `ty`
    // registry tests; observing a behaviour that depends on `N` needs `when` /
    // const-as-value, which is not landed.
    if !clang_available() {
        return;
    }
    let source = include_str!("../../../tests/codegen/const_generic_identity.tn");
    assert_eq!(check_both("const_generic_call", source), "3");
}

#[test]
fn fixed_array_literal_differential() {
    // Phase 54 §2.6 item 1 / Review Focus 1: a fixed-array literal must stay a
    // fixed array (not lower to a slice) through codegen on both backends.
    if !clang_available() {
        return;
    }
    let source = include_str!("../../../tests/arrays/fixed_array_literal.tn");
    assert_eq!(check_both("fixed_array_literal", source), "6");
}

#[test]
fn fixed_array_slice_differential() {
    // Phase 54 §2.8 item 3: an array range projection is an explicit `Slice<T>`
    // view of the array's storage, built identically on both backends.
    if !clang_available() {
        return;
    }
    let source = include_str!("../../../tests/arrays/fixed_array_slice.tn");
    assert_eq!(check_both("fixed_array_slice", source), "5");
}

#[test]
fn fixed_array_drop_differential() {
    // Phase 54 §2.7: a `[NeedsDrop; N]` value is moved as a whole aggregate,
    // indexed, and dropped; both backends agree.
    if !clang_available() {
        return;
    }
    let source = include_str!("../../../tests/arrays/fixed_array_drop.tn");
    assert_eq!(check_both("fixed_array_drop", source), "x");
}

#[test]
fn fixed_array_gc_differential() {
    // Phase 54 §2.7 item 5: a fixed array's managed elements stay live across a
    // collection (`TN_GC_THRESHOLD=1` collects on every allocation).
    if !clang_available() {
        return;
    }
    let source = include_str!("../../../tests/arrays/fixed_array_gc.tn");
    assert_eq!(
        check_both_env("fixed_array_gc", source, &[("TN_GC_THRESHOLD", "1")]),
        "x"
    );
}

#[test]
fn fixed_array_nested_differential() {
    // Phase 54 §2.6/§2.9: a nested fixed array (`[[T; N]; M]`) is a first-class
    // value whose literal builds aggregates all the way down.
    if !clang_available() {
        return;
    }
    let source = include_str!("../../../tests/arrays/fixed_array_nested.tn");
    assert_eq!(check_both("fixed_array_nested", source), "4");
}

#[test]
fn fixed_array_of_structs_differential() {
    // Phase 54 §2.9 item 3: a fixed array of aggregate (struct) elements.
    if !clang_available() {
        return;
    }
    let source = include_str!("../../../tests/arrays/fixed_array_of_structs.tn");
    assert_eq!(check_both("fixed_array_of_structs", source), "4");
}

#[test]
fn fixed_array_field_differential() {
    // Phase 54 §2.9 item 3: a fixed array as a struct field.
    if !clang_available() {
        return;
    }
    let source = include_str!("../../../tests/arrays/fixed_array_field.tn");
    assert_eq!(check_both("fixed_array_field", source), "3");
}

#[test]
fn fixed_array_abi_differential() {
    // Phase 54 §2.9 item 3: a fixed array as an ABI-correct parameter/return.
    if !clang_available() {
        return;
    }
    let source = include_str!("../../../tests/arrays/fixed_array_abi.tn");
    assert_eq!(check_both("fixed_array_abi", source), "15");
}

#[test]
fn fixed_array_instances_differential() {
    // Phase 54 §2.3 item 5 / §2.9 item 3: two const-differing instances with an
    // `N`-length array field — distinct layout/symbols, no shared storage.
    if !clang_available() {
        return;
    }
    let source = include_str!("../../../tests/arrays/fixed_array_instances.tn");
    assert_eq!(check_both("fixed_array_instances", source), "34");
}

#[test]
fn fixed_array_len_differential() {
    // Phase 54 §2.8 item 4: `Array<T, N>.len()` is the compile-time constant `N`.
    if !clang_available() {
        return;
    }
    let source = include_str!("../../../tests/arrays/fixed_array_len.tn");
    assert_eq!(check_both("fixed_array_len", source), "7");
}

#[test]
fn element_move_copyable_differential() {
    // Phase 54 §2.7 item 2 / rev 5: a `Copyable` element move through an index
    // is unaffected by the E5408 rejection.
    if !clang_available() {
        return;
    }
    let source = include_str!("../../../tests/arrays/element_move_copyable.tn");
    assert_eq!(check_both("element_move_copyable", source), "3");
}

#[test]
fn fixed_array_access_ref_differential() {
    // Phase 54 §2.8 / the indexed access-ref path: a `read`/`write` argument of an
    // element binds the element place. The LLVM lowering must step into the array
    // aggregate (the C backend already did); a slice base keeps its `extractvalue`.
    if !clang_available() {
        return;
    }
    let source = include_str!("../../../tests/arrays/fixed_array_access_ref.tn");
    assert_eq!(check_both("fixed_array_access_ref", source), "112");
}

/// Differential with both extra `tn build` flags and execution environment
/// variables (the sidecar oracle's most general form). `siblings` are other
/// `.tn` files from the fixture's directory, written alongside it so a local
/// `import` resolves. Returns the shared stdout, or a build/divergence error.
/// Takes no lock: the sidecar suite holds `CODEGEN_LOCK` and runs these on
/// worker threads, so `name` must be unique among concurrent callers (it names
/// the build directory).
fn check_both_unlocked(
    name: &str,
    source: &str,
    flags: &[&str],
    env: &[(&str, &str)],
    siblings: &[(String, String)],
) -> Result<String, String> {
    let run = |backend: &str| -> Result<String, String> {
        let mut build_dir = Tree::new(name);
        let _ = std::fs::remove_dir_all(&build_dir);
        std::fs::create_dir_all(&build_dir).map_err(|e| e.to_string())?;
        for (fname, text) in siblings {
            std::fs::write(build_dir.join(fname), text).map_err(|e| e.to_string())?;
        }
        let src_path = build_dir.join(format!("{name}.tn"));
        std::fs::write(&src_path, source).map_err(|e| e.to_string())?;
        let result = run_built_env(name, backend, &build_dir, &src_path, env, flags);
        kept_on_error(&mut build_dir, result)
    };
    let llvm = run("llvm")?;
    if c_differential() {
        let c = run("c")?;
        if llvm != c {
            return Err(format!("backends disagree: llvm {llvm:?} vs c {c:?}"));
        }
    }
    Ok(llvm)
}

/// Walks `tests/` collecting `.tn` fixtures (the sidecar oracle below).
fn collect_tn_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect_tn_files(&path, out);
        } else if path.extension().and_then(|e| e.to_str()) == Some("tn") {
            out.push(path);
        }
    }
}

/// The run-pass output contract (Phase 29 tooling; slices 1-2, 2026-10-07): a
/// `//@ run-pass` fixture with a sibling `<file>.expected` sidecar is built
/// **and run** (LLVM; C too with `TN_C_DIFFERENTIAL=1`), and its stdout must
/// equal the sidecar (a backend divergence also fails). `//@ run-env: KEY=VALUE` and `//@ compile-flags:` are
/// honoured. A fixture documented `//@ check-only: <reason>` (or without a
/// sidecar) stays **check-only** by design — the incremental-migration default;
/// non-deterministic output (addresses, hash order, timestamps) carries no
/// sidecar and a `check-only` reason.
#[test]
fn run_pass_expected_sidecars() {
    if !clang_available() {
        return;
    }
    // Holds the codegen lock for the whole suite so no other test of this binary
    // competes with the workers below; the workers themselves do not take it.
    let _guard = CODEGEN_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let tests_dir = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("tests");
    let mut files = Vec::new();
    collect_tn_files(&tests_dir, &mut files);
    files.sort();

    struct Job {
        path: PathBuf,
        name: String,
        source: String,
        expected: String,
        flags: Vec<String>,
        env: Vec<(String, String)>,
        siblings: Vec<(String, String)>,
    }
    let mut jobs: Vec<Job> = Vec::new();
    for path in &files {
        let Ok(source) = std::fs::read_to_string(path) else {
            continue;
        };
        // The fixture is committed with LF; a Windows checkout may materialize
        // CRLF, and a multi-line string literal would then carry `\r\n` into the
        // program (the executable's text mode adds another `\r`). Normalize the
        // checkout artifact before compiling so the fixture's source semantics
        // are stable across hosts.
        let source = source.replace("\r\n", "\n");
        let directives = test_support::directives::parse_directives(&source);
        if directives.mode != "run-pass" {
            continue;
        }
        // A fixture documented `//@ check-only: <reason>` carries no oracle.
        if directives.check_only.is_some() {
            continue;
        }
        let sidecar = path.with_extension("expected");
        let Ok(expected) = std::fs::read_to_string(&sidecar) else {
            continue;
        };
        let stem = path.file_stem().unwrap_or_default().to_string_lossy();
        // The job index keeps the build directory unique: two fixtures may share a
        // stem, and the workers run at the same time.
        let name = format!("sidecar{}_{stem}", jobs.len());
        // A fixture may import sibling modules from its own directory; copy every
        // other `.tn` there so the build resolves them.
        let mut siblings: Vec<(String, String)> = Vec::new();
        if let Some(dir) = path.parent() {
            let mut entries: Vec<std::path::PathBuf> = std::fs::read_dir(dir)
                .into_iter()
                .flatten()
                .flatten()
                .map(|e| e.path())
                .collect();
            entries.sort();
            for sib in entries {
                if sib == *path || sib.extension().and_then(|e| e.to_str()) != Some("tn") {
                    continue;
                }
                if let (Some(fname), Ok(text)) = (
                    sib.file_name().and_then(|n| n.to_str()),
                    std::fs::read_to_string(&sib),
                ) {
                    siblings.push((fname.to_string(), text));
                }
            }
        }
        jobs.push(Job {
            path: path.clone(),
            name,
            source,
            expected,
            flags: directives.compile_flags.clone(),
            env: directives.run_env.clone(),
            siblings,
        });
    }

    // The fixtures are independent builds, so they run on a small pool
    // (`TN_TEST_JOBS`, default min(cores, 16)). A worker takes the next job by
    // index; failures are sorted by job so the report does not depend on
    // scheduling.
    let workers = test_support::par::jobs().min(jobs.len().max(1));
    let next = std::sync::atomic::AtomicUsize::new(0);
    let asserted = std::sync::atomic::AtomicUsize::new(0);
    let failures: Mutex<Vec<(usize, String)>> = Mutex::new(Vec::new());
    std::thread::scope(|scope| {
        for _ in 0..workers {
            scope.spawn(|| loop {
                let index = next.fetch_add(1, Ordering::Relaxed);
                let Some(job) = jobs.get(index) else {
                    break;
                };
                let flags: Vec<&str> = job.flags.iter().map(|s| s.as_str()).collect();
                let env: Vec<(&str, &str)> = job
                    .env
                    .iter()
                    .map(|(k, v)| (k.as_str(), v.as_str()))
                    .collect();
                let actual =
                    check_both_unlocked(&job.name, &job.source, &flags, &env, &job.siblings);
                match actual {
                    // Sidecars are committed with LF, but `core.autocrlf` can check them out
                    // with CRLF (normalized below); a Windows executable's text-mode `\n` arrives as
                    // CRLF. Normalize the line terminator and trim trailing whitespace on
                    // both sides (the expected side was already trimmed; the actual side
                    // must be too, or a program that ends with a newline never matches).
                    Ok(actual)
                        if actual.replace("\r\n", "\n").trim_end()
                            == job.expected.replace("\r\n", "\n").trim_end() =>
                    {
                        asserted.fetch_add(1, Ordering::Relaxed);
                    }
                    Ok(actual) => failures.lock().unwrap_or_else(|e| e.into_inner()).push((
                        index,
                        format!(
                            "{}: expected {:?}, got {:?}",
                            job.path.display(),
                            job.expected.trim_end(),
                            actual
                        ),
                    )),
                    Err(e) => failures
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .push((index, format!("{}: {e}", job.path.display()))),
                }
            });
        }
    });
    let mut failures = failures.into_inner().unwrap_or_else(|e| e.into_inner());
    failures.sort();
    let failures: Vec<String> = failures.into_iter().map(|(_, text)| text).collect();
    assert!(
        failures.is_empty(),
        "{} run-pass output mismatch(es):\n{}",
        failures.len(),
        failures.join("\n")
    );
    eprintln!(
        "run-pass output assertions: {} fixture(s) checked on {workers} worker(s)",
        asserted.load(Ordering::Relaxed)
    );
}

/// The runtime-fail contract (Phase 00 §5.4 / P00.5.17): a `//@ runtime-fail`
/// fixture must compile and then exit **non-zero** when run. Both backends are
/// exercised here; the compile half is asserted by `tests/ui.rs` and
/// `test_runner`. This closes "runtime-fail never executes" (CR-driver-08 /
/// A00-02) and keeps the mode from being dead-but-wired.
#[test]
fn runtime_fail_fixtures_exit_nonzero() {
    if !clang_available() {
        return;
    }
    let _guard = CODEGEN_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let tests_dir = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("tests");
    let mut files = Vec::new();
    collect_tn_files(&tests_dir, &mut files);
    files.sort();
    let mut executed = 0usize;
    let mut failures: Vec<String> = Vec::new();
    for path in &files {
        let Ok(source) = std::fs::read_to_string(path) else {
            continue;
        };
        let directives = test_support::directives::parse_directives(&source);
        if directives.mode != "runtime-fail" {
            continue;
        }
        let flags: Vec<&str> = directives
            .compile_flags
            .iter()
            .map(|s| s.as_str())
            .collect();
        let stem = path.file_stem().unwrap_or_default().to_string_lossy();
        let parent = path
            .parent()
            .and_then(|p| p.file_name())
            .unwrap_or_default()
            .to_string_lossy();
        for backend in backends() {
            let name = format!("runtime_fail_{parent}_{stem}_{backend}");
            match run_expect_failure(&name, backend, &source, &flags) {
                Ok(_) => executed += 1,
                Err(e) => failures.push(format!("{} [{backend}]: {e}", path.display())),
            }
        }
    }
    assert!(
        failures.is_empty(),
        "{} runtime-fail fixture(s) did not fail at runtime:\n{}",
        failures.len(),
        failures.join("\n")
    );
    assert!(
        executed > 0,
        "no `//@ runtime-fail` fixture was executed; the mode is dead-but-wired"
    );
}

/// The output contract (Phase 29 tooling / `IMPLEMENTATION_PLAN.md` §2.2): every
/// `//@ run-pass` fixture must either carry a sibling `.expected` sidecar (built
/// and run on both backends by `run_pass_expected_sidecars`) or document a
/// `//@ check-only: <reason>`. Nothing else may be "pending", so the corpus
/// cannot silently regress toward check-only as fixtures are added
/// (CR-driver-09 / crate-review driver F7).
#[test]
fn run_pass_fixtures_are_asserted_or_documented() {
    let tests_dir = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("tests");
    let mut files = Vec::new();
    collect_tn_files(&tests_dir, &mut files);
    files.sort();
    let mut run_pass = 0usize;
    let mut sidecars = 0usize;
    let mut check_only = 0usize;
    let mut pending: Vec<String> = Vec::new();
    for path in &files {
        let Ok(source) = std::fs::read_to_string(path) else {
            continue;
        };
        let directives = test_support::directives::parse_directives(&source);
        if directives.mode != "run-pass" {
            continue;
        }
        run_pass += 1;
        if path.with_extension("expected").exists() {
            sidecars += 1;
        } else if directives.check_only.is_some() {
            check_only += 1;
        } else {
            pending.push(path.display().to_string());
        }
    }
    assert!(
        pending.is_empty(),
        "{} `run-pass` fixture(s) have neither a `.expected` sidecar nor a \
         `//@ check-only:` reason:\n{}",
        pending.len(),
        pending.join("\n")
    );
    eprintln!(
        "run-pass oracle coverage: {run_pass} fixture(s) ({sidecars} with a sidecar, \
         {check_only} documented check-only)"
    );
}

#[test]
fn drop_order_struct_fields_differential() {
    // Phase 16 (settled 2026-10-07): struct members drop in reverse declaration order.
    if !clang_available() {
        return;
    }
    let source = include_str!("../../../tests/drop/drop_order_struct_fields.tn");
    assert_eq!(check_both("drop_order_struct_fields", source), "021");
}

#[test]
fn drop_range_reverse_differential() {
    // Phase 50 I4 (settled 2026-10-07): `T.drop_range` destroys in reverse order.
    if !clang_available() {
        return;
    }
    let source = include_str!("../../../tests/drop/drop_range_reverse.tn");
    assert_eq!(check_both("drop_range_reverse", source), "0321");
}

#[test]
fn drop_order_reverse_declaration_differential() {
    // Phase 16: live locals drop in reverse declaration order.
    if !clang_available() {
        return;
    }
    let source = include_str!("../../../tests/drop/drop_order_reverse_declaration.tn");
    assert_eq!(check_both("drop_order_reverse_declaration", source), "021");
}

#[test]
fn fixed_array_drop_order_differential() {
    // Phase 54 §2.7 item 3: live elements destroy in **reverse** index order.
    if !clang_available() {
        return;
    }
    let source = include_str!("../../../tests/arrays/fixed_array_drop_order.tn");
    assert_eq!(check_both("fixed_array_drop_order", source), "0321");
}

#[test]
fn fixed_array_element_read_differential() {
    // The 2a acceptance check: a non-`Copyable` element read through an index
    // creates no second owner — each element drops exactly once (reverse order).
    if !clang_available() {
        return;
    }
    let source = include_str!("../../../tests/arrays/fixed_array_element_read.tn");
    assert_eq!(check_both("fixed_array_element_read", source), "1221");
}

#[test]
fn fixed_array_const_instances_differential() {
    // Caveat A (54.16): const-differing instances of a struct whose field type
    // depends on `N` resolve to distinct field lists (by value and by element).
    if !clang_available() {
        return;
    }
    let source = include_str!("../../../tests/arrays/fixed_array_const_instances.tn");
    assert_eq!(check_both("fixed_array_const_instances", source), "337");
}

#[test]
fn mask_array_stride_differential() {
    // A31-12 / spec P31.2.12a: a `[mask<9>; 2]` element is 9 bytes, so element 1 starts at
    // byte 9 and `size_of` is 18 on both backends (the LLVM element was bit-packed `<9 x i1>`).
    if !clang_available() {
        return;
    }
    let source = include_str!("../../../tests/vectors/mask_array_layout.tn");
    assert_eq!(check_both("mask_array_layout", source), "1101811");
}

#[test]
fn const_size_length_differential() {
    // Phase 54 §2.3 item 1: `[u8; Point.Size]` / `[u8; Point.Align]` — a
    // concrete `T.Size`/`T.Align` array length.
    if !clang_available() {
        return;
    }
    let source = include_str!("../../../tests/arrays/const_size_length.tn");
    assert_eq!(check_both("const_size_length", source), "12");
}

#[test]
fn const_size_symbolic_differential() {
    // Phase 54 §2.3 item 1 / 1b: `struct S<T> { data: [u8; T.Size] }` — the
    // symbolic length materializes at each instantiation (`S<i32>` = 4,
    // `S<u8>` = 1) — and `Buf<i32.Size>` de-dups with `Buf<4>` (`take` accepts
    // it; `4` + `4` + `1` = 9).
    if !clang_available() {
        return;
    }
    let source = include_str!("../../../tests/arrays/const_size_symbolic.tn");
    assert_eq!(check_both("const_size_symbolic", source), "49");
}

#[test]
fn const_size_value_differential() {
    // Phase 54 §2.1 item 1: `const N = Point.Size;` / `Point.Align` converge into
    // an array length and a const argument (`8 + 4 + 8 = 20`).
    if !clang_available() {
        return;
    }
    let source = include_str!("../../../tests/arrays/const_size_value.tn");
    assert_eq!(check_both("const_size_value", source), "20");
}

#[test]
fn const_size_generic_fn_differential() {
    // Phase 54 §2.3 item 1 / 1b: `function id<T>(a: [u8; T.Size]): [u8; T.Size]`
    // materializes at the instantiation and at the call site (`4 + 1 = 5`).
    if !clang_available() {
        return;
    }
    let source = include_str!("../../../tests/arrays/const_size_generic_fn.tn");
    assert_eq!(check_both("const_size_generic_fn", source), "5");
}

#[test]
fn fixed_array_const_field_differential() {
    // Phase 54 symbolic-const: a const parameter as a field array length
    // (`data: [i32; N]`) is concrete at the instantiation.
    if !clang_available() {
        return;
    }
    let source = include_str!("../../../tests/arrays/fixed_array_const_field.tn");
    assert_eq!(check_both("fixed_array_const_field", source), "3");
}

#[test]
fn fixed_array_two_instances_differential() {
    // Phase 54 §2.3 item 5: two const-differing instances with an `N`-dependent
    // field (caveat A) must not share a layout/symbol.
    if !clang_available() {
        return;
    }
    let source = include_str!("../../../tests/arrays/fixed_array_two_instances.tn");
    assert_eq!(check_both("fixed_array_two_instances", source), "7");
}

#[test]
fn fixed_array_generic_fn_differential() {
    // Phase 54 symbolic-const layer 4c: a generic function over `N` that reads a
    // `Buf<N>` field substitutes `N` in the body at monomorphization.
    if !clang_available() {
        return;
    }
    let source = include_str!("../../../tests/arrays/fixed_array_generic_fn.tn");
    assert_eq!(check_both("fixed_array_generic_fn", source), "1");
}

#[test]
fn const_generic_extend_differential() {
    // Phase 48 I3 / Phase 54 §6 I5: `extension<const N: usize> Buf<N>` — the const
    // block generic binds from the receiver.
    if !clang_available() {
        return;
    }
    let source = include_str!("../../../tests/arrays/const_generic_extend.tn");
    assert_eq!(check_both("const_generic_extend", source), "10");
}

#[test]
fn const_generic_predicate_differential() {
    // Phase 54 §2.4: a const-parameter `where N > 0` on a const-generic extension.
    if !clang_available() {
        return;
    }
    let source = include_str!("../../../tests/arrays/const_generic_predicate.tn");
    assert_eq!(check_both("const_generic_predicate", source), "10");
}

#[test]
fn const_generic_when_differential() {
    // Phase 54 §2.10: `when (N == 3)` — a const-parameter `when` selection.
    if !clang_available() {
        return;
    }
    let source = include_str!("../../../tests/arrays/const_generic_when.tn");
    assert_eq!(check_both("const_generic_when", source), "50");
}

#[test]
fn alloc_io_read_to_end_differential() {
    // Phase 50 §6.3.3 / Phase 51 51C: the owned read-side completion helper.
    // `read_to_end` drains a reader into an owned `Array<u8>`; the unbounded form
    // reads to end-of-input, a `Limited` cap is a refusal (`LimitExceeded`,
    // never a silent truncation), and a source failure keeps its own domain.
    if !clang_available() {
        return;
    }
    let source = include_str!("../../../tests/layers/alloc_io_read_to_end.tn");
    assert_eq!(check_both("tn_alloc_io_read_to_end", source), "3175");
}

#[test]
fn core_io_copy_into_differential() {
    // Phase 50 §6.3.1/§6.3.3: `copy_into` is the allocation-free transfer
    // primitive — it reads into the caller buffer and drives each chunk through
    // `write_all`, so it owns no storage, stops at EOF, and keeps the read, the
    // write-completion, and the source domains in distinct arms.
    if !clang_available() {
        return;
    }
    let source = include_str!("../../../tests/layers/core_io_copy_into.tn");
    assert_eq!(check_both("tn_core_io_copy_into", source), "52542");
}

#[test]
fn alloc_io_read_buf_differential() {
    // Phase 50 §6.3.1: the read side of the owned-buffer completion pack.
    // `read_buf` commits exactly the count the read reported (a failed read
    // commits nothing and returns the buffer), `read_at_buf` is the positional
    // form, and `write_at_buf` sends the initialized bytes at the given offset.
    if !clang_available() {
        return;
    }
    let source = include_str!("../../../tests/layers/alloc_io_read_buf.tn");
    assert_eq!(check_both("tn_alloc_io_read_buf", source), "0227830022433");
}

#[test]
fn alloc_io_read_all_copy_to_differential() {
    // Phase 50 §6.3.1/§6.3.3: the allocating read/transfer helpers. `read_all`
    // validates the drained bytes as UTF-8 before it owns them as a `String`,
    // and `copy_to` bounds its transfer exactly, stopping at a `.Limited` cap.
    if !clang_available() {
        return;
    }
    let source = include_str!("../../../tests/layers/alloc_io_read_all_copy_to.tn");
    assert_eq!(check_both("tn_alloc_io_read_all_copy_to", source), "343121");
}

#[test]
fn alloc_encoding_module_differential() {
    // Phase 50 §6.3.1: `alloc.encoding` resolves as the owning codec-adapter
    // module of the `core` -> `alloc` -> `std` graph, and the codec protocol
    // plus its allocation-free step engine are reachable from an
    // `alloc.encoding` consumer. The adapter surface itself (`Decoder<R, C>`/
    // `Encoder<W, C>`, the built-in codecs, the fluent extensions) is Phase 51
    // 51C work — residual P50-09-R2.
    if !clang_available() {
        return;
    }
    let source = include_str!("../../../tests/layers/alloc_encoding_module.tn");
    assert_eq!(check_both("tn_alloc_encoding_module", source), "33210433");
}

#[test]
fn parallel_region_differential() {
    // Phase 47 §5/§6 (increment C.1): a `parallel` region lowers to the legal
    // sequential schedule — its statements in source order, bracketed by the
    // region markers — so both backends agree on the canonical serial
    // interpretation, including a nested region and a region inside a loop.
    if !clang_available() {
        return;
    }
    let source = include_str!("../../../tests/layers/parallel_region.tn");
    assert_eq!(
        check_both("tn_parallel_region", source),
        "12412434512434566"
    );
}

#[test]
fn thread_bound_on_nominal_kinds_differential() {
    // Phase 47 increment A sub-deferral: `@thread_bound` must derive from an
    // enum and a `distinct` declaration too, not only from a struct. Before the
    // recording half landed, the attribute was silently ignored on those kinds and
    // the type kept deriving as transferable/shareable.
    if !clang_available() {
        return;
    }
    let source = include_str!("../../../tests/parallel/thread_bound_nominal_kinds.tn");
    assert_eq!(
        check_both("tn_thread_bound_nominal_kinds", source),
        "falsefalsefalsefalsefalsefalsetruetruetruefalse"
    );
}

#[test]
fn arc_thread_properties_differential() {
    // Phase 50 §5.4 + P50-07-R3: `Arc<T>`/`ArcWeak<T>` are transferable and shareable
    // exactly when `T` is both. The structural derivation cannot say so — `Arc`'s
    // control block is reached through a raw handle, which reads as
    // transferable-but-not-shareable — so the library asserts the contract with the
    // positive `@thread_safe` attribute, whose condition is the type argument's. The
    // conjunction half (`Arc<HoldsPtr>` is neither, not merely not-shareable) and the
    // confined `Rc`/`Weak` negatives are in the same fixture, so the assertion cannot
    // be an unconditional flag. Both backends agree.
    if !clang_available() {
        return;
    }
    let source = include_str!("../../../tests/parallel/arc_thread_properties.tn");
    assert_eq!(
        check_both("tn_arc_thread_properties", source),
        "truetruetruetruefalsefalsefalsefalsetruetruefalsefalsefalsefalse"
    );
}

#[test]
fn struct_literal_differential() {
    // Phase 01's `StructLit` expression under Phase 03's construction rule: the
    // named-field form of `Name(values…)`. Fields may be written in any order (the
    // literal is ordered by declaration position), a generic type's arguments are inferred
    // from the values because the literal carries none, and a class literal takes the same
    // path. Both backends agree on `8true35124`.
    if !clang_available() {
        return;
    }
    let source = include_str!("../../../tests/foundations/struct_literal.tn");
    assert_eq!(check_both("tn_struct_literal", source), "8true35124");
}

#[test]
fn parallel_for_pooled_differential() {
    // Phase 47 increment I: an `i64`-ranged `parallel for` with no `local`/`reduce` binding
    // is outlined and dispatched through the runtime's worker pool. The hosted runtime
    // installs the platform's own threads (rev 50), so the range really is chunked across
    // slots, and this pins the outlining: the pool invokes the outlined body for every
    // index on both backends. Both agree on `7799956`.
    if !clang_available() {
        return;
    }
    let source = include_str!("../../../tests/parallel/parallel_for_pooled.tn");
    assert_eq!(check_both("tn_parallel_for_pooled", source), "7799956");
}

#[test]
fn parallel_reduce_pooled_differential() {
    // Phase 47 §5 E/§21 (increment I): in a *pooled* `parallel for` a `let reduce`
    // accumulator gets one cell per participating slot, each cell starts at the binding's
    // value, the outlined body writes its own slot's cell through the declared combine, and
    // the join folds the cells in slot order. The observed value is therefore the serial one
    // whatever the granted capacity, which this pins on both backends: a saturating total
    // over 1000 iterations, the same accumulator held at its maximum, `max`/`min` over a
    // slot's own element read, a slot-local's post-join value (its view's lifetime ends at
    // the join, §23), and the serial fallback a conservative drop predicate keeps for a
    // slice-typed slot-local. The last value is the invariant-6 case: a *non-identity*
    // initial value enters the fold once however many slots ran. Both agree on
    // `7000214748364792081005`.
    if !clang_available() {
        return;
    }
    let source = include_str!("../../../tests/parallel/parallel_reduce_pooled.tn");
    assert_eq!(
        check_both("tn_parallel_reduce_pooled", source),
        "7000214748364792081005"
    );
}

#[test]
fn parallel_for_differential() {
    // Phase 47 §5 (increment D.1): `parallel for` lowers to the canonical serial
    // schedule — the region's one node is the loop, whose iterations run in
    // logical order — so both backends agree on the serial interpretation.
    if !clang_available() {
        return;
    }
    let source = include_str!("../../../tests/parallel/parallel_for.tn");
    assert_eq!(check_both("tn_parallel_for", source), "12378");
}

#[test]
fn parallel_for_index_differential() {
    // Phase 47 increment I: the pooled range form takes its trip count from the range's
    // length (`Len`, the primitive the serial `for` uses) and binds the iteration index, so
    // every integer bound width pools and a non-zero lower bound means the same thing it
    // means serially. A slot-local's post-join value shows the `i32` range really was
    // pooled. Both backends agree on `1230`.
    if !clang_available() {
        return;
    }
    let source = include_str!("../../../tests/parallel/parallel_for_index.tn");
    assert_eq!(check_both("tn_parallel_for_index", source), "1230");
}

#[test]
fn parallel_reduce_differential() {
    // Phase 47 §5/§21 (increment E): a `let reduce` accumulator is combined
    // with its declared operator, so the saturating case saturates instead of
    // trapping and `min`/`&` reduce through their explicit/compound forms. Both
    // backends agree on the sequential schedule's result.
    if !clang_available() {
        return;
    }
    let source = include_str!("../../../tests/parallel/parallel_reduce.tn");
    assert_eq!(check_both("tn_parallel_reduce", source), "6214748364710");
}

#[test]
fn parallel_deterministic_differential() {
    // Phase 47 §40 + §9 item 2 (increment J): `--parallel=deterministic` asks for the
    // canonical deterministic schedule. That is already this build's only schedule — one
    // participating slot (design §46 makes the single-slot schedule legal for every
    // region), source-order topological execution, and one accumulation view per reducer —
    // so the mode is honored by construction and must not change what a program observes.
    // This is the one-worker/deterministic half of the acceptance; its multi-worker half
    // needs the executor increment's pool.
    if !clang_available() {
        return;
    }
    let source = include_str!("../../../tests/parallel/parallel_reduce.tn");
    let plain = check_both_flags("tn_parallel_deterministic_off", source, &[]);
    let deterministic = check_both_flags(
        "tn_parallel_deterministic_on",
        source,
        &["--parallel=deterministic"],
    );
    assert_eq!(plain, "6214748364710");
    assert_eq!(
        deterministic, plain,
        "`--parallel=deterministic` changed what the program observed"
    );
}

#[test]
fn parallel_wrapping_reduce_differential() {
    // Phase 47 §21.1 (increment E): the modular combines. `wrapping_add`/`wrapping_mul`
    // are the row's first two names, and §21's own canonical reduction declares
    // `wrapping_add`. A wrapping accumulator wraps instead of clamping or trapping, on
    // both the compound (`+=`, `*=`) and the explicit-application spelling, and the
    // builtins repeat that outside a reduction — including on a *signed* type, where the
    // wrap is the bit pattern rather than C's undefined overflow. Both backends agree on
    // `624192192-128144`.
    if !clang_available() {
        return;
    }
    let source = include_str!("../../../tests/parallel/wrapping_reduce.tn");
    assert_eq!(check_both("tn_wrapping_reduce", source), "624192192-128144");
}

#[test]
fn parallel_local_differential() {
    // Phase 47 §23 (increment E): a `let local` slot is written by a nested
    // `parallel for` — the slot's own mutation, not a cross-iteration conflict —
    // and one slot (v1) means one instance, so both backends agree on `246`.
    if !clang_available() {
        return;
    }
    let source = include_str!("../../../tests/parallel/parallel_local.tn");
    assert_eq!(check_both("tn_parallel_local", source), "246");
}

#[test]
fn parallel_region_address_outside_differential() {
    // Phase 47 §21 (increment E, E4707): the rule rejects a region view's address
    // *inside* its region, so this is the control for the other side — after the join
    // the accumulator is a materialized local, an address taken of it points at
    // storage that outlives the load, and both backends agree on `6`.
    if !clang_available() {
        return;
    }
    let source = include_str!("../../../tests/parallel/region_address_outside.tn");
    assert_eq!(check_both("tn_region_address_outside", source), "6");
}

#[test]
fn parallel_join_differential() {
    // Phase 47 §24 (increment G, the phase-boundary half): `join;` is the region's
    // lexical phase boundary, and the single-slot serial schedule is already a legal
    // execution of it, so both backends agree on the region's three writes in source
    // order. The ordering itself is locked by the `mir_parallel` unit test.
    if !clang_available() {
        return;
    }
    let source = include_str!("../../../tests/parallel/parallel_join.tn");
    assert_eq!(check_both("tn_parallel_join", source), "123");
}

#[test]
fn spawn_scopes_differential() {
    // Phase 47 §4/§4.1 (increment G, the scope-surface half): one surface `spawn`
    // resolved by the nearest enclosing structured scope, with the work running inline on
    // v1's serial schedule — which is legal for a region-owned CPU item and for an async
    // scope that joins at its closing brace. Both backends agree on `21345`.
    if !clang_available() {
        return;
    }
    let source = include_str!("../../../tests/parallel/spawn_scopes.tn");
    assert_eq!(check_both("tn_spawn_scopes", source), "21345");
}

#[test]
fn parallel_options_differential() {
    // Phase 47 §5 (increment I, the executor-request half): the region option list is a
    // *static capacity*, validated by the checker (E4713 when it cannot be honored) and
    // carried on the region marker. This build grants one participating slot, so the
    // request is descriptive and the serial schedule is what runs: both backends agree on
    // `121`.
    if !clang_available() {
        return;
    }
    let source = include_str!("../../../tests/parallel/parallel_options.tn");
    assert_eq!(check_both("tn_parallel_options", source), "121");
}

#[test]
fn async_await_differential() {
    // Phase 47 §3 (increment I, the async-surface half): `async function` is the
    // declaration modifier, `await` its suspension point, and v1's schedule is the inline
    // one — a task that never needs to interleave observes the sequential result. Both
    // backends agree on `427`.
    if !clang_available() {
        return;
    }
    let source = include_str!("../../../tests/parallel/async_await.tn");
    assert_eq!(check_both("tn_async_await", source), "427");
}

#[test]
fn cancellation_check_differential() {
    // Phase 47 §35.2 (the last item of the phase's surface list): `cancellation.check()`
    // is a recognized checkpoint — identified by owning module path, like the
    // `core.ops.Drop` protocol — and on v1 its runtime work is nothing, since no
    // cancellation requester exists yet. Both backends run the program around it and
    // agree; the marker itself is asserted by a MIR-level test in the phase's ledger.
    if !clang_available() {
        return;
    }
    let source = include_str!("../../../tests/parallel/cancellation_check.tn");
    assert_eq!(check_both("tn_cancellation_check", source), "71");
}

#[test]
fn write_arg_places_differential() {
    // Phase 47 follow-up: a `write` argument at a projected place is bound by reference for
    // both projections — a field path and an indexed element — so the callee writes the
    // place rather than a copy of it. Both backends must agree on `2102127979`.
    if !clang_available() {
        return;
    }
    let source = include_str!("../../../tests/layers/write_arg_places.tn");
    assert_eq!(check_both("tn_write_arg_places", source), "2102127979");
}

#[test]
fn atomic_indexed_differential() {
    // Phase 47 follow-up: a compiler-known atomic receiver at an indexed element is bound by
    // reference, so the operation lands in the element — the `parallel for` shape E4701's
    // remedy names, at an element receiver. Both backends agree on `303003`.
    if !clang_available() {
        return;
    }
    let source = include_str!("../../../tests/parallel/atomic_indexed.tn");
    assert_eq!(check_both("tn_atomic_indexed", source), "303003");
}
#[test]
fn atomic_counter_differential() {
    // Phase 47 §20 (increment F): `Atomic<T>`'s whole-value operations are
    // compiler-known primitives, so a `parallel for` iteration may update one
    // (E4701's "Atomic" remedy). Each backend emits its own whole-value atomic
    // instruction carrying the operation's ordering, and they agree on the result.
    if !clang_available() {
        return;
    }
    let source = include_str!("../../../tests/parallel/atomic_counter.tn");
    assert_eq!(check_both("tn_atomic_counter", source), "329");
}

#[test]
fn atomic_projected_differential() {
    // Phase 47 §19/§20 (increment F): the compiler-known `Atomic<T>` operations and the
    // compiler-owned critical section act on the receiver's *storage*, so a projected
    // receiver is bound by reference — the same indirect place a by-reference argument
    // gets. rev 26 refused the shape because the copy silently swallowed the update; the
    // binding makes a two-segment field path, the projected critical section, and the
    // `parallel for` shape all land. Both backends agree on `356`.
    if !clang_available() {
        return;
    }
    let source = include_str!("../../../tests/parallel/atomic_projected.tn");
    assert_eq!(check_both("tn_atomic_projected", source), "356");
}

#[test]
fn atomic_compare_exchange_differential() {
    // Phase 47 §20 (increment F): `compare_exchange(expected, desired)` — the conditional
    // whole-value update, reporting whether it exchanged, over any integer element and
    // with the ordering the other whole-value operations carry. A failing exchange performs
    // no store, so its ordering is the load half of the operation's (LLVM and the C builtins
    // both reject `release`/`acq_rel` as failure orderings). Both backends agree.
    if !clang_available() {
        return;
    }
    let source = include_str!("../../../tests/parallel/atomic_compare_exchange.tn");
    assert_eq!(
        check_both("tn_atomic_compare_exchange", source),
        "true7false7true11false133"
    );
}

#[test]
fn write_param_through_a_function_value_differential() {
    // Phase 47 increment F.2 (function type half): a function type carries its
    // parameters access, so a by-reference parameter is passed as a place through a
    // function *value*, which is the shape the shared-memory surface needs. Both
    // backends agree that the caller place is mutated (1 -> 2 -> 22).
    if !clang_available() {
        return;
    }
    let source = include_str!("../../../tests/closures/write_param_function_value.tn");
    assert_eq!(check_both("tn_write_param_fn_value", source), "222");
}

#[test]
fn shared_critical_section_differential() {
    // Phase 47 §19 (increment F.2): the compiler-owned critical section —
    // `Shared<T, Mutex>.write` locks, runs the closure against the protected place,
    // and unlocks — so the mutation lands and both backends agree.
    if !clang_available() {
        return;
    }
    let source = include_str!("../../../tests/layers/sync_shared_type.tn");
    assert_eq!(check_both("tn_sync_shared_type", source), "88");
}

#[test]
fn shared_stats_in_parallel_differential() {
    // Phase 47 §19 (increment F.2): the critical section is E4701's "Shared" remedy
    // made real — a `parallel for` iteration may update one protected value.
    if !clang_available() {
        return;
    }
    let source = include_str!("../../../tests/parallel/shared_stats.tn");
    assert_eq!(check_both("tn_shared_stats", source), "4040");
}

#[test]
fn shared_rwlock_differential() {
    // Phase 47 §19 (increment F): the `RwLock` policy takes a shared slot for `read` and
    // the exclusive one for `write` over the same lock word a `Mutex` uses, so the
    // receiver's policy argument reaches the emitted lock calls. Both backends agree.
    if !clang_available() {
        return;
    }
    let source = include_str!("../../../tests/parallel/shared_rwlock.tn");
    assert_eq!(check_both("tn_shared_rwlock", source), "4041");
}

#[test]
fn shared_place_use_differential() {
    // Phase 47 §19 (increment F.2): E4715 rejects only the *escape*. A place that
    // dereferences the protected reference is what the closure is for, so a field read
    // and a field write through the reference stay legal, the mutation is visible after
    // the unlock, and the guard is scoped to the closure — an unrelated local's address
    // outside it is ordinary code. Both backends agree.
    if !clang_available() {
        return;
    }
    let source = include_str!("../../../tests/parallel/shared_place_use.tn");
    assert_eq!(check_both("tn_shared_place_use", source), "17");
}

#[test]
fn alloc_encoding_adapters_differential() {
    // Phase 50 §6.3.1 (the owning codec adapters): `Decoder<R, C>` owns the input
    // window and the step loop, and `Encoder<W, C>` flushes each produced chunk
    // through an inner writer and finalizes, so application code never coordinates
    // `DecodeStep`/`NeedInput`/`NeedOutput`. Both backends agree.
    if !clang_available() {
        return;
    }
    let source = include_str!("../../../tests/layers/alloc_encoding_adapters.tn");
    assert_eq!(
        check_both("tn_alloc_encoding_adapters", source),
        "551151133039"
    );
}
#[test]
fn alloc_encoding_window_differential() {
    // Phase 50 §6.3.1 (the owning codec adapters): the decoder's window is
    // compacted on demand, so a codec step that spans more bytes than the tail
    // holds is served instead of stalling (a two-byte step over a three-byte
    // window refilled a byte at a time). Both backends agree.
    if !clang_available() {
        return;
    }
    let source = include_str!("../../../tests/layers/alloc_encoding_window.tn");
    assert_eq!(check_both("tn_alloc_encoding_window", source), "42371");
}
#[test]
fn alloc_encoding_utf8_differential() {
    // Phase 50 §6.3.3 (the built-in codec pair): `Utf8Decoder` validates each
    // 1-4 byte sequence across window refills — a split multi-byte character is
    // accepted, a malformed sequence and a truncated final one are their own
    // errors — and `Utf8Encoder` is the byte-identical counterpart. Both
    // backends agree.
    if !clang_available() {
        return;
    }
    let source = include_str!("../../../tests/layers/alloc_encoding_utf8.tn");
    assert_eq!(
        check_both("tn_alloc_encoding_utf8", source),
        "661951233378913039"
    );
}
#[test]
fn alloc_encoding_text_differential() {
    // Phase 50 §8.4 (the decoder's owned text surface): `read_line`/`read_all`
    // decode one output byte at a time (so a line needs no pushback buffer) and
    // own the validated result, bounded by a `ByteLimit`. Both backends agree.
    if !clang_available() {
        return;
    }
    let source = include_str!("../../../tests/layers/alloc_encoding_text.tn");
    assert_eq!(
        check_both("tn_alloc_encoding_text", source),
        "39710399100210410524"
    );
}
#[test]
fn process_context_differential() {
    // Phase 51 51A (Design §3.1, freeze item 1): the bootstrap context reaches the
    // application entry point and a reusable API receives a *slice* of it rather
    // than the whole context. The MVP grants no capability, so nothing is
    // reachable through the handles yet. Both backends agree.
    if !clang_available() {
        return;
    }
    let source = include_str!("../../../tests/layers/process_context.tn");
    assert_eq!(check_both("tn_process_context", source), "7");
}

#[test]
fn entry_signature_is_validated() {
    // Phase 51 51A: a *built* program's entry takes no parameter or exactly one
    // `std.context.ProcessContext` (**E5101**). A check-only run does not apply
    // the rule, which the directive fixtures with a parameterized `main` rely on.
    if !clang_available() {
        return;
    }
    let source = "function main(x: i32): void { print(x); }";
    let err = run_program("tn_bad_entry", "llvm", source)
        .expect_err("a foreign entry parameter is rejected");
    assert!(err.contains("E5101"), "{err}");

    // A51-04: the same rule covers two parameters, and it keys on the *type*, not
    // the spelling — a user type merely named `ProcessContext` is not the
    // context type, so it is rejected too.
    let two = "function main(x: i32, y: i32): void { print(x + y); }";
    let err = run_program("tn_bad_entry_two", "llvm", two)
        .expect_err("two entry parameters are rejected");
    assert!(err.contains("E5101"), "{err}");

    let shadow = "\
struct ProcessContext { n: i32 }
function main(c: ProcessContext): void { print(c.n); }
";
    let err = run_program("tn_bad_entry_shadow", "llvm", shadow)
        .expect_err("a same-named user type is not the entry context");
    assert!(err.contains("E5101"), "{err}");
}
#[test]
fn fs_open_options_differential() {
    // Phase 51 rev 52 (section 2.37): the open intent is a `Mode` value; the fixture
    // matches each variant and its policies. Both backends agree.
    if !clang_available() {
        return;
    }
    let source = include_str!("../../../tests/layers/fs_open_options.tn");
    assert_eq!(
        check_both("tn_fs_open_options", source),
        "0 1011 1101 1110 2001 "
    );
}
#[test]
fn alloc_encoding_base64_differential() {
    // Phase 51 51C (Design §8.2/§14.3): the codec inventory's base64 entry. The
    // decoder holds the quantum in flight and rejects the non-canonical shapes; the
    // encoder emits the padded tail from `final` (§8.5). Both backends agree.
    if !clang_available() {
        return;
    }
    let source = include_str!("../../../tests/layers/alloc_encoding_base64.tn");
    assert_eq!(
        check_both("tn_alloc_encoding_base64", source),
        "890121490103616141095661610211411022111201201202201610297"
    );
}
#[test]
fn alloc_encoding_hex_differential() {
    // Phase 51 51C (Design §8.2): the hex inventory entry. It is byte-clean (no value
    // leaves `u8`, so it needs none of the integer width conversions §7.2 records as
    // missing), lowercase on encode, and strict on decode. Both backends agree.
    if !clang_available() {
        return;
    }
    let source = include_str!("../../../tests/layers/alloc_encoding_hex.tn");
    assert_eq!(
        check_both("tn_alloc_encoding_hex", source),
        "1254545061021142111202201"
    );
}
/// Phase 52 52B (P52-03): the adopted **widening** slice. `try_cast<T>(value)`
/// is exact for a wider integer target — every source value is representable,
/// so the payload widens rather than being truncated (an unsigned source
/// zero-extends, a signed one sign-extends). The one widening that can still
/// fail is a signed source with an unsigned target, and both backends must
/// agree on every case.
#[test]
fn phase52_try_cast_widen_differential() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    let source = "\
function main(): void {\n\
    let small_i: i8 = -5;\n\
    match (try_cast<i64>(small_i)) {\n\
        some(v) => { print(v); },\n\
        none => { print(0); },\n\
    }\n\
    let small_u: u8 = 250;\n\
    match (try_cast<u64>(small_u)) {\n\
        some(v) => { print(v); },\n\
        none => { print(0); },\n\
    }\n\
    let wide_u: u32 = 4294967295;\n\
    match (try_cast<u64>(wide_u)) {\n\
        some(v) => { print(v); },\n\
        none => { print(0); },\n\
    }\n\
    let as_signed: u32 = 4294967295;\n\
    match (try_cast<i64>(as_signed)) {\n\
        some(v) => { print(v); },\n\
        none => { print(0); },\n\
    }\n\
    let negative: i32 = -7;\n\
    match (try_cast<u64>(negative)) {\n\
        some(v) => { print(9); },\n\
        none => { print(1); },\n\
    }\n\
    let positive: i32 = 7;\n\
    match (try_cast<u64>(positive)) {\n\
        some(v) => { print(v); },\n\
        none => { print(0); },\n\
    }\n\
}\n";
    assert_eq!(
        check_both("tn_try_cast_widen", source),
        "-52504294967295429496729517"
    );
}
/// Phase 51 51C (Design §8.2, the `utf16_le` entry the Phase 52 52B widening slice
/// unblocked): the inventory's first unit-wider-than-a-byte codec. `Utf16LeDecoder`
/// assembles little-endian units, emits each one's UTF-8 (a surrogate pair as four
/// bytes), and rejects an unpaired or out-of-order surrogate; `Utf16LeEncoder` is the
/// direction back over the `Utf8Text` marker. An odd trailing byte, or a pair the
/// stream ends inside, is `IncompleteInput`; the last fixture case drives the decoder
/// one byte at a time through the adapter, so every unit boundary falls inside a step.
#[test]
fn phase51_utf16_le_differential() {
    let source = include_str!("../../../tests/layers/alloc_encoding_utf16_le.tn");
    assert_eq!(
        check_both("tn_alloc_encoding_utf16_le", source),
        "1652195169322617242401591521282022022012012650223302172324612160222199765240195"
    );
}

/// Phase 52 52B (P52-03/P52-09): the exact conversion at *any* width, so a narrower
/// target is a runtime range test rather than a rejection — `some` when the value
/// is representable, `none` otherwise, never a truncation (Design §19:
/// `try_cast<i16>(100_000_i64)` is `none`). The bounds are the target's real
/// `MIN`/`MAX`, so a signed source for an unsigned target clears its sign, and both
/// backends must agree on every accepted and rejected value.
#[test]
fn phase52_try_cast_narrow_differential() {
    let source = include_str!("../../../tests/layers/cast_narrow.tn");
    assert_eq!(
        check_both("tn_try_cast_narrow", source),
        "1001231001274-12852556"
    );
}

/// Phase 52 52B (§24): the intentional **modular** conversion `wrapping_cast<T>(value)`
/// — the value modulo `T`'s width, so a narrowing discards the high bits by design and
/// a widening reads the same bit pattern in `T`. It is total (no `none` arm), and both
/// backends must agree on every modular result, including the negative sources whose
/// bit pattern the target reinterprets.
#[test]
fn phase52_wrapping_cast_differential() {
    let source = include_str!("../../../tests/layers/cast_wrapping.tn");
    assert_eq!(
        check_both("tn_wrapping_cast", source),
        "4452255-56-44200184467440737095516154294967295"
    );
}

/// Phase 52 52B (§29): the intentional **clamping** conversion `saturating_cast<T>(value)`
/// — an out-of-range source becomes `T`'s nearest bound. The clamp tests only the bounds
/// the source can leave, and both backends must agree on every saturated and in-range
/// value, including the equal-width unsigned-to-signed case where the source range is
/// wider than the target's.
#[test]
fn phase52_saturating_cast_differential() {
    let source = include_str!("../../../tests/layers/cast_saturating.tn");
    assert_eq!(
        check_both("tn_saturating_cast", source),
        "32767-32768-50255127100922337203685477580730004294967295"
    );
}

/// Phase 52 52B (§26): the fraction operation toward zero. It must differ from `floor`
/// on a negative value (that is the whole point of naming it separately) and ride the
/// same component-wise lowering as its siblings, on both backends.
#[test]
fn phase52_float_trunc_differential() {
    let source = include_str!("../../../tests/layers/math_trunc.tn");
    assert_eq!(check_both("tn_math_trunc", source), "3-32-40-11-0");
}

/// Phase 52 52B §19's float half: `try_cast<T>` from a float succeeds only where `T`
/// holds the value unchanged — an integer target needs an integral value inside its
/// range (`3.0` → `3`, `3.5` → `none`, `NaN`/`+Inf` → `none`), and a float target needs
/// a resize that reproduces the value (`1.5_f64` → `f32` yes, `0.1_f64` no). Both
/// backends must agree on every accepted and rejected value.
#[test]
fn phase52_try_cast_float_differential() {
    let source = include_str!("../../../tests/layers/cast_float.tn");
    assert_eq!(
        check_both("tn_try_cast_float", source),
        "31-32341275-12862557200000000081.591.5010"
    );
}

/// Phase 52 52B §30–§31: the clamping conversion from a float. §31's infinities clamp to
/// the target's bounds and a negative clamps to zero for an unsigned target; the NaN policy
/// is the one the design leaves open, and the implementation's recorded choice (`0`, the
/// total one) is what this asserts. Both backends must agree, which is why the float `!=`
/// mapping is `une` — a NaN must be unequal to itself for the NaN arm to be reachable.
#[test]
fn phase52_saturating_cast_float_differential() {
    let source = include_str!("../../../tests/layers/cast_saturating_float.tn");
    assert_eq!(
        check_both("tn_saturating_cast_float", source),
        "3-32147483647-21474836482147483647-214748364800255184467440737095516159223372036854775807127-128"
    );
}

/// Phase 52 52B §32: the representational-rounding conversion. Its target is a
/// floating-point type, so `round_cast<f32>(0.1_f64)` is accepted (and lossy) where
/// `try_cast<f32>` would answer `none`; an integer source converts under the same
/// default rounding; and the tie cases show what that rounding is (2^24 + 1 and 2^53 + 1
/// both round to even). §33's separation is locked by `cast_round_unsupported.tn`.
#[test]
fn phase52_round_cast_differential() {
    let source = include_str!("../../../tests/layers/cast_round.tn");
    assert_eq!(
        check_both("tn_round_cast", source),
        "1.542255-7truetruefalsetrue"
    );
}

/// Phase 52 52B §52–53: the checked representation → enum conversion. Each discriminant is a
/// membership test, so an integer the enum does not name is `none`; a wider source reaches the
/// same variants and only its representation is stored; and §53's confinement to a fieldless
/// `@repr` enum is locked by `cast_enum_payload_unsupported.tn`. Both backends must agree.
#[test]
fn phase52_enum_repr_differential() {
    let source = include_str!("../../../tests/layers/cast_enum_repr.tn");
    assert_eq!(check_both("tn_cast_enum_repr", source), "123020");
}

/// Phase 52 52B §51: the explicit, infallible nominal → representation direction, spelled
/// `underlying()` as the `distinct` retag already is. §50's barrier is why it must be written
/// out; `try_cast` remains the checked opposite direction, and the two compose (the checked
/// result's representation reads back here). Both backends must agree, and the payload-enum
/// rejection is locked by the sibling fixture.
#[test]
fn phase52_enum_underlying_differential() {
    let source = include_str!("../../../tests/layers/enum_underlying.tn");
    assert_eq!(check_both("tn_enum_underlying", source), "020111");
}

/// Phase 52 52C §47–§48: the checked downcast over the identity the `is` test already uses.
/// The differential covers both directions (class→class and class→interface), the three
/// folded static cases (an upcast, an implemented interface, and an unrelated class), and the
/// dynamic rejections; `cast_interface_source_unsupported.tn` locks §49's loud refusal for an
/// interface *source*, which the representation cannot answer yet.
#[test]
fn phase52_downcast_differential() {
    let source = include_str!("../../../tests/layers/cast_downcast.tn");
    assert_eq!(check_both("tn_cast_downcast", source), "12356");
}

/// Phase 52 52C §46/§49: `is` from an interface value, answered through the concrete
/// type its itable identifies. The differential covers a class behind its interface (the
/// exact type, its base with the implementer filter, and a sibling that cannot be there)
/// and a struct-backed value (its own type, and a class it can never be).
#[test]
fn phase52_is_interface_source_differential() {
    let source = include_str!("../../../tests/layers/is_interface_source.tn");
    assert_eq!(check_both("tn_is_interface_source", source), "12345");
}

/// Phase 52 52C §49: the checked downcast from an interface value — the `is` decision plus the
/// object the value carries. The differential covers the exact class, its base through the
/// implementer filter, a sibling that cannot be there, and the operand staying usable after the
/// borrow (§48).
#[test]
fn phase52_interface_source_downcast_differential() {
    let source = include_str!("../../../tests/layers/cast_interface_source.tn");
    assert_eq!(check_both("tn_cast_interface_source", source), "7127");
}

/// Phase 52 52C §49: a struct target for an interface source — the object loaded out of the
/// value (the checker admits the copy only when the struct owns nothing droppable). The
/// differential covers the struct that is there, a struct that implements nothing, and the
/// operand staying usable after the borrow.
#[test]
fn phase52_interface_struct_differential() {
    let source = include_str!("../../../tests/layers/cast_interface_struct.tn");
    assert_eq!(check_both("tn_cast_interface_struct", source), "525");
}

/// Phase 52 52C §46: `is` between two different interfaces is a runtime question, not a
/// fold — a value behind one interface may implement the other, which this differential
/// asserts for both outcomes.
#[test]
fn phase52_is_interface_to_interface_differential() {
    let source = include_str!("../../../tests/layers/is_interface_to_interface.tn");
    assert_eq!(check_both("tn_is_interface_to_interface", source), "123");
}

/// Phase 52 52B §37: the *exact* integer-to-float checked conversion. §37 requires
/// `try_cast<T>()` for the pairs whose whole source domain is not exactly representable in
/// the float destination (`i32 → f32`, `i64 → f64`, `u64 → f64`), and §19's exactness is
/// what the conversion tests: the converted float must come back as the same integer, so
/// the last representable value is `some` and the first that is not is `none`. The
/// differential re-derives the integer from each accepted payload, which is why every line
/// is an exactly-printing integer. It covers both mantissa boundaries (2^24 and 2^53), the
/// unsigned source (2^64), and — the reason the guard exists — the source `MAX` values
/// (`i32::MAX` and `i64::MAX` round up to 2^31 and 2^63, `u64::MAX` to 2^64), which are the
/// only ones the back-conversion cannot take. Both backends must agree.
#[test]
fn phase52_try_cast_int_to_float_differential() {
    let source = include_str!("../../../tests/layers/cast_int_to_float.tn");
    assert_eq!(
        check_both("tn_try_cast_int_to_float", source),
        "16777216-2-16777216-20-2-21474836489007199254740992-290071992547409943-2-922337203685477580810000000000000000000-20"
    );
}

#[test]
fn iter_extension_pack_differential() {
    // Phase 50 §3.4: an extension on a parameterized interface receiver
    // pattern applies to a concrete implementer, and the monomorphized body
    // carries the pattern's type arguments through calls on the receiver.
    if !clang_available() {
        return;
    }
    let source = include_str!("../../../tests/layers/iter_extension_pack.tn");
    assert_eq!(check_both("tn_iter_extension_pack", source), "3");
}

#[test]
fn slice_tail_differential() {
    // Phase 50 §6.3.2: the safe sub-view. A tail is bounds-checked (an
    // out-of-range start aborts), keeps the element type, and works with length,
    // indexing, and iteration.
    if !clang_available() {
        return;
    }
    let source = include_str!("../../../tests/layers/slice_tail.tn");
    assert_eq!(check_both("tn_slice_tail", source), "23704");
}

#[test]
fn slice_range_bounds_differential() {
    // Phase 50 §3.3/§6.3.2: a range bound on a slice is the allocation-free
    // sub-view of the base — `values[a..b]` and the descriptor spellings
    // `..b` / `a..` / `..` — with length, indexing, and iteration over the
    // result.
    if !clang_available() {
        return;
    }
    let source = include_str!("../../../tests/layers/slice_range_bounds.tn");
    assert_eq!(check_both("tn_slice_range_bounds", source), "22225");
}

#[test]
fn range_family_differential() {
    // Phase 50 §3.3: the range family's forms are distinct types and each is
    // nameable (seeded like `Range`/`RangeInclusive`, since `core.range` is a
    // placeholder module — the recorded divergence in `resolve::prelude`). An
    // open-start *value* stops at the element type's domain maximum, and a
    // range over a narrow integer kind widens its count instead of truncating.
    if !clang_available() {
        return;
    }
    let source = include_str!("../../../tests/layers/range_family.tn");
    assert_eq!(check_both("tn_range_family", source), "12353");
}

#[test]
fn range_members_differential() {
    // Phase 50 §3.3: the range family's endpoint members — `Range` reads
    // both, `RangeFrom` a start, `RangeTo`/`RangeToInclusive` an end — as
    // the `{ start, end }` aggregate's field, which the C backend names
    // (`.start`/`.end`) like a slice view's `.len`.
    if !clang_available() {
        return;
    }
    let source = include_str!("../../../tests/layers/range_members.tn");
    assert_eq!(check_both("tn_range_members", source), "132507");
}

#[test]
fn range_full_differential() {
    // Phase 50 §3.3: the fieldless `RangeFull` is nameable and is a zero-sized
    // value, so a signature can take `..@@ — while the same spelling bounds a
    // whole-slice sub-view.
    if !clang_available() {
        return;
    }
    let source = include_str!("../../../tests/layers/range_full.tn");
    assert_eq!(check_both("tn_range_full", source), "43");
}

#[test]
fn slice_range_bounds_check_aborts() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    // Phase 50 §3.3: the sub-view precondition is `0 <= start <= end <= len`,
    // checked before the view is built. A reversed range and an end past the
    // length both abort on both backends.
    let reversed = "function main(): void { let xs = [1, 2, 3]; \
        let bad = xs[2..1]; print(bad.len()); }\n";
    let past_end = "function main(): void { let xs = [1, 2, 3]; \
        let bad = xs[0..9]; print(bad.len()); }\n";
    let _guard = CODEGEN_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    for backend in backends() {
        for (name, source) in [("reversed", reversed), ("past-end", past_end)] {
            let err =
                run_program("tn_slice_range_oob", backend, source).expect_err("expected abort");
            assert!(err.contains("out of bounds"), "{backend}/{name}: {err}");
        }
    }
}

#[test]
fn core_encoding_engine_differential() {
    // Phase 50 §6.3.2: the allocation-free codec engines drive a codec step
    // loop over caller-supplied regions and report the accumulated progress with
    // the final status.
    if !clang_available() {
        return;
    }
    let source = include_str!("../../../tests/layers/core_encoding_engine.tn");
    assert_eq!(check_both("tn_core_encoding_engine", source), "33113121");
}

#[test]
fn iter_extension_pack_generic_differential() {
    // Phase 50 §3.4 with the itable half of P50-I4-R2: an extension on
    // Iterator<T> applies to a *generic* implementer instantiation
    // (ArrayIter<i32>), whose interface value needs a per-instantiation itable.
    if !clang_available() {
        return;
    }
    let source = include_str!("../../../tests/layers/iter_extension_pack_generic.tn");
    assert_eq!(check_both("tn_iter_extension_pack_generic", source), "3");
}

#[test]
fn interface_value_args_differential() {
    // Phase 50 §3.4 (P50-I4-R2): an interface value *type* spelled with its
    // arguments. The parameter declaration Iterator<i32> instantiates the
    // contract signature (next(): i32?) and dispatches through the receiver's
    // ArrayIter<i32> itable; before the argument half the parameter kept the
    // interface's own T and the element type was unsubstituted.
    if !clang_available() {
        return;
    }
    let source = include_str!("../../../tests/layers/interface_value_args.tn");
    assert_eq!(check_both("tn_interface_value_args", source), "6");
}

#[test]
fn interface_value_param_generic_differential() {
    // Phase 50 §3.4 (P50-I4-R2): the same value type inside a *generic* body —
    // Iterator<T> substitutes through the enclosing parameter, so first<i32>
    // reads next() as i32? and the receiver's ArrayIter<i32> itable dispatches.
    if !clang_available() {
        return;
    }
    let source = include_str!("../../../tests/layers/interface_value_param_generic.tn");
    assert_eq!(check_both("tn_interface_value_param_generic", source), "7");
}

#[test]
fn interface_bound_args_differential() {
    // Phase 50 §3.4: a parameterized interface bound reads the implementer
    // clause instantiation, so a matching nominal implementer, a primitive
    // implementer (through its seeded builtin def), and a bound carrying a
    // sibling parameter all satisfy their bounds on both backends.
    if !clang_available() {
        return;
    }
    let source = include_str!("../../../tests/generics/interface_bound_args.tn");
    assert_eq!(check_both("tn_interface_bound_args", source), "143true");
}

#[test]
fn iter_adapter_pack_differential() {
    // Phase 50 §3.4 (P50-08): the prelude does not activate the named
    // iterator-adapter pack — the explicit `import core.iter_adapters.IteratorMethods`
    // does. Each adapter wraps the receiver in its own Iterator<T>
    // implementation, so `map(...).take(2)` stays lazy over a four-element
    // cursor and `fold` consumes it eagerly.
    if !clang_available() {
        return;
    }
    let source = include_str!("../../../tests/layers/iter_adapter_pack.tn");
    assert_eq!(check_both("tn_iter_adapter_pack", source), "34106701");
}

#[test]
fn arrow_expression_body_differential() {
    // A closure's arrow body is its result: it lowers as a return, so a
    // `function(i32) -> i32` argument works, a storing local works, and a void
    // body still runs for its effect on both backends.
    if !clang_available() {
        return;
    }
    let source = include_str!("../../../tests/closures/arrow_expression_body.tn");
    assert_eq!(check_both("tn_arrow_expression_body", source), "422079");
}

#[test]
fn slice_len_differential() {
    // Phase 50 §6.3.3: `Slice<T>.len()` reports a view's element count (the length
    // half of the `{ ptr, len }` view), which the I/O completion algorithms need
    // for a caller-supplied borrowed buffer.
    if !clang_available() {
        return;
    }
    let source = "\
function main(): void {\n\
    let __owner_b: [u8] = [1, 2, 3]; let b: Slice<u8> = __owner_b;\n\
    print(b.len());\n\
    let __owner_xs: [i32] = [7, 8]; let xs: Slice<i32> = __owner_xs;\n\
    print(xs.len());\n\
    let __owner_empty: [u8] = []; let empty: Slice<u8> = __owner_empty;\n\
    print(empty.len());\n\
}\n";
    assert_eq!(check_both("tn_slice_len", source), "320");
}

#[test]
fn interface_receiver_extension_differential() {
    // Phase 48 §5.5 with Phase 50 §3.4: an extension on an interface receiver
    // pattern is found through the receiver's implemented interfaces and its
    // call carries the receiver as an interface value, so the pattern body's
    // `self.mark()` dispatches dynamically on both backends.
    if !clang_available() {
        return;
    }
    let source = r###"interface Marker { @effect_ceiling("may_suspend,opaque_io", "may_suspend,opaque_io")
function mark(read self): i32;
}
struct Yes {
v: i32,
}
Yes implements Marker {
function mark(read self): i32 {
return self.v;
}
}
extension IMethods for Marker {
function doubled(read self): i32 {
return self.mark() + self.mark();
}
}
function main(): void {
let y = Yes(3);
print(y.doubled());
}
"###;
    assert_eq!(check_both("tn_iface_receiver_ext", source), "6");
}

/// `print` shares the frozen Phase 07 §4.8 textual form with template
/// interpolation (Phase 07 §4.9; Phase 08 §5.10/§5.12): a composite is routed
/// through the *same* formatter, so `print(x)` and `` `${x}` `` are
/// byte-identical and both backends agree. Previously both backends refused
/// `print(struct)` with E9003.
#[test]
fn print_of_a_composite_matches_interpolation_on_both_backends() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    let source = "struct P { x: i32, y: i32 }\n\
                  struct Outer { p: P, name: string }\n\
                  function main(): void {\n\
                      let p = P(1, 2);\n\
                      print(p); print(\"|\"); print(`${p}`); print(\"\\n\");\n\
                      let t = (3, 4);\n\
                      print(t); print(\"|\"); print(`${t}`); print(\"\\n\");\n\
                      let a = [5, 6, 7];\n\
                      print(a); print(\"|\"); print(`${a}`); print(\"\\n\");\n\
                      let o = Outer(P(8, 9), \"hi\");\n\
                      print(o); print(\"|\"); print(`${o}`); print(\"\\n\");\n\
                  }\n";
    let out = check_both("tn_print_composite", source);
    let lines: Vec<&str> = out.lines().collect();
    assert_eq!(lines.len(), 4, "unexpected output: {out:?}");
    for line in &lines {
        let (direct, interpolated) = line.split_once('|').expect("`|` separator");
        assert_eq!(
            direct, interpolated,
            "print and interpolation differ: {line:?}"
        );
    }
    // The exact §4.8 text, so a regression in either formatter is caught.
    assert_eq!(lines[0], "{ x: 1, y: 2 }|{ x: 1, y: 2 }");
    assert_eq!(lines[1], "(3, 4)|(3, 4)");
    assert_eq!(lines[2], "[5, 6, 7]|[5, 6, 7]");
    assert_eq!(
        lines[3],
        "{ p: { x: 8, y: 9 }, name: hi }|{ p: { x: 8, y: 9 }, name: hi }"
    );
}

/// Phase 52 (`unknown`, docs/design/unknown-runtime-representation-proposal.md
/// §2.1/§2.6): the box `{ info, payload }` is implemented on the LLVM backend -
/// construction, the `is` identity test, the narrowed payload read and the drop
/// glue. The C backend is frozen (ENG-5.3) and keeps rejecting the value with
/// E0704; the differential run pins that side.
#[test]
fn unknown_box_builds_and_runs_on_llvm() {
    let source = "struct User {\n    id: i32,\n}\n\n\
                  function by_is(value: unknown): i32 {\n    if (value is User) {\n        \
                  return value.id;\n    }\n    return 0;\n}\n\n\
                  function main(): void {\n    let u: unknown = User { id: 7 };\n    \
                  print(by_is(u));\n    let v: unknown = 3;\n    print(by_is(v));\n}\n";
    let out = run_program("unknown_box", "llvm", source).expect("the box must build on LLVM");
    assert_eq!(out.trim(), "70", "{out}");
    assert_c!(
        run_program("unknown_box_c", "c", source).is_err(),
        "the frozen C backend must keep rejecting `unknown`"
    );
}

/// A16-03: an owned struct chain of `levels` nesting levels whose innermost
/// `Handle` owns a `Drop` that prints 7, followed by `print(0)` in `main`.
fn owned_chain_source(levels: usize) -> String {
    let mut s = String::from(
        "import core.ops;\nstruct Handle { id: i32 }\nHandle implements ops.Drop {\n    function drop(read self): void {\n        print(self.id);\n    }\n}\n",
    );
    for k in 0..levels - 1 {
        s += &format!("struct S{k} {{ f: S{} }}\n", k + 1);
    }
    s += &format!("struct S{} {{ h: Handle }}\n", levels - 1);
    let mut expr = String::from("Handle(7)");
    for k in (0..levels).rev() {
        expr = format!("S{k}({expr})");
    }
    s += &format!(
        "function main(): i32 {{\n    let top = {expr};\n    print(0);\n    return 0;\n}}\n"
    );
    s
}

/// The glue depth cap is 32: a 32-level owned chain still drops its innermost
/// value (the destructor runs at scope end, after `print(0)`) on both backends.
#[test]
fn owned_chain_at_glue_depth_cap_runs_on_both_backends() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    assert_eq!(check_both("owned_chain_32", &owned_chain_source(32)), "07");
}

/// A16-03: owned nesting past the glue depth cap is reported as E2204 on both
/// backends instead of silently skipping the innermost destructor.
#[test]
fn owned_chain_past_glue_depth_cap_is_e2204_on_both_backends() {
    let _guard = CODEGEN_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    for backend in backends() {
        let err = run_expect_failure("owned_chain_33", backend, &owned_chain_source(33), &[])
            .expect_err("a 33-level owned chain must not build");
        assert!(err.contains("E2204"), "{backend}:\n{err}");
        assert!(
            err.contains("type nesting exceeds the drop/trace glue limit (32)"),
            "{backend}:\n{err}"
        );
    }
}

const GENERIC_CLASS_FIELD_READ: &str = "class Box<T> { value: T }\n\
function main(): i32 { let b = Box<i32>(7); print(b.value); return 0; }\n";

/// C3/C4 P1: a generic class instance is a per-instance struct with its substituted field.
#[test]
fn generic_class_field_read() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    assert_eq!(
        check_both("generic_class_field_read", GENERIC_CLASS_FIELD_READ),
        "7"
    );
}

/// C3 P2: a method declared in the class body is instantiated per instance.
#[test]
fn generic_class_body_method() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    let source = "class Box<T> { value: T,\n\
        function get(read self): T { return self.value; } }\n\
        function main(): i32 { let b = Box<i32>(7); print(b.get()); return 0; }\n";
    assert_eq!(check_both("generic_class_body_method", source), "7");
}

/// C3 P3: a method added by `extension<T>` over a generic class.
#[test]
fn generic_class_extend_method() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    let source = "class Box<T> { value: T }\n\
        extension<T> Box<T> { function get(read self): T { return self.value; } }\n\
        function main(): i32 { let b = Box<i32>(7); print(b.get()); return 0; }\n";
    assert_eq!(check_both("generic_class_extend_method", source), "7");
}

/// C3 P4: two instances with different arguments get distinct structs.
#[test]
fn generic_class_two_instances() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    let source = "class Box<T> { value: T }\n\
        function main(): i32 { let a = Box<i32>(7); let b = Box<string>(\"a\"); \
        print(a.value); print(b.value); return 0; }\n";
    assert_eq!(check_both("generic_class_two_instances", source), "7a");
}

/// C3 P5: a generic instance passed to a generic function.
#[test]
fn generic_class_passed_to_generic_function() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    let source = "class Box<T> { value: T }\n\
        function id<T>(x: Box<T>): T { return x.value; }\n\
        function main(): i32 { let b = Box<i32>(7); print(id(b)); return 0; }\n";
    assert_eq!(
        check_both("generic_class_passed_to_generic_function", source),
        "7"
    );
}

/// C3 P6: a field write on a generic class instance (`let write`).
#[test]
fn generic_class_field_write() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    let source = "class Box<T> { value: T }\n\
        function main(): i32 { let write b = Box<i32>(1); b.value = 5; print(b.value); return 0; }\n";
    assert_eq!(check_both("generic_class_field_write", source), "5");
}

const GENERIC_NODE_LIST: &str = "class Node<T> { v: T, next: Node<T>? }\n\
function main(): void {\n\
    let head: Node<i32>? = none;\n\
    let i = 0;\n\
    while (i < 3) {\n\
        head = Node<i32>(i * 10, head);\n\
        i = i + 1;\n\
    }\n\
    let sum = 0;\n\
    let cur = head;\n\
    while (let n = cur) {\n\
        sum = sum + n.v;\n\
        cur = n.next;\n\
    }\n\
    print(sum);\n\
}\n";

/// C3 P7: a self-referential generic class (`next: Node<T>?`) builds and walks a list.
#[test]
fn generic_class_self_referential_list() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    assert_eq!(check_both("generic_class_list", GENERIC_NODE_LIST), "30");
}

/// C3 P8: the same list under a collection on every allocation (GC stress).
#[test]
fn generic_class_self_referential_list_gc() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    assert_eq!(
        check_both_env(
            "generic_class_list_gc",
            GENERIC_NODE_LIST,
            &[("TN_GC_THRESHOLD", "1")]
        ),
        "30"
    );
}

/// C3 P8: 100000 instances in a loop complete.
#[test]
fn generic_class_allocation_loop() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    let source = "class Box<T> { value: T }\n\
        function main(): void {\n\
            let i = 0;\n\
            let total = 0;\n\
            while (i < 100000) { let b = Box<i32>(i); total = total + 1; i = i + 1; }\n\
            print(total);\n\
        }\n";
    assert_eq!(check_both("generic_class_alloc_loop", source), "100000");
}

/// C3/C4 P9 (parity guard): a generic class holding a Drop-typed field behaves
/// exactly like the non-generic class holding the same field. A class is
/// GC-traced and not NeedsDrop, so neither runs the field destructor at scope
/// end. Whether a class's owned fields should be dropped is an open design
/// question; this test pins parity, not a drop rule.
#[test]
fn generic_class_owning_field_matches_plain_class() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    let prelude = "import core.ops;\nstruct Handle { id: i32 }\n\
        Handle implements ops.Drop { function drop(read self): void { print(self.id); } }\n";
    let generic = format!(
        "{prelude}class Box<T> {{ value: T }}\n\
         function main(): void {{ let b = Box<Handle>(Handle(3)); print(0); }}\n"
    );
    let plain = format!(
        "{prelude}class Holder {{ h: Handle }}\n\
         function main(): void {{ let b = Holder(Handle(3)); print(0); }}\n"
    );
    let generic_out = check_both("generic_class_drop_parity", &generic);
    let plain_out = check_both("plain_class_drop_parity", &plain);
    assert_eq!(generic_out, plain_out);
}

/// C5b: a virtual method on a generic class instance is an ordinary vtable entry
/// (its instance has no override, so the call answers the declaration's body).
#[test]
fn generic_class_virtual_method_dispatches() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    let source = r###"class Box<T> { value: T,
 @effect_ceiling("may_suspend,opaque_io", "may_suspend,opaque_io") virtual function get(read self): T { return self.value; } }
function main(): void { let b = Box<i32>(7); print(b.get()); }
"###;
    assert_eq!(check_both("generic_class_virtual", source), "7");
}

/// C5b (P22.2.c2, V1): a virtual call through a `B<i32>` reaches the override of the
/// non-generic `D extends B<i32>`; a plain `B<i32>` answers its own body.
#[test]
fn generic_virtual_v1_dispatch() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    let source = std::fs::read_to_string(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../tests/classes/generic_virtual_v1_dispatch.tn"),
    )
    .expect("read generic_virtual_v1_dispatch.tn");
    assert_eq!(check_both("generic_virtual_v1", &source), "21");
}

/// C5b (V2): a generic derived class's override, reached through `B<i32>` and
/// `B<string>`, each instance dispatching through its own vtable.
#[test]
fn generic_virtual_v2_generic_derived() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    let source = std::fs::read_to_string(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../tests/classes/generic_virtual_v2_generic_derived.tn"),
    )
    .expect("read generic_virtual_v2_generic_derived.tn");
    assert_eq!(check_both("generic_virtual_v2", &source), "221");
}

/// C5b (V3): the override's signature is read at the base's arguments (`get(): T`
/// at `B<i32>` is `get(): i32`).
#[test]
fn generic_virtual_v3_substituted_signature() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    let source = std::fs::read_to_string(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../tests/classes/generic_virtual_v3_substituted_signature.tn"),
    )
    .expect("read generic_virtual_v3_substituted_signature.tn");
    assert_eq!(check_both("generic_virtual_v3", &source), "1055");
}

/// C5b (V4): a three-level chain with an override in the middle; the derived classes
/// inherit or override the middle's entry.
#[test]
fn generic_virtual_v4_chain() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    let source = std::fs::read_to_string(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../tests/classes/generic_virtual_v4_chain.tn"),
    )
    .expect("read generic_virtual_v4_chain.tn");
    assert_eq!(check_both("generic_virtual_v4", &source), "232");
}

/// C5b (V5): a runtime `is` test on a generic class target matches the generic
/// instances that derive from it, by their own vtables.
#[test]
fn generic_virtual_v5_is() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    let source = std::fs::read_to_string(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../tests/classes/generic_virtual_v5_is.tn"),
    )
    .expect("read generic_virtual_v5_is.tn");
    assert_eq!(check_both("generic_virtual_v5", &source), "1100");
}

/// C5b (V6): a collection on every allocation keeps each instance's vtable dispatch.
#[test]
fn generic_virtual_v6_gc_stress() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    let source = std::fs::read_to_string(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../tests/classes/generic_virtual_v6_gc_stress.tn"),
    )
    .expect("read generic_virtual_v6_gc_stress.tn");
    assert_eq!(
        check_both_env("generic_virtual_v6", &source, &[("TN_GC_THRESHOLD", "1")]),
        "600"
    );
}

/// C5b: an override whose return type differs from the base's substituted return
/// type is E2608 on both backends (the check, not the backend, reports it).
#[test]
fn generic_virtual_override_mismatch_is_e2608() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    let _guard = CODEGEN_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let source = std::fs::read_to_string(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../tests/classes/generic_virtual_override_mismatch_e2608.tn"),
    )
    .expect("read generic_virtual_override_mismatch_e2608.tn");
    for backend in backends() {
        let err = run_expect_failure("generic_virtual_e2608", backend, &source, &[])
            .expect_err("a mismatched generic override must not build");
        assert!(
            err.contains("E2608"),
            "{backend}:
{err}"
        );
    }
}

/// C5b: a generic method declared on a generic class stays non-virtual (E4809).
#[test]
fn generic_virtual_generic_method_is_e4809() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    let _guard = CODEGEN_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let source = std::fs::read_to_string(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../tests/classes/generic_virtual_generic_method_e4809.tn"),
    )
    .expect("read generic_virtual_generic_method_e4809.tn");
    for backend in backends() {
        let err = run_expect_failure("generic_virtual_e4809", backend, &source, &[])
            .expect_err("a generic virtual method must not build");
        assert!(
            err.contains("E4809"),
            "{backend}:
{err}"
        );
    }
}

/// C5a (P22.2.c2): a non-generic class over a generic base instance inherits the
/// substituted field, writes it, calls the base's method and upcasts to the base.
const GENERIC_BASE_S1: &str = "class B<T> { a: T,
    function get(read self): T { return self.a; } }
class D extends B<i32> { b: i32 }
function main(): void { let d = D(7, 8); print(d.a); print(d.b); d.a = 9;
    print(d.get()); let x: B<i32> = d; print(x.get()); }
";

#[test]
fn generic_base_s1_nongeneric_derived() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    assert_eq!(check_both("generic_base_s1", GENERIC_BASE_S1), "7899");
}

/// C5a S2: `D<U> extends B<U>` used as `D<i32>`; the base instance takes D's argument.
const GENERIC_BASE_S2: &str = "class B<T> { a: T,
    function get(read self): T { return self.a; } }
class D<U> extends B<U> { b: U }
function main(): void { let d = D<i32>(7, 8); print(d.a); print(d.b); d.a = 9;
    print(d.get()); let x: B<i32> = d; print(x.get()); }
";

#[test]
fn generic_base_s2_generic_derived() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    assert_eq!(check_both("generic_base_s2", GENERIC_BASE_S2), "7899");
}

/// C5a S3: a generic derived class over a non-generic base.
const GENERIC_BASE_S3: &str = "class B { a: i32, function get(read self): i32 { return self.a; } }
class D<U> extends B { b: U }
function main(): void { let d = D<i64>(7, 8); print(d.a); print(d.b); print(d.get());
    let x: B = d; print(x.a); }
";

#[test]
fn generic_base_s3_nongeneric_base() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    assert_eq!(check_both("generic_base_s3", GENERIC_BASE_S3), "7877");
}

/// C5a S4: a chain `B<T>` <- `M<U> extends B<U>` <- `L extends M<i32>`.
#[test]
fn generic_base_s4_chain() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    let source = std::fs::read_to_string(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../tests/classes/generic_base_s4_chain.tn"),
    )
    .expect("read generic_base_s4_chain.tn");
    assert_eq!(check_both("generic_base_s4", &source), "123444");
}

/// C5a: a collection on every allocation keeps instances with a generic base and
/// their inherited fields intact (per-instance trace descriptors).
#[test]
fn generic_base_gc_stress() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    let source = std::fs::read_to_string(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../tests/classes/generic_base_gc_stress.tn"),
    )
    .expect("read generic_base_gc_stress.tn");
    assert_eq!(
        check_both_env("generic_base_gc", &source, &[("TN_GC_THRESHOLD", "1")]),
        "60300"
    );
}

/// C5a: `D<i32>` is not a `B<i64>`: the base arguments must agree (E0301).
#[test]
fn generic_base_upcast_mismatch_is_e0301() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    let _guard = CODEGEN_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let source = "class B<T> { a: T }
        class D<U> extends B<U> { b: U }
        function main(): void { let d = D<i32>(1, 2); let x: B<i64> = d; }
";
    for backend in backends() {
        let err = run_expect_failure("generic_base_e0301", backend, source, &[])
            .expect_err("a mismatched base argument must not build");
        assert!(
            err.contains("E0301"),
            "{backend}:
{err}"
        );
    }
}

/// C5b (was the C5a gate): a virtual method on a generic base dispatches; `D<i32>`
/// inherits the base's body, which the upcast call reaches through the vtable.
#[test]
fn generic_base_virtual_method_dispatches() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    let source = r###"class B<T> { a: T,
         @effect_ceiling("may_suspend,opaque_io", "may_suspend,opaque_io") virtual function get(read self): T { return self.a; } }
        class D<U> extends B<U> { b: U }
        function main(): void { let d = D<i32>(1, 2); let x: B<i32> = d; print(x.get()); }
"###;
    assert_eq!(check_both("generic_base_virtual", source), "1");
}

/// C5b (was the C5a gate): a runtime `is` test whose candidates include generic
/// instances matches them by their vtables.
#[test]
fn generic_base_runtime_is_matches_instances() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    let source = "class B<T> { a: T }
        class M<U> extends B<U> { m: U }
        class L extends M<i32> { l: i32 }
        function main(): void { let b: B<i32> = L(1, 2, 3);
        if (b is M<i32>) { print(1); } else { print(0); } }
";
    assert_eq!(check_both("generic_base_is", source), "1");
}

/// C3 emission: a generic instance is a per-instance struct `tn_c<def>_<index>`.
#[test]
fn generic_class_instance_struct_name_in_emitted() {
    if !c_differential() {
        eprintln!("skipping: C backend is frozen (set TN_C_DIFFERENTIAL=1)");
        return;
    }
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    let _guard = CODEGEN_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let build_dir = Tree::new("generic_class_emit");
    std::fs::create_dir_all(&build_dir).expect("create dir");
    let src_path = build_dir.join("generic_class_emit_c.tn");
    std::fs::write(&src_path, GENERIC_CLASS_FIELD_READ).expect("write source");
    let out = Command::new(env!("CARGO_BIN_EXE_tn"))
        .current_dir(&build_dir)
        .arg("build")
        .arg("--emit-c")
        .arg("--backend")
        .arg("c")
        .arg(&src_path)
        .output()
        .expect("launch tn");
    let c = String::from_utf8_lossy(&out.stdout);
    let has_instance_struct = c.lines().any(|line| {
        line.starts_with("typedef struct tn_c")
            && line.ends_with(" {")
            && line
                .trim_start_matches("typedef struct tn_c")
                .split(' ')
                .next()
                .is_some_and(|key| key.contains('_'))
    });
    assert!(has_instance_struct, "no per-instance class struct in:\n{c}");
}

/// C4 emission: the LLVM backend names a generic instance's aggregate
/// `%tn_c<def>_<index>` (the same index as the C backend's `tn_c<def>_<index>`).
#[test]
fn generic_class_instance_type_name_in_emitted_llvm() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    let _guard = CODEGEN_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let build_dir = Tree::new("generic_class_emit_llvm");
    std::fs::create_dir_all(&build_dir).expect("create dir");
    let src_path = build_dir.join("generic_class_emit_llvm.tn");
    std::fs::write(&src_path, GENERIC_CLASS_FIELD_READ).expect("write source");
    let out = Command::new(env!("CARGO_BIN_EXE_tn"))
        .current_dir(&build_dir)
        .arg("build")
        .arg("--emit-llvm")
        .arg("--backend")
        .arg("llvm")
        .arg(&src_path)
        .output()
        .expect("launch tn");
    let ir = String::from_utf8_lossy(&out.stdout);
    let has_instance_type = ir.lines().any(|line| {
        line.starts_with("%tn_c")
            && line.contains(" = type { ptr, ")
            && line
                .trim_start_matches("%tn_c")
                .split(' ')
                .next()
                .is_some_and(|key| key.contains('_'))
    });
    assert!(has_instance_type, "no per-instance class type in:\n{ir}");
}

/// Reads a class monomorphization fixture from `tests/classes` (C5c).
fn c5c_fixture(name: &str) -> String {
    std::fs::read_to_string(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../tests/classes")
            .join(name),
    )
    .unwrap_or_else(|e| panic!("read {name}: {e}"))
}

/// C5c (P22.2.c2, I1): a generic class instance is used as an interface value; the
/// implementation is the same for every instance.
#[test]
fn generic_iface_i1_value() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    assert_eq!(
        check_both(
            "generic_iface_i1",
            &c5c_fixture("generic_iface_i1_value.tn")
        ),
        "11"
    );
}

/// C5c (I2): a generic interface implemented by a generic class; `Getter<i32>` and
/// `Getter<bool>` read their own instance's field.
#[test]
fn generic_iface_i2_generic_interface() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    assert_eq!(
        check_both(
            "generic_iface_i2",
            &c5c_fixture("generic_iface_i2_generic_iface.tn")
        ),
        "71"
    );
}

/// C5c (I3): a static bound resolves to the generic class instance's own method.
#[test]
fn generic_iface_i3_static_bound() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    assert_eq!(
        check_both(
            "generic_iface_i3",
            &c5c_fixture("generic_iface_i3_bound.tn")
        ),
        "56"
    );
}

/// C5c (I4): a derived generic instance with a virtual override that also implements
/// an interface.
#[test]
fn generic_iface_i4_derived_virtual() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    assert_eq!(
        check_both(
            "generic_iface_i4",
            &c5c_fixture("generic_iface_i4_derived_virtual.tn")
        ),
        "402"
    );
}

/// C5c (I5): a default method of the interface runs for a generic class instance, and
/// an `is` test on the interface value matches the instance.
#[test]
fn generic_iface_i5_default_method() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    assert_eq!(
        check_both(
            "generic_iface_i5",
            &c5c_fixture("generic_iface_i5_default.tn")
        ),
        "521"
    );
}

/// C5c (I6): a collection on every allocation keeps each interface value's instance and
/// its itable dispatch intact.
#[test]
fn generic_iface_i6_gc_stress() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    assert_eq!(
        check_both_env(
            "generic_iface_i6",
            &c5c_fixture("generic_iface_i6_gc_stress.tn"),
            &[("TN_GC_THRESHOLD", "1")]
        ),
        "4950"
    );
}

/// C5c: an inline `implements` clause on a generic class (its own declaration).
#[test]
fn generic_iface_i7_inline_implements() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    assert_eq!(
        check_both(
            "generic_iface_i7",
            &c5c_fixture("generic_iface_i7_inline.tn")
        ),
        "44"
    );
}

/// C5c: `is` on an interface value tells two instances of one generic class apart.
#[test]
fn generic_iface_i8_is_instances() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    assert_eq!(
        check_both(
            "generic_iface_i8",
            &c5c_fixture("generic_iface_i8_is_instances.tn")
        ),
        "331010"
    );
}

/// CR-hir-05: a field store through an indexed element must actually write the
/// element. The MIR lowering binds `a[i]` as a write view (`AccessIndexRef`),
/// which is only sound for an addressable element (a local's element or a slice
/// element); the store used to be refused, and a naive view through a value
/// array silently wrote a copy.
#[test]
fn indexed_element_field_store() {
    let source = "\
struct P { x: i32 }\n\
function main(): void {\n\
    let s = [P(1), P(2), P(3)];\n\
    let a: [P; 3] = [P(4), P(5), P(6)];\n\
    let i = 1;\n\
    s[i].x = 7;\n\
    a[0].x = 9;\n\
    print(s[1].x);\n\
    print(a[0].x);\n\
    print(a[2].x);\n\
}\n";
    assert_eq!(check_both("tn_indexed_element_field_store", source), "796");
}

/// A29-03 (phase-29 Â§5.7/Â§6.5): the same program produces the same stdout at
/// A34-12 (phase-34 §5.11/§9, P34.5.11): `-O2` must not change what a program means.
/// Three optimizable shapes, each compared against `-O0`:
///
/// - a **float reduction** (the autovectorizer's prime target): strict FP is the
///   default, so the sum is bit-identical at both levels (`53.25`);
/// - an **overlapping array loop** (`buf[i + 1] = buf[i] + 1`): the vectorizer may
///   only widen it if it respects the loop-carried dependence, so the answer stays
///   `158` (a no-alias assumption gives `128`);
/// - a **gather** with a lane index past the end: it still aborts at `-O2` — the
///   per-lane bounds check is not optimized away.
#[test]
fn o2_matches_o0_on_float_autovec_and_aliasing() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    let _guard = CODEGEN_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let build_dir = Tree::new("tn_opt_autovec_diff");
    std::fs::create_dir_all(&build_dir).expect("create tree");

    let reduction = "\
function main(): void {\n\
    let xs: [f64; 8] = [0.5, 1.25, 2.5, 3.75, 5.0, 6.25, 7.5, 8.75];\n\
    let sum = 0.0;\n\
    let i = 0;\n\
    while (i < 8) {\n\
        sum = sum + xs[i] * 1.5;\n\
        i = i + 1;\n\
    }\n\
    print(sum);\n\
}\n";

    let aliasing = "\
function main(): void {\n\
    let buf: [i32; 8] = [1, 2, 3, 4, 5, 6, 7, 8];\n\
    let i = 0;\n\
    while (i < 5) {\n\
        buf[i + 1] = buf[i] + 1;\n\
        i = i + 1;\n\
    }\n\
    print(buf[0]);\n\
    print(buf[4]);\n\
    print(buf[7]);\n\
}\n";

    let gather_oob = "\
function main(): void {\n\
    let xs = [10, 20, 30, 40, 50, 60];\n\
    let g = gather(xs, simd(9, 0, 3, 2));\n\
    print(g[0]);\n\
}\n";

    for backend in backends() {
        let (o0, _, o0_exit) = run_opt(&build_dir, backend, "-O0", reduction);
        let (o2, o2_err, o2_exit) = run_opt(&build_dir, backend, "-O2", reduction);
        assert_eq!(
            o0_exit,
            Some(0),
            "{backend}: -O0 reduction failed: {o2_err}"
        );
        assert_eq!(
            o2_exit,
            Some(0),
            "{backend}: -O2 reduction failed: {o2_err}"
        );
        assert_eq!(o2, o0, "{backend}: `-O2` changed the float reduction");
        assert_eq!(o0.trim(), "53.25", "{backend}");

        let (a0, _, a0_exit) = run_opt(&build_dir, backend, "-O0", aliasing);
        let (a2, a2_err, a2_exit) = run_opt(&build_dir, backend, "-O2", aliasing);
        assert_eq!(a0_exit, Some(0), "{backend}: -O0 aliasing failed: {a2_err}");
        assert_eq!(a2_exit, Some(0), "{backend}: -O2 aliasing failed: {a2_err}");
        assert_eq!(
            a2, a0,
            "{backend}: `-O2` assumed no aliasing in a loop that has a dependence"
        );
        assert_eq!(a0.trim(), "158", "{backend}");

        let (_, g_err, g_exit) = run_opt(&build_dir, backend, "-O2", gather_oob);
        assert_ne!(
            g_exit,
            Some(0),
            "{backend}: an out-of-range gather lane must abort even at -O2: {g_err}"
        );
        assert!(
            g_err.contains("index out of bounds"),
            "{backend}: expected the bounds abort, got {g_err}"
        );
    }
}

/// `-O0` and `-O2`, including one backed by the managed heap, and the `-O2` build
/// stays correct with collection forced at every allocation (`TN_GC_THRESHOLD=1`).
///
/// `-O2` is where a conservative collector that relied on values staying in
/// stack slots loses a register-held root; the forced-threshold run is the
/// stress half of that case.
#[test]
fn o2_matches_o0_on_a_gc_program() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    let _guard = CODEGEN_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let build_dir = Tree::new("tn_opt_gc_diff");
    std::fs::create_dir_all(&build_dir).expect("create tree");

    let source = "\
class Node {
    value: i32,
}
function make(n: i32): Node {
    return Node(n);
}
function main(): void {
    let i = 0;
    let last = make(0);
    while (i < 200) {
        let next = make(i);
        last = next;
        i = i + 1;
    }
    print(last.value);
    print(`x=${last.value}`);
}
";

    let run = |opt: &str, env: &[(&str, &str)]| -> String {
        let uniq = RUN_COUNTER.fetch_add(1, Ordering::Relaxed);
        let tag: String = format!("llvm{opt}")
            .chars()
            .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
            .collect();
        let src_path = build_dir.join(format!("gc_{tag}_{uniq}.tn"));
        std::fs::write(&src_path, source).expect("write source");
        let exe = build_dir.join(format!("gc_{tag}_{uniq}_{}.exe", std::process::id()));
        let build = Command::new(env!("CARGO_BIN_EXE_tn"))
            .current_dir(&build_dir)
            .arg("build")
            .arg(opt)
            .arg("--backend")
            .arg("llvm")
            .arg(&src_path)
            .arg("-o")
            .arg(&exe)
            .output()
            .expect("launch tn");
        assert!(
            build.status.success(),
            "tn build ({opt}) failed:\n{}",
            String::from_utf8_lossy(&build.stderr)
        );
        let mut run = Command::new(&exe);
        run.current_dir(&build_dir).stdin(Stdio::null());
        for (name, value) in env {
            run.env(name, value);
        }
        let out = run.output().expect("run program");
        assert_eq!(
            out.status.code(),
            Some(0),
            "{opt} program failed:\n{}",
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8_lossy(&out.stdout).into_owned()
    };

    let o0 = run("-O0", &[]);
    let o2 = run("-O2", &[]);
    assert_eq!(o0, o2, "`-O2` changed the program's output");
    assert_eq!(o0, "199x=199");
    // Forced collection at every allocation on the optimized build.
    let o2_gc = run("-O2", &[("TN_GC_THRESHOLD", "1")]);
    assert_eq!(
        o2_gc, o0,
        "forced collection under `-O2` changed the program's output"
    );
}

/// Phase 45 rev 20 (A45-07): a top-level `let` global's symbol is `tn_g_<name>`, so inserting an
/// unrelated declaration before it does not rename it (the old `tn_g<DefId>` spelling did), and the
/// n-th global of the same name takes a `_<n>` suffix.
#[test]
fn global_symbols_are_stable_under_unrelated_insertions() {
    let base = "\
let counter: i32 = 0;\n\
function main(): void {\n\
    counter += 1;\n\
    print(counter);\n\
}\n";
    let shifted = "\
struct Unrelated { a: i32 }\n\
function unrelated(): i32 { return 7; }\n\
let counter: i32 = 0;\n\
function main(): void {\n\
    counter += 1;\n\
    print(counter);\n\
}\n";
    let first = emit_llvm_ir("tn_global_symbol_base", base);
    let second = emit_llvm_ir("tn_global_symbol_shifted", shifted);
    assert!(first.contains("@tn_g_counter = internal global"), "{first}");
    assert!(
        second.contains("@tn_g_counter = internal global"),
        "an unrelated declaration renamed the global: {second}"
    );
    assert_eq!(check_both("tn_global_symbol_run", shifted), "1");
}

#[test]
fn enum_payload_roots_and_layout_gc_and_no_gc() {
    if !clang_available() {
        eprintln!("skipping: clang not found on PATH");
        return;
    }
    let _guard = CODEGEN_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    for name in ["enum_payload_root", "enum_payload_layout"] {
        let tree = Tree::new(name);
        std::fs::create_dir_all(&tree).unwrap();
        let file = tree.join(format!("{name}.tn"));
        let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/gc");
        std::fs::copy(source.join(format!("{name}.tn")), &file).unwrap();
        let expected = std::fs::read_to_string(source.join(format!("{name}.expected"))).unwrap();
        for opt in ["-O0", "-O2"] {
            for no_gc in [false, true] {
                let mut flags = vec![opt];
                if no_gc {
                    flags.push("--no-gc");
                }
                let actual = run_built_env(
                    name,
                    "llvm",
                    &tree,
                    &file,
                    &[("TN_GC_THRESHOLD", "1")],
                    &flags,
                )
                .unwrap_or_else(|e| panic!("{name} {flags:?}: {e}"));
                assert_eq!(actual.trim_end(), expected.trim_end(), "{name} {flags:?}");
            }
        }
    }
}

#[test]
fn write_tuple_field_argument_preserves_storage_gc_and_no_gc() {
    let _guard = CODEGEN_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let source = include_str!("../../../tests/access/write_tuple_field_argument.tn");
    let expected = include_str!("../../../tests/access/write_tuple_field_argument.expected");
    for opt in ["-O0", "-O2"] {
        for no_gc in [false, true] {
            let mut flags = vec![opt];
            if no_gc {
                flags.push("--no-gc");
            }
            let actual = run_program_flags("write_tuple_field_argument", "llvm", source, &flags)
                .unwrap_or_else(|e| panic!("{opt}, no_gc={no_gc}: {e}"));
            assert_eq!(
                actual.replace("\r\n", "\n").trim_end(),
                expected.replace("\r\n", "\n").trim_end(),
                "{opt}, no_gc={no_gc}"
            );
        }
    }
}

#[test]
fn codec_owning_inputs_gc_and_no_gc() {
    let _guard = CODEGEN_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let cases = [
        (
            "encoding_owning_inputs",
            include_str!("../../../tests/layers/encoding_owning_inputs.tn"),
            include_str!("../../../tests/layers/encoding_owning_inputs.expected"),
        ),
        (
            "encoding_borrowed_factory",
            include_str!("../../../tests/layers/encoding_borrowed_factory.tn"),
            include_str!("../../../tests/layers/encoding_borrowed_factory.expected"),
        ),
        (
            "encoding_utf8",
            include_str!("../../../tests/layers/alloc_encoding_utf8.tn"),
            include_str!("../../../tests/layers/alloc_encoding_utf8.expected"),
        ),
        (
            "encoding_erased_adapter",
            include_str!("../../../tests/layers/encoding_erased_adapter.tn"),
            include_str!("../../../tests/layers/encoding_erased_adapter.expected"),
        ),
    ];
    for opt in ["-O0", "-O2"] {
        for no_gc in [false, true] {
            let mut flags = vec![opt];
            if no_gc {
                flags.push("--no-gc");
            }
            for (name, source, expected) in cases {
                let source = if no_gc && name == "encoding_owning_inputs" {
                    source.replace(
                        "    exercise();",
                        "    testing.assert_no_leak(() => { exercise(); });",
                    )
                } else {
                    source.to_string()
                };
                let actual = run_program_flags(name, "llvm", &source, &flags)
                    .unwrap_or_else(|e| panic!("{name}, {opt}, no_gc={no_gc}: {e}"));
                assert_eq!(
                    actual.replace("\r\n", "\n").trim_end(),
                    expected.replace("\r\n", "\n").trim_end(),
                    "{name}, {opt}, no_gc={no_gc}"
                );
            }
            for (name, source, codes) in [
                (
                    "codec_borrowed_owner_move",
                    include_str!("../../../tests/access/codec_adapter_borrowed_owner_move.tn"),
                    &["E1103"][..],
                ),
                (
                    "codec_use_after_move",
                    include_str!("../../../tests/access/codec_adapter_use_after_move.tn"),
                    &["E0801"][..],
                ),
                (
                    "codec_ownership",
                    include_str!("../../../tests/access/codec_adapter_ownership.tn"),
                    &["E2510"][..],
                ),
            ] {
                let error = run_program_flags(name, "llvm", source, &flags)
                    .expect_err("invalid ownership must be rejected");
                for code in codes {
                    assert!(
                        error.contains(&format!("error[{code}]")),
                        "{name}, {opt}, no_gc={no_gc}: {error}"
                    );
                }
            }
        }
    }
}
