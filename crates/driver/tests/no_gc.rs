//! Phase 18 §13 / Phase 20 §13: the no-GC runtime variant and the emitted-code
//! assertion. The semantic checks are exercised by `tests/no_gc/*.tn`; these
//! tests pin the variant selection, the IR shape and the frozen-backend refusal.

use std::process::Command;

mod common;
use common::{write_file, Tree};

fn source() -> String {
    "import alloc.array;\nimport alloc.allocator;\n\n\
     function main(): void {\n    \
     println(7);\n    \
     let xs = array.Array<u32>.new();\n    \
     xs.push(1);\n    \
     println(xs.len());\n}\n"
        .to_string()
}

/// Runs `tn check [flags] --emit-llvm` and returns `(success, stdout+stderr)`.
fn emit_llvm(tree: &Tree, flags: &[&str]) -> (bool, String) {
    let mut command = Command::new(env!("CARGO_BIN_EXE_tn"));
    command.current_dir(tree.as_ref());
    command.arg("check");
    for flag in flags {
        command.arg(flag);
    }
    let output = command
        .arg("--emit-llvm")
        .arg(tree.join("main.tn"))
        .output()
        .expect("launch tn");
    (
        output.status.success(),
        format!(
            "{}\n{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        ),
    )
}

#[test]
fn a_no_gc_build_does_not_call_a_collector_entry_point() {
    let tree = Tree::new("no_gc_ir");
    write_file(&tree.join("main.tn"), &source());
    let (ok, ir) = emit_llvm(&tree, &["--no-gc"]);
    assert!(ok, "the no-GC build failed:\n{ir}");
    for symbol in [
        "@tn_gc_alloc(",
        "@tn_gc_collect(",
        "@tn_gc_init(",
        "@tn_gc_add_root(",
        "@tn_gc_pin(",
        "@tn_gc_unpin(",
    ] {
        let call = ir
            .lines()
            .any(|line| line.contains("call") && line.contains(symbol));
        assert!(!call, "the no-GC IR calls {symbol}:\n{ir}");
    }
    // The facade is the system-backed default hooks of the variant.
    assert!(
        ir.contains("@tn_default_alloc("),
        "the default allocator facade is missing:\n{ir}"
    );
}

/// `mir_no_gc::check` rewrites the MIR (it inserts the release of a consumed temporary), and
/// `--explain-parallel` queries liveness afterwards. The analysis `Db` is keyed on the MIR's
/// generation (H2), so the report after the rewrite must be the one the plain build gives
/// for the same region; this pins that the two paths agree and that the query still runs
/// once the pass has mutated the program. (The staleness itself is covered where it can be
/// observed: `analyses::db` tests that every rewriting pass touches the MIR.)
#[test]
fn explain_parallel_runs_after_the_no_gc_pass_rewrites_the_mir() {
    let program = concat!(
        "function main(): void {\n",
        "    let n = 7;\n",
        "    println(`n=${n}`);\n",
        "    parallel for i in 0..4 {\n",
        "        let x = i * 2;\n",
        "    }\n",
        "    println(`done`);\n",
        "}\n"
    );
    let report = |flags: &[&str]| {
        let tree = Tree::new(if flags.is_empty() {
            "no_gc_explain_parallel_plain"
        } else {
            "no_gc_explain_parallel_no_gc"
        });
        write_file(&tree.join("main.tn"), program);
        let mut command = Command::new(env!("CARGO_BIN_EXE_tn"));
        command.current_dir(tree.as_ref()).arg("check");
        for flag in flags {
            command.arg(flag);
        }
        let output = command
            .arg("--explain-parallel")
            .arg(tree.join("main.tn"))
            .output()
            .expect("launch tn");
        let text = String::from_utf8_lossy(&output.stdout).replace("\r\n", "\n");
        assert!(
            output.status.success(),
            "{text}\n{}",
            String::from_utf8_lossy(&output.stderr)
        );
        text
    };
    let plain = report(&[]);
    let no_gc = report(&["--no-gc"]);
    assert!(
        plain.contains("parallel region 0 in main (parallel for)"),
        "{plain}"
    );
    assert_eq!(plain, no_gc);
}

#[test]
fn a_consumed_temporary_is_released() {
    // Level 1 (Phase 20 §13 item 4 rev 9): a clone temporary consumed by
    // `println` is released after the last use. A clone has no intermediate
    // formatter buffer, so the IR's only `tn_dealloc` is the statement-end
    // release (the negative control removes it).
    let tree = Tree::new("no_gc_temp_release");
    write_file(
        &tree.join("main.tn"),
        "function main(): void {\n    let s = \"abc\";\n    println(s.clone());\n}\n",
    );
    let (ok, ir) = emit_llvm(&tree, &["--no-gc"]);
    assert!(ok, "the no-GC build failed:\n{ir}");
    assert!(
        ir.lines()
            .any(|line| line.contains("call void @tn_dealloc(ptr")),
        "the clone temporary is not released:\n{ir}"
    );
}

#[test]
fn a_consumed_slice_literal_pairs_its_allocation() {
    // The slice literal's `tn_alloc_desc` is the compiler's buffer; the
    // statement-end release pairs it with `tn_dealloc`.
    let tree = Tree::new("no_gc_slice_temp_release");
    write_file(
        &tree.join("main.tn"),
        "function main(): void {\n    println([1, 2, 3].len());\n}\n",
    );
    let (ok, ir) = emit_llvm(&tree, &["--no-gc"]);
    assert!(ok, "the no-GC build failed:\n{ir}");
    assert!(
        ir.contains("call ptr @tn_alloc_desc("),
        "the slice literal lost its allocation:\n{ir}"
    );
    assert!(
        ir.lines()
            .any(|line| line.contains("call void @tn_dealloc(ptr")),
        "the slice temporary is not released:\n{ir}"
    );
}

#[test]
fn the_collecting_build_still_initializes_the_collector() {
    let tree = Tree::new("no_gc_collecting_ir");
    write_file(&tree.join("main.tn"), &source());
    let (ok, ir) = emit_llvm(&tree, &[]);
    assert!(ok, "the collecting build failed:\n{ir}");
    assert!(
        ir.lines()
            .any(|line| line.contains("call void @tn_gc_init")),
        "the collecting build lost its `tn_gc_init` call:\n{ir}"
    );
}

#[test]
fn the_frozen_c_backend_refuses_a_global_allocator() {
    let tree = Tree::new("no_gc_c_backend_global");
    write_file(
        &tree.join("main.tn"),
        "import alloc.allocator;\n\n\
         @global_allocator\n\
         let A: allocator.SystemAllocator = allocator.SystemAllocator();\n\n\
         function main(): void {\n    println(7);\n}\n",
    );
    let mut command = Command::new(env!("CARGO_BIN_EXE_tn"));
    command.current_dir(tree.as_ref());
    let output = command
        .args(["check", "--emit-c", "main.tn"])
        .output()
        .expect("launch tn");
    assert!(
        !output.status.success(),
        "the C backend accepted a global allocator"
    );
    let combined = format!(
        "{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(combined.contains("E9003"), "missing E9003:\n{combined}");
    assert!(
        combined.contains("global_allocator"),
        "missing the allocator message:\n{combined}"
    );
}

#[test]
fn the_frozen_c_backend_refuses_the_mode() {
    let tree = Tree::new("no_gc_c_backend");
    write_file(&tree.join("main.tn"), &source());
    let mut command = Command::new(env!("CARGO_BIN_EXE_tn"));
    command.current_dir(tree.as_ref());
    let output = command
        .args(["check", "--no-gc", "--emit-c", "main.tn"])
        .output()
        .expect("launch tn");
    assert!(!output.status.success(), "the C backend accepted --no-gc");
    let combined = format!(
        "{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(combined.contains("E9003"), "missing E9003:\n{combined}");
    assert!(
        combined.contains("requires the LLVM backend"),
        "missing the backend message:\n{combined}"
    );
}
