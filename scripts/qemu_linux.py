#!/usr/bin/env python3
"""Boot a Linux test matrix with a reusable, diskless QEMU initramfs."""

import argparse
from contextlib import contextmanager
import gzip
import hashlib
import os
from pathlib import Path
import re
import stat
import subprocess
import tarfile

DEFAULT_HOME = Path(__file__).resolve().parents[1] / "target/tls-toolchain/linux-vm"
UBUNTU = "ubuntu-base-24.04.5-base-amd64.tar.gz"
UBUNTU_SHA = "e77b6f10c2590cef872b33ee9f635a0e3fd1f57fb074c0e52b5c7f56147a0c86"
INIT = b"""#!/bin/sh
export PATH=/bin:/sbin:/usr/bin:/usr/sbin
trap 'echo TN_VM_EXIT=$?; /haltvm; sleep 300' EXIT
set -eu
mount -t devtmpfs devtmpfs /dev
mount -t proc proc /proc
mount -t sysfs sysfs /sys
uname -srmo
head -2 /etc/os-release
getconf GNU_LIBC_VERSION
ulimit -c 0
cd /gate
sh run.sh "$@"
"""


class Archive:
    """Linux newc records in a separate gzip member for each layer."""

    def __init__(self, stream):
        self.stream = stream
        self.inode = 0

    def add(self, name, data=b"", mode=stat.S_IFREG | 0o755):
        self.inode += 1
        name = name.encode() + b"\0"
        fields = (self.inode, mode, 0, 0, 1, 0, len(data), 0, 0, 0, 0, len(name), 0)
        header = b"070701" + b"".join(b"%08x" % n for n in fields) + name
        self.stream.write(header + b"\0" * (-len(header) % 4))
        self.stream.write(data)
        self.stream.write(b"\0" * (-len(data) % 4))


@contextmanager
def layer(image, level):
    with gzip.GzipFile(filename="", mode="wb", fileobj=image, mtime=0,
                       compresslevel=level) as stream:
        archive = Archive(stream)
        yield archive
        archive.add("TRAILER!!!", mode=0)


def write_base(image, tarball, poweroff):
    if hashlib.sha256(tarball.read_bytes()).hexdigest() != UBUNTU_SHA:
        raise ValueError(f"Unexpected SHA-256 for {tarball}")
    with layer(image, 6) as base, tarfile.open(tarball) as tar:
        for member in tar:
            name = member.name.removeprefix("./").rstrip("/")
            if name in ("", "."):
                continue
            if member.isdir():
                base.add(name, mode=stat.S_IFDIR | member.mode)
            elif member.isfile() or member.islnk():
                base.add(name, tar.extractfile(member).read(), stat.S_IFREG | member.mode)
            elif member.issym():
                base.add(name, member.linkname.encode(), stat.S_IFLNK | 0o777)
        base.add("gate", mode=stat.S_IFDIR | 0o755)
        base.add("haltvm", poweroff)
        base.add("init", INIT)


@contextmanager
def exclusive(path):
    # An OS lock is released even if the host process is interrupted.
    with path.open("a+b") as lock:
        if os.name == "nt":
            import msvcrt
            lock.seek(0)
            msvcrt.locking(lock.fileno(), msvcrt.LK_NBLCK, 1)
        else:
            import fcntl
            fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
        yield


def cached_size(image, meta, key):
    if not meta.exists():
        return 0
    saved = meta.read_bytes().split()
    if len(saved) != 3 or saved[0] != key or not saved[1].isdigit():
        return 0
    size = int(saved[1])
    if not 0 < size <= image.seek(0, os.SEEK_END):
        return 0
    image.seek(0)
    digest = hashlib.sha256(image.read(size)).hexdigest().encode()
    return size if digest == saved[2] else 0


@contextmanager
def boot_image(home, files):
    # Linux accepts concatenated initramfs archives. Append only the test
    # layer, then restore the base length, even on timeout or guest failure.
    source = home / "net-gate"
    shutdown = (source / "poweroff").read_bytes()
    key = hashlib.sha256(b"newc-v1" + UBUNTU_SHA.encode() + INIT + shutdown).hexdigest().encode()
    path = home / "tn-base.cpio.gz"
    meta = home / "tn-base.sha256"
    with exclusive(home / "tn-base.lock"), path.open("a+b") as image:
        size = cached_size(image, meta, key)
        if not size:
            image.truncate(0)
            image.seek(0)
            write_base(image, source / "ubuntu" / UBUNTU, shutdown)
            size = image.tell()
            image.seek(0)
            digest = hashlib.sha256(image.read()).hexdigest().encode()
            meta.write_bytes(b"%s %d %s\n" % (key, size, digest))
            print(f"built base: {size} bytes", flush=True)
        else:
            # Also recover a leftover test layer from an interrupted run.
            if image.seek(0, os.SEEK_END) != size:
                image.truncate(size)
            print(f"reused base: {size} bytes", flush=True)
        try:
            image.seek(size)
            with layer(image, 1) as overlay:
                for p in files:
                    overlay.add("gate/" + p.name, p.read_bytes())
            image.flush()
            print(f"test layer: {image.tell() - size} bytes", flush=True)
            yield path
        finally:
            image.truncate(size)


def bundle_files(bundle, opt):
    files = [bundle / "run.sh"]
    for p in sorted(bundle.iterdir()):
        match = re.fullmatch(r"(?:\w+-(O[02])-(?:no-)?gc|scan-(?:native|scalar)-(O[02]))", p.name)
        # The same helper child serves both optimization levels.
        if not match or (p.name != "child-O0-gc" and opt != "both" and opt not in match.groups()):
            continue
        with p.open("rb") as binary:
            if binary.read(4) != b"\x7fELF":
                raise ValueError(f"Not an ELF: {p}")
        files.append(p)
    if len(files) == 1 or not files[0].is_file():
        raise ValueError(f"Missing Linux test bundle in {bundle}")
    return files


def guest_command(home, image, arguments, *, cpu="max", memory=2048, cpus=4):
    qemu = home / "qemu"
    exe = "qemu-system-x86_64" + (".exe" if os.name == "nt" else "")
    return [
        qemu / exe, "-L", qemu / "share", "-machine", "q35",
        "-accel", "tcg,thread=multi", "-cpu", cpu, "-m", str(memory), "-smp", str(cpus),
        "-kernel", home / "vmlinuz", "-initrd", image, "-append",
        f"console=ttyS0 quiet panic=-1 random.trust_cpu=on -- {arguments}",
        "-no-reboot", "-display", "none", "-serial", "stdio", "-monitor", "none",
        "-nic", "none",
    ]


def run(args):
    home = args.home.resolve()
    suite = "log-full" if args.log_full else "log-csv" if args.log_csv else "all"
    files = bundle_files(args.bundle, args.opt)
    with boot_image(home, files) as image:
        cmd = guest_command(home, image, f"{suite} {args.opt}", cpu=args.cpu)
        result = subprocess.run(cmd, stdout=subprocess.PIPE, stdin=subprocess.DEVNULL,
                                text=True, errors="replace", timeout=900)
        print(result.stdout, end="")
        result.check_returncode()
        # Even a kernel panic or a failing /init can power off QEMU with code 0.
        opts = ("O0", "O2") if args.opt == "both" else (args.opt,)
        expected = [f"passed {opt}-{gc}" for opt in opts for gc in ("gc", "no-gc")]
        markers = [line for line in result.stdout.splitlines()
                   if line.startswith(("passed ", "TN_VM_EXIT="))]
        if markers != [*expected, "TN_VM_EXIT=0"]:
            raise RuntimeError(f"Incomplete or failed Linux matrix: {markers}")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("bundle", type=Path, help="directory generated by a Linux matrix builder")
    parser.add_argument("--home", type=Path, default=os.getenv("TN_VM_HOME", DEFAULT_HOME))
    suite = parser.add_mutually_exclusive_group()
    suite.add_argument("--log-full", action="store_true",
                       help="log regressions and ENOSPC on a disposable QEMU tmpfs")
    suite.add_argument("--log-csv", action="store_true", help="only log, tracing, metrics and typed CSV")
    parser.add_argument("--cpu", choices=("max", "max,-fma"), default="max",
                        help="max,-fma selects glibc's software FMA on affected TCG versions")
    parser.add_argument("--opt", choices=("O0", "O2", "both"), default="both")
    run(parser.parse_args())
