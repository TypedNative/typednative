#!/usr/bin/env python3
"""Compare existing ECS Rust implementations to both TypedNative memory modes.

Uses the outputs of bench_ecs_memory.py. Only isolated copies are adapted.
"""
import argparse
import hashlib
import json
import math
import os
from pathlib import Path
import random
import shutil
import statistics

from bench_ecs_memory import ROOT, SUPPORT, once, parse, run

CASES = ["churn", "insert", "query_position", "query_pv", "query_pvp", "plan",
         "mutate_place", "mutate_copy", "transform_place", "transform_copy"]
ORIGINAL_CASES = {"churn", "insert", "query_position", "query_pv", "query_pvp", "mutate_place"}


def equivalent(a, b):
    """TN prints fewer significant float digits; integer work counts stay exact."""
    left, right = a.split(), b.split()
    if len(left) != len(right) or left[0] != right[0]:
        return False
    for x, y in zip(left[1:], right[1:]):
        k, v = x.split("=")
        other, w = y.split("=")
        if k != other:
            return False
        if k in ("sum", "checksum"):
            if not math.isclose(float(v), float(w), rel_tol=1e-5, abs_tol=1e-5):
                return False
        elif int(v) != int(w):
            return False
    return True


def self_test():
    assert equivalent("q hits=100 sum=2.49994e+11", "q hits=100 sum=249994400000")
    assert not equivalent("q hits=100 sum=4", "q hits=200 sum=4")
    assert not equivalent("q hits=100 sum=4", "q hits=100 sum=8")
    assert not equivalent("q hits=100 sum=4", "r hits=100 sum=4")
    print("self-test: reject unequal workloads/results, allow float printing precision")


def typed_rust(source):
    source = source.replace("let w = build_world", "let mut w = build_world")
    source = source.replace("let q = w.query_pv();", "let mut q = w.query_pv();")
    for call in ("position_sum(&w)", "pv_sum(&w, &q)", "pvp_sum(&w)"):
        source = once(source, "                sum += " + call + ";",
                      "                opaque(&mut w);\n                sum += " + call + ";")
    # The owner's Rust table used 200 plans while TN has always used 50.
    source = once(source, "for _ in 0..200 {\n                let mut q = w.query_pv();",
                  "for _ in 0..50 {\n                let mut q = w.query_pv();\n                opaque(&mut q);")
    source = once(source, '        "insert" => {', '''        "churn" => {
            let t0 = Instant::now();
            let t1 = t0;
            let mut checksum = 0.0f32;
            for _ in 0..80 {
                let mut w = build_world(50000);
                let q = w.query_pv();
                movement_place(&mut w, &q);
                opaque(&mut w);
                checksum += w.position_of(0).unwrap().x;
            }
            let t2 = Instant::now();
            println!("ecs_churn worlds=80 entities=4000000 checksum={checksum}");
            println!("time setup_us={} work_us={}", (t1 - t0).as_micros(), (t2 - t1).as_micros());
        }
        "insert" => {''')
    source = source.replace("let t1 = t0;", "let t1 = t0;\n            let c1 = ALLOCS.load(Ordering::Relaxed); let f1 = FREES.load(Ordering::Relaxed);")
    source = source.replace("let t1 = Instant::now();", "let t1 = Instant::now();\n            let c1 = ALLOCS.load(Ordering::Relaxed); let f1 = FREES.load(Ordering::Relaxed);")
    source = source.replace("let t2 = Instant::now();", "let t2 = Instant::now();\n            let c2 = ALLOCS.load(Ordering::Relaxed); let f2 = FREES.load(Ordering::Relaxed);")
    timing = 'println!("time setup_us={} work_us={}", (t1 - t0).as_micros(), (t2 - t1).as_micros());'
    assert source.count(timing) == 10
    source = source.replace(timing, "measured_report(t0, t1, t2, c1, f1, c2, f2);")
    # Make every constructed/updated world observable before its last use/drop.
    source = source.replace("let mut w = build_world(ENTITIES);", "let mut w = build_world(ENTITIES);\n            opaque(&mut w);")
    for name in ("mutate_place", "mutate_copy", "transform_place", "transform_copy"):
        start = source.index(f'        "{name}" => {{')
        end = source.index("let t2 = Instant::now();", start)
        source = source[:end] + "opaque(&mut w);\n            " + source[end:]
    return (SUPPORT / "rust_support.rs").read_text(encoding="utf-8") + "\n" + source


def tn_sources(project):
    barrier = """extern(native) function ecs_opaque(read address: usize): void;
trusted function ecs_barrier<T>(write value: T): void { ecs_opaque(address_of(value)); }
"""
    for path in (project / "src").glob("bench_*.tn"):
        text = path.read_text(encoding="utf-8")
        case = path.stem.removeprefix("bench_")
        if case in ("query_position", "query_pv"):
            text = once(text, "        sum = sum +", "        ecs_barrier(write w);\n        sum = sum +")
        if case == "query_pvp":
            text = once(text, "        opaque(write w);", "        ecs_barrier(write w);")
        if case == "plan":
            query = next(line for line in text.splitlines() if "let q = w.query_pv" in line)
            text = once(text, query, query + "\n        ecs_barrier(write q);")
        if case == "insert":
            text = once(text, "        let w = ecs.build_world(ENTITIES);",
                        "        let w = ecs.build_world(ENTITIES);\n        ecs_barrier(write w);")
        if case == "churn":
            text = once(text, "    return ecs.position_xy(w);", "    ecs_barrier(write w);\n    return ecs.position_xy(w);")
        if case in ("mutate_place", "mutate_copy", "transform_place", "transform_copy"):
            text = once(text, "    let t2 = time.Instant.now();", "    ecs_barrier(write w);\n    let t2 = time.Instant.now();")
        path.write_text(barrier + text, encoding="utf-8")


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("--tn-data", type=Path, default=ROOT / "reports/ecs-memory")
    p.add_argument("--tn", type=Path, default=ROOT / "target/debug/tn.exe")
    p.add_argument("--rust", type=Path)
    p.add_argument("--original", type=Path)
    p.add_argument("--out", type=Path, default=ROOT / "reports/ecs-rust")
    p.add_argument("--repeat", type=int, default=21)
    p.add_argument("--self-test", action="store_true")
    args = p.parse_args()
    if args.self_test:
        self_test()
        return
    if not args.rust or not args.original or args.repeat < 3:
        p.error("--rust main.rs, --original crate and repeat>=3 required")
    for key in ("tn_data", "tn", "rust", "original", "out"):
        setattr(args, key, getattr(args, key).resolve())
    out = args.out
    out.mkdir(parents=True, exist_ok=True)
    (out / "bin").mkdir(exist_ok=True)
    project = out / "project"
    shutil.copytree(args.tn_data / "project", project, dirs_exist_ok=True,
                    ignore=shutil.ignore_patterns("target"))
    tn_sources(project)
    peak, opaque = out / "peak.obj", out / "opaque.obj"
    run(["clang", "-O2", "-c", SUPPORT / "peak.c", "-o", peak])
    run(["clang", "-O2", "-c", SUPPORT / "opaque.c", "-o", opaque])
    source = out / "typed.rs"
    source.write_text(typed_rust(args.rust.read_text(encoding="utf-8")), encoding="utf-8")
    run(["rustc", "--edition=2024", "-O", source, "-C", f"link-arg={peak}", "-C", f"link-arg={opaque}", "-o", out / "bin/rust_typed.exe"])
    original = out / "original"
    shutil.copytree(args.original / "src", original / "src", dirs_exist_ok=True)
    shutil.copytree(args.original / "benches", original / "benches", dirs_exist_ok=True)
    manifest = args.original.joinpath("Cargo.toml").read_text(encoding="utf-8")
    # Criterion is used only by the original benchmarks, not src/lib.rs. The
    # runner uses its own timer; avoid resolving that unrelated benchmark tree.
    manifest = once(manifest, 'criterion = "0.8.2"', '# Criterion omitted in this library-only benchmark snapshot')
    # This snapshot is independent of the surrounding TypedNative Cargo workspace.
    (original / "Cargo.toml").write_text(manifest + "\n[workspace]\n", encoding="utf-8")
    shutil.copy2(args.original / "Cargo.lock", original / "Cargo.lock")
    env = dict(os.environ)
    env.pop("TN_GC_THRESHOLD", None)
    env["CARGO_TARGET_DIR"] = str(out / "cargo-target")
    print("Building original Rust library offline", flush=True)
    run(["cargo", "build", "--offline", "--release", "--lib", "--manifest-path", original / "Cargo.toml"], env=env)
    lib = out / "cargo-target/release/libtoo_real_engine.rlib"
    adapter = out / "original_adapter.rs"
    adapter.write_text((SUPPORT / "rust_support.rs").read_text(encoding="utf-8") + "\n" +
                       (SUPPORT / "original_rust.rs").read_text(encoding="utf-8"), encoding="utf-8")
    run(["rustc", "--edition=2024", "-O", adapter, "--extern", f"too_real_engine={lib}",
         "-L", f"dependency={lib.parent / 'deps'}", "-C", f"link-arg={peak}", "-C", f"link-arg={opaque}",
         "-o", out / "bin/rust_original.exe"])
    for case in CASES:
        for mode in ("gc", "no_gc"):
            cmd = [args.tn, "build", "-O2", "--backend", "llvm", project / f"src/bench_{case}.tn",
                   "--link", peak, "--link", opaque, "-o", out / f"bin/{mode}-{case}.exe"]
            if mode == "no_gc":
                cmd.append("--no-gc")
            run(cmd, cwd=project, env=env)
        print(case, "TN rebuilt with common barriers", flush=True)
    data = {"method": {"repeat": args.repeat, "rustc": run(["rustc", "-vV"]),
                       "rust_flags": "-O (opt-level=3), generic CPU, no LTO; counted System allocator",
                       "tn_flags": "-O2 --backend llvm; stock counted runtime; generic CPU",
                       "adaptations": "50 plans in both; common external anti-elimination barriers; same 80x50000 churn",
                       "tn_sha256": hashlib.sha256(args.tn.read_bytes()).hexdigest()}, "cases": {}}
    rng = random.Random(20261126)
    for case in CASES:
        variants = ["gc", "no_gc", "rust_typed"]
        if case in ORIGINAL_CASES:
            variants.append("rust_original")
        row = {v: {"runs": []} for v in variants}
        for i in range(args.repeat + 2):
            order = variants[:]
            rng.shuffle(order)
            for v in order:
                cmd = [out / f"bin/{v}.exe", case] if v.startswith("rust_") else [out / f"bin/{v}-{case}.exe"]
                text = run(cmd, env=env)
                sample = parse(text)
                if i == 0:
                    (out / f"{case}-{v}-pilot.log").write_text(text, encoding="utf-8")
                if i >= 2:
                    row[v]["runs"].append(sample)
                # Every warmup/measurement must match the first completed version.
                expected = row.setdefault("expected_output", sample["output"])
                if not equivalent(expected, sample["output"]):
                    raise ValueError(f"unequal workload/result {case}/{v}: {expected!r} vs {sample['output']!r}")
        for v in variants:
            samples = row[v]["runs"]
            row[v]["work_median_ms"] = statistics.median(s["work_us"] for s in samples) / 1000
            row[v]["rss_median_mib"] = statistics.median(s["rss"] for s in samples) / 1048576
        data["cases"][case] = row
        (out / "results.json").write_text(json.dumps(data, indent=2), encoding="utf-8")
        print(case, {v: row[v]["work_median_ms"] for v in variants}, flush=True)
    print("DONE: all randomized comparisons have equivalent workloads and results", flush=True)


if __name__ == "__main__":
    main()
