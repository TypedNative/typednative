"""Rehearse I3 on a disposable, offline Windows guest with the signed I5 media."""
import argparse
import io
import os
from pathlib import Path
import shutil
import subprocess
import sys
import time
import tempfile
import zipfile

from lifecycle_windows import HERE, exercise, require


def media(signed, old, python, tools, output):
    import pycdlib
    from rebuild import WIN
    from rehearsal import verify_legacy
    from verify_signed import verify

    verify(signed)
    verify_legacy(old)
    if output.exists():
        raise FileExistsError(output)
    image = pycdlib.PyCdlib()
    image.new(interchange_level=3, joliet=3)
    for folder in ("runner", "current", "old", "phase67"):
        image.add_directory("/" + folder.upper(), joliet_path="/" + folder)

    index = iter(range(10000))  # Keep ISO aliases short. Joliet preserves release filenames.

    def add(path, folder):
        image.add_file(str(path), iso_path=f"/{folder.upper()}/F{next(index)};1",
                       joliet_path=f"/{folder}/{path.name}")

    for path in python.iterdir():
        if path.is_file() and path.suffix.lower() in {".exe", ".dll", ".zip", ".pyd", "._pth"}:
            add(path, "runner")
    for module in ("lifecycle_windows.py", "guest_windows.py"):
        add(HERE / module, "runner")
    add(HERE.parent / "phase67/runtime.tn", "phase67")
    for folder, source, version, ext in (("current", signed, "0.0.2", ".tar.zst"),
                                         ("old", old, "0.0.1", ".tar")):
        for name in ("SHA256SUMS", "SHA256SUMS.minisig", "verified.json",
                     f"v{version}.tag", f"tn-{version}-{WIN}{ext}"):
            add(source / name, folder)
    add(signed / "tn-sdk-0.0.2-windows-x64.exe", "current")
    image.add_file(str(tools), iso_path="/TOOLS.ZIP;1", joliet_path="/tools.zip")
    cmd = (b'@echo off\r\n"%~dp0runner\\python.exe" -B -u "%~dp0runner\\guest_windows.py" run\r\n'
           b'echo TN_VM_EXIT=%errorlevel%\r\n')
    image.add_fp(io.BytesIO(cmd), len(cmd), iso_path="/GATE.CMD;1", joliet_path="/GATE.CMD")
    image.write(str(output))
    image.close()


def guest(root, work):
    require(os.name == "nt" and sys.getwindowsversion().build >= 26100, "expected Windows 26100+")
    for variable in ("ProgramFiles", "ProgramFiles(x86)"):
        for product in ("Microsoft Visual Studio", "Windows Kits", "LLVM"):
            require(not (Path(os.environ[variable]) / product).exists(), product)
    for tool in ("cl", "msbuild", "link", "clang", "zig", "tn", "git", "minisign"):
        require(not shutil.which(tool), f"unexpected installed tool: {tool}")
    print("I3 clean guest", sys.getwindowsversion())
    current = root / "current"
    old = root / "old"
    untrusted = work / "untrusted"
    untrusted.mkdir()
    for name in ("SHA256SUMS", "verified.json", "v0.0.2.tag"):
        shutil.copyfile(current / name, untrusted / name)
    shutil.copyfile(old / "SHA256SUMS.minisig", untrusted / "SHA256SUMS.minisig")

    def legacy(env):
        # Extract only after the fresh SDK has passed and been removed. No system install.
        tools = work / "legacy-tools"
        with zipfile.ZipFile(root / "tools.zip") as archive:
            archive.extractall(tools)
        if not (tools / "bin/lld-link.exe").exists():
            (tools / "bin/link.exe").rename(tools / "bin/lld-link.exe")

        def paths(*names):
            return os.pathsep.join(str(tools / name) for name in names)

        env.update(PATH=paths("bin") + os.pathsep + env["PATH"],
                   INCLUDE=paths("vc", "ucrt", "shared", "um"),
                   LIB=paths("lib/vc", "lib/ucrt", "lib/um"))
        # No VS registry on Server Core.
        (tools / "bin/clang.cfg").write_text("-fuse-ld=lld\n", encoding="ascii")
        check = subprocess.run([tools / "bin/clang.exe", "-v", "-x", "c", "-", "-o", "probe.exe"],
                               input=b"int main(void) { return 0; }", cwd=tools, env=env,
                               capture_output=True, timeout=120)
        require(check.returncode == 0, check.stderr[-2500:])
        print("I3 legacy tools ready")

    installer = current / "tn-sdk-0.0.2-windows-x64.exe"
    local = work / installer.name
    shutil.copyfile(installer, local)
    require(local.read_bytes() == installer.read_bytes(), "installer copy mismatch")
    exercise(current, old, work, local, untrusted, prepare_legacy=legacy)


def markers(text):
    rows = [row for row in text.splitlines() if row.startswith(("I3 ", "TN_I3_", "TN_VM_EXIT="))]
    expected = [f"I3 {stage} -O{opt} {mode}" for stage in ("clean", "upgraded", "rollback")
                for opt in (0, 2) for mode in ("gc", "owned")]
    expected.insert(4, "I3 legacy tools ready")
    if not rows or not rows[0].startswith("I3 clean guest ") or rows[1:] != [
            *expected, "TN_I3_PASS", "TN_VM_EXIT=0"]:
        raise ValueError("incomplete Windows guest lifecycle")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(dest="action", required=True)
    create = commands.add_parser("media")
    for arg in ("signed", "old", "python", "tools", "output"):
        create.add_argument(arg, type=Path)
    commands.add_parser("run")
    commands.add_parser("check").add_argument("log", type=Path)
    args = parser.parse_args()
    if args.action == "media":
        media(args.signed.resolve(), args.old.resolve(), args.python, args.tools, args.output)
    elif args.action == "run":
        import ctypes

        # Fail on missing DLLs without UI.
        ctypes.windll.kernel32.SetErrorMode(0x8001)
        temp = Path(tempfile.mkdtemp(prefix="i3-", dir=Path.home()))
        try:
            guest(HERE.parent, temp)
        finally:
            # Handle deep cache paths and pending deletions.
            for delay in (0.1, 0.3, 1, 2, None):
                try:
                    shutil.rmtree("\\\\?\\" + str(temp))
                    break
                except OSError as error:
                    if delay is None or error.winerror not in (5, 32, 145):
                        if error.winerror == 145:
                            print("remaining entries", os.listdir(error.filename)[:4])
                        raise
                    time.sleep(delay)
    else:
        markers(args.log.read_text(encoding="utf-8"))
        print("Windows guest passed 12/12")
