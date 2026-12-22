"""Run local and guest release qualification against two verified.json reports."""
import argparse
import hashlib
import json
import re
import shlex
import urllib.request
import os
from pathlib import Path
import subprocess

from reproduce import ROOT, WINDOWS, LINUX, digest
from examples import run


def artifact(directory, target):
    report = json.loads((directory / "verified.json").read_bytes())
    info = report["targets"][target]
    if not re.fullmatch(r"[0-9a-f]{40}", report["revision"]) or not re.fullmatch(
            r"[0-9a-f]{64}", info["manifest"]):
        raise ValueError("invalid release report")
    path = directory / f"tn-{report['version']}-{target}.tar"
    if digest(path) != info["tar"]:
        raise ValueError(path)
    return path.resolve(), info["tar"], info["manifest"]


def guest(previous, candidate, manual, fetch, brotli=None):
    from installed import Payload, boot_image, guest_command, DEFAULT_HOME
    home = Path(os.getenv("TN_VM_HOME", DEFAULT_HOME)).resolve()
    files = sorted((home / "net-gate/ubuntu/packages").glob("*.deb"))
    files.extend(python_packages(home, fetch))
    files += [ROOT / "scripts/phase63/install.py", Path(__file__).with_name("lifecycle.py"),
              Path(__file__).with_name("examples.py")]
    if manual:
        files.extend([Path(__file__).with_name("manual.py"), Payload("manual.tar", manual),
                      Payload("after.tar", candidate[0].read_bytes())])
        command = ["python3.12", "-B", "manual.py", *candidate[1:]]
    else:
        files.extend(ROOT / "manual/examples" / name for name in ("hello.tn", "hello.expected", "archive_crypto.tn"))
        command = ["python3.12", "-B", "examples.py", "--base", "/tmp"]
        if brotli:
            files.append(brotli)
            command.extend(["--brotli", "/gate/" + brotli.name])
        for label, (package, sha, manifest) in zip(("before.tar", "after.tar"), (previous, candidate)):
            files.append(Payload(label, package.read_bytes()))
            command.extend([label, sha, manifest])
    script = """#!/bin/sh
set -eu
export LC_ALL=C
cd /gate
for deb in ./*.deb; do dpkg-deb -x "$deb" /; done
test -x /bin/sh || ln -sf /usr/bin/dash /bin/sh
test -x /usr/bin/clang || ln -s clang-18 /usr/bin/clang
""" + shlex.join(command) + "\n"
    files.append(Payload("run.sh", script.encode()))
    with boot_image(home, files) as image:
        cmd = guest_command(home, image, "all", cpus=6, memory=6144)
        with subprocess.Popen(cmd, stdout=subprocess.PIPE, stderr=subprocess.STDOUT,
                              stdin=subprocess.DEVNULL, text=True, errors="replace") as vm:
            markers = []
            for line in vm.stdout:
                print(line, end="", flush=True)
                if line.startswith(("passed ", "removed ", "TN_VM_EXIT=")):
                    markers.append(line.strip())
            expected = []
            for case in ("upgrade", "clean"):
                expected.extend(f"passed {case} -O{o} {g}" for o in (0, 2) for g in ("gc", "no-gc"))
                expected.append(f"removed {case}")
            if manual:
                expected = [f"passed manual -O{o} {g}" for o in (0, 2) for g in ("gc", "no-gc")]
            if vm.wait() or markers != expected + ["TN_VM_EXIT=0"]:
                raise RuntimeError(markers)


def python_packages(home, fetch):
    for name, sha in {
        "libexpat1_2.6.1-2ubuntu0.9": "a0e034d5f62655f7176c888da29ce30578513d8fdfebccad7d0bc3decae224c2",
        "libpython3.12-minimal_3.12.3-1": "28ddd9458eee6592895865de205ee8bd173fc4107e3efd9be214ecb4dbb2b151",
        "libpython3.12-stdlib_3.12.3-1": "d5428fb7fc16f2b930d6df489bdb69a94f72adb7ed21541c9e76f2d5c2a444e1",
        "python3.12-minimal_3.12.3-1": "af9ce0b1da62af10ae8984d27638a7f6901cb20a2893fbedb72dc52fa53c87bc",
    }.items():
        path = home / "phase64" / (name + "_amd64.deb")
        if fetch and not path.exists():
            subdir = "e/expat" if name.startswith("libexpat") else "p/python3.12"
            url = f"https://archive.ubuntu.com/ubuntu/pool/main/{subdir}/{path.name}"
            with urllib.request.urlopen(url, timeout=90) as response:
                data = response.read()
            if hashlib.sha256(data).hexdigest() != sha:
                raise ValueError(path)
            path.parent.mkdir(exist_ok=True)
            with path.open("xb") as stream:
                stream.write(data)
        if digest(path) != sha:
            raise ValueError(path)
        yield path


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("previous", type=Path)
    p.add_argument("candidate", type=Path)
    p.add_argument("--qemu", action="store_true")
    p.add_argument("--fetch", action="store_true", help="fetch missing pinned guest Python packages")
    p.add_argument("--manual", action="store_true")
    args = p.parse_args()
    target = LINUX if args.qemu or os.name != "nt" else WINDOWS
    pair = [artifact(folder, target) for folder in (args.previous, args.candidate)]
    archive = None
    if args.manual:
        revision = json.loads((args.candidate / "verified.json").read_bytes())["revision"]
        archive = subprocess.check_output(["git", "archive", revision + ":manual/examples"], cwd=ROOT)
    if args.qemu:
        guest(*pair, archive, args.fetch)
    elif archive:
        import tempfile
        import manual
        with tempfile.TemporaryDirectory(dir=args.candidate.parent) as tmp:
            path = Path(tmp) / "manual.tar"
            path.write_bytes(archive)
            manual.run(*pair[1], path, tmp)
    else:
        run(*pair, args.candidate.parent, ROOT / "manual/examples")
