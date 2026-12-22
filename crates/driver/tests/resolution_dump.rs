//! A02-08: `--emit-resolution` prints the resolved module/definition map in a stable,
//! sorted form. These are snapshots: the resolution map is what every later stage
//! stands on, so a change in what a name resolves to (an id, a kind, a module, an
//! import target) is reviewable here instead of only through downstream effects.

use std::path::{Path, PathBuf};
use std::process::Command;

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(|p| p.parent())
        .map(|p| p.to_path_buf())
        .expect("workspace root")
}

/// Writes `files` under a scratch directory and returns it.
fn tree(name: &str, files: &[(&str, &str)]) -> PathBuf {
    let root = repo_root()
        .join("target")
        .join("tn_tests")
        .join("resolution_dump")
        .join(name);
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).expect("create tree");
    for (relative, text) in files {
        std::fs::write(root.join(relative), text).expect("write file");
    }
    root
}

/// Runs `tn check --emit-resolution` on `entry` from inside `dir` and returns the text
/// with path separators and `./` prefixes normalized, so the snapshot is identical on
/// every platform.
fn dump(dir: &Path, entry: &str) -> String {
    let out = Command::new(env!("CARGO_BIN_EXE_tn"))
        .current_dir(dir)
        .arg("check")
        .arg("--emit-resolution")
        .arg(entry)
        .output()
        .expect("launch tn");
    assert!(
        out.status.success(),
        "`--emit-resolution` failed:\n{}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout)
        .replace('\\', "/")
        .replace("./", "")
}

#[test]
fn the_resolution_map_is_a_stable_snapshot() {
    let dir = tree(
        "two_modules",
        &[
            (
                "lib.tn",
                "export struct Point {\n    x: i32,\n}\n\nexport function origin(): Point {\n    return \
                 Point(0);\n}\n",
            ),
            (
                "main.tn",
                "import lib.Point;\nimport lib.origin;\n\nfunction main(): void {\n    let p = origin();\n    \
                 print(p.x);\n}\n",
            ),
        ],
    );
    let text = dump(&dir, "main.tn");
    let expected = "\
module lib (lib.tn)
  export Point = struct #123
  export origin = fn #125

module main (main.tn)
  import Point = lib.Point
  import origin = lib.origin

defs 135
  builtin-fn 70
  builtin-type 47
  builtin-variant 4
  extension 1
  field 1
  fn 2
  generic-param 3
  local 3
  method 1
  param 2
  struct 1
exported 2
";
    assert_eq!(text, expected, "the two-module resolution map changed");
}

#[test]
fn a_single_file_resolution_map_lists_its_exports() {
    let dir = tree(
        "one_module",
        &[(
            "one.tn",
            "export struct Pair {\n    a: i32,\n}\n\nexport function make(a: i32): Pair {\n    return \
             Pair(a);\n}\n\nfunction main(): void {\n    print(make(1).a);\n}\n",
        )],
    );
    let text = dump(&dir, "one.tn");
    let expected = "\
module one (one.tn)
  export Pair = struct #122
  export make = fn #124

defs 135
  builtin-fn 70
  builtin-type 47
  builtin-variant 4
  extension 1
  field 1
  fn 2
  generic-param 3
  local 2
  method 1
  param 3
  struct 1
exported 2
";
    assert_eq!(text, expected, "the single-file resolution map changed");
}
