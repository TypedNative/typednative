#!/usr/bin/env python3
"""Run Phase 63 on Windows or prepare a Linux bundle for qemu_linux.py."""

import json
import os
from pathlib import Path
import shutil
import subprocess
import sys

from linux_matrix import DRIVER, MODES, ROOT, build_command, build_matrix, options

SUPPORT = ROOT / "scripts/phase63"
READER = ROOT / "tests/layers/core_io_completion.tn"
INDEX = READER.with_name("index_address_fixed_field.tn")
BINARY = READER.with_name("binary_read_u32.tn")
CRYPTO = DRIVER / "phase63_crypto.tn"
SOURCES = [DRIVER / "phase63_binary.tn", DRIVER / "phase63_archive.tn", CRYPTO, READER, INDEX, BINARY]


def negatives(tn, out):
    # Historical probe names contain dashes, which are invalid module names.
    # These files are checked only, never executed or bundled as executables.
    probe = out / "array_loan.tn"
    probe.write_bytes((ROOT / "docs/ledger/probes/A41-15.tn").read_bytes())
    control = out / "array_control.tn"
    control.write_bytes(probe.read_bytes().replace(b"let b=a; println(b[0]);", b""))
    subprocess.run([tn, "check", control], cwd=out, check=True, timeout=120)
    cases = [
        (probe, "E1103", 3),
        (SUPPORT / "key_construct.tn", "E4009", 3),
        (ROOT / "tests/surface/array_to_write_slice_e0301.tn", "E0301", 7),
        (SUPPORT / "key_move.tn", "E0801", 7),
    ]
    for owner in ("Hasher", "Hmac", "Ed25519PrivateKey", "Ed25519PublicKey",
                  "X25519PrivateKey", "X25519PublicKey", "Blake3", "StreamKey",
                  "StreamPush", "StreamPull", "MlKem768PrivateKey", "MlKem768PublicKey",
                  "MlDsa65PrivateKey", "MlDsa65PublicKey", "X25519MlKem768PrivateKey",
                  "X25519MlKem768PublicKey"):
        for action, code, line in (("move", "E0801", 7), ("construct", "E4009", 3)):
            text = (SUPPORT / f"key_{action}.tn").read_text(encoding="utf-8")
            text = text.replace("crypto.Key", f"crypto.{owner}")
            if action == "construct" and owner in ("Hasher", "Hmac"):
                text = text.replace("(1)", "(1, 32)")
            case = out / f"{action}_{owner.lower()}.tn"
            case.write_text(text, encoding="utf-8")
            cases.append((case, code, line))
    # The declarations are comments in the successful runtime fixture.
    fixture = CRYPTO.read_text(encoding="utf-8")
    for kind, code in (("copy", "E2510"), ("json", "E2406"), ("control", None)):
        declaration = fixture.split("// D8-" + kind + ": ")[1].splitlines()[0]
        key_case = out / f"key_{kind}.tn"
        key_case.write_text("import std.crypto;\nimport std.json;\n" + declaration
                            + "\nfunction main(): void {}\n", encoding="utf-8")
        if code:
            cases.append((key_case, code, 3))
    for flags in ([], ["--no-gc"]):
        subprocess.run([tn, "check", *flags, out / "key_control.tn"], cwd=out,
                       check=True, timeout=120)
        # no-GC independently forbids passing slices to retaining callees.
        extra = [(control, "E2005", 3)] if flags else []
        for source, code, line in cases + extra:
            cmd = [tn, "check", "--json", *flags, source]
            print(*cmd, flush=True)
            result = subprocess.run(cmd, cwd=out, capture_output=True, timeout=120)
            errors = [d for d in json.loads(result.stderr) if d["level"] == "error"]
            if (result.returncode != 1 or len(errors) != 1 or errors[0]["code"] != code
                    or not any(s["primary"] and s["line"] == line
                               and Path(s["file"]).name == source.name
                               for s in errors[0]["spans"])):
                raise RuntimeError(f"Expected {code} at {source}:{line}, got {result}")
            print("confirmed", code, flush=True)


def windows(args):
    cases = [*SOURCES, ROOT / "manual/examples/archive_crypto.tn"]
    if args.i6:
        cases = [CRYPTO] + [DRIVER / f"phase63_{label}.tn"
                            for label in ("hash", "kdf", "password", "aead", "keys")]
    if args.i7:
        cases = [DRIVER / f"phase63_{label}.tn"
                 for label in ("crypto", "aead", "blake3", "pq", "stream")]
    for mode in MODES:
        env = os.environ.copy()
        if args.bundles:
            bundle = args.bundles.resolve() / ("windows" + mode[1])
            env.update(TN_TLS_PREBUILT_DIR=str(bundle),
                       TN_TLS_PREBUILT_SHA256=bundle.with_suffix(".pin").read_text().strip())
        for source in cases:
            exe = args.out / f"{source.stem}-{mode}.exe"
            cmd = [*build_command(args.tn, None, mode), source, "-o", exe]
            print(*cmd, flush=True)
            subprocess.run(cmd, cwd=args.out, check=True, timeout=600, env=env)
            if source.stem == "archive_crypto":
                digest = exe.read_bytes()
                subprocess.run(cmd, cwd=args.out, check=True, timeout=600, env=env)
                if exe.read_bytes() != digest:
                    raise RuntimeError(f"{exe}: replay changed executable")
            result = subprocess.run([exe], cwd=args.out, check=True,
                                    stdout=subprocess.PIPE, timeout=60)
            if source in (INDEX, BINARY):
                golden = source.with_suffix(".expected").read_bytes().replace(b"\r\n", b"\n")
                expected = golden if source == INDEX else golden.removesuffix(b"\n")
                if result.stdout.replace(b"\r\n", b"\n") != expected:
                    raise RuntimeError(f"{exe.name}: expected {expected!r}, got {result.stdout!r}")
                continue
            expected = READER.with_suffix(".expected").read_bytes().rstrip(b"\r\n") if source == READER else b"ok"
            if result.stdout not in (expected, expected + b"\n", expected + b"\r\n"):
                raise RuntimeError(f"{exe.name}: unexpected stdout {result.stdout!r}")
        print("passed", mode, flush=True)


def linux(args):
    sources = SOURCES.copy()
    if args.linux_crypto or args.partial:
        sources.remove(CRYPTO)
    if args.linux_crypto:
        for mode in MODES:
            src = args.linux_crypto / f"{CRYPTO.stem}-{mode}"
            with src.open("rb") as binary:
                header = binary.read(20)
            if header[:6] != b"\x7fELF\x02\x01" or header[18:20] != b"\x3e\x00":
                raise ValueError(f"Expected x86-64 ELF: {src}")
            shutil.copy(src, args.out / src.name)
    runner = SUPPORT / "run.sh"
    if args.partial:
        print("PARTIAL Linux coverage, missing crypto", flush=True)
        template = runner.read_text(encoding="utf-8")
        runner = args.out / "partial.sh"
        runner.write_bytes(template.replace(" phase63_crypto ", " ").replace(
            "set -eu", "set -eu\necho 'PARTIAL Linux coverage, missing crypto'").encode())
    build_matrix(args, sources, runner)
    print("Linux bundle ready. Execution pending.", flush=True)


def main():
    def configure(parser):
        parser.set_defaults(jobs=1)
        parser.add_argument("--i7", action="store_true", help="run the I7 Windows matrix")
        parser.add_argument("--i6", action="store_true", help="run Windows crypto matrix only")
        parser.add_argument("--bundles", type=Path, help="Windows provider bundles and trusted pins")
        parser.add_argument("platform", choices=["windows", "linux", "check"])
        group = parser.add_mutually_exclusive_group()
        group.add_argument("--linux-crypto", type=Path, help="directory of native Linux crypto ELFs")
        group.add_argument("--partial", action="store_true", help="Linux only, omit crypto execution")

    args = options(__doc__, configure=configure)
    if args.i7 and (args.platform != "windows" or args.i6):
        sys.exit("Use --i7 alone for Windows or phase63/native_tests.py --linux --i7")
    if args.i6 and args.platform != "windows":
        sys.exit("Use phase63/native_tests.py --linux --i6 for Linux")
    args.tn = args.tn.resolve()
    if args.platform != "linux" and (args.target_triple or args.linux_crypto or args.partial):
        raise SystemExit("Cross options require linux")
    if args.platform == "windows" and os.name != "nt":
        raise SystemExit("Windows execution requires Windows")
    if args.platform == "linux":
        if os.name == "nt":
            args.target_triple = args.target_triple or "x86_64-unknown-linux-gnu"
            if not (args.linux_crypto or args.partial):
                raise SystemExit("TLS provider requires native Linux. Supply --linux-crypto or --partial")
        elif not sys.platform.startswith("linux"):
            raise SystemExit("Use Linux or a Windows cross toolchain")
        if args.target_triple and not (args.target_triple.startswith("x86_64-")
                                       and args.target_triple.endswith("linux-gnu")):
            raise SystemExit("Expected x86_64 Linux GNU target")
    negatives(args.tn, args.out)
    if args.platform == "windows":
        windows(args)
    elif args.platform == "linux":
        linux(args)


if __name__ == "__main__":
    main()
