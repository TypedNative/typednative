"""Run I3 in a new Windows prefix without modifying the account PATH."""
import argparse
import json
import os
from pathlib import Path
import shutil
import subprocess
import tempfile

HERE = Path(__file__).resolve().parent


def require(ok, message):
    if not ok:
        raise RuntimeError(message)


def environment(work):
    # Never inherit a developer shell for the standalone SDK.
    env = {k: v for k, v in os.environ.items() if k in {
        "SYSTEMROOT", "SYSTEMDRIVE", "WINDIR", "COMSPEC", "PATHEXT", "NUMBER_OF_PROCESSORS",
        "PROCESSOR_ARCHITECTURE", "OS", "USERNAME"}}
    system = Path(env["SYSTEMROOT"])
    env.update(PATH=os.pathsep.join(map(str, [system / "System32", system])),
               TEMP=str(work), TMP=str(work), USERPROFILE=str(work), HOME=str(work),
               LOCALAPPDATA=str(work), APPDATA=str(work), TN_DAEMON="0",
               TN_INCR_DIR=str(work / "inc"), TN_RUNTIME_CACHE_DIR=str(work / "rt"))
    for name in ("clang", "cl", "gcc", "link", "zig", "git", "minisign", "code", "python"):
        require(not shutil.which(name, path=env["PATH"]), "unexpected host tool " + name)
    return env


def lifecycle(trial, legacy, work, dap):
    from rehearsal import trial_report, check_files, verify_legacy

    current = trial / "test-only"
    check_files(current, trial_report(current))
    verify_legacy(legacy)
    exercise(current, legacy, work, trial / "test-manager.exe", current, dap,
             original=current / "tn-sdk-0.0.2-windows-x64.exe")


def exercise(current, legacy, work, manager, untrusted, dap=None, *, original=None,
             prepare_legacy=None):
    """Share the same assertions between the local rehearsal and the offline VM."""
    prefix = work / "managed sdk"
    original = original or manager
    tn = prefix / "sdk/bin/tn.exe"
    clean = environment(work)
    developer = dict(os.environ, TN_DAEMON="0", TN_INCR_DIR=str(work / "legacy-incr"),
                     TN_RUNTIME_CACHE_DIR=str(work / "legacy-rt"))

    def cmd(*args, cwd=work, env=clean, error=None):
        result = subprocess.run(args, cwd=cwd, env=env, capture_output=True, timeout=300,
                                text=True, encoding="utf8", errors="replace")
        if result.returncode != (2 if error else 0) or error and error not in result.stderr:
            raise RuntimeError((args, result.returncode, result.stdout, result.stderr))
        return result.stdout.strip()

    def version(value, installed):
        env = developer if value == "0.0.1" else clean
        require(cmd(tn, "--version", env=env) == "tn " + value, "wrong compiler")
        state = json.loads(cmd(tn, "sdk", "list", "--json"))
        require(state["active"] == state["selected"] == value and
                sorted(state["installed"]) == installed, state)

    def matrix(phase):
        rollback = phase == "rollback"
        env = developer if rollback else clean
        require(json.loads(cmd(tn, "doctor", "--json", env=env))["ok"], "doctor failed")
        project = work / phase
        if not rollback:
            cmd(tn, "init", phase)
            cmd(tn, "check", cwd=project)
            require("1 passed, 0 failed" in cmd(tn, "test", cwd=project), "template test failed")
        hits = set()
        for opt in ("-O0", "-O2"):
            for mode, flags in (("gc", []), ("owned", ["--no-gc"])):
                cache = work / f"inc-{phase}-{opt}-{mode}"
                settings = dict(env, TN_NATIVE_LOG="1", TN_INCR_DIR=str(cache))
                binary = work / f"{phase}-{mode}-{opt}.exe"
                source = [HERE.parent / "phase67/runtime.tn"] if rollback else []
                cwd = work if rollback else project
                build = subprocess.run([tn, "build", *source, opt, *flags, "-o", binary],
                                       cwd=cwd, env=settings, capture_output=True, timeout=300)
                require(build.returncode == 0, build.stderr[-2048:])
                expected = "ok" if rollback else "Hello, TypedNative"
                require(cmd(binary, env=env) == expected, "unexpected program output")
                if not rollback:
                    runtime = {line for line in build.stderr.splitlines()
                               if line.startswith(b"native-pack hit object-")}
                    if not runtime:
                        print("runtime trace", build.stderr[-1024:], flush=True)
                    hits.update(runtime)
                    require(cmd(tn, "run", opt, *flags, env=settings, cwd=cwd) == expected,
                            "unexpected tn run output")
                print("I3", phase, opt, mode, flush=True)
        if not rollback:
            require(len(hits) == 4, f"missing distinct precompiled runtime hits: {hits}")

    new = ["--version", "0.0.2", "--offline", current, "--prefix", prefix]
    cmd(original, "install", "--version", "0.0.2", "--offline", untrusted,
        "--prefix", prefix, "--no-path", error="invalid Minisign signature")
    require(not prefix.exists(), "untrusted install left a prefix")
    cmd(manager, "install", *new, "--no-path")
    version("0.0.2", ["0.0.2"])
    matrix("clean")
    cmd(manager, "uninstall", "--prefix", prefix)
    require(not prefix.exists(), "clean uninstall failed")

    if prepare_legacy:
        prepare_legacy(developer)

    # Recreate only the old receipt format. Keep the authenticated v0.0.1 tree.
    cmd(original, "install", "--version", "0.0.1", "--offline", legacy, "--prefix", prefix,
        "--no-path", env=developer)
    version("0.0.1", ["0.0.1"])
    previous = work / "previous"
    prefix.rename(previous)
    old = previous / "versions/0.0.1"
    prefix.mkdir()
    (old / "sdk").rename(prefix / "sdk")
    receipt = json.loads((old / "receipt.json").read_bytes())
    receipt.update(prefix=str(prefix), path=False)
    record = prefix / "receipt.json"
    record.write_text(json.dumps(receipt))
    bad = work / "bad"
    bad.mkdir()
    for name in ("SHA256SUMS", "SHA256SUMS.minisig", "verified.json"):
        shutil.copyfile(current / name, bad / name)
    shutil.copyfile(legacy / "v0.0.1.tag", bad / "v0.0.2.tag")
    cmd(manager, "update", "--prefix", prefix, "--version", "0.0.2", "--offline", bad,
        error="invalid SSH signature")
    require(json.loads(record.read_bytes()) == receipt and cmd(tn, "--version", env=developer) == "tn 0.0.1",
            "interrupted upgrade modified original install")
    cmd(manager, "update", *new)
    both = ["0.0.1", "0.0.2"]
    version("0.0.2", both)
    matrix("upgraded")
    cmd(tn, "sdk", "uninstall", "0.0.2", error="cannot remove active SDK")
    cmd(tn, "sdk", "update", "0.0.1", "--offline", legacy, error="refusing downgrade")
    version("0.0.2", both)
    cmd(tn, "sdk", "use", "0.0.1")
    version("0.0.1", both)
    require(cmd(tn, "+0.0.2", "--version") == "tn 0.0.2", "explicit version selection")
    matrix("rollback")
    cmd(tn, "sdk", "update", "0.0.2", "--offline", current)
    version("0.0.2", both)
    cmd(tn, "sdk", "uninstall", "0.0.1")
    version("0.0.2", ["0.0.2"])
    if dap:
        from rebuild import run

        run("pwsh", "-NoProfile", "-File", HERE.parent / "phase69/test_editor.ps1",
            "-Compiler", tn, "-Offline", current, "-DebuggerPath", dap, timeout=360)
    cmd(manager, "uninstall", "--prefix", prefix)
    require(not prefix.exists(), "upgrade uninstall failed")
    print("TN_I3_PASS")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("trial", type=Path)
    parser.add_argument("legacy", type=Path)
    parser.add_argument("--dap", type=Path, help="also run the installed desktop VSIX journey")
    args = parser.parse_args()
    if os.name != "nt":
        parser.error("use lifecycle_linux.py for the glibc guest")
    with tempfile.TemporaryDirectory(prefix="tn-i3-") as tmp:
        lifecycle(args.trial.resolve(), args.legacy.resolve(), Path(tmp), args.dap)
