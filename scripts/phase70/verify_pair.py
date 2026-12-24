"""Verify the complete I2 inventory including runtime variants and both VSIX files."""
from compression import zstd
import hashlib
import json
from pathlib import Path
import re
import sys
import tarfile
import tomllib
from zipfile import ZipFile

from linux_sdk import LGPL_SHA
from rebuild import GNU, WIN, HERE, digest, output, run

sys.path.insert(0, str(HERE.parent / "phase68"))
sys.path.insert(0, str(HERE.parent / "phase67"))
import release
from sign import inventory, companions, require
from standalone import audit_elf, imports, ZIG_SHA, WIN_SHA


def compare(first, second):
    if first != second:
        changed = [key for key in first.keys() | second.keys() if first.get(key) != second.get(key)]
        raise ValueError(f"independent builds differ: {changed}")


def audit_tar(path, info, src):
    with tarfile.open(path, "r:") as tar:
        def read(name):
            return tar.extractfile(name).read()

        def check(name, expected=None, *, allow_empty=False):
            data = read(name)
            require((allow_empty or data) and (expected is None or hashlib.sha256(data).hexdigest() == expected),
                    f"invalid {name}")

        files = json.loads(read("phase63.json"))["sha256"]
        require(len(files) + 1 == info["files"], "wrong file count")
        # The SDK packager writes hardlinks only to an earlier identical component.
        seen = {}
        for item in tar:
            if item.name == "phase63.json":
                continue
            if item.islnk():
                require(item.linkname in seen and files[item.name] == seen[item.linkname],
                        f"invalid hard link {item.name}")
            else:
                require(item.isfile(), f"unexpected member {item.name}")
                check(item.name, files[item.name], allow_empty=True)
            seen[item.name] = files[item.name]
        for name in ("LICENSE-MIT", "LICENSE-APACHE", "THIRD_PARTY_NOTICES.md"):
            check("share/typednative/licenses/" + name, digest(src / name))
        prefix = "share/typednative/audit/"
        check(prefix + "COPYRIGHT-library.html")
        notices = read(prefix + "manager-notices.txt")
        report = json.loads(read(prefix + "components.json"))
        rows = report["manager_dependencies"]
        require(rows and all(row["notices"] and f'{row["name"]} v{row["version"]}'.encode() in notices
                             for row in rows), "manager notices missing")
        windows = info["target"] == WIN
        require(report["toolchain_sha256"] == (WIN_SHA if windows else ZIG_SHA), "toolchain pin")
        if windows:
            for name in ("THIRD_PARTY.txt", "LICENSE.TXT", "NOTICES.md",
                         "x86_64-w64-mingw32/share/mingw32/COPYING.MinGW-w64-runtime.txt"):
                check("bin/native/windows-gnu/" + name)
        else:
            check(prefix + "licenses/LGPL-2.1.txt", LGPL_SHA)
            for name in ("LICENSE", "lib/libc/glibc/LICENSES", "lib/libc/glibc/csu/init.c",
                         "lib/libc/musl/COPYRIGHT", "lib/libc/mingw/COPYING",
                         "lib/libcxx/LICENSE.TXT", "lib/libunwind/LICENSE.TXT"):
                check("bin/native/linux-gnu/" + name)
        return len(rows)


def windows_imports(binary):
    report = output("llvm-readobj", "--coff-imports", binary)
    names = set(re.findall(r"(?im)^\s*Name: (\S+\.dll)\s*$", report.lower()))
    system = {"kernel32.dll", "ntdll.dll", "bcryptprimitives.dll", "userenv.dll"}
    if binary.name == "tn-sdk.exe":
        system.update({"ws2_32.dll", "advapi32.dll", "bcrypt.dll", "user32.dll"})
    require(names and all(n in system or n.startswith("api-ms-win-core-") for n in names),
            f"review native dependencies of {binary.name}: {names}")
    return sorted(names)


def verify(stage, revision):
    src = stage / "src"
    require(output("git", "rev-parse", "HEAD", cwd=src) == revision and
            not output("git", "status", "--porcelain", cwd=src), "wrong or dirty checkout")
    run(sys.executable, "-B", "scripts/phase65/notices.py", cwd=src)
    folder = stage / "final/candidate"
    manifest = output("git", "show", revision + ":Cargo.toml")
    version = tomllib.loads(manifest)["workspace"]["package"]["version"]
    inventory(folder, "v" + version, revision)
    report = json.loads((folder / "verified.json").read_bytes())
    editor = src / "editors/vscode"
    extension = json.loads((editor / "package.json").read_bytes())["version"]
    names = companions(version, extension)
    expected = {"verified.json", "SHA256SUMS", *names}
    result = {"revision": revision, "tree": report["tree"], "targets": {}}
    for i, triple in enumerate((WIN, GNU)):
        win = triple == WIN
        path = stage / ("windows.tar" if win else "final/linux.tar")
        info = release.inspect_sdk(path, triple)
        archive = folder / f"tn-{version}-{triple}.tar.zst"
        expected.add(archive.name)
        require(info["revision"] == revision and info["version"] == version and
                dict(info, zstd=digest(archive)) == report["targets"][triple], "wrong SDK report")
        with zstd.open(archive, "rb") as decoded:
            require(hashlib.file_digest(decoded, "sha256").hexdigest() == info["tar"],
                    "compressed bytes do not reproduce the audited SDK")
        count = audit_tar(path, info, src)
        platform = "win32-x64" if win else "linux-x64"
        vsix = folder / names[i + 2]
        run(sys.executable, "-I", "-B", editor / "scripts/check-vsix.py", vsix, platform)
        deps = {}
        for stem in ("tn", "tn-sdk", "typednative-lsp"):
            binary = src / "target" / triple / "release" / (stem + (".exe" if win else ""))
            content = binary.read_bytes().lower()
            for local in (src, stage / "workspace", Path.home()):
                for path in (str(local), local.as_posix()):
                    for encoding in ("utf8", "utf-16-le"):
                        require(path.lower().encode(encoding) not in content,
                                f"local build path in {binary.name}")
            if win:
                deps[stem] = windows_imports(binary)
            else:
                audit_elf(binary, "gnu")
                deps[stem] = imports(binary)
            if stem == "typednative-lsp":
                with ZipFile(vsix) as z:
                    require(z.read(f"extension/server/{platform}/{binary.name}") == binary.read_bytes(),
                            "unexpected VSIX server")
                    license_text = z.read("extension/LICENSE.txt")
                    for filename in ("LICENSE-MIT", "LICENSE-APACHE", "THIRD_PARTY_NOTICES.md"):
                        require((src / filename).read_bytes() in license_text, f"VSIX missing {filename}")
            else:
                require(digest(binary) == info["compiler" if stem == "tn" else "manager"],
                        f"unexpected executable {stem}")
        result["targets"][triple] = dict(files=info["files"], tar=info["tar"], imports=deps,
                                          manager_packages=count)
    require(set(p.name for p in folder.iterdir()) == expected, "unexpected candidate files")
    result["artifacts"] = {n: dict(sha256=digest(folder / n), bytes=(folder / n).stat().st_size)
                           for n in sorted(expected)}
    return result
