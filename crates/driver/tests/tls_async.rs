//! Generic cold TLS operations and their borrowed transport/buffer contracts.
mod network_profiles;

use std::path::PathBuf;
use std::process::{Command, Output, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};
use test_support::scratch::Scratch;

static NEXT_JOB: AtomicUsize = AtomicUsize::new(0);
fn scratch(tag: &str) -> Scratch {
    Scratch::new(&format!(
        "{tag}-{}",
        NEXT_JOB.fetch_add(1, Ordering::Relaxed)
    ))
}

fn compiler() -> PathBuf {
    std::env::var_os("TN_TEST_TN")
        .map(PathBuf::from)
        .unwrap_or_else(|| env!("CARGO_BIN_EXE_tn").into())
}

fn fixture_compiler() -> Command {
    if let Some(zig) = std::env::var_os("TN_TEST_ZIG") {
        let mut command = Command::new(zig);
        // The test object is linked by tn, outside Zig's sanitizer runtime.
        command.args(["cc", "-fno-sanitize=undefined", "-fPIC"]);
        command
    } else {
        Command::new("clang")
    }
}

fn bounded(command: Command) -> Output {
    bounded_for(command, Duration::from_secs(180))
}

fn bounded_for(mut command: Command, timeout: Duration) -> Output {
    // A provider/link failure can produce more output than an OS pipe holds.
    // File-backed capture lets the child finish while the parent enforces bounds.
    let capture = scratch("tls-async-command");
    let stdout = capture.join("stdout");
    let stderr = capture.join("stderr");
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        command.process_group(0);
    }
    let mut child = command
        .stdin(Stdio::null())
        .stdout(std::fs::File::create(&stdout).unwrap())
        .stderr(std::fs::File::create(&stderr).unwrap())
        .spawn()
        .unwrap();
    let start = Instant::now();
    while child.try_wait().unwrap().is_none() {
        if start.elapsed() > timeout {
            #[cfg(windows)]
            let _ = Command::new("taskkill")
                .args(["/PID", &child.id().to_string(), "/T", "/F"])
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status();
            #[cfg(unix)]
            let _ = Command::new("kill")
                .args(["-KILL", "--", &format!("-{}", child.id())])
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status();
            let _ = child.kill();
            let _ = child.wait();
            panic!(
                "TLS async command timed out: {}",
                std::fs::read_to_string(&stderr).unwrap()
            );
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    Output {
        status: child.wait().unwrap(),
        stdout: std::fs::read(stdout).unwrap(),
        stderr: std::fs::read(stderr).unwrap(),
    }
}

#[test]
fn generic_async_tls_surface() {
    let scratch = scratch("tls-async-surface");
    let source = scratch.join("surface.tn");
    std::fs::write(&source, include_str!("tls_fixtures/async_surface.tn")).unwrap();
    let mut command = Command::new(compiler());
    command.arg("check").arg(source);
    let output = bounded(command);
    assert!(
        output.status.success(),
        "{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}

fn common() -> String {
    let mut literals = String::new();
    for (name, pem) in [
        ("root_pem", include_str!("tls_fixtures/root.pem")),
        (
            "wrong_root_pem",
            include_str!("tls_fixtures/wrong-root.pem"),
        ),
        ("server_pem", include_str!("tls_fixtures/server.pem")),
        (
            "server_key_pem",
            include_str!("tls_fixtures/server-key.pem"),
        ),
        ("wrong_key_pem", include_str!("tls_fixtures/wrong-key.pem")),
    ] {
        literals.push_str(&format!(
            "function {name}(): alloc.string.String {{ return owned({pem:?}); }}\n"
        ));
    }
    include_str!("tls_fixtures/common.tn").replace("@PEM_FUNCTIONS@", &literals)
}

fn matrix(fixture: &str, expected: &str) {
    matrix_modes(fixture, expected, &[false, true]);
}

fn matrix_modes(fixture: &str, expected: &str, modes: &[bool]) {
    matrix_linked(fixture, expected, modes, None);
}

fn matrix_linked(fixture: &str, expected: &str, modes: &[bool], link: Option<&std::path::Path>) {
    let scratch = scratch("tls-async-matrix");
    let source = scratch.join("main.tn");
    std::fs::write(&source, format!("{}\n{fixture}", common())).unwrap();
    for &opt in network_profiles::optimizations() {
        for &no_gc in modes {
            let exe = scratch.join(format!(
                "matrix{opt}-{no_gc}{}",
                std::env::consts::EXE_SUFFIX
            ));
            let mut command = Command::new(compiler());
            command
                .current_dir(scratch.path())
                .arg("build")
                .arg(opt)
                .arg(&source)
                .arg("-o")
                .arg(&exe);
            if no_gc {
                command.arg("--no-gc");
            }
            if let Some(object) = link {
                command.arg("--link").arg(object);
            }
            // Like tls.rs, allow a cold build of bundled OpenSSL. Keep the
            // execution watchdog independent of compilation and cache waits.
            let build = bounded_for(command, Duration::from_secs(1800));
            assert!(
                build.status.success(),
                "build {opt} no_gc={no_gc}: {}\n{}",
                String::from_utf8_lossy(&build.stdout),
                String::from_utf8_lossy(&build.stderr)
            );
            let mut run = Command::new(&exe);
            run.current_dir(scratch.path()).env("TN_GC_THRESHOLD", "1");
            let output = bounded(run);
            assert!(
                output.status.success(),
                "{opt} no_gc={no_gc}: {}\n{}",
                String::from_utf8_lossy(&output.stdout),
                String::from_utf8_lossy(&output.stderr)
            );
            assert_eq!(
                String::from_utf8(output.stdout)
                    .unwrap()
                    .replace("\r\n", "\n"),
                expected,
                "{opt} no_gc={no_gc}"
            );
        }
    }
}

#[test]
fn custom_async_transport_cold_errors_and_owned_cleanup() {
    matrix(include_str!("tls_fixtures/async_memory.tn"), "released\ncold\nclient\nio\nserver\nio\nreleased\ntrue\nreleased\ntrue\nreleased\ntrue\nreleased\ntrue\n");
}

#[test]
fn no_gc_async_tls_frames_and_owned_errors_balance() {
    let fixture = include_str!("tls_fixtures/async_memory.tn")
        .replace("function main(): void", "function exercise(): void");
    let fixture = format!("{fixture}\nimport core.mem as mem;\ntrusted function main(): void {{ let a = mem.alloc_count(); let f = mem.free_count(); {{ exercise(); }} println((mem.alloc_count() - a) == (mem.free_count() - f)); }}");
    matrix_modes(&fixture, "released\ncold\nclient\nio\nserver\nio\nreleased\ntrue\nreleased\ntrue\nreleased\ntrue\nreleased\ntrue\ntrue\n", &[true]);
}

#[test]
fn real_and_custom_transports_interleave_and_shutdown() {
    matrix(
        include_str!("tls_fixtures/async_loopback.tn"),
        "sibling\ntrue\ntrue\nsibling\ntrue\ntrue\n",
    );
}

#[test]
fn interleaved_handshakes_use_application_verification_times() {
    matrix(
        include_str!("tls_fixtures/async_clocks.tn"),
        "true\ntrue\ntrue\nclocks-done\n",
    );
}

#[test]
fn abandoning_a_started_tls_read_poisons_the_stream() {
    let scratch = scratch("tls-async-step");
    let native = scratch.join("step.c");
    let object = scratch.join("step.o");
    std::fs::write(&native, include_str!("tls_fixtures/async_step.c")).unwrap();
    let mut command = fixture_compiler();
    command.arg("-c").arg(&native).arg("-o").arg(&object);
    let output = bounded(command);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let adapter = include_str!("tls_fixtures/async_loopback.tn")
        .split("async function establish")
        .next()
        .unwrap();
    let fixture = format!(
        "{adapter}\n{}",
        include_str!("tls_fixtures/async_abandon.tn")
    );
    matrix_linked(&fixture, "true\ntrue\n", &[false, true], Some(&object));
}

#[test]
fn abandoning_underlying_transport_shutdown_poisons_tls() {
    let scratch = scratch("tls-async-shutdown-step");
    let native = scratch.join("shutdown_step.c");
    let object = scratch.join("shutdown_step.o");
    std::fs::write(&native, include_str!("tls_fixtures/async_shutdown_step.c")).unwrap();
    let mut command = fixture_compiler();
    command.arg("-c").arg(&native).arg("-o").arg(&object);
    let output = bounded(command);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    matrix_linked(
        include_str!("tls_fixtures/async_shutdown_abandon.tn"),
        "true\ntrue\n",
        &[false, true],
        Some(&object),
    );
}

#[test]
fn pending_tls_tasks_keep_stream_and_read_buffer_loans() {
    for (name, fixture) in [
        ("buffer", include_str!("tls_fixtures/async_buffer_loan.tn")),
        ("stream", include_str!("tls_fixtures/async_stream_loan.tn")),
    ] {
        let scratch = scratch(&format!("tls-async-{name}-loan"));
        let source = scratch.join("main.tn");
        std::fs::write(&source, fixture).unwrap();
        for no_gc in [false, true] {
            let mut command = Command::new(compiler());
            command.arg("check").arg(&source);
            if no_gc {
                command.arg("--no-gc");
            }
            let output = bounded(command);
            let diagnostics = String::from_utf8_lossy(&output.stderr);
            assert!(
                !output.status.success() && diagnostics.contains("E1101"),
                "{name} no_gc={no_gc}: {diagnostics}"
            );
            assert!(
                !diagnostics.contains("E0201")
                    && !diagnostics.contains("E0202")
                    && !diagnostics.contains("E9000"),
                "{diagnostics}"
            );
        }
    }
}

#[test]
fn async_tls_sources_typecheck_in_both_gc_modes() {
    for (name, body) in [
        ("memory", include_str!("tls_fixtures/async_memory.tn")),
        ("loopback", include_str!("tls_fixtures/async_loopback.tn")),
        ("clocks", include_str!("tls_fixtures/async_clocks.tn")),
    ] {
        let scratch = scratch(&format!("tls-async-check-{name}"));
        let source = scratch.join("main.tn");
        std::fs::write(&source, format!("{}\n{body}", common())).unwrap();
        for no_gc in [false, true] {
            let mut command = Command::new(compiler());
            command.arg("check").arg(&source);
            if no_gc {
                command.arg("--no-gc");
            }
            let output = bounded(command);
            assert!(
                output.status.success(),
                "{name} no_gc={no_gc}: {}\n{}",
                String::from_utf8_lossy(&output.stdout),
                String::from_utf8_lossy(&output.stderr)
            );
        }
    }
}
