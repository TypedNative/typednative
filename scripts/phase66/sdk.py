"""Install a signed TypedNative SDK for the current user."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import platform
import subprocess
import sys
import tempfile
import shutil

from contextlib import contextmanager

sys.path.insert(0, str(Path(__file__).resolve().parent))
import user_path
import releases

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "phase64"))
from lifecycle import checked, check_entry, unpack
from install import TN


def target():
    if platform.machine().lower() in ("amd64", "x86_64"):
        if os.name == "nt":
            return releases.TARGETS[0]
        if sys.platform == "linux" and platform.libc_ver()[0] == "glibc":
            return releases.TARGETS[1]
    raise ValueError("requires Windows x64 or Linux x86-64 with glibc")


def default_prefix():
    if os.name == "nt":
        return Path(os.environ["LOCALAPPDATA"]) / "TypedNative" / "managed"
    return Path.home() / ".local" / "share" / "typednative" / "managed"


@contextmanager
def exclusive(prefix):
    if not prefix.name or ".." in prefix.parts:
        raise ValueError("expected a dedicated SDK directory")
    for parent in reversed(prefix.parents):
        parent.mkdir(exist_ok=True)
        check_entry(parent)
    lock = prefix.with_name("." + prefix.name + ".install-lock")
    try:
        lock.mkdir()
    except FileExistsError:
        raise ValueError(f"another installer may be running: {lock}") from None
    try:
        yield
    finally:
        lock.rmdir()


def installed(prefix):
    check_entry(prefix)
    if {p.name for p in prefix.iterdir()} != {"receipt.json", "sdk"}:
        raise ValueError(f"unexpected installation contents at {prefix}. Preserve your files first")
    receipt = prefix / "receipt.json"
    check_entry(receipt)
    state = json.loads(receipt.read_bytes())
    if state["prefix"] != str(prefix) or type(state["path"]) is not bool:
        raise ValueError("installation receipt mismatch")
    releases.version(state["tag"])
    checked(prefix / "sdk", state["manifest"])
    return state


def check_binary(compiler, tag, work):
    output = subprocess.check_output([compiler, "--version"], cwd=work)
    if output.decode().strip() != "tn " + tag[1:]:
        raise ValueError("compiler version differs from signed release")


def doctor(compiler, work, *, path=None):
    env = os.environ.copy()
    if path is not None:
        env["PATH"] = path
    # The first public SDK predates the doctor subcommand.
    help_text = subprocess.check_output([compiler, "--help"], cwd=work)
    if b"doctor " in help_text:
        return subprocess.run([compiler, "doctor", "--verbose"], cwd=work, env=env).returncode
    print("Legacy SDK: checking native compilation instead of tn doctor.", flush=True)
    (work / "hello.tn").write_text("function main(): void {}\n", encoding="utf8")
    return subprocess.run([compiler, "build", "hello.tn", "-o", "probe.exe"],
                          env=dict(env, TN_DAEMON="0", TN_RUNTIME_CACHE_DIR=str(work / "rt")),
                          cwd=work).returncode


def activate(prefix, staged, old, state):
    """Keep the previous tree outside automatic cleanup until the swap succeeds."""
    backup = prefix.with_name("." + prefix.name + ".previous")
    if os.path.lexists(backup):
        raise ValueError(f"inspect earlier backup first: {backup}")
    if old:
        prefix.rename(backup)
    try:
        if state:
            staged.rename(prefix)
        elif old["path"]:
            user_path.edit(prefix / "sdk/bin", remove=True)
    except BaseException:
        if old:
            backup.rename(prefix)
        raise
    if old:
        # Only the previously verified, exclusively managed tree is disposable.
        shutil.rmtree(backup)


def manage(args):
    prefix = args.prefix.expanduser().absolute()
    binary = prefix / "sdk" / TN
    if args.action == "uninstall" and not os.path.lexists(prefix):
        print("SDK already absent")
        return 0
    host = target()
    with exclusive(prefix):
        old = installed(prefix) if os.path.lexists(prefix) else None
        if args.action == "uninstall":
            if old:
                activate(prefix, None, old, None)
            print(f"Removed {prefix}" if old else "SDK already absent")
            return 0
        if args.action == "update" and not old:
            raise ValueError("no managed SDK here. Run install first")
        if args.offline and not args.version:
            raise ValueError("--offline requires --version vX.Y.Z")
        for tool in ("minisign", "ssh-keygen"):
            if not shutil.which(tool):
                raise ValueError(f"install {tool} and add it to PATH. See scripts/phase66/README.md")
        tag = args.version or releases.newest()
        version = releases.version(tag)
        if old and old["tag"] != tag:
            if args.action != "update":
                raise ValueError("SDK already installed. Use update")
            if version < releases.version(old["tag"]):
                raise ValueError("refusing to downgrade")
        with tempfile.TemporaryDirectory(dir=prefix.parent, prefix=".tn-stage-") as tmp:
            work = Path(tmp)
            name, info, revision = releases.release(work, tag, host, args.offline)
            if old and old["tag"] == tag:
                if old["manifest"] != info["manifest"] or old["revision"] != revision:
                    raise ValueError("release changed under the same tag")
                state = old
                print(f"{tag} already installed")
            else:
                source = releases.archive(work, tag, name, args.offline)
                staged = work / "new"
                record = unpack(source, info["tar"], staged / "sdk")
                if hashlib.sha256(record).hexdigest() != info["manifest"]:
                    raise ValueError("unsigned SDK manifest")
                check_binary(staged / "sdk" / TN, tag, work)
                state = dict(tag=tag, manifest=info["manifest"], revision=revision,
                             prefix=str(prefix), path=old["path"] if old else False)
                receipt = staged / "receipt.json"
                if not old and not args.no_path:
                    state["path"] = user_path.edit(binary.parent)
                try:
                    receipt.write_text(json.dumps(state), encoding="utf8")
                    activate(prefix, staged, old, state)
                except BaseException:
                    if not old and state["path"]:
                        user_path.edit(binary.parent, remove=True)
                    raise
                print(f"Installed {tag} at {binary}", flush=True)
            if state["path"]:
                print("Open a new terminal." if os.name == "nt" else
                      "Start a new login shell or run: . ~/.profile")
            else:
                print(f"SDK bin directory: {binary.parent}")
            if doctor(binary, work):
                print("SDK installed but native compilation is unavailable. Check Clang, "
                      "the linker and platform headers. See scripts/phase66/README.md.", file=sys.stderr)
                return 1
    return 0


def main():
    if sys.version_info < (3, 12):
        print("Python 3.12 or newer is required", file=sys.stderr)
        return 2
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(dest="action", required=True)
    for action in ("install", "update", "migrate", "uninstall"):
        cmd = commands.add_parser(action)
        cmd.add_argument("--prefix", type=Path, default=default_prefix())
        if action in ("install", "update"):
            cmd.add_argument("--version", help="exact tag, default newest published vX.Y.Z including previews")
            cmd.add_argument("--offline", type=Path, help="directory containing signed release files")
        if action in ("install", "migrate"):
            cmd.add_argument("--bundle-clang", type=Path, metavar="EXE",
                             help="copy a trusted local Clang and builtin headers into a new manager")
        if action == "install":
            cmd.add_argument("--no-path", action="store_true", help="leave PATH unchanged")
    try:
        import bootstrap
        return bootstrap.manage(parser.parse_args())
    except (OSError, ValueError, KeyError, TypeError, subprocess.CalledProcessError) as err:
        print(f"TypedNative SDK: {err}", file=sys.stderr)
        return 2


if __name__ == "__main__":
    sys.exit(main())
