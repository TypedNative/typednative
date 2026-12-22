//! Phase 43 module/import diagnostics: multi-file trees checked via `tn check`.

use std::path::{Path, PathBuf};
use std::process::Command;

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join("..")
}

fn write_tree(name: &str, files: &[(&str, &str)]) -> PathBuf {
    let root = repo_root().join("target").join("tn_tests").join(name);
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).expect("create tree");
    for (relative, text) in files {
        let path = root.join(relative);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).expect("create tree dir");
        }
        std::fs::write(&path, text).expect("write tree file");
    }
    root
}

/// Runs `tn check` on `root` and returns `(success, stdout + stderr)`.
fn check_tree(name: &str, files: &[(&str, &str)]) -> (bool, String) {
    let dir = write_tree(name, files);
    let root = dir.join("main.tn");
    let output = Command::new(env!("CARGO_BIN_EXE_tn"))
        .arg("check")
        .arg(&root)
        .output()
        .expect("launch tn");
    let combined = format!(
        "{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    (output.status.success(), combined)
}

/// A43-02: a bare filename (`tn check main.tn` from the file's directory) has
/// an empty parent path; its imports must still resolve against `.`.
#[test]
fn bare_filename_resolves_imports_from_its_directory() {
    let dir = write_tree(
        "tn_bare_filename",
        &[
            ("a.tn", "export function a(): i32 { return 7; }\n"),
            (
                "main.tn",
                "import a;\nfunction main(): void { print(a.a()); }\n",
            ),
        ],
    );
    let output = Command::new(env!("CARGO_BIN_EXE_tn"))
        .current_dir(&dir)
        .arg("check")
        .arg("main.tn")
        .output()
        .expect("launch tn");
    let combined = format!(
        "{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(output.status.success(), "expected success\n{combined}");
    assert!(!combined.contains("E4301"), "{combined}");
}

/// Runs `tn run` on `main.tn` **inside** its tree and returns `(success, stdout + stderr)`.
///
/// The CWD matters: `tn run` publishes `<input-stem>.exe` relative to the current
/// directory, so running every tree from one directory would make them share one
/// `main.exe` (see the `link` review's published-output finding).
fn run_tree(name: &str, files: &[(&str, &str)]) -> (bool, String) {
    let dir = write_tree(name, files);
    let output = Command::new(env!("CARGO_BIN_EXE_tn"))
        .current_dir(&dir)
        .arg("run")
        .arg("main.tn")
        .output()
        .expect("launch tn");
    let combined = format!(
        "{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    (output.status.success(), combined)
}

/// A48-05 (phase-48 §5.9/§6.2): an extension call inside a module's body resolves
/// in the environment of that module, so a caller's imports never add candidates.
///
/// `lib.measured` calls `p.tag()` where `lib`'s `PointMath` is the only active
/// pack; `main` additionally imports `other.OtherMath`, whose `tag` on the same
/// receiver returns 2. Definition-site resolution keeps `lib`'s answer (1) for
/// both callers - if the caller's imports were consulted, the two extensions
/// would be an E4803 ambiguity, or the other pack's value.
#[test]
fn generic_extension_call_resolves_at_the_definition_site() {
    let lib = "\
export struct Point { x: i32 }

export extension PointMath for Point {
    function tag(read self): i32 { return 1; }
}

export function measured(read p: Point): i32 { return p.tag(); }
";
    let other = "\
import lib.Point;

export extension OtherMath for Point {
    function tag(read self): i32 { return 2; }
}
";
    let quiet_caller = "\
import lib;

function main(): void {
    let p = lib.Point(0);
    print(lib.measured(p));
}
";
    let noisy_caller = "\
import lib;
import other.OtherMath;

function main(): void {
    let p = lib.Point(0);
    print(lib.measured(p));
}
";
    let (ok, output) = run_tree(
        "tn_def_site_quiet",
        &[
            ("lib.tn", lib),
            ("other.tn", other),
            ("main.tn", quiet_caller),
        ],
    );
    assert!(ok, "the quiet caller must build\n{output}");
    assert_eq!(output.trim(), "1", "{output}");

    let (ok, output) = run_tree(
        "tn_def_site_noisy",
        &[
            ("lib.tn", lib),
            ("other.tn", other),
            ("main.tn", noisy_caller),
        ],
    );
    assert!(
        ok,
        "importing another pack must not make the generic call ambiguous\n{output}"
    );
    assert_eq!(
        output.trim(),
        "1",
        "the caller's imports must not change the chosen extension\n{output}"
    );
    assert!(!output.contains("E4803"), "{output}");

    // Contrast: with *both* packs imported, a caller-side receiver-dot call is
    // the E4803 ambiguity - so the test above is not vacuous, the imports really
    // are active at the caller.
    let direct_caller = "\
import lib;
import lib.PointMath;
import other.OtherMath;

function main(): void {
    let p = lib.Point(0);
    print(p.tag());
}
";
    let (ok, output) = run_tree(
        "tn_def_site_direct",
        &[
            ("lib.tn", lib),
            ("other.tn", other),
            ("main.tn", direct_caller),
        ],
    );
    assert!(
        !ok,
        "both packs are active at the caller's own call\n{output}"
    );
    assert!(output.contains("E4805"), "{output}");
}
#[test]
fn item_not_exported_reports_e4305() {
    let (ok, output) = check_tree(
        "tn_e4305",
        &[
            (
                "geometry/point.tn",
                "export struct Point { x: i32 }\nfunction hidden(): i32 { return 9; }\n",
            ),
            (
                "main.tn",
                "import geometry.point.hidden;\n\
                 function main(): void { print(hidden()); }\n",
            ),
        ],
    );
    assert!(!ok, "expected failure\n{output}");
    assert!(output.contains("E4305"), "missing E4305\n{output}");
}

#[test]
fn conflicting_import_binding_reports_e4304() {
    let (ok, output) = check_tree(
        "tn_e4304",
        &[
            ("a.tn", "export function f(): i32 { return 1; }\n"),
            ("b.tn", "export function g(): i32 { return 2; }\n"),
            (
                "main.tn",
                "import a.C;\nimport b.C;\nfunction main(): void { }\n",
            ),
        ],
    );
    assert!(!ok, "expected failure\n{output}");
    assert!(output.contains("E4304"), "missing E4304\n{output}");
}

#[test]
fn colliding_aliases_report_e4309() {
    let (ok, output) = check_tree(
        "tn_e4309",
        &[
            ("a.tn", "export function f(): i32 { return 1; }\n"),
            ("b.tn", "export function g(): i32 { return 2; }\n"),
            (
                "main.tn",
                "import a.f as util;\nimport b.g as util;\nfunction main(): void { }\n",
            ),
        ],
    );
    assert!(!ok, "expected failure\n{output}");
    assert!(output.contains("E4309"), "missing E4309\n{output}");
}

#[test]
fn import_visibility_is_non_transitive() {
    // `main` imports `b`; `b` imports `c`. `main` must not see `c`'s names
    // bare (it must import them itself); a fully-qualified `c.work()` is
    // allowed because it names the module directly (Phase 43 §51).
    let (ok, output) = check_tree(
        "tn_nontransitive",
        &[
            ("c.tn", "export function work(): i32 { return 5; }\n"),
            (
                "b.tn",
                "import c;\nexport function call(): i32 { return c.work(); }\n",
            ),
            (
                "main.tn",
                "import b;\nfunction main(): void { print(b.call()); print(work()); }\n",
            ),
        ],
    );
    assert!(!ok, "expected failure\n{output}");
    assert!(output.contains("E0201"), "missing E0201\n{output}");
}

#[test]
fn fully_qualified_path_resolves_without_import() {
    // `main` never imports `engine.world`; the fully-qualified paths name the
    // module directly, and discovery loads it from those references.
    let (ok, output) = check_tree(
        "tn_fully_qualified",
        &[
            (
                "engine/world.tn",
                "export struct World { id: i32 }\n\
                 export function spawn(id: i32): World { return World(id); }\n",
            ),
            (
                "main.tn",
                "function main(): void {\n\
                     let w: engine.world.World = engine.world.spawn(3);\n\
                     print(w.id);\n\
                 }\n",
            ),
        ],
    );
    assert!(ok, "expected success\n{output}");
}

#[test]
fn extension_method_without_direct_import_reports_e4806() {
    // `main` names the type through a fully-qualified path but never imports
    // the named exported extension, so its methods are not active in `main`
    // (Phase 48 §5.6; the Phase 43 containing-module rule is superseded).
    let (ok, output) = check_tree(
        "tn_e4806_extension",
        &[
            (
                "owner.tn",
                "export struct User { id: i32 }\n\
                 export extension UserDebug for User {\n\
                     function debug(read self): i32 { return self.id + 1; }\n\
                 }\n",
            ),
            (
                "main.tn",
                "function main(): void {\n\
                     let u: owner.User = owner.User(1);\n\
                     print(u.debug());\n\
                 }\n",
            ),
        ],
    );
    assert!(!ok, "expected failure\n{output}");
    assert!(output.contains("E4806"), "missing E4806\n{output}");
}

#[test]
fn containing_module_import_does_not_activate_a_foreign_extension() {
    // Phase 48 rev 15 (S20): importing the module that declares the *type* does
    // not activate a pack declared by another module. The pack is visible here
    // (its module is imported), but not active, so the call is E4806.
    let (ok, output) = check_tree(
        "tn_e4806_containing_only_foreign",
        &[
            ("owner.tn", "export struct User { id: i32 }\n"),
            (
                "pack.tn",
                "import owner.User;\n\
                 export extension UserDebug for User {\n\
                     function debug(read self): i32 { return self.id + 1; }\n\
                 }\n",
            ),
            (
                "main.tn",
                "import owner;\n\
                 import owner.User;\n\
                 import pack;\n\
                 function main(): void {\n\
                     let u = User(1);\n\
                     print(u.debug());\n\
                 }\n",
            ),
        ],
    );
    assert!(!ok, "expected failure\n{output}");
    assert!(output.contains("E4806"), "missing E4806\n{output}");
}

#[test]
fn importing_the_types_module_activates_its_own_pack() {
    // Phase 48 rev 15 (S20): `User` and `UserDebug` are declared by the same
    // module, so importing that module activates the pack - the type's own
    // methods need no separate import.
    let (ok, output) = check_tree(
        "tn_s20_same_module_pack",
        &[
            (
                "owner.tn",
                "export struct User { id: i32 }\n\
                 export extension UserDebug for User {\n\
                     function debug(read self): i32 { return self.id + 1; }\n\
                 }\n",
            ),
            (
                "main.tn",
                "import owner;\n\
                 function main(): void {\n\
                     let u: owner.User = owner.User(1);\n\
                     print(u.debug());\n\
                 }\n",
            ),
        ],
    );
    assert!(ok, "expected success\n{output}");
}

#[test]
fn extension_method_with_explicit_import_succeeds() {
    let (ok, output) = check_tree(
        "tn_e4806_extension_ok",
        &[
            (
                "owner.tn",
                "export struct User { id: i32 }\n\
                 export extension UserDebug for User {\n\
                     function debug(read self): i32 { return self.id + 1; }\n\
                 }\n",
            ),
            (
                "main.tn",
                "import owner;\n\
                 import owner.UserDebug;\n\
                 function main(): void {\n\
                     let u: owner.User = owner.User(1);\n\
                     print(u.debug());\n\
                 }\n",
            ),
        ],
    );
    assert!(ok, "expected success\n{output}");
}

#[test]
fn extension_activation_is_non_transitive() {
    // `main` imports `mid`; `mid` explicitly imports `owner`'s extension and
    // may use it. `main` does not gain it transitively (Phase 48 §5.6).
    let (ok, output) = check_tree(
        "tn_extension_nontransitive",
        &[
            (
                "owner.tn",
                "export struct User { id: i32 }\n\
                 export extension UserDebug for User {\n\
                     function debug(read self): i32 { return self.id + 1; }\n\
                 }\n",
            ),
            (
                "mid.tn",
                "import owner;\n\
                 import owner.UserDebug;\n\
                 export function call(read u: owner.User): i32 { return u.debug(); }\n",
            ),
            (
                "main.tn",
                "import mid;\n\
                 function main(): void {\n\
                     let u: owner.User = owner.User(1);\n\
                     print(mid.call(u));\n\
                     print(u.debug());\n\
                 }\n",
            ),
        ],
    );
    assert!(!ok, "expected failure\n{output}");
    assert!(output.contains("E4806"), "missing E4806\n{output}");
}

#[test]
fn top_level_statement_reports_e4314() {
    let (ok, output) = check_tree(
        "tn_e4314",
        &[("main.tn", "function init(): void { }\ninit();\n")],
    );
    assert!(!ok, "expected failure\n{output}");
    assert!(output.contains("E4314"), "missing E4314\n{output}");
}

#[test]
fn top_level_let_is_a_global_not_e4314() {
    let (ok, output) = check_tree(
        "tn_global_not_e4314",
        &[(
            "main.tn",
            "let counter: i32 = 0;\n\
             function main(): void { counter = counter + 1; print(counter); }\n",
        )],
    );
    assert!(ok, "expected success\n{output}");
    assert!(!output.contains("E4314"), "unexpected E4314\n{output}");
}

#[test]
fn top_level_let_runtime_init_reports_e4502() {
    let (ok, output) = check_tree(
        "tn_global_e4502",
        &[(
            "main.tn",
            "function init(): i32 { return 1; }\n\
             let g: i32 = init();\n\
             function main(): void {}\n",
        )],
    );
    assert!(!ok, "expected failure\n{output}");
    assert!(output.contains("E4502"), "missing E4502\n{output}");
    assert!(!output.contains("E4314"), "unexpected E4314\n{output}");
}

#[test]
fn exported_api_leak_reports_e4307() {
    let (ok, output) = check_tree(
        "tn_e4307",
        &[
            ("helper.tn", "export function ok(): i32 { return 1; }\n"),
            (
                "main.tn",
                "import helper;\n\
                 struct Hidden { v: i32 }\n\
                 export function make(): Hidden { return Hidden(1); }\n",
            ),
        ],
    );
    assert!(!ok, "expected failure\n{output}");
    assert!(output.contains("E4307"), "missing E4307\n{output}");
}

#[test]
fn exported_api_leak_reports_e4307_single_file() {
    // The degenerate single-module path validates its exported API too.
    let (ok, output) = check_tree(
        "tn_e4307_single",
        &[(
            "main.tn",
            "struct Hidden { v: i32 }\n\
             export function make(): Hidden { return Hidden(1); }\n",
        )],
    );
    assert!(!ok, "expected failure\n{output}");
    assert!(output.contains("E4307"), "missing E4307\n{output}");
}

#[test]
fn exported_predicate_leak_reports_e4307_single_file() {
    let (ok, output) = check_tree(
        "tn_e4307_predicate",
        &[(
            "main.tn",
            "type predicate Internal<T> = T.Copyable;\n\
             export function store<T>(value: T) where Internal<T> {\n\
                 let keep = value;\n\
             }\n",
        )],
    );
    assert!(!ok, "expected failure\n{output}");
    assert!(output.contains("E4307"), "missing E4307\n{output}");
}

#[test]
fn exported_overload_member_leak_reports_e4307() {
    let (ok, output) = check_tree(
        "tn_e4307_overload",
        &[(
            "main.tn",
            "function choose_i32(value: i32): i32 { return value; }\n\
             export function choose = overload { choose_i32 };\n",
        )],
    );
    assert!(!ok, "expected failure\n{output}");
    assert!(output.contains("E4307"), "missing E4307\n{output}");
}

/// A22-07 (Phase 22 §5.6): the entry point is the first `main` in emission
/// order, which is the root module's. A `main` that another module declares is
/// an ordinary declaration - a generic one included - and must not be rejected;
/// only the root's generic `main` is E2206.
#[test]
fn a_generic_main_outside_the_entry_module_is_accepted() {
    let (ok, output) = check_tree(
        "tn_generic_main_helper",
        &[
            (
                "helper.tn",
                "function main<T>(): void { print(0); }\n\
                 export function helper(): i32 { return 3; }\n",
            ),
            (
                "main.tn",
                "import helper.helper;\n\
                 function main(): void { print(helper()); }\n",
            ),
        ],
    );
    assert!(
        ok,
        "a generic `main` declared by a non-root module is not the entry point\n{output}"
    );
}
