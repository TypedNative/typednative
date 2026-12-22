"""Run the Phase 51 driver suites and std.cli in each LLVM profile."""

import argparse
import json
import os
from pathlib import Path
import subprocess
import tempfile

from linux_matrix import DRIVER, MODES, ROOT
from qemu_linux import DEFAULT_HOME, boot_image, guest_command

SUPPORT = ROOT / "scripts/phase51"
CLI = ROOT / "tests/layers/std_cli_parser.tn"
NATIVE = ("os_files", "os_links", "os_pipe", "os_process", "os_reopen", "os_signal",
          "os_spawn", "os_watch", "process_env", "async_runtime", "async_events")


def artifacts(suites, flags):
    tests = [arg for s in suites for arg in ("--test", s)]
    result = subprocess.run(["cargo", "test", "--locked", "--no-run", "-p", "driver",
                             "--message-format=json-render-diagnostics", *flags, *tests],
                            cwd=ROOT, check=True, stdout=subprocess.PIPE, encoding="utf-8")
    paths = {}
    for line in result.stdout.splitlines():
        row = json.loads(line)
        if row.get("reason") == "compiler-artifact" and row.get("executable"):
            paths[row["target"]["name"]] = Path(row["executable"])
    if missing := {"tn", *suites} - paths.keys():
        raise RuntimeError(f"Missing Cargo artifacts: {sorted(missing)}")
    return paths


def guest(args, profiles, suites, paths, tmp):
    home = args.home.resolve()
    packages = sorted((home / "net-gate/ubuntu/packages").glob("*.deb"))
    if not packages:
        raise FileNotFoundError(f"Missing Ubuntu Clang packages in {home}/net-gate/ubuntu/packages")
    files = [paths["tn"], *(paths[s] for s in suites), *packages]
    for src in (SUPPORT / "run.sh", SUPPORT / "profile.sh", CLI, CLI.with_suffix(".expected")):
        dest = tmp / src.name
        dest.write_bytes(src.read_bytes().replace(b"\r\n", b"\n"))
        files.append(dest)
    if args.stress:
        (tmp / "stress").touch()
        files.append(tmp / "stress")
    with boot_image(home, files) as image:
        cmd = guest_command(home, image, " ".join(profiles), memory=4096, cpus=6)
        log = tmp / "guest.log"
        print(f"Linux guest log: {log}", flush=True)
        with log.open("wb") as output:
            process = subprocess.run(cmd, stdin=subprocess.DEVNULL, stdout=output,
                                     stderr=subprocess.STDOUT, timeout=18000)
    lines = log.read_text(encoding="utf-8", errors="replace").splitlines()
    print("\n".join(lines), flush=True)
    process.check_returncode()
    labels = ["./" + s for s in suites] + ["std_cli_parser"]
    if args.stress:
        labels.append("stress")
    for profile in profiles:
        ok = sorted(s for s in lines if s.startswith(f"ok {profile} "))
        expected = sorted(f"ok {profile} {label}" for label in labels)
        if ok != expected:
            raise RuntimeError(f"Incomplete {profile}: {sorted(set(expected) - set(ok))}")
    markers = [s for s in lines if s.startswith(("passed ", "TN_VM_EXIT="))]
    if markers != [*(f"passed {p}" for p in profiles), "TN_VM_EXIT=0"]:
        raise RuntimeError(f"Incomplete Linux matrix: {markers}")


def host(args, profiles, suites, paths, tmp, flags):
    native = [arg for s in NATIVE for arg in ("--test", s)]
    subprocess.run(["cargo", "test", "--locked", "-p", "runtime-c", *flags, *native],
                   cwd=ROOT, check=True)
    if os.name == "nt":
        wrapper = tmp / "profile.cmd"
        wrapper.write_text('@"%TN_PHASE51_TN%" %* --backend llvm %TN_PHASE51_OPT% %TN_PHASE51_GC%\n',
                           encoding="ascii")
    else:
        wrapper = tmp / "profile.sh"
        wrapper.write_bytes((SUPPORT / "profile.sh").read_bytes().replace(b"\r\n", b"\n"))
        wrapper.chmod(0o700)
    expected = CLI.with_suffix(".expected").read_bytes().replace(b"\r\n", b"\n")
    # cmd's mklink /J interprets forward slashes as option prefixes.
    scratch = Path(os.environ.get("TN_TEST_SCRATCH") or tmp / "scratch").resolve()
    failed = []
    for profile in profiles:
        opt, mode = profile.split("-", 1)
        env = dict(os.environ, TN_TEST_SCRATCH=str(scratch), TN_TEST_TN=str(wrapper), TN_PHASE51_TN=str(paths["tn"]),
                   TN_PHASE51_MODE=mode, TN_PHASE51_OPT="-" + opt,
                   TN_PHASE51_GC="--no-gc" if mode == "no-gc" else "")
        env.pop("TN_STD_CLI_FIXTURE_UNSET", None)
        for suite in suites:
            print(f"running {profile} {suite}", flush=True)
            result = subprocess.run([paths[suite], "--test-threads=1"], cwd=ROOT, env=env,
                                    timeout=600)
            if result.returncode:
                failed.append((profile, suite))
        if args.stress:
            subprocess.run([paths["os_process"], "--ignored", "--exact", "process_stress"],
                           cwd=ROOT, env=env, timeout=600, check=True)
        print(f"running {profile} std_cli_parser", flush=True)
        exe = tmp / ("cli.exe" if os.name == "nt" else "cli")
        subprocess.run([wrapper, "build", CLI, "-o", exe], cwd=tmp,
                       env=env, check=True, timeout=300)
        actual = subprocess.check_output([exe], cwd=tmp, env=env, timeout=30)
        if actual.replace(b"\r\n", b"\n") != expected:
            raise RuntimeError(f"Unexpected std_cli_parser output for {profile}: {actual!r}")
        if not any(p == profile for p, _ in failed):
            print(f"passed {profile}", flush=True)
    if failed:
        raise RuntimeError(f"Failed Phase 51 suites: {failed}")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--stress", action="store_true", help="also run the long process stress test")
    parser.add_argument("--mode", choices=("gc", "no-gc"))
    parser.add_argument("--opt", choices=("O0", "O2"))
    parser.add_argument("--release", action="store_true", help="use release Cargo artifacts")
    parser.add_argument("--qemu", action="store_true", help="run the Linux GNU drivers in QEMU")
    parser.add_argument("--home", type=Path, default=os.getenv("TN_VM_HOME", DEFAULT_HOME))
    args = parser.parse_args()
    suites = sorted(p.stem for p in DRIVER.glob("os_*.rs"))
    if len(suites) < 19:
        raise RuntimeError("Incomplete Phase 51 driver suite")
    profiles = [p for p in MODES if args.mode in (None, p.split("-", 1)[1])
                and args.opt in (None, p.split("-", 1)[0])]
    flags = ["--release"] if args.release else []
    if args.qemu:
        flags += ["--target", "x86_64-unknown-linux-gnu"]
    paths = artifacts(suites, flags)
    with tempfile.TemporaryDirectory(prefix="phase51-", dir=paths["tn"].parent) as tmp:
        if args.qemu:
            guest(args, profiles, suites, paths, Path(tmp))
        else:
            host(args, profiles, suites, paths, Path(tmp), flags)


if __name__ == "__main__":
    main()
