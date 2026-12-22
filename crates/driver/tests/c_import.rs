//! Phase 49C: integrated `import c "header.h" as name` end to end.
//!
//! `tn check` runs the restricted pre-discovery generation stage, translates
//! the header through the 49B frontend, and makes the generated namespace
//! visible to Phase 43 discovery as a `GeneratedSource(ProductId)` root. These
//! tests cover the success path, the transactional failure path, and the
//! malformed provider clause.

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

/// Runs `tn check [FLAGS]` on a root and returns `(success, stdout + stderr)`.
///
/// `tree` becomes the process working directory so the incremental session
/// snapshot (`target/tn_incr/session.json`) is per-test and cannot leak a
/// generated-root key into another test's `check`.
fn check(tree: &Path, root: &Path, flags: &[&str]) -> (bool, String) {
    let mut command = Command::new(env!("CARGO_BIN_EXE_tn"));
    command.current_dir(tree);
    // Isolate the incremental session + action cache under the test tree so a
    // recorded generated-root key cannot leak into another test's `check`
    // (`link::cache` otherwise anchors to the shared workspace `target/`).
    command.env("TN_INCR_DIR", tree.join(".tn-incr"));
    command.arg("check");
    command.arg("--target-triple=x86_64-unknown-linux-gnu");
    for flag in flags {
        command.arg(flag);
    }
    let output = command.arg(root).output().expect("launch tn");
    let combined = format!(
        "{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    (output.status.success(), combined)
}

const MANIFEST: &str = r#"{ "name": "app", "version": "0.1.0" }"#;

#[test]
fn integrated_c_import_is_visible_and_callable() {
    let dir = write_tree(
        "tn_cimport_ok",
        &[
            ("app/package.tn.json", MANIFEST),
            (
                "app/src/main.tn",
                "import c \"mathx.h\" as mathx;\n\
                 function main(): void { let x: i32 = mathx.add(1, 2); }\n",
            ),
            ("app/mathx.h", "int add(int a, int b);\n"),
        ],
    );
    let (ok, output) = check(
        &dir,
        &dir.join("app").join("src").join("main.tn"),
        &["--emit-namespace-roots"],
    );
    assert!(ok, "expected success\n{output}");
    assert!(
        output.contains("name=mathx provider=generated-source")
            && output.contains("validity=valid"),
        "the generated root must be visible\n{output}"
    );
}

/// Issue 2: a header outside the package root is importable through the
/// declared include-root capability, and its absence is E4923.
#[test]
fn c_include_root_reaches_a_header_outside_the_package() {
    let files: &[(&str, &str)] = &[
        ("app/package.tn.json", MANIFEST),
        (
            "app/src/main.tn",
            "import c \"external.h\" as ext;\n\
             function main(): void { let x: i32 = ext.ping(); }\n",
        ),
        ("headers/external.h", "int ping(void);\n"),
    ];
    let dir = write_tree("tn_cimport_include_root", files);
    let root = dir.join("app").join("src").join("main.tn");
    let include = format!("--c-include={}", dir.join("headers").display());
    let (ok, output) = check(&dir, &root, &[&include, "--emit-namespace-roots"]);
    assert!(ok, "expected the include root to resolve\n{output}");
    assert!(
        output.contains("name=ext provider=generated-source"),
        "{output}"
    );

    // Without the include root the header is not a declared input (E4923).
    let dir = write_tree("tn_cimport_include_missing", files);
    let root = dir.join("app").join("src").join("main.tn");
    let (ok, output) = check(&dir, &root, &[]);
    assert!(!ok, "expected failure without the include root\n{output}");
    assert!(output.contains("E4923"), "missing E4923\n{output}");
}

#[test]
fn failed_c_import_is_transactional() {
    // A union is rejected by strict 49B translation (E4916); no generated
    // namespace may become visible.
    let dir = write_tree(
        "tn_cimport_union",
        &[
            ("app/package.tn.json", MANIFEST),
            (
                "app/src/main.tn",
                "import c \"bad.h\" as bad;\nfunction main(): void { }\n",
            ),
            ("app/bad.h", "union U { int a; float b; };\n"),
        ],
    );
    let (ok, output) = check(
        &dir,
        &dir.join("app").join("src").join("main.tn"),
        &["--emit-namespace-roots"],
    );
    assert!(!ok, "expected failure\n{output}");
    assert!(output.contains("E4916"), "missing E4916\n{output}");
    assert!(
        !output.contains("name=bad provider=generated-source"),
        "no partial namespace may be visible\n{output}"
    );
}

#[test]
fn malformed_c_import_reports_e4923() {
    let dir = write_tree(
        "tn_cimport_malformed",
        &[
            ("app/package.tn.json", MANIFEST),
            (
                "app/src/main.tn",
                "import c \"mathx.h\";\nfunction main(): void { }\n",
            ),
            ("app/mathx.h", "int add(int a, int b);\n"),
        ],
    );
    let (ok, output) = check(&dir, &dir.join("app").join("src").join("main.tn"), &[]);
    assert!(!ok, "expected failure\n{output}");
    assert!(output.contains("E4923"), "missing E4923\n{output}");
}

/// Scope 4: a quoted include that escapes the package root and every declared
/// include root is an undeclared Layer C capability (**E4209**).
#[test]
fn c_import_escaping_include_reports_e4209() {
    let dir = write_tree(
        "tn_cimport_capability",
        &[
            ("app/package.tn.json", MANIFEST),
            (
                "app/src/main.tn",
                "import c \"include/escape.h\" as escape;\nfunction main(): void { }\n",
            ),
            (
                "app/include/escape.h",
                "#include \"../../secret.h\"\nint a(void);\n",
            ),
            ("secret.h", "int secret(void);\n"),
        ],
    );
    let (ok, output) = check(&dir, &dir.join("app").join("src").join("main.tn"), &[]);
    assert!(!ok, "expected failure\n{output}");
    assert!(output.contains("E4209"), "missing E4209\n{output}");
}

/// Scope 5: a generated root that claims a source root's name collides
/// deterministically (**E4429**), never order-dependently.
#[test]
fn generated_root_colliding_with_source_root_reports_e4429() {
    let dir = write_tree(
        "tn_cimport_collision",
        &[
            ("app/package.tn.json", MANIFEST),
            (
                "app/src/main.tn",
                "import c \"mathx.h\" as app;\nfunction main(): void { }\n",
            ),
            ("app/mathx.h", "int add(int a, int b);\n"),
        ],
    );
    let (ok, output) = check(&dir, &dir.join("app").join("src").join("main.tn"), &[]);
    assert!(!ok, "expected a collision\n{output}");
    assert!(output.contains("E4429"), "missing E4429\n{output}");
}

/// Scope 1: an `import c` in a **non-root** module is discovered, generated,
/// and made visible; the root only imports the ordinary module.
#[test]
fn c_import_in_a_non_root_module_is_visible_and_callable() {
    let dir = write_tree(
        "tn_cimport_multimodule",
        &[
            ("app/package.tn.json", MANIFEST),
            (
                "app/src/main.tn",
                "import util;\nfunction main(): void { let x: i32 = util.call(); }\n",
            ),
            (
                "app/src/util.tn",
                "import c \"mathx.h\" as mathx;\n\
                 export function call(): i32 { return mathx.add(1, 2); }\n",
            ),
            ("app/mathx.h", "int add(int a, int b);\n"),
        ],
    );
    let (ok, output) = check(
        &dir,
        &dir.join("app").join("src").join("main.tn"),
        &["--emit-namespace-roots"],
    );
    assert!(ok, "expected success\n{output}");
    assert!(
        output.contains("name=mathx provider=generated-source"),
        "the non-root `import c` must be visible\n{output}"
    );
}

/// Scope 1: the same header under the same alias in two modules generates
/// exactly once (no duplicate action/root, no E4429 self-collision).
#[test]
fn identical_c_imports_deduplicate_to_one_generation() {
    let dir = write_tree(
        "tn_cimport_multimodule_dedup",
        &[
            ("app/package.tn.json", MANIFEST),
            (
                "app/src/main.tn",
                "import a;\nimport b;\n\
                 function main(): void { let x: i32 = a.call() + b.call(); }\n",
            ),
            (
                "app/src/a.tn",
                "import c \"mathx.h\" as mathx;\n\
                 export function call(): i32 { return mathx.add(1, 2); }\n",
            ),
            (
                "app/src/b.tn",
                "import c \"mathx.h\" as mathx;\n\
                 export function call(): i32 { return mathx.add(3, 4); }\n",
            ),
            ("app/mathx.h", "int add(int a, int b);\n"),
        ],
    );
    let (ok, output) = check(
        &dir,
        &dir.join("app").join("src").join("main.tn"),
        &["--emit-namespace-roots"],
    );
    assert!(ok, "expected success\n{output}");
    assert_eq!(
        output
            .matches("name=mathx provider=generated-source")
            .count(),
        1,
        "the shared header/alias must generate exactly one root\n{output}"
    );
}

/// Scope 3 (minor): the Layer C cache survives a process and restores a
/// deleted generated module on a second `tn check` sharing `TN_INCR_DIR`.
#[test]
fn layer_c_cache_persists_and_restores_across_runs() {
    let dir = write_tree(
        "tn_cimport_cache_reuse",
        &[
            ("app/package.tn.json", MANIFEST),
            (
                "app/src/main.tn",
                "import c \"mathx.h\" as mathx;\n\
                 function main(): void { let x: i32 = mathx.add(1, 2); }\n",
            ),
            ("app/mathx.h", "int add(int a, int b);\n"),
        ],
    );
    let root = dir.join("app").join("src").join("main.tn");
    let (ok, output) = check(&dir, &root, &["--emit-namespace-roots"]);
    assert!(ok, "first run failed\n{output}");
    assert!(output.contains("name=mathx provider=generated-source"));

    let cache = dir.join(".tn-incr").join("actions").join("cimport");
    assert!(
        cache.is_dir() && std::fs::read_dir(&cache).unwrap().next().is_some(),
        "the Layer C cache entry must persist at {}",
        cache.display()
    );
    let generated = dir.join("app").join(".tn-generated");
    assert!(generated.is_dir(), "the generated module must be written");
    std::fs::remove_dir_all(&generated).unwrap();

    let (ok2, output2) = check(&dir, &root, &["--emit-namespace-roots"]);
    assert!(ok2, "second run failed\n{output2}");
    assert!(output2.contains("name=mathx provider=generated-source"));
    assert!(
        generated.is_dir(),
        "the second run must restore the generated module"
    );
}

/// Important 3: `--c-sysroot` is a declared header root, so a header under it
/// is importable (and permitted by the E4209 capability check).
#[test]
fn c_sysroot_is_a_declared_header_root() {
    let dir = write_tree(
        "tn_cimport_sysroot",
        &[
            ("app/package.tn.json", MANIFEST),
            (
                "app/src/main.tn",
                "import c \"api.h\" as api;\n\
                 function main(): void { let x: i32 = api.ping(); }\n",
            ),
            ("sysroot/api.h", "int ping(void);\n"),
        ],
    );
    let root = dir.join("app").join("src").join("main.tn");
    let sysroot = format!("--c-sysroot={}", dir.join("sysroot").display());
    let (ok, output) = check(&dir, &root, &[&sysroot, "--emit-namespace-roots"]);
    assert!(ok, "expected the sysroot header to resolve\n{output}");
    assert!(
        output.contains("name=api provider=generated-source"),
        "{output}"
    );
}

/// A package whose `build.tn` declares one C library with an include directory and an export
/// header, linked (or not) to the executable, and a TypedNative `main` that imports `header`.
fn linked_library_package(name: &str, link: bool, header: &str, extra: &[(&str, &str)]) -> PathBuf {
    let build = format!(
        "export function build(b: build.Context): void {{\n\
             let main = b.source(\"src/main.tn\");\n\
             let helpers = b.c.static_library(\"ffi_helpers\");\n\
             helpers.add_source_dir(\"c\");\n\
             helpers.add_include_dir(\"c/include\");\n\
             helpers.export_header(\"c/include/pick.h\");\n\
             let app = b.executable(\"app\", main);\n\
             {}\n\
         }}\n",
        if link {
            "app.link_c_static(helpers);"
        } else {
            ""
        }
    );
    let main = format!(
        "import c \"{header}\" as h;\n\
         function main(): void {{ let x: i32 = h.from_library(); }}\n"
    );
    let mut files: Vec<(&str, &str)> = vec![
        ("app/package.tn.json", MANIFEST),
        ("app/build.tn", &build),
        ("app/src/main.tn", &main),
        ("app/c/lib.c", "int from_library(void) { return 1; }\n"),
        ("app/c/include/pick.h", "int from_library(void);\n"),
    ];
    files.extend_from_slice(extra);
    write_tree(name, &files)
}

#[test]
fn a_header_only_a_linked_library_exports_is_found() {
    // Phase 49 §7.9 item 1(a): `pick.h` lives only in the include directory of a library the
    // importing target links, so neither the package root nor a `--c-include` reaches it.
    let dir = linked_library_package("tn_cimport_linked_found", true, "pick.h", &[]);
    let (ok, output) = check(&dir, &dir.join("app/src/main.tn"), &[]);
    assert!(
        ok,
        "the linked library's include directory must be searched\n{output}"
    );
}

#[test]
fn a_library_that_is_not_linked_offers_no_header() {
    let dir = linked_library_package("tn_cimport_unlinked", false, "pick.h", &[]);
    let (ok, output) = check(&dir, &dir.join("app/src/main.tn"), &[]);
    assert!(
        !ok,
        "an unlinked library must not offer its headers\n{output}"
    );
    assert!(output.contains("E4923"), "missing E4923\n{output}");
    assert!(
        output.contains("searched, in order") && output.contains("package root"),
        "the note must list the searched roots\n{output}"
    );
    assert!(
        !output.contains("library `ffi_helpers`"),
        "an unlinked library is not a searched root\n{output}"
    );
}

#[test]
fn the_not_found_note_names_the_linked_library() {
    // §7.9 item 2: the roots searched include the names of the linked libraries.
    let dir = linked_library_package("tn_cimport_note", true, "absent.h", &[]);
    let (ok, output) = check(&dir, &dir.join("app/src/main.tn"), &[]);
    assert!(!ok, "{output}");
    assert!(output.contains("E4923"), "missing E4923\n{output}");
    assert!(
        output.contains("library `ffi_helpers`"),
        "the note must name the linked library\n{output}"
    );
}

#[test]
fn a_linked_library_header_wins_over_an_include_root_and_the_package_root() {
    // §7.9 item 1: library roots first, then `--c-include`, then the package root. All three
    // hold a `pick.h`; only the library's declares `from_library`, so the call type-checks only
    // when the library's header was the one translated.
    let dir = linked_library_package(
        "tn_cimport_order",
        true,
        "pick.h",
        &[
            ("app/pick.h", "int from_package(void);\n"),
            ("inc/pick.h", "int from_include(void);\n"),
        ],
    );
    let include = dir.join("inc");
    let (ok, output) = check(
        &dir,
        &dir.join("app/src/main.tn"),
        &["--c-include", include.to_str().expect("utf-8 path")],
    );
    assert!(ok, "the linked library's header must come first\n{output}");
}

#[test]
fn an_include_root_still_beats_the_package_root() {
    // Without a linked library, `--c-include` is searched before the package root (§7.9 item 1
    // (b) before (c)).
    let dir = write_tree(
        "tn_cimport_include_before_package",
        &[
            ("app/package.tn.json", MANIFEST),
            (
                "app/src/main.tn",
                "import c \"pick.h\" as h;\n\
                 function main(): void { let x: i32 = h.from_include(); }\n",
            ),
            ("app/pick.h", "int from_package(void);\n"),
            ("inc/pick.h", "int from_include(void);\n"),
        ],
    );
    let include = dir.join("inc");
    let (ok, output) = check(
        &dir,
        &dir.join("app/src/main.tn"),
        &["--c-include", include.to_str().expect("utf-8 path")],
    );
    assert!(
        ok,
        "the include root must come before the package root\n{output}"
    );
}

#[test]
fn an_unresolved_import_names_the_declared_library_that_exports_its_header() {
    // §7.9 item 3: `pick.h` is found through the package root, the library that exports a header
    // of that name is declared but not linked, and the link fails with E4904 naming it.
    if Command::new("clang")
        .arg("--version")
        .output()
        .map(|o| !o.status.success())
        .unwrap_or(true)
    {
        eprintln!("skipped: clang is required");
        return;
    }
    let dir = linked_library_package(
        "tn_cimport_unlinked_exporter",
        false,
        "pick.h",
        &[("app/pick.h", "int from_library(void);\n")],
    );
    let output = Command::new(env!("CARGO_BIN_EXE_tn"))
        .current_dir(&dir)
        .env("TN_INCR_DIR", dir.join(".tn-incr"))
        .arg("build")
        .arg(dir.join("app/src/main.tn"))
        .output()
        .expect("launch tn");
    let text = format!(
        "{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(!output.status.success(), "the link must fail\n{text}");
    assert!(text.contains("E4904"), "missing E4904\n{text}");
    assert!(
        text.contains("exported by the declared library `ffi_helpers`")
            && text.contains("does not link"),
        "the note must name the library\n{text}"
    );
}
