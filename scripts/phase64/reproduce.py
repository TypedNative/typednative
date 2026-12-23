"""Build two isolated distributions from one Git revision. Python 3.11+."""
import argparse
import hashlib
from itertools import chain
import io
import json
import os
from pathlib import Path
import subprocess
import sys
import tarfile
import tempfile
import tomllib

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "scripts/phase63"))
from install import EXAMPLES, PROGRAMS, MANIFEST, digest, legal_files, manifest, native_component, native_files, sources

WINDOWS = "x86_64-pc-windows-msvc"
LINUX = "x86_64-unknown-linux-gnu"


def output(*cmd, cwd=ROOT):
    return subprocess.check_output(cmd, cwd=cwd, text=True).strip()


def sha(data):
    return hashlib.sha256(data).hexdigest()


def package(root, binary, target, dest, native=None, *, baseline=None, extra=()):
    """Use the installer's pinned inventory. Ignore host times, uid and mode."""
    name = "bin/tn.exe" if target == WINDOWS else "bin/tn"
    providers = {}
    vendor = root / "third_party"
    # A single index pin scopes this table to one target/toolchain pack.
    # The optional I7 comparison stream receives exactly the same inputs.
    components = {}
    with tarfile.open(dest, "w", format=tarfile.GNU_FORMAT) as tar:
        def add(path, data, mode=0o644):
            entry = tarfile.TarInfo(path)
            entry.size = len(data)
            entry.mode = mode
            if baseline is not None:
                baseline.addfile(entry, io.BytesIO(data))
            slot = native_component(path)
            if slot is not None:
                prior = components.setdefault((slot, providers[path]), path)
                if prior != path:
                    entry.type = tarfile.LNKTYPE
                    entry.linkname = prior
                    entry.size = 0
                    tar.addfile(entry)
                    return
            tar.addfile(entry, io.BytesIO(data))

        compiler = binary.read_bytes()
        for path in (str(root), root.as_posix()):
            if path.encode() in compiler or path.encode("utf-16-le") in compiler:
                raise ValueError(f"checkout path in {binary}")
        add(name, compiler, 0o755)
        for path, src, expected in chain(sources(vendor / "tls", vendor / "cares"), legal_files(root),
                                         native_files(*native) if native else ()):
            data = src.read_bytes()
            if sha(data) != expected:
                raise ValueError(f"invalid source: {path}")
            providers[path] = expected
            add(path, data)
        for stem, source in PROGRAMS.items():
            for ext, data in (("tn", (root / source).read_bytes()), ("expected", b"ok")):
                path = f"{EXAMPLES}/{stem}.{ext}"
                providers[path] = sha(data)
                add(path, data)
        for path, data, mode in extra:
            if (path in providers or not path.startswith(("bin/native/", "share/typednative/audit/"))
                    or any(part in ("", ".", "..") for part in path.split("/"))
                    or "\\" in path or ":" in path):
                raise ValueError(f"invalid standalone member: {path}")
            providers[path] = sha(data)
            add(path, data, mode)
        record = manifest(sha(compiler), providers, name)
        add(MANIFEST, record)
    return {"compiler": sha(compiler), "manifest": sha(record), "tar": digest(dest),
            "files": len(providers) + 2}


def build(root, target):
    env = os.environ.copy()
    artifacts = root / "target"
    tmp = artifacts / "tmp"
    tmp.mkdir(parents=True, exist_ok=True)
    flags = [f"--remap-path-prefix={root}=/typednative", "-Cstrip=debuginfo"]
    if target == WINDOWS:
        flags += ["-Clink-arg=/Brepro", "-Clink-arg=/INCREMENTAL:NO"]
    env.update(CARGO_TARGET_DIR=str(artifacts), CARGO_BUILD_BUILD_DIR=str(artifacts),
               CARGO_INCREMENTAL="0", TN_DISTRIBUTION="1", TEMP=str(tmp), TMP=str(tmp),
               TMPDIR=str(tmp), CARGO_ENCODED_RUSTFLAGS="\x1f".join(flags))
    for key in ("RUSTFLAGS", "RUSTC_WRAPPER", "RUSTC_WORKSPACE_WRAPPER", "CARGO_BUILD_RUSTFLAGS"):
        env.pop(key, None)
    if target == LINUX and os.name == "nt":
        adapter = artifacts / "gnu_link.exe"
        subprocess.run(["rustc", "--edition=2021", "-Cdebuginfo=0",
                        "scripts/phase64/gnu_link.rs", "-o", adapter],
                       env=env, cwd=root, check=True)
        env["CARGO_TARGET_X86_64_UNKNOWN_LINUX_GNU_LINKER"] = str(adapter)
    subprocess.run(["cargo", "build", "--locked", "--offline", "--release",
                    "-p", "driver", "--bin", "tn", "--target", target],
                   cwd=root, env=env, check=True)
    return artifacts / target / "release" / ("tn.exe" if target == WINDOWS else "tn")


def tools(targets):
    lock = json.loads(Path(__file__).with_name("toolchain.json").read_text())
    actual = {"rustc": output("rustc", "-V"), "cargo": output("cargo", "-V")}
    if WINDOWS in targets and os.name != "nt":
        raise ValueError("Windows packages require an MSVC host")
    if WINDOWS in targets:
        # MSVC prints the version with its help and returns LNK1100.
        help_text = subprocess.run(["link.exe", "/?"], stdout=subprocess.PIPE,
                                   stderr=subprocess.STDOUT).stdout
        actual["link"] = help_text.splitlines()[0].split()[-1].decode("ascii")
    if LINUX in targets and os.name == "nt":
        actual["zig"] = output(os.environ["TN_GATE_ZIG"], "version")
    for key, value in actual.items():
        if value != lock[key]:
            raise ValueError(f"{key}: expected {lock[key]}, found {value}")
    actual["host"] = next(line.removeprefix("host: ") for line in output("rustc", "-vV").splitlines()
                          if line.startswith("host: "))
    if os.name != "nt":
        actual["cc"] = output("cc", "--version").splitlines()[0]
    return actual


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("--rev", default="HEAD")
    p.add_argument("--out", type=Path, required=True)
    p.add_argument("--target", choices=[WINDOWS, LINUX], action="append")
    p.add_argument("--native", nargs=3, action="append", metavar=("TARGET", "DIRECTORY", "SHA256"))
    args = p.parse_args()
    targets = list(dict.fromkeys(args.target or [])) or [WINDOWS if os.name == "nt" else LINUX]
    packs = {}
    for target, folder, pin in args.native or []:
        if target not in targets or target in packs:
            p.error("expected one native package per selected target")
        packs[target] = (Path(folder).resolve(strict=True), pin)
    rev = output("git", "rev-parse", "--verify", "--end-of-options", args.rev + "^{commit}")
    metadata = {"revision": rev, "tree": output("git", "rev-parse", rev + "^{tree}"),
                "tools": tools(targets), "targets": {}}
    out = args.out.resolve()
    out.mkdir(parents=True, exist_ok=False)
    for label in ("a", "independent-b"):
        with tempfile.TemporaryDirectory(prefix=label, dir=out) as tmp:
            root = Path(tmp) / "src"
            subprocess.run(["git", "clone", "--quiet", "--local", "--no-checkout",
                            "-c", "core.autocrlf=false", ROOT, root], check=True)
            subprocess.run(["git", "checkout", "-q", "--detach", rev], cwd=root, check=True)
            if output("git", "status", "--porcelain", cwd=root):
                raise RuntimeError("checkout is not clean")
            version = tomllib.loads((root / "Cargo.toml").read_text())["workspace"]["package"]["version"]
            metadata.update(version=version, cargo_lock=digest(root / "Cargo.lock"))
            for target in targets:
                dest = out / f"tn-{version}-{target}.tar"
                path = dest if label == "a" else out / (dest.name + ".second")
                record = package(root, build(root, target), target, path, packs.get(target))
                print(label, target, record, flush=True)
                if label == "a":
                    metadata["targets"][target] = record
                elif metadata["targets"][target] != record:
                    raise RuntimeError(f"distribution mismatch for {target}: compare {dest} and {path}")
                else:
                    path.unlink()
            if output("git", "status", "--porcelain", cwd=root):
                raise RuntimeError("build modified the checkout")
    (out / "verified.json").write_text(json.dumps(metadata, indent=2, sort_keys=True) + "\n",
                                       encoding="utf-8", newline="\n")


if __name__ == "__main__":
    main()
