//! Native Phase 51 rev 41 §2.26 conformance, with the real GC and network TUs.
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};
use test_support::scratch::Scratch;

fn run_suite(case: &str) {
    assert!(
        Command::new("clang")
            .arg("--version")
            .output()
            .is_ok_and(|o| o.status.success()),
        "clang is required for UDP conformance"
    );
    let scratch = Scratch::new(&format!("tn_net_udp_native_{case}"));
    let main = scratch.path().join("main.c");
    let net = scratch.path().join("net.c");
    let exe = scratch.path().join("suite.exe");
    std::fs::write(&main, format!("#include <stdint.h>\n#include <stdio.h>\n#include <stdlib.h>\n#include <string.h>\n{}\n{}", runtime_c::GC_RUNTIME, include_str!("net_udp_suite.c"))).expect("write main TU");
    let mut runtime = runtime_c::NET_RUNTIME.to_owned();
    if case == "happy-stagger" {
        let original = "    int result = connect(socket, (struct sockaddr*)&endpoint, len);";
        assert!(runtime.contains(original));
        runtime = runtime.replace(
            original,
            r#"
    int result;
    ++tn_happy_test_starts;
    if (record[19]) {
        tn_happy_test_pending = net;
#ifdef _WIN32
        WSASetLastError(WSAEWOULDBLOCK);
#else
        errno = EINPROGRESS;
#endif
        result = -1;
    } else {
        result = connect(socket, (struct sockaddr*)&endpoint, len);
    }
"#,
        );
        runtime = runtime.replace("#define TN_HAPPY_MAX 32", "#define TN_HAPPY_MAX 32\nstatic tn_net* tn_happy_test_pending;\nint tn_happy_test_closed, tn_happy_test_starts;");
        runtime = runtime.replace(
            "        if (!pending[i]) continue;",
            "        if (!pending[i] || pending[i] == tn_happy_test_pending) continue;",
        );
        runtime = runtime.replace("    DWORD rc = WaitForMultipleObjects(size +", "    if (!size && !token_handle) { Sleep((DWORD)ms); return 0; }\n    DWORD rc = WaitForMultipleObjects(size +");
        runtime = runtime.replace("if (i != winner && pending[i]) tn_net_dispose(pending[i]);", "if (i != winner && pending[i]) { if (pending[i] == tn_happy_test_pending) ++tn_happy_test_closed; tn_net_dispose(pending[i]); }");
    } else {
        runtime.push_str("\nint tn_happy_test_closed, tn_happy_test_starts;\n");
    }
    std::fs::write(&net, runtime).expect("write network TU");
    let mut command = Command::new("clang");
    command
        .args([main.as_os_str(), net.as_os_str()])
        .args([
            "-O1",
            "-Wall",
            "-Wno-deprecated-declarations",
            "-Wno-unused-function",
            "-o",
        ])
        .arg(&exe);
    if cfg!(windows) {
        command.arg("-lws2_32");
    }
    if cfg!(unix) {
        command.args(["-pthread", "-lm"]);
    }
    let build = command.output().expect("run clang");
    assert!(
        build.status.success(),
        "clang failed:\n{}",
        String::from_utf8_lossy(&build.stderr)
    );
    let mut child = Command::new(&exe)
        .arg(case)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("run native suite");
    let start = Instant::now();
    loop {
        if child.try_wait().expect("poll suite").is_some() {
            break;
        }
        if start.elapsed() > Duration::from_secs(20) {
            let _ = child.kill();
            let out = child.wait_with_output().expect("reap suite");
            panic!(
                "{case} exceeded 20 s:\n{}\n{}",
                String::from_utf8_lossy(&out.stdout),
                String::from_utf8_lossy(&out.stderr)
            );
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    let out = child.wait_with_output().expect("collect suite");
    let stdout = String::from_utf8_lossy(&out.stdout);
    eprintln!("{stdout}");
    assert!(
        out.status.success(),
        "{case} failed:\n{stdout}\n{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(stdout.lines().any(|line| line == "failures=0"), "{stdout}");
}

#[test]
fn udp_echo_and_endpoint_records() {
    run_suite("echo");
}
#[test]
fn udp_association_filters_other_senders() {
    run_suite("connected");
}
#[test]
fn port_sharing_requires_matching_opt_in() {
    run_suite("reuse-port");
}
#[test]
fn udp_packet_info_reports_ingress_and_destination() {
    run_suite("packet-info");
}

#[test]
fn tcp_fast_open_reports_the_initial_prefix() {
    run_suite("fast-open");
}

#[test]
fn udp_exclusive_bind_and_family_validation() {
    run_suite("validation");
}
#[test]
fn udp_empty_and_consumed_truncation() {
    run_suite("datagrams");
}
#[test]
fn udp_stopped_io_preserves_messages() {
    run_suite("stopped");
}
#[test]
fn ipv6_only_and_dual_stack_native_behavior() {
    run_suite("dual");
}
#[test]
fn tcp_options_reach_native_socket() {
    run_suite("options");
}
#[test]
fn udp_windows_icmp_reset_suppression() {
    run_suite("icmp");
}

#[test]
fn ipv4_multicast_options_are_observable() {
    run_suite("multicast-v4");
}

#[test]
fn multicast_membership_filters_by_ipv4_source() {
    run_suite("multicast-source");
}

#[test]
fn ipv6_multicast_membership_and_options() {
    run_suite("multicast-v6");
}

#[test]
fn happy_eyeballs_staggers_and_disposes_a_stalled_candidate() {
    run_suite("happy-stagger");
}

#[cfg(target_os = "linux")]
#[test]
fn socket_passing_validates_and_owns_received_descriptors() {
    let scratch = Scratch::new("tn_net_pass");
    let source = scratch.path().join("net_pass.c");
    let exe = scratch.path().join("net_pass");
    std::fs::write(
        &source,
        format!(
            "{}\n{}\n{}",
            include_str!("../src/net.c"),
            include_str!("../src/net_pass.c"),
            include_str!("net_pass_probe.c"),
        ),
    )
    .unwrap();
    let compiled = Command::new("clang")
        .args(["-Wall", "-O1"])
        .arg(&source)
        .arg("-o")
        .arg(&exe)
        .output()
        .unwrap();
    assert!(
        compiled.status.success(),
        "{}",
        String::from_utf8_lossy(&compiled.stderr)
    );
    let result = Command::new(&exe).output().unwrap();
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
}

#[cfg(target_os = "linux")]
#[test]
fn raw_ip_loopback_packet_boundaries() {
    let scratch = Scratch::new("tn_net_raw");
    let source = scratch.path().join("net_raw.c");
    let exe = scratch.path().join("net_raw");
    std::fs::write(
        &source,
        format!(
            "{}\n{}\n{}",
            include_str!("../src/net.c"),
            include_str!("../src/net_udp.c"),
            include_str!("net_raw_probe.c"),
        ),
    )
    .unwrap();
    let compiled = Command::new("clang")
        .args(["-Wall", "-O1"])
        .arg(&source)
        .arg("-o")
        .arg(&exe)
        .output()
        .unwrap();
    assert!(
        compiled.status.success(),
        "{}",
        String::from_utf8_lossy(&compiled.stderr)
    );
    let result = Command::new(&exe).output().unwrap();
    eprintln!("{}", String::from_utf8_lossy(&result.stdout));
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
}
