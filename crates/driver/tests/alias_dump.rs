//! A23-04 (phase-23 §8, P23.8.u2): `--emit-alias` prints the alias analysis' effect
//! summaries in a sorted, stable form. The snapshot pins what the analysis infers —
//! per-owner `reads`/`modifies`/`escapes`/`fresh`/`storage`/`opaque` facts — so a change
//! there is reviewable on its own instead of only through a downstream verdict.

use std::path::PathBuf;
use std::process::Command;

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(|p| p.parent())
        .map(|p| p.to_path_buf())
        .expect("workspace root")
}

const SOURCE: &str = "\
struct Box2 {
    item: i32,
}

let counter: i32 = 0;

function bump(write b: Box2): i32 {
    b.item = b.item + 1;
    counter = counter + 1;
    return b.item;
}

function read_only(read b: Box2): i32 {
    return b.item;
}

function main(): void {
    let b = Box2(1);
    print(bump(b));
    print(read_only(b));
}
";

fn dump(name: &str) -> String {
    dump_source(name, SOURCE)
}

fn dump_source(name: &str, source: &str) -> String {
    let dir = repo_root()
        .join("target")
        .join("tn_tests")
        .join("alias_dump")
        .join(name);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("create tree");
    let path = dir.join("alias.tn");
    std::fs::write(&path, source).expect("write source");
    let out = Command::new(env!("CARGO_BIN_EXE_tn"))
        .arg("check")
        .arg("--emit-alias")
        .arg(&path)
        .output()
        .expect("launch tn");
    assert!(
        out.status.success(),
        "`--emit-alias` failed:\n{}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout)
        .replace("\r\n", "\n")
        .to_string()
}

#[test]
fn the_effect_summaries_are_a_stable_snapshot() {
    let text = dump("one");
    let again = dump("two");
    assert_eq!(text, again, "the effect-summary dump is not deterministic");

    // Prelude additions shift all user DefIds together. Keep the relative
    // declaration order and every byte of the rendered effects pinned.
    let bump: u32 = text
        .lines()
        .next()
        .and_then(|line| line.strip_prefix("fn bump #"))
        .and_then(|id| id.parse().ok())
        .expect("expected a numeric DefId for bump");
    let expected = format!(
        "\
fn bump #{bump}
  reads p0.item
  modifies p0.item
  storage read counter, write counter
fn main #{main}
  storage read counter, write counter
fn read_only #{read_only}
  reads p0.item
",
        main = bump + 2,
        read_only = bump + 1,
    );
    assert_eq!(text, expected, "the effect-summary dump changed");
}

/// Phase 47 H2b (limit 2a): a write through a `let write` view of a parameter, or through an
/// argument bound onto one of its fields, is an effect on that place of the parameter. It used
/// to be lost (`viaview` and `viainner` showed no `modifies`), so a caller never saw it.
#[test]
fn a_write_through_a_view_is_an_effect_on_the_parameter_place() {
    let source = "struct Inner {
    a: i32,
    b: i32,
}

struct W {
    p: Inner,
    q: Inner,
}

function direct(write w: W): void {
    w.p.a = 7;
}

function viaview(write w: W): void {
    let write v = w.p;
    v.a = 7;
}

function incb(write i: Inner): void {
    i.b = 1;
}

function viainner(write w: W): void {
    incb(w.p);
}

function main(): void {
    let w = W(Inner(0, 0), Inner(0, 0));
    direct(w);
    viaview(w);
    viainner(w);
}
";
    let text = dump_source("view", source);
    for line in ["fn direct #", "fn viaview #", "fn viainner #", "fn incb #"] {
        assert!(text.contains(line), "{text}");
    }
    let section = |name: &str| -> String {
        let start = text.find(&format!("fn {name} #")).expect("function");
        let rest = &text[start..];
        let end = rest[1..]
            .find(
                "
fn ",
            )
            .map_or(rest.len(), |at| at + 1);
        rest[..end].to_string()
    };
    assert!(section("direct").contains("modifies p0.p.a"), "{text}");
    assert!(section("viaview").contains("modifies p0.p.a"), "{text}");
    assert!(section("incb").contains("modifies p0.b"), "{text}");
    // The callee's path extends the path the argument already names.
    assert!(section("viainner").contains("modifies p0.p.b"), "{text}");
}

#[test]
fn a_whole_assignment_to_a_write_parameter_is_a_modification() {
    let text = dump_source(
        "scalar",
        "function incr(write n: i32): void { n = n + 1; }
function main(): void { let a = 0; incr(write a); print(a); }",
    );
    let start = text.find("fn incr #").expect("incr");
    let section = &text[start..];
    let end = section[1..]
        .find(
            "
fn ",
        )
        .map_or(section.len(), |at| at + 1);
    assert!(section[..end].contains("modifies p0"), "{text}");
}
