//! I1/I2 end-to-end guards: aggregate loans survive wrappers and calls.
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};
static NEXT: AtomicUsize = AtomicUsize::new(0);
use test_support::scratch::Scratch;

fn check(source: &str, no_gc: bool) -> (bool, String) {
    let dir = Scratch::new(&format!(
        "aggregate-loan-{}",
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    std::fs::write(dir.join("main.tn"), source).expect("write probe");
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_tn"));
    cmd.current_dir(&*dir).arg("check");
    if no_gc {
        cmd.arg("--no-gc");
    }
    let out = cmd.arg("main.tn").output().expect("run checker");
    (
        out.status.success(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

#[test]
fn aggregate_return_keeps_the_source_loan() {
    for (ret, construct, use_view) in [
        ("View", "View { data: a }", "println(h.data[0]);"),
        ("(Slice<i64>, i32)", "(a, 0)", "println(h.0[0]);"),
        (
            "Result<View, i32>",
            "Ok(View { data: a })",
            "match (h) { Ok(v) => { println(v.data[0]); } Err(_) => {} }",
        ),
        (
            "View?",
            "View { data: a }",
            "if (let v = h) { println(v.data[0]); }",
        ),
        (
            "Choice",
            "Choice.One(a)",
            "match (h) { .One(v) => { println(v[0]); } }",
        ),
        ("Mixed", "Mixed([0], a)", "println(h.data[0]);"),
    ] {
        let source = format!("struct View {{ data: Slice<i64> }}\nstruct Mixed {{ own: [i64], data: Slice<i64> }}\nenum Choice {{ One(Slice<i64>) }}\nfunction make(read a: [i64]): {ret} {{ return {construct}; }}\nfunction main(): void {{ let a: [i64] = [7,8]; let h = make(a); {{ let b = a; println(b[0]); }} {use_view} }}");
        for no_gc in [false, true] {
            let (ok, err) = check(&source, no_gc);
            assert!(!ok, "accepted dangling {ret} under no_gc={no_gc}");
            assert!(
                err.contains("E1103") || err.contains("E1101") || err.contains("E5410"),
                "wrong rejection: {err}"
            );
            assert!(
                !err.contains("E2005"),
                "blanket no-GC refusal masked a loan: {err}"
            );
        }
    }
}

#[test]
fn aggregate_return_is_usable_while_owner_lives() {
    let source="struct View { data: Slice<i64> } function make(read a: [i64]): View { return View { data: a }; } function main(): void { let a: [i64] = [7,8]; let h=make(a); println(h.data[0]); println(a[1]); }";
    for mode in [false, true] {
        let (ok, err) = check(source, mode);
        assert!(ok, "valid loan rejected: {err}");
    }
}

const SUM: &str = "function sum(read s: Slice<i32>): i32 { let n=0; for v of s { n+=v; } return n; } function change(write s: Slice<i32>): void { s[0]=9; } function main(): void { let a: [i32]=[1,2,3]; println(sum(a)); change(write a); println(sum(a)); }";

#[test]
fn no_gc_non_retaining_view_calls_execute() {
    for opt in ["-O0", "-O2"] {
        let dir = Scratch::new(&format!(
            "view-calls-{}",
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::write(dir.join("main.tn"), SUM).expect("write probe");
        let out = Command::new(env!("CARGO_BIN_EXE_tn"))
            .current_dir(&*dir)
            .args(["run", "--backend", "llvm", "--no-gc", opt, "main.tn"])
            .output()
            .expect("run no-GC program");
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        assert_eq!(
            String::from_utf8_lossy(&out.stdout).replace("\r\n", "\n"),
            "6\n14\n"
        );
    }
}

#[test]
fn no_gc_returned_view_wrappers_preserve_loans() {
    for (ret, expr, use_view) in [
        ("(Slice<i64>, i32)", "(s[..], 0)", "println(h.0[0]);"),
        (
            "Result<Slice<i64>, i32>",
            "Ok(s[..])",
            "match (h) { Ok(v) => { println(v[0]); } Err(_) => {} }",
        ),
    ] {
        for invalid in [false, true] {
            let disturb = if invalid {
                "let b=a; println(b[0]);"
            } else {
                ""
            };
            let source=format!("function wrap(read s: Slice<i64>): {ret} {{ return {expr}; }} function main(): void {{ let a: [i64]=[7,8]; let h=wrap(a); {disturb} {use_view} }}");
            let (ok, err) = check(&source, true);
            if invalid {
                assert!(!ok, "lost {ret} loan");
                assert!(!err.contains("E2005"), "blanket refusal: {err}");
            } else {
                assert!(ok, "valid {ret} loan rejected: {err}");
            }
        }
    }
}

#[test]
fn indirect_target_union_preserves_the_returned_loan() {
    for invalid in [false, true] {
        let disturb = if invalid {
            "let moved=b; println(moved[0]);"
        } else {
            ""
        };
        let source=format!("function main(): void {{ let a: [i64]=[7,8]; let b: [i64]=[9,10]; let f: function(read Slice<i64>, read Slice<i64>) -> (Slice<i64>,i32) = (read s: Slice<i64>, read t: Slice<i64>) => (s[..],0); if (a[0] == 7) {{ f=(read s: Slice<i64>, read t: Slice<i64>) => (t[..],1); }} let h=f(a,b); {disturb} println(h.0[0]); }}");
        let (ok, err) = check(&source, true);
        if invalid {
            assert!(!ok, "indirect call lost its loan");
            assert!(!err.contains("E2005"), "blanket refusal: {err}");
        } else {
            assert!(ok, "valid indirect loan rejected: {err}");
        }
    }
}

#[test]
fn unknown_view_callee_is_still_refused() {
    let(ok,err)=check("function invoke(f: function(read Slice<i64>) -> void, read s: Slice<i64>): void { f(s); } function main(): void { let a: [i64]=[1]; invoke((read v: Slice<i64>) => { println(v.len()); }, a); }",true);
    assert!(
        !ok && err.contains("E2005"),
        "unknown target must retain conservatively: {err}"
    );
}

#[test]
fn retaining_a_view_in_caller_storage_is_not_a_safe_no_gc_call() {
    let source="struct Hold { data: Slice<i64> } function store(write h: Hold, read s: Slice<i64>): void { h.data=s[..]; } function main(): void { let a: [i64]=[1]; let b: [i64]=[2]; let h=Hold(a); store(write h,b); println(h.data[0]); }";
    let (ok, err) = check(source, true);
    assert!(
        !ok && err.contains("E2005"),
        "retaining store accepted or rejected for unrelated reason: {err}"
    );
}

#[test]
fn independently_returned_owner_does_not_borrow_input_elements() {
    let source="function copy(read a: [i64]): [i64] { return [a[0]]; } function main(): void { let a: [i64]=[7]; let b=copy(a); let c=a; println(c[0]); println(b[0]); }";
    for mode in [false, true] {
        let (ok, err) = check(source, mode);
        assert!(ok, "independent owner became loan: {err}");
    }
}

#[test]
fn overwritten_return_field_keeps_the_new_source_loan() {
    let source="struct View { data: Slice<i64> } function pick(read a: [i64], read b: [i64]): View { let h=View(a); h.data=b; return h; } function main(): void { let a: [i64]=[1]; let b: [i64]=[2]; let h=pick(a,b); let moved=b; println(moved[0]); println(h.data[0]); }";
    let (ok, err) = check(source, false);
    assert!(!ok, "overwritten field lost its loan");
    assert!(
        err.contains("E1103") || err.contains("E1101") || err.contains("E5410"),
        "wrong rejection: {err}"
    );
}

#[test]
fn taking_a_view_address_does_not_hide_retention_by_an_unknown_callee() {
    let source="extern(native) function save(read p: usize): void; trusted function expose(read s: Slice<i64>): void { save(address_of(s)); } function main(): void { let a: [i64]=[1]; expose(a); }";
    let (ok, err) = check(source, true);
    assert!(
        !ok && err.contains("E2005"),
        "unknown pointer target hid view retention: {err}"
    );
}

#[test]
fn fresh_class_identity_is_not_its_nested_handle() {
    let source="class C { child: C?, n: i64 } function fresh(read c: C): C { return C(c,0); } function touch(write a: C, read b: C): void { a.n=b.n; } function main(): void { let a=C(none,1); let b=fresh(a); touch(write b,a); }";
    let (ok, err) = check(source, false);
    assert!(ok, "fresh class was merged with its field: {err}");
}

#[test]
fn library_owner_factory_does_not_borrow_its_capacity_argument() {
    let source="import alloc.array; function main(): void { let read n: usize=4; let a=array.Array<i32>.with_capacity(n); a.push(1); let write v=a.slice_mut(); v[0]=9; println(v[0]); }";
    for mode in [false, true] {
        let (ok, err) = check(source, mode);
        assert!(
            ok,
            "library owner inherited a value argument's permission: {err}"
        );
    }
}
