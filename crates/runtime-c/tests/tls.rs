//! Native TLS engine: the pinned provider, memory transport and fixed clocks.
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};
use test_support::scratch::Scratch;

#[test]
fn native_engine_authenticates_and_preserves_time_ownership_and_record_bounds() {
    let scratch = Scratch::new("tls-engine");
    let target = link::Target::new(String::new(), String::new(), String::new());
    let cache = std::env::var_os("TN_RUNTIME_CACHE_DIR")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| test_support::scratch::root().join("tls-engine-provider"));
    let provider = link::tls_provider::build(&cache, &target, 0, false).unwrap();
    let stream = include_str!("../src/tls_stream.c");
    let roots = include_str!("../src/tls_roots.c");
    let source = scratch.path().join("tls.c");
    let core = include_str!("../src/tls.c");
    let header = include_str!("../src/tls_bridge.h");
    let fixtures = include_str!("tls_engine_fixtures.h");
    let suite = include_str!("tls_engine_suite.c");
    let pem_literal = |pem: &str| {
        pem.lines()
            .map(|line| format!("\"{line}\\n\"\n"))
            .collect::<String>()
    };
    let fault_fixtures = format!("static const unsigned char fault_rsa_pem[] = {};\nstatic const unsigned char fault_rsa_key[] = {};\n",
        pem_literal(include_str!("tls_config_fixtures/rsa-cert.pem")),
        pem_literal(include_str!("tls_config_fixtures/rsa-pkcs8.pem")));
    let render = |core: &str| {
        format!("#define TN_TLS_TESTING 1\n{header}\n{core}\n{stream}\n{roots}\n{fixtures}\n{fault_fixtures}\n{suite}")
    };
    let compile = |source: &std::path::Path, exe: &std::path::Path| {
        let mut compiler = Command::new("clang");
        compiler
            .args(["-std=c11", "-Wall", "-Wextra", "-Werror", "-O2"])
            .args(&provider.compile_args)
            .arg(source)
            .args(&provider.archives);
        for library in &provider.libs {
            compiler.arg(format!("-l{library}"));
        }
        let built = compiler.arg("-o").arg(exe).output().unwrap();
        assert!(
            built.status.success(),
            "{}",
            String::from_utf8_lossy(&built.stderr)
        );
    };
    // A wrong per-connection verification time must fail an actual handshake
    // assertion. This control changes generated scratch C, never production C.
    let correct = "X509_VERIFY_PARAM_set_time(param,(time_t)c->verification_seconds);";
    assert!(core.contains(correct));
    let broken = core.replace(
        correct,
        "X509_VERIFY_PARAM_set_time(param,(time_t)1735689600);",
    );
    let control_src = scratch.path().join("wrong-time.c");
    let control_exe = scratch.path().join(if cfg!(windows) {
        "wrong-time.exe"
    } else {
        "wrong-time"
    });
    std::fs::write(
        &control_src,
        render(&broken).replace("abort();", "exit(97);"),
    )
    .unwrap();
    compile(&control_src, &control_exe);
    let red = Command::new(&control_exe).arg("normal").output().unwrap();
    assert_eq!(
        red.status.code(),
        Some(97),
        "wrong-time control must reach the handshake assertion: {}",
        String::from_utf8_lossy(&red.stderr)
    );
    assert!(String::from_utf8_lossy(&red.stderr).contains("p.cr==-9"));
    println!(
        "RED wrong-time control: {}",
        String::from_utf8_lossy(&red.stderr)
    );
    // Disable only provider error classification in generated scratch C. Real
    // allocator/RNG faults must then reach the intended typed-error assertion.
    let start = core.find("static int tn_provider_failure(").unwrap();
    let end = core[start..].find("\nstatic void tn_wipe").unwrap() + start;
    let fallback_only = format!("{}static int tn_provider_failure(int fallback,int resource,int entropy) {{ (void)resource; (void)entropy; tn_capture(); ERR_clear_error(); return fallback; }}\n{}", &core[..start], &core[end..]);
    let failure_src = scratch.path().join("unclassified-fault.c");
    let failure_exe = scratch.path().join(if cfg!(windows) {
        "unclassified-fault.exe"
    } else {
        "unclassified-fault"
    });
    std::fs::write(
        &failure_src,
        render(&fallback_only).replace("abort();", "exit(97);"),
    )
    .unwrap();
    compile(&failure_src, &failure_exe);
    for (mode, assertion) in [
        ("provider-alloc", "roots>0 || roots==-6"),
        ("provider-rng", "identity==-7"),
    ] {
        let red = Command::new(&failure_exe).arg(mode).output().unwrap();
        assert_eq!(
            red.status.code(),
            Some(97),
            "provider failure control: {}",
            String::from_utf8_lossy(&red.stderr)
        );
        assert!(
            String::from_utf8_lossy(&red.stderr).contains(assertion),
            "{}",
            String::from_utf8_lossy(&red.stderr)
        );
        println!(
            "RED {mode} control: {}",
            String::from_utf8_lossy(&red.stderr)
        );
    }
    std::fs::write(&source, render(core)).unwrap();
    let exe = scratch
        .path()
        .join(if cfg!(windows) { "tls.exe" } else { "tls" });
    compile(&source, &exe);
    for mode in [
        "mutual-resume",
        "normal",
        "tamper",
        "concurrent",
        "nested",
        "budget",
        "alpn-alert",
        "provider-errors",
        "provider-rng",
        "provider-alloc",
    ] {
        let mut child = Command::new(&exe)
            .arg(mode)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let start = Instant::now();
        while child.try_wait().unwrap().is_none() {
            if start.elapsed() > Duration::from_secs(120) {
                child.kill().unwrap();
                let _ = child.wait();
                panic!("TLS native suite timed out: {mode}");
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        let output = child.wait_with_output().unwrap();
        let evidence = format!(
            "{mode}: {}{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        println!("{evidence}");
        assert!(output.status.success(), "{evidence}");
    }
}
