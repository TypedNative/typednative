//! A50-owning-storage-06: the allocator's failure surface (Phase 50 §5.1/§5.7/
//! §5.9). `Layout` validation is deterministic, a normal `DefaultAllocator`
//! round-trip is safe (its release hook reclaims nothing — the collector owns
//! reclamation), and a size the runtime cannot represent aborts instead of
//! handing back a null pointer.

mod common;

use common::{run_stdout, Tree};
use std::process::Command;

/// Builds `source` and returns the tree (which owns the directory: dropping it
/// deletes the executable) together with the executable's path.
fn build(name: &str, source: &str) -> (Tree, std::path::PathBuf) {
    let tree = Tree::new(name);
    std::fs::write(tree.join("main.tn"), source).expect("write source");
    let exe = tree.join("main.exe");
    let out = Command::new(env!("CARGO_BIN_EXE_tn"))
        .arg("build")
        .arg(tree.join("main.tn"))
        .arg("-o")
        .arg(&exe)
        .output()
        .expect("launch tn build");
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    (tree, exe)
}

const ROUND_TRIP: &str = r#"
import alloc.allocator;

function kind(read e: allocator.AllocError): string {
    match (e) {
        .InvalidLayout() => { return "invalid"; },
        .OutOfMemory() => { return "oom"; },
        .SizeOverflow() => { return "overflow"; },
    }
}

trusted function roundtrip(): void {
    let write d = allocator.DefaultAllocator();
    match (allocator.Layout.new(64, 8)) {
        Ok(layout) => {
            match (d.allocate(layout)) {
                Ok(storage) => {
                    // The default capability never fabricates a pointer: an `Ok`
                    // is real storage.
                    let p = Ptr<u8>.from_ptr(storage);
                    p.raw_write(7);
                    print(p.raw_read());
                    d.deallocate(storage, layout);
                    // The release hook is the collector's, so the value is still
                    // readable here (the collector reclaims, not `deallocate`).
                    print(p.raw_read());
                },
                Err(e) => { print(kind(e)); },
            }
        },
        Err(e) => { print(kind(e)); },
    }
}

function main(): void {
    // §5.1: zero and non-power-of-two alignments are `InvalidLayout`.
    match (allocator.Layout.new(16, 0)) {
        Ok(_) => { print("accepted-zero"); },
        Err(e) => { print(kind(e)); },
    }
    match (allocator.Layout.new(16, 3)) {
        Ok(_) => { print("accepted-odd"); },
        Err(e) => { print(kind(e)); },
    }
    roundtrip();
}
"#;

/// §5.1/§5.9: layout validation and a full allocate/write/read/deallocate
/// round-trip through the default capability.
#[test]
fn layout_validation_and_the_default_allocator_round_trip() {
    let (_tree, exe) = build("allocator_roundtrip", ROUND_TRIP);
    let out = run_stdout(&exe);
    // `print` emits no newline, so the four prints concatenate.
    assert_eq!(out.trim(), "invalidinvalid77", "{out}");
}

/// §5.9/§5.7: a request the runtime cannot represent aborts — it never returns
/// a null pointer to the fallible surface, so `Ok` always denotes real storage.
#[test]
fn an_unrepresentable_size_aborts_instead_of_returning_null() {
    let source = r#"
import alloc.allocator;

function main(): void {
    // Any non-wrapping alignment passes `Layout.new`; the *size* overflow is the
    // runtime's to reject, and it does so by aborting (the collector's OOM
    // policy) rather than by returning a null pointer.
    match (allocator.Layout.new(18446744073709551615, 8)) {
        Ok(layout) => {
            let write d = allocator.DefaultAllocator();
            match (d.allocate(layout)) {
                Ok(_) => { print("allocated"); },
                Err(e) => { print(kind_of(e)); },
            }
        },
        Err(_) => { print("rejected-early"); },
    }
    print("unreachable");
}

function kind_of(read e: allocator.AllocError): string {
    match (e) {
        .InvalidLayout() => { return "invalid"; },
        .OutOfMemory() => { return "oom"; },
        .SizeOverflow() => { return "overflow"; },
    }
}
"#;
    let (_tree, exe) = build("allocator_overflow_abort", source);
    let run = Command::new(&exe).output().expect("run the program");
    assert!(
        !run.status.success(),
        "an unrepresentable size must abort, not print: {}",
        String::from_utf8_lossy(&run.stdout)
    );
    let stderr = String::from_utf8_lossy(&run.stderr);
    assert!(
        stderr.contains("allocation size overflow"),
        "unexpected stderr: {stderr}"
    );
}
