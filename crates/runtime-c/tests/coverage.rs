use std::process::Command;
use test_support::scratch::Scratch;

#[test]
fn coverage_records_are_complete_under_threads_and_flushed_before_abnormal_exit() {
    let scratch = Scratch::new("coverage-runtime");
    let source = scratch.path().join("logger.c");
    let exe = scratch.path().join(if cfg!(windows) {
        "logger.exe"
    } else {
        "logger"
    });
    let program = r#"
#ifdef _WIN32
#include <windows.h>
static DWORD WINAPI work(void* value) { for (int i=0;i<200;i++) tn_coverage_hit("build", (uint64_t)(uintptr_t)value); return 0; }
#else
#include <pthread.h>
static void* work(void* value) { for (int i=0;i<200;i++) tn_coverage_hit("build", (uint64_t)(uintptr_t)value); return 0; }
#endif
int main(int argc, char** argv) {
    if (argc > 1) { tn_coverage_hit("build", 9); _Exit(7); }
#ifdef _WIN32
    HANDLE threads[4];
    for (int i=0;i<4;i++) threads[i]=CreateThread(NULL,0,work,(void*)(uintptr_t)i,0,NULL);
    WaitForMultipleObjects(4,threads,TRUE,INFINITE);
    for (int i=0;i<4;i++) CloseHandle(threads[i]);
#else
    pthread_t threads[4];
    for (int i=0;i<4;i++) pthread_create(&threads[i],NULL,work,(void*)(uintptr_t)i);
    for (int i=0;i<4;i++) pthread_join(threads[i],NULL);
#endif
    return 0;
}
"#;
    std::fs::write(
        &source,
        format!(
            "#define TN_ENABLE_COVERAGE 1\n{}\n{program}",
            runtime_c::GC_RUNTIME
        ),
    )
    .unwrap();
    let mut clang = Command::new("clang");
    clang
        .args([
            if cfg!(windows) {
                "-std=c11"
            } else {
                "-std=gnu11"
            },
            "-O0",
        ])
        .arg(&source)
        .arg("-o")
        .arg(&exe);
    if !cfg!(windows) {
        clang.arg("-pthread");
    }
    let build = clang
        .output()
        .expect("coverage runtime requires installed clang");
    assert!(
        build.status.success(),
        "{}",
        String::from_utf8_lossy(&build.stderr)
    );
    let log = scratch.path().join("hits.log");
    let run = Command::new(&exe)
        .env("TN_COVERAGE_FILE", &log)
        .output()
        .unwrap();
    assert!(run.status.success());
    let text = std::fs::read_to_string(&log).unwrap();
    assert_eq!(text.lines().count(), 800);
    for line in text.lines() {
        assert!(
            matches!(line, "build 0" | "build 1" | "build 2" | "build 3"),
            "{line}"
        );
    }
    std::fs::remove_file(&log).unwrap();
    let abnormal = Command::new(&exe)
        .arg("abnormal")
        .env("TN_COVERAGE_FILE", &log)
        .output()
        .unwrap();
    assert_eq!(abnormal.status.code(), Some(7));
    assert_eq!(std::fs::read_to_string(&log).unwrap(), "build 9\n");
    let failed = Command::new(&exe)
        .arg("abnormal")
        .env("TN_COVERAGE_FILE", scratch.path().join("missing/log"))
        .output()
        .unwrap();
    assert!(String::from_utf8_lossy(&failed.stderr).contains("tn-coverage: write failed"));
}
