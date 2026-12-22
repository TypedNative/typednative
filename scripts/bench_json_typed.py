#!/usr/bin/env python3
"""Benchmark Twitter JSON as an owned tree, arena-backed structs, and a projection."""

import argparse
from dataclasses import dataclass, field
import hashlib
import json
from pathlib import Path
import statistics
import struct
import subprocess
import tempfile


@dataclass
class Shape:
    kind: str = "null"
    children: dict = field(default_factory=dict)
    element: "Shape | None" = None
    index: int = -1

    def observe(self, value):
        if value is None:
            return
        kind = {dict: "object", list: "array", str: "text", bool: "boolean", int: "integer", float: "float"}[type(value)]
        if self.kind not in ("null", kind):
            raise ValueError(f"mixed {self.kind}/{kind} outside this prototype's schema")
        self.kind = kind
        if kind == "object":
            for key, member in value.items():
                self.children.setdefault(key, Shape()).observe(member)
        if kind == "array":
            if self.element is None:
                self.element = Shape()
            for item in value:
                self.element.observe(item)

    @property
    def tn_type(self):
        if self.kind == "object":
            return f"unique.UniquePtr<Record{self.index}>"
        if self.kind == "array":
            return f"arrays.Array<{self.element.tn_type}>"
        return {"text": "strings.String", "integer": "i64", "float": "f64", "boolean": "bool", "null": "bool"}[self.kind]

    @property
    def parse_fn(self):
        return f"read_{self.index}" if self.index >= 0 else f"read_{self.kind}"

    @property
    def check_fn(self):
        return f"check_{self.index}" if self.index >= 0 else f"check_{self.kind}"


def key_hash(name):
    h = 2166136261
    for b in name.encode():
        h = ((h ^ b) * 16777619) & 0xffffffff
    return h


HEADER = """
import alloc.array as arrays;
import alloc.allocator as allocator;
import alloc.scratch as scratch;
import alloc.unique as unique;
import alloc.string as strings;
import core.mem;
import std.json as json;
import std.time as time;

function read_text(write reader: json.TokenReader, write alloc: allocator.Allocator, token: json.Token): Result<strings.String, json.JsonError> {
    return json.token_string_with_allocator(reader, token, write alloc);
}

function read_integer(write reader: json.TokenReader, write alloc: allocator.Allocator, token: json.Token): Result<i64, json.JsonError> {
    return json.token_integer(reader, token);
}

function read_float(write reader: json.TokenReader, write alloc: allocator.Allocator, token: json.Token): Result<f64, json.JsonError> {
    return json.token_float(reader, token);
}

function read_boolean(write reader: json.TokenReader, write alloc: allocator.Allocator, token: json.Token): Result<bool, json.JsonError> {
    match (json.token_tag(token)) {
        116 => { return Ok(true); },
        102 => { return Ok(false); },
        _ => { return Err(json.token_error(reader, token, json.JsonErrorKind.ExpectedValue)); },
    }
}

function read_null(write reader: json.TokenReader, write alloc: allocator.Allocator, token: json.Token): Result<bool, json.JsonError> {
    if (json.token_tag(token) != 110) { return Err(json.token_error(reader, token, json.JsonErrorKind.ExpectedValue)); }
    return Ok(false);
}

function check_text(read value: strings.String): u64 {
    let hash: u64 = 2166136261;
    for b of value.as_slice().as_bytes() {
        hash = wrapping_mul(hash ^ wrapping_cast<u64>(b), 16777619);
    }
    return hash;
}

function check_integer(value: i64): u64 { return wrapping_cast<u64>(value); }
trusted function check_float(value: f64): u64 {
    return Ptr<u64>.from_address(address_of(value)).raw_read();
}
function check_boolean(value: bool): u64 { if (value) { return 17; } return 13; }
function check_null(value: bool): u64 { return 0; }
"""

TRY = "else (let e) { return Err(e); }"
NEXT = f"try json.next_token(write reader) {TRY}"


def generate_record(shape):
    fields = list(shape.children.items())
    name = f"Record{shape.index}"
    decl = "\n".join(f"    f{i}: {child.tn_type}?," for i, (_, child) in enumerate(fields))
    initial = "\n".join(f"    let f{i}: {child.tn_type}? = none;" for i, (_, child) in enumerate(fields))
    fields_out = ", ".join(f"f{i}" for i in range(len(fields)))
    cases = []
    if len({key_hash(key) for key, _ in fields}) != len(fields):
        raise ValueError("schema contains a field hash collision")
    for i, (key, child) in enumerate(fields):
        # Exact name comparison also verifies the hash candidate.
        check = f"json.token_key_is(reader, key, {json.dumps(key, ensure_ascii=False)})"
        cases.append(f"""
                {key_hash(key)} => {{
                    if ({check}) {{
                        if (json.token_tag(value) == 110) {{
                            f{i} = none;
                        }} else {{
                            let decoded = try {child.parse_fn}(write reader, write alloc, value) {TRY};
                            f{i} = decoded;
                        }}
                        matched = true;
                    }}
                }},""")
    checks = "\n".join(
        f"    match (value.f{i}) {{ some(v) => {{ sum = wrapping_add(sum, {child.check_fn}(v)); }}, none => {{}} }}"
        for i, (_, child) in enumerate(fields)
    )
    return f"""
struct {name} {{
{decl}
}}

function {shape.parse_fn}(write reader: json.TokenReader, write alloc: allocator.Allocator, first: json.Token): Result<{shape.tn_type}, json.JsonError> {{
    if (json.token_tag(first) != 123) {{ return Err(json.token_error(reader, first, json.JsonErrorKind.ExpectedValue)); }}
{initial}
    let key = {NEXT};
    if (json.token_tag(key) != 125) {{
        while (true) {{
            if (json.token_tag(key) != 34) {{ return Err(json.token_error(reader, key, json.JsonErrorKind.ExpectedKey)); }}
            let hash = try json.token_key_hash(reader, key) {TRY};
            try json.expect_token(write reader, 58, json.JsonErrorKind.ExpectedColon) {TRY};
            let value = {NEXT};
            let matched = false;
            match (hash) {{{"".join(cases)}
                _ => {{}},
            }}
            if (!matched) {{ try json.skip_token_value(write reader, value) {TRY}; }}
            let separator = {NEXT};
            if (json.token_tag(separator) == 125) {{ break; }}
            if (json.token_tag(separator) != 44) {{ return Err(json.token_error(reader, separator, json.JsonErrorKind.ExpectedSeparator)); }}
            key = {NEXT};
        }}
    }}
    return Ok({shape.tn_type}.with_allocator(write alloc, {name}({fields_out})));
}}

function {shape.check_fn}(read record: {shape.tn_type}): u64 {{
    let value = record.deref();
    let sum: u64 = 5;
{checks}
    return sum;
}}
"""


def generate_array(shape):
    child = shape.element
    return f"""
function {shape.parse_fn}(write reader: json.TokenReader, write alloc: allocator.Allocator, first: json.Token): Result<{shape.tn_type}, json.JsonError> {{
    if (json.token_tag(first) != 91) {{ return Err(json.token_error(reader, first, json.JsonErrorKind.ExpectedValue)); }}
    let token = {NEXT};
    if (json.token_tag(token) == 93) {{
        return Ok(arrays.with_allocator_capacity<{child.tn_type}>(write alloc, 0));
    }}
    return {shape.parse_fn}_nonempty(
        arrays.with_allocator_capacity<{child.tn_type}>(write alloc, 4), write reader, write alloc, token,
    );
}}

function {shape.parse_fn}_nonempty(move items: {shape.tn_type}, write reader: json.TokenReader, write alloc: allocator.Allocator, first: json.Token): Result<{shape.tn_type}, json.JsonError> {{
    let token = first;
    while (true) {{
        let item = try {child.parse_fn}(write reader, write alloc, token) {TRY};
        items.push(item);
        let separator = {NEXT};
        if (json.token_tag(separator) == 93) {{ break; }}
        if (json.token_tag(separator) != 44) {{ return Err(json.token_error(reader, separator, json.JsonErrorKind.ExpectedSeparator)); }}
        token = {NEXT};
    }}
    return Ok(items);
}}

function {shape.check_fn}(read value: {shape.tn_type}): u64 {{
    let elements = value.slice();
    let i: usize = 0;
    let sum: u64 = 7;
    while (i < elements.len()) {{
        sum = wrapping_add(sum, {child.check_fn}(elements[i]));
        i = i + 1;
    }}
    return sum;
}}
"""


def collect(shape, ordered, known):
    if shape.kind == "object":
        signature = ("object", tuple(
            (key, collect(child, ordered, known))
            for key, child in sorted(shape.children.items())
        ))
    elif shape.kind == "array":
        signature = ("array", collect(shape.element, ordered, known))
    else:
        return shape.kind

    if signature not in known:
        known[signature] = len(ordered)
        ordered.append(shape)
    shape.index = known[signature]
    return signature


def checksum(value):
    if value is None:
        return 0
    if isinstance(value, str):
        h = 2166136261
        for b in value.encode():
            h = ((h ^ b) * 16777619) & 0xffffffffffffffff
        return h
    if isinstance(value, dict):
        return 5 + sum(map(checksum, value.values()))
    if isinstance(value, list):
        return 7 + sum(map(checksum, value))
    if isinstance(value, bool):
        return 17 if value else 13
    if isinstance(value, float):
        return struct.unpack("<Q", struct.pack("<d", value))[0]
    return value


def main_program(data, full_value, partial_value, iterations, count_allocations=False):
    full, partial = Shape(), Shape()
    full.observe(full_value)
    partial.observe(partial_value)
    ordered = []
    known = {}
    for shape in (full, partial):
        collect(shape, ordered, known)
    declarations = "".join(
        generate_record(shape) if shape.kind == "object" else generate_array(shape)
        for shape in ordered
    )
    results = []
    modes = [("dom", "json.parse", None, None)]
    for mode, shape, expected in (("full", full, full_value), ("partial", partial, partial_value)):
        print_check = checksum(expected) & 0xffffffffffffffff
        modes.append((mode, f"parse_{mode}", shape.check_fn, print_check))
        results.append(f"""
function parse_{mode}(source: string, write alloc: allocator.Allocator, use_simd: bool): Result<{shape.tn_type}, json.JsonError> {{
    let reader = json.token_reader_with_simd(source, use_simd);
    let first = {NEXT};
    let record = try {shape.parse_fn}(write reader, write alloc, first) {TRY};
    try json.finish_tokens(write reader) {TRY};
    return Ok(record);
}}
""")
    full_check = checksum(full_value) & 0xffffffffffffffff
    alloc_start = "\n    let alloc_start = core.mem.alloc_count();\n    let free_start = core.mem.free_count();" if count_allocations else ""
    alloc_end = """
    println(core.mem.alloc_count() - alloc_start);
    println(core.mem.free_count() - free_start);
    println(retain);
""" if count_allocations else ""
    results.append(f"""
function bench_full_arena(source: string, use_simd: bool): i32 {{
    let arena = scratch.ArenaAllocator.new(1048576);
    {{
        let sample = try parse_full(source, write arena, use_simd) else (let e) {{ println(e.offset); return 1; }};
        if ({full.check_fn}(sample) != {full_check}) {{ return 2; }}
    }}
    let retain = arena.reserved();
    if (!arena.reset(retain)) {{ return 5; }}
    {alloc_start}
    let start = time.Instant.now();
    let i: u64 = 0;
    while (i < {iterations}) {{
        {{
            let value = try parse_full(source, write arena, use_simd) else (let e) {{ println(e.offset); return 3; }};
            let observed = core.mem.black_box(value);
        }}
        if (!arena.reset(retain)) {{ return 6; }}
        i = i + 1;
    }}
    let elapsed = start.elapsed().as_nanos();
    {alloc_end}
    println(elapsed);
    return 0;
}}
""")
    for mode, parse, check, expected in modes:
        if check:
            allocator = "let alloc = allocator.DefaultAllocator();"
            backend = ", write alloc, use_simd"
        else:
            allocator = ""
            backend = ""
        signature = ", use_simd: bool" if check else ""
        validate = f"if ({check}(sample) != {expected}) {{ return 2; }}" if check else ""
        results.append(f"""
function bench_{mode}(source: string{signature}): i32 {{
    {allocator}
    let sample = try {parse}(source{backend}) else (let e) {{ println(e.offset); return 1; }};
    {validate}
    let checked = core.mem.black_box(sample);
    {alloc_start}
    let start = time.Instant.now();
    let i: u64 = 0;
    while (i < {iterations}) {{
        let value = try {parse}(source{backend}) else (let e) {{ println(e.offset); return 3; }};
        let observed = core.mem.black_box(value);
        i = i + 1;
    }}
    let elapsed = start.elapsed().as_nanos();
    {alloc_end.replace("    println(retain);", "    println(0);")}
    println(elapsed);
    return 0;
}}
""")
    main = """
function main(ctx: std.context.ProcessContext): i32 {
    let args = ctx.environment.args();
    let mode = try args.get(1) else { return 4; };
    let source: string = @SOURCE@;
    if (mode.as_slice().equals(strings.string_view("dom"))) { return bench_dom(source); }
    if (mode.as_slice().equals(strings.string_view("full"))) { return bench_full_arena(source, true); }
    if (mode.as_slice().equals(strings.string_view("full-heap"))) { return bench_full(source, true); }
    if (mode.as_slice().equals(strings.string_view("full-scalar"))) { return bench_full_arena(source, false); }
    if (mode.as_slice().equals(strings.string_view("partial-scalar"))) { return bench_partial(source, false); }
    if (mode.as_slice().equals(strings.string_view("partial"))) { return bench_partial(source, true); }
    return 4;
}
"""
    return "import std.context;\nimport std.env;\n" + HEADER + declarations + "".join(results) + main.replace(
        "@SOURCE@", json.dumps(data.decode("utf-8"), ensure_ascii=False)
    )


def main():
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("fixture", type=Path)
    cli.add_argument("--tn", default="tn", help="path to the TypedNative compiler")
    cli.add_argument("--iterations", type=int, default=100)
    cli.add_argument("--samples", type=int, default=5)
    cli.add_argument("--compare-scalar", action="store_true", help="also measure the scalar scanner")
    cli.add_argument("--compare-heap", action="store_true", help="also measure typed reads using the default allocator")
    cli.add_argument("--count-allocations", action="store_true", help="count backing heap allocations in a separate build")
    args = cli.parse_args()
    if min(args.iterations, args.samples) <= 0:
        cli.error("--iterations and --samples must be positive")

    data = args.fixture.read_bytes()
    full = json.loads(data)
    partial = {"search_metadata": {"count": full["search_metadata"]["count"]}}
    program = main_program(data, full, partial, args.iterations, args.count_allocations)

    modes = ("dom", "full", "partial")
    if args.count_allocations:
        modes = ("full-heap", "full")
    elif args.compare_heap:
        modes += ("full-heap",)
    if args.compare_scalar and not args.count_allocations:
        modes += ("full-scalar", "partial-scalar")
    rates = {mode: [] for mode in modes}
    counts = {mode: [] for mode in modes}
    with tempfile.TemporaryDirectory(prefix="tn_json_typed_") as tmp:
        directory = Path(tmp)
        source = directory / "json_typed.tn"
        exe = directory / "json_typed.exe"
        source.write_bytes(program.encode())
        subprocess.run([args.tn, "build", "-O2", "--no-gc", str(source), "-o", str(exe)], check=True)
        runs = 1 if args.count_allocations else args.samples
        for sample in range(runs):
            for i in range(len(modes)):
                mode = modes[(i + sample) % len(modes)]
                process = subprocess.run([str(exe), mode], capture_output=True, text=True)
                if process.returncode:
                    raise RuntimeError(f"{mode}: exit {process.returncode}, {process.stdout} {process.stderr}")
                if args.count_allocations:
                    allocated, freed, retained, _ = map(int, process.stdout.split())
                    counts[mode].append((allocated, freed, retained))
                else:
                    rates[mode].append(len(data) * args.iterations / int(process.stdout))

    print(f"{args.fixture.name}: {len(data)} bytes, SHA-256 {hashlib.sha256(data).hexdigest()}")
    if args.count_allocations:
        for mode in modes:
            allocated, freed, retained = counts[mode][0]
            print(f"{mode}: {allocated / args.iterations:.1f} allocs and {freed / args.iterations:.1f} frees per read/drop, {retained} bytes retained")
        return
    print(f"-O2 --no-gc, {args.samples} samples x {args.iterations} iterations, median")
    for mode in modes:
        print(f"{mode}: {statistics.median(rates[mode]):.3f} GB/s")


if __name__ == "__main__":
    main()
