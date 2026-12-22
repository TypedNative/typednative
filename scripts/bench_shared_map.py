"""Measure std.sync.Shared around fixed-key TypedNative maps with real worker threads.

Usage: python scripts/bench_shared_map.py --tn target/release/tn.exe --out target/shared-map
Keep the generated .tn files and raw CSV for inspection.
The inline mode captures a key per operation. The reuse mode captures one
lane-local address in two callbacks per task, solely to isolate allocation cost.
The concurrent mode exercises std.sync.ConcurrentMap with the same keys, mixes
and worker counts. Each process runs one warm-up and six timed
workloads, with setup and validation outside the timer.
"""
import argparse
import csv
from concurrent.futures import ThreadPoolExecutor
import os
from pathlib import Path
import random
import statistics
import subprocess

ITER = 16384
LANES = 8
KEYS = 8192
MIXES = [(0, False), (10, False), (50, False), (100, False), (10, True), (50, True)]


def source(policy, shards, iterations, reuse):
    # Capture each Shared directly. Populate only default-allocator maps;
    # workers never resize or borrow an entry across a lock boundary.
    tid = "GetCurrentThreadId" if os.name == "nt" else "pthread_self"
    tid_type = "u32" if os.name == "nt" else "usize"
    typ = f"sync.Shared<c.Map<i32, i32>, sync.{policy}>"
    init = "\n".join(f"""    let initial{s} = c.Map<i32, i32>.new();
    for j of 0..{KEYS // shards} {{
        initial{s}.insert(wrapping_cast<i32>(j) * {shards} + {s}, 0);
    }}
    let part{s} = {typ}.new(move initial{s});""" for s in range(shards))
    branches = []
    checks = []
    setup = """// Lane-local cell. These two synchronous callbacks are dropped
        // before the cell and never leave this loop iteration.
        let current: i32 = 0;
        let addr = address_of(current);
        let lookup: function(read c.Map<i32, i32>) -> void = (m: c.Map<i32, i32>) => {
            match (m.get(Ptr<i32>.from_address(addr).raw_read())) {
                some(n) => { if (n < 0) { print("INVALID"); } },
                none => { print("MISS"); },
            }
        };
        let update: function(write c.Map<i32, i32>) -> void = (write m: c.Map<i32, i32>) => {
            let old = try m.get(Ptr<i32>.from_address(addr).raw_read()) else { print("MISS"); return; };
            let next = old + 1;
            m.insert(Ptr<i32>.from_address(addr).raw_read(), next);
        };""" if reuse else ""
    assign = 'current = key;' if reuse else ""
    for s in range(shards):
        body = f"""if (writing) {{
                    part{s}.write((write m) => {{
                        let old = try m.get(key) else {{ print("MISS"); return; }};
                        let next = old + 1;
                        m.insert(key, next);
                    }});
                }} else {{
                    part{s}.read((m) => {{
                        match (m.get(key)) {{
                            some(n) => {{ if (n < 0) {{ print("INVALID"); }} }},
                            none => {{ print("MISS"); }},
                        }}
                    }});
                }}"""
        if reuse:
            body = f"""if (writing) {{
                    part{s}.write(update);
                }} else {{
                    part{s}.read(lookup);
                }}"""
        if shards == 1:
            branches.append(body)
        else:
            branches.append(f"if (part == {s}) {{\n                {body}\n                continue;\n            }}")
        checks.append(f"""    part{s}.read((m) => {{
        let total: i64 = 0;
        let check: i64 = 0;
        for entry of m.iter() {{
            total = total + wrapping_cast<i64>(entry.value);
            check = check + wrapping_cast<i64>(entry.value) * wrapping_cast<i64>(entry.key);
        }}
        print(m.len()); print(" "); print(total); print(" "); print(check); print(" ");
    }});""")
    action = "\n            ".join(branches)
    verify = "\n".join(checks)
    route = f"let part = key % {shards};"
    abort_decl = ""
    if policy == "ConcurrentMap":
        # A pooled loop cannot perform opaque I/O. Fail the sample on a miss.
        abort_decl = '@effect_ceiling("none")\nextern(C) function abort(): void;\n'
        route = ""
        init = f"""    let map = sync.ConcurrentMap<i32, i32>.with_partitions({shards});
    for j of 0..{KEYS} {{ map.insert(wrapping_cast<i32>(j), 0); }}"""
        action = """if (writing) {
                if (!map.update(key, (write value) => { value = value + 1; })) { abort(); }
            } else {
                match (map.get(key)) {
                    some(n) => { if (n < 0) { abort(); } },
                    none => { abort(); },
                }
            }"""
        # Validate the same logical buckets irrespective of physical hash routing.
        verify = f"""    for s of 0..{shards} {{
        let count: i64 = 0;
        let total: i64 = 0;
        let check: i64 = 0;
        for j of 0..{KEYS // shards} {{
            let k = wrapping_cast<i32>(j) * {shards} + wrapping_cast<i32>(s);
            let n = try map.get(k) else {{ abort(); return; }};
            count = count + 1;
            total = total + wrapping_cast<i64>(n);
            check = check + wrapping_cast<i64>(n) * wrapping_cast<i64>(k);
        }}
        print(count); print(" "); print(total); print(" "); print(check); print(" ");
    }}"""
    runs = "\n".join(f"    run({pct}, {str(hot).lower()});" for pct, hot in MIXES)
    zeros = ", ".join(["0"] * LANES)
    program = f"""import std.sync;
import std.time;
import core.mem;
import alloc.collections as c;

{abort_decl}@effect_ceiling("none")
extern(C) function {tid}(): {tid_type};

{'trusted ' if reuse else ''}function run(percent: i32, hot: bool): void {{
{init}
    let write lo: i64 = 0;
    let write hi: i64 = {LANES};
    let owner: [i64] = [{zeros}];
    let write ids: Slice<i64> = owner;
    let a = mem.alloc_count();
    let f = mem.free_count();
    let start = time.Instant.now();
    parallel (grainsize: 1) for i in lo..hi {{
        let id = wrapping_cast<i64>({tid}());
        ids[i] = id;
        {setup}
        let state: i64 = 1234567 + i * 7919;
        for j of 0..{iterations} {{
            state = (state * 1664525 + 1013904223) % 4294967296;
            let key = wrapping_cast<i32>(state / {2**32 // KEYS});
            if (hot && state % 100 < 90) {{ key = 0; }}
            let writing = wrapping_cast<i32>((wrapping_cast<i64>(j) * 37 + i * 13) % 100) < percent;
            {route}
            {assign}
            {action}
        }}
    }}
    let dt = start.elapsed().as_nanos();
    let allocs = mem.alloc_count() - a;
    let frees = mem.free_count() - f;
    print(dt); print(" "); print(allocs); print(" "); print(frees); print(" ");
    for i of 0..{LANES} {{ print(ids[i]); print(" "); }}
{verify}
    print("\\n");
}}

function main(): void {{
    run(10, false);
{runs}
}}
"""
    return "\n".join(line.rstrip() for line in program.splitlines()) + "\n"


def build(tn, out, spec, iterations, reuse):
    policy, shards, gc = spec
    path = out / f"{policy.lower()}_{shards}_{'gc' if gc else 'nogc'}.tn"
    path.write_text(source(policy, shards, iterations, reuse), encoding="utf8")
    args = [str(tn), "build", "--backend", "llvm", "-O2"]
    if not gc:
        args.append("--no-gc")
    subprocess.run(args + [str(path), "-o", str(path.with_suffix(".exe"))], check=True)
    return path.with_suffix(".exe")


def reference(iterations):
    # Independent sequential counts per key. Reduce them to the same per-shard
    # totals and weighted checksums printed outside the timed region.
    result = {m: [0] * KEYS for m in MIXES}
    for lane in range(LANES):
        state = 1234567 + lane * 7919
        for j in range(iterations):
            state = (state * 1664525 + 1013904223) & 0xffffffff
            key = state >> (32 - (KEYS.bit_length() - 1))
            for (pct, hot), counts in result.items():
                if (j * 37 + lane * 13) % 100 < pct:
                    counts[0 if hot and state % 100 < 90 else key] += 1
    return result


def sample(exe, workload, expected):
    policy, shards, gc, workers = workload
    env = dict(os.environ, TN_PARALLEL_WORKERS=str(workers))
    env.pop("TN_GC_THRESHOLD", None)
    lines = subprocess.check_output([str(exe)], env=env, timeout=90).decode().splitlines()
    lines = [line for line in lines if line.strip()]
    if len(lines) != len(MIXES) + 1:
        raise ValueError((workload, lines[:2]))
    rows = []
    for n, ((pct, hot), line) in enumerate(zip([MIXES[1]] + MIXES, lines)):
        elapsed, allocs, frees, *data = map(int, line.split())
        ids = set(data[:LANES])
        if len(ids) != workers or 0 in ids:
            raise ValueError((workload, ids))
        if data[LANES:] != expected[shards, pct, hot]:
            raise ValueError(("map validation", workload, pct, hot, data[LANES:], expected[shards, pct, hot]))
        if n:
            rows.append(dict(policy=policy, shards=shards, gc=int(gc), workers=workers,
                             writes=pct, hot=int(hot), ns=elapsed, ops=LANES*ITER,
                             mops=LANES*ITER*1000/elapsed, allocs=allocs, frees=frees))
    return rows


def run(out, variants, repeats):
    ref = reference(ITER)
    expected = {}
    for shards in {k[1] for k in variants}:
        for (pct, hot), counts in ref.items():
            checks = []
            for i in range(shards):
                checks.extend([KEYS // shards, sum(counts[i::shards]),
                               sum(k * counts[k] for k in range(i, KEYS, shards))])
            expected[shards, pct, hot] = checks

    jobs = [(*k, workers) for k in variants for workers in [1, 2, 4, 8]]
    rng = random.Random(47)
    with (out / "samples.csv").open("w", newline="") as stream:
        writer = None
        for r in range(repeats):
            rng.shuffle(jobs)
            for job in jobs:
                rows = sample(variants[job[:3]], job, expected)
                if writer is None:
                    writer = csv.DictWriter(stream, fieldnames=["round"] + list(rows[0]))
                    writer.writeheader()
                for row in rows:
                    writer.writerow(dict(round=r, **row))
                stream.flush()
            print(f"round {r+1}/{repeats} checked", flush=True)


def summarize(out):
    with (out / "samples.csv").open(newline="") as stream:
        grouped = {}
        for row in csv.DictReader(stream):
            key = tuple(row[k] for k in ("policy", "shards", "gc", "workers", "writes", "hot"))
            grouped.setdefault(key, []).append(row)
    with (out / "summary.csv").open("w", newline="") as stream:
        writer = csv.writer(stream)
        writer.writerow(["policy", "shards", "gc", "workers", "writes", "hot",
                         "samples", "median_mops", "min_mops", "max_mops", "median_allocs"])
        for key, rows in sorted(grouped.items()):
            speeds = [float(r["mops"]) for r in rows]
            writer.writerow([*key, len(rows), statistics.median(speeds), min(speeds),
                             max(speeds), statistics.median(int(r["allocs"]) for r in rows)])


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--tn", type=Path, required=True)
    parser.add_argument("--out", type=Path, default=Path("target/shared-map"))
    parser.add_argument("--repeats", type=int, default=7)
    parser.add_argument("--mode", choices=["inline", "reuse", "both", "concurrent", "compare"], default="both")
    parser.add_argument("--jobs", type=int, default=4, help="Concurrent builds only")
    args = parser.parse_args()
    if args.repeats < 1 or args.jobs < 1:
        parser.error("repeats and jobs must be positive")
    modes = ["inline", "reuse"] if args.mode == "both" else [args.mode]
    for mode in modes:
        out = args.out.resolve() / mode
        out.mkdir(exist_ok=True, parents=True)
        policies = ["Mutex", "RwLock"]
        if mode == "concurrent":
            policies = ["ConcurrentMap"]
        elif mode == "compare":
            policies.append("ConcurrentMap")
        specs = [(p, s, g) for s in (1, 16, 4) for p in policies for g in (False, True)]
        print(f"{mode}: building {len(specs)} variants", flush=True)
        with ThreadPoolExecutor(max_workers=args.jobs) as pool:
            jobs = {k: pool.submit(build, args.tn.resolve(), out, k, ITER, mode == "reuse")
                    for k in specs}
            variants = {k: job.result() for k, job in jobs.items()}
        run(out, variants, args.repeats)
        summarize(out)
        print(out / "summary.csv")


if __name__ == "__main__":
    main()
