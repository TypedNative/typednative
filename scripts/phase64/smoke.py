"""Execute the compiler in verified Phase 64 tarballs on Windows or Ubuntu QEMU."""
import argparse
import json
import os
from pathlib import Path
import subprocess
import tarfile
import tempfile

from reproduce import ROOT, LINUX, WINDOWS, digest
from install import verify


def smoke_host(package, fixture):
    with tempfile.TemporaryDirectory(dir=package.parent) as tmp:
        work = Path(tmp)
        prefix = work / "prefix"
        with tarfile.open(package) as tar:
            tar.extractall(prefix, filter="data")
        verify(prefix)
        exe = prefix / "bin" / ("tn.exe" if os.name == "nt" else "tn")
        env = {k: v for k, v in os.environ.items() if not k.startswith("TN_")}
        if os.name == "nt":
            env["_LINK_"] = "/Brepro /INCREMENTAL:NO"
        hashes = []
        for label in ("first", "second"):
            project = work / label
            project.mkdir()
            env.update(TN_RUNTIME_CACHE_DIR=str(project / "rt"), TEMP=tmp, TMP=tmp, TMPDIR=tmp)
            (project / "probe.tn").write_bytes(fixture)
            probe = project / ("probe.exe" if os.name == "nt" else "probe")
            subprocess.run([exe, "build", "--backend", "llvm", "-O2", "--no-gc",
                            "probe.tn", "-o", probe.name], cwd=project, env=env, check=True, timeout=300)
            if subprocess.check_output([probe], cwd=project, env=env, timeout=60).strip() != b"ok":
                raise RuntimeError("unexpected probe output")
            hashes.append(digest(probe))
        if hashes[0] != hashes[1]:
            raise ValueError(f"independent builds differed: {hashes}")
        print("native installed probes passed", hashes[0])


def smoke_guest(package, fixture):
    from installed import DEFAULT_HOME, Payload, boot_image, guest_command
    home = Path(os.environ.get("TN_VM_HOME", DEFAULT_HOME)).resolve()
    files = sorted((home / "net-gate/ubuntu/packages").glob("*.deb"))
    files += [Payload("candidate.tar", package.read_bytes()), Payload("phase63_binary.tn", fixture),
              Payload("run.sh", Path(__file__).with_suffix(".sh").read_bytes().replace(b"\r\n", b"\n"))]
    with boot_image(home, files) as image:
        result = subprocess.run(guest_command(home, image, "all", memory=4096, cpus=6),
                                stdin=subprocess.DEVNULL, stdout=subprocess.PIPE, stderr=subprocess.STDOUT,
                                timeout=1200, text=True, errors="replace")
    print(result.stdout)
    result.check_returncode()
    if [x for x in result.stdout.splitlines() if x.startswith(("passed ", "TN_VM_EXIT="))] != [
            "passed independent builds", "TN_VM_EXIT=0"]:
        raise RuntimeError("incomplete guest run")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("directory", type=Path)
    parser.add_argument("--qemu", action="store_true")
    args = parser.parse_args()
    root = args.directory.resolve()
    report = json.loads((root / "verified.json").read_bytes())
    target = LINUX if args.qemu or os.name != "nt" else WINDOWS
    package = root / f"tn-{report['version']}-{target}.tar"
    if digest(package) != report["targets"][target]["tar"]:
        raise ValueError("package changed after verification")
    fixture = subprocess.check_output(
        ["git", "show", report["revision"] + ":crates/driver/tests/phase63_binary.tn"], cwd=ROOT)
    (smoke_guest if args.qemu else smoke_host)(package, fixture)


if __name__ == "__main__":
    main()
