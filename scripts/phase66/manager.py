"""Versioned SDK launcher and administrative commands for an installed prefix."""
import json
import os
from pathlib import Path
import re
import sys

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
EXE = "tn.exe" if os.name == "nt" else "tn"
VERSION = r"(?:0|[1-9][0-9]*)\.(?:0|[1-9][0-9]*)\.(?:0|[1-9][0-9]*)"


def exact(value):
    if not isinstance(value, str) or not re.fullmatch(VERSION, value):
        raise ValueError("expected an exact SDK version X.Y.Z")
    return value


def compiler(prefix, version):
    return prefix / "versions" / exact(version) / "sdk/bin" / EXE


def active(prefix):
    return exact((prefix / "active").read_text(encoding="ascii").strip())


def project_version(start):
    for directory in (start, *start.parents):
        manifest = directory / "package.tn.json"
        if manifest.is_file():
            data = json.loads(manifest.read_bytes())
            if not isinstance(data, dict):
                raise ValueError(f"invalid package: {manifest}")
            if "sdk" in data:
                return exact(data["sdk"])
            requirement = data.get("compiler")
            if isinstance(requirement, str):
                match = re.fullmatch(r"\s*={0,2}\s*(" + VERSION + r")\s*", requirement)
                if match:
                    return match[1]
            break
    return None


def selection(prefix, args):
    if args and args[0].startswith("+"):
        return exact(args[0][1:]), "explicit"
    start = Path.cwd()
    if args and args[0] in ("check", "build", "run", "test", "fmt", "lint"):
        for arg in args[1:]:
            if arg == "--":
                break
            if arg.endswith(".tn") and Path(arg).is_file():
                start = Path(arg).resolve().parent
                break
    pinned = project_version(start)
    return (pinned, "project") if pinned else (active(prefix), "global")


def native_bin(prefix):
    return prefix / "manager/native/bin"


def native_path(prefix):
    directory = native_bin(prefix)
    path = os.environ.get("PATH", "")
    if not directory.parent.exists():
        return path
    clang = directory / ("clang.exe" if os.name == "nt" else "clang")
    if not clang.is_file():
        raise ValueError("incomplete local Clang installation")
    return str(directory) + os.pathsep + path


def launch(prefix, args):
    if args in (["--help"], ["-h"]):
        print("Managed launcher: tn [+X.Y.Z] COMMAND or tn sdk --help", flush=True)
    if args[:1] == ["sdk"]:
        return commands(prefix, args[1:])
    os.environ["PATH"] = native_path(prefix)
    version, reason = selection(prefix, args)
    if reason == "explicit":
        args = args[1:]
    binary = compiler(prefix, version)
    if not binary.is_file():
        raise ValueError(f"missing SDK {version}. Run tn sdk install {version}")
    if args[:1] == ["doctor"]:
        if "--json" not in args:
            print(f"SDK {version} ({reason}): {binary}", flush=True)
        # The first release has no doctor. Keep the native compiler probe
        # isolated from project metadata and never execute its output.
        if version == "0.0.1":
            import shutil
            import subprocess
            import tempfile
            import sdk
            with tempfile.TemporaryDirectory() as tmp:
                work = Path(tmp)
                if b"doctor " not in subprocess.check_output([binary, "--help"], cwd=work):
                    if any(flag not in ("--verbose", "--json") for flag in args[1:]):
                        raise ValueError("usage: tn doctor [--verbose] [--json]")
                    (work / "probe.tn").write_text("function main(): void {}\n")
                    result = subprocess.run([binary, "build", "probe.tn", "-o", "probe.exe"],
                                            cwd=work, capture_output=True, env=dict(os.environ,
                                            TN_DAEMON="0", TN_RUNTIME_CACHE_DIR=str(work / "rt")))
                    ok = result.returncode == 0 and (work / "probe.exe").is_file()
                    error = None if ok else result.stderr.decode(errors="replace") or "Build failed"
                    if "--json" in args:
                        print(json.dumps(dict(version=version, host=sdk.target(), ok=ok,
                            clang=shutil.which("clang"), lldb_dap=shutil.which("lldb-dap"),
                            error=error, help=None, source=reason, legacy=True)))
                    else:
                        print("Legacy SDK: native compilation succeeded" if ok else error)
                    return 0 if ok else 1
    if os.name != "nt":
        os.execv(binary, [str(binary), *args])
    import subprocess
    return subprocess.call([binary, *args])


def installed(prefix):
    return sorted((exact(p.name) for p in (prefix / "versions").iterdir()),
                  key=lambda v: tuple(map(int, v.split("."))))


def verify(prefix, version):
    import sdk
    root = compiler(prefix, version).parents[2]
    for directory in [prefix / "versions", root, root / "receipt.json"]:
        sdk.check_entry(directory)
    if {p.name for p in root.iterdir()} != {"receipt.json", "sdk"}:
        raise ValueError(f"unexpected files in {root}")
    record = json.loads((root / "receipt.json").read_bytes())
    if record["tag"] != "v" + version:
        raise ValueError("receipt version mismatch")
    sdk.checked(root / "sdk", record["manifest"])
    return record


def select(prefix, version):
    import tempfile
    with tempfile.NamedTemporaryFile(dir=prefix, delete=False) as stream:
        stream.write((exact(version) + "\n").encode("ascii"))
    temp = Path(stream.name)
    try:
        temp.replace(prefix / "active")
    finally:
        temp.unlink(missing_ok=True)


def install_version(prefix, requested, offline, update=False, initial=False):
    import hashlib
    import releases
    import sdk
    import tempfile
    if offline and requested == "latest":
        raise ValueError("offline installation requires an exact version")
    tag = releases.newest() if requested == "latest" else "v" + exact(requested)
    version = tag[1:]
    if update and releases.version(tag) < releases.version("v" + active(prefix)):
        raise ValueError("refusing to downgrade. Use tn sdk use instead")
    host = sdk.target()
    dest = prefix / "versions" / version
    sdk.check_entry(dest.parent)
    with tempfile.TemporaryDirectory(dir=prefix.parent, prefix=".tn-download-") as tmp:
        work = Path(tmp)
        name, info, revision = releases.release(work, tag, host, offline)
        record = dict(tag=tag, revision=revision, manifest=info["manifest"])
        if os.path.lexists(dest):
            if verify(prefix, version) != record:
                raise ValueError("release changed under the same tag")
        else:
            archive = releases.archive(work, tag, name, offline)
            stage = work / "new"
            raw = sdk.unpack(archive, info["tar"], stage / "sdk")
            if hashlib.sha256(raw).hexdigest() != record["manifest"]:
                raise ValueError("unsigned SDK manifest")
            sdk.check_binary(stage / "sdk" / sdk.TN, tag, work)
            (stage / "receipt.json").write_text(json.dumps(record), encoding="utf8")
            stage.rename(dest)
        if update or initial:
            select(prefix, version)
    print("Installed", version)
    return version


def commands(prefix, args):
    import argparse
    import sdk
    import releases
    import tempfile
    parser = argparse.ArgumentParser(prog="tn sdk")
    sub = parser.add_subparsers(dest="action", required=True)
    sub.add_parser("list").add_argument("--json", action="store_true")
    sub.add_parser("available")
    for action in ("install", "update", "use", "uninstall"):
        cmd = sub.add_parser(action)
        if action == "update":
            cmd.add_argument("version", nargs="?", default="latest")
        else:
            cmd.add_argument("version")
        if action in ("install", "update"):
            cmd.add_argument("--offline", type=Path)
    opts = parser.parse_args(args)
    if opts.action == "available":
        print("\n".join(tag[1:] for tag in releases.available()))
        return 0
    if opts.action == "list":
        versions = installed(prefix)
        current = active(prefix)
        chosen, source = selection(prefix, [])
        if opts.json:
            print(json.dumps(dict(installed=versions, active=current, selected=chosen, source=source)))
        else:
            for version in versions:
                print(version, "active" if current == version else "installed")
            print(f"Selected: {chosen} ({source})")
        return 0
    if opts.action in ("use", "uninstall") or opts.version != "latest":
        exact(opts.version)
    with sdk.exclusive(prefix):
        sdk.check_entry(prefix)
        sdk.check_entry(prefix / "versions")
        if opts.action in ("install", "update"):
            install_version(prefix, opts.version, opts.offline, update=opts.action == "update")
        else:
            version = exact(opts.version)
            if version not in installed(prefix):
                raise ValueError(f"run tn sdk install {version} first")
            verify(prefix, version)
            if opts.action == "use":
                select(prefix, version)
                print("Active SDK:", version)
            else:
                if active(prefix) == version:
                    raise ValueError("select another SDK before removing the active version")
                path = prefix / "versions" / version
                with tempfile.TemporaryDirectory(dir=prefix.parent) as tmp:
                    path.rename(Path(tmp) / "removed")
                print("Removed", version)
    return 0


if __name__ == "__main__":
    import subprocess
    try:
        sys.exit(launch(HERE.parents[1], sys.argv[1:]))
    except (OSError, ValueError, KeyError, TypeError, subprocess.CalledProcessError) as err:
        print(f"TypedNative SDK: {err}", file=sys.stderr)
        sys.exit(2)
