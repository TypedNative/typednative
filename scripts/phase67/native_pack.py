"""Create an optional native companion and measure builds with fresh project caches."""
import argparse
from contextlib import contextmanager
import hashlib
import os
from pathlib import Path
import re
import shutil
import statistics
import subprocess
import tempfile
import time


@contextmanager
def scratch(parent):
    # Windows can briefly retain an open cache directory after the linker exits.
    path = Path(tempfile.mkdtemp(dir=parent))
    try:
        yield path
    finally:
        for attempt in range(6):
            try:
                shutil.rmtree(path)
                break
            except OSError as err:
                if attempt == 5 or getattr(err, "winerror", None) not in (5, 32, 145):
                    raise
                time.sleep(0.05 * 2**attempt)


def publish(log, dest):
    entries = {}
    for line in log.read_text(encoding="utf8").splitlines():
        key, pin, source = line.split("\t")
        if not re.fullmatch(r"(?:object|cares|tls-asm|tls-portable)-[a-f0-9]{64}(?:\.o)?", key):
            raise ValueError(key)
        if not re.fullmatch("[a-f0-9]{64}", pin):
            raise ValueError(pin)
        if key in entries:
            if entries[key] != pin:
                raise ValueError(f"conflicting artifact {key}")
            continue
        entries[key] = pin
        path = Path(source)
        if path.is_dir():
            shutil.copytree(path, dest / key)
        else:
            shutil.copyfile(path, dest / key)
    if not entries:
        raise RuntimeError("empty native companion")
    data = "".join(f"{k} {v}\n" for k, v in sorted(entries.items())).encode()
    (dest / "index").write_bytes(data)
    return hashlib.sha256(data).hexdigest()


def build(args, work, env, source, opt, gc, stage):
    with scratch(work) as tmp:
        out = Path(tmp) / ("app.exe" if os.name == "nt" else "app")
        cmd = [args.tn, "build", source, f"-O{opt}", "-o", out]
        if not gc:
            cmd.append("--no-gc")
        if args.driver:
            cmd.extend(["--toolchain", args.driver])
        if args.target:
            cmd.extend(["--target-triple", args.target])
        start = time.perf_counter()
        run = subprocess.run(cmd, env=dict(env, TN_INCR_DIR=str(Path(tmp) / "incr")),
                             cwd=tmp, capture_output=True, timeout=3600)
        elapsed = time.perf_counter() - start
        if run.returncode:
            raise RuntimeError(run.stderr.decode(errors="replace")[-1800:])
        if stage in ("packed", "installed") and (b"native-pack hit object-" not in run.stderr or
                                  b"native-pack miss object-" in run.stderr):
            raise RuntimeError(run.stderr.decode(errors="replace")[-1800:])
        if stage == "installed" and source.name == "distribution.tn":
            if any(b"native-pack hit " + kind not in run.stderr for kind in (b"tls-", b"cares-")):
                raise RuntimeError(run.stderr.decode(errors="replace")[-1800:])
        if not args.target:
            output = subprocess.check_output([out], cwd=tmp, env=env, timeout=120).strip()
            if output != b"ok":
                raise ValueError((source, output))
        print(stage, source.name, opt, "gc" if gc else "owned", round(elapsed, 4), flush=True)
        return elapsed


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("tn", type=Path)
    parser.add_argument("dest", type=Path, help="new directory for a trusted local build")
    parser.add_argument("sources", nargs="+", type=Path, help="smoke fixtures printing ok")
    parser.add_argument("--target", help="cross build only, validate separately on target")
    parser.add_argument("--driver", choices=["clang", "zig", "llvm-mingw"])
    parser.add_argument("--tls", type=Path, help="optional trusted Phase 63 TLS bundles")
    parser.add_argument("--samples", type=int, default=1)
    parser.add_argument("--validate-sdk", type=Path, help="replay via an installed SDK using this source root")
    args = parser.parse_args()
    if args.validate_sdk and (args.driver or args.target or args.samples != 1):
        parser.error("SDK validation requires a native default toolchain and one sample")
    args.tn = args.tn.resolve(strict=True)
    args.dest = args.dest.resolve()
    if args.samples < 1 or args.dest.exists():
        parser.error("positive sample count and new destination required")
    args.dest.parent.mkdir(parents=True, exist_ok=True)
    env = dict(os.environ, TN_DAEMON="0", TN_RUNTIME_CACHE="1", TN_NATIVE_LOG="1")
    for k in ("TN_NATIVE_DIR", "TN_NATIVE_SHA256", "TN_NATIVE_RECORD",
              "TN_TLS_PREBUILT_DIR", "TN_TLS_PREBUILT_SHA256"):
        env.pop(k, None)
    cases = [(p.resolve(strict=True), o, g) for p in args.sources for o in (0, 2) for g in (True, False)]
    with scratch(args.dest.parent) as folder:
        work = Path(folder)
        stage = work / "package"
        stage.mkdir()
        log = work / "record"
        log.touch()
        rt = Path(env.get("TN_RUNTIME_CACHE_DIR", work / "rt")).resolve()
        for source, opt, gc in cases:
            record = dict(env, TN_NATIVE_RECORD=str(log), TN_RUNTIME_CACHE_DIR=str(rt))
            if args.tls:
                tls = args.tls.resolve() / (("windows" if os.name == "nt" else "linux") + str(opt))
                record.update(TN_TLS_PREBUILT_DIR=str(tls),
                              TN_TLS_PREBUILT_SHA256=tls.with_suffix(".pin").read_text().strip())
            build(args, work, record, source, opt, gc, "record")
        pin = publish(log, stage)
        if args.validate_sdk:
            from sdk_native import validate
            validate(args.validate_sdk, args.tn, stage, pin, work)
            stage.rename(args.dest)
            print("TN_NATIVE_SHA256", pin)
            return
        for source, opt, gc in cases:
            samples = []
            for _ in range(args.samples):
                with scratch(work) as cache:
                    packed = dict(env, TN_NATIVE_DIR=str(stage), TN_NATIVE_SHA256=pin,
                                  TN_RUNTIME_CACHE_DIR=str(cache), TN_TLS_PERL="missing-perl",
                                  TN_TLS_MAKE="missing-make")
                    samples.append(build(args, work, packed, source, opt, gc, "packed"))
                    if list(Path(cache).rglob("*.o")) or list(Path(cache).rglob("libcares.a")):
                        raise ValueError("unexpected source build")
            print("median", source.name, opt, gc, statistics.median(samples), flush=True)
        stage.rename(args.dest)
        print("TN_NATIVE_DIR", args.dest)
        print("TN_NATIVE_SHA256", pin)


if __name__ == "__main__":
    main()
