"""Qualify Zig-built Linux executables and native drivers in one diskless QEMU boot."""
import argparse
import hashlib
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys
import tarfile
import tempfile
import urllib.request

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "scripts"))
from qemu_linux import boot_image, guest_command

DEBS = {
    "2.28-10+deb10u1": "0ee0f0bfcd7b59ffda1dbc76ef58fa79512913204f2a336206467bfbf45bc69f",
    "2.31-13+deb11u11": "05f7264da867b37f4c5ce49266b558ea1e81e05a9464f623152fca70f3550282",
    "2.36-9+deb12u14": "ba4f88f73dbc3ae9055f3c20f4523bfdbaf1ad13ff95e258924f77d20b4fbedf",
}
ALPINE = "b50bf42e519420ca2be48dd0efa22aa087c708d0602b67d413406533bef9dab5"
CASES = {"strings": "strings/string_gc.tn", "control": "codegen/control_flow.tn",
         "pool": "parallel/parallel_reduce_pooled.tn"}


def verify(path, expected):
    with path.open("rb") as f:
        if hashlib.file_digest(f, "sha256").hexdigest() != expected:
            raise ValueError(f"unexpected SHA-256: {path}")


def libraries(vm, cache, work):
    for version, digest in DEBS.items():
        path = cache / f"libc6_{version}_amd64.deb"
        if not path.exists():
            site = "archive" if version.startswith("2.28") else "deb"
            url = f"https://{site}.debian.org/debian/pool/main/g/glibc/{path.name}"
            tmp = work / path.name
            urllib.request.urlretrieve(url, tmp)
            verify(tmp, digest)
            tmp.replace(path)
        verify(path, digest)
        yield path
    alpine = vm / "net-gate/alpine-minirootfs-3.23.2-x86_64.tar.gz"
    verify(alpine, ALPINE)
    loader = work / "ld-musl-x86_64.so.1"
    with tarfile.open(alpine) as tar:
        loader.write_bytes(tar.extractfile("./lib/" + loader.name).read())
    yield loader


def audit(path, abi, driver=False):
    report = subprocess.check_output(["llvm-readelf", "-l", "-d", "-V", path], text=True)
    loaders = re.findall(r"Requesting program interpreter: ([^\]]+)", report)
    if abi == "gnu":
        versions = [tuple(map(int, v.split("."))) for v in re.findall(r"GLIBC_([0-9.]+)", report)]
        if not versions or max(versions) > (2, 28) or loaders != ["/lib64/ld-linux-x86-64.so.2"]:
            raise ValueError(f"{path}: invalid GNU floor or interpreter: {versions}, {loaders}")
        return
    expected = [] if driver else ["/lib/ld-musl-x86_64.so.1"]
    if loaders != expected or "GLIBC_" in report or (driver and "NEEDED" in report):
        raise ValueError(f"{path}: unexpected musl linkage: {loaders}")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("vm", type=Path)
    parser.add_argument("tn", type=Path)
    parser.add_argument("--profile", default="debug", choices=["debug", "release"])
    args = parser.parse_args()
    vm = args.vm.resolve()
    cache = ROOT / "target/phase67/libc"
    cache.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=cache) as folder:
        work = Path(folder)
        script = work / "run.sh"
        script.write_bytes(Path(__file__).with_suffix(".sh").read_bytes().replace(b"\r\n", b"\n"))
        files = [script, ROOT / "tests/no_gc/string_to_owned.tn", *libraries(vm, cache, work)]
        env = dict(os.environ, TN_DAEMON="0", TN_RUNTIME_CACHE_DIR=str(work / "runtime"))
        for abi in ("gnu", "musl"):
            triple = f"x86_64-unknown-linux-{abi}"
            driver = work / f"tn-{abi}"
            shutil.copyfile(ROOT / "target" / triple / args.profile / "tn", driver)
            audit(driver, abi, driver=True)
            files.append(driver)
            for case, source in CASES.items():
                for mode in ("gc", "owned"):
                    fixture = ROOT / "tests" / source
                    if case == "strings" and mode == "owned":
                        fixture = ROOT / "tests/no_gc/string_to_owned.tn"
                    expected = work / f"{case}-{mode}.expected"
                    if not expected.exists():
                        expected.write_bytes(fixture.with_suffix(".expected").read_bytes().replace(b"\r\n", b"\n"))
                        files.append(expected)
                    for opt in ("-O0", "-O2"):
                        exe = work / f"{abi}-{case}-{mode}{opt}"
                        flags = ["--no-gc"] if mode == "owned" else []
                        subprocess.run([args.tn.resolve(), "build", fixture,
                                        "--toolchain", "zig", "--target-triple", triple,
                                        opt, *flags, "-o", exe], env=env, cwd=work,
                                       check=True, timeout=450)
                        audit(exe, abi)
                        files.append(exe)
                        print("ELF passed", exe.name, flush=True)
        with boot_image(vm, files) as image:
            cmd = guest_command(vm, image, "all")
            result = subprocess.run(cmd, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=900)
        log = result.stdout.decode(errors="replace")
        print(log)
        if result.returncode or "TN_VM_EXIT=0" not in log or log.count("I5 PASS ") != 5 * 4 * len(CASES):
            raise SystemExit("Linux libc gate failed")


if __name__ == "__main__":
    main()
