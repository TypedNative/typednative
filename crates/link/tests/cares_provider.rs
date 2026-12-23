use link::{cares_provider, Fragment, Target};
use std::path::Path;

fn copy_tree(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for entry in std::fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        if entry.file_type().unwrap().is_dir() {
            copy_tree(&entry.path(), &to.join(entry.file_name()));
        } else {
            std::fs::copy(entry.path(), to.join(entry.file_name())).unwrap();
        }
    }
}

#[test]
fn explicit_dns_fragment_links_the_pinned_offline_provider() {
    // This isolated test deliberately damages the writable provider cache.
    // Never let an inherited native package become its test subject.
    for name in ["TN_NATIVE_DIR", "TN_NATIVE_SHA256", "TN_NATIVE_RECORD"] {
        std::env::remove_var(name);
    }
    let scratch = test_support::scratch::Scratch::new("cares-provider");
    let saved_provider = std::env::var_os("TN_CARES_PROVIDER_DIR");
    let saved_cache = std::env::var_os("TN_RUNTIME_CACHE_DIR");
    let source = cares_provider::source_root().unwrap();
    let cache = scratch.path().join("cache");
    std::env::set_var("TN_RUNTIME_CACHE_DIR", &cache);
    std::env::set_var("TN_CARES_PROVIDER_DIR", scratch.path().join("absent"));
    let mut legacy = Target::new(String::new(), String::new(), String::new());
    for name in ["", "net"] {
        if !name.is_empty() {
            legacy.fragments.push(Fragment {
                name: name.into(),
                source: "int tn_legacy_probe;".into(),
                libs: vec![],
            });
        }
        link::build_llvm(
            "define i32 @main() { ret i32 0 }",
            "int tn_probe;",
            &scratch.path().join("legacy.exe"),
            &legacy,
            0,
            scratch.path(),
        )
        .unwrap();
        assert!(
            !cache.join("cares-provider").exists(),
            "legacy builds must not prepare c-ares"
        );
    }
    let mut target = Target::new(String::new(), String::new(), String::new());
    target.fragments.push(Fragment {
        name: "net_dns_cares".into(),
        source: r#"
#include <ares.h>
#include <string.h>
int tn_cares_probe(void) {
    ares_channel_t *channel = NULL;
    if (strcmp(ares_version(NULL), "1.34.9")) return 1;
    if (ares_library_init(ARES_LIB_INIT_ALL) != ARES_SUCCESS) return 2;
    if (ares_init_options(&channel, NULL, 0) != ARES_SUCCESS) return 3;
    ares_cancel(channel);
    ares_destroy(channel);
    ares_library_cleanup();
    return 0;
}
"#
        .into(),
        libs: vec![],
    });
    let exe = scratch.path().join("provider.exe");
    assert!(link::build_llvm(
        "define i32 @main() { ret i32 0 }",
        "int tn_probe;",
        &exe,
        &target,
        0,
        scratch.path()
    )
    .unwrap_err()
    .contains("c-ares provider"));
    std::env::set_var("TN_CARES_PROVIDER_DIR", &source);
    let key = cares_provider::fingerprint(&target, 0, false).unwrap();
    assert_ne!(key, cares_provider::fingerprint(&target, 2, false).unwrap());
    assert_ne!(key, cares_provider::fingerprint(&target, 0, true).unwrap());
    let mut flags = target.clone();
    flags.cpu = "x86-64-v2".into();
    assert_ne!(key, cares_provider::fingerprint(&flags, 0, false).unwrap());
    flags.triple = "aarch64-unknown-linux-gnu".into();
    assert!(cares_provider::fingerprint(&flags, 0, false)
        .unwrap_err()
        .contains("Unsupported"));

    link::build_llvm("declare i32 @tn_cares_probe()\ndefine i32 @main() { %r = call i32 @tn_cares_probe() ret i32 %r }", "int tn_probe;", &exe, &target, 0, scratch.path()).unwrap();
    assert!(std::process::Command::new(&exe).status().unwrap().success());
    let first = cares_provider::build(&cache, &target, 0, false).unwrap();
    assert!(first
        .compile_args
        .iter()
        .any(|arg| arg == "-DCARES_STATICLIB"));
    let archive = &first.archives[0];
    let stamp = std::fs::metadata(archive).unwrap().modified().unwrap();
    let bytes = std::fs::read(archive).unwrap();
    let second = cares_provider::build(&cache, &target, 0, false).unwrap();
    assert_eq!(first.archives, second.archives);
    assert_eq!(
        stamp,
        std::fs::metadata(archive).unwrap().modified().unwrap()
    );
    // Same-length corruption must not masquerade as a complete cache entry.
    let mut damaged = bytes.clone();
    damaged[0] ^= 1;
    std::fs::write(archive, damaged).unwrap();
    cares_provider::build(&cache, &target, 0, false).unwrap();
    // COFF members carry compiler timestamps; a repaired archive need not be byte-identical.
    assert!(std::fs::read(archive).unwrap().starts_with(b"!<arch>\n"));
    let repaired_stamp = std::fs::metadata(archive).unwrap().modified().unwrap();
    cares_provider::build(&cache, &target, 0, false).unwrap();
    assert_eq!(
        repaired_stamp,
        std::fs::metadata(archive).unwrap().modified().unwrap()
    );
    let header = archive.parent().unwrap().join("include/ares.h");
    std::fs::remove_file(&header).unwrap();
    cares_provider::build(&cache, &target, 0, false).unwrap();
    assert!(header.is_file());
    let repaired = scratch.path().join("repaired.exe");
    link::build_llvm("declare i32 @tn_cares_probe()\ndefine i32 @main() { %r = call i32 @tn_cares_probe() ret i32 %r }", "int tn_probe;", &repaired, &target, 0, scratch.path()).unwrap();
    assert!(std::process::Command::new(repaired)
        .status()
        .unwrap()
        .success());

    let mutated = scratch.path().join("mutated");
    copy_tree(&source, &mutated);
    std::env::set_var("TN_CARES_PROVIDER_DIR", &mutated);
    for rel in [
        "manifest.json",
        "ares_config-linux.h",
        "c-ares-1.34.9/src/lib/ares_cancel.c",
        "SHA256SUMS",
    ] {
        let file = mutated.join(rel);
        let bytes = std::fs::read(&file).unwrap();
        let mut damage = bytes.clone();
        damage[0] ^= 1;
        std::fs::write(&file, damage).unwrap();
        assert!(
            cares_provider::fingerprint(&target, 0, false)
                .unwrap_err()
                .contains("mismatch"),
            "{rel}"
        );
        std::fs::write(&file, bytes).unwrap();
    }
    let injected = mutated.join("c-ares-1.34.9/src/lib/ares_config.h");
    std::fs::write(&injected, "#define HAVE_CONFIG_H 1").unwrap();
    assert!(cares_provider::fingerprint(&target, 0, false)
        .unwrap_err()
        .contains("unlisted"));
    std::fs::remove_file(injected).unwrap();
    std::fs::remove_file(mutated.join("c-ares-1.34.9/include/ares.h")).unwrap();
    assert!(
        cares_provider::build(&cache, &target, 0, false).is_err(),
        "a cache hit must still validate source inputs"
    );
    match saved_provider {
        Some(value) => std::env::set_var("TN_CARES_PROVIDER_DIR", value),
        None => std::env::remove_var("TN_CARES_PROVIDER_DIR"),
    }
    match saved_cache {
        Some(value) => std::env::set_var("TN_RUNTIME_CACHE_DIR", value),
        None => std::env::remove_var("TN_RUNTIME_CACHE_DIR"),
    }
}
