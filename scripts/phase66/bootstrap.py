"""Bootstrap the version manager or upgrade a verified single-SDK prefix."""
import hashlib
import json
import os
from pathlib import Path
import shlex
import shutil
import subprocess
import sys
import tempfile

import manager
import sdk

FILES = ("phase63/install.py", "phase64/lifecycle.py", "phase65/allowed_signers",
         "phase65/release.pub", "phase66/sdk.py", "phase66/manager.py",
         "phase66/releases.py", "phase66/user_path.py")


def launcher(stage, prefix, work):
    root = Path(__file__).resolve().parents[1]
    for name in FILES:
        out = stage / "manager" / name
        out.parent.mkdir(parents=True, exist_ok=True)
        shutil.copyfile(root / name, out)
    program = stage / "sdk" / sdk.TN
    program.parent.mkdir(parents=True)
    entry = str(prefix / "manager/phase66/manager.py")
    if os.name == "nt":
        # Use UTF-16 code units rather than interpolating install paths as C source.
        def units(path):
            return ",".join(str(n) for n in memoryview(path.encode("utf-16le")).cast("H"))
        (work / "launcher.h").write_text(
            "static const wchar_t python[] = {" + units(sys.executable) + ",0};\n"
            "static const wchar_t manager[] = {" + units(entry) + ",0};\n")
        subprocess.run(["clang", str(root / "phase66/launcher.c"), "-I", str(work),
                        "-o", str(program)], cwd=work, check=True)
    else:
        program.write_text("#!/bin/sh\nexec " + shlex.join([sys.executable, "-I", "-B", entry])
                           + ' "$@"\n', encoding="utf8")
        program.chmod(0o755)


def inventory(prefix):
    files = {}
    for tree in (prefix / "manager", prefix / "sdk"):
        sdk.check_entry(tree)
        for path in tree.rglob("*"):
            sdk.check_entry(path)
            if path.is_file():
                files[path.relative_to(prefix).as_posix()] = hashlib.sha256(path.read_bytes()).hexdigest()
            elif not any(path.iterdir()):
                raise ValueError(f"unexpected empty directory {path}")
    return files


def validate(prefix):
    if {p.name for p in prefix.iterdir()} != {"sdk", "manager", "versions", "receipt.json", "active"}:
        raise ValueError("unexpected installation contents")
    for entry in prefix.iterdir():
        sdk.check_entry(entry)
    record = json.loads((prefix / "receipt.json").read_bytes())
    if (record.get("format") != 2 or record["prefix"] != str(prefix)
            or type(record["path"]) is not bool or inventory(prefix) != record["files"]):
        raise ValueError("manager receipt mismatch")
    if manager.active(prefix) not in manager.installed(prefix):
        raise ValueError("missing active SDK")
    for version in manager.installed(prefix):
        manager.verify(prefix, version)
    return record


def copy_or_link(src, dst):
    try:
        os.link(src, dst)
    except OSError:
        shutil.copy2(src, dst)


def manage(args):
    prefix = args.prefix.expanduser().absolute()
    binary = prefix / "sdk" / sdk.TN
    requested = getattr(args, "version", None) or "latest"
    if requested != "latest":
        requested = manager.exact(requested.removeprefix("v"))
    with sdk.exclusive(prefix):
        old = None
        modern = False
        if os.path.lexists(prefix):
            sdk.check_entry(prefix)
            modern = (prefix / "manager").exists()
            old = validate(prefix) if modern else sdk.installed(prefix)
        if args.action == "uninstall":
            if old:
                sdk.activate(prefix, None, old, None)
            return 0
        if not old and args.action != "install":
            raise ValueError("no managed SDK here. Run install first")
        with tempfile.TemporaryDirectory(dir=prefix.parent, prefix=".tn-setup-") as tmp:
            work = Path(tmp)
            if modern:
                if args.action == "migrate":
                    return 0
                version = manager.install_version(prefix, requested, args.offline,
                                                  update=args.action == "update")
            else:
                stage = work / "new"
                (stage / "versions").mkdir(parents=True)
                launcher(stage, prefix, work)
                if old:
                    version = old["tag"][1:]
                    dest = stage / "versions" / version
                    shutil.copytree(prefix / "sdk", dest / "sdk", copy_function=copy_or_link)
                    record = {k: old[k] for k in ("tag", "manifest", "revision")}
                    (dest / "receipt.json").write_text(json.dumps(record), encoding="utf8")
                    manager.verify(stage, version)
                    manager.select(stage, version)
                if args.action != "migrate":
                    version = manager.install_version(stage, requested, args.offline,
                                                      initial=not old, update=bool(old))
                state = dict(format=2, prefix=str(prefix), path=old["path"] if old else False,
                             files=inventory(stage))
                if not old and not args.no_path:
                    state["path"] = sdk.user_path.edit(binary.parent)
                try:
                    (stage / "receipt.json").write_text(json.dumps(state), encoding="utf8")
                    sdk.activate(prefix, stage, old, state)
                except BaseException:
                    if not old and state["path"] and stage.exists():
                        sdk.user_path.edit(binary.parent, remove=True)
                    raise
            print(f"SDK launcher: {binary} (active {manager.active(prefix)})", flush=True)
            if sdk.doctor(manager.compiler(prefix, version), work):
                print("SDK installed but native compilation is unavailable. Check clang and the linker.",
                      file=sys.stderr)
                return 1
    return 0
