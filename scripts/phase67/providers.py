"""Build both OpenSSL profiles and static DNS providers on the packaging host, never on the user's machine."""
import argparse
from concurrent.futures import ThreadPoolExecutor
import hashlib
import os
import re
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
sys.path.insert(0, str(HERE.parent / "phase63"))
from install import sources, digest


def key(abi, kind, root):
    sums = (root / "SHA256SUMS").read_bytes()
    return kind + "-" + hashlib.sha256(f"standalone-v1:{abi}:".encode() + sums).hexdigest()


def validate(folder, pin, abi):
    index = folder / "index"
    if digest(index) != pin:
        raise ValueError("provider index digest mismatch")
    vendor = ROOT / "third_party"
    profiles = {key(abi, kind, vendor / "tls"): kind == "tls-asm"
                for kind in ("tls-portable", "tls-asm")}
    dns = key(abi, "cares", vendor / "cares")
    entries = [line.split()[0] for line in index.read_text().splitlines()]
    suffix = r"\.o" if abi == "linux-gnu" else ""
    objects = [k for k in entries if re.fullmatch(r"object-[a-f0-9]{64}" + suffix, k)]
    if (len(entries) != len(set(entries)) or set(entries) != {*profiles, dns, *objects}
            or (objects and len(objects) != 4)):
        raise ValueError("incomplete or mismatched provider ABI")
    suffix = ".lib" if abi == "windows-gnu" else ".a"
    required = [folder / dns / "libcares.a", folder / dns / "include/ares.h"]
    for name in profiles:
        required.extend(folder / name / member for member in
                        ("libssl" + suffix, "libcrypto" + suffix, "include/openssl/configuration.h", "complete"))
    for path in required:
        if not path.is_file() or not path.stat().st_size:
            raise ValueError(f"missing provider input: {path}")
    for name, assembly in profiles.items():
        check_profile(folder / name, assembly)


def check_profile(folder, assembly):
    config = (folder / "include/openssl/configuration.h").read_bytes()
    if (b"OPENSSL_NO_ASM" not in config) != assembly:
        raise ValueError("OpenSSL profile mismatch")


def tree(folder):
    h = hashlib.sha256()

    def visit(path):
        for child in sorted(path.iterdir(), key=lambda f: f.name):
            name = child.name.encode()
            h.update(len(name).to_bytes(8, "little") + name)
            if child.is_dir():
                h.update(b"D")
                visit(child)
            else:
                h.update(b"F" + child.stat().st_size.to_bytes(8, "little"))
                h.update(child.read_bytes())
        h.update(bytes(8))

    visit(folder)
    return h.hexdigest()


def prepare(abi, build, dest):
    tls, cares = (ROOT / "third_party" / name for name in ("tls", "cares"))
    for name, path, expected in sources(tls, cares):
        if digest(path) != expected:
            raise ValueError(f"provider source mismatch: {name}")
    windows = abi == "windows-gnu"
    cc = (["x86_64-w64-mingw32-clang"] if windows else
          [os.environ.get("TN_ZIG", "zig"), "cc", "-target", "x86_64-linux-gnu.2.28"])
    env = dict(os.environ, CC=" ".join(cc), CFLAGS="-O2 -g0", AR="llvm-ar", RANLIB="llvm-ranlib")
    opts = (tls / "configure-options.txt").read_text().split()
    entries = []
    for assembly in (False, True):
        work = build / ("asm" if assembly else "portable")
        work.mkdir(parents=True)
        configure = Path(os.path.relpath(tls / "openssl-3.5.9/Configure", work)).as_posix()
        flags = [opt for opt in opts if not assembly or opt != "no-asm"]
        subprocess.run(["perl", configure, "mingw64" if windows else "linux-x86_64",
                        *flags], env=env, cwd=work, check=True)
        subprocess.run([os.environ.get("MAKE", "make"), "-j6", "build_libs"], cwd=work, check=True)
        entries.append(stage_tls(abi, work, dest, assembly))
    entries.append(stage_dns(abi, build, dest, cc))
    write_index(dest, entries)


def stage_tls(abi, build, dest, assembly):
    tls = ROOT / "third_party/tls"
    src = tls / "openssl-3.5.9"
    windows = abi == "windows-gnu"
    check_profile(build, assembly)
    ssl = dest / key(abi, "tls-asm" if assembly else "tls-portable", tls)
    for base in (src, build):
        for path in (base / "include").rglob("*.h"):
            target = ssl / path.relative_to(base)
            target.parent.mkdir(parents=True, exist_ok=True)
            shutil.copyfile(path, target)
    for name in ("libssl", "libcrypto"):
        shutil.copyfile(build / (name + ".a"), ssl / (name + (".lib" if windows else ".a")))
        if not windows:
            subprocess.run(["llvm-strip", "--strip-debug", ssl / (name + ".a")], check=True)
    record = "".join(f"{f.stat().st_size}\t{f.relative_to(ssl).as_posix()}\n"
                     for f in sorted(ssl.rglob("*")) if f.is_file())
    (ssl / "complete").write_bytes(record.encode())

    check_paths(ssl.glob("lib*.*"), build)
    return ssl


def stage_dns(abi, build, dest, cc):
    cares = ROOT / "third_party/cares"
    windows = abi == "windows-gnu"
    dns = dest / key(abi, "cares", cares)
    src = cares / "c-ares-1.34.9"
    include = dns / "include"
    include.mkdir(parents=True)
    for path in (src / "include").glob("*.h"):
        shutil.copyfile(path, include / path.name)
    lib = src / "src/lib"
    flags = ["-O2", "-g0", "-std=c99", "-DCARES_STATICLIB", "-DCARES_BUILDING_LIBRARY",
             "-I", include, "-I", lib, "-I", lib / "include"]
    if windows:
        flags += ["-D_WIN32_WINNT=0x0602"]
    else:
        # The host config targets newer glibc. The Zig 2.28 baseline has
        # getrandom but no arc4random_buf.
        header = (cares / "ares_config-linux.h").read_bytes()
        (build / "ares_config.h").write_bytes(header.replace(b"#define HAVE_ARC4RANDOM_BUF 1", b""))
        flags += ["-DHAVE_CONFIG_H", "-I", build, "-pthread"]

    def compile_one(item):
        i, file = item
        obj = build / f"cares-{i}.o"
        subprocess.run([*cc, *flags, "-c", file, "-o", obj], cwd=lib, check=True)
        return obj

    with ThreadPoolExecutor(5) as pool:
        objects = list(pool.map(compile_one, enumerate((cares / "sources.txt").read_text().splitlines())))
    subprocess.run(["llvm-ar", "crs", dns / "libcares.a", *objects], check=True)
    check_paths([dns / "libcares.a"], build)
    return dns


def check_paths(archives, build):
    for archive in archives:
        data = archive.read_bytes().replace(b"\\", b"/")
        if any(p.as_posix().encode() in data for p in (ROOT, build)):
            raise ValueError(f"local path in {archive.name}")


def write_index(dest, entries):
    (dest / "index").write_bytes("".join(f"{p.name} {tree(p)}\n" for p in sorted(entries)).encode())


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("abi", choices=["windows-gnu", "linux-gnu"])
    parser.add_argument("dest", type=Path)
    args = parser.parse_args()
    args.dest = args.dest.resolve()
    with tempfile.TemporaryDirectory(dir=args.dest.resolve().parent) as tmp:
        stage = Path(tmp) / "providers"
        prepare(args.abi, Path(tmp) / "build", stage)
        validate(stage, digest(stage / "index"), args.abi)
        stage.rename(args.dest)
    print(digest(args.dest / "index"))
