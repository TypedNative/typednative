use std::process::{Command, Stdio};
use std::time::{Duration, Instant};
use test_support::scratch::Scratch;

#[test]
fn cooperative_tasks_preserve_lifetimes_roots_and_scope_ownership() {
    let scratch = Scratch::new("async-runtime");
    let source = scratch.join("probe.c");
    std::fs::write(
        &source,
        format!(
            "{}\n{}\n{}",
            include_str!("async_test_warnings.h"),
            runtime_c::GC_RUNTIME,
            include_str!("async_runtime.c")
        ),
    )
    .unwrap();
    for no_gc in [false, true] {
        for opt in ["-O0", "-O2"] {
            let exe = scratch.join("probe.exe");
            let mut build = Command::new("clang");
            build
                .args([
                    "-std=c11",
                    "-D_GNU_SOURCE",
                    "-Wall",
                    "-Wextra",
                    "-Werror",
                    "-Wno-unused-function",
                    "-Wno-unused-variable",
                    "-Wno-unused-parameter",
                    opt,
                    "-DTN_ALLOC_COUNTERS",
                    "-Wno-deprecated-declarations",
                    if no_gc { "-DTN_NO_GC" } else { "-UTN_NO_GC" },
                ])
                .arg(&source)
                .arg("-o")
                .arg(&exe);
            if !cfg!(windows) {
                build.args(["-pthread", "-lm"]);
            }
            let out = build.output().unwrap();
            assert!(
                out.status.success(),
                "{}",
                String::from_utf8_lossy(&out.stderr)
            );
            if no_gc {
                let ir = scratch.join("no-gc.ll");
                let out = Command::new("clang")
                    .args([
                        "-std=c11",
                        "-D_GNU_SOURCE",
                        "-DTN_NO_GC",
                        "-Wno-deprecated-declarations",
                        opt,
                        "-S",
                        "-emit-llvm",
                    ])
                    .arg(&source)
                    .arg("-o")
                    .arg(&ir)
                    .output()
                    .unwrap();
                assert!(
                    out.status.success(),
                    "{}",
                    String::from_utf8_lossy(&out.stderr)
                );
                let ir = std::fs::read_to_string(ir).unwrap();
                for definition in ir.split("define ").skip(1) {
                    let body = definition.split("\n}").next().unwrap();
                    let signature = body.lines().next().unwrap();
                    if signature.contains("@tn_async_") {
                        assert!(
                            !body.contains("@tn_gc_") && !body.contains("@tn_no_gc_abort"),
                            "collector call in {signature}"
                        );
                    }
                }
            }
            for mode in [
                "ok",
                "reentrant",
                "take-pending",
                "take-twice",
                "spawn-outside",
                "bad-align",
                "overflow",
                "release-owned",
                "spawn-closed",
            ] {
                let mut child = Command::new(&exe)
                    .arg(mode)
                    .stdout(Stdio::piped())
                    .stderr(Stdio::piped())
                    .spawn()
                    .unwrap();
                let deadline = Instant::now() + Duration::from_secs(30);
                while child.try_wait().unwrap().is_none() {
                    if Instant::now() >= deadline {
                        child.kill().unwrap();
                        let out = child.wait_with_output().unwrap();
                        panic!(
                            "no_gc={no_gc} {opt} {mode} timed out: {}",
                            String::from_utf8_lossy(&out.stderr)
                        );
                    }
                    std::thread::sleep(Duration::from_millis(10));
                }
                let out = child.wait_with_output().unwrap();
                let err = String::from_utf8_lossy(&out.stderr);
                if mode == "ok" {
                    assert!(out.status.success(), "no_gc={no_gc} {opt}: {err}");
                } else {
                    assert!(
                        !out.status.success() && err.contains("typednative: async:"),
                        "no_gc={no_gc} {opt} {mode}: {err}"
                    );
                }
                eprintln!("no_gc={no_gc} {opt} {mode}: passed");
            }
        }
    }
}
