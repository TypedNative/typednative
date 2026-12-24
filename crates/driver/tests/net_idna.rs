mod network_profiles;

use std::process::Command;
use test_support::scratch::Scratch;

#[test]
fn internationalized_domains_use_strict_nontransitional_ascii() {
    let scratch = Scratch::new("tn_idna");
    let source = scratch.path().join("idna.tn");
    std::fs::write(&source, r#"import std.net;
import alloc.string as text;
function main(): i32 {
    let a = try std.net.DomainName.parse("Bücher。TEST.") else { return 1; };
    let b = try std.net.DomainName.parse("XN--BCHER-KVA.test.") else { return 2; };
    if (!a.as_ascii().equals(b.as_ascii())) { return 3; }
    let a = try std.net.DomainName.parse("faß.de") else { return 4; };
    let b = try std.net.DomainName.parse("xn--fa-hia.de") else { return 5; };
    if (!a.as_ascii().equals(b.as_ascii())) { return 6; }
    let nfc = try std.net.DomainName.parse("é.test") else { return 7; };
    let composed = try std.net.DomainName.parse("é.test") else { return 8; };
    if (!nfc.as_ascii().equals(composed.as_ascii())) { return 9; }
    match (std.net.DomainName.parse("bad_underscore.test")) { Err(.InvalidInput) => {}, _ => { return 10; } }
    match (std.net.DomainName.parse("xn--.test")) { Err(.InvalidInput) => {}, _ => { return 11; } }
    match (std.net.DomainName.parse("a..test")) { Err(.InvalidInput) => {}, _ => { return 12; } }
    match (std.net.DomainName.parse("a‍b.test")) { Err(.InvalidInput) => {}, _ => { return 13; } }
    match (std.net.DomainName.parse("aب.test")) { Err(.InvalidInput) => {}, _ => { return 14; } }
    match (std.net.DomainName.parse("a·b.test")) { Err(.InvalidInput) => {}, _ => { return 15; } }
    match (std.net.DomainName.parse("a\0.test")) { Err(.InvalidInput) => {}, _ => { return 16; } }
    return 19;
}
"#).unwrap();
    let tn = std::env::var_os("TN_TEST_TN").unwrap_or_else(|| env!("CARGO_BIN_EXE_tn").into());
    for no_gc in [false, true] {
        let exe = scratch
            .path()
            .join(if cfg!(windows) { "idna.exe" } else { "idna" });
        let mut build = Command::new(&tn);
        build.arg("build").arg(&source).arg("-o").arg(&exe);
        build.args(network_profiles::flags(no_gc, "-O0"));
        let built = build.output().unwrap();
        assert!(
            built.status.success(),
            "{}",
            String::from_utf8_lossy(&built.stderr)
        );
        let out = Command::new(exe).output().unwrap();
        assert_eq!(
            out.status.code(),
            Some(19),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
    }
}
