//! Drive the public protocol across edits, including a failing request.
mod common;

use std::io::{BufRead, BufReader, Write};
use std::path::Path;
use std::process::{Child, ChildStdout, Command, Stdio};

struct Server(Child, BufReader<ChildStdout>);

impl Server {
    fn new(dir: &Path) -> Self {
        let mut child = Command::new(env!("CARGO_BIN_EXE_tn"))
            .args(["daemon", "--stdio"])
            .env("TN_VERIFY_LLVM_CACHE", "1")
            .env("TN_VERIFY_SEMANTIC_CACHE", "1")
            .env("TN_LLVM_CACHE", "1")
            .current_dir(dir)
            .env("TN_INCR_DIR", dir.join("cache"))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let mut stream = BufReader::new(child.stdout.take().unwrap());
        let mut hello = String::new();
        stream.read_line(&mut hello).unwrap();
        assert_eq!(hello.trim(), "ready");
        Self(child, stream)
    }
    fn send(&mut self, cmd: &str, expected: u8) -> String {
        writeln!(self.0.stdin.as_mut().unwrap(), "{cmd}").unwrap();
        let mut text = String::new();
        loop {
            let mut line = String::new();
            assert_ne!(
                self.1.read_line(&mut line).unwrap(),
                0,
                "unexpected EOF for {cmd}"
            );
            if line.starts_with("done ") {
                assert_eq!(line.trim(), format!("done {expected}"), "{cmd}: {text}");
                return text;
            }
            text.push_str(&line);
        }
    }
}
impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

#[test]
fn dependency_edits_and_diagnostics_do_not_leak_between_requests() {
    let dir = common::Tree::new("daemon-deps");
    let root = dir.join("source tree");
    std::fs::create_dir_all(root.join("src")).unwrap();
    std::fs::write(
        root.join("package.tn.json"),
        r#"{"name":"app","version":"0.1.0"}"#,
    )
    .unwrap();
    let entry = root.join("src/main.tn");
    let lib = root.join("src/lib.tn");
    std::fs::write(
        &entry,
        "import lib.value;\nfunction main(): void { let result: i32 = value(); print(result); }\n",
    )
    .unwrap();
    let write = |value: i32| {
        std::fs::write(
            &lib,
            format!("export function value(): i32 {{ return {value}; }}\n"),
        )
        .unwrap()
    };
    write(1);
    let mut server = Server::new(&dir);
    let build = r#"build "source tree/src/main.tn" -o "my app.exe""#;
    let check = r#"check "source tree/src/main.tn""#;
    let output = || {
        let run = Command::new(dir.join("my app.exe")).output().unwrap();
        assert!(run.status.success());
        String::from_utf8(run.stdout).unwrap().trim().to_owned()
    };
    server.send(build, 0);
    assert_eq!(output(), "1");
    server.send(build, 0);
    assert!(server.send("stats", 0).contains("semantic_hits=1"));
    write(2);
    server.send(build, 0);
    assert_eq!(output(), "2");
    let stats = server.send("stats", 0);
    assert!(stats.contains("incremental=1"), "{stats}");
    std::fs::write(&lib, "export function value(): bool { return true; }\n").unwrap();
    server.send(build, 1);
    server.send(check, 1);
    write(3);
    server.send(check, 0);
    server.send(check, 0);
    std::fs::remove_file(&lib).unwrap();
    server.send(check, 1);
    write(4);
    server.send(build, 0);
    assert_eq!(output(), "4");
    // A new binding changes the reachable graph. Editing the old file
    // afterwards must not cause a miss, even if it no longer parses.
    std::fs::write(
        root.join("src/other.tn"),
        "export function value(): i32 {return 5;}\n",
    )
    .unwrap();
    std::fs::write(
        &entry,
        "import other.value;\nfunction main(): void {print(value());}\n",
    )
    .unwrap();
    server.send(build, 0);
    assert_eq!(output(), "5");
    std::fs::write(&lib, "broken!").unwrap();
    let before = server.send("stats", 0);
    server.send(build, 0);
    let after = server.send("stats", 0);
    let hits = |s: &str| {
        s.split_once("semantic_hits=")
            .unwrap()
            .1
            .trim()
            .parse::<u64>()
            .unwrap()
    };
    assert_eq!(hits(&after), hits(&before) + 1);
    server.send("clear", 0);
    assert!(server.send("stats", 0).contains("semantic_hits=0"));
    server.send("quit", 0);
    assert!(server.0.wait().unwrap().success());
}

#[test]
fn options_errors_and_root_switches_are_isolated() {
    let dir = common::Tree::new("daemon-options");
    for name in ["a.tn", "b.tn"] {
        std::fs::write(
            dir.join(name),
            "import std.time;\nfunction main(): void {}\n",
        )
        .unwrap();
    }
    let mut s = Server::new(&dir);
    s.send("check a.tn", 0);
    let first = s.send("stats", 0);
    s.send("check a.tn", 0);
    let second = s.send("stats", 0);
    assert!(second.contains("semantic_hits=1"), "{second}");
    let misses = first
        .split_whitespace()
        .find(|p| p.starts_with("parse_misses="))
        .unwrap();
    assert!(second.contains(misses));
    s.send("check --no-gc a.tn", 0);
    assert!(s.send("stats", 0).contains("semantic_hits=1"));
    s.send("check b.tn", 0);
    assert!(s.send("stats", 0).contains("semantic_hits=0"));
    s.send("check \"unterminated", 2);
    s.send("run b.tn", 2);
    s.send("check b.tn", 0);
    drop(s.0.stdin.take());
    assert!(s.0.wait().unwrap().success());
}

#[test]
fn auto_build_and_run_share_a_worker_and_observe_edits() {
    let dir = common::Tree::new("auto-edit");
    let path = dir.join("main.tn");
    let invoke = |mode: &str| {
        Command::new(env!("CARGO_BIN_EXE_tn"))
            .current_dir(&dir)
            .args([mode, "main.tn", "-o", "program.exe"])
            .env("TN_DAEMON", "1")
            .env("TN_DAEMON_MAX_REQUESTS", "4")
            .env("TN_INCR_LOG", "1")
            .env("TN_INCR_DIR", dir.join("incr"))
            .output()
            .unwrap()
    };
    for (i, n) in [11, 22, 33].into_iter().enumerate() {
        std::fs::write(&path,format!("function value(): i32 {{return {n};}}\nfunction main(): void {{print(value());}}\n")).unwrap();
        let result = invoke(if i == 0 { "build" } else { "run" });
        let trace = String::from_utf8_lossy(&result.stderr);
        assert!(
            result.status.success() && trace.contains(&format!("request {i}")),
            "{trace}"
        );
        if i != 0 {
            assert_eq!(
                String::from_utf8_lossy(&result.stdout).trim(),
                n.to_string()
            );
        }
    }
    std::fs::write(&path, "function main(): void {unknown();}").unwrap();
    assert!(!invoke("run").status.success());
}

#[test]
fn reused_functions_do_not_hide_a_new_error() {
    let tree = common::Tree::new("daemon-dirty");
    let file = tree.join("edited.tn");
    let mut server = Server::new(&tree);
    for n in [11, 12] {
        std::fs::write(&file, format!("import std.time;\nfunction value(): i32 {{return {n};}}\nfunction main(): void {{print(value());}}\n")).unwrap();
        server.send("check edited.tn", 0);
    }
    let hits = server.send("stats", 0);
    assert!(!hits.contains("body_hits=0 "), "{hits}");
    std::fs::write(&file,"import std.time;\nfunction value(): i32 {return false;}\nfunction main(): void {print(value());}\n").unwrap();
    server.send("check edited.tn", 1);
}

#[test]
fn transitive_caller_observes_new_storage_effects() {
    let tree = common::Tree::new("daemon-effects");
    let mut s = Server::new(&tree);
    let write = |effect: &str| {
        std::fs::write(
            tree.join("app.tn"),
            format!(
                "let counter: i32 = 0;\nfunction bump(): void {{ {effect} }}\n\
         function middle(): void {{ bump(); }}\n\
         function unrelated(): i32 {{ return 42; }}\n\
         function main(): void {{ let read h = counter; middle(); print(h); }}\n"
            ),
        )
        .unwrap()
    };
    write("print(0);");
    s.send("check app.tn", 0);
    write("print(1);");
    s.send("check app.tn", 0);
    let stats = s.send("stats", 0);
    assert!(stats.contains("analysis_hits=1 "), "{stats}");
    write("counter += 1;");
    s.send("check app.tn", 1);
    write("print(2);");
    s.send("check app.tn", 0);
}

#[test]
fn arbitrary_body_edits_match_clean_builds() {
    let tree = common::Tree::new("daemon-body");
    let mut s = Server::new(&tree);
    for (body, n) in [
        ("return a();", "4"),
        ("return b() + a();", "11"),
        ("if (a() < b()) { return b(); } return 0;", "7"),
        ("let v: i32 = a(); return v + 1;", "5"),
        ("return b() - a();", "3"),
    ] {
        let program = format!(
            "import std.time;\nfunction a(): i32 {{ return 4; }}\n\
            function b(): i32 {{ return 7; }}\nfunction main(): void {{ print(value()); }}\n\
            function value(): i32 {{ {body} }}\n"
        );
        std::fs::write(tree.join("app.tn"), program).unwrap();
        s.send("build app.tn -o hot.exe", 0);
        let clean = Command::new(env!("CARGO_BIN_EXE_tn"))
            .current_dir(&tree)
            .args(["build", "app.tn", "-o", "cold.exe"])
            .env("TN_DAEMON", "0")
            .env("TN_INCR_DIR", tree.join("cold-cache"))
            .env("TN_NATIVE_UNITS", "0")
            .output()
            .unwrap();
        assert!(
            clean.status.success(),
            "{}",
            String::from_utf8_lossy(&clean.stderr)
        );
        for name in ["hot.exe", "cold.exe"] {
            let output = Command::new(tree.join(name)).output().unwrap();
            assert!(output.status.success());
            assert_eq!(
                String::from_utf8_lossy(&output.stdout).trim(),
                n,
                "{name} {body}"
            );
        }
    }
    let stats = s.send("stats", 0);
    assert!(stats.contains("incremental=4 "), "{stats}");
    assert!(
        stats.contains("llvm_hits=") && !stats.contains("llvm_hits=0"),
        "{stats}"
    );
}

#[test]
fn llvm_replay_preserves_global_numbers_and_resets_on_target_change() {
    let tree = common::Tree::new("daemon-llvm");
    let mut server = Server::new(&tree);
    for (first, flags) in [
        ("12345", ""),
        ("\"abc\"", ""),
        ("\"def\"", "--no-gc"),
        ("\"ghi\"", "--no-gc"),
    ] {
        let src=format!("import std.time;\nfunction first(): void {{ print({first}); }}\nfunction last(): void {{ print(\"tail\"); }}\nfunction main(): void {{ first(); last(); }}\n");
        std::fs::write(tree.join("app.tn"), src).unwrap();
        server.send(&format!("build {flags} app.tn -o app.exe"), 0);
        let stats = server.send("stats", 0);
        let cold = matches!(first, "12345" | "\"def\"");
        assert_eq!(stats.contains("llvm_hits=0"), cold, "{stats}");
        let output = Command::new(tree.join("app.exe")).output().unwrap();
        assert!(output.status.success());
        assert_eq!(
            String::from_utf8_lossy(&output.stdout).trim(),
            format!("{}tail", first.trim_matches('"'))
        );
    }
    server.send("clear", 0);
    assert!(server.send("stats", 0).contains("llvm_hits=0"));
}

#[test]
fn warm_loan_and_effect_summaries_do_not_mask_a_new_conflict() {
    let tree = common::Tree::new("daemon-loans");
    let mut s = Server::new(&tree);
    let write = |use_view: &str| {
        let program = format!(
            "import core.task;\nasync function work(write xs: Slice<i32>): read Slice<i32> {{ return xs; }}\n\
             function main(): void {{ let xs: [i32] = [1, 2]; let t = work(write xs); let v = await t; {use_view} println(v[0]); }}\n"
        );
        std::fs::write(tree.join("app.tn"), program).unwrap();
    };
    write("println(1);");
    s.send("check app.tn", 0);
    write("println(2);");
    s.send("check app.tn", 0);
    let stats = s.send("stats", 0);
    for key in ["loan_hits=", "effect_hits=", "reference_hits="] {
        assert!(
            stats.contains(key) && !stats.contains(&format!("{key}0 ")),
            "{stats}"
        );
    }
    write("xs[0] = 3;");
    s.send("check app.tn", 1);
    write("println(3);");
    s.send("check app.tn", 0);
    assert!(s.send("stats", 0).contains("loan_hits=0 "));
}
