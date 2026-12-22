//! The native object cache keys include all LLVM symbol references. A change
//! in the order of destructor discovery used to invalidate unrelated units.
use std::process::Command;
use test_support::scratch::Scratch;

#[test]
fn destructor_symbols_are_stable_across_processes_and_edits() {
    let dir = Scratch::new("drop_symbols");
    let source = r#"import core.ops;
struct A { x: i32 }
struct B { x: i32 }
struct C { x: i32 }
A implements ops.Drop { function drop(read self): void { print(self.x); } }
B implements ops.Drop { function drop(read self): void { print(self.x); } }
C implements ops.Drop { function drop(read self): void { print(self.x); } }
function main(): void { let a = A(1); let b = B(2); let c = C(3); }
"#;
    let emit = |text: &str| {
        std::fs::write(dir.join("drop.tn"), text).unwrap();
        let out = Command::new(env!("CARGO_BIN_EXE_tn"))
            .current_dir(dir.path())
            .env("TN_INCR_DIR", dir.join("cache"))
            .env("TN_DAEMON", "0")
            .args(["check", "--emit-llvm", "drop.tn"])
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8(out.stdout).unwrap()
    };
    let symbols = |ir: &str| {
        ir.lines()
            .filter_map(|line| line.strip_prefix("define dso_local void @tn_f"))
            .filter_map(|line| line.split_once("(%tn_s"))
            .filter_map(|(name, _)| name.split_once('_'))
            .map(|(def, slot)| (def.parse::<u32>().unwrap(), slot.parse::<u32>().unwrap()))
            .collect::<Vec<_>>()
    };
    let first = emit(source);
    let expected = symbols(&first);
    assert_eq!(expected.len(), 3);
    assert!(expected.windows(2).all(|w| w[0].0 < w[1].0), "{expected:?}");
    for text in [
        source.to_string(),
        format!("{source}// comment\n"),
        source.replace("A(1)", "A(7)"),
    ] {
        let ir = emit(&text);
        assert_eq!(symbols(&ir), expected);
        if text == source {
            assert!(ir == first, "identical source must emit byte-identical IR");
        }
    }
}
