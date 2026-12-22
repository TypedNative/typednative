//! Phase 53 §2.15 (I2): the exported symbol of an `extern(public)` function is a
//! boundary thunk. A C caller reaches it by its derived symbol and sees the wire
//! representation: `bool` is one byte, a byte other than 0/1 terminates the
//! process (§2.8/§2.9), and a scalar is its own wire form.

use std::path::Path;
use std::process::Command;

const SOURCE: &str = include_str!("public_abi_host/lib.tn");
const CALLER: &str = include_str!("public_abi_host/caller.c");

fn available() -> bool {
    let ok = Command::new("clang")
        .arg("--version")
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false);
    if !ok {
        eprintln!("skipped: clang is required");
    }
    ok
}

/// The compiler under test; a test binary cross-built for another host reads `TN_TEST_TN`.
fn tn_path() -> std::path::PathBuf {
    match std::env::var_os("TN_TEST_TN") {
        Some(path) => path.into(),
        None => env!("CARGO_BIN_EXE_tn").into(),
    }
}

fn scratch(tag: &str) -> test_support::scratch::Scratch {
    test_support::scratch::Scratch::new(&format!("tn_public_abi_{tag}"))
}

fn clang(dir: &Path, args: &[&Path], out: &Path, extra: &[&str]) {
    let built = Command::new("clang")
        .current_dir(dir)
        .args(extra)
        .args(args)
        .arg("-o")
        .arg(out)
        .output()
        .expect("run clang");
    assert!(
        built.status.success(),
        "clang failed:\n{}",
        String::from_utf8_lossy(&built.stderr)
    );
}

#[test]
fn a_c_caller_sees_the_wire_form_and_a_bad_bool_byte_terminates() {
    if !available() {
        return;
    }
    let (_dir, exe) = check_c_caller("thunk", false, SOURCE, CALLER);
    for (mode, why) in [
        ("null", "a null pointer with a non-zero length"),
        ("tag", "an optional tag of 2"),
        ("optbool", "a present optional bool of 2"),
        ("rec", "a null record pointer"),
        ("f", "a bool field of 2"),
        ("w", "a nested bool field of 3"),
        (
            "v",
            "an interface pair with a vtable this library did not produce",
        ),
        ("x", "an interface pair with a null context"),
        ("z", "a null write buffer with a non-zero length"),
        ("p", "an optional record tag of 2"),
        ("m", "an optional enum payload that is not a discriminant"),
        ("e", "an enum value that is not a discriminant"),
        (
            "i",
            "an internal panic (an index out of bounds) inside the library: it terminates, it never unwinds through the boundary",
        ),
        ("g", "an enum field that is not a discriminant"),
    ] {
        let bad = Command::new(&exe).arg(mode).output().expect("run caller");
        assert!(!bad.status.success(), "{why} must not be accepted");
        assert_aborted(&bad, why);
    }

    // Section 2.9: a trap runs no destructor. The control (`D`) returns normally and the value drops;
    // the trap (`d`) has the same value live and prints nothing.
    let control = Command::new(&exe).arg("D").output().expect("run caller");
    assert_eq!(control.status.code(), Some(0), "the in-range call returns");
    assert!(
        String::from_utf8_lossy(&control.stdout).contains("dropped"),
        "the control shows the destructor does run on a normal return: {}",
        String::from_utf8_lossy(&control.stdout)
    );
    let trapped = Command::new(&exe).arg("d").output().expect("run caller");
    assert_aborted(&trapped, "a trap with a live value that has a destructor");
    assert!(
        !String::from_utf8_lossy(&trapped.stdout).contains("dropped"),
        "a trap must not run destructors: {}",
        String::from_utf8_lossy(&trapped.stdout)
    );
}

// The full host fixture deliberately retains GC objects. This smaller host
// tests the same scalar boundary and two enum layouts in either runtime.
#[test]
fn const_enum_from_a_c_caller() {
    if !available() {
        return;
    }
    let source = r#"
enum Payload<const N: usize> { Values([i32; N]), Empty }
@abi("demo.logic", major = 1)
extern(public) function both(read a: bool, read b: bool): bool { return a && b; }
@abi("demo.logic", major = 1)
extern(public) function sum(read x: i32): i32 {
    let a = Payload<2>.Values([1,x]);
    let b = Payload<4>.Values([2,3,4,x+1]);
    match (a) {
        .Values(xs) => {
            match (b) {
                .Values(ys) => { return xs[1] + ys[3]; },
                _ => { return -1; },
            }
        },
        _ => { return -2; },
    }
}
function main(): void {}
"#;
    let caller = r#"
extern unsigned char both(unsigned char, unsigned char) __asm__("tn_public.demo.logic.1.both");
extern int sum(int) __asm__("tn_public.demo.logic.1.sum");
int main(int argc, char** argv) {
    if (argc > 1) return both(2,1);
    return both(1,1) != 1 || sum(20) != 41;
}
"#;
    for no_gc in [false, true] {
        check_c_caller(
            if no_gc { "enum_owned" } else { "enum_gc" },
            no_gc,
            source,
            caller,
        );
    }
}

fn check_c_caller(
    tag: &str,
    no_gc: bool,
    source: &str,
    caller_source: &str,
) -> (test_support::scratch::Scratch, std::path::PathBuf) {
    let dir = scratch(tag);
    let src = dir.join("lib.tn");
    std::fs::write(&src, source).expect("write source");
    let mut command = Command::new(tn_path());
    command.args(["check", "--emit-llvm"]);
    if no_gc {
        command.arg("--no-gc");
    }
    let emitted = command
        .arg(&src)
        .output()
        .expect("run tn check --emit-llvm");
    assert!(
        emitted.status.success(),
        "{}",
        String::from_utf8_lossy(&emitted.stderr)
    );
    let ir = String::from_utf8_lossy(&emitted.stdout).replacen(
        "define dso_local i32 @main(i32 %argc, ptr %argv) {",
        "define dso_local i32 @tn_unused_entry(i32 %argc, ptr %argv) {",
        1,
    );
    assert!(ir.contains("@tn_public.demo.logic.1.both(i8 %p0, i8 %p1)"));
    let ll = dir.join("lib.ll");
    std::fs::write(&ll, ir).expect("write IR");
    let obj = dir.join("lib.o");
    clang(&dir, &[&ll], &obj, &["-c"]);

    let runtime = dir.join("tn_runtime.c");
    std::fs::write(&runtime, codegen_llvm::runtime_source_with(no_gc)).expect("write runtime");
    let caller = dir.join("caller.c");
    std::fs::write(&caller, caller_source).expect("write caller");
    let exe = dir.join("caller.exe");
    let libs: &[&str] = if cfg!(unix) {
        &["-lm", "-lpthread", "-ldl"]
    } else {
        &[]
    };
    clang(&dir, &[&caller, &runtime, &obj], &exe, libs);

    let ok = Command::new(&exe).output().expect("run caller");
    assert_eq!(ok.status.code(), Some(0), "valid wire values must pass");

    let bad = Command::new(&exe).arg("bad").output().expect("run caller");
    assert!(
        !bad.status.success(),
        "a bool byte of 2 must not be accepted"
    );
    assert!(
        String::from_utf8_lossy(&bad.stderr).contains("Public ABI boundary"),
        "the runtime names the failure: {}",
        String::from_utf8_lossy(&bad.stderr)
    );

    (dir, exe)
}

/// Phase 53 section 2.9: every failure terminates the process through the runtime's `abort()` after
/// one `typednative: ...` line on stderr. The observable status is the host C library's and is not
/// promised: a POSIX target ends by SIGABRT, a Windows target by the CRT's non-zero exit code.
fn assert_aborted(out: &std::process::Output, why: &str) {
    assert!(!out.status.success(), "{why} must terminate the process");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.starts_with("typednative: "),
        "{why}: the runtime names the failure first: {stderr}"
    );
    #[cfg(unix)]
    {
        use std::os::unix::process::ExitStatusExt;
        assert_eq!(out.status.signal(), Some(6), "{why}: abort() is SIGABRT");
    }
}
