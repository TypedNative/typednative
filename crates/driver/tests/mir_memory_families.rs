//! Real-frontend coverage of bounded MIR memory-loop origins and legality fences.
use std::path::Path;
use std::process::Command;
use test_support::scratch::Scratch;

const CAP: usize = 67;

fn emit(dir: &Path, source: &Path, flag: &str, no_gc: bool) -> String {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_tn"));
    cmd.current_dir(dir)
        .args(["check", "--backend", "llvm", "-O2", flag])
        .arg(source);
    if no_gc {
        cmd.arg("--no-gc");
    }
    let out = cmd.output().expect("emit memory-family analysis");
    assert!(
        out.status.success(),
        "{source:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout).expect("UTF-8 analysis")
}

fn gates(dir: &Path, source: &Path, legal: bool, no_gc: bool) -> String {
    let loops = emit(dir, source, "--emit-loops", no_gc);
    assert_eq!(
        loops.matches("loop header").count(),
        1,
        "{source:?}: {loops}"
    );
    assert_eq!(
        loops
            .matches(if legal { ", Vectorize" } else { ", Skip" })
            .count(),
        1,
        "{source:?}: {loops}"
    );
    let ir = emit(dir, source, "--emit-llvm", no_gc);
    for (verdict, expected) in [("true", legal), ("false", !legal)] {
        assert_eq!(
            ir.contains(&format!("\"llvm.loop.vectorize.enable\", i1 {verdict}")),
            expected,
            "{source:?}: wrong {verdict} metadata\n{ir}"
        );
    }
    ir
}

fn actual_vectors(dir: &Path, ir: &str, float: bool, no_gc: bool) {
    let raw = dir.join(format!("raw-{no_gc}.ll"));
    let optimized = dir.join(format!("optimized-{no_gc}.ll"));
    std::fs::write(&raw, ir).unwrap();
    let out = Command::new("clang")
        .args(["-O2", "-S", "-emit-llvm", "-x", "ir"])
        .arg(&raw)
        .arg("-o")
        .arg(&optimized)
        .output()
        .expect("clang is required for native memory-loop tests");
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let optimized = std::fs::read_to_string(optimized).unwrap();
    let found = if float {
        optimized.contains("fmul <") && optimized.contains("fadd <")
    } else {
        optimized.contains("load <") && optimized.contains("store <")
    };
    assert!(
        found,
        "expected actual optimized vector {}:\n{optimized}",
        if float {
            "arithmetic"
        } else {
            "integer copies"
        }
    );
}

fn run_modes(dir: &Path, source: &Path, expected: &[f64]) {
    for opt in ["-O0", "-O2"] {
        for no_gc in [false, true] {
            let mut cmd = Command::new(env!("CARGO_BIN_EXE_tn"));
            cmd.current_dir(dir)
                .args(["run", "--backend", "llvm", opt])
                .arg(source);
            if no_gc {
                cmd.arg("--no-gc");
            }
            let out = cmd.output().expect("run memory-family native program");
            assert!(
                out.status.success(),
                "{source:?}, {opt}, no_gc={no_gc}: {}\n{}",
                String::from_utf8_lossy(&out.stdout),
                String::from_utf8_lossy(&out.stderr)
            );
            let values: Vec<f64> = String::from_utf8(out.stdout)
                .unwrap()
                .lines()
                .map(|v| v.trim().parse().expect("numeric field output"))
                .collect();
            assert_eq!(
                values, expected,
                "{source:?}, {opt}, no_gc={no_gc}: every field and untouched tail"
            );
        }
    }
}

fn elements(ty: &str, bias: usize) -> String {
    (0..CAP)
        .map(|i| {
            let value = i * 2 + bias;
            let literal = if ty.starts_with('f') {
                format!("{value}.0")
            } else {
                value.to_string()
            };
            format!("mem.black_box<{ty}>({literal})")
        })
        .collect::<Vec<_>>()
        .join(",")
}

fn buffers(ty: &str, owned: bool) -> String {
    let length = if owned {
        String::new()
    } else {
        format!(";{CAP}")
    };
    format!(
        "let a:[{ty}{length}] = [{}];let b:[{ty}{length}] = [{}];",
        elements(ty, 1),
        elements(ty, 5)
    )
}

fn fields() -> String {
    (0..CAP)
        .map(|i| format!("println(a[{i}]);println(b[{i}]);"))
        .collect()
}

// Rust oracle uses exact small integers/halves; no floating tolerance can hide a wrong field.
fn oracle(start: usize, end: usize, offset: usize, swap: bool) -> Vec<f64> {
    (0..CAP)
        .flat_map(|i| {
            let a = (i * 2 + 1) as f64;
            let b = (i * 2 + 5) as f64;
            if (start + offset..end + offset).contains(&i) {
                if swap {
                    [b, a]
                } else {
                    [a, a * 0.5 + b - 1.0]
                }
            } else {
                [a, b]
            }
        })
        .collect()
}

#[test]
fn numeric_copies_and_direct_owned_and_fixed_views_vectorize() {
    // Integer swaps use a bounded opaque runtime trip count so the optimizer
    // cannot replace all copies with forwarding between scalar SSA values.
    for (name, ty, owned, view, offset, swap) in [
        ("f64_partial", "f64", false, "", 0, false),
        ("i32_copy", "i32", false, "", 0, true),
        ("u64_copy", "u64", false, "", 0, true),
        ("owned_range", "f64", true, "range", 2, false),
        ("owned_tail", "f64", true, "tail", 2, false),
        ("fixed_range", "f32", false, "range", 2, false),
        ("fixed_tail", "f64", false, "tail", 2, false),
    ] {
        let dir = Scratch::new(&format!("mir-memory-{name}"));
        let (views, x, y) = match view {
            "range" => ("let x=a[2..65];let write y=b[2..65];", "x", "y"),
            "tail" => ("let x=a[2..];let write y=b[2..];", "x", "y"),
            _ => ("", "a", "b"),
        };
        let update = if swap {
            "let previous=a[i];a[i]=b[i];b[i]=previous;".to_string()
        } else {
            format!("{y}[i]=({x}[i]*0.5+{y}[i])-1.0;")
        };
        let candidate = if swap {
            format!("let n=mem.black_box<usize>(58);if(n<=58){{let i:usize=3;while(i<n){{{update}i=i+1;}}}}")
        } else {
            format!("let i:usize=3;while(i<58){{{update}i=i+1;}}")
        };
        // End=58 is deliberately not a lane-width multiple after start=3.
        let text = format!(
            "import core.mem;trusted function main():void {{{}{views}
            {candidate}{}}}",
            buffers(ty, owned),
            fields()
        );
        let path = dir.join("main.tn");
        std::fs::write(&path, text).unwrap();
        for no_gc in [false, true] {
            let ir = gates(&dir, &path, true, no_gc);
            actual_vectors(&dir, &ir, !swap, no_gc);
        }
        run_modes(&dir, &path, &oracle(3, 58, offset, swap));
    }
}

#[test]
fn guarded_runtime_bounds_use_capacity_and_descriptor_length() {
    for (name, owned, limit) in [
        ("capacity", false, "67"),
        ("descriptor_len", true, "y.len()"),
    ] {
        let dir = Scratch::new(&format!("mir-memory-guard-{name}"));
        let mut expected = Vec::new();
        let calls = [0, 1, 3, 17, 66, 67, 68]
            .into_iter()
            .map(|n| {
                expected.extend(oracle(3, if n <= CAP { n.max(3) } else { 3 }, 0, false));
                format!("kernel(mem.black_box<usize>({n}));")
            })
            .collect::<String>();
        let text = format!(
            "import core.mem;
            function kernel(n:usize):void {{{}let x=a[0..67];let write y=b[0..67];
                if(n<={limit}){{let i:usize=3;while(i<n){{y[i]=(x[i]*0.5+y[i])-1.0;i=i+1;}}}}{}}}
            trusted function main():void {{{calls}}}",
            buffers("f64", owned),
            fields()
        );
        let path = dir.join("main.tn");
        std::fs::write(&path, text).unwrap();
        for no_gc in [false, true] {
            let ir = gates(&dir, &path, true, no_gc);
            actual_vectors(&dir, &ir, true, no_gc);
        }
        run_modes(&dir, &path, &expected);
    }
}

#[test]
fn overlap_effects_reductions_stay_skip_and_pure_calls_vectorize() {
    for name in [
        "overlap",
        "copied_root_offsets",
        "bound_mutation",
        "capture",
        "call",
        "pure_call",
        "integer_add",
        "hidden_reduction",
        "unknown_slice",
        "call_factory_origin",
    ] {
        let dir = Scratch::new(&format!("mir-memory-skip-{name}"));
        let mut a: Vec<f64> = (0..CAP).map(|i| (i * 2 + 1) as f64).collect();
        let mut b: Vec<f64> = (0..CAP).map(|i| (i * 2 + 5) as f64).collect();
        let mut extra = Vec::new();
        let mut before = String::new();
        let mut after = String::new();
        let mut bound = "58";
        let mut ty = "f64";
        let update = match name {
            "overlap" => {
                for i in 3..58 {
                    a[i + 1] = a[i] + 0.5;
                }
                "a[i+1]=a[i]+0.5;"
            }
            "copied_root_offsets" => {
                // The proof conservatively traces the inline copy to the
                // same origin; unequal slice offsets must not gain a certificate.
                b.clone_from(&a);
                b[4..59].copy_from_slice(&a[3..58]);
                "y[i]=x[i];"
            }
            "bound_mutation" => {
                before = "let count=n;if(count<=67){count=58;".into();
                after = "}".into();
                bound = "count";
                b[3..58].copy_from_slice(&a[3..58]);
                "b[i]=a[i];"
            }
            "capture" => {
                after = "let callback=()=>{println(a[0]);};callback();".into();
                extra.push(a[0]);
                b[3..58].copy_from_slice(&a[3..58]);
                "b[i]=a[i];"
            }
            "call" | "pure_call" => {
                for i in 3..58 {
                    b[i] = a[i] + 1.0;
                }
                "b[i]=helper(a[i]);"
            }
            "integer_add" => {
                ty = "i32";
                for i in 3..58 {
                    b[i] = a[i] + 1.0;
                }
                "b[i]=a[i]+1;"
            }
            "hidden_reduction" => {
                before = "let sum:f64=0.0;let next:f64=0.0;".into();
                after = "println(sum);".into();
                extra.push(a[3..58].iter().sum());
                b[3..58].copy_from_slice(&a[3..58]);
                "next=sum+a[i];sum=next;b[i]=a[i];"
            }
            "unknown_slice" | "call_factory_origin" => {
                before = "if(n<=y.len()){let read x=input;".into();
                after = "}".into();
                bound = "n";
                b[3..58].copy_from_slice(&a[3..58]);
                "y[i]=x[i];"
            }
            _ => unreachable!(),
        };
        let (text, expected) = if name == "copied_root_offsets" {
            let text = format!(
                "import core.mem;trusted function main():void {{
                let a:[f64;67] = [{}];let b=a;
                let x=a[0..65];let write y=b[1..66];let i:usize=3;
                while(i<58){{{update}i=i+1;}}{}}}",
                elements("f64", 1),
                fields()
            );
            (
                text,
                a.into_iter()
                    .zip(b)
                    .flat_map(|(x, y)| [x, y])
                    .collect::<Vec<_>>(),
            )
        } else if name == "call_factory_origin" {
            // A factory call supplies no fresh-buffer certificate. This is
            // also the fence that keeps library Array factory origins closed.
            let text = format!(
                "import core.mem;
                function factory():[f64;67] {{let value:[f64;67] = [{}];return value;}}
                trusted function main():void {{let a=factory();let b:[f64;67] = [{}];
                    let write y=b[0..67];let i:usize=3;
                    while(i<58){{y[i]=a[i];i=i+1;}}{}}}",
                elements("f64", 1),
                elements("f64", 5),
                fields()
            );
            (
                text,
                a.into_iter()
                    .zip(b)
                    .flat_map(|(x, y)| [x, y])
                    .collect::<Vec<_>>(),
            )
        } else if name == "unknown_slice" {
            let text = format!(
                "import core.mem;
                function kernel(read input:Slice<f64>,write y:Slice<f64>,n:usize):void {{
                    {before}let i:usize=3;while(i<{bound}){{{update}i=i+1;}}{after}}}
                trusted function main():void {{{}let x=a[0..67];let write y=b[0..67];
                    kernel(x,write y,58);{}}}",
                buffers(ty, false),
                fields()
            );
            (
                text,
                a.into_iter()
                    .zip(b)
                    .flat_map(|(x, y)| [x, y])
                    .collect::<Vec<_>>(),
            )
        } else {
            // Emit arrays before callback/sum output so field order is fixed.
            let (close, suffix) = if name == "bound_mutation" {
                (after.as_str(), "")
            } else {
                ("", after.as_str())
            };
            // Rev12 admits the old float-only helper. Keep its full native
            // oracle, and separately retain a memory-reading call as Skip.
            let helper = if name == "call" {
                "let g:f64=1.0;function helper(x:f64):f64{return x+g;}"
            } else {
                "function helper(x:f64):f64{return x+1.0;}"
            };
            let text = format!(
                "import core.mem;{helper}
                function kernel(n:usize):void {{{}{before}let i:usize=3;
                    while(i<{bound}){{{update}i=i+1;}}{close}{}{suffix}}}
                trusted function main():void {{kernel(58);}}",
                buffers(ty, false),
                fields()
            );
            let mut expected: Vec<_> = a.into_iter().zip(b).flat_map(|(x, y)| [x, y]).collect();
            expected.extend(extra);
            (text, expected)
        };
        let path = dir.join("main.tn");
        std::fs::write(&path, text).unwrap();
        if name == "copied_root_offsets" {
            // These simultaneous overlapping loans fail in the frontend;
            // require that rejection and never build or execute the program.
            for opt in ["-O0", "-O2"] {
                for no_gc in [false, true] {
                    let mut cmd = Command::new(env!("CARGO_BIN_EXE_tn"));
                    cmd.current_dir(&*dir)
                        .args(["check", "--backend", "llvm", opt])
                        .arg(&path);
                    if no_gc {
                        cmd.arg("--no-gc");
                    }
                    let out = cmd.output().expect("check conflicting slice loans");
                    let diagnostics = String::from_utf8_lossy(&out.stderr);
                    assert!(
                        !out.status.success(),
                        "{opt}, no_gc={no_gc}: conflicting loans accepted"
                    );
                    assert!(
                        diagnostics.contains("error[E1101]")
                            && diagnostics.contains("conflicting `read` and `write` accesses"),
                        "{opt}, no_gc={no_gc}: {diagnostics}"
                    );
                }
            }
            continue;
        }
        for no_gc in [false, true] {
            gates(&dir, &path, name == "pure_call", no_gc);
        }
        run_modes(&dir, &path, &expected);
    }
}

#[test]
fn checked_integer_overflow_stays_scalar_and_preserves_the_failure_prefix() {
    let dir = Scratch::new("mir-memory-checked-overflow");
    let values = (0..CAP)
        .map(|i| {
            format!(
                "mem.black_box<i32>({})",
                if i == 17 { i32::MAX } else { i as i32 }
            )
        })
        .collect::<Vec<_>>()
        .join(",");
    let text = format!(
        "import core.mem;
        extern(C) function fflush(stream:Ptr<u8>):i32;
        trusted function main():void {{
        let a:[i32;67] = [{values}];let b:[i32;67] = [0;67];
        println(12345);
        // C fflush(NULL) flushes all output streams before the expected abort.
        // Use an actual null pointer, not an integer masquerading as a FILE*.
        let flushed=fflush(Ptr<u8>.from_address(0));if(flushed!=0){{return;}}
        let i:usize=3;while(i<58){{b[i]=a[i]+1;i=i+1;}}
        println(99999);}}"
    );
    let source = dir.join("overflow.tn");
    std::fs::write(&source, text).unwrap();
    for no_gc in [false, true] {
        gates(&dir, &source, false, no_gc);
    }
    for opt in ["-O0", "-O2"] {
        for no_gc in [false, true] {
            let executable = dir.join(format!(
                "overflow-{opt}-{no_gc}{}",
                if cfg!(windows) { ".exe" } else { "" }
            ));
            let mut cmd = Command::new(env!("CARGO_BIN_EXE_tn"));
            cmd.current_dir(&*dir)
                .args(["build", "--backend", "llvm", opt])
                .arg(&source)
                .arg("-o")
                .arg(&executable);
            if no_gc {
                cmd.arg("--no-gc");
            }
            let built = cmd.output().expect("build checked overflow control");
            assert!(
                built.status.success(),
                "{opt}, no_gc={no_gc}: {}",
                String::from_utf8_lossy(&built.stderr)
            );
            // `tn run` discards child stdout on failure. Observe the actual
            // process so the flushed prefix remains part of this trap oracle.
            let out = Command::new(&executable)
                .current_dir(&*dir)
                .output()
                .expect("execute checked overflow control directly");
            assert!(
                !out.status.success(),
                "{opt}, no_gc={no_gc}: overflow must fail"
            );
            assert_eq!(
                String::from_utf8_lossy(&out.stdout).trim(),
                "12345",
                "{opt}, no_gc={no_gc}: preserve prefix, never reach success marker"
            );
            assert!(
                String::from_utf8_lossy(&out.stderr).contains("overflow"),
                "{opt}, no_gc={no_gc}: {}",
                String::from_utf8_lossy(&out.stderr)
            );
        }
    }
}
