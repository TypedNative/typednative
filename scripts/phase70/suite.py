"""Native release checks for a trusted checkout. No publishing or developer profile edits."""
import argparse
import os
from pathlib import Path
import subprocess
import sys
import tempfile

HOST = "x86_64-pc-windows-msvc" if os.name == "nt" else "x86_64-unknown-linux-gnu"

ROOT = Path(__file__).resolve().parents[2]
EDITOR = ROOT / "editors/vscode"
NPM = "npm.cmd" if os.name == "nt" else "npm"
EXE = ".exe" if os.name == "nt" else ""
TOOLS = ["--manifest-path", "tools/Cargo.toml", "--target-dir", "tools/target"]


def run(*args, cwd=ROOT, env=None):
    print("+", *args, flush=True)
    subprocess.run(args, cwd=cwd, env=env, check=True)


def legacy_release(directory):
    # The manager verifies the SSH tag, signed checksums and archive before use.
    directory.mkdir()
    tag = subprocess.check_output(["git", "cat-file", "tag", "refs/tags/v0.0.1"], cwd=ROOT)
    (directory / "v0.0.1.tag").write_bytes(tag)
    url = "https://github.com/TypedNative/typednative/releases/download/v0.0.1"
    for name in ("SHA256SUMS.minisig", "SHA256SUMS", "verified.json", f"tn-0.0.1-{HOST}.tar"):
        run("curl", "--fail", "--location", "--retry", "3", "--output", directory / name,
            f"{url}/{name}")
    return directory


def editor(compiler, manager, prefix, offline):
    # Use the current manager to authenticate the older public SDK. Keep the
    # installation in a temporary prefix and leave the user PATH intact.
    run(manager, "install", "--version", "0.0.1", "--prefix", prefix, "--no-path", "--offline", offline)
    try:
        env = dict(os.environ, TN_TEST_SDK=str(compiler),
                   TN_TEST_MANAGER=str(prefix / "sdk/bin" / ("tn" + EXE)),
                   TN_TEST_LEGACY_SDK=str(prefix / "versions/0.0.1/sdk/bin" / ("tn" + EXE)))
        env.pop("TN_TEST_STANDALONE", None)
        run(NPM, "test", cwd=EDITOR, env=env)
    finally:
        run(manager, "uninstall", "--prefix", prefix)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--legacy-offline", type=Path, help="signed v0.0.1 directory including tag")
    parser.add_argument("--suite", choices=["all", "compiler", "tools"], default="all",
                        help="CI runs the two independent halves on separate workers")
    args = parser.parse_args()
    os.environ["TN_DAEMON"] = "0"
    if args.suite == "tools":
        run("cargo", "build", "--locked", "-p", "driver", "--bin", "tn")
        tools(args.legacy_offline)
        return
    for name in ("clang", "opt"):
        version = subprocess.check_output([name, "--version"], text=True)
        if "version 22." not in version:
            raise RuntimeError(f"Expected LLVM 22 for {name}")
    run("cargo", "fmt", "--all", "--", "--check")
    run("cargo", "check", "--locked", "--workspace", "--all-targets")
    run("cargo", "clippy", "--locked", "--workspace", "--all-targets", "--all-features",
        "--", "-D", "warnings")
    run("cargo", "build", "--locked", "-p", "codegen-c", "-p", "driver")
    # Still collect corpus results if a workspace test fails.
    workspace = subprocess.run(["cargo", "test", "--locked", "--workspace", "--no-fail-fast"], cwd=ROOT)
    compiler = Path(os.environ.get("CARGO_TARGET_DIR", ROOT / "target")).resolve() / "debug" / ("tn" + EXE)
    with tempfile.TemporaryDirectory() as tmp:
        work = Path(tmp)
        # Some fixtures dump generated IR. Avoid saturating the Actions log.
        with (work / "corpus.log").open("wb") as out:
            result = subprocess.run([compiler, "test", "tests"], cwd=ROOT, stdout=out)
        print((work / "corpus.log").read_bytes()[-2048:].decode(errors="replace"), flush=True)
        result.check_returncode()
    workspace.check_returncode()
    if args.suite == "all":
        tools(args.legacy_offline)


def tools(legacy_offline):
    compiler = Path(os.environ.get("CARGO_TARGET_DIR", ROOT / "target")).resolve() / "debug" / ("tn" + EXE)
    with tempfile.TemporaryDirectory() as tmp:
        work = Path(tmp)
        run("cargo", "test", *TOOLS, "--locked", "--workspace", "--release", "--no-fail-fast")
        run("cargo", "build", *TOOLS, "--locked", "-p", "tn-sdk", "--release")
        manager = ROOT / "tools/target/release" / ("tn-sdk" + EXE)
        run(sys.executable, "-B", "scripts/phase66/first_steps.py", "--tn", compiler)
        sys.path.insert(0, str(ROOT / "scripts/phase67"))
        from standalone import cargo_inventory
        packages, _ = cargo_inventory(HOST)
        print(f"Checked {len(packages)} SDK manager dependencies for {HOST}", flush=True)
        offline = legacy_offline or legacy_release(work / "signed")
        run(sys.executable, "-B", "scripts/phase67/test_manager.py", manager, offline)
        editor(compiler, manager, work / "legacy sdk", offline)


if __name__ == "__main__":
    main()
