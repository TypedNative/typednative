use std::process::Command;
use test_support::scratch::Scratch;

#[test]
fn single_file_package_roots_match_retained_roots_for_nested_members_and_standalone_files() {
    let scratch = Scratch::new("native-owning-package-root");
    let outer = scratch.path().join("workspace");
    let member = outer.join("member");
    let standalone = scratch.path().join("standalone");
    for directory in [
        outer.join("src"),
        member.join("src/nested"),
        standalone.clone(),
    ] {
        std::fs::create_dir_all(directory).unwrap();
    }
    std::fs::write(
        outer.join("package.tn.json"),
        "{\"name\":\"workspace_root\",\"version\":\"0.1.0\",\"workspaces\":[\"member\"]}",
    )
    .unwrap();
    std::fs::write(outer.join("src/main.tn"), "function main(): void {}\n").unwrap();
    std::fs::write(
        member.join("package.tn.json"),
        "{\"name\":\"owning_member\",\"version\":\"0.1.0\"}",
    )
    .unwrap();
    std::fs::write(member.join("src/main.tn"), "function main(): void {}\n").unwrap();
    let body = "import std.context.ProcessContext;\nimport std.testing.TestEnv;\nimport std.path.Path;\n@test function roots(env: TestEnv, ctx: ProcessContext): void {\n let marker = Path.from_str(\"root-marker\");\n match (env.package.open_dir(marker.as_slice())) { Ok(_) => { print(101); }, Err(_) => { print(201); }, }\n match (ctx.filesystem.open_project_root()) { Ok(project) => { match (project.open_dir(marker.as_slice())) { Ok(_) => { print(102); }, Err(_) => { print(202); }, } }, Err(_) => { print(302); }, }\n}\n";
    for (name, input, root) in [
        ("nested", member.join("src/nested/check.tn"), member.clone()),
        ("sibling", member.join("src/peer.tn"), member.clone()),
        (
            "standalone",
            standalone.join("check.tn"),
            standalone.clone(),
        ),
    ] {
        std::fs::create_dir_all(root.join("root-marker")).unwrap();
        std::fs::write(
            input.parent().unwrap().join("root_helper.tn"),
            "export function sibling(): void { print(103); }\n",
        )
        .unwrap();
        std::fs::write(
            &input,
            format!(
                "import root_helper;\n{}",
                body.replace(" let marker", " root_helper.sibling();\n let marker")
            ),
        )
        .unwrap();
        let ordinary = Command::new(env!("CARGO_BIN_EXE_tn"))
            .current_dir(&outer)
            .args(["test", "--no-capture"])
            .arg(&input)
            .output()
            .unwrap();
        assert!(
            ordinary.status.success(),
            "{}",
            String::from_utf8_lossy(&ordinary.stderr)
        );
        assert!(
            String::from_utf8_lossy(&ordinary.stdout).starts_with("103101102"),
            "{name}: {}",
            String::from_utf8_lossy(&ordinary.stdout)
        );
        let exe = scratch.path().join(format!(
            "{name}-tests{}",
            if cfg!(windows) { ".exe" } else { "" }
        ));
        let built = Command::new(env!("CARGO_BIN_EXE_tn"))
            .current_dir(&outer)
            .args(["test", "--no-run", "-o"])
            .arg(&exe)
            .arg(&input)
            .output()
            .unwrap();
        assert!(
            built.status.success(),
            "{}",
            String::from_utf8_lossy(&built.stderr)
        );
        let root = std::fs::canonicalize(&root).unwrap();
        let root_text = root.to_string_lossy();
        let encoded = if cfg!(windows) {
            root_text
                .trim_start_matches(r"\\?\")
                .to_lowercase()
                .replace('\\', "\\\\")
        } else {
            root_text.replace('\\', "\\\\")
        };
        let manifest = std::fs::read_to_string(format!("{}.tn-test.json", exe.display())).unwrap();
        let normalized_manifest = if cfg!(windows) {
            manifest.to_lowercase().replace(r"\\\\?\\", "")
        } else {
            manifest.clone()
        };
        let expected_field = format!("\"packageRoot\":\"{encoded}\"");
        let expected_field = if cfg!(windows) {
            expected_field.to_lowercase()
        } else {
            expected_field
        };
        assert!(
            normalized_manifest.contains(&expected_field),
            "{name}: {manifest}"
        );
        let child = Command::new(&exe)
            .current_dir(scratch.path())
            .env("TN_TEST_INDEX", "0")
            .env("TN_NATIVE_TEST_DIR", scratch.path())
            .env("TN_TEST_PACKAGE_ROOT", &root)
            .env("TN_PACKAGE_ROOT", &root)
            .output()
            .unwrap();
        assert!(child.status.success());
        assert_eq!(
            String::from_utf8_lossy(&child.stdout),
            "103101102",
            "{name}"
        );
    }
}

#[test]
fn retains_selected_binary_without_running_and_preserves_original_index() {
    let scratch = Scratch::new("native-retained");
    let source = scratch.path().join("selected.tn");
    std::fs::write(&source, "@test function other(): void { print(99); }\n@test function chosen(): void { print(42); }\n").unwrap();
    let executable = scratch.path().join(if cfg!(windows) {
        "selected.exe"
    } else {
        "selected"
    });
    let result = Command::new(env!("CARGO_BIN_EXE_tn"))
        .args([
            "test",
            "--no-run",
            "--filter",
            "selected::chosen",
            "--exact",
            "-o",
        ])
        .arg(&executable)
        .arg(&source)
        .output()
        .unwrap();
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    assert!(
        executable.is_file(),
        "--no-run -o must retain the executable"
    );
    let manifest =
        std::fs::read_to_string(format!("{}.tn-test.json", executable.display())).unwrap();
    assert!(manifest.contains("\"index\":1"), "{manifest}");
    assert!(!String::from_utf8_lossy(&result.stdout).contains("42"));
    let run = Command::new(executable)
        .env("TN_TEST_INDEX", "1")
        .output()
        .unwrap();
    assert!(run.status.success());
    assert_eq!(String::from_utf8_lossy(&run.stdout).trim(), "42");
}

#[test]
fn coverage_is_measured_and_contains_both_hit_and_unhit_lines() {
    let scratch = Scratch::new("native-coverage");
    let source = scratch.path().join("measured.tn");
    std::fs::write(&source, "function helper(x: i32): void {\n if (x == 1) {\n  print(42);\n } else {\n  println(99);\n }\n}\n@test function chosen(): void {\n helper(1);\n}\n").unwrap();
    let report = scratch.path().join("coverage.json");
    let result = Command::new(env!("CARGO_BIN_EXE_tn"))
        .args(["test", "--coverage"])
        .arg(&report)
        .arg(&source)
        .output()
        .unwrap();
    assert!(
        result.status.success(),
        "{}\n{}",
        String::from_utf8_lossy(&result.stdout),
        String::from_utf8_lossy(&result.stderr)
    );
    let json = std::fs::read_to_string(report).unwrap();
    assert!(json.contains("\"kind\":\"emitted-line\""), "{json}");
    assert!(json.contains("\"line\":3,\"hit\":true"), "{json}");
    assert!(json.contains("\"line\":5,\"hit\":false"), "{json}");
    assert!(
        json.contains("\"hash\":\""),
        "source identity required: {json}"
    );
}

#[test]
fn invalid_artifact_modes_and_empty_selection_do_not_publish_success() {
    let scratch = Scratch::new("native-artifact-invalid");
    let source = scratch.path().join("selected.tn");
    std::fs::write(&source, "@test function chosen(): void {}\n").unwrap();
    let exe = scratch.path().join("test.exe");
    for extra in [
        vec!["--no-run", "--filter", "missing", "--exact", "-o"],
        vec!["--list", "--no-run", "-o"],
    ] {
        let output = Command::new(env!("CARGO_BIN_EXE_tn"))
            .arg("test")
            .args(extra)
            .arg(&exe)
            .arg(&source)
            .output()
            .unwrap();
        assert!(!output.status.success());
        assert!(!std::path::Path::new(&format!("{}.tn-test.json", exe.display())).exists());
    }
    let report = scratch.path().join("report.json");
    for option in ["--no-run", "--list", "-O2"] {
        let output = Command::new(env!("CARGO_BIN_EXE_tn"))
            .args(["test", option, "--coverage"])
            .arg(&report)
            .arg(&source)
            .output()
            .unwrap();
        assert!(!output.status.success());
        assert!(!report.exists());
    }
    let output = Command::new(env!("CARGO_BIN_EXE_tn"))
        .args(["test", "--coverage"])
        .arg(&report)
        .arg(scratch.path())
        .output()
        .unwrap();
    assert!(!output.status.success());
}

#[test]
fn coverage_observes_branch_mutation_and_expected_abort_without_gc() {
    let scratch = Scratch::new("native-coverage-abort");
    let source = scratch.path().join("measured.tn");
    let report = scratch.path().join("report.json");
    for (argument, hit, missed) in [(1, 4, 6), (2, 6, 4)] {
        std::fs::write(&source, format!("import core.testing;\nfunction helper(x: i32): void {{\n if (x == 1) {{\n  show(42);\n }} else {{\n  show(99);\n }}\n}}\nfunction show(x: i32): void {{ print(x); }}\n@test function chosen(): void {{\n testing.expect_abort(\"assertion failed\");\n helper({argument});\n testing.assert(false);\n}}\n")).unwrap();
        let output = Command::new(env!("CARGO_BIN_EXE_tn"))
            .args(["test", "--no-gc", "--coverage"])
            .arg(&report)
            .arg(&source)
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}\n{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        let json = std::fs::read_to_string(&report).unwrap();
        assert!(
            json.contains(&format!("\"line\":{hit},\"hit\":true")),
            "{json}"
        );
        assert!(
            json.contains(&format!("\"line\":{missed},\"hit\":false")),
            "{json}"
        );
    }
}

#[test]
fn timed_out_coverage_never_publishes_a_report_or_reuses_an_old_measurement() {
    let scratch = Scratch::new("native-coverage-timeout");
    let source = scratch.path().join("timeout.tn");
    let report = scratch.path().join("report.json");
    std::fs::write(
        &source,
        "@test function hangs(): void { while (true) {} }\n",
    )
    .unwrap();
    std::fs::write(&report, "old measurement").unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_tn"))
        .args(["test", "--test-timeout", "1", "--coverage"])
        .arg(&report)
        .arg(&source)
        .output()
        .unwrap();
    assert!(!output.status.success());
    assert!(!report.exists());
    assert!(String::from_utf8_lossy(&output.stdout).contains("timed out"));
}

#[test]
fn retained_parameterized_test_stops_at_original_test_and_helper_lines_in_lldb() {
    let engine = std::env::var_os("TN_LLDB_EXE")
        .map(std::path::PathBuf::from)
        .or_else(|| {
            std::fs::read_dir(
                std::path::PathBuf::from(std::env::var_os("USERPROFILE")?)
                    .join(".vscode/extensions"),
            )
            .ok()?
            .filter_map(Result::ok)
            .filter(|entry| {
                entry
                    .file_name()
                    .to_string_lossy()
                    .starts_with("vadimcn.vscode-lldb-")
            })
            .map(|entry| entry.path().join("lldb/bin/lldb.exe"))
            .find(|path| path.is_file())
        });
    let Some(engine) = engine else {
        eprintln!("UNVERIFIED: native LLDB unavailable; set TN_LLDB_EXE");
        return;
    };
    let scratch = Scratch::new("native-retained-lldb");
    let source = scratch.path().join("case.tn");
    let helper = scratch.path().join("helper.tn");
    std::fs::write(
        &helper,
        "export function show(value: i32): void {\n print(value);\n}\n",
    )
    .unwrap();
    std::fs::write(&source, "import helper;\nimport std.testing.TestEnv;\n@test function other(): void { print(99); }\n@test function chosen(env: TestEnv): void {\n let local: i32 = 42;\n helper.show(local);\n}\n").unwrap();
    let exe = scratch
        .path()
        .join(if cfg!(windows) { "case.exe" } else { "case" });
    let built = Command::new(env!("CARGO_BIN_EXE_tn"))
        .args([
            "test",
            "--no-run",
            "--filter",
            "case::chosen",
            "--exact",
            "-g",
            "-o",
        ])
        .arg(&exe)
        .arg(&source)
        .output()
        .unwrap();
    assert!(
        built.status.success(),
        "{}",
        String::from_utf8_lossy(&built.stderr)
    );
    let mut command = Command::new(&engine);
    command
        .args(["--no-lldbinit", "-b"])
        .arg(&exe)
        .env("TN_TEST_INDEX", "1")
        .env("TN_NATIVE_TEST_DIR", scratch.path())
        .env("TN_TEST_PACKAGE_ROOT", scratch.path())
        .env("TN_PACKAGE_ROOT", scratch.path());
    if let Some(root) = engine
        .parent()
        .and_then(std::path::Path::parent)
        .and_then(std::path::Path::parent)
    {
        let mut paths = vec![root.join("adapter")];
        paths.extend(std::env::split_paths(
            &std::env::var_os("PATH").unwrap_or_default(),
        ));
        command.env("PATH", std::env::join_paths(paths).unwrap());
    }
    for instruction in [
        "breakpoint set --file case.tn --line 5",
        "breakpoint set --file helper.tn --line 2",
        "run",
        "frame info",
        "continue",
        "frame info",
        "continue",
    ] {
        command.args(["-o", instruction]);
    }
    let output = command.output().unwrap();
    let text = format!(
        "{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(output.status.success(), "{text}");
    assert!(text.contains("case.tn:5"), "{text}");
    assert!(text.contains("helper.tn:2"), "{text}");
    assert!(
        text.matches("stop reason = breakpoint").count() >= 2,
        "{text}"
    );
}
