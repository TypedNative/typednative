mod cache_receipt;

use std::process::{Command, Output};
use test_support::scratch::Scratch;
fn ok(out: Output) -> String {
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout).unwrap().replace('\r', "")
}
fn command() -> Command {
    let mut c = Command::new(env!("CARGO_BIN_EXE_tn"));
    c.env_remove("TN_EXPERIMENTAL_DYNAMIC_LOOPS")
        .env_remove("TN_EXPERIMENTAL_OWNER_SLOTS");
    c
}
const KERNEL:&str="function marked(write d:Slice<f32>,read s:Slice<f32>,read n:usize):void {let i:usize=0;while(i<n){d[i]=s[i]*2.0+1.0;i=i+1;}}";
#[test]
fn dynamic_selection_is_per_definition_and_respects_global_overrides() {
    if !cfg!(target_arch = "x86_64") {
        return;
    }
    let dir = Scratch::new("experimental_scope");
    let p = dir.join("main.tn");
    std::fs::write(&p,format!("@experimental_opt(dynamic_loop)\n{KERNEL}\n{}\nfunction main():void {{let a:[f32]=[1.0,2.0,3.0,4.0];let b:[f32]=[0.0,0.0,0.0,0.0];marked(write b,a,4);neighbor(write b,a,4);println(b[0]);}}",KERNEL.replace("marked","neighbor"))).unwrap();
    for (mode, count) in [(None, 1), (Some("0"), 0), (Some("1"), 2)] {
        let mut c = command();
        c.args(["check", "--emit-llvm"]).arg(&p);
        if let Some(mode) = mode {
            c.env("TN_EXPERIMENTAL_DYNAMIC_LOOPS", mode);
        }
        let ir = ok(c.output().unwrap());
        assert_eq!(ir.matches("_guard:").count(), count);
    }
}
#[test]
fn malformed_and_misplaced_experimental_options_are_errors() {
    let dir = Scratch::new("experimental_errors");
    let p = dir.join("main.tn");
    for text in [
        "@experimental_opt() function main():void {}",
        "@experimental_opt(unknown) function main():void {}",
        "@experimental_opt(\"dynamic_loop\") function main():void {}",
        "@experimental_opt(x=dynamic_loop) function main():void {}",
        "@experimental_opt(dynamic_loop,dynamic_loop) function main():void {}",
        "@experimental_opt(dynamic_loop) @experimental_opt(dynamic_loop) function main():void {}",
        "@experimental_opt(dynamic_loop) struct Bad {x:i32,} function main():void {}",
        "@experimental_opt(dynamic_loop) const x:i32=1; function main():void {}",
    ] {
        std::fs::write(&p, text).unwrap();
        let out = command().arg("check").arg(&p).output().unwrap();
        assert!(!out.status.success(), "accepted {text}");
        assert!(
            String::from_utf8_lossy(&out.stderr).contains("E3211"),
            "{text}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
    }
}
#[test]
fn groups_preserve_layout_library_metadata_conflicts_and_canonical_format() {
    let dir = Scratch::new("attribute_groups");
    let p = dir.join("main.tn");
    let source="@group_attr(@align(16), @group_attr(@repr(C), @component(tag = 7))) struct Pair {x:i32,} function main():void {println(size_of(Pair(7)));}";
    std::fs::write(&p, source).unwrap();
    let exe = dir.join("main.exe");
    ok(command()
        .arg("build")
        .arg(&p)
        .arg("-o")
        .arg(&exe)
        .output()
        .unwrap());
    assert_eq!(ok(Command::new(exe).output().unwrap()), "16\n");
    let text = ok(command().arg("fmt").arg(&p).output().unwrap());
    std::fs::write(&p, &text).unwrap();
    assert!(!text.contains("@group_attr"));
    assert!(text.contains("@component"));
    ok(command().arg("check").arg(&p).output().unwrap());
    std::fs::write(
        &p,
        "@group_attr(@align(16), @repr(packed)) struct Bad {x:i32,} function main():void {}",
    )
    .unwrap();
    let out = command().arg("check").arg(&p).output().unwrap();
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stderr).contains("E3202"));
}
#[test]
fn groups_are_nonempty_and_require_attribute_members() {
    let dir = Scratch::new("attribute_group_errors");
    let p = dir.join("main.tn");
    for group in [
        "@group_attr()",
        "@group_attr(align(16))",
        "@group_attr(@group_attr())",
    ] {
        std::fs::write(
            &p,
            format!("{group} struct Pair {{x:i32,}} function main():void {{}}"),
        )
        .unwrap();
        let out = command().arg("check").arg(&p).output().unwrap();
        assert!(!out.status.success());
        assert!(
            String::from_utf8_lossy(&out.stderr).contains("E3212"),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
    }
}
#[test]
fn grouped_native_test_is_removed_with_the_entire_enclosing_group() {
    let dir = Scratch::new("attribute_group_tests");
    let p = dir.join("main.tn");
    std::fs::write(&p,"import core.testing; @group_attr(@test) function probe():void {testing.assert(true);} function main():void {println(7);}").unwrap();
    ok(command().arg("check").arg(&p).output().unwrap());
    ok(command().arg("test").arg(&p).output().unwrap());
}
const OWNER: &str = r#"import alloc.array;
struct Owner {rows:array.Array<u64>,pad:[u64;506],extra:array.Array<u64>,}
function make(x:u64):Owner {let rows=array.Array<u64>.with_capacity(1);rows.push(x);return Owner(rows,[x+1;506],array.Array<u64>.with_capacity(1));}
function main():void {let a=make(7);println(a.rows.len());}"#;
#[test]
fn owner_selection_is_on_the_caller_in_normal_and_dump_frontends() {
    if !cfg!(target_arch = "x86_64") {
        return;
    }
    let dir = Scratch::new("experimental_owner");
    let p = dir.join("main.tn");
    for caller in [false, true] {
        let source = OWNER.replace(
            if caller {
                "function main"
            } else {
                "function make"
            },
            if caller {
                "@experimental_opt(owner_return_slots) function main"
            } else {
                "@experimental_opt(owner_return_slots) function make"
            },
        );
        std::fs::write(&p, source).unwrap();
        let ir = ok(command()
            .args(["check", "--emit-llvm"])
            .arg(&p)
            .output()
            .unwrap());
        assert_eq!(ir.contains("define internal void @tn_i4_slot_v1_"), caller);
        for dump in [false, true] {
            let exe = dir.join("main.exe");
            let mut c = command();
            let cache = dir.join(if caller {
                "owner-selected"
            } else {
                "factory-only"
            });
            c.args(["build", "-O2", "--emit-llvm"])
                .arg(&p)
                .arg("-o")
                .arg(&exe)
                .env("TN_INCR_DIR", &cache);
            if dump {
                c.arg("--emit-mir");
            }
            let ir = ok(c.output().unwrap());
            assert_eq!(
                ir.contains("define internal void @tn_i4_slot_v1_"),
                caller,
                "normal/dump frontend lost the owner slot selection"
            );
            assert_eq!(ok(Command::new(&exe).output().unwrap()), "1\n");
            cache_receipt::assert_llvm_artifact(&cache, "i4v41", &std::fs::read(&exe).unwrap());
        }
    }
}

#[test]
fn grouped_metadata_and_comments_survive_format_and_strict_checking() {
    let dir = Scratch::new("group_metadata");
    let p = dir.join("main.tn");
    std::fs::write(&p,"@group_attr( /* group note */ @align(16), @component(tag = 7)) struct Pair {x:i32,} function main():void {println(Pair.has_attr(\"component\"));println(Pair.has_attr(\"group_attr\"));}").unwrap();
    let exe = dir.join("main.exe");
    ok(command()
        .arg("build")
        .arg(&p)
        .arg("-o")
        .arg(&exe)
        .output()
        .unwrap());
    assert_eq!(ok(Command::new(exe).output().unwrap()), "true\nfalse\n");
    let text = ok(command().arg("fmt").arg(&p).output().unwrap());
    assert_eq!(text.matches("group note").count(), 1);
    std::fs::write(&p, &text).unwrap();
    assert_eq!(ok(command().arg("fmt").arg(&p).output().unwrap()), text);
    let out = command()
        .args(["check", "--deny-unknown-attrs"])
        .arg(&p)
        .output()
        .unwrap();
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stderr).contains("E3204"));
}
#[test]
fn generic_and_method_definitions_receive_dynamic_selection() {
    if !cfg!(target_arch = "x86_64") {
        return;
    }
    let dir = Scratch::new("experimental_instances");
    let p = dir.join("main.tn");
    let source = r#"
@group_attr(@experimental_opt(dynamic_loop))
function generic<T>(write d:Slice<f32>,read s:Slice<f32>,read n:usize,read tag:T):void {let i:usize=0;while(i<n){d[i]=s[i]*2.0+1.0;i=i+1;}}
struct Runner {x:i32,
 @experimental_opt(dynamic_loop)
 function apply(write d:Slice<f32>,read s:Slice<f32>,read n:usize):void {let i:usize=0;while(i<n){d[i]=s[i]*2.0+1.0;i=i+1;}}
}
function main():void {let a:[f32]=[1.0,2.0,3.0,4.0];let b:[f32]=[0.0,0.0,0.0,0.0];generic<i32>(write b,a,4,1);generic<u64>(write b,a,4,1);Runner.apply(write b,a,4);println(b[0]);}
"#;
    std::fs::write(&p, source).unwrap();
    let ir = ok(command()
        .args(["check", "--emit-llvm"])
        .arg(&p)
        .output()
        .unwrap());
    assert_eq!(ir.matches("_guard:").count(), 3);
}
#[test]
fn option_placement_covers_fields_variants_globals_and_locals() {
    let dir = Scratch::new("experimental_placements");
    let p = dir.join("main.tn");
    for source in ["struct Bad {@experimental_opt(dynamic_loop) x:i32,} function main():void {}","enum Bad {@experimental_opt(dynamic_loop) A,} function main():void {}","@experimental_opt(dynamic_loop) let global:i32=1; function main():void {}","@experimental_opt(dynamic_loop) distinct Bad=i32; function main():void {}","function main():void {@experimental_opt(dynamic_loop) let x:i32=1;}","struct Bad {x:i32,@experimental_opt(unknown) function f():void {}} function main():void {}"] {
  std::fs::write(&p,source).unwrap();let out=command().arg("check").arg(&p).output().unwrap();assert!(!out.status.success(),"{source}");assert!(String::from_utf8_lossy(&out.stderr).contains("E3211"),"{source}: {}",String::from_utf8_lossy(&out.stderr));
 }
}

#[test]
fn selective_global_disabled_cache_modes_and_both_memory_modes() {
    if !cfg!(target_arch = "x86_64") {
        return;
    }
    let dir = Scratch::new("experimental_cache");
    let p = dir.join("main.tn");
    std::fs::write(&p,format!("@experimental_opt(dynamic_loop) {KERNEL} {} function main():void {{let a:[f32]=[1.0,2.0,3.0,4.0];let b:[f32]=[0.0,0.0,0.0,0.0];marked(write b,a,4);neighbor(write b,a,4);println(b[0]);}}",KERNEL.replace("marked","neighbor"))).unwrap();
    for no_gc in [false, true] {
        let cache = dir.join(if no_gc { "cache-ng" } else { "cache-g" });
        let mut artifacts = Vec::new();
        for mode in [None, Some("1"), Some("0"), None, None] {
            let exe = dir.join("main.exe");
            let mut c = command();
            c.args(["build", "-O2", "--emit-llvm"])
                .arg(&p)
                .arg("-o")
                .arg(&exe)
                .env("TN_INCR_DIR", &cache);
            if no_gc {
                c.arg("--no-gc");
            }
            if let Some(mode) = mode {
                c.env("TN_EXPERIMENTAL_DYNAMIC_LOOPS", mode);
            }
            let ir = ok(c.output().unwrap());
            let guards = match mode {
                None => 1,
                Some("1") => 2,
                Some("0") => 0,
                _ => unreachable!(),
            };
            assert_eq!(ir.matches("_guard:").count(), guards);
            assert_eq!(ok(Command::new(&exe).output().unwrap()), "3\n");
            artifacts.push(std::fs::read(&exe).unwrap());
        }
        assert!(
            artifacts[3] == artifacts[4],
            "consecutive same-mode native cache hit changed artifact"
        );
        cache_receipt::assert_llvm_artifact(&cache, "dlv40", &artifacts[2]);
        cache_receipt::assert_llvm_artifact(&cache, "dlv41", &artifacts[4]);
        cache_receipt::assert_llvm_artifact(&cache, "dlv42", &artifacts[1]);
    }
}
#[test]
fn annotated_dynamic_profile_gates_remain_conservative() {
    let dir = Scratch::new("experimental_profiles");
    let p = dir.join("main.tn");
    std::fs::write(
        &p,
        format!("@experimental_opt(dynamic_loop) {KERNEL} function main():void {{}}"),
    )
    .unwrap();
    for args in [
        vec!["-g"],
        vec!["--shared"],
        vec!["--target-triple=aarch64-unknown-linux-gnu"],
    ] {
        let ir = ok(command()
            .args(["check", "--emit-llvm"])
            .args(args)
            .arg(&p)
            .output()
            .unwrap());
        assert!(!ir.contains("_guard:"));
    }
}

#[test]
fn unsupported_item_paths_do_not_discard_experimental_options() {
    let dir = Scratch::new("experimental_discarded");
    let p = dir.join("main.tn");
    for item in [
        "type Alias=i32;",
        "interface I {}",
        "extension i32 {}",
        "function overloads = overload { target };",
        "when(true) {function target():void {}} else {}",
    ] {
        std::fs::write(
            &p,
            format!("@experimental_opt(unknown) {item} function main():void {{}}"),
        )
        .unwrap();
        let out = command().arg("check").arg(&p).output().unwrap();
        assert!(!out.status.success(), "accepted {item}");
        assert!(
            String::from_utf8_lossy(&out.stderr).contains("E3211"),
            "{item}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
    }
}
#[test]
fn malformed_grouped_test_cannot_hide_its_syntax_error() {
    let dir = Scratch::new("experimental_test_syntax");
    let p = dir.join("main.tn");
    std::fs::write(
        &p,
        "@group_attr(@test, @group_attr()) function probe():void {} function main():void {}",
    )
    .unwrap();
    for cmd in ["check", "build", "test"] {
        let mut c = command();
        c.arg(cmd).arg(&p);
        if cmd == "build" {
            c.arg("-o").arg(dir.join("main.exe"));
        }
        let out = c.output().unwrap();
        assert!(!out.status.success(), "accepted malformed group via {cmd}");
        assert!(
            String::from_utf8_lossy(&out.stderr).contains("E3212"),
            "{cmd}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
    }
}

#[test]
fn grouped_file_identity_keeps_the_existing_abi_contract() {
    let dir = Scratch::new("group_file_abi");
    let p = dir.join("main.tn");
    let exe = dir.join("main.exe");
    std::fs::write(&p,"@group_attr(@abi(\"grouped.demo\", major=1)); extern(public) function add(read x:i32):i32 {return x+1;} function main():void {println(add(2));}").unwrap();
    ok(command()
        .arg("build")
        .arg(&p)
        .arg("-o")
        .arg(&exe)
        .output()
        .unwrap());
    assert_eq!(ok(Command::new(exe).output().unwrap()), "3\n");
}

#[test]
fn group_nesting_is_bounded_and_cannot_be_erased_by_native_tests() {
    let dir = Scratch::new("group_nesting_limit");
    let p = dir.join("main.tn");
    let source = format!(
        "{}@test{} function probe():void {{}} function main():void {{}}",
        "@group_attr(".repeat(1050),
        ")".repeat(1050)
    );
    std::fs::write(&p, source).unwrap();
    let out = command().arg("check").arg(&p).output().unwrap();
    assert!(!out.status.success());
    assert!(
        String::from_utf8_lossy(&out.stderr).contains("E0015"),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
}

#[test]
fn imported_grouped_test_diagnostics_survive_text_filtering() {
    let dir = Scratch::new("group_imported_errors");
    let p = dir.join("main.tn");
    std::fs::write(
        dir.join("helper.tn"),
        "@group_attr(@test,@group_attr()) function probe():void {}",
    )
    .unwrap();
    std::fs::write(&p, "import helper; function main():void {}").unwrap();
    for (cmd, dump) in [("check", false), ("build", false), ("build", true)] {
        let mut c = command();
        c.arg(cmd).arg(&p);
        if cmd == "build" {
            c.arg("-o").arg(dir.join("main.exe"));
        }
        if dump {
            c.arg("--emit-mir");
        }
        let out = c.output().unwrap();
        assert!(
            !out.status.success(),
            "import error was erased in {cmd} dump={dump}"
        );
        assert!(
            String::from_utf8_lossy(&out.stderr).contains("E3212"),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
    }
}
