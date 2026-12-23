"""Validate the local Windows GNU ZIP in an isolated SDK directory and environment."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import tempfile
import zipfile

from windows_package import BASE, NOTICES, SHA, selection

HERE = Path(__file__).resolve().parent


def require(ok, message):
    if not ok:
        raise RuntimeError(message)


def check(package, tn, root):
    sdk = root / "SDK bin"
    sdk.mkdir()
    with zipfile.ZipFile(package) as archive:
        expected = {BASE + name for name in selection() + ["NOTICES.md", "manifest.json"]}
        require(len(archive.namelist()) == len(expected) and set(archive.namelist()) == expected,
                "unexpected package contents")
        manifest = json.loads(archive.read(BASE + "manifest.json"))
        require(manifest["sha256"] == SHA, "wrong source")
        archive.extractall(sdk)
    native = sdk / BASE
    for name in selection() + ["NOTICES.md"]:
        path = native / name
        with path.open("rb") as file:
            require(manifest["files"][name] == dict(size=path.stat().st_size,
                    sha256=hashlib.file_digest(file, "sha256").hexdigest()), name)
    require(all((native / name).stat().st_size for name in NOTICES), "missing notices")
    program = sdk / "tn.exe"
    shutil.copyfile(tn, program)
    windows = Path(os.environ["SystemRoot"])
    env = dict(SystemRoot=str(windows), WINDIR=str(windows), TEMP=str(root), TMP=str(root),
               PATH=os.pathsep.join(map(str, [windows / "System32", windows])),
               USERPROFILE=str(root), TN_TOOLCHAIN="llvm-mingw", TN_DAEMON="0",
               TN_RUNTIME_CACHE_DIR=str(root / "rt"), TN_INCR_DIR=str(root / "incr"))
    for name in ("clang", "cl", "link", "ld.lld", "x86_64-w64-mingw32-clang"):
        require(shutil.which(name, path=env["PATH"]) is None, f"unexpected host tool {name}")

    def run(*args, fail=False):
        proc = subprocess.run(args, env=env, cwd=root, text=True, errors="replace",
                              capture_output=True, timeout=180)
        require(bool(proc.returncode) == fail, (args, proc.stdout, proc.stderr))
        return proc

    cc = native / "bin/clang-23.exe"
    info = json.loads(run(program, "doctor", "--json").stdout)
    require(info["ok"] and cc.samefile(info["clang"]), info)
    sources = root / "headers.c"
    sources.write_bytes((HERE / "windows_headers.c").read_bytes() +
                        b"\nint main(void){return 0;}\n")
    log = run(cc, "-D_WIN32_WINNT=0x0A00", "-DNTDDI_VERSION=0x0A00000C",
              "-H", "-Wl,--verbose", sources, "-lws2_32", "-lbcrypt", "-o", "check.exe")
    headers, inputs = set(), set()
    for line in (log.stderr + log.stdout).splitlines():
        if line.startswith(".") and line.lstrip(".").startswith(" "):
            header = Path(line.lstrip(". ").strip()).resolve()
            require(header.is_relative_to(native), f"external header {header}")
            headers.add(header)
        if line.startswith("ld.lld: Reading "):
            entry = line.removeprefix("ld.lld: Reading ")
            if not Path(entry).is_absolute() and "(" in entry:
                # LLD identifies extracted members by archive basename.
                require(entry.partition("(")[0] in {p.name for p in inputs}, entry)
                continue
            item = Path(entry).resolve()
            require(item.is_relative_to(native) or item.parent == root, f"external input {item}")
            inputs.add(item)
    wanted = {p for p in native.rglob("*.h")}
    require(headers == wanted and inputs, f"header coverage mismatch: {headers ^ wanted}")
    print(len(headers), "headers and", len(inputs), "linker inputs traced", flush=True)
    run(root / "check.exe")
    source = root / "app.tn"
    source.write_text("function main(): void { println(42); }\n")
    for opt in ("-O0", "-O2"):
        for mode in ([], ["--no-gc"]):
            exe = root / f"app{opt}-{len(mode)}.exe"
            run(program, "build", source, opt, *mode, "-o", exe)
            require(run(exe).stdout.strip() == "42", exe)
            require(run(program, "run", source, opt, *mode).stdout.strip() == "42", mode)
            if opt == "-O0":
                require(exe.with_suffix(".pdb").is_file(), "missing PDB")
            print(opt, mode or "GC", "build and run passed", flush=True)
    udp = root / "udp.tn"
    shutil.copyfile(HERE.parents[1] / "tests/net_async/udp_zero.tn", udp)
    require(run(program, "run", udp).stdout.splitlines() == ["0", "zero-datagram"],
            "loopback datagram failed")
    print("UDP loopback passed", flush=True)
    env["TN_LLVM_MINGW"] = str(root / "missing.exe")
    require("TN_LLVM_MINGW" in run(program, "doctor", fail=True).stdout, "override ignored")
    del env["TN_LLVM_MINGW"]
    cc.rename(cc.with_suffix(".disabled"))
    require(not json.loads(run(program, "doctor", "--json", fail=True).stdout)["ok"],
            "incomplete bundle should fail")


def require_clean_host():
    # Catch custom installations recorded by VS Setup as well as conventional paths.
    for variable in ("ProgramFiles", "ProgramFiles(x86)"):
        directory = Path(os.environ[variable]) / "Microsoft Visual Studio"
        require(not directory.exists(), f"Visual Studio directory present: {directory}")
    instances = Path(os.environ["ProgramData"]) / "Microsoft/VisualStudio/Packages/_Instances"
    require(not instances.exists(), f"Visual Studio setup records present: {instances}")
    for name in ("cl.exe", "link.exe", "msbuild.exe"):
        require(shutil.which(name) is None, f"host development tool found: {name}")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("package", type=Path)
    parser.add_argument("tn", type=Path)
    parser.add_argument("--require-no-vs", action="store_true")
    args = parser.parse_args()
    if args.require_no_vs:
        require_clean_host()
    with tempfile.TemporaryDirectory(prefix="tn-gnu-") as temp:
        check(args.package, args.tn.resolve(strict=True), Path(temp).resolve())
