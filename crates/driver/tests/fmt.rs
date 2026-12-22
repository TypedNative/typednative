//! `tn fmt` integration tests: canonical output, idempotence, and `--write`.

use std::path::{Path, PathBuf};
use std::process::Command;

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join("..")
}

#[test]
fn fmt_preserves_spawn_expression_and_block_execution() {
    let scratch = test_support::scratch::Scratch::new("fmt-spawn-forms");
    let original = scratch.join("original.tn");
    let formatted = scratch.join("formatted.tn");
    std::fs::write(
        &original,
        include_str!("../../../tests/parallel/async_spawn_forms.tn"),
    )
    .unwrap();
    let compiler = env!("CARGO_BIN_EXE_tn");
    let output = Command::new(compiler)
        .arg("fmt")
        .arg(&original)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    std::fs::write(&formatted, output.stdout).unwrap();
    for opt in ["-O0", "-O2"] {
        for no_gc in [false, true] {
            for source in [&original, &formatted] {
                let mut command = Command::new(compiler);
                command
                    .current_dir(&*scratch)
                    .args(["run", opt])
                    .arg(source);
                if no_gc {
                    command.arg("--no-gc");
                }
                let output = command.output().unwrap();
                assert!(
                    output.status.success(),
                    "{}",
                    String::from_utf8_lossy(&output.stderr)
                );
                assert_eq!(
                    String::from_utf8(output.stdout)
                        .unwrap()
                        .replace("\r\n", "\n"),
                    "1\n",
                    "{source:?}, {opt}, no_gc={no_gc}"
                );
            }
        }
    }
}

#[test]
fn fmt_preserves_native_test_functions_and_bodies() {
    let dir = test_support::scratch::Scratch::new("fmt-native-functions");
    let input = dir.join("native.tn");
    std::fs::write(
        &input,
        "@test\nfunction retained(): void { only_in_test(); }\nfunction main(): void {}\n",
    )
    .unwrap();
    let first = Command::new(env!("CARGO_BIN_EXE_tn"))
        .args(["fmt", "--write"])
        .arg(&input)
        .output()
        .unwrap();
    assert!(
        first.status.success(),
        "{}",
        String::from_utf8_lossy(&first.stderr)
    );
    let formatted = std::fs::read_to_string(&input).unwrap();
    assert!(formatted.contains("@test"), "lost native test: {formatted}");
    assert!(formatted.contains("function retained"));
    assert!(formatted.contains("only_in_test()"));
    let twice = Command::new(env!("CARGO_BIN_EXE_tn"))
        .arg("fmt")
        .arg(&input)
        .output()
        .unwrap();
    assert!(twice.status.success());
    assert_eq!(formatted, String::from_utf8(twice.stdout).unwrap());
}

#[test]
fn fmt_is_idempotent_over_corpus() {
    fn collect(dir: &Path, out: &mut Vec<PathBuf>) {
        if let Ok(entries) = std::fs::read_dir(dir) {
            for entry in entries.flatten() {
                let path = entry.path();
                if path.is_dir() {
                    collect(&path, out);
                } else if path.extension().and_then(|e| e.to_str()) == Some("tn") {
                    out.push(path);
                }
            }
        }
    }
    let mut files = Vec::new();
    collect(&repo_root().join("tests"), &mut files);
    files.sort();
    assert!(!files.is_empty(), "no `.tn` files found");

    let scratch = repo_root()
        .join("target")
        .join("tn_tests")
        .join("fmt_idempotent");
    let _ = std::fs::remove_dir_all(&scratch);
    std::fs::create_dir_all(&scratch).expect("create scratch");

    // One independent pair of `tn fmt` runs per fixture, on the shared worker pool.
    let failures: Vec<String> = test_support::par::par_map(&files, |index, file| {
        let first = Command::new(env!("CARGO_BIN_EXE_tn"))
            .arg("fmt")
            .arg(file)
            .output()
            .expect("launch tn fmt");
        if !first.status.success() {
            // A fixture that does not parse (a compile-fail case for a syntax
            // error) cannot be formatted; `fmt` refuses it. Idempotence is not
            // defined for it.
            return None;
        }
        // A29-02 (P29.5.1d): idempotence is `format(format(x)) == format(x)`, so
        // the *output* is formatted again instead of running the same input
        // twice (which only proves determinism).
        let once = String::from_utf8_lossy(&first.stdout).into_owned();
        // The index keeps the staged name unique: two fixtures may share a stem
        // and the workers run at the same time.
        let staged = scratch.join(format!(
            "{index}_{}.tn",
            file.file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("staged")
        ));
        std::fs::write(&staged, &once).expect("write staged");
        let second = Command::new(env!("CARGO_BIN_EXE_tn"))
            .arg("fmt")
            .arg(&staged)
            .output()
            .expect("launch tn fmt");
        if !second.status.success() {
            return Some(format!(
                "`tn fmt` failed on its own output for {}",
                file.display()
            ));
        }
        let twice = String::from_utf8_lossy(&second.stdout).into_owned();
        (once != twice).then(|| {
            format!(
                "`tn fmt` is not idempotent for {} (format(format(x)) != format(x))",
                file.display()
            )
        })
    })
    .into_iter()
    .flatten()
    .collect();
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// A29-02 (P29.6.1): the formatter preserves semantics. The corpus is checked
/// before and after a `fmt` round-trip through a scratch file: both runs must
/// agree on success *and* on the reported diagnostic codes, so a formatter that
/// dropped a `//@`/`//~` directive or reordered meaning-carrying syntax is
/// caught without needing an AST comparison.
#[test]
fn fmt_preserves_semantics_on_a_corpus_sample() {
    // One fixture per area: this is a semantic guard, not the corpus gate.
    let sample = [
        "tests/control/if_else.tn",
        "tests/enums/match_exhaustive.tn",
        "tests/generics/generic_bounds.tn",
        "tests/interfaces/interface_value.tn",
        "tests/methods/result_map_error.tn",
        "tests/patterns/payload_struct_binding.tn",
        "tests/optional/coalesce_chain.tn",
        "tests/patterns/or_pattern_run.tn",
        "tests/storage/strict_class_handle.tn",
        "tests/typecheck/print_non_stringable.tn",
    ];
    let scratch = repo_root()
        .join("target")
        .join("tn_tests")
        .join("fmt_semantics");
    let _ = std::fs::remove_dir_all(&scratch);
    std::fs::create_dir_all(&scratch).expect("create scratch");

    let check = |path: &Path| {
        let out = Command::new(env!("CARGO_BIN_EXE_tn"))
            .arg("check")
            .arg(path)
            .output()
            .expect("launch tn check");
        let stderr = String::from_utf8_lossy(&out.stderr).into_owned();
        let codes: Vec<String> = stderr
            .lines()
            .filter_map(|line| {
                let at = line.find('[')?;
                let end = line[at..].find(']')?;
                Some(line[at + 1..at + end].to_string())
            })
            .collect();
        (out.status.success(), codes)
    };

    let mut checked = 0;
    for rel in sample {
        let original = repo_root().join(rel);
        if !original.is_file() {
            continue;
        }
        let formatted = Command::new(env!("CARGO_BIN_EXE_tn"))
            .arg("fmt")
            .arg(&original)
            .output()
            .expect("launch tn fmt");
        assert!(formatted.status.success(), "fmt failed for {rel}");
        let staged = scratch.join(
            original
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("staged.tn"),
        );
        std::fs::write(&staged, &formatted.stdout).expect("write staged");
        assert_eq!(
            check(&original),
            check(&staged),
            "`tn fmt` changed the diagnostics of {rel}"
        );
        checked += 1;
    }
    assert!(checked >= 6, "only {checked} fixtures were checked");
}

#[test]
fn fmt_prints_canonical_and_rewrites() {
    let dir = repo_root().join("target").join("tn_tests").join("fmt");
    std::fs::create_dir_all(&dir).unwrap();
    let src = dir.join("messy.tn");
    std::fs::write(
        &src,
        "struct   User{name:string,age:i32}\nfunction main():void{let u=User(\"dan\",1);print(u.name);}\n",
    )
    .unwrap();

    let out = Command::new(env!("CARGO_BIN_EXE_tn"))
        .arg("fmt")
        .arg(&src)
        .output()
        .expect("launch tn");
    assert!(out.status.success());
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(
        text.contains("struct User {\n    name: string,\n    age: i32,\n}"),
        "unexpected output:\n{text}"
    );
    assert!(
        text.contains("let u = User(\"dan\", 1);"),
        "output:\n{text}"
    );

    // Idempotent.
    let again = Command::new(env!("CARGO_BIN_EXE_tn"))
        .arg("fmt")
        .arg(&src)
        .output()
        .expect("launch tn");
    assert_eq!(text, String::from_utf8_lossy(&again.stdout));

    // `--write` rewrites the input file in place.
    let write = Command::new(env!("CARGO_BIN_EXE_tn"))
        .arg("fmt")
        .arg("--write")
        .arg(&src)
        .output()
        .expect("launch tn");
    assert!(write.status.success());
    let written = std::fs::read_to_string(&src).unwrap();
    assert!(written.starts_with("struct User {"), "written:\n{written}");
}

#[test]
fn fmt_keeps_the_return_access_intent() {
    // Phase 41 rev 8: `tn fmt` must not drop a `: read T` / `: write T`
    // return-access intent — dropping it would silently change ownership (the
    // callee's result would start being treated as an owned value again).
    let dir = repo_root().join("target").join("tn_tests").join("fmt");
    std::fs::create_dir_all(&dir).unwrap();
    let src = dir.join("view.tn");
    std::fs::write(
        &src,
        "function view(read b: i32): read i32 { return b; }\n\
         interface Getter { function get(read self): write i32; }\n",
    )
    .unwrap();

    let out = Command::new(env!("CARGO_BIN_EXE_tn"))
        .arg("fmt")
        .arg(&src)
        .output()
        .expect("launch tn");
    assert!(out.status.success());
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(
        text.contains("): read i32 {"),
        "read return-access intent dropped:\n{text}"
    );
    assert!(
        text.contains("): write i32;"),
        "write return-access intent dropped:\n{text}"
    );
}

#[test]
fn fmt_preserves_comments_and_directives() {
    // A29-01 / Phase 29 §5.1a/c: `tn fmt` used to silently discard every
    // comment — including the `//@`/`//~` test directives. It must preserve
    // them, and `--write` must not destroy them either.
    let dir = repo_root().join("target").join("tn_tests").join("fmt");
    std::fs::create_dir_all(&dir).unwrap();
    let src = dir.join("directives.tn");
    std::fs::write(
        &src,
        "//@ run-pass\n//@ compile-flags: --partial-moves\n// a leading comment\n\
         function f(): void {\n    // body\n    let x = 1; // trailing\n    let y = 2; //~ ERROR E9999\n}\n",
    )
    .unwrap();

    let out = Command::new(env!("CARGO_BIN_EXE_tn"))
        .arg("fmt")
        .arg(&src)
        .output()
        .expect("launch tn");
    assert!(out.status.success());
    let text = String::from_utf8_lossy(&out.stdout);
    for needle in [
        "//@ run-pass",
        "//@ compile-flags: --partial-moves",
        "// a leading comment",
        "// body",
        "// trailing",
        "//~ ERROR E9999",
    ] {
        assert!(text.contains(needle), "missing {needle} in:\n{text}");
    }

    let write = Command::new(env!("CARGO_BIN_EXE_tn"))
        .arg("fmt")
        .arg("--write")
        .arg(&src)
        .output()
        .expect("launch tn");
    assert!(write.status.success());
    let written = std::fs::read_to_string(&src).unwrap();
    for needle in ["//@ run-pass", "//~ ERROR E9999"] {
        assert!(
            written.contains(needle),
            "missing {needle} after `--write`:\n{written}"
        );
    }
}

/// CR-driver-06 / phase-29 rev 5: a failed `--write` is the formatter's I/O
/// failure (E2610), not E0004 ("malformed numeric literal").
#[test]
fn fmt_write_failure_reports_e2610() {
    let dir = repo_root().join("target").join("tn_tests").join("fmt");
    std::fs::create_dir_all(&dir).unwrap();
    let src = dir.join("readonly.tn");
    std::fs::write(&src, "function main():void{print(1);}\n").unwrap();
    let original = std::fs::read_to_string(&src).unwrap();

    let mut perms = std::fs::metadata(&src).unwrap().permissions();
    perms.set_readonly(true);
    std::fs::set_permissions(&src, perms).unwrap();
    // An environment that ignores the read-only bit (e.g. root on Unix) cannot
    // exercise the failure path; restore and skip rather than fail.
    if std::fs::write(&src, b"probe").is_ok() {
        let mut perms = std::fs::metadata(&src).unwrap().permissions();
        #[allow(clippy::permissions_set_readonly_false)]
        perms.set_readonly(false);
        let _ = std::fs::set_permissions(&src, perms);
        eprintln!("skipping: this user can write a read-only file");
        return;
    }

    let out = Command::new(env!("CARGO_BIN_EXE_tn"))
        .arg("fmt")
        .arg("--write")
        .arg(&src)
        .output()
        .expect("launch tn");
    let stderr = String::from_utf8_lossy(&out.stderr).into_owned();

    let mut perms = std::fs::metadata(&src).unwrap().permissions();
    #[allow(clippy::permissions_set_readonly_false)]
    perms.set_readonly(false);
    let _ = std::fs::set_permissions(&src, perms);

    assert!(!out.status.success(), "a failed write must fail: {stderr}");
    assert!(stderr.contains("E2610"), "expected E2610 in:\n{stderr}");
    assert!(
        !stderr.contains("E0004"),
        "a write failure must not be reported as a parser code:\n{stderr}"
    );
    assert_eq!(std::fs::read_to_string(&src).unwrap(), original);
}
