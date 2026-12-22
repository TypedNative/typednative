//! A16-15: a trailing older-local scope end cannot destroy the returned value.
use std::path::Path;
use std::process::Command;
use test_support::scratch::Scratch;

#[test]
fn returned_local_survives_trailing_scope_ends() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let scratch = Scratch::new("return-scope-drop");
    std::fs::copy(
        root.join("tests/storage/return_local_drop_once.tn"),
        scratch.join("main.tn"),
    )
    .unwrap();
    let expected =
        std::fs::read_to_string(root.join("tests/storage/return_local_drop_once.expected"))
            .unwrap();
    for opt in ["-O0", "-O2"] {
        for no_gc in [false, true] {
            let exe = scratch.join("return.exe");
            let mut command = Command::new(env!("CARGO_BIN_EXE_tn"));
            command
                .current_dir(&*scratch)
                .args(["build", "--backend", "llvm", opt, "main.tn", "-o"])
                .arg(&exe);
            if no_gc {
                command.arg("--no-gc");
            }
            let build = command.output().unwrap();
            assert!(
                build.status.success(),
                "{}",
                String::from_utf8_lossy(&build.stderr)
            );
            let result = Command::new(exe).output().unwrap();
            assert!(
                result.status.success(),
                "{opt} no_gc={no_gc}: {}",
                String::from_utf8_lossy(&result.stderr)
            );
            assert_eq!(
                String::from_utf8_lossy(&result.stdout)
                    .replace("\r\n", "\n")
                    .trim(),
                expected.trim()
            );
        }
    }
}

// A conditional move makes the server a HeapOwned local. Its first store
// already has a guarded overwrite drop, even on the path skipping timeout.
// Count releases while the slot is live so this fails deterministically
// without depending on the allocator reusing or poisoning freed memory.
#[test]
fn conditional_move_receiver_keeps_its_slot_until_exit() {
    let scratch = Scratch::new("conditional-move-receiver");
    let source = r#"import core.ops;
extern(native) function tn_free_count(): u64;
struct Owner { id: i32 }
Owner implements ops.Drop {
    trusted function drop(read self): void { println(self.id); }
}
struct Server {
    resource: Owner,
    span: i32?,
    function timeout(move self, n: i32): Server {
        self.span = n;
        return move self;
    }
}
trusted function run(change: bool, id: i32): void {
    let before = tn_free_count();
    let server = Server(Owner(id), none);
    if (change) { server = server.timeout(8); }
    println(tn_free_count() - before);
    println(server.resource.id);
}
trusted function main(): void {
    let start = tn_free_count();
    run(false, 1);
    run(true, 2);
    println(tn_free_count() - start);
}
"#;
    std::fs::write(scratch.join("main.tn"), source).unwrap();
    for opt in ["-O0", "-O2"] {
        let exe = scratch.join("reassign.exe");
        let build = Command::new(env!("CARGO_BIN_EXE_tn"))
            .current_dir(&*scratch)
            .args([
                "build",
                "--backend",
                "llvm",
                "--no-gc",
                opt,
                "main.tn",
                "-o",
            ])
            .arg(&exe)
            .output()
            .unwrap();
        assert!(
            build.status.success(),
            "{opt}: {}",
            String::from_utf8_lossy(&build.stderr)
        );
        let run = Command::new(exe).output().unwrap();
        assert!(
            run.status.success(),
            "{opt}: {}",
            String::from_utf8_lossy(&run.stderr)
        );
        assert_eq!(
            String::from_utf8_lossy(&run.stdout)
                .replace("\r\n", "\n")
                .trim(),
            "0\n1\n1\n0\n2\n2\n2",
            "{opt}: each owner drops once and both blocks are released on exit"
        );
    }
}
