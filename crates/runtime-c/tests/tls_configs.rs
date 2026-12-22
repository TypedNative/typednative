//! Constructor-only TLS.2/TLS.3 acceptance against the pinned production provider.
//! Fixture and native source bytes are embedded so cross-built runners never open
//! the build machine's CARGO_MANIFEST_DIR. No handshake or engine operation runs.
use std::fmt::Write;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};
use test_support::scratch::Scratch;

fn fixture(source: &mut String, name: &str, bytes: &[u8]) {
    writeln!(source, "static const unsigned char f_{name}[] = {{").unwrap();
    for byte in bytes {
        write!(source, "{byte},").unwrap();
    }
    writeln!(source, "}};").unwrap();
}

#[test]
fn strict_native_tls_configuration_contract() {
    let scratch = Scratch::new("tls-configs");
    // Shared persistent provider cache; never remove a directory used by a sibling.
    let cache = std::env::var_os("TN_TLS_CONFIG_CACHE")
        .or_else(|| std::env::var_os("TN_RUNTIME_CACHE_DIR"))
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| test_support::scratch::root().join("tls-config-provider"));
    let target = link::Target::new(String::new(), String::new(), String::new());
    let provider = link::tls_provider::build(&cache, &target, 0, false)
        .expect("build pinned offline OpenSSL 3.5.9 (no installed-provider fallback)");
    let mut source = String::from(include_str!("../src/tls_bridge.h"));
    source.push_str(include_str!("tls_config_fixtures/instrument.h"));
    source.push_str(include_str!("../src/tls.c"));
    source.push_str(include_str!("../src/tls_stream.c"));
    source.push_str("\n#undef malloc\n#undef calloc\n#undef free\n");
    macro_rules! inputs {
        ($($name:ident => $path:literal),* $(,)?) => { $(
            fixture(&mut source, stringify!($name), include_bytes!($path));
        )* };
    }
    inputs! {
        root => "../../driver/tests/tls_fixtures/root.pem",
        leaf => "../../driver/tests/tls_fixtures/server.pem",
        key => "../../driver/tests/tls_fixtures/server-key.pem",
        wrong => "../../driver/tests/tls_fixtures/wrong-key.pem",
        root_der => "tls_config_fixtures/root.der",
        leaf_der => "tls_config_fixtures/server.der",
        ec_der => "tls_config_fixtures/ec-pkcs8.der",
        sec1 => "tls_config_fixtures/ec-traditional.pem",
        sec1_der => "tls_config_fixtures/ec-traditional.der",
        zero => "tls_config_fixtures/ec-zero-pkcs8.pem",
        zero_der => "tls_config_fixtures/ec-zero-pkcs8.der",
        explicit => "tls_config_fixtures/ec-explicit.pem",
        explicit_der => "tls_config_fixtures/ec-explicit.der",
        rsa => "tls_config_fixtures/rsa-cert.pem",
        rsa_der => "tls_config_fixtures/rsa-cert.der",
        pkcs1 => "tls_config_fixtures/rsa-traditional.pem",
        pkcs1_der => "tls_config_fixtures/rsa-traditional.der",
        rsa_pkcs8 => "tls_config_fixtures/rsa-pkcs8.pem",
        rsa_pkcs8_der => "tls_config_fixtures/rsa-pkcs8.der",
        p384 => "tls_config_fixtures/p384-cert.pem",
        p384_der => "tls_config_fixtures/p384-cert.der",
        p384_key => "tls_config_fixtures/p384-pkcs8.pem",
        p384_key_der => "tls_config_fixtures/p384-pkcs8.der",
        encrypted => "tls_config_fixtures/encrypted.pem",
        encrypted_der => "tls_config_fixtures/encrypted.der",
        encrypted_old => "tls_config_fixtures/encrypted-traditional.pem",
        public => "tls_config_fixtures/public.pem",
        public_der => "tls_config_fixtures/public.der",
        openssh => "tls_config_fixtures/openssh.pem",
        no_ku => "tls_config_fixtures/ca-no-keyusage.pem",
        bad_ku => "tls_config_fixtures/ca-bad-keyusage.pem",
    }
    source.push_str(include_str!("tls_config_suite.c"));
    let native = scratch.path().join("configs.c");
    let exe = scratch.path().join(if cfg!(windows) {
        "configs.exe"
    } else {
        "configs"
    });
    std::fs::write(&native, source).unwrap();
    let mut clang = Command::new("clang");
    clang
        .arg(&native)
        .args(["-std=c11", "-O1", "-Wall", "-Wextra", "-Werror"])
        .args(&provider.compile_args)
        .args(&provider.archives);
    for lib in &provider.libs {
        clang.arg(format!("-l{lib}"));
    }
    let built = clang.arg("-o").arg(&exe).output().expect("clang required");
    assert!(
        built.status.success(),
        "native compilation failed:\n{}",
        String::from_utf8_lossy(&built.stderr)
    );
    let mut child = Command::new(exe)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("run constructor suite");
    let start = Instant::now();
    while child.try_wait().expect("poll constructor suite").is_none() {
        if start.elapsed() > Duration::from_secs(60) {
            child.kill().expect("stop stalled constructor suite");
            let _ = child.wait();
            panic!("constructor suite exceeded 60 seconds");
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    let output = child.wait_with_output().expect("collect constructor suite");
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    eprintln!("{stdout}{stderr}");
    assert!(
        output.status.success(),
        "constructor suite failed: {}\n{stdout}{stderr}",
        output.status
    );
    assert!(stdout.contains("provider=OpenSSL 3.5.9"), "{stdout}");
    assert!(stdout.contains("failures=0"), "{stdout}");
}
