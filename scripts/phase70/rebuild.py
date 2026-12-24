"""Reproduce the unsigned Phase 70 pair on a Windows x64 packaging host."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tomllib

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
WIN = "x86_64-pc-windows-msvc"
GNU = "x86_64-unknown-linux-gnu"
WINDOWS_PACK = "ba0e44db65315aebfedc53c8643bef74e90bc004dad79b0c96f76bba50e27df5"
LINUX_PACK = "94e3427491d5758fa087ad23853d1b37540a7c97ebdc9786f0cf534e251133b4"
ZIG_RT = "c33004180a1b8da5e83b19ceabed09cb8a59ba1364418639e480ecff1ea52393"


def digest(path):
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def output(*cmd, cwd=ROOT):
    return subprocess.check_output(cmd, cwd=cwd, text=True).strip()


def run(*cmd, **kwargs):
    print("+", *cmd, flush=True)
    subprocess.run(cmd, check=True, **kwargs)


def lsp_workspace(src, root):
    # Cargo assigns path-dependent metadata to local crates outside tools/.
    # Move only the temporary workspace boundary. Keep both source trees intact.
    run("git", "checkout-index", "--all", "--prefix=" + root.as_posix() + "/", cwd=src)
    tools = (root / "tools/Cargo.toml").read_text()
    main = (root / "Cargo.toml").read_text()
    if tomllib.loads(tools)["workspace"]["package"] != tomllib.loads(main)["workspace"]["package"]:
        raise ValueError("different workspace versions")
    tools = tools.replace('members = ["lsp", "sdk"]', 'members = ["tools/lsp", "tools/sdk"]')
    extra = main[main.index("[workspace.dependencies]"):main.index("[profile.release]")]
    (root / "Cargo.toml").write_text(tools + "\n" + extra, newline="\n")
    (root / "tools/Cargo.toml").unlink()
    shutil.copyfile(src / "tools/Cargo.lock", root / "Cargo.lock")
    # Extra workspace members add local dev-only edges to the temporary lock.
    run("cargo", "metadata", "--format-version", "1", "--offline", "--filter-platform", WIN,
        cwd=root, stdout=subprocess.DEVNULL)

    def locked(path):
        return [p for p in tomllib.loads(path.read_text())["package"] if "source" in p]

    if locked(root / "Cargo.lock") != locked(src / "tools/Cargo.lock"):
        raise ValueError("external package change")
    for target in (WIN, GNU):
        def tree(base, manifest):
            return output("cargo", "tree", "--offline", "--locked", "--manifest-path", manifest,
                          "-p", "typednative-lsp", "--target", target, "-e", "normal,build",
                          "--format", "{p} {f}", cwd=base).replace(str(base), "")

        if tree(root, "Cargo.toml") != tree(src, "tools/Cargo.toml"):
            raise ValueError("changed LSP dependency graph")


def build(src, workspace, env):
    target = src / "target"
    target.mkdir()
    cc = target / "gnu_link.exe"
    run("rustc", "--edition=2021", "-Cdebuginfo=0", "scripts/phase64/gnu_link.rs", "-o", cc, cwd=src)
    env.update(CARGO_TARGET_DIR=str(target), CARGO_BUILD_BUILD_DIR=str(target),
               CARGO_INCREMENTAL="0", TN_DISTRIBUTION="1", CARGO_NET_OFFLINE="true",
               CARGO_PROFILE_RELEASE_OPT_LEVEL="1", CARGO_PROFILE_RELEASE_STRIP="symbols",
               CARGO_TARGET_X86_64_UNKNOWN_LINUX_GNU_LINKER=str(cc),
               CC_x86_64_unknown_linux_gnu=str(cc))
    for key in ("RUSTFLAGS", "RUSTC_WRAPPER", "RUSTC_WORKSPACE_WRAPPER",
                "CARGO_BUILD_RUSTFLAGS", "TN_TEST_SDK", "TYPEDNATIVE_LSP"):
        env.pop(key, None)
    for triple in (WIN, GNU):
        for base, package, extra in (
            (src, "driver", ["--bin", "tn"]),
            (src, "tn-sdk", ["--manifest-path", "tools/Cargo.toml"]),
            (workspace, "typednative-lsp", []),
        ):
            flags = [f"--remap-path-prefix={base}=/typednative",
                     f"--remap-path-prefix={env['CARGO_HOME']}=/cargo", "-Cstrip=debuginfo"]
            if triple == WIN:
                flags.extend(["-Ctarget-feature=+crt-static", "-Clink-arg=/Brepro",
                              "-Clink-arg=/INCREMENTAL:NO"])
            env["CARGO_ENCODED_RUSTFLAGS"] = "\x1f".join(flags)
            run("cargo", "build", "--release", "--locked", "--offline", "--target", triple,
                "-p", package, *extra, cwd=base, env=env)


def package(stage, inputs, env):
    src = stage / "src"
    editor = src / "editors/vscode"
    win = src / "target" / WIN / "release"
    linux = src / "target" / GNU / "release"
    tool = inputs / "phase67/providers/sdk.zip"
    zig = inputs / "phase67/zig-linux.tar.xz"
    rt = ["--zig-runtimes", inputs / "phase68/cold/runtimes", ZIG_RT]
    providers = inputs / "phase67/assembly"
    native = stage / "windows-native"
    other = stage / "linux-native"
    dest = stage / "final"
    dest.mkdir()

    def py(script, *args):
        run(sys.executable, "-B", script, *args, cwd=src, env=env)

    py("scripts/phase65/notices.py")
    py("scripts/phase67/windows_runtime.py", win / "tn.exe", tool, native,
       "--providers", providers / "windows", WINDOWS_PACK)
    py("scripts/phase67/standalone.py", "windows", win / "tn.exe", win / "tn-sdk.exe",
       tool, stage / "windows.tar", "--providers", native, digest(native / "index"), "--candidate")
    py("scripts/phase67/linux_runtime.py", win / "tn.exe", other,
       "--providers", providers / "linux", LINUX_PACK, *rt)
    py(HERE / "linux_sdk.py", linux / "tn", linux / "tn-sdk", zig, dest / "linux.tar",
       "--providers", other, digest(other / "index"), *rt)

    run("npm.cmd", "ci", "--offline", "--ignore-scripts", "--no-audit", "--no-fund",
        cwd=editor, env=env)
    for platform, server in (("win32-x64", win / "typednative-lsp.exe"),
                             ("linux-x64", linux / "typednative-lsp")):
        run("npm.cmd", "run", "package", cwd=editor,
            env=dict(env, TN_VSIX_TARGET=platform, TYPEDNATIVE_LSP=str(server)))
    py("scripts/phase68/release.py", stage / "windows.tar", dest / "linux.tar",
       dest / "candidate", "--managers", win / "tn-sdk.exe", linux / "tn-sdk")


def reproduce(stage, inputs, rev):
    src = stage / "src"
    run("git", "clone", "--quiet", "--shared", "--no-checkout", "-c", "core.autocrlf=false", ROOT, src)
    run("git", "checkout", "-q", "--detach", rev, cwd=src)
    if output("git", "rev-parse", "HEAD", cwd=src) != rev or output("git", "status", "--porcelain", cwd=src):
        raise ValueError("unclean source checkout")
    env = dict(os.environ, TZ="UTC", SOURCE_DATE_EPOCH=output("git", "show", "-s", "--format=%ct", rev))
    workspace = stage / "workspace"
    lsp_workspace(src, workspace)
    build(src, workspace, env.copy())
    package(stage, inputs, env)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--rev", required=True, help="trusted I1 commit")
    parser.add_argument("--inputs", type=Path, default=ROOT / "target")
    parser.add_argument("--out", type=Path, required=True)
    parser.add_argument("--verify-only", action="store_true")
    parser.add_argument("--expect", type=Path, help="also require a previously reviewed report")
    args = parser.parse_args()
    rev = output("git", "rev-parse", "--verify", "--end-of-options", args.rev + "^{commit}")
    out = args.out.resolve()
    if not args.verify_only:
        if os.name != "nt" or output(os.environ["TN_GATE_ZIG"], "version") != "0.17.1":
            raise ValueError("expected Windows with Zig 0.17.1")
        out.mkdir(parents=True, exist_ok=False)
    import verify_pair
    runs = []
    for label in ("one", "independent-two"):
        stage = out / label
        if not args.verify_only:
            reproduce(stage, args.inputs.resolve(), rev)
        runs.append(verify_pair.verify(stage, rev))
    verify_pair.compare(*runs)
    if args.expect:
        verify_pair.compare(json.loads(args.expect.read_bytes()), runs[0])
    (out / "reproduced.json").write_text(json.dumps(runs[0], sort_keys=True, indent=2) + "\n",
                                         encoding="utf8", newline="\n")
    print("Identical unsigned packages", rev)


if __name__ == "__main__":
    main()
