//! Phase 47 increment B (§13 row B): the runtime's parallel-region worker slot.
//!
//! The compiler emits `tn_parallel_region_enter(<requested workers>)` and
//! `tn_parallel_region_exit()` around every `parallel` region, and the runtime grants
//! `min(request, capacity)`: design §5 makes `workers` a *desired maximum*, and the
//! capacity is one until a hosted backend installs one (§46's single-slot fallback),
//! so an unconfigured runtime still grants that one slot and the region's exit is its
//! implicit join. This drives the ABI directly — the frames must stack, because a
//! nested region is a region too, and an unbalanced exit is a no-op — while the
//! generated code's observable behavior stays covered by the codegen differentials
//! (`parallel_region`, `parallel_for`).
//!
//! Skipped when `clang` is not on `PATH`, matching the repository's other
//! codegen-under-clang tests.

use std::path::{Path, PathBuf};
use std::process::Command;

fn clang_available() -> bool {
    Command::new("clang")
        .arg("--version")
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false)
}

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join("..")
}

/// Compiles a driver against the shared runtime and runs it, returning stdout.
fn compile_and_run(name: &str, driver: &str) -> Result<String, String> {
    let dir = repo_root().join("target").join("runtime_c_tests");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let source = format!(
        "#include <stdint.h>\n#include <stdio.h>\n#include <stdlib.h>\n#include <string.h>\n{}{}",
        runtime_c::GC_RUNTIME,
        driver
    );
    let c_path = dir.join(format!("{name}.c"));
    let exe = dir.join(format!("{name}.exe"));
    std::fs::write(&c_path, source).map_err(|e| e.to_string())?;

    let build = Command::new("clang")
        .arg(&c_path)
        .arg("-O0")
        .arg("-Wno-deprecated-declarations")
        .args(test_support::runtime_link_args())
        .arg("-o")
        .arg(&exe)
        .output()
        .map_err(|e| format!("failed to run clang: {e}"))?;
    if !build.status.success() {
        return Err(format!(
            "clang failed for {name}:\n{}",
            String::from_utf8_lossy(&build.stderr)
        ));
    }

    let output = Command::new(&exe)
        .output()
        .map_err(|e| format!("failed to run {name}: {e}"))?;
    if !output.status.success() {
        return Err(format!(
            "`{name}` exited with {:?}\nstderr:\n{}",
            output.status.code(),
            String::from_utf8_lossy(&output.stderr)
        ));
    }
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

/// Reports the granted slot at each step of a nested, then unbalanced, sequence.
const SLOT_DRIVER: &str = r##"
static void tn_show(const char* label) {
    printf("%s=%lld\n", label, (long long)tn_parallel_active_slot());
}

int main(void) {
    /* The hosted runtime installs the platform's thread backend lazily, so an explicit
       capacity of one is what pins the single-slot fallback ("a wider request is granted as
       what the platform can provide"); the hosted default is covered by `parallel_for.rs`. */
    tn_parallel_set_backend(0, 0, 1);
    tn_show("none");              /* -1: no region is active */
    tn_parallel_region_enter(1);
    tn_show("outer");             /* 1 */
    tn_parallel_region_enter(8);  /* no backend: the capacity is one, so the grant is one */
    tn_show("nested");
    tn_parallel_region_exit();
    tn_show("outer-again");       /* the nested exit restores the outer frame */
    tn_parallel_region_exit();
    tn_show("none-again");
    tn_parallel_region_exit();    /* an unbalanced exit is a no-op */
    tn_show("still-none");
    /* A hosted backend reports a real capacity, and the grant becomes
       min(request, capacity). No dispatch happens here, so the spawn/join slots stay unset. */
    tn_parallel_set_backend(0, 0, 4);
    tn_parallel_region_enter(4);
    tn_show("granted-4");         /* 4 */
    tn_parallel_region_enter(2);
    tn_show("nested-2");          /* 2 */
    tn_parallel_region_exit();
    tn_parallel_region_enter(8);
    tn_show("clamped-8");         /* 4: the capacity is the ceiling */
    tn_parallel_region_exit();
    tn_show("back-to-4");         /* the wide nested exit restores the outer frame */
    tn_parallel_region_exit();
    return 0;
}
"##;

#[test]
fn the_region_grant_follows_the_request_and_frames_stack() {
    if !clang_available() {
        eprintln!("skipping: clang is not on PATH");
        return;
    }
    let stdout =
        compile_and_run("parallel_region_slot", SLOT_DRIVER).expect("parallel region slot run");
    // Windows console output translates LF to CRLF; compare on normalized text.
    let stdout = stdout.replace("\r\n", "\n");
    assert_eq!(
        stdout,
        "none=-1\nouter=1\nnested=1\nouter-again=1\nnone-again=-1\nstill-none=-1\n\
        granted-4=4\nnested-2=2\nclamped-8=4\nback-to-4=4\n"
    );
}
