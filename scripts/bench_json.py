#!/usr/bin/env python3
"""Measure native std.json DOM throughput on a UTF-8 fixture."""

import argparse
import hashlib
import json
from pathlib import Path
import statistics
import subprocess
import tempfile


DOM_OBSERVER = """
function observe(read value: json.JsonValue): usize {
    match (value) {
        .Null => { return 0; },
        .Bool(flag) => { if (flag) { return 1; } return 0; },
        .Number(n) => { return json.number_text(n).len(); },
        .String(s) => { return s.len(); },
        .Array(items) => { return items.len(); },
        .Object(members) => { return members.len(); },
    }
}
"""


PROGRAM = """
import alloc.array;
import alloc.string as strings;
import core.mem;
import std.json as json;
import std.time as time;

@OBSERVER@

function main(): i32 {
    let source: string = @SOURCE@;
    let iterations: u64 = @ITERATIONS@;
    let sample = try json.parse(source) else { return 1; };
    let encoded = try json.stringify(sample) else { return 2; };

    @PARSE_BEFORE@
    let start = time.Instant.now();
    let i: u64 = 0;
    while (i < iterations) {
        let value = try json.parse(source) else { return 3; };
        core.mem.black_box(observe(value));
        i = i + 1;
    }
    let parse_ns = start.elapsed().as_nanos();
    @PARSE_AFTER@

    @WRITE_BEFORE@
    let write_start = time.Instant.now();
    i = 0;
    while (i < iterations) {
        let value = try json.stringify(sample) else { return 4; };
        core.mem.black_box(value.len());
        i = i + 1;
    }
    let write_ns = write_start.elapsed().as_nanos();
    @WRITE_AFTER@

    @REPORT@
    return 0;
}
"""


def benchmark_program(data, iterations, count_allocations):
    program = PROGRAM.replace("@OBSERVER@", DOM_OBSERVER).replace("@ITERATIONS@", str(iterations))
    for phase in ("parse", "write"):
        before = after = ""
        if count_allocations:
            before = (
                f"let {phase}_alloc_start = core.mem.alloc_count();\n"
                f"    let {phase}_free_start = core.mem.free_count();"
            )
            after = (
                f"let {phase}_allocs = core.mem.alloc_count() - {phase}_alloc_start;\n"
                f"    let {phase}_frees = core.mem.free_count() - {phase}_free_start;"
            )
        program = program.replace(f"@{phase.upper()}_BEFORE@", before)
        program = program.replace(f"@{phase.upper()}_AFTER@", after)

    if count_allocations:
        report = "println(parse_allocs); println(parse_frees); println(write_allocs); println(write_frees);"
    else:
        report = "println(parse_ns); println(write_ns); println(encoded.len());"
    literal = json.dumps(data.decode("utf-8"), ensure_ascii=False)
    return program.replace("@REPORT@", report).replace("@SOURCE@", literal)


COMPARE_PROGRAM = """
import alloc.array;
import alloc.string as strings;
import core.mem;
import std.json as json;
import std.time as time;

@OBSERVER@

function main(): i32 {
    let source: string = @SOURCE@;
    let iterations: u64 = @ITERATIONS@;
    {
        let value = try json.@PARSE@(source) else { return 1; };
        core.mem.black_box(observe(value));
    }
    @BEFORE@
    let start = time.Instant.now();
    let i: u64 = 0;
    while (i < iterations) {
        let value = try json.@PARSE@(source) else { return 2; };
        core.mem.black_box(observe(value));
        i = i + 1;
    }
    @AFTER@
    return 0;
}
"""

DOCUMENT_OBSERVER = """
function observe(read doc: json.JsonDocument): usize {
    let root = json.document_root(doc);
    return json.document_len(doc, root);
}
"""

DROP_TIMING = """
    let total_ns = start.elapsed().as_nanos();
    let drop_ns: u64 = 0;
    let drop_start = time.Instant.now();
    i = 0;
    while (i < iterations) {
        {
            let value = try json.@PARSE@(source) else { return 3; };
            core.mem.black_box(observe(value));
            drop_start = time.Instant.now();
        }
        drop_ns = drop_ns + drop_start.elapsed().as_nanos();
        i = i + 1;
    }
    println(total_ns);
    println(drop_ns);
"""


def comparison_program(data, iterations, mode, count_allocations):
    before = ""
    after = DROP_TIMING
    if count_allocations:
        before = """
    let alloc_start = core.mem.alloc_count();
    let free_start = core.mem.free_count();
"""
        after = """
    let allocs = core.mem.alloc_count() - alloc_start;
    let frees = core.mem.free_count() - free_start;
    println(allocs);
    println(frees);
"""
    if mode == "JsonValue":
        observer = DOM_OBSERVER
        parse = "parse"
    else:
        observer = DOCUMENT_OBSERVER
        parse = "parse_document"
    literal = json.dumps(data.decode("utf-8"), ensure_ascii=False)
    return (
        COMPARE_PROGRAM.replace("@BEFORE@", before)
        .replace("@AFTER@", after)
        .replace("@OBSERVER@", observer)
        .replace("@PARSE@", parse)
        .replace("@ITERATIONS@", str(iterations))
        .replace("@SOURCE@", literal)
    )


REUSE_PROGRAM = """
import alloc.allocator as allocator;
import alloc.string as strings;
import core.mem;
import std.json as json;
import std.time as time;

function main(): i32 {
    let source: string = @SOURCE@;
    let iterations: u64 = @ITERATIONS@;
    @WARMUP@
    let ns: u64 = 0;
    let allocs: u64 = 0;
    let frees: u64 = 0;
    let i: u64 = 0;
    while (i < iterations) {
        @PREPARE@
        @BEFORE@
        {
            @PARSE@
            core.mem.black_box(json.document_len(doc, json.document_root(doc)));
        }
        @AFTER@
        i = i + 1;
    }
    @REPORT@
    return 0;
}
"""


def reuse_program(data, iterations, mode, count_allocations):
    warmup = """{
        let doc = try json.parse_document(source) else { return 1; };
        core.mem.black_box(json.document_len(doc, json.document_root(doc)));
    }"""
    prepare = ""
    parse = "let doc = try json.parse_document(source) else { return 2; };"
    if mode == "owned":
        prepare = """
        let write system = allocator.SystemAllocator();
        let input = strings.String.with_allocator(write system);
        input.push_str(strings.string_view(source));
"""
        parse = "let doc = try json.parse_document_owned(move input) else { return 2; };"
    elif mode == "reuse":
        warmup = """let doc = try json.parse_document(source) else { return 1; };
    core.mem.black_box(json.document_len(doc, json.document_root(doc)));"""
        parse = "try json.reparse_document(write doc, source) else { return 2; };"

    if count_allocations:
        before = "let alloc_start = core.mem.alloc_count(); let free_start = core.mem.free_count();"
        after = """allocs = allocs + (core.mem.alloc_count() - alloc_start);
        frees = frees + (core.mem.free_count() - free_start);"""
        report = "println(allocs); println(frees);"
    else:
        before = "let start = time.Instant.now();"
        after = "ns = ns + start.elapsed().as_nanos();"
        report = "println(ns);"
    literal = json.dumps(data.decode("utf-8"), ensure_ascii=False)
    return (
        REUSE_PROGRAM.replace("@WARMUP@", warmup)
        .replace("@PREPARE@", prepare)
        .replace("@BEFORE@", before)
        .replace("@PARSE@", parse)
        .replace("@AFTER@", after)
        .replace("@REPORT@", report)
        .replace("@ITERATIONS@", str(iterations))
        .replace("@SOURCE@", literal)
    )


def build_program(tn, directory, name, program, gc=False):
    source = directory / f"{name}.tn"
    exe = directory / f"{name}.exe"
    source.write_bytes(program.encode("utf-8"))
    subprocess.run(
        [tn, "build", "-O2", *([] if gc else ["--no-gc"]), str(source), "-o", str(exe)],
        check=True,
    )
    return exe


def run_program(exe):
    run = subprocess.run([str(exe)], capture_output=True, text=True)
    if run.returncode:
        raise RuntimeError(f"{exe.name}: exit {run.returncode}: {run.stdout}{run.stderr}")
    return tuple(map(int, run.stdout.split()))


def print_fixture(fixture, data):
    print(f"{fixture.name}: {len(data)} bytes, SHA-256 {hashlib.sha256(data).hexdigest()}")


def compiler_flags(args):
    return "-O2" if args.gc else "-O2 --no-gc"


def comparison_samples(args, data, directory, modes, program):
    executables = {
        mode: build_program(
            args.tn, directory, f"bench_{mode.lower()}",
            program(data, args.iterations, mode, args.count_allocations), gc=args.gc,
        )
        for mode in modes
    }
    results = {mode: [] for mode in modes}
    for sample in range(1 if args.count_allocations else args.samples):
        for mode in (modes if sample % 2 == 0 else modes[::-1]):
            results[mode].append(run_program(executables[mode]))
    return results


def compare_document(args, data, directory):
    modes = ("JsonValue", "JsonDocument")
    results = comparison_samples(args, data, directory, modes, comparison_program)
    print_fixture(args.fixture, data)
    if args.count_allocations:
        print(f"{compiler_flags(args)}, {args.iterations} iterations")
        for mode in modes:
            allocs, frees = results[mode][0]
            print(f"{mode}: {allocs / args.iterations:.1f} allocs and {frees / args.iterations:.1f} frees per parse/drop")
        return
    print(f"{compiler_flags(args)}, {args.samples} samples x {args.iterations} iterations, median")
    for mode in modes:
        rate = statistics.median(len(data) * args.iterations / ns for ns, _ in results[mode])
        drop_us = statistics.median(ns / (1000 * args.iterations) for _, ns in results[mode])
        print(f"{mode}: {rate:.3f} GB/s parse + drop, {drop_us:.2f} us drop per document")


def compare_document_reuse(args, data, directory):
    modes = ("copy", "owned", "reuse")
    results = comparison_samples(args, data, directory, modes, reuse_program)
    print_fixture(args.fixture, data)
    print("owned excludes preparing the input String; reuse excludes creating and dropping the shared document")
    if args.count_allocations:
        print(f"{compiler_flags(args)}, {args.iterations} iterations")
        for mode in modes:
            allocs, frees = results[mode][0]
            print(f"{mode}: {allocs / args.iterations:.1f} allocs and {frees / args.iterations:.1f} frees per operation")
        return

    print(f"{compiler_flags(args)}, {args.samples} samples x {args.iterations} iterations, median")
    for mode in modes:
        rate = statistics.median(len(data) * args.iterations / ns for (ns,) in results[mode])
        print(f"{mode}: {rate:.3f} GB/s")



def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("fixture", type=Path)
    parser.add_argument("--tn", default="tn", help="path to the TypedNative compiler")
    parser.add_argument("--iterations", type=int, default=100)
    parser.add_argument("--samples", type=int, default=5)
    parser.add_argument("--count-allocations", action="store_true", help="count heap allocations and frees in a separate build")
    comparisons = parser.add_mutually_exclusive_group()
    comparisons.add_argument("--compare-document", action="store_true", help="compare JsonValue and JsonDocument parse and drop")
    comparisons.add_argument("--compare-document-reuse", action="store_true", help="compare copying, transferring, and reusing document storage")
    parser.add_argument("--gc", action="store_true", help="build with the collecting runtime")
    args = parser.parse_args()
    if args.iterations < 1 or args.samples < 1:
        parser.error("--iterations and --samples must be positive")

    data = args.fixture.read_bytes()
    with tempfile.TemporaryDirectory(prefix="tn_json_bench_") as tmp:
        directory = Path(tmp)
        if args.compare_document:
            compare_document(args, data, directory)
            return
        if args.compare_document_reuse:
            compare_document_reuse(args, data, directory)
            return
        program = benchmark_program(data, args.iterations, args.count_allocations)
        exe = build_program(args.tn, directory, "json_bench", program, gc=args.gc)
        results = [run_program(exe) for _ in range(1 if args.count_allocations else args.samples)]

    print_fixture(args.fixture, data)
    if args.count_allocations:
        parse_allocs, parse_frees, write_allocs, write_frees = results[0]
        print(f"{compiler_flags(args)}, {args.iterations} iterations")
        for label, allocs, frees in (
            ("parse into JsonValue + drop", parse_allocs, parse_frees),
            ("stringify + drop", write_allocs, write_frees),
        ):
            print(f"{label}: {allocs / args.iterations:.1f} allocs and {frees / args.iterations:.1f} frees per operation")
        return

    print(f"{compiler_flags(args)}, {args.samples} samples x {args.iterations} iterations, median")
    parse_rate = statistics.median(len(data) * args.iterations / p for p, _, _ in results)
    write_rate = statistics.median(size * args.iterations / w for _, w, size in results)
    print(f"parse into JsonValue + drop: {parse_rate:.3f} GB/s")
    print(f"stringify + drop:            {write_rate:.3f} GB/s")


if __name__ == "__main__":
    main()
