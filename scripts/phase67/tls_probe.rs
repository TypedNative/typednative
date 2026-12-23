//! Benchmark-only Clang adapter. Instrument copies in the TLS translation unit
//! and allocation sites in the generated runtime, never in the installed SDK.
use std::{env, fs, path::Path, process::Command};

fn main() {
    let mut args: Vec<_> = env::args_os().skip(1).collect();
    if let Some(i) = args.iter().position(|a| a == "-c") {
        let input = Path::new(&args[i + 1]);
        let name = input.file_name().unwrap();
        if name == "tn_runtime.c" || name == "tn_fragment_tls.c" {
            let src = fs::read_to_string(input).unwrap();
            let text = if name == "tn_runtime.c" {
                assert_eq!(src.matches("TN_COUNT_ALLOC();").count(), 4);
                let src = src
                    .replace(
                        "TN_COUNT_ALLOC();\n        TN_COUNT_FREE();",
                        "bench_alloc(new_size); TN_COUNT_ALLOC();\n        TN_COUNT_FREE();",
                    )
                    .replace(
                        "    TN_COUNT_ALLOC();",
                        "    bench_alloc(size); TN_COUNT_ALLOC();",
                    );
                format!("{}\n{}\n{}", ALLOC, src, REPORT)
            } else {
                assert!(src.contains("tn_tls_output_copy"));
                format!(
                    "{}\n{}",
                    COPIES,
                    src.replace("memcpy(", "bench_copy(")
                        .replace("memmove(", "bench_move(")
                )
            };
            let file = input.with_extension("probe.c");
            fs::write(&file, text).unwrap();
            args[i + 1] = file.into_os_string();
        }
    }
    let status = Command::new(env::var_os("TN_PROBE_CC").unwrap())
        .args(args)
        .status()
        .unwrap();
    std::process::exit(status.code().unwrap_or(1));
}

const ALLOC: &str = r#"
static _Atomic unsigned long long bench_calls, bench_bytes, bench_blocks;
static void bench_alloc(unsigned long long n) {
    ++bench_calls; bench_bytes += n; if(n == 16384) ++bench_blocks;
}
"#;

const COPIES: &str = r#"
#include <string.h>
_Atomic unsigned long long bench_copies, bench_volume;
static void *bench_copy(void *dst, const void *src, size_t n) {
    if(n) { ++bench_copies; bench_volume += n; }
    return memcpy(dst, src, n);
}
static void *bench_move(void *dst, const void *src, size_t n) {
    if(n) { ++bench_copies; bench_volume += n; }
    return memmove(dst, src, n);
}
"#;

const REPORT: &str = r#"
extern _Atomic unsigned long long bench_copies, bench_volume;
void tn_tls_bench_mark(long long start) {
    static unsigned long long first[7];
    unsigned long long values[7] = {bench_calls, bench_bytes, bench_blocks, bench_copies, bench_volume,
#ifndef TN_NO_GC
        tn_gc_cycles, tn_gc_sync_ns + tn_gc_trace_ns + tn_gc_resume_ns
#else
        0, 0
#endif
    };
    if(start) { memcpy(first, values, sizeof values); return; }
    fprintf(stderr, "bulk_stats");
    for(int i=0;i<7;i++) fprintf(stderr, " %llu", values[i]-first[i]);
    fprintf(stderr, "\n");
}
"#;
