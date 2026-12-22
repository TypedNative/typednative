//! Compiler-generated task frames, exercised in both optimization/GC modes.
use std::path::PathBuf;
use std::process::{Command, Output, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};
static MATRIX_CASE: AtomicUsize = AtomicUsize::new(0);
use test_support::scratch::Scratch;

fn compiler() -> PathBuf {
    std::env::var_os("TN_TEST_TN")
        .map(PathBuf::from)
        .unwrap_or_else(|| env!("CARGO_BIN_EXE_tn").into())
}
fn bounded(mut command: Command) -> Output {
    let mut child = command
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn test process");
    let start = Instant::now();
    while child.try_wait().expect("poll process").is_none() {
        if start.elapsed() > Duration::from_secs(60) {
            let _ = child.kill();
            let out = child.wait_with_output().unwrap();
            panic!(
                "async test timed out: {}",
                String::from_utf8_lossy(&out.stderr)
            );
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    child.wait_with_output().expect("collect output")
}
fn success(output: Output) -> String {
    assert!(
        output.status.success(),
        "{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout)
        .unwrap()
        .replace("\r\n", "\n")
}
fn run_case(source: &str, expected: &str, extra: &[&str]) {
    let case = MATRIX_CASE.fetch_add(1, Ordering::Relaxed);
    let scratch = Scratch::new(&format!("async-compiler-matrix-{case}"));
    let src = scratch.join("main.tn");
    std::fs::write(&src, source).unwrap();
    for opt in ["-O0", "-O2"] {
        for no_gc in [false, true] {
            let mut command = Command::new(compiler());
            command
                .current_dir(&*scratch)
                .args(["run", opt])
                .env("TN_GC_THRESHOLD", "1")
                .args(extra)
                .arg(&src);
            if no_gc {
                command.arg("--no-gc");
            }
            assert_eq!(
                success(bounded(command)),
                expected.replace("\r\n", "\n"),
                "{opt},no_gc={no_gc}"
            );
        }
    }
}
macro_rules! fixture {
    ($test:ident,$name:literal) => {
        #[test]
        fn $test() {
            run_case(
                include_str!(concat!("../../../tests/parallel/", $name, ".tn")),
                include_str!(concat!("../../../tests/parallel/", $name, ".expected")),
                &[],
            );
        }
    };
}
fixture!(cold_construction, "async_cold_call");
fixture!(nested_suspension, "async_nested_yield");
fixture!(loop_suspension, "async_loop");
fixture!(generic_await, "async_generic");
fixture!(generic_spawn, "async_generic_spawn");
fixture!(generic_spawn_drop, "async_generic_spawn_drop");
fixture!(nested_spawn_drop, "async_nested_spawn_drop");
fixture!(method_receiver, "async_method");
fixture!(unstarted_capture_drop, "async_capture_drop");
fixture!(owned_output, "async_owned_result");
fixture!(owned_buffer, "async_owned_buffer");
fixture!(generic_codec, "async_generic_codec");
fixture!(erased_codec, "async_erased_codec");
fixture!(spawn_interleaves, "async_spawn");
fixture!(spawn_blocks_borrow, "async_spawn_blocks");
fixture!(spawn_storage_join, "async_spawn_storage_join");
fixture!(cold_storage_factory, "async_storage_cold_factory");
fixture!(early_scope_join, "async_scope_early");
fixture!(loan_ends_on_await, "async_loan_after");
fixture!(returned_external_view, "async_return_slice");
#[test]
fn partial_move_survives_suspension() {
    run_case(
        include_str!("../../../tests/parallel/async_partial_move.tn"),
        include_str!("../../../tests/parallel/async_partial_move.expected"),
        &["--partial-moves"],
    );
}
#[test]
fn no_gc_allocations_balance() {
    run_case(
        include_str!("../../../tests/parallel/async_allocation_balance.tn"),
        "true\n",
        &[],
    );
}
#[test]
fn managed_value_survives_suspended_parent() {
    let scratch = Scratch::new("async-frame-gc");
    let src = scratch.join("main.tn");
    std::fs::write(
        &src,
        include_str!("../../../tests/parallel/async_gc_frame.tn"),
    )
    .unwrap();
    for opt in ["-O0", "-O2"] {
        let mut command = Command::new(compiler());
        command
            .current_dir(&*scratch)
            .env("TN_GC_THRESHOLD", "1")
            .args(["run", opt])
            .arg(&src);
        assert_eq!(success(bounded(command)), "42\n");
    }
}
#[test]
fn suspended_compiler_frame_drops_exactly_initialized_values() {
    let scratch = Scratch::new("async-frame-pending-drop");
    let c = scratch.join("step.c");
    let obj = scratch.join("step.o");
    std::fs::write(&c,"#include <stdint.h>\nextern int64_t tn_async_step(uintptr_t);\nint64_t tn_test_async_step(uintptr_t task) {return tn_async_step(task); }\n").unwrap();
    let mut native = Command::new("clang");
    native.args(["-c", "-O2"]).arg(c).arg("-o").arg(&obj);
    success(bounded(native));
    let source = r#"import core.ops;
import core.task.yield_now;
extern(native) function tn_test_async_step(handle: usize): i64;
extern(native) function tn_alloc_count(): u64;
extern(native) function tn_free_count(): u64;
struct Mark { id: i32 }
Mark implements ops.Drop { trusted function drop(read self): void { println(self.id); } }
async function work(move m: Mark): void {
 let a = Mark(2); await yield_now(); let b = Mark(3); await yield_now(); println(99);
}
trusted function main(): void {
 let a = tn_alloc_count(); let f = tn_free_count();
 { let t = work(Mark(1)); let raw = Ptr<usize>.from_address(address_of(t)).raw_read();
   let pending = tn_test_async_step(raw); if (pending != 0) { println(98); } }
 println((tn_alloc_count()-a)==(tn_free_count()-f));
}
"#;
    let src = scratch.join("main.tn");
    std::fs::write(&src, source).unwrap();
    for opt in ["-O0", "-O2"] {
        for no_gc in [false, true] {
            let mut command = Command::new(compiler());
            command
                .current_dir(&*scratch)
                .args(["run", opt])
                .arg(&src)
                .arg("--link")
                .arg(&obj);
            if no_gc {
                command.arg("--no-gc");
            }
            assert_eq!(success(bounded(command)), "2\n1\ntrue\n");
        }
    }
}

#[test]
fn frame_roots_remain_registered_during_user_drop_collection() {
    let scratch = Scratch::new("async-frame-drop-gc");
    let c = scratch.join("step.c");
    let obj = scratch.join("step.o");
    std::fs::write(&c,"#include <stdint.h>\nextern int64_t tn_async_step(uintptr_t);\nint64_t tn_test_async_step(uintptr_t task) {return tn_async_step(task); }\n").unwrap();
    let mut native = Command::new("clang");
    native.args(["-c", "-O2"]).arg(c).arg("-o").arg(&obj);
    success(bounded(native));
    let source = r#"import core.ops;
import core.task.yield_now;
extern(native) function tn_test_async_step(handle: usize): i64;
extern(native) function tn_gc_collect(): void;
class Payload { n: i32 }
struct Mark { payload: Payload }
Mark implements ops.Drop {
 trusted function drop(read self): void { tn_gc_collect(); println(self.payload.n); }
}
async function work(move m: Mark): void {
 let a = Mark(Payload(42)); await yield_now(); let b = Mark(Payload(43)); await yield_now(); println(99);
}
trusted function main(): void {
 let t = work(Mark(Payload(41))); let raw = Ptr<usize>.from_address(address_of(t)).raw_read();
 let pending = tn_test_async_step(raw); if (pending != 0) { println(98); }
}
"#;
    let src = scratch.join("main.tn");
    std::fs::write(&src, source).unwrap();
    for opt in ["-O0", "-O2"] {
        let mut command = Command::new(compiler());
        command
            .current_dir(&*scratch)
            .env("TN_GC_THRESHOLD", "1")
            .args(["run", opt])
            .arg(&src)
            .arg("--link")
            .arg(&obj);
        assert_eq!(success(bounded(command)), "42\n41\n");
    }
}

#[test]
fn frozen_c_explicitly_refuses_task_execution() {
    let scratch = Scratch::new("async-c-backend-refusal");
    let src = scratch.join("main.tn");
    std::fs::write(
        &src,
        include_str!("../../../tests/parallel/async_cold_call.tn"),
    )
    .unwrap();
    let mut command = Command::new(compiler());
    command
        .current_dir(&*scratch)
        .args(["build", "--backend", "c"])
        .arg(&src);
    let output = bounded(command);
    let diagnostics = String::from_utf8_lossy(&output.stderr);
    assert!(!output.status.success());
    assert!(
        diagnostics.contains("E0701") && diagnostics.contains("LLVM backend"),
        "{diagnostics}"
    );
    assert!(!diagnostics.contains("E9000"), "{diagnostics}");
}

#[test]
fn allocator_contract_rejects_io_and_suspension() {
    for source in [
        include_str!("../../../tests/parallel/async_allocator_io_e4722.tn"),
        include_str!("../../../tests/parallel/async_allocator_suspend_e4722.tn"),
    ] {
        let scratch = Scratch::new("async-allocator-effects");
        let src = scratch.join("main.tn");
        std::fs::write(&src, source).unwrap();
        for opt in ["-O0", "-O2"] {
            for no_gc in [false, true] {
                let mut command = Command::new(compiler());
                command.args(["check", opt]).arg(&src);
                if no_gc {
                    command.arg("--no-gc");
                }
                let output = bounded(command);
                assert!(!output.status.success());
                assert!(
                    !String::from_utf8_lossy(&output.stderr).contains("E9000"),
                    "{}",
                    String::from_utf8_lossy(&output.stderr)
                );
                assert!(
                    String::from_utf8_lossy(&output.stderr).contains("E4722"),
                    "{}",
                    String::from_utf8_lossy(&output.stderr)
                );
            }
        }
    }
}
fixture!(allocator_nested_failure, "parallel_region_nested_failure");
fixture!(allocator_failure_flatten, "parallel_failure_flatten");
fixture!(allocator_region_failure, "parallel_region_failure");

fixture!(async_thread_bound_capture, "async_thread_bound");

fixture!(returned_external_place, "async_return_place");
fixture!(returned_explicit_place, "async_return_place_explicit");
#[test]
fn wrapped_generic_place_output() {
    run_case(
        include_str!("../../../tests/parallel/async_return_place_wrapped.tn"),
        "42\n",
        &["--partial-moves"],
    );
}

fixture!(borrowed_output_has_no_drop, "async_borrowed_output_drop");

fixture!(
    generic_extractor_preserves_place,
    "async_generic_extract_place"
);
fixture!(
    generic_extractor_preserves_read,
    "async_generic_extract_read"
);

#[test]
fn ownership_and_effect_rejections_in_all_modes() {
    let cases: [(&str, &str, &[&str]); 14] = [
        (
            include_str!("../../../tests/parallel/async_storage_closure_forward.tn"),
            "E4506",
            &[],
        ),
        (
            include_str!("../../../tests/parallel/async_storage_factory_immediate_write.tn"),
            "E4506",
            &[],
        ),
        (
            include_str!("../../../tests/parallel/async_storage_factory_drive.tn"),
            "E4506",
            &[],
        ),
        (
            include_str!("../../../tests/parallel/async_spawn_storage_conflict.tn"),
            "E4506",
            &[],
        ),
        (
            include_str!("../../../tests/parallel/async_double_await.tn"),
            "E0801",
            &[],
        ),
        (
            include_str!("../../../tests/parallel/async_local_view_escape.tn"),
            "E5410",
            &[],
        ),
        (
            include_str!("../../../tests/parallel/async_write_loan_conflict.tn"),
            "E1101",
            &[],
        ),
        (
            include_str!("../../../tests/parallel/async_spawn_write_loan_conflict.tn"),
            "E1102",
            &[],
        ),
        (
            include_str!("../../../tests/parallel/async_write_value_return_e0301.tn"),
            "E0301",
            &[],
        ),
        (
            include_str!("../../../tests/parallel/async_effect_helper.tn"),
            "E4720",
            &[],
        ),
        (
            include_str!("../../../tests/parallel/async_loan_read_conflict.tn"),
            "E1101",
            &[],
        ),
        (
            include_str!("../../../tests/parallel/async_loan_factory_slice_conflict.tn"),
            "E1101",
            &[],
        ),
        (
            include_str!("../../../tests/parallel/async_loan_wrapped_write_conflict.tn"),
            "E1101",
            &["--partial-moves"],
        ),
        (
            include_str!("../../../tests/parallel/async_borrowed_task_await_e2510.tn"),
            "E2510",
            &[],
        ),
    ];
    for (index, (source, code, extra)) in cases.into_iter().enumerate() {
        let scratch = Scratch::new(&format!("async-rejection-matrix-{index}"));
        let src = scratch.join("main.tn");
        std::fs::write(&src, source).unwrap();
        for opt in ["-O0", "-O2"] {
            for no_gc in [false, true] {
                let mut command = Command::new(compiler());
                command.args(["check", opt]).args(extra).arg(&src);
                if no_gc {
                    command.arg("--no-gc");
                }
                let output = bounded(command);
                let diagnostics = String::from_utf8_lossy(&output.stderr);
                assert!(!output.status.success(), "{code}, {opt}, no_gc={no_gc}");
                assert!(
                    diagnostics.contains(code) && !diagnostics.contains("E9000"),
                    "{diagnostics}"
                );
            }
        }
    }
}

fixture!(mixed_task_capture_permissions, "async_loan_mixed");
fixture!(factory_read_capture_permissions, "async_loan_factory_read");
fixture!(
    borrowed_task_output_remains_a_view,
    "async_borrowed_task_view"
);

fixture!(
    generic_extractor_can_narrow_write_to_read,
    "async_generic_extract_narrow_read"
);

#[test]
fn ordinary_place_accessors_remain_disjoint() {
    run_case(
        include_str!("../../../tests/layers/place_two_fields_disjoint.tn"),
        "6 11",
        &[],
    );
    run_case(
        include_str!("../../../tests/layers/query_two_columns.tn"),
        "11 22",
        &[],
    );
}
