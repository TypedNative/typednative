"""Build a deterministic Windows x64 GNU companion ZIP from the pinned UCRT release."""
import argparse
import hashlib
import json
from pathlib import Path
import tempfile
import zipfile

SOURCE = "llvm-mingw-20261215-ucrt-x86_64"
SHA = "3a8a99a53ba23f48e8f9c41214e3170a97aeb1b0b7d9dd2eb4e2c514669a2797"
BASE = "native/windows-gnu/"
TARGET = "x86_64-w64-mingw32"
HERE = Path(__file__).resolve().parent
NOTICES = ["LICENSE.TXT"] + [
    f"{TARGET}/share/mingw32/COPYING{suffix}" for suffix in
    ("", ".MinGW-w64.txt", ".MinGW-w64-runtime.txt", ".winpthreads.txt", ".winstorecompat.txt")
]


def selection():
    files = set(NOTICES)
    files.update("bin/" + name for name in (
        "clang-23.exe", "libclang-cpp.dll", "libLLVM-23.dll", "libc++.dll", "libunwind.dll",
        "ld.lld.exe", "x86_64-w64-windows-gnu.cfg", "mingw32-common.cfg"))
    files.add("lib/clang/23/lib/windows/libclang_rt.builtins-x86_64.a")
    libs = "mingw32 unwind moldname mingwex msvcrt advapi32 shell32 user32 kernel32 ws2_32 bcrypt"
    files.update(f"{TARGET}/lib/lib{name}.a" for name in libs.split())
    files.update(f"{TARGET}/lib/{name}.o" for name in ("crtbegin", "crt2", "crtend"))
    files.update((HERE / "windows_headers.txt").read_text().splitlines())
    return sorted(files)


def pack(source, output):
    if source.resolve() == output.resolve():
        raise ValueError("separate input and output required")
    output.parent.mkdir(parents=True, exist_ok=True)
    with source.open("rb") as stream, tempfile.TemporaryDirectory(dir=output.parent) as tmp:
        if hashlib.file_digest(stream, "sha256").hexdigest() != SHA:
            raise ValueError("expected the pinned LLVM-MinGW 20261215 UCRT x86_64 ZIP")
        stage = Path(tmp) / "package.zip"
        entries = {}

        def add(name, data):
            info = zipfile.ZipInfo(BASE + name)
            info.create_system = 3
            info.external_attr = 0o100644 << 16
            dest.writestr(info, data, compress_type=zipfile.ZIP_DEFLATED, compresslevel=6)

        with zipfile.ZipFile(stream) as src, zipfile.ZipFile(stage, "w") as dest:
            original = sum(e.file_size for e in src.infolist())
            for name in selection() + ["NOTICES.md"]:
                data = ((HERE / "windows_notices.md").read_bytes().replace(b"\r\n", b"\n")
                        if name == "NOTICES.md" else src.read(f"{SOURCE}/{name}"))
                entries[name] = dict(size=len(data), sha256=hashlib.sha256(data).hexdigest())
                add(name, data)
            manifest = dict(source=SOURCE, sha256=SHA, files=entries)
            add("manifest.json", json.dumps(manifest, sort_keys=True, indent=2).encode())
        with zipfile.ZipFile(stage) as check:
            size = sum(e.file_size for e in check.infolist())
        stage.replace(output)
    print(f"{original} -> {size} bytes extracted, {source.stat().st_size} -> "
          f"{output.stat().st_size} bytes compressed, {len(entries)} inventoried files")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("source", type=Path)
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    pack(args.source, args.output)
