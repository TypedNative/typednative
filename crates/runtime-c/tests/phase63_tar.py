"""Standalone USTAR interoperability and confinement checks. Run with Python 3.9+.

Use a configured MSVC shell or clang on Windows and cc on Linux.
Temporary files stay beneath the checkout's target directory.
"""
import ctypes as c
import io
import os
from pathlib import Path
import shutil
import subprocess
import tarfile
import tempfile
from contextlib import contextmanager

ROOT = Path(__file__).resolve().parents[3]
SRC = ROOT / "crates/runtime-c/src"
PARTS = [SRC / "archive_prefix.inc", ROOT / "third_party/zlib/inflate.inc",
         SRC / "archive.c", SRC / "zip_fs.c", SRC / "zip.c", SRC / "tar.c"]
EXPORTS = ["tn_archive_tar_" + name for name in ("extract", "budget", "add", "finish")]
WINDOWS = os.name == "nt"


def compile_library(tmp, level):
    source = tmp / "test.c"
    source.write_bytes(b"#define _GNU_SOURCE 1\n" + b"\n".join(p.read_bytes() for p in PARTS))
    if WINDOWS:
        dll = tmp / "test.dll"
        flags = ["/EXPORT:" + sym for sym in EXPORTS]
        if shutil.which("cl"):
            cmd = ["cl", "/nologo", "/std:c11", "/O2" if level else "/Od",
                   "/LD", "test.c", "/link", *flags]
        else:
            clang = shutil.which("clang") or ROOT / "target/tls-toolchain/llvm/bin/clang.exe"
            cmd = [clang, "-std=c11", f"-O{level}", "-shared", "test.c", "-o", dll,
                   *["-Wl," + f for f in flags]]
    else:
        dll = tmp / "test.so"
        cmd = [os.environ.get("CC", "cc"), "-std=c11", "-shared", "-fPIC",
               f"-O{level}", "test.c", "-o", dll]
    subprocess.run(cmd, cwd=tmp, check=True, stdout=subprocess.DEVNULL)
    lib = c.CDLL(str(dll))
    word, u64, ptr = c.c_size_t, c.c_uint64, c.c_void_p
    lib.tn_archive_tar_budget.argtypes = [word, u64, u64]
    lib.tn_archive_tar_add.argtypes = [ptr, word, ptr, ptr, word, ptr, word, u64]
    lib.tn_archive_tar_finish.argtypes = [ptr, word, word, u64, u64, u64]
    lib.tn_archive_tar_extract.argtypes = [c.c_int64, ptr, word, u64, u64, u64, u64, ptr]
    return lib


@contextmanager
def directory(path):
    if WINDOWS:
        kernel = c.WinDLL("kernel32", use_last_error=True)
        kernel.CreateFileW.restype = c.c_void_p
        h = kernel.CreateFileW(str(path), 0x1000A1, 7, None, 3, 0x02000000, None)
        if h == c.c_void_p(-1).value:
            raise c.WinError(c.get_last_error())
    else:
        h = os.open(path, os.O_DIRECTORY | os.O_RDONLY)
    try:
        yield h
    finally:
        if WINDOWS:
            kernel.CloseHandle(c.c_void_p(h))
        else:
            os.close(h)


def python_tar(entries):
    stream = io.BytesIO()
    with tarfile.open(fileobj=stream, mode="w", format=tarfile.USTAR_FORMAT) as archive:
        for name, data in entries:
            member = tarfile.TarInfo(name)
            if isinstance(data, tuple):
                member.type, member.linkname = data
                data = b""
            elif name.endswith("/"):
                member.type = tarfile.DIRTYPE
            member.size = len(data)
            archive.addfile(member, io.BytesIO(data))
    return stream.getvalue()


def patched(blob, offset, field):
    """Recompute the header checksum so the intended validation is reached."""
    h = bytearray(blob[:512])
    h[offset:offset+len(field)] = field
    h[148:156] = b" " * 8
    h[148:156] = b"%06o\0 " % sum(h)
    return bytes(h) + blob[512:]


def exercise(lib, tmp):
    root = tmp / "out"
    root.mkdir()
    outside = tmp / "outside"
    outside.mkdir()
    sentinel = outside / "keep"
    sentinel.write_bytes(b"safe")

    def create(records, output=1 << 20, memory=65536, entries=32, size=65536):
        rc = lib.tn_archive_tar_budget(len(records), memory, entries)
        if rc or output < 1024:
            return rc or 5, None
        buf = None
        for _ in range(2):
            used = c.c_size_t()
            for name, data in records:
                path = name.encode("ascii")
                rc = lib.tn_archive_tar_add(buf, output, c.byref(used), path, len(path),
                                            data, len(data), size)
                if rc:
                    return rc, None
            if buf is None:
                output = used.value + 1024
                buf = c.create_string_buffer(output)
        rc = lib.tn_archive_tar_finish(buf, output, used.value, memory, entries, size)
        return rc, None if rc else buf.raw

    def extract(blob, expected, output=65536, memory=65536, entries=32, size=65536):
        with directory(root) as handle:
            done = c.c_uint64(123)
            rc = lib.tn_archive_tar_extract(handle, blob, len(blob), output, memory,
                                            entries, size, c.byref(done))
        assert (rc, done.value) == expected, (rc, done.value, expected)
        assert sentinel.read_bytes() == b"safe"

    longname = "a" * 155 + "/" + "b" * 100
    items = [("d/data", bytes(range(256)) * 3), ("d/", b""), ("empty", b""),
             (longname, b"\x00end"), ("c" * 100, b"X" * 512)]
    rc, encoded = create(items)
    assert rc == 0 and encoded == create(items, output=len(encoded))[1]
    assert encoded[-1024:] == bytes(1024)
    with tarfile.open(fileobj=io.BytesIO(encoded), mode="r:") as archive:
        assert archive.getnames() == [name.rstrip("/") for name, _ in items]
        for member, (name, data) in zip(archive.getmembers(), items):
            if name.endswith("/"):
                assert member.isdir()
            else:
                assert member.isfile() and archive.extractfile(member).read() == data
    assert create(items, output=len(encoded)-1)[0] == 5
    assert create(items, entries=4)[0] == 7
    assert create(items, size=767)[0] == 8
    assert create(items, memory=4096)[0] == 6
    assert create([("bad/", b"x")])[0] == 2
    assert create([("a"*101, b"")])[0] == 13
    assert create([]) == (0, bytes(1024))
    assert create([], output=1023)[0] == 5
    assert create([], memory=4095)[0] == 6
    assert lib.tn_archive_tar_budget(65536, 1 << 32, 65536) == 13
    low, high = 4096, 65536
    while low + 1 < high:
        mid = (low + high) // 2
        if lib.tn_archive_tar_budget(len(items), mid, len(items)) == 0:
            high = mid
        else:
            low = mid
    assert create(items, memory=low)[0] == 6
    assert create(items, memory=high) == (0, encoded)
    extract(bytes(1024), (0, 0), output=0, memory=4096, entries=0, size=0)

    first = ("first", b"abc")
    blob = python_tar([first])
    for n in (0, 511, 512, 514, 1023, 1024, 1536, 2047, len(blob)-1):
        extract(blob[:n], (3, 0))
    extract(blob[:1024] + bytes(1024) + blob, (2, 0))
    extract(blob[:515] + b"x" + blob[516:], (2, 0))
    extract(blob[:1] + b"x" + blob[2:], (4, 0))
    extract(patched(blob, 124, b"9"), (2, 0))
    extract(patched(blob, 124, b"\x80"), (13, 0))
    extract(patched(blob, 257, b"ustar "), (13, 0))
    extract(patched(blob, 345, b".."), (10, 0))
    extract(patched(blob, 0, b"u\0v"), (10, 0))
    extract(patched(blob, 157, b"x"), (10, 0))
    extract(patched(blob, 156, b"5"), (2, 0))
    for name in ("../outside/keep", "/abs", "a/../b", "a//b", "./a", "C:/a",
                 "a\\b", "alt:stream", "NUL.txt", "x.", "x ", "COM1", "short~1"):
        pair = [first, (name, b"bad")]
        assert create(pair)[0] == 10, name
        extract(python_tar(pair), (10, 0))
    for flag in (tarfile.SYMTYPE, tarfile.LNKTYPE):
        extract(python_tar([first, ("link", (flag, "../outside/keep"))]), (10, 0))
    for flag in (tarfile.CHRTYPE, tarfile.BLKTYPE, tarfile.FIFOTYPE,
                 tarfile.XHDTYPE, tarfile.GNUTYPE_LONGNAME, tarfile.GNUTYPE_SPARSE):
        extract(patched(blob, 156, flag), (13, 0))
    for pair in ([first, ("FIRST", b"")], [first, ("first/", b"")],
                 [first, ("first!", b""), ("first/x", b"")]):
        assert create(pair)[0] == 11
        extract(python_tar(pair), (11, 0))
    extract(blob, (5, 0), output=2)
    extract(blob, (6, 0), memory=4096)
    extract(blob, (7, 0), entries=0)
    extract(blob, (8, 0), size=2)
    assert not list(root.iterdir())

    link = root / "redirect"
    if WINDOWS:
        subprocess.run(["cmd", "/d", "/c", "mklink", "/J", str(link), str(outside)],
                       check=True, stdout=subprocess.DEVNULL)
    else:
        link.symlink_to(outside, target_is_directory=True)
    try:
        for name in ("redirect/keep", "redirect/new"):
            extract(python_tar([(name, b"bad")]), (10, 0))
        assert list(outside.iterdir()) == [sentinel]
    finally:
        link.rmdir() if WINDOWS else link.unlink()

    extract(python_tar(items), (6, 0), memory=low)
    extract(python_tar(items), (0, len(items)), output=1284, memory=high, entries=5, size=768)
    for name, data in items:
        if name.endswith("/"):
            assert (root / name).is_dir()
        else:
            assert (root / name).read_bytes() == data
    (root / "existing").write_bytes(b"old")
    extract(python_tar([first, ("existing", b"new")]), (11, 1))
    assert (root / "first").read_bytes() == b"abc"
    assert (root / "existing").read_bytes() == b"old"
    assert sorted(p.name for p in root.iterdir()) == sorted(
        ["d", "empty", "a"*155, "c"*100, "first", "existing"])


if __name__ == "__main__":
    if not __debug__:
        raise SystemExit("run without Python -O so assertions are active")
    scratch = ROOT / "target"
    scratch.mkdir(exist_ok=True)
    for opt in (0, 2):
        with tempfile.TemporaryDirectory(dir=scratch, prefix="tar-") as folder:
            tmp = Path(folder)
            library = compile_library(tmp, opt)
            try:
                exercise(library, tmp)
            finally:
                if WINDOWS:
                    import _ctypes
                    _ctypes.FreeLibrary(library._handle)
    print("ok")
