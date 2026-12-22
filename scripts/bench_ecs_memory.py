#!/usr/bin/env python3
"""Compare the owner's ECS project with GC and --no-gc, without editing it.

Windows-only. Headline times use the stock runtime; a separate, generated runtime
copy observes collector/system/region domains. Never interpret GC frees as
tn_system_free calls. See tools/benchmarks/ecs_memory/README.md.
"""
import argparse
import hashlib
import json
import os
from pathlib import Path
import random
import re
import shutil
import statistics
import subprocess
import tempfile
import time
from types import SimpleNamespace

ROOT = Path(__file__).resolve().parents[1]
SUPPORT = ROOT / "tools/benchmarks/ecs_memory"


def run(command, cwd=None, env=None):
    result = subprocess.run(list(map(str, command)), cwd=cwd, env=env,
                            capture_output=True, text=True, timeout=180)
    if result.returncode:
        raise RuntimeError(f"command failed ({result.returncode}): {command}\n{result.stdout}\n{result.stderr}")
    return result.stdout


def parse(text):
    timing = re.search(r"time setup_us=(\d+) work_us=(\d+) allocs=(\d+)", text)
    frees = re.search(r"frees work=(\d+)", text)
    peak = re.search(r"peak rss=(\d+) commit=(\d+)", text)
    if not (timing and frees and peak):
        raise ValueError(f"missing measurement fields: {text}")
    signature = "\n".join(line for line in text.splitlines()
                          if not line.startswith(("time ", "frees ", "peak ", "ecs_diag ")))
    return dict(zip(("setup_us", "work_us", "allocs", "frees", "rss", "commit"),
                    map(int, (*timing.groups(), frees[1], *peak.groups()))), output=signature)


def validate_diag(d, mode):
    if d["region_allocs"] != 0:
        raise ValueError("this ECS probe should not use a region")
    if d["global_allocs"] != d["gc_allocs"] + d["system_allocs"] + d["region_allocs"]:
        raise ValueError("allocation domains do not reconcile")
    if d["global_frees"] != d["system_frees"]:
        raise ValueError("system free counter does not reconcile")
    if d["gc_allocs"] != d["swept_objects"] + d["gc_live_objects"]:
        raise ValueError("managed object counts do not reconcile")
    if d["gc_alloc_bytes"] != d["swept_bytes"] + d["gc_live_bytes"]:
        raise ValueError("managed byte counts do not reconcile")
    if mode == "no_gc" and (d["collections"] or d["gc_allocs"] or
                            d["system_allocs"] != d["system_frees"]):
        raise ValueError("no-GC must have zero collections and balanced system-owner blocks")


def self_test():
    text = "ok checksum=80\ntime setup_us=1 work_us=2 allocs=3\nfrees work=3\npeak rss=4 commit=5\n"
    assert parse(text)["output"] == "ok checksum=80"
    sample = dict(region_allocs=0, global_allocs=3, gc_allocs=0, system_allocs=3,
                  global_frees=3, system_frees=3, collections=0,
                  swept_objects=0, gc_live_objects=0, gc_alloc_bytes=0,
                  swept_bytes=0, gc_live_bytes=0)
    validate_diag(sample, "no_gc")
    # A lost owner release must fail, while a collecting domain is not a leak.
    for broken in [dict(sample, system_frees=2, global_frees=2),
                   dict(sample, gc_allocs=1), dict(sample, collections=1)]:
        try:
            validate_diag(broken, "no_gc")
        except ValueError:
            pass
        else:
            raise AssertionError("accepted broken memory-domain evidence")
    validate_diag(dict(sample, gc_allocs=3, system_allocs=0,
                       system_frees=0, global_frees=0,
                       swept_objects=2, gc_live_objects=1), "gc")
    scratch = ROOT / "reports/ecs-harness-tests"
    scratch.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(prefix="prepare-", dir=scratch) as tmp:
        path = Path(tmp)
        source = path / "source"
        (source / "src").mkdir(parents=True)
        (source / "package.tn.json").write_text('{"name":"ecs_prepare","version":"0.1.0"}', encoding="utf-8")
        (source / "src/bench_churn.tn").write_text(
            'extern(native) function tn_alloc_count(): u64;\nfunction main(): void {\n'
            '    let c1 = tn_alloc_count();\n    let c2 = tn_alloc_count();\n'
            '    println("own workload");\n    println(c2 - c1);\n}\n', encoding="utf-8")
        output = path / "output"
        output.mkdir()
        project = prepare(SimpleNamespace(project=source), output)
        text = (project / "src/bench_churn.tn").read_text(encoding="utf-8")
        assert '"own workload"' in text and "extern(native) function tn_alloc_count" not in text
        assert text.count("let f1 = mem.free_count();") == 1
        assert text.count("extern(native) function ecs_peak_rss") == 1
    print("self-test: parser and memory-domain rejection checks passed")


def once(source, old, new):
    if source.count(old) != 1:
        raise ValueError(f"runtime instrumentation anchor changed: {old[:100]}")
    return source.replace(old, new, 1)


def instrument(source):
    source = once(source, "typedef struct { const char* ptr; int64_t len; } tn_string;",
                  "typedef struct { const char* ptr; int64_t len; } tn_string;\n" +
                  (SUPPORT / "diagnostics.h").read_text(encoding="utf-8"))
    changes = [
        ("    tn_proc_ready = 1;", "    tn_proc_ready = 1;\n    atexit(ecs_diag_report);"),
        ("static void* tn_gc_alloc_arena(size_t size, size_t align) {",
         "static void* tn_gc_alloc_arena(size_t size, size_t align) {\n    ecs_stats.region_allocs++;"),
        ("    o->mark = 0;\n    o->fin = fin;",
         "    ecs_stats.gc_allocs++;\n    ecs_stats.gc_alloc_bytes += size;\n"
         "    if (desc && ((tn_typedesc*)desc)->trace == tn_trace_none) {\n"
         "        ecs_stats.gc_atomic_allocs++; ecs_stats.gc_atomic_bytes += size;\n    }\n"
         "    o->mark = 0;\n    o->fin = fin;"),
        ("    atomic_fetch_add_explicit(&tn_gc_bytes, size, memory_order_relaxed);",
         "    atomic_fetch_add_explicit(&tn_gc_bytes, size, memory_order_relaxed);\n"
         "    uint64_t live = atomic_load_explicit(&tn_gc_bytes, memory_order_relaxed);\n"
         "    if (live > ecs_stats.peak_gc_bytes) ecs_stats.peak_gc_bytes = live;"),
        ("    ((void**)aligned)[-1] = base;\n    TN_COUNT_ALLOC();",
         "    ((void**)aligned)[-1] = base;\n    ecs_stats.system_allocs++;\n"
         "    ecs_stats.system_alloc_bytes += n;\n    TN_COUNT_ALLOC();"),
        ("    if (!p) return;\n    TN_COUNT_FREE();\n    free(((void**)p)[-1]);",
         "    if (!p) return;\n    ecs_stats.system_frees++;\n    TN_COUNT_FREE();\n    free(((void**)p)[-1]);"),
        ("void* tn_default_alloc(uint64_t size, uint64_t align) {",
         "void* tn_default_alloc(uint64_t size, uint64_t align) {\n    ecs_stats.default_requests++;"),
        ("void* tn_default_alloc_atomic(uint64_t size, uint64_t align) {",
         "void* tn_default_alloc_atomic(uint64_t size, uint64_t align) {\n    ecs_stats.default_atomic_requests++;"),
        ("    tn_gc_thread* self = tn_gc_self;\n    tn_gc_lock(&tn_gc_reg_lock);",
         "    uint64_t ecs_started = ecs_clock_ns();\n    tn_gc_thread* self = tn_gc_self;\n    tn_gc_lock(&tn_gc_reg_lock);"),
        ("    atomic_store_explicit(&tn_gc_collecting, 0, memory_order_release);\n}",
         "    atomic_store_explicit(&tn_gc_collecting, 0, memory_order_release);\n"
         "    uint64_t ecs_elapsed = ecs_clock_ns() - ecs_started;\n"
         "    ecs_stats.collections++; ecs_stats.collection_ns += ecs_elapsed;\n"
         "    if (ecs_elapsed > ecs_stats.max_collection_ns) ecs_stats.max_collection_ns = ecs_elapsed;\n}"),
        ("            atomic_fetch_sub_explicit(&tn_gc_bytes, o->size, memory_order_relaxed);",
         "            ecs_stats.swept_objects++; ecs_stats.swept_bytes += o->size;\n"
         "            atomic_fetch_sub_explicit(&tn_gc_bytes, o->size, memory_order_relaxed);"),
        ("                d->trace(o->payload, o->size, tn_gc_mark_slot);",
         "                if (d->trace == tn_trace_none) ecs_stats.atomic_visited_bytes += o->size;\n"
         "                else ecs_stats.precise_payload_bytes += o->size;\n"
         "                d->trace(o->payload, o->size, tn_gc_mark_slot);"),
        ("        tn_gc_scan((char*)o->payload, (char*)o->payload + o->size);",
         "        ecs_stats.conservative_payload_bytes += o->size;\n"
         "        tn_gc_scan((char*)o->payload, (char*)o->payload + o->size);"),
        ("static void tn_gc_scan(char* lo, char* hi) {",
         "static void tn_gc_scan(char* lo, char* hi) {\n"
         "    if (hi > lo) ecs_stats.conservative_scan_bytes += (uint64_t)(hi - lo);"),
    ]
    for old, new in changes:
        source = once(source, old, new)
    tail = (SUPPORT / "diagnostics_tail.h").read_text(encoding="utf-8")
    return source + "\n" + tail


def prepare(args, out):
    project = out / "project"
    project.mkdir(exist_ok=True)
    shutil.copytree(args.project / "src", project / "src", dirs_exist_ok=True)
    shutil.copy2(args.project / "package.tn.json", project / "package.tn.json")
    churn = args.project / "src/bench_churn.tn"
    shutil.copy2(churn if churn.exists() else SUPPORT / "churn.tn", project / "src/bench_churn.tn")
    for path in (project / "src").glob("bench_*.tn"):
        text = path.read_text(encoding="utf-8")
        text = text.replace("extern(native) function tn_alloc_count(): u64;", "import core.mem;")
        text = text.replace("tn_alloc_count()", "mem.alloc_count()")
        text = text.replace("extern(native) function tn_black_box(read slot: usize): void;", "")
        text = text.replace("    tn_black_box(address_of(w));", "    mem.black_box(address_of(w));")
        if "let f1 = mem.free_count();" not in text:
            text = text.replace("    let c1 = mem.alloc_count();", "    let c1 = mem.alloc_count();\n    let f1 = mem.free_count();")
            text = text.replace("    let c2 = mem.alloc_count();", "    let c2 = mem.alloc_count();\n    let f2 = mem.free_count();")
            text = text.replace("    println(c2 - c1);", '    println(c2 - c1);\n    print("frees work=");\n    println(f2 - f1);')
        path.write_text(text, encoding="utf-8")
    for path in (project / "src").glob("bench_*.tn"):
        text = path.read_text(encoding="utf-8")
        prefix = "extern(native) function ecs_peak_rss(): u64;\nextern(native) function ecs_peak_commit(): u64;\n"
        head, tail = text.rsplit("}", 1)
        text = prefix + head + '    print("peak rss="); print(ecs_peak_rss());\n    print(" commit="); println(ecs_peak_commit());\n}' + tail
        path.write_text(text, encoding="utf-8")
    return project


def diagnostics_runtimes(args, out):
    libs = list((args.cargo_target / "debug/deps").glob("libcodegen_llvm*.rlib"))
    if not libs:
        raise ValueError("build -p driver first and pass its --cargo-target directory")
    lib = max(libs, key=lambda p: p.stat().st_mtime)
    dumper = out / "dump_runtime.rs"
    dumper.write_text('fn main() { let n = std::env::args().any(|x| x == "no_gc"); '
                      'print!("{}", codegen_llvm::runtime_source_variant(n, true)); }', encoding="utf-8")
    exe = out / "dump_runtime.exe"
    run(["rustc", "--edition=2021", dumper, "--extern", f"codegen_llvm={lib}",
         "-L", f"dependency={lib.parent}", "-o", exe])
    for mode in ("gc", "no_gc"):
        stock = run([exe, mode])
        (out / f"runtime_stock_{mode}.c").write_text(stock, encoding="utf-8")
        path = out / f"runtime_diag_{mode}.c"
        path.write_text(instrument(stock), encoding="utf-8")
        run(["clang", "-O2", "-ffp-contract=off", "-fno-slp-vectorize", "-c", path,
             "-o", out / f"runtime_diag_{mode}.obj"])


def negative_control(out, env):
    """Correct output must not hide a lost deterministic owner release."""
    source = (out / "runtime_diag_no_gc.c").read_text(encoding="utf-8")
    source = once(source, "void tn_default_dealloc(void* p) {\n#ifdef TN_NO_GC\n    tn_system_free(p, 0);",
                  "void tn_default_dealloc(void* p) {\n#ifdef TN_NO_GC\n    (void)p; /* negative control: omit owner release */")
    path = out / "negative_control.c"
    path.write_text(source, encoding="utf-8")
    exe = out / "bin/negative-control.exe"
    run(["clang", "-O2", "-ffp-contract=off", "-fno-slp-vectorize", "-Wno-override-module",
         out / "no_gc-bench_insert.ll", path, out / "peak.obj", "-o", exe])
    text = run([exe], env=env)
    (out / "negative-control.log").write_text(text, encoding="utf-8")
    d = json.loads(next(s[9:] for s in text.splitlines() if s.startswith("ecs_diag ")))
    try:
        validate_diag(d, "no_gc")
    except ValueError as error:
        if d["system_allocs"] <= d["system_frees"]:
            raise AssertionError("negative control did not omit an owner release") from error
        return {"result": "rejected missing owner releases", "system_allocs": d["system_allocs"],
                "system_frees": d["system_frees"], "diagnostic": str(error)}
    raise AssertionError("validator accepted missing owner releases")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--project", type=Path)
    parser.add_argument("--tn", type=Path, default=ROOT / "target/debug/tn.exe")
    parser.add_argument("--cargo-target", type=Path, default=ROOT / "target")
    parser.add_argument("--out", type=Path, default=ROOT / "reports/ecs-memory")
    parser.add_argument("--repeat", type=int, default=21)
    parser.add_argument("--diag-repeat", type=int, default=3)
    parser.add_argument("--self-test", action="store_true")
    args = parser.parse_args()
    if args.self_test:
        self_test()
        return
    if os.name != "nt" or not args.project or args.repeat < 3 or args.diag_repeat < 1:
        parser.error("Windows, --project, repeat>=3 and diag-repeat>=1 are required")
    for name in ("project", "tn", "cargo_target", "out"):
        setattr(args, name, getattr(args, name).resolve())
    if args.project == args.out / "project":
        parser.error("--project must be the source project, not this run's generated copy")
    out = args.out
    out.mkdir(parents=True, exist_ok=True)
    (out / "bin").mkdir(exist_ok=True)
    project = prepare(args, out)
    peak = out / "peak.obj"
    run(["clang", "-O2", "-c", SUPPORT / "peak.c", "-o", peak])
    diagnostics_runtimes(args, out)
    data = {"method": {"repeat": args.repeat, "diag_repeat": args.diag_repeat,
                       "source": str(args.project), "tn_sha256": hashlib.sha256(args.tn.read_bytes()).hexdigest(),
                       "flags": "-O2 --backend llvm; add --no-gc for no_gc",
                       "stock_runtime_sha256": {m: hashlib.sha256((out / f"runtime_stock_{m}.c").read_bytes()).hexdigest()
                                                for m in ("gc", "no_gc")},
                       "ecs_source_sha256": hashlib.sha256((project / "src/ecs.tn").read_bytes()).hexdigest(),
                       "gc_threshold": "default adaptive; separate pinned 8388608 profile"}, "cases": {}}
    env = dict(os.environ)
    env.pop("TN_GC_THRESHOLD", None)
    save = lambda: (out / "results.json").write_text(json.dumps(data, indent=2), encoding="utf-8")
    for path in sorted((project / "src").glob("bench_*.tn")):
        case = path.stem
        data["cases"][case] = {}
        for mode in ("gc", "no_gc"):
            exe = out / "bin" / f"{mode}-{case}.exe"
            command = [args.tn, "build", "-O2", "--backend", "llvm", "--emit-llvm", path, "--link", peak, "-o", exe]
            if mode == "no_gc":
                command.append("--no-gc")
            ir = run(command, cwd=project, env=env)
            ll = out / f"{mode}-{case}.ll"
            ll.write_text(ir, encoding="utf-8")
            diag = out / "bin" / f"diag-{mode}-{case}.exe"
            run(["clang", "-O2", "-ffp-contract=off", "-fno-slp-vectorize", "-Wno-override-module",
                 ll, out / f"runtime_diag_{mode}.obj", peak, "-o", diag])
            data["cases"][case][mode] = {"runs": [], "diagnostics": []}
        print(case, "built in both modes", flush=True)
    # No builds or diagnostic observers overlap the headline timing phase.
    rng = random.Random(20261125)
    for case, row in data["cases"].items():
        signatures = set()
        for i in range(args.repeat + 2):
            modes = ["gc", "no_gc"]
            rng.shuffle(modes)
            for mode in modes:
                started = time.perf_counter()
                text = run([out / "bin" / f"{mode}-{case}.exe"], env=env)
                sample = parse(text)
                sample["wall_ms"] = (time.perf_counter() - started) * 1000
                signatures.add(sample["output"])
                if i >= 2:
                    row[mode]["runs"].append(sample)
        if len(signatures) != 1:
            raise ValueError(f"GC/no-GC outputs differ for {case}: {signatures}")
        if case == "bench_churn":
            assert signatures == {"ecs_churn worlds=80 entities=4000000 checksum=80"}
            assert all(s["allocs"] == s["frees"] for s in row["no_gc"]["runs"])
        for mode in ("gc", "no_gc"):
            samples = row[mode]["runs"]
            row[mode]["median_work_ms"] = statistics.median(s["work_us"] for s in samples) / 1000
            row[mode]["median_peak_rss_mib"] = statistics.median(s["rss"] for s in samples) / 1048576
            row[mode]["median_peak_commit_mib"] = statistics.median(s["commit"] for s in samples) / 1048576
        print(case, "stock runtime median ms", row["gc"]["median_work_ms"],
              row["no_gc"]["median_work_ms"], flush=True)
        save()
    for case, row in data["cases"].items():
        profiles = [("gc", None), ("no_gc", None)]
        if case == "bench_churn":
            profiles.append(("gc", "8388608"))
        for mode, threshold in profiles:
            profile_env = dict(env)
            if threshold:
                profile_env["TN_GC_THRESHOLD"] = threshold
            for i in range(args.diag_repeat):
                text = run([out / "bin" / f"diag-{mode}-{case}.exe"], env=profile_env)
                (out / f"{case}-{mode}-{threshold or 'adaptive'}-{i}.log").write_text(text, encoding="utf-8")
                signature = parse(text)["output"]
                assert signature == row[mode]["runs"][0]["output"]
                diagnostic = json.loads(next(s[9:] for s in text.splitlines() if s.startswith("ecs_diag ")))
                validate_diag(diagnostic, mode)
                row[mode]["diagnostics"].append({"threshold": threshold, "work_us": parse(text)["work_us"], **diagnostic})
        print(case, "diagnostic domains verified", flush=True)
        save()
    data["negative_control"] = negative_control(out, env)
    save()
    print("DONE: all outputs, no-GC releases and separate memory domains verified", flush=True)


if __name__ == "__main__":
    main()
