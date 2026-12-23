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


EXTRA = ["NOTICES.md", "THIRD_PARTY.txt"]
LICENSE_SHA = "e1d378cc156ea5e5932c3a3a5819c007db062c6ba711b2e2c2f31c0837eec26b"

# Evidence for the pinned binaries, not a general static dependency detector.
MARKERS = {
    "bin/libLLVM-23.dll": (
        b"llvm_blake3_hasher_init", b"llvm_regcomp", b"xxHash64", b"ConvertUTF8toUTF16",
        b"getSipHash", b"LLVM was not built with LLVM_ENABLE_ZLIB",
        b"LLVM was not built with LLVM_ENABLE_ZSTD", b"no libxml2"),
    "bin/libclang-cpp.dll": (b"CreateLLVMCodeGen", b"libLLVM-23.dll"),
    "bin/libc++.dll": (b"__cxa_throw", b"libunwind.dll"),
    "bin/libunwind.dll": (b"_Unwind_RaiseException",),
}


def audit(name, data):
    if name == "THIRD_PARTY.txt" and hashlib.sha256(data).hexdigest() != LICENSE_SHA:
        raise ValueError("unexpected third-party notices")
    for marker in MARKERS.get(name, ()):
        if marker not in data:
            raise ValueError(f"review static dependencies of {name}: missing {marker!r}")


def selection():
    files = set(NOTICES)
    files.update("bin/" + name for name in (
        "clang-23.exe", "libclang-cpp.dll", "libLLVM-23.dll", "libc++.dll", "libunwind.dll",
        "ld.lld.exe", "x86_64-w64-windows-gnu.cfg", "mingw32-common.cfg"))
    files.add("lib/clang/23/lib/windows/libclang_rt.builtins-x86_64.a")
    libs = "mingw32 unwind moldname mingwex msvcrt advapi32 shell32 user32 kernel32 ws2_32 bcrypt crypt32 iphlpapi"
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
            extras = {"NOTICES.md": "windows_notices.md", "THIRD_PARTY.txt": "windows_licenses.txt"}
            for name in selection() + EXTRA:
                data = ((HERE / extras[name]).read_bytes().replace(b"\r\n", b"\n")
                        if name in extras else src.read(f"{SOURCE}/{name}"))
                audit(name, data)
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
