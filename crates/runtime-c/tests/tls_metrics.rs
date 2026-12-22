//! TLS.4.4: measured native/provider memory and bounded synchronous pump work.
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};
use test_support::scratch::Scratch;

fn evidence_dir(override_dir: Option<std::ffi::OsString>, scratch: &Path) -> PathBuf {
    override_dir
        .map(PathBuf::from)
        .unwrap_or_else(|| scratch.join("evidence"))
}

#[test]
fn evidence_directory_uses_runtime_override_or_scratch() {
    let scratch = Scratch::new("tls-metrics-path");
    assert_eq!(
        evidence_dir(None, scratch.path()),
        scratch.path().join("evidence")
    );
    let absolute = scratch.path().join("retained metrics");
    assert_eq!(
        evidence_dir(Some(absolute.clone().into_os_string()), scratch.path()),
        absolute
    );
    let relative = PathBuf::from("target").join("metrics-relative");
    assert_eq!(
        evidence_dir(Some(relative.clone().into_os_string()), scratch.path()),
        relative
    );
}

fn run(exe: &Path, log: &Path) -> std::process::ExitStatus {
    let output = std::fs::File::create(log).unwrap();
    let mut child = Command::new(exe)
        .stdout(Stdio::from(output.try_clone().unwrap()))
        .stderr(Stdio::from(output))
        .spawn()
        .unwrap();
    let start = Instant::now();
    loop {
        if let Some(status) = child.try_wait().unwrap() {
            return status;
        }
        if start.elapsed() > Duration::from_secs(120) {
            child.kill().unwrap();
            let _ = child.wait();
            panic!("TLS metrics timed out; evidence: {}", log.display());
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn native_tls_measures_peak_memory_step_work_and_checkpoint_stop() {
    let scratch = Scratch::new("tls-metrics");
    let evidence = evidence_dir(std::env::var_os("TN_TLS_METRICS_EVIDENCE"), scratch.path());
    std::fs::create_dir_all(&evidence).unwrap();
    let cache = std::env::var_os("TN_RUNTIME_CACHE_DIR")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| test_support::scratch::root().join("tls-engine-provider"));
    let target = link::Target::new(String::new(), String::new(), String::new());
    let provider = link::tls_provider::build(&cache, &target, 0, false).unwrap();
    std::fs::write(
        evidence.join("metrics-build.txt"),
        format!("{provider:#?}\n"),
    )
    .unwrap();
    let mut fixture = String::new();
    for (name, pem) in [
        (
            "metrics_root",
            include_str!("tls_metrics_fixtures/root.pem"),
        ),
        (
            "metrics_chain",
            include_str!("tls_metrics_fixtures/chain.pem"),
        ),
        ("metrics_key", include_str!("tls_metrics_fixtures/key.pem")),
        (
            "fault_rsa_pem",
            include_str!("tls_config_fixtures/rsa-cert.pem"),
        ),
        (
            "fault_rsa_key",
            include_str!("tls_config_fixtures/rsa-pkcs8.pem"),
        ),
    ] {
        fixture.push_str(&format!("static const unsigned char {name}[]=\n"));
        for line in pem.lines() {
            fixture.push_str(&format!("\"{line}\\n\"\n"));
        }
        fixture.push_str(";\n");
    }
    let source = format!(
        "#define _POSIX_C_SOURCE 200809L\n#define TN_TLS_TESTING 1\n{}\n{}\n{}\n{}\n{}\n{}\n{fixture}\n{}",
        include_str!("tls_metrics_instrument.h"),
        include_str!("../src/tls_bridge.h"),
        include_str!("../src/tls.c"),
        include_str!("../src/tls_stream.c"),
        include_str!("../src/tls_roots.c"),
        include_str!("tls_engine_fixtures.h"),
        include_str!("tls_metrics_suite.c"),
    );
    let engine = include_str!("tls_engine_suite.c");
    let compile = |name: &str, engine: &str| {
        std::fs::write(scratch.path().join("tls_engine_suite.c"), engine).unwrap();
        let c = scratch.path().join(format!("{name}.c"));
        let exe = scratch
            .path()
            .join(format!("{name}{}", std::env::consts::EXE_SUFFIX));
        std::fs::write(&c, &source).unwrap();
        let mut compiler = Command::new("clang");
        compiler
            .args(["-std=c11", "-Wall", "-Wextra", "-Werror", "-O2"])
            .args(&provider.compile_args)
            .arg(&c)
            .args(&provider.archives);
        for lib in &provider.libs {
            compiler.arg(format!("-l{lib}"));
        }
        let output = compiler.arg("-o").arg(&exe).output().unwrap();
        std::fs::write(evidence.join(format!("{name}-compile.log")), &output.stderr).unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        exe
    };
    // Scratch-only leak control proves the warm-live assertion detects missing cleanup.
    let needle = "tn_tls_release(p->server);";
    assert!(engine.contains(needle));
    let red = compile(
        "metrics-leak-control",
        &engine.replace(needle, "/* omitted release */"),
    );
    let red_log = evidence.join("metrics-leak-control.log");
    assert!(!run(&red, &red_log).success());
    let red_text = std::fs::read_to_string(&red_log).unwrap();
    assert!(red_text.contains("baseline[0]==0"), "{red_text}");
    let exe = compile("metrics", engine);
    let log = evidence.join("metrics.log");
    let status = run(&exe, &log);
    let text = std::fs::read_to_string(&log).unwrap();
    println!("{text}");
    assert!(status.success(), "{text}");
    assert!(text.contains("TLS METRICS PASS"));
    // Retain exact rendered inputs; source hashes are recorded with delivery evidence.
    std::fs::write(evidence.join("metrics-source.c"), &source).unwrap();
    std::fs::write(evidence.join("metrics-engine-source.c"), engine).unwrap();
}
