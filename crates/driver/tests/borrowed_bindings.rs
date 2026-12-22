//! Pattern bindings borrow their scrutinee's payload (Phase 28, Phase 46), and a `read`
//! binding never owns its value. These tests check that at the MIR level, after the drop
//! elaboration (`--emit-mir` prints the MIR after `mir_drops::elaborate`), and that the
//! `string` duplication (`clone`) is refused on a freestanding target (Phase 03 §5.10,
//! Phase 50 §2.6).

mod common;

use common::{run_stdout, Tree};
use std::process::Command;

/// The MIR dump of `main`-bearing source `text`, printed by `tn build --emit-mir`.
fn emit_mir(name: &str, text: &str) -> String {
    let tree = Tree::new(name);
    std::fs::write(tree.join("main.tn"), text).expect("write source");
    let output = Command::new(env!("CARGO_BIN_EXE_tn"))
        .current_dir(&*tree)
        .arg("build")
        .arg("--emit-mir")
        .arg(tree.join("main.tn"))
        .arg("-o")
        .arg(tree.join("main.exe"))
        .output()
        .expect("launch tn build --emit-mir");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8_lossy(&output.stdout).into_owned()
}

/// The MIR body (the `fn` block) whose locals include both names.
fn body_with_locals<'a>(dump: &'a str, names: &[&str]) -> &'a str {
    dump.split("\nfn ")
        .find(|body| {
            names.iter().all(|name| {
                body.lines()
                    .any(|line| line.contains(&format!(" {name}: ")))
            })
        })
        .expect("a MIR body declaring the locals")
}

/// The local index of a named local (`  local %K name: T`) in a body.
fn local_index(body: &str, name: &str) -> String {
    body.lines()
        .find_map(|line| {
            let line = line.trim();
            let rest = line.strip_prefix("local ")?;
            let (index, decl) = rest.split_once(' ')?;
            decl.starts_with(&format!("{name}: "))
                // The dump prints `%K`; the callers spell the local as `%{s}`.
                .then(|| index.trim_start_matches('%').to_string())
        })
        .unwrap_or_else(|| panic!("a local named `{name}`"))
}

const DROP_PAYLOAD_SOURCE: &str = "import core.ops;\n\
    struct Handle {\n    id: i32,\n}\n\
    Handle implements ops.Drop {\n    function drop(read self): void {\n        print(self.id);\n    }\n}\n\
    enum Slot {\n    Full(Handle),\n    Empty,\n}\n\
    function main(): void {\n    let s = Slot.Full(Handle(7));\n    if (let .Full(h) = s) {\n        print(h.id);\n    }\n    print(0);\n}\n";

#[test]
fn a_pattern_binding_has_no_drop_and_the_scrutinee_has_exactly_one() {
    let dump = emit_mir("borrowed_binding_drops", DROP_PAYLOAD_SOURCE);
    let body = body_with_locals(&dump, &["s", "h"]);
    let s = local_index(body, "s");
    let h = local_index(body, "h");

    // The binding is a borrow: the drop elaboration gives it no obligation.
    assert!(
        !body.contains(&format!("DropIfFlag(%{h},")) && !body.contains(&format!("Drop(%{h})")),
        "the pattern binding `h` must not be dropped:\n{body}"
    );
    // The scrutinee keeps its one obligation.
    let scrutinee_drops = body.matches(&format!("DropIfFlag(%{s},")).count();
    assert_eq!(scrutinee_drops, 1, "the scrutinee `s` drops once:\n{body}");
}

#[test]
fn a_drop_payload_read_by_a_binding_is_dropped_once_at_run_time() {
    // The destructor prints the id, so the output counts the drops: one `7` for the read in
    // the `if let`, and one from the scrutinee's own drop. A second drop would print a third.
    let tree = Tree::new("borrowed_binding_run");
    std::fs::write(tree.join("main.tn"), DROP_PAYLOAD_SOURCE).expect("write source");
    for backend in ["c", "llvm"] {
        let exe = tree.join(format!("main_{backend}.exe"));
        let status = Command::new(env!("CARGO_BIN_EXE_tn"))
            .current_dir(&*tree)
            .arg("build")
            .arg("--backend")
            .arg(backend)
            .arg(tree.join("main.tn"))
            .arg("-o")
            .arg(&exe)
            .status()
            .expect("launch tn build");
        assert!(status.success(), "{backend}");
        // `7` (the `if let` read), `0`, then `7` (the scrutinee's drop).
        assert_eq!(run_stdout(&exe), "707", "{backend}");
    }
}

#[test]
fn string_clone_is_refused_on_a_freestanding_target() {
    let source = "function main(): void {\n    let s: string = \"x\";\n    let t = s.clone();\n    print(t);\n}\n";
    let tree = Tree::new("string_clone_freestanding");
    std::fs::write(tree.join("main.tn"), source).expect("write source");
    let output = Command::new(env!("CARGO_BIN_EXE_tn"))
        .current_dir(&*tree)
        .arg("build")
        .arg("--backend")
        .arg("c")
        .arg("--target-triple=wasm32-unknown-unknown")
        .arg(tree.join("main.tn"))
        .arg("-o")
        .arg(tree.join("main.exe"))
        .output()
        .expect("launch tn build");
    assert!(
        !output.status.success(),
        "clone must not build for a freestanding target"
    );
    let text = String::from_utf8_lossy(&output.stderr);
    assert!(text.contains("E5005"), "{text}");
    assert!(text.contains("`string.clone` allocates"), "{text}");
}
