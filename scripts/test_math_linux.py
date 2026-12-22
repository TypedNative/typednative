#!/usr/bin/env python3
"""Build the Linux LLVM math matrix and embed the output oracles in its runner."""

from collections import Counter
from concurrent.futures import ThreadPoolExecutor
import json
import os
from pathlib import Path
import re
import shlex
import shutil
import subprocess

from linux_matrix import MODES, ROOT, build_command, build_matrix, options

RUNNER = ROOT / "scripts/math_linux/run.sh"
TRAPS = {
    "math_div_zero": "division by zero",
    "math_sat_div_zero": "division by zero",
    "math_euclid_overflow": "arithmetic overflow",
    "math_lcm_overflow": "arithmetic overflow",
}


def configure(parser):
    parser.add_argument("--suite", choices=("all", "scalars", "vectors", "diagnostics"),
                        default="all", help="runtime group, diagnostics only, or both groups and diagnostics")
    parser.add_argument("--zig", type=Path, help="Zig executable for x86_64 Linux GNU cross builds")


def use_zig(args):
    if args.target_triple != "x86_64-unknown-linux-gnu":
        raise ValueError("--zig requires --target-triple x86_64-unknown-linux-gnu")
    clang = shutil.which("clang")
    if not clang:
        raise FileNotFoundError("Host clang is required for native compiler probes")
    adapter = args.out / ("clang.exe" if os.name == "nt" else "clang")
    subprocess.run(["rustc", "--edition=2021", RUNNER.with_name("zig_clang.rs"),
                    "-o", adapter], check=True)
    os.environ["TN_VM_ZIG"] = str(args.zig.resolve(strict=True))
    os.environ["TN_VM_HOST_CLANG"] = str(Path(clang).resolve())
    os.environ["PATH"] = str(args.out) + os.pathsep + os.environ["PATH"]


def fixtures(suite):
    paths = []
    if suite != "vectors":
        paths.extend(sorted((ROOT / "tests/layers").glob("math_*.tn")))
    if suite != "scalars":
        paths.extend(p for p in sorted((ROOT / "tests/vectors").glob("*.tn"))
                     if re.search(r"^import std\.math\b", p.read_text(encoding="utf-8"), re.M))
    if len({p.stem for p in paths}) != len(paths):
        raise ValueError("Duplicate executable name in math matrix")
    return paths


def programs(paths):
    sources, checks, rejected = [], [], []
    for path in paths:
        name = path.stem
        if not re.fullmatch(r"[a-zA-Z0-9_]+", name):
            raise ValueError(f"Invalid Linux program name: {path}")
        text = path.read_text(encoding="utf-8")
        directive = text.splitlines()[0]
        if directive == "//@ compile-fail":
            codes = []
            for lineno, line in enumerate(text.splitlines(), 1):
                before, _, marker = line.partition("//~")
                if match := re.fullmatch(r"ERROR (E[0-9]+)", marker.strip()):
                    codes.append((match[1], lineno if before.strip() else None))
            if not codes:
                raise ValueError(f"Missing expected error in {path}")
            rejected.append((path, codes))
            continue
        if directive == "//@ runtime-fail":
            checks.append(f"check_trap {name} {shlex.quote(TRAPS[name])}")
        elif directive == "//@ run-pass":
            expected = path.with_suffix(".expected").read_text(encoding="utf-8").rstrip("\n")
            checks.append(f"check_output {name} {shlex.quote(expected)}")
        else:
            raise ValueError(f"Unknown test directive in {path}: {directive}")
        sources.append(path)
    return sources, checks, rejected


def check_rejection(args, mode, case):
    source, expected = case
    output = args.out / f"{source.stem}-{mode}"
    command = build_command(args.tn.resolve(), args.target_triple, mode)
    result = subprocess.run([*command, "--json", source, "-o", output], cwd=args.out,
                            text=True, encoding="utf-8", capture_output=True, timeout=120)
    if result.returncode != 1 or output.exists():
        raise RuntimeError(f"{source.name} {mode}: expected compiler rejection, "
                           f"exit={result.returncode} {result.stderr[:500]}")
    try:
        errors = [d for d in json.loads(result.stderr) if d["level"] == "error"]
    except (json.JSONDecodeError, KeyError, TypeError) as exc:
        raise RuntimeError(f"{source.name} {mode}: invalid diagnostics: {result.stderr[:500]}") from exc
    # Standalone markers constrain the code. Inline markers also bind the line.
    actual = []
    for error in errors:
        lines = [span["line"] for span in error["spans"]
                 if span["primary"] and Path(span["file"]).resolve() == source]
        if len(lines) != 1:
            raise RuntimeError(f"{source.name} {mode}: missing or ambiguous primary location: {error}")
        actual.append((error["code"], lines[0]))
    pinned = Counter((code, line) for code, line in expected if line is not None)
    if (Counter(code for code, _ in actual) != Counter(code for code, _ in expected)
            or pinned - Counter(actual)):
        raise RuntimeError(f"{source.name} {mode}: expected {expected}, got {result.stderr[:700]}")


def check_diagnostics(args, rejected):
    if len(rejected) < 51:
        raise ValueError("Incomplete diagnostic suite")
    with ThreadPoolExecutor(max_workers=args.jobs) as pool:
        for mode in MODES:
            jobs = [pool.submit(check_rejection, args, mode, case) for case in rejected]
            for job in jobs:
                job.result()
            print(f"{mode} diagnostics={len(jobs)}", flush=True)


def build_programs(args, sources, checks):
    if args.suite != "vectors":
        if not TRAPS.keys() <= {p.stem for p in sources} or sum(p.parent.name == "layers" for p in sources) < 27:
            raise ValueError("Incomplete scalar math matrix")
    if args.suite != "scalars" and sum(p.parent.name == "vectors" for p in sources) < 52:
        raise ValueError("Incomplete vector math matrix")
    build_matrix(args, sources, RUNNER)
    write_runner(args.out, checks)


def write_runner(out, checks):
    # Keep the bundle compatible with qemu_linux.py (ELFs and run.sh only).
    runner = out / "run.sh"
    template = RUNNER.read_text(encoding="utf-8")
    if template.count("@CASES@") != 1:
        raise ValueError("Missing math runner case list")
    runner.write_bytes(template.replace("@CASES@", "\n".join(checks)).encode())


def main():
    args = options(__doc__, configure=configure)
    sources, checks, rejected = programs(fixtures(args.suite))
    if args.suite != "diagnostics":
        if args.zig:
            use_zig(args)
        build_programs(args, sources, checks)
    if args.suite in ("all", "diagnostics"):
        check_diagnostics(args, rejected)


if __name__ == "__main__":
    main()
