"""Build an unsigned, target-specific standalone SDK for the Phase 67 clean gates."""
import argparse
import json
import os
from pathlib import Path
import re
import subprocess
import sys
import tarfile
import tempfile
import tomllib
import zipfile

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
sys.path.insert(0, str(HERE.parent / "phase64"))
from reproduce import LINUX, WINDOWS, digest, package, sha
from providers import validate
import zig_runtimes
from linux_libc import audit as audit_elf
from test_windows_package import audit_imports
from windows_package import BASE, EXTRA, SHA, audit, selection

ZIG = "zig-x86_64-linux-0.17.1"
ZIG_SHA = "3581863e3cbcfd0fce0efc682ce7e9e93da96668a977791d356a26d2a7e9b17a"
WIN_SHA = "ffad00427945db6d26d5106ca5b5801e5591119336296dcf830f6d3d43ad785d"
AUDIT = "share/typednative/audit/"
LICENSES = {
    "MIT", "ISC", "BSD-3-Clause", "Apache-2.0 AND ISC", "CDLA-Permissive-2.0",
    "MIT OR Apache-2.0", "Apache-2.0 OR MIT", "MIT/Apache-2.0", "Unlicense OR MIT",
    "Apache-2.0 OR ISC OR MIT", "(MIT OR Apache-2.0) AND Unicode-3.0",
    "Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT",
}


def output(*args):
    return subprocess.check_output(args, cwd=ROOT, text=True, encoding="utf8").strip()


def cargo_inventory(target):
    home = Path(os.environ.get("CARGO_HOME", Path.home() / ".cargo"))
    lock = tomllib.loads((ROOT / "tools/Cargo.lock").read_text(encoding="utf8"))
    checks = {(p["name"], p["version"]): p["checksum"] for p in lock["package"] if "source" in p}
    tree = output("cargo", "tree", "--manifest-path", "tools/sdk/Cargo.toml", "-p", "tn-sdk",
                  "--target", target, "--offline", "--locked", "-e", "normal", "--prefix",
                  "none", "--no-dedupe", "-f", "{p}|{l}")
    notices = bytearray()
    rows = []
    for line in sorted(set(tree.splitlines())):
        if line.startswith("tn-sdk "):
            continue
        coord, license_id = line.split("|")
        name, version = coord.removesuffix(" (proc-macro)").split(" v")
        if license_id not in LICENSES:
            raise ValueError(f"unreviewed license {line}")
        expected = checks[name, version]
        crate = f"{name}-{version}.crate"
        source = next(p for p in home.glob("registry/cache/*/" + crate) if digest(p) == expected)
        notices.extend(f"\n\n{line}\n".encode())
        paths = []
        with tarfile.open(source) as archive:
            for member in archive:
                base = member.name.split("/", 1)[-1]
                if member.isfile() and Path(base).name.lower().startswith(
                        ("license", "licence", "copyright", "notice", "copying")):
                    paths.append(base)
                    notices.extend(f"\n{base}\n".encode() + archive.extractfile(member).read())
        if not paths:
            raise ValueError(f"missing notices for {coord}")
        rows.append(dict(name=name, version=version, license=license_id, checksum=expected, notices=paths))
    if not rows:
        raise ValueError("empty manager inventory")
    return rows, bytes(notices)


def imports(program):
    result = output("llvm-readobj", "--needed-libs", program)
    libs = set(re.findall(r"^  (\S+)$", result, re.M))
    unknown = libs - {"ld-linux-x86-64.so.2", "libc.so.6", "libdl.so.2", "libm.so.6",
                      "libpthread.so.0", "libgcc_s.so.1", "librt.so.1"}
    if unknown or "NeededLibraries [" not in result:
        raise ValueError(f"review ELF dependencies {program}: {result}")
    return sorted(libs)


def zig_manifest(runtimes):
    return json.dumps(dict(source=ZIG, sha256=ZIG_SHA, runtimes=runtimes), sort_keys=True).encode()


def include_zig_file(name):
    # Only the supported x86-64 Linux and Windows ABIs need libc headers.
    # Keep shared x86 headers, glibc, musl, MinGW and all notices.
    directory, _, rest = name.removeprefix("lib/libc/include/").partition("/")
    return (not name.startswith("lib/libc/include/") or not rest
            or directory in {"generic-glibc", "generic-musl", "any-linux-any", "any-windows-any",
                             "x86-linux-any", "x86-linux-gnu", "x86-linux-musl", "x86_64-linux-musl"}
            or rest.split("/")[-1].upper().startswith(("LICENSE", "COPYING", "NOTICE", "COPYRIGHT")))


def standalone(args, target):
    rows, notices = cargo_inventory(target)
    win = target == WINDOWS
    expected = WIN_SHA if win else ZIG_SHA
    if digest(args.toolchain) != expected:
        raise ValueError("unrecognized compiler archive")
    native = "bin/native/" + ("windows-gnu/" if win else "linux-gnu/")
    report = dict(target=target, rust=output("rustc", "-V"), manager_dependencies=rows,
                  toolchain_sha256=expected, manager_sha256=digest(args.manager))
    yield AUDIT + "manager-notices.txt", notices, 0o644
    doc = Path(output("rustc", "--print", "sysroot")) / "share/doc/rust"
    yield AUDIT + "COPYRIGHT-library.html", (doc / "COPYRIGHT-library.html").read_bytes(), 0o644
    for path in sorted((doc / "licenses").glob("*.txt")):
        yield AUDIT + "licenses/" + path.name, path.read_bytes(), 0o644
    yield native + "default", b"1\n", 0o644
    with tempfile.TemporaryDirectory(dir=args.dest.parent) as tmp:
        if win:
            with zipfile.ZipFile(args.toolchain) as archive:
                manifest = json.loads(archive.read(BASE + "manifest.json"))
                if manifest["sha256"] != SHA:
                    raise ValueError("wrong upstream archive")
                for name in selection() + EXTRA + ["manifest.json"]:
                    data = archive.read(BASE + name)
                    audit(name, data)
                    if name != "manifest.json" and sha(data) != manifest["files"][name]["sha256"]:
                        raise ValueError(name)
                    if name.endswith((".exe", ".dll")):
                        archive.extract(BASE + name, tmp)
                    yield native + name, data, 0o755 if name.endswith(".exe") else 0o644
                audit_imports(Path(tmp) / BASE, args.tn, args.manager)
        else:
            for binary in (args.tn, args.manager):
                audit_elf(binary, "gnu")
            required = {"zig", "LICENSE", "lib/libc/glibc/LICENSES", "lib/libc/musl/COPYRIGHT",
                        "lib/libc/mingw/COPYING", "lib/libcxx/LICENSE.TXT", "lib/libunwind/LICENSE.TXT"}
            report["needed"] = {"tn": imports(args.tn), "tn-sdk": imports(args.manager)}
            with tarfile.open(args.toolchain, "r|xz") as archive:
                for entry in archive:
                    if entry.isdir():
                        continue
                    if not entry.isfile() or not entry.name.startswith(ZIG + "/"):
                        raise ValueError(entry.name)
                    name = entry.name[len(ZIG) + 1:]
                    if args.candidate and not include_zig_file(name):
                        continue
                    data = archive.extractfile(entry).read()
                    if data:
                        required.discard(name)
                    if name == "zig":
                        path = Path(tmp) / "zig"
                        path.write_bytes(data)
                        report["needed"]["zig"] = imports(path)
                    yield native + name, data, entry.mode & 0o755
            if required:
                raise ValueError(f"incomplete Zig inventory: {sorted(required)}")
            runtimes = {}
            if args.zig_runtimes:
                directory, pin = args.zig_runtimes
                for name, data in zig_runtimes.verify(Path(directory), pin):
                    runtimes[name] = sha(data)
                    yield native + "tn-rt/" + name, data, 0o644
            report["zig_runtimes"] = runtimes
            yield native + "manifest.json", zig_manifest(runtimes), 0o644
    print(target, len(rows), "locked external packages", report.get("needed", ""), flush=True)
    yield AUDIT + "components.json", json.dumps(report, sort_keys=True, indent=2).encode(), 0o644


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("system", choices=["windows", "linux"])
    for arg in ("tn", "manager", "toolchain", "dest"):
        parser.add_argument(arg, type=Path)
    parser.add_argument("--candidate", action="store_true", help="record the clean release revision")
    parser.add_argument("--providers", nargs=2, required=True, metavar=("DIR", "SHA256"))
    parser.add_argument("--zig-runtimes", nargs=2, metavar=("DIR", "SHA256"))
    args = parser.parse_args()
    if args.system == "windows" and args.zig_runtimes:
        parser.error("--zig-runtimes is specific to Linux")
    if args.system == "linux" and args.candidate and not args.zig_runtimes:
        parser.error("the Linux distribution requires --zig-runtimes DIR SHA256")
    target = WINDOWS if args.system == "windows" else LINUX
    folder, pin = args.providers
    folder = Path(folder)
    validate(folder, pin, args.system + "-gnu")
    if args.system == "linux" and args.candidate:
        if not any(line.startswith("object-") for line in (folder / "index").read_text().splitlines()):
            parser.error("the Linux distribution requires the Phase 68 runtime objects")
    if args.dest.suffix != ".tar":
        parser.error("output must be a .tar archive")
    sources = {p.resolve() for p in (args.tn, args.manager, args.toolchain)}
    if sources.intersection({args.dest.resolve(), args.dest.with_suffix(".json").resolve()}):
        parser.error("use separate input and output files")
    args.dest.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=args.dest.parent) as tmp:
        stage = Path(tmp) / "sdk.tar"
        info = package(ROOT, args.tn, target, stage, native=(folder, pin), extra=standalone(args, target))
        info.update(target=target, manager=digest(args.manager), bytes=stage.stat().st_size)
        if args.candidate:
            if subprocess.check_output(["git", "status", "--porcelain"], cwd=ROOT):
                raise ValueError("candidate packaging requires a clean checkout")
            info.update(revision=subprocess.check_output(["git", "rev-parse", "HEAD"], cwd=ROOT,
                                                         text=True).strip(),
                        version=tomllib.loads((ROOT / "Cargo.toml").read_text())["workspace"]["package"]["version"])
        stage.replace(args.dest)
    args.dest.with_suffix(".json").write_text(json.dumps(info, sort_keys=True, indent=2), encoding="utf8")
    print(info)


if __name__ == "__main__":
    main()
