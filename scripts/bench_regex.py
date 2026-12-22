#!/usr/bin/env python3
"""Compare the native std.regex engine with PCRE2-8 on validated UTF-8."""

import argparse
import ctypes as C
import os
from pathlib import Path
from statistics import median
import subprocess
import sys
from tempfile import TemporaryDirectory
from time import perf_counter_ns
from typing import NamedTuple

ROOT = Path(__file__).resolve().parents[1]
NATIVE = ROOT / "crates/runtime-c/src"
SOURCES = ("unicode_text_generated.c", "unicode_text.c", "regex_unicode_generated.c",
           "regex_names_generated.c")

BRIDGE = r"""
#define PCRE2_CODE_UNIT_WIDTH 8
#include <pcre2.h>
#ifdef _WIN32
#define BENCH_API __declspec(dllexport)
#else
#define BENCH_API
#endif

enum { TN_HOT, TN_FIND, PCRE_VM, PCRE_JIT, TN_COMPILE, PCRE_COMPILE, PCRE_COMPILE_JIT };
typedef struct {
    rx_pattern *tn;
    rx_scan *scan;
    pcre2_code *pcre;
    pcre2_match_data *data;
    pcre2_match_context *context;
    pcre2_jit_stack *jit_stack;
    size_t slots;
} bench_case;

static pcre2_code *bench_pcre_compile(const uint8_t *pattern, size_t n, bool jit) {
    int error;
    PCRE2_SIZE offset;
    pcre2_code *code = pcre2_compile(pattern, n, PCRE2_UTF | PCRE2_DOLLAR_ENDONLY, &error, &offset, NULL);
    if (jit && code && pcre2_jit_compile(code, PCRE2_JIT_COMPLETE) != 0) {
        pcre2_code_free(code);
        return NULL;
    }
    return code;
}

BENCH_API int bench_version(char *version) {
    return pcre2_config(PCRE2_CONFIG_VERSION, version);
}

BENCH_API void bench_close(bench_case *v) {
    if (v->scan) tn_regex_scan_close(v->scan);
    tn_regex_free(v->tn);
    pcre2_match_data_free(v->data);
    pcre2_code_free(v->pcre);
    pcre2_match_context_free(v->context);
    pcre2_jit_stack_free(v->jit_stack);
    free(v);
}

BENCH_API bench_case *bench_open(const uint8_t *pattern, size_t n) {
    bench_case *v = calloc(1, sizeof(*v));
    if (!v) return NULL;
    int error;
    size_t offset, jit_size;
    uint32_t captures;
    v->tn = tn_regex_compile(pattern, n, &error, &offset);
    v->pcre = bench_pcre_compile(pattern, n, true);
    if (!v->tn || !v->pcre ||
        pcre2_pattern_info(v->pcre, PCRE2_INFO_JITSIZE, &jit_size) != 0 || !jit_size ||
        pcre2_pattern_info(v->pcre, PCRE2_INFO_CAPTURECOUNT, &captures) != 0 || captures != v->tn->groups) {
        bench_close(v);
        return NULL;
    }
    v->slots = 2 * (v->tn->groups + 1);
    v->scan = tn_regex_scan_open(v->tn);
    v->data = pcre2_match_data_create_from_pattern(v->pcre, NULL);
    v->context = pcre2_match_context_create(NULL);
    v->jit_stack = pcre2_jit_stack_create(32 * 1024, 512 * 1024, NULL);
    if (!v->scan || !v->data || !v->context || !v->jit_stack) {
        bench_close(v);
        return NULL;
    }
    pcre2_jit_stack_assign(v->context, NULL, v->jit_stack);
    return v;
}

static int bench_search(bench_case *v, int mode, const uint8_t *text, size_t n, size_t *out) {
    if (mode <= TN_FIND) {
        // Benchmark-only entry point for independent searches with retained storage.
        v->scan->backtrack.remaining = RX_BT_WORK;
        const int status = mode == TN_HOT ? rx_search(v->scan, text, n, out) :
            tn_regex_find(v->tn, text, n, out);
        if (status > 0) {
            for (size_t i = 2; i < v->slots; i += 2)
                if (out[i] > out[i + 1]) out[i] = out[i + 1] = SIZE_MAX;
        }
        return status;
    }

    const int rc = mode == PCRE_VM ?
        pcre2_match(v->pcre, text, n, 0, PCRE2_NO_JIT | PCRE2_NO_UTF_CHECK, v->data, v->context) :
        pcre2_jit_match(v->pcre, text, n, 0, PCRE2_NO_UTF_CHECK, v->data, v->context);
    if (rc == PCRE2_ERROR_NOMATCH) return 0;
    if (rc <= 0) return -10;
    const size_t *offsets = pcre2_get_ovector_pointer(v->data);
    for (size_t i = 0; i < v->slots; ++i) out[i] = i < 2 * (size_t)rc ? offsets[i] : SIZE_MAX;
    return 1;
}

BENCH_API int bench_check(bench_case *v, int mode, const uint8_t *text, size_t n, size_t *out) {
    return bench_search(v, mode, text, n, out);
}

BENCH_API int bench_batch(bench_case *v, int mode, const uint8_t *input, size_t n,
                          size_t repetitions, uint64_t *observed) {
    size_t out[2 * (RX_MAX_GROUPS + 1)];
    uint64_t checksum = 0;
    for (size_t i = 0; i < repetitions; ++i) {
        if (mode <= PCRE_JIT) {
            const int status = bench_search(v, mode, input, n, out);
            if (status < 0) return status;
            checksum += status ? 1 + out[0] + out[1] : 0;
        } else if (mode == TN_COMPILE) {
            int error;
            size_t offset;
            rx_pattern *code = tn_regex_compile(input, n, &error, &offset);
            if (!code) return -20;
            checksum += code->groups + 1;
            tn_regex_free(code);
        } else {
            pcre2_code *code = bench_pcre_compile(input, n, mode == PCRE_COMPILE_JIT);
            if (!code) return -21;
            ++checksum;
            pcre2_code_free(code);
        }
    }
    *observed = checksum;
    return 0;
}
"""


class Case(NamedTuple):
    name: str
    pattern: str
    text: str
    hit: bool = True


def cases():
    yield Case("literal/short", "needle", "log: needle accepted")
    yield Case("literal/late", "needle", "x" * 65_536 + "needle")
    yield Case("literal/miss", "needle", "x" * 65_536, False)
    yield Case("ascii/captures", r"\A([A-Z]+) ([0-9]+):([a-z]+)\z", "INFO 482:completed")
    yield Case("ascii/dense", r"\A[a-z]+\z", "abcx" * 4096)
    yield Case("unicode/late", r"\p{L}[\p{L}\p{M}]+", "💡" * 4096 + "a\u0301βé")
    yield Case("unicode/dense", r"\A[\p{L}\p{M}]+\z", "a\u0301βé漢" * 2048)
    yield Case("unicode/graphemes", r"\A\X+\z", "e\u0301👩‍💻🇧🇷\r\n" * 256)
    for depth in (8, 32, 128):
        yield Case(f"recursion/{depth}", r"\A(?<g>\((?&g)*\))\z", "(" * depth + ")" * depth)


def build(args, scratch):
    source = scratch / "bench_regex.c"
    suffix = ".dll" if os.name == "nt" else ".dylib" if sys.platform == "darwin" else ".so"
    library = source.with_suffix(suffix)
    fragments = [NATIVE / name for name in SOURCES] + [args.regex_source]
    source.write_text("\n".join(path.read_text(encoding="utf-8") for path in fragments) + BRIDGE,
                      encoding="utf-8")
    flags = ["-std=c11", "-O2", "-shared", "-Wall", "-Wextra", "-Werror"]
    if os.name != "nt":
        flags.append("-fPIC")
    includes = ["-I", str(args.pcre_include)] if args.pcre_include else []
    link = [str(args.pcre_lib)] if args.pcre_lib else ["-lpcre2-8"]
    subprocess.run([args.clang, *flags, *includes, str(source), "-o", str(library), *link],
                   check=True)
    return C.CDLL(str(library))


def configure(lib):
    lib.bench_version.argtypes = [C.c_char_p]
    lib.bench_version.restype = C.c_int
    lib.bench_open.argtypes = [C.c_char_p, C.c_size_t]
    lib.bench_open.restype = C.c_void_p
    lib.bench_close.argtypes = [C.c_void_p]
    lib.bench_close.restype = None
    lib.bench_check.argtypes = [C.c_void_p, C.c_int, C.c_char_p, C.c_size_t, C.POINTER(C.c_size_t)]
    lib.bench_check.restype = C.c_int
    lib.bench_batch.argtypes = [C.c_void_p, C.c_int, C.c_char_p, C.c_size_t, C.c_size_t,
                              C.POINTER(C.c_uint64)]
    lib.bench_batch.restype = C.c_int


def measure(lib, handle, pattern, text, args, expected):
    def timed(mode, count):
        raw = text if mode < 4 else pattern
        observed = C.c_uint64()
        start = perf_counter_ns()
        status = lib.bench_batch(handle, mode, raw, len(raw), count, C.byref(observed))
        elapsed = perf_counter_ns() - start
        if status != 0 or (mode < 4 and observed.value != count * expected):
            raise RuntimeError(f"invalid batch in mode {mode}: status {status}, checksum {observed.value}")
        return elapsed

    counts = []
    for mode in range(7):
        timed(mode, 1)
        count = 1
        while timed(mode, count) < args.batch_ms * 1_000_000:
            count *= 2
        counts.append(count)

    samples = [[] for _ in counts]
    for sample in range(args.samples):
        for index in range(len(counts)):
            mode = (sample + index) % len(counts)
            samples[mode].append(timed(mode, counts[mode]) / counts[mode])
    return [median(values) for values in samples]


def run(lib, args):
    configure(lib)
    version = C.create_string_buffer(128)
    if lib.bench_version(version) <= 0:
        raise RuntimeError("PCRE2 did not report its version")
    print(f"PCRE2 {version.value.decode()} | Clang -O2 | {args.samples} samples × "
          f"at least ~{args.batch_ms} ms, medians in ns/op")
    print("case,bytes,match,tn_reused,tn_find,pcre_vm,pcre_jit,tn_compile_free,"
          "pcre_compile_free,pcre_compile_jit_free")
    for case in cases():
        pattern, text = case.pattern.encode(), case.text.encode()
        handle = lib.bench_open(pattern, len(pattern))
        if not handle:
            raise RuntimeError(f"could not compile {case.name} in both engines with JIT")
        try:
            outputs = []
            for mode in range(4):
                out = (C.c_size_t * 66)()
                status = lib.bench_check(handle, mode, text, len(text), out)
                outputs.append((status, tuple(out) if status > 0 else ()))
            if outputs[0][0] != int(case.hit) or any(value != outputs[0] for value in outputs):
                raise RuntimeError(f"results or captures differ for {case.name}: {outputs}")
            span = outputs[0][1][:2]
            checksum = 1 + sum(span) if span else 0
            data = measure(lib, handle, pattern, text, args, checksum)
            matched = f"{span[0]}-{span[1]}" if span else "miss"
            print(f"{case.name},{len(text)},{matched}," + ",".join(f"{x:.1f}" for x in data),
                  flush=True)
        finally:
            lib.bench_close(handle)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--clang", default="clang")
    parser.add_argument("--pcre-include", type=Path)
    parser.add_argument("--pcre-lib", type=Path, help="PCRE2-8 import or shared library")
    parser.add_argument("--pcre-bin", type=Path, help="Windows directory containing pcre2-8.dll")
    parser.add_argument("--samples", type=int, default=7)
    parser.add_argument("--batch-ms", type=int, default=15)
    parser.add_argument("--regex-source", type=Path, default=NATIVE / "regex.c")
    args = parser.parse_args()
    if args.samples < 1 or args.batch_ms < 1:
        parser.error("samples and batch-ms must be positive")
    dll_directory = os.add_dll_directory(str(args.pcre_bin.resolve())) if args.pcre_bin else None
    try:
        with TemporaryDirectory(prefix="tn_regex_bench_") as directory:
            lib = build(args, Path(directory))
            try:
                run(lib, args)
            finally:
                if os.name == "nt":
                    import _ctypes
                    _ctypes.FreeLibrary(lib._handle)
    finally:
        if dll_directory:
            dll_directory.close()


if __name__ == "__main__":
    main()
