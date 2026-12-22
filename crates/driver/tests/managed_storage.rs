//! A15-02: the storage decision is consumed by codegen - an explicit `managed`
//! local (Heap + Traced) is a GC block with a type descriptor on both backends.

mod common;

use std::process::Command;

#[test]
fn an_explicit_managed_local_is_a_traced_gc_block() {
    let fixture = common::repo_root().join("tests/storage/managed_traced_block.tn");
    for flag in ["--emit-llvm", "--emit-c"] {
        let out = Command::new(env!("CARGO_BIN_EXE_tn"))
            .arg("check")
            .arg(flag)
            .arg(&fixture)
            .output()
            .expect("run tn check --emit-*");
        assert!(
            out.status.success(),
            "{flag}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        let text = String::from_utf8_lossy(&out.stdout);
        assert!(text.contains("tn_alloc_desc"), "{flag}: {text}");
        assert!(text.contains("tn_desc_type_"), "{flag}: {text}");
        assert!(text.contains("tn_trace_type_"), "{flag}: {text}");
    }
}

#[test]
fn a_small_escaping_heap_owned_local_is_a_gc_block() {
    let fixture = common::repo_root().join("tests/storage/escaping_owned_small.tn");
    for flag in ["--emit-llvm", "--emit-c"] {
        let out = Command::new(env!("CARGO_BIN_EXE_tn"))
            .arg("check")
            .arg(flag)
            .arg(&fixture)
            .output()
            .expect("run tn check --emit-*");
        assert!(
            out.status.success(),
            "{flag}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        let text = String::from_utf8_lossy(&out.stdout);
        // A15-02: the escaping local is a descriptor-less `tn_alloc` block,
        // not a stack slot. The class churn uses `tn_alloc_desc`, so this call
        // shape identifies the promoted local.
        let call = if flag == "--emit-llvm" {
            "call ptr @tn_alloc("
        } else {
            "*)tn_alloc((int64_t)"
        };
        assert!(text.contains(call), "{flag}: no {call} in\n{text}");
        if flag == "--emit-llvm" && cfg!(target_pointer_width = "64") {
            // Pair owns a {ptr, len} handle: 16 bytes, alignment 8. The
            // two-i32 payload is 8 bytes, so it cannot satisfy this assertion.
            assert!(
                text.contains("call ptr @tn_alloc(i64 16, i64 8)"),
                "missing promoted owner record: {text}"
            );
        }
    }
}
