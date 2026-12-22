//! Phase 53 I4a (sections 2.16, 2.17): the descriptor, the canonical signature
//! text, the fingerprint, `--emit-abi` and `tn abi dump|diff`.

use std::process::{Command, Output};

const SOURCE: &str = include_str!("public_abi_host/lib.tn");

fn scratch(tag: &str) -> test_support::scratch::Scratch {
    test_support::scratch::Scratch::new(&format!("tn_abi_manifest_{tag}"))
}

fn tn(args: &[&std::ffi::OsStr]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_tn"))
        .args(args)
        .output()
        .expect("run tn")
}

fn text(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).to_string()
}

#[test]
fn emit_abi_prints_a_manifest_whose_fingerprint_matches_its_text() {
    let dir = scratch("emit");
    let src = dir.join("lib.tn");
    std::fs::write(&src, SOURCE).unwrap();
    let out = tn(&["check".as_ref(), "--emit-abi".as_ref(), src.as_os_str()]);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let manifest = text(&out);
    assert!(manifest.starts_with("abi-manifest 1\ndescriptor 1\nfamily demo.logic\nmajor 1\n"));
    let parsed = ty::public_manifest::parse_manifest(&manifest).expect("a valid manifest");
    assert_eq!(
        parsed.fingerprint,
        ty::public_manifest::fingerprint(&parsed.text)
    );
    assert!(parsed
        .text
        .contains("fn both(read bool, read bool) -> bool\n"));
    assert!(parsed
        .text
        .contains("enum Mode: i32 { Off = 0, On = 5, Auto = 7 }\n"));
    assert!(parsed.text.contains("record Pair { a: i32, b: i64 }\n"));
    assert!(parsed
        .text
        .contains("fn apply(read extern(public) function(read i32) -> i32, read i32) -> i32\n"));
    // The text is deterministic and carries no path or id.
    let again = text(&tn(&[
        "check".as_ref(),
        "--emit-abi".as_ref(),
        src.as_os_str(),
    ]));
    assert_eq!(manifest, again);
    assert!(!manifest.contains("lib.tn") && !manifest.contains(dir.to_str().unwrap()));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_ir_exports_the_one_descriptor_symbol() {
    let dir = scratch("ir");
    let src = dir.join("lib.tn");
    std::fs::write(&src, SOURCE).unwrap();
    let out = tn(&["check".as_ref(), "--emit-llvm".as_ref(), src.as_os_str()]);
    assert!(out.status.success());
    let ir = text(&out);
    assert_eq!(ir.matches("@tn_public_descriptor_v1 = constant").count(), 1);
    // A program with no public function has no descriptor.
    let plain = dir.join("plain.tn");
    std::fs::write(&plain, "function main() { print(1); }\n").unwrap();
    let out = tn(&["check".as_ref(), "--emit-llvm".as_ref(), plain.as_os_str()]);
    assert!(!text(&out).contains("tn_public_descriptor_v1"));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn diff_tells_identical_major_changed_and_breaking_apart() {
    let dir = scratch("diff");
    let old = dir.join("old.tn");
    std::fs::write(&old, SOURCE).unwrap();
    let same = dir.join("same.tn");
    std::fs::write(&same, SOURCE).unwrap();
    let major = dir.join("major.tn");
    std::fs::write(&major, SOURCE.replace("major = 1", "major = 2")).unwrap();

    let identical = tn(&[
        "abi".as_ref(),
        "diff".as_ref(),
        old.as_os_str(),
        same.as_os_str(),
    ]);
    assert_eq!(identical.status.code(), Some(0));
    assert_eq!(text(&identical).trim(), "identical");

    let changed = tn(&[
        "abi".as_ref(),
        "diff".as_ref(),
        old.as_os_str(),
        major.as_os_str(),
    ]);
    assert_eq!(changed.status.code(), Some(0));
    assert_eq!(text(&changed).trim(), "major-changed");

    // A manifest file with one member removed is breaking.
    let dumped = text(&tn(&["abi".as_ref(), "dump".as_ref(), old.as_os_str()]));
    let parsed = ty::public_manifest::parse_manifest(&dumped).expect("dump is a manifest");
    let trimmed: String = parsed
        .text
        .lines()
        .filter(|l| !l.starts_with("fn add_one("))
        .map(|l| format!("{l}\n"))
        .collect();
    let new_manifest = format!(
        "abi-manifest 1\ndescriptor 1\nfamily {}\nmajor {}\ntarget {}\nfingerprint {:016x}\n---\n{trimmed}",
        parsed.family,
        parsed.major,
        parsed.target,
        ty::public_manifest::fingerprint(&trimmed)
    );
    let old_file = dir.join("old.tnabi");
    std::fs::write(&old_file, &dumped).unwrap();
    let new_file = dir.join("new.tnabi");
    std::fs::write(&new_file, new_manifest).unwrap();
    let breaking = tn(&[
        "abi".as_ref(),
        "diff".as_ref(),
        old_file.as_os_str(),
        new_file.as_os_str(),
    ]);
    assert_eq!(breaking.status.code(), Some(1));
    let report = text(&breaking);
    assert!(report.starts_with("breaking\n"), "{report}");
    assert!(report.contains("- fn add_one(read i32) -> i32"), "{report}");

    // A tampered manifest is not accepted.
    let tampered = dir.join("tampered.tnabi");
    std::fs::write(
        &tampered,
        dumped.replace("fn add(read i32", "fn add(read i64"),
    )
    .unwrap();
    let bad = tn(&["abi".as_ref(), "dump".as_ref(), tampered.as_os_str()]);
    assert_eq!(bad.status.code(), Some(2));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_built_library_carries_the_descriptor_the_manifest_describes() {
    let clang = Command::new("clang")
        .arg("--version")
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false);
    if !clang {
        eprintln!("skipped: clang is required");
        return;
    }
    let dir = scratch("built");
    let src = dir.join("lib.tn");
    std::fs::write(&src, SOURCE).unwrap();
    let exe = dir.join("lib.exe");
    let built = tn(&[
        "build".as_ref(),
        "--emit-abi".as_ref(),
        src.as_os_str(),
        "-o".as_ref(),
        exe.as_os_str(),
    ]);
    assert!(
        built.status.success(),
        "{}",
        String::from_utf8_lossy(&built.stderr)
    );
    // `build --emit-abi` writes the manifest beside the product (section 2.17).
    let beside = std::fs::read_to_string(dir.join("lib.tnabi")).expect("<product>.tnabi");
    assert_eq!(beside, text(&built));
    let dumped = tn(&["abi".as_ref(), "dump".as_ref(), exe.as_os_str()]);
    assert!(
        dumped.status.success(),
        "{}",
        String::from_utf8_lossy(&dumped.stderr)
    );
    assert_eq!(
        text(&dumped),
        beside,
        "the embedded descriptor is the manifest"
    );
    let _ = std::fs::remove_dir_all(&dir);
}
