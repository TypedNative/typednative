use std::process::Command;
use test_support::scratch::Scratch;

fn verify(opt: &str, no_gc: bool) {
    verify_program(opt, no_gc, "log", include_str!("log_cases.tn"));
    verify_program(opt, no_gc, "log_p0", include_str!("log_p0.tn"));
    verify_program(opt, no_gc, "log_p1", include_str!("log_p1.tn"));
    verify_program(opt, no_gc, "tracing", include_str!("tracing.tn"));
}

fn verify_program(opt: &str, no_gc: bool, fixture: &str, program: &str) {
    let name = format!("tn_{fixture}{opt}-{no_gc}");
    let scratch = Scratch::new(&name);
    let source = scratch.path().join("main.tn");
    std::fs::write(&source, program).unwrap();
    let tn = std::env::var_os("TN_TEST_TN").unwrap_or_else(|| env!("CARGO_BIN_EXE_tn").into());
    let label = &name;
    let exe = scratch.path().join("log.exe");
    let mut build = Command::new(&tn);
    build
        .args(["build", "--backend", "llvm", opt])
        .arg(&source)
        .arg("-o")
        .arg(&exe);
    if no_gc {
        build.arg("--no-gc");
    }
    let built = build.output().unwrap();
    assert!(
        built.status.success(),
        "{label}: {}",
        String::from_utf8_lossy(&built.stderr)
    );
    let file = scratch.path().join("events.log");
    std::fs::write(&file, b"previous\n").unwrap();
    // Windows may keep a just-linked executable open for scanning.
    let mut attempts = 0;
    let run = loop {
        match Command::new(&exe)
            .arg(scratch.path())
            .env("TN_PARALLEL_WORKERS", "4")
            .env("TN_GC_THRESHOLD", "1")
            .output()
        {
            Err(e)
                if cfg!(windows) && matches!(e.raw_os_error(), Some(5 | 32)) && attempts < 150 =>
            {
                attempts += 1;
                std::thread::sleep(std::time::Duration::from_millis(100));
            }
            result => break result.expect(label),
        }
    };
    assert_eq!(
        run.status.code(),
        Some(0),
        "{label}: {} {}",
        String::from_utf8_lossy(&run.stdout),
        String::from_utf8_lossy(&run.stderr)
    );
    if fixture == "log_p1" {
        assert_eq!(
            std::fs::read(scratch.path().join("service.log")).unwrap(),
            b"INFO \"c\"\n"
        );
        assert_eq!(
            std::fs::read(scratch.path().join("service.log.4")).unwrap(),
            b"INFO \"a long line\"\n"
        );
    }
    if matches!(fixture, "log_p0" | "log_p1" | "tracing" | "metrics") {
        assert!(run.stderr.is_empty(), "{label}: {:?}", run.stderr);
        if no_gc {
            assert_eq!(run.stdout, b"balanced", "{label}");
        }
        return;
    }
    assert_eq!(
        String::from_utf8_lossy(&run.stderr).replace("\r\n", "\n"),
        "WARN \"diagnostic\"\n",
        "{label}"
    );
    let text = std::fs::read_to_string(&file).unwrap();
    let mut lines = text.lines();
    assert_eq!(lines.next(), Some("previous"));
    assert_eq!(lines.next(), Some("INFO \"first\""));
    assert_eq!(lines.next(), Some("ERROR \"last\""));
    // Scheduling is unspecified. Every complete record must occur exactly once.
    let mut got = lines.collect::<Vec<_>>();
    let mut expected = (0..64)
        .map(|i| format!("INFO \"task\" {{\"id\":{i}}}"))
        .collect::<Vec<_>>();
    got.sort_unstable();
    expected.sort_unstable();
    assert_eq!(got, expected, "{label}");
}

#[test]
fn gc_debug() {
    verify("-O0", false);
}
#[test]
fn gc_optimized() {
    verify("-O2", false);
}
#[test]
fn no_gc_debug() {
    verify("-O0", true);
}
#[test]
fn no_gc_optimized() {
    verify("-O2", true);
}

#[test]
fn metrics() {
    for opt in ["-O0", "-O2"] {
        for no_gc in [false, true] {
            verify_program(opt, no_gc, "metrics", include_str!("metrics.tn"));
        }
    }
}

#[test]
fn active_span_cannot_finish_twice() {
    let scratch = Scratch::new("tracing-move");
    let source = scratch.path().join("main.tn");
    std::fs::write(
        &source,
        r#"
import std.tracing as tracing;
function main(): i32 {
    let span = try tracing.start("work") else { return 1; };
    let first = span.finish();
    let second = span.finish();
    return 0;
}
"#,
    )
    .unwrap();
    let tn = std::env::var_os("TN_TEST_TN").unwrap_or_else(|| env!("CARGO_BIN_EXE_tn").into());
    let check = Command::new(tn).arg("check").arg(source).output().unwrap();
    let error = String::from_utf8_lossy(&check.stderr);
    assert!(!check.status.success());
    assert!(error.contains("E0801") && error.contains("span"), "{error}");
}

// Check the same program under both schedules. The two allowed producer
// calls must not hide an unsafe use in the same iteration.
#[test]
fn parallel_queue_capture_boundaries() {
    let scratch = Scratch::new("log-parallel");
    let file = scratch.path().join("main.tn");
    let tn = std::env::var_os("TN_TEST_TN").unwrap_or_else(|| env!("CARGO_BIN_EXE_tn").into());
    let program = r#"
import std.log as log;
import core.cancellation as cancel;
import std.time as time;
import alloc.string as s;

struct Queue {
    n: i32,
    function try_offer(read self, read line: s.StringSlice, read token: cancel.CancelToken,
        deadline: time.Deadline): void {}
}

function main(): i32 {
    let q = try log.queue().build() else { return 1; };
    let token = cancel.CancelToken.signaled();
    let fake = Queue(0);
    let limit = time.Deadline.never();
    let write lo: i64 = 0;
    let write hi: i64 = 64;
    parallel (grainsize: 1) for i in lo..hi {
        let a = q.try_offer(s.string_view("line"), token, time.Deadline.never());
        let b = q.try_submit(log.context(""), .Info, log.message("x"), token, time.Deadline.never());
        // extra
    }
    return 0;
}
"#;
    for (extra, conflicts, effect) in [
        ("", &[][..], false),
        (
            r#"fake.try_offer(s.string_view("x"), token, time.Deadline.never());
               let c = q.try_offer(s.string_view("x"), token, limit);
               q.close();"#,
            &["fake", "token", "limit", "q"],
            false,
        ),
        (
            r#"let c = q.offer(s.string_view("x"), token, time.Deadline.never());"#,
            &[],
            true,
        ),
        ("print(i);", &[], true),
    ] {
        std::fs::write(&file, program.replace("// extra", extra)).unwrap();
        for serial in [false, true] {
            let mut cmd = Command::new(&tn);
            if serial {
                cmd.env("TN_PARALLEL_SERIAL", "1");
            } else {
                cmd.env_remove("TN_PARALLEL_SERIAL");
            }
            let out = cmd.arg("check").arg(&file).output().unwrap();
            let diag = String::from_utf8_lossy(&out.stderr);
            let errors: Vec<_> = diag.lines().filter(|l| l.contains("error[")).collect();
            assert_eq!(
                out.status.success(),
                conflicts.is_empty() && !effect,
                "serial={serial} {extra}: {diag}"
            );
            assert_eq!(
                errors.len(),
                conflicts.len() + usize::from(effect),
                "{diag}"
            );
            for name in conflicts {
                assert!(
                    errors.iter().any(|line| line.contains("error[E4701]")
                        && line.contains(&format!("writes {name} carried"))),
                    "{diag}"
                );
            }
            if effect {
                assert!(errors[0].contains("error[E4720]"), "{diag}");
            }
        }
    }
}
