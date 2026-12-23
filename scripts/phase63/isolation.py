"""Native Phase 63 T8. Run with a prebuilt tn, native Clang and a fresh --out.

One shared source, executable and private cache exercise import additions AND
removals. CC_PRINT_OPTIONS records actual linker inputs, including cache hits.
The provider toolchain and optional pinned prebuilt settings are inherited.
"""
import argparse
import hashlib
import json
import os
from pathlib import Path
import platform
import re
import subprocess
import sys

IMPORTS = {
    "archive": "std.archive",
    "crypto": "std.crypto",
    "tls": "std.net.tls as tls",
    "http": "std.net.http as http",
}
SYMBOLS = {
    "archive": b"tn_archive_close",
    "crypto": b"tn_crypto_generate",
    "tls": b"tn_tls_clone",
    "http": b"tn_http_open",
    "http2": b"tn_h2_pool_new",
}
CASES = {
    "none": (),
    "archive": ("archive",),
    "crypto": ("crypto",),
    "tls": ("tls",),
    "crypto-tls": ("crypto", "tls"),
    "archive-http": ("archive", "http"),
    "all": (*IMPORTS, "http2"),
}

# HTTP/2 is reachability gated. Exercise a pool without opening a socket.
H2 = """extern(native) function tn_h2_pool_new(): usize;
extern(native) function tn_h2_pool_drop(handle: usize): void;
trusted function probe_pool(): bool {
    let handle = tn_h2_pool_new();
    if (handle == 0) { return false; }
    tn_h2_pool_drop(handle);
    return true;
}
"""


def source(case):
    modules = CASES[case]
    imports = "".join(f"import {path};\n" for key, path in IMPORTS.items() if key in modules)
    probe = "    if (!probe_pool()) { return 1; }\n" if "http2" in modules else ""
    return (imports + (H2 if probe else "") + "function main(): i32 {\n" + probe
            + f'    print("{case}");\n    return 0;\n}}\n')


def require(ok, message):
    if not ok:
        raise RuntimeError(message)


def check_link(trace, runtime, case):
    # The runtime cache publishes <sha256>.<byte-count>.o. Only inspect objects
    # on the final link line, never all entries left over from earlier cases.
    names = re.compile(r"(?i)\b[0-9a-f]{64}\.\d+\.o\b")
    links = [line for line in trace.splitlines() if names.search(line)]
    require(len(links) == 1, f"expected one Clang link job, found {len(links)}")
    link = links[0]
    archives = re.findall(r"\blib(ssl|crypto)\.(?:lib|a)\b", link.lower())
    require(not re.search(r"(?i)(?:-l|/defaultlib:)(?:lib)?(?:ssl|crypto)\b", link),
            "unexpected system provider link flag")
    expected = CASES[case]
    providers = (["ssl", "crypto"] if "tls" in expected else
                 ["crypto"] if "crypto" in expected else [])
    require(archives == providers, f"provider archives {archives}, expected {providers}")
    objects = names.findall(link)
    require(len(set(objects)) == len(objects), "duplicate runtime object on link line")
    found = {}
    for name in objects:
        data = (runtime / name).read_bytes()
        for key, symbol in SYMBOLS.items():
            if symbol + b"\0" in data:
                require(key not in found, f"duplicate {key} symbol across objects")
                found[key] = name
    require(set(found) == set(expected), f"fragments {sorted(found)}, expected {sorted(expected)}")
    require(len(set(found.values())) == len(found), "fragments share an object")
    return {"providers": archives, "fragments": found, "objects": objects}


def run(args):
    tn = args.tn.resolve(strict=True)
    out = args.out.resolve()
    out.mkdir(parents=True, exist_ok=False)
    runtime = out / "rt"
    tmp = out / "tmp"
    tmp.mkdir()
    env = dict(os.environ, TMP=str(tmp), TEMP=str(tmp), TMPDIR=str(tmp),
               TN_TARGET_DIR=str(out / "target"), TN_INCR_DIR=str(out / "incr"),
               TN_RUNTIME_CACHE_DIR=str(runtime), TN_RUNTIME_CACHE="1",
               TN_INCR_LOG="1", TN_DAEMON="0")
    env.pop("TN_PACKAGE_ROOT", None)
    env.pop("TN_INCR_MAX_BYTES", None)
    src = out / "main.tn"
    exe = out / ("probe.exe" if os.name == "nt" else "probe")
    cmd = [str(tn), "build", "--backend", "llvm", f"-O{args.opt}"]
    if args.no_gc:
        cmd.append("--no-gc")
    cmd.extend([src.name, "-o", exe.name])
    (out / "session.json").write_text(json.dumps({
        "host": platform.platform(), "command": cmd, "cwd": str(out),
        "tn_sha256": hashlib.sha256(tn.read_bytes()).hexdigest(),
    }, indent=2), encoding="utf-8")

    def build(label, missing=False):
        trace = out / (label + ".clang")
        child = dict(env, CC_PRINT_OPTIONS="1", CC_PRINT_OPTIONS_FILE=str(trace))
        if missing:
            child["TN_TLS_PROVIDER_DIR"] = str(out / "missing-provider")
        result = subprocess.run(cmd, cwd=out, env=child, capture_output=True)
        log = out / (label + ".log")
        log.write_bytes(result.stdout + result.stderr)
        stderr = result.stderr.decode("utf-8", "replace")
        if missing:
            require(result.returncode != 0 and "E0702" in stderr and
                    "TN_TLS_PROVIDER_DIR" in stderr, f"expected missing provider E0702, see {log}")
        else:
            require(result.returncode == 0, f"build failed, see {log}")
        return stderr, trace.read_text(encoding="utf-8", errors="replace") if trace.exists() else ""

    def execute(case):
        result = subprocess.run([str(exe)], cwd=out, env=env, capture_output=True, timeout=30)
        require(result.returncode == 0 and result.stdout == case.encode(),
                f"{case}: exit {result.returncode}, stdout {result.stdout!r}, stderr {result.stderr!r}")
        return hashlib.sha256(exe.read_bytes()).hexdigest()

    seen = {}
    keys = set()
    fragments = {}
    # Revisit the original no-import source after all modules were enabled.
    for case in [*CASES, "none"]:
        label = "removed" if case in seen else case
        print(f"T8 {label}", flush=True)
        text = source(case)
        src.write_text(text, encoding="utf-8")
        (out / (label + ".source")).write_text(text, encoding="utf-8")
        cold, trace = build(label + "-link")
        evidence = check_link(trace, runtime, case)
        for name, obj in evidence["fragments"].items():
            require(fragments.setdefault(name, obj) == obj,
                    f"{case}: cache identity changed for unchanged {name} fragment")
        digest = execute(case)
        if case == "crypto":
            # Even an existing warm executable cannot mask a missing dependency.
            build("missing-provider", missing=True)
        warm, replay = build(label + "-warm")
        hits = re.findall(r"incr: hit (\S+) \(verified LLVM module\)", warm)
        require(len(hits) == 1 and f"incr: miss {hits[0]}" in cold,
                f"{label}: missing matching link receipt and verified LLVM cache hit")
        key = hits[0]
        require(not re.search(r"[0-9a-f]{64}\.\d+\.o\b", replay), "warm replay relinked")
        require(execute(case) == digest, "warm executable changed")
        evidence["key"] = key
        if case in seen:
            require(evidence == seen[case], "removing imports did not restore baseline inputs")
        else:
            require(key not in keys, f"{case}: cache key collision")
            keys.add(key)
            seen[case] = evidence
        (out / (label + ".json")).write_text(json.dumps(
            dict(evidence, sha256=digest), indent=2), encoding="utf-8")
    print(f"PASS T8: {out}")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--tn", required=True, type=Path)
    parser.add_argument("--out", required=True, type=Path, help="new private output directory")
    parser.add_argument("--opt", choices=(0, 2), type=int, default=0)
    parser.add_argument("--no-gc", action="store_true")
    args = parser.parse_args()
    try:
        run(args)
    except (OSError, RuntimeError, subprocess.TimeoutExpired) as exc:
        print(f"FAIL T8: {exc}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
