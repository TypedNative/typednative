"""Phase 64 I2. Native release checks on Windows x64 or Linux x86-64 glibc."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile

from provider import assemble, pin
from release_cases import ROOT, DRIVER, LAYERS, fixtures
sys.path.insert(0, str(ROOT / "scripts"))
from linux_matrix import MODES, build_command

HERE = Path(__file__).resolve().parent
SYSTEM = "windows" if os.name == "nt" else "linux"
PY = [sys.executable, "-B"]


def run(*cmd, cwd=ROOT, env=None, timeout=3600):
    print("+", *cmd, flush=True)
    subprocess.run(cmd, cwd=cwd, env=env, check=True, timeout=timeout)


def prepare(tn, out):
    """Only export artifacts built in this fresh cache from the checkout."""
    for opt, profile, parent in [(0, "portable", "bundles"), (2, "asm", "bundles"),
                                 (2, "portable", "baseline")]:
        work = out / f"source-{profile}-{opt}"
        work.mkdir()
        cache = work / "rt"
        env = dict(os.environ, TN_RUNTIME_CACHE_DIR=str(cache), TN_TLS_PROFILE=profile)
        exe = work / ("probe.exe" if os.name == "nt" else "probe")
        run(tn, "build", "--backend", "llvm", f"-O{opt}", DRIVER / "phase63_crypto.tn",
            "-o", exe, env=env, cwd=work)
        run(exe, cwd=work)
        record, = (cache / "tls-provider").glob("*/complete")
        dest = out / parent / (SYSTEM + str(opt))
        digest = assemble(record.parent, dest, SYSTEM, opt, record.parent.name)
        dest.with_suffix(".pin").write_text(digest, encoding="ascii")


def provider_env(bundle):
    expected = bundle.with_suffix(".pin").read_text().strip()
    if pin(bundle) != expected:
        raise ValueError(f"provider checksum mismatch: {bundle}")
    return dict(os.environ, TN_TLS_PREBUILT_DIR=str(bundle), TN_TLS_PREBUILT_SHA256=expected)


def public(tn, bundles, out):
    cases = fixtures()
    results = {}
    for mode in MODES:
        work = out / mode
        work.mkdir()
        env = provider_env(bundles / (SYSTEM + mode[1]))
        results[mode] = []
        for case in cases:
            print(mode, case.stem, flush=True)
            exe = work / (case.stem + (".exe" if os.name == "nt" else ""))
            cmd = [*build_command(tn, None, mode), case, "-o", exe]
            run(*cmd, env=env, cwd=work)
            if case.stem == "archive_crypto":
                digest = hashlib.sha256(exe.read_bytes()).digest()
                run(*cmd, env=env, cwd=work)
                if hashlib.sha256(exe.read_bytes()).digest() != digest:
                    raise RuntimeError(f"replay changed {exe}")
            with tempfile.TemporaryDirectory(dir=work) as tmp:
                data = subprocess.check_output([exe], cwd=tmp, timeout=120, env=env)
            if data.rstrip(b"\r\n") != LAYERS.get(case.stem, "ok").encode():
                raise RuntimeError(f"{exe}: unexpected output {data!r}")
            results[mode].append(case.stem)
            exe.unlink()
        print("passed public", mode, len(cases), flush=True)
    return results


def integration(tn, bundles, baseline, out):
    # Public fixtures already own out/<mode> in a full run.
    out = out / "integration"
    for mode in MODES:
        env = provider_env(bundles / (SYSTEM + mode[1]))
        run(*PY, HERE / "isolation.py", "--tn", tn, "--out", out / mode,
            "--opt", mode[1], *(["--no-gc"] if mode.endswith("no-gc") else []), env=env)
    run(*PY, HERE / "profiles.py", "--tn", tn, "--out", out / "profiles",
        "--portable", baseline, "--asm", bundles)


def contracts(tn, bundles, out):
    run(*PY, ROOT / "scripts/test_phase63.py", "check", "--tn", tn, "--out", out / "checks")
    run("cargo", "test", "--locked", "--release", "-p", "driver", "--test", "phase63_ct")
    run("cargo", "test", "--locked", "--release", "-p", "runtime-c", "--test", "http2",
        "--test", "http_framing", "--test", "tls", "--test", "tls_configs", "--test", "tls_metrics",
        env=provider_env(bundles / (SYSTEM + "0")))
    for name in ("archive", "frames", "tar"):
        run(*PY, ROOT / f"crates/runtime-c/tests/phase63_{name}.py")
    bundle = bundles / (SYSTEM + "2")
    provider_env(bundle)
    run(*PY, HERE / "hybrid.py", bundle)


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("--tn", type=Path, required=True)
    p.add_argument("--runtime", type=Path, required=True)
    p.add_argument("--out", type=Path, required=True)
    p.add_argument("--bundles", type=Path)
    p.add_argument("--baseline", type=Path)
    p.add_argument("--guest-tn", type=Path, help="also run installed Linux and instrumented QEMU matrices")
    p.add_argument("--only", choices=("public", "integration", "contracts", "instrumented"))
    args = p.parse_args()
    if bool(args.bundles) != bool(args.baseline):
        p.error("supply both --bundles and --baseline, or neither for fresh source builds")
    if args.guest_tn and (args.only or not args.bundles or SYSTEM != "windows"):
        p.error("--guest-tn needs the full Windows gate and pinned bundles for both systems")
    if not __debug__ or os.getenv("PYTHONOPTIMIZE"):
        p.error("interoperability checks require Python assertions")
    out = args.out.resolve()
    out.mkdir(parents=True, exist_ok=False)
    tn = args.tn.resolve(strict=True)
    runtime = args.runtime.resolve(strict=True)
    for key in ("TN_TLS_PROVIDER_DIR", "TN_TLS_PREBUILT_DIR", "TN_TLS_PREBUILT_SHA256", "TN_TLS_PROFILE"):
        os.environ.pop(key, None)
    os.environ["TN_RUNTIME_CACHE_DIR"] = str(out / "runtime")
    if not args.bundles:
        prepare(tn, out)
    bundles = (args.bundles or out / "bundles").resolve()
    baseline = (args.baseline or out / "baseline").resolve()
    report = {"platform": SYSTEM, "compiler": hashlib.sha256(tn.read_bytes()).hexdigest(),
              "scope": args.only or "all", "modes": MODES}
    report["providers"] = {
        str(bundle.name) + "-" + profile: provider_env(bundle)["TN_TLS_PREBUILT_SHA256"]
        for bundle, profile in ((bundles / (SYSTEM + "0"), "public"),
                                (bundles / (SYSTEM + "2"), "public"),
                                (baseline / (SYSTEM + "2"), "portable"))
    }
    if args.only in (None, "public"):
        report["public"] = public(tn, bundles, out)
    if args.only in (None, "contracts"):
        contracts(tn, bundles, out)
    if args.only in (None, "integration"):
        integration(tn, bundles, baseline, out)
    if args.only in (None, "instrumented"):
        run(*PY, HERE / "native_tests.py", "--tn", tn, "--runtime", runtime,
            "--bundles", bundles, "--out", out / "native", "--i10", "--release")
    if args.guest_tn:
        guest = args.guest_tn.resolve(strict=True)
        run(*PY, HERE / "installed.py", "--release", "--tn", guest, "--bundles", bundles,
            timeout=14400)
        run(*PY, HERE / "native_tests.py", "--linux", "--tn", tn, "--runtime", runtime,
            "--bundles", bundles, "--out", out / "linux-native", "--i10", "--release")
        report["guest"] = {"platform": "linux", "compiler": hashlib.sha256(guest.read_bytes()).hexdigest()}
    (out / "passed.json").write_text(json.dumps(report, indent=2) + "\n")
    print("passed", SYSTEM, report["scope"])


if __name__ == "__main__":
    main()
