//! Native value call placement and broadcast emission, with native field oracles.
use std::process::Command;
use test_support::scratch::Scratch;

fn raw(tag: &str, text: &str) -> String {
    let dir = Scratch::new(tag);
    let src = dir.join("main.tn");
    std::fs::write(&src, text).unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_tn"))
        .args(["check", "-O2", "--emit-llvm"])
        .arg(&src)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout).unwrap()
}

fn function<'a>(ir: &'a str, name: &str) -> &'a str {
    let metadata = ir
        .lines()
        .find(|l| l.contains(&format!("!DISubprogram(name: \"{name}\",")))
        .unwrap();
    let symbol = metadata
        .split("linkageName: \"")
        .nth(1)
        .unwrap()
        .split('"')
        .next()
        .unwrap();
    ir.split("\ndefine ")
        .find(|s| {
            s.lines()
                .next()
                .is_some_and(|l| l.contains(&format!("@{symbol}(")))
        })
        .unwrap()
        .split("\n}")
        .next()
        .unwrap()
}

#[test]
fn named_matrix_return_after_vector_leaf_call_has_no_heap_materialization() {
    let ir = raw("native_named_return", "function affine(read x:vec<f32,4>):vec<f32,4>{return x*0.5+0.125;} function factory(read x:vec<f32,4>):mat<f32,4,4>{let a=affine(x);let result=mat4(a,a,a,a);return result;} function main():void{let m=factory(vec4(1.0));println((m*vec4(1.0)).x);}");
    assert!(
        !ir.contains("call ptr @tn_alloc("),
        "named numeric matrix return must not allocate"
    );
}

#[test]
fn broadcasts_use_one_insert_and_a_zero_mask_shuffle() {
    for n in [1, 3, 4, 64] {
        let text = format!("function splat(read x:f32,read v:vec<f32,{n}>):vec<f32,{n}>{{return v*x;}}function main():void{{}}");
        let ir = raw("native_splat_ir", &text);
        let splat = function(&ir, "splat");
        assert_eq!(splat.matches("insertelement").count(), 1, "lanes={n}");
        assert_eq!(
            splat.matches("shufflevector").count(),
            usize::from(n > 1),
            "lanes={n}"
        );
        if n > 1 {
            assert!(splat.contains("zeroinitializer"));
        }
    }
    for n in [2, 3, 4] {
        let text = format!(
            "function splat(read x:f32):vec<f32,{n}>{{return vec{n}(x);}}function main():void{{}}"
        );
        let ir = raw("native_ctor_splat_ir", &text);
        let splat = function(&ir, "splat");
        assert_eq!(splat.matches("insertelement").count(), 1, "ctor lanes={n}");
        assert_eq!(splat.matches("shufflevector").count(), 1, "ctor lanes={n}");
    }
}

#[test]
fn repeated_scalar_value_constructor_uses_the_broadcast_path() {
    for n in [2, 3, 4, 64] {
        let args = std::iter::repeat_n("x", n).collect::<Vec<_>>().join(",");
        let ir = raw("native_repeated_ctor", &format!("function splat(read x:f64):vec<f64,{n}>{{return vec<f64,{n}>({args});}}function main():void{{}}"));
        let splat = function(&ir, "splat");
        assert_eq!(splat.matches("insertelement").count(), 1);
        assert_eq!(splat.matches("shufflevector").count(), 1);
    }
}

fn oracle(dir: &std::path::Path) -> std::path::PathBuf {
    let obj = dir.join("oracle.o");
    let source = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/support/native_materialization_oracle.c");
    let out = Command::new("clang")
        .args([
            "-O2",
            "-ffp-contract=off",
            "-Wall",
            "-Wextra",
            "-Werror",
            "-c",
        ])
        .arg(source)
        .arg("-o")
        .arg(&obj)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    obj
}

fn native_modes(dir: &std::path::Path, source: &str, obj: &std::path::Path) {
    let src = dir.join("main.tn");
    std::fs::write(&src, source).unwrap();
    for opt in ["-O0", "-O2"] {
        for no_gc in [false, true] {
            let exe = dir.join("main.exe");
            let mut cmd = Command::new(env!("CARGO_BIN_EXE_tn"));
            cmd.args(["build", opt])
                .arg(&src)
                .arg("--link")
                .arg(obj)
                .arg("-o")
                .arg(&exe)
                .env("TN_EXPERIMENTAL_OWNER_SLOTS", "0")
                .env("TN_EXPERIMENTAL_DYNAMIC_LOOPS", "0")
                .env("TN_EXPERIMENTAL_BOUNDS_CHECKS", "0");
            if no_gc {
                cmd.arg("--no-gc");
            }
            let out = cmd.output().unwrap();
            assert!(
                out.status.success(),
                "{opt} no_gc={no_gc}: {}",
                String::from_utf8_lossy(&out.stderr)
            );
            let out = Command::new(&exe).output().unwrap();
            assert!(
                out.status.success(),
                "{opt} no_gc={no_gc}: {}",
                String::from_utf8_lossy(&out.stderr)
            );
            assert_eq!(
                String::from_utf8(out.stdout).unwrap().replace('\r', ""),
                "ok\n"
            );
        }
    }
}

#[test]
fn native_matrix_fields_counts_and_copy_independence() {
    for (ty, bits) in [("f32", 32), ("f64", 64)] {
        let dir = Scratch::new(&format!("native_matrix_fields_{bits}"));
        let obj = oracle(&dir);
        let mut audit = String::new();
        for (name, changed) in [("m", 1), ("copy", 0)] {
            for col in 0..4 {
                let lanes = (0..4)
                    .map(|i| if i == col { "1.0" } else { "0.0" })
                    .collect::<Vec<_>>()
                    .join(",");
                let column = format!("c{changed}_{col}");
                audit.push_str(&format!("let {column}={name}*vec<{ty},4>({lanes});"));
                for (row, component) in ["x", "y", "z", "w"].iter().enumerate() {
                    audit.push_str(&format!(
                        "nm_audit{bits}({row},{col},{column}.{component},{changed});"
                    ));
                }
            }
        }
        let entries = (0..4)
            .flat_map(|col| {
                ["x", "y", "z", "w"]
                    .iter()
                    .map(move |row| format!("a.{row}+{col}.0"))
            })
            .collect::<Vec<_>>()
            .join(",");
        let source = format!(
            r#"import core.mem;
extern(native) function nm_seed{bits}():{ty};extern(native) function nm_audit{bits}(row:usize,col:usize,value:{ty},changed:usize):void;extern(native) function nm_seen():usize;
function affine(read x:vec<{ty},4>):vec<{ty},4>{{return x*0.5+0.125;}}
function factory(read x:{ty}):mat<{ty},4,4>{{let a=affine(vec<{ty},4>(x,x+1.0,x+2.0,x+3.0));let value=mat<{ty},4,4>({entries});return value;}}
trusted function main():void{{let before=mem.alloc_count();let frees=mem.free_count();let m=factory(nm_seed{bits}());let copy=m;m=m+1.0;let allocations=mem.alloc_count()-before;let released=mem.free_count()-frees;if(allocations!=0 || released!=0){{println("bad counts");}}{audit}if(nm_seen()!=32){{println("bad visits");}}println("ok");}}
"#
        );
        native_modes(&dir, &source, &obj);
    }
}

#[test]
fn native_broadcast_preserves_nan_zero_bits_and_single_evaluation() {
    for (ty, bits) in [("f32", 32), ("f64", 64)] {
        let dir = Scratch::new(&format!("native_broadcast_bits_{bits}"));
        let obj = oracle(&dir);
        let source = format!(
            r#"
extern(native) function nm_value{bits}(i:usize):{ty};extern(native) function nm_bits{bits}(i:usize,value:{ty}):void;extern(native) function nm_evaluations():usize;extern(native) function nm_seen():usize;
function main():void{{let i:usize=0;while(i<4){{let scalar=nm_value{bits}(i);let v=vec<{ty},4>(scalar,scalar,scalar,scalar);nm_bits{bits}(i,v.x);nm_bits{bits}(i,v.y);nm_bits{bits}(i,v.z);nm_bits{bits}(i,v.w);i=i+1;}}let mixed=vec<{ty},4>(nm_value{bits}(0),nm_value{bits}(1),nm_value{bits}(2),nm_value{bits}(3));nm_bits{bits}(0,mixed.x);nm_bits{bits}(1,mixed.y);nm_bits{bits}(2,mixed.z);nm_bits{bits}(3,mixed.w);if(nm_evaluations()!=8 || nm_seen()!=20){{println("bad count");}}println("ok");}}
"#
        );
        native_modes(&dir, &source, &obj);
    }
}
