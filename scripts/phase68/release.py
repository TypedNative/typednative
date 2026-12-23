"""Stage a local standalone pair for the existing Phase 65 signing gate."""
import argparse
from concurrent.futures import ThreadPoolExecutor
import hashlib
import json
from pathlib import Path
import shutil
import subprocess
import sys
import tarfile
import tomllib

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "scripts/phase65"))
from sign import TARGETS, companions, digest, inventory, require
sys.path.insert(0, str(ROOT / "scripts/phase67"))
from zig_runtimes import FILES as ZIG_RUNTIMES


def git(*args):
    return subprocess.check_output(["git", *args], cwd=ROOT, text=True).strip()


def inspect_sdk(path, target):
    info = json.loads(path.with_suffix(".json").read_bytes())
    require(info["target"] == target and info["tar"] == digest(path), "wrong SDK or digest")
    os_name = "windows" if target == TARGETS[0] else "linux"
    exe = "bin/tn.exe" if os_name == "windows" else "bin/tn"
    with tarfile.open(path, "r:") as tar:
        def read(name):
            item = tar.getmember(name)
            require(item.isfile(), f"expected regular file {name}")
            return tar.extractfile(item).read()

        manifest = read("phase63.json")
        require(hashlib.sha256(manifest).hexdigest() == info["manifest"], "manifest mismatch")
        files = json.loads(manifest)["sha256"]
        require(len(tar.getmembers()) == len(files) + 1 and
                set(tar.getnames()) == set(files) | {"phase63.json"}, "unexpected archive members")
        require(files[exe] == info["compiler"] == hashlib.sha256(read(exe)).hexdigest(),
                "compiler mismatch")
        require(read(f"bin/native/{os_name}-gnu/default") == b"1\n", "missing toolchain")
        audit = json.loads(read("share/typednative/audit/components.json"))
        require(audit["manager_sha256"] == info["manager"] and audit["target"] == target,
                "wrong toolchain audit")
        if os_name == "linux":
            pins = audit.get("zig_runtimes", {})
            require(set(pins) == set(ZIG_RUNTIMES), "missing Linux runtime archives")
            for name, pin in pins.items():
                member = "bin/native/linux-gnu/tn-rt/" + name
                require(files[member] == pin == hashlib.sha256(read(member)).hexdigest(),
                        "Linux runtime digest mismatch")
        index = read("share/typednative/native/index").decode().splitlines()
        if os_name == "linux":
            objects = [line.split() for line in index if line.startswith("object-")]
            require(len({name for name, _ in objects}) == len(objects) == 4, "missing runtime variants")
            for name, pin in objects:
                member = "share/typednative/native/" + name
                require(files[member] == pin == hashlib.sha256(read(member)).hexdigest(),
                        "TypeNative runtime digest mismatch")
        for kind in ("cares-", "tls-asm-", "tls-portable-"):
            require(any(line.startswith(kind) for line in index), f"missing {kind}")
    return info


def compress(src, dest, info):
    from compression import zstd
    require(0 < src.stat().st_size == info["bytes"] < 1 << 30, "invalid TAR size")
    with src.open("rb") as raw, zstd.open(dest, "xb", level=19) as packed:
        shutil.copyfileobj(raw, packed, 1 << 20)
    with zstd.open(dest, "rb") as decoded:
        require(hashlib.file_digest(decoded, "sha256").hexdigest() == info["tar"],
                "Zstandard round-trip mismatch")
    info["zstd"] = digest(dest)


def stage(args):
    require(not git("status", "--porcelain"), "stage from a clean checkout")
    rev = git("rev-parse", "HEAD")
    version = tomllib.loads((ROOT / "Cargo.toml").read_text())["workspace"]["package"]["version"]
    report = dict(version=version, revision=rev, tree=git("rev-parse", "HEAD^{tree}"), targets={})
    paths = [args.windows, args.linux]
    for target, path in zip(TARGETS, paths):
        report["targets"][target] = inspect_sdk(path, target)
    for target, path in zip(TARGETS, paths):
        info = report["targets"][target]
        require(info.get("revision") == rev and info.get("version") == version,
                f"rebuild {path} from the current clean checkout")
    out = args.out
    out.mkdir(parents=True, exist_ok=False)
    if not args.plain_tar:
        report["compression"] = "zstd"
    files = [out / "verified.json"]

    def archive(target, path):
        dest = out / f"tn-{version}-{target}.tar"
        if args.plain_tar:
            shutil.copyfile(path, dest)
        else:
            dest = dest.with_suffix(".tar.zst")
            compress(path, dest, report["targets"][target])
        return dest

    with ThreadPoolExecutor(max_workers=2) as pool:
        files.extend(pool.map(archive, TARGETS, paths))
    editor = ROOT / "editors/vscode"
    ext_version = json.loads((editor / "package.json").read_bytes())["version"]
    assets = companions(version, ext_version)
    report["companions"] = {}
    for platform, name in zip(("win32-x64", "linux-x64"), assets[2:]):
        dest = out / name
        shutil.copyfile(editor / name, dest)
        subprocess.run([sys.executable, "-I", "-B", editor / "scripts/check-vsix.py",
                        dest, platform], check=True)
        report["companions"][name] = digest(dest)
    for target, name, src in zip(TARGETS, assets, args.managers):
        require(digest(src) == report["targets"][target]["manager"], "wrong SDK installer")
        shutil.copyfile(src, out / name)
        report["companions"][name] = digest(out / name)
    files[0].write_bytes((json.dumps(report, indent=2, sort_keys=True) + "\n").encode())
    (out / "SHA256SUMS").write_bytes("".join(f"{digest(p)}  {p.name}\n" for p in files).encode())
    inventory(out, "v" + version, rev)
    print("Staged", version, rev, out)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for arg in ("windows", "linux", "out"):
        parser.add_argument(arg, type=Path)
    parser.add_argument("--managers", type=Path, required=True, nargs=2, metavar=("WIN", "LINUX"))
    parser.add_argument("--plain-tar", action="store_true", help="legacy format for A/B tests")
    stage(parser.parse_args())
