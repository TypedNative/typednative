use link::{tls_provider, Target};

#[test]
fn provider_build_cache_and_tls_link_activation_are_isolated_from_tcp() {
    let scratch = test_support::scratch::Scratch::new("tls-provider");
    let old = std::env::var_os("TN_RUNTIME_CACHE_DIR");
    std::env::set_var("TN_RUNTIME_CACHE_DIR", scratch.path());
    let mut target = Target::new(String::new(), String::new(), String::new());
    target.fragments.push(link::Fragment {
        name: "net".into(),
        source: "int tn_tcp_probe(void) { return 7; }".into(),
        libs: vec![],
    });
    link::build_llvm(
        "define i32 @main() { ret i32 0 }",
        "int tn_probe;",
        &scratch.path().join("tcp.exe"),
        &target,
        0,
        scratch.path(),
    )
    .unwrap();
    assert!(!scratch.path().join("tls-provider").exists());
    let first = tls_provider::build(scratch.path(), &target, 0, false).unwrap();
    let written = std::fs::metadata(&first.archives[0])
        .unwrap()
        .modified()
        .unwrap();
    let second = tls_provider::build(scratch.path(), &target, 0, false).unwrap();
    assert_eq!(first.archives, second.archives);
    assert_eq!(
        written,
        std::fs::metadata(&second.archives[0])
            .unwrap()
            .modified()
            .unwrap()
    );
    let other = tls_provider::fingerprint(&target, 2, false).unwrap();
    assert_ne!(tls_provider::fingerprint(&target, 0, false).unwrap(), other);
    assert_ne!(
        tls_provider::fingerprint(&target, 0, false).unwrap(),
        tls_provider::fingerprint(&target, 0, true).unwrap()
    );
    let mut changed = target.clone();
    changed.cpu = "x86-64-v2".into();
    assert_ne!(
        tls_provider::fingerprint(&target, 0, false).unwrap(),
        tls_provider::fingerprint(&changed, 0, false).unwrap()
    );
    let src = scratch.path().join("probe.c");
    std::fs::write(
        &src,
        r#"
#include <openssl/ssl.h>
#include <openssl/rand.h>
#if OPENSSL_VERSION_MAJOR != 3 || OPENSSL_VERSION_MINOR != 5 || OPENSSL_VERSION_PATCH != 9
#error Wrong production provider version
#endif
#if !defined(OPENSSL_NO_TLS1_2) || !defined(OPENSSL_NO_DTLS) || !defined(OPENSSL_NO_AUTOLOAD_CONFIG)
#error Excluded protocol or ambient config loading is enabled
#endif
int main(void) {
    SSL_CTX *ctx = SSL_CTX_new(TLS_method());
    if (!ctx) return 1;
    if (!SSL_CTX_set_min_proto_version(ctx, TLS1_3_VERSION) ||
        !SSL_CTX_set_max_proto_version(ctx, TLS1_3_VERSION) ||
        !SSL_CTX_set_ciphersuites(ctx, "TLS_AES_128_GCM_SHA256")) return 2;
    SSL_CTX_set_max_cert_list(ctx, 1048576);
    if (SSL_CTX_get_max_cert_list(ctx) != 1048576) return 3;
    X509_VERIFY_PARAM *param = SSL_CTX_get0_param(ctx);
    X509_VERIFY_PARAM_set_time(param, 1577836800);
    if (X509_VERIFY_PARAM_get_time(param) != 1577836800) return 4;
    unsigned char random[32];
    if (RAND_bytes(random, sizeof random) != 1) return 5;
    SSL_CTX_free(ctx);
    return 0;
}
"#,
    )
    .unwrap();
    let exe = scratch.path().join("probe.exe");
    let mut cmd = std::process::Command::new("clang");
    cmd.arg(&src)
        .args(&first.compile_args)
        .args(&first.archives);
    for lib in &first.libs {
        cmd.arg(format!("-l{lib}"));
    }
    let output = cmd.arg("-o").arg(&exe).output().unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(std::process::Command::new(exe).status().unwrap().success());
    target.fragments.push(link::Fragment {
        name: "tls".into(),
        libs: vec![],
        source: r#"
#include <openssl/ssl.h>
int tn_tls_probe(void) {
    SSL_CTX *ctx = SSL_CTX_new(TLS_method());
    if (!ctx) return 1;
    SSL_CTX_free(ctx);
    return 0;
}
"#
        .into(),
    });
    let exe = scratch.path().join("tls.exe");
    link::build_llvm("declare i32 @tn_tls_probe()\ndefine i32 @main() { %r = call i32 @tn_tls_probe() ret i32 %r }", "int tn_probe;", &exe, &target, 0, scratch.path()).unwrap();
    assert!(scratch.path().join("tls-provider").exists());
    assert!(std::process::Command::new(exe).status().unwrap().success());
    if let Some(old) = old {
        std::env::set_var("TN_RUNTIME_CACHE_DIR", old);
    } else {
        std::env::remove_var("TN_RUNTIME_CACHE_DIR");
    }
}
