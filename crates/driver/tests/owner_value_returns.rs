//! Phase15rev8 section5.1c: native owner headers, payload Drop and value transfer.
use std::path::Path;
use std::process::Command;
use test_support::scratch::Scratch;

#[test]
fn owner_value_returns_preserve_values_and_remove_only_headers() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let scratch = Scratch::new("owner-value-returns");
    let mut failures = Vec::new();
    for fixture in [
        "owner_value_return_budget",
        "owner_value_return",
        "owner_value_return_fences",
    ] {
        let source = root.join(format!("tests/storage/{fixture}.tn"));
        std::fs::copy(source, scratch.join("main.tn")).unwrap();
        let expected =
            std::fs::read_to_string(root.join(format!("tests/storage/{fixture}.expected")))
                .unwrap()
                .replace("\r\n", "\n");
        for opt in ["-O0", "-O2"] {
            for no_gc in [false, true] {
                let compiler = std::env::var_os("TN_OWNER_RETURNS_COMPILER")
                    .unwrap_or_else(|| env!("CARGO_BIN_EXE_tn").into());
                let mut cmd = Command::new(compiler);
                let exe = scratch.join("owner.exe");
                cmd.current_dir(&*scratch)
                    .args(["build", "--backend", "llvm", opt, "main.tn", "-o"])
                    .arg(&exe);
                if no_gc {
                    cmd.arg("--no-gc");
                }
                let build = cmd.output().expect("build native owner-return fixture");
                assert!(
                    build.status.success(),
                    "{}",
                    String::from_utf8_lossy(&build.stderr)
                );
                let out = Command::new(&exe)
                    .output()
                    .expect("run native owner-return fixture");
                let actual = String::from_utf8_lossy(&out.stdout).replace("\r\n", "\n");
                eprintln!(
                    "{fixture} {opt} no_gc={no_gc}: {:?}\n{actual}{}",
                    out.status.code(),
                    String::from_utf8_lossy(&out.stderr)
                );
                if !out.status.success() || actual.trim() != expected.trim() {
                    failures.push(format!(
                        "{fixture} {opt} no_gc={no_gc}: {:?}\n{actual}{}",
                        out.status.code(),
                        String::from_utf8_lossy(&out.stderr)
                    ));
                }
            }
        }
    }
    let compiler = std::env::var_os("TN_OWNER_RETURNS_COMPILER")
        .unwrap_or_else(|| env!("CARGO_BIN_EXE_tn").into());
    std::fs::copy(
        root.join("tests/storage/owner_value_return_bounds.tn"),
        scratch.join("bounds.tn"),
    )
    .unwrap();
    let bounds = Command::new(compiler)
        .current_dir(&*scratch)
        .args(["check", "bounds.tn", "--explain-memory"])
        .output()
        .unwrap();
    let memory = format!(
        "{}\n{}",
        String::from_utf8_lossy(&bounds.stdout),
        String::from_utf8_lossy(&bounds.stderr)
    )
    .replace("\r\n", "\n");
    assert!(bounds.status.success(), "{memory}");
    for name in ["explicit_owner", "huge_owner_value", "recursion_fenced"] {
        let block = memory
            .split(&format!("{name}:\n"))
            .nth(1)
            .expect("owner memory decision");
        let block = block.lines().take(5).collect::<Vec<_>>().join("\n");
        assert!(block.contains("location: heap"), "{name}: {block}");
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn owner_value_return_default_allocator_stays_rooted_across_collection() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let scratch = Scratch::new("owner-value-return-gc");
    std::fs::copy(
        root.join("tests/storage/owner_value_return_gc.tn"),
        scratch.join("main.tn"),
    )
    .unwrap();
    let expected =
        std::fs::read_to_string(root.join("tests/storage/owner_value_return_gc.expected"))
            .unwrap()
            .replace("\r\n", "\n");
    let compiler = std::env::var_os("TN_OWNER_RETURNS_COMPILER")
        .unwrap_or_else(|| env!("CARGO_BIN_EXE_tn").into());
    for opt in ["-O0", "-O2"] {
        let exe = scratch.join("owner-gc.exe");
        let build = Command::new(&compiler)
            .current_dir(&*scratch)
            .args([
                "build",
                "--backend",
                "llvm",
                opt,
                "main.tn",
                "--explain-memory",
                "-o",
            ])
            .arg(&exe)
            .output()
            .unwrap();
        let memory = format!(
            "{}\n{}",
            String::from_utf8_lossy(&build.stdout),
            String::from_utf8_lossy(&build.stderr)
        )
        .replace("\r\n", "\n");
        assert!(build.status.success(), "{opt}: {memory}");
        let decision = memory
            .split("gc_return_value:\n")
            .nth(1)
            .expect("GC factory placement decision");
        let decision = decision.lines().take(5).collect::<Vec<_>>().join("\n");
        assert!(
            decision.contains("location: stack")
                && decision.contains("frame-bounded (owned value return)"),
            "{opt}: must exercise the new stack proof before executing GC fixture: {decision}"
        );
        let out = Command::new(&exe)
            .env("TN_GC_THRESHOLD", "1")
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{opt}: {:?}: {}",
            out.status.code(),
            String::from_utf8_lossy(&out.stderr)
        );
        assert_eq!(
            String::from_utf8_lossy(&out.stdout)
                .replace("\r\n", "\n")
                .trim(),
            expected.trim()
        );
        eprintln!(
            "GC roots {opt}: stack proof confirmed; 96 payload fields preserved after two explicit collections"
        );
    }
}
