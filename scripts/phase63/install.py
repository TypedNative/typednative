"""Stage a native tn and its pinned offline OpenSSL and c-ares sources (Python 3.9+).

  python install.py --tn path/to/tn --out /outside/tn63
  python install.py --out /outside/tn63 --verify --build-twice

Use tn.exe on Windows. Verification works with just this script and the prefix.
Builds need the native LLVM and OpenSSL build tools. Keep the printed manifest
SHA-256 with the release evidence to compare independent installations.
"""

import argparse
import hashlib
import json
import os
from pathlib import Path
import re
import shutil
import stat
import subprocess
import tempfile


TN = "bin/tn.exe" if os.name == "nt" else "bin/tn"
TLS = "share/typednative/tls"
CARES = "share/typednative/cares"
CARES_PIN = "b62a6febf24e1e14db3f64cd52a5507b4df13998618488ec8c8daf8b1adbfda3"
MANIFEST = "phase63.json"
EXAMPLES = "share/typednative/examples"
LICENSES = "share/typednative/licenses"
DOCUMENTS = ("LICENSE-MIT", "LICENSE-APACHE", "THIRD_PARTY_NOTICES.md")
PROGRAMS = {"binary": "crates/driver/tests/phase63_binary.tn",
            "distribution": "scripts/phase63/distribution.tn"}
# Pin the index before using any of its paths. Metadata may be checked out
# with CRLF. Preserve actual bytes because tn embeds them at compile time.
PINS = {
    ".gitattributes": "efc63135a7eec786bd39afd8b44a8bc6d2689eecf4ad9d57a511148f218784ae",
    "README.md": "3f31d480ac4a590018bd8a603b6037936f8635ea9fe31d63d29f779dcc58b55f",
    "manifest.json": "3bb0ed64f5e1ec661e63aa16bc2389acda6b75309e18510690bd39233fe0860c",
    "SHA256SUMS": "a1d8320eff51d30a616e2057be58c9bba342d344425a3ce98e332c3ae68af0f8",
    "configure-options.txt": "9d8bf72b9fd1b81e90679702ccc4d6a69db1529228356e05464b2945c1bb6ebc",
}
PROBE = """import std.crypto;

function main(): i32 {
    let zero: [u8; 32] = [0; 32];
    let one: [u8; 32] = [1; 32];
    if (!crypto.equal_32(zero[..], zero[..]) || crypto.equal_32(zero[..], one[..])) {
        return 1;
    }
    print("ok");
    return 0;
}
"""


def digest(path):
    sha = hashlib.sha256()
    with path.open("rb") as stream:
        for chunk in iter(lambda: stream.read(1024 * 1024), b""):
            sha.update(chunk)
    return sha.hexdigest()


LEGACY_TLS_README = "f8def64bf0a6c1b2940a0972a050fd1b0bb4c078476f8feb3ec04fac79c0714b"


def provider_files(root):
    metadata = {}
    for name, expected in PINS.items():
        if name == "README.md" and root.parent.name == "typenative":
            expected = LEGACY_TLS_README
        data = (root / name).read_bytes()
        if hashlib.sha256(data.replace(b"\r\n", b"\n")).hexdigest() != expected:
            raise ValueError(f"unrecognized TLS metadata: {name}")
        metadata[name] = data
    files = json.loads(metadata["manifest.json"])["files"]
    checksums = {}
    for line in metadata["SHA256SUMS"].decode().splitlines():
        sha, name = line.split("  ", 1)
        checksums[name] = sha
    if files != checksums:
        raise ValueError("OpenSSL source indexes disagree")
    result = {name: hashlib.sha256(data).hexdigest() for name, data in metadata.items()}
    result.update({f"openssl-3.5.9/{name}": sha for name, sha in files.items()})
    return result


def cares_files(root):
    index = (root / "SHA256SUMS").read_bytes()
    if hashlib.sha256(index).hexdigest() != CARES_PIN:
        raise ValueError("unrecognized c-ares source index")
    files = {"SHA256SUMS": CARES_PIN}
    for line in index.decode().splitlines():
        sha, name = line.split("  ", 1)
        files[name] = sha
    return files


def legal_files(root):
    for filename in DOCUMENTS:
        path = root / filename
        check_entry(path)
        if not path.is_file() or not path.stat().st_size:
            raise ValueError(f"empty or invalid license: {filename}")
        yield f"{LICENSES}/{filename}", path, digest(path)


def sources(tls, cares):
    for prefix, root, entries in ((TLS, tls, provider_files(tls)), (CARES, cares, cares_files(cares))):
        for name, sha in sorted(entries.items()):
            src = root / name
            check_entry(src)
            yield f"{prefix}/{name}", src, sha


# Older packages used the same manifest formats under the original directory.
LEGACY = "share/typenative"


NATIVE = "share/typednative/native"


def native_component(path):
    """Stable component slot across I6 variants in one pinned target pack."""
    if not path.startswith(NATIVE + "/"):
        return None
    variant, _, member = path[len(NATIVE) + 1:].partition("/")
    match = re.fullmatch(r"(object|cares|tls-portable|tls-asm)-[a-f0-9]{64}(?:\.o)?", variant)
    if match and (match[1] == "object") == (not member):
        return match[1], member
    return None


def native_files(root, expected):
    """Verify the external I6 pin and expand exactly the indexed objects and trees."""
    check_entry(root)
    index = root / "index"
    check_entry(index)
    if digest(index) != expected:
        raise ValueError("native index digest mismatch")
    yield NATIVE + "/index", index, expected
    seen = {"index"}

    def visit(path, sha):
        for child in sorted(path.iterdir(), key=lambda p: p.name):
            check_entry(child)
            name = child.name.encode()
            sha.update(len(name).to_bytes(8, "little") + name)
            if child.is_dir():
                sha.update(b"D")
                yield from visit(child, sha)
            else:
                data = child.read_bytes()
                sha.update(b"F" + len(data).to_bytes(8, "little"))
                sha.update(data)
                yield NATIVE + "/" + child.relative_to(root).as_posix(), child, hashlib.sha256(data).hexdigest()
        sha.update(bytes(8))

    for line in index.read_text(encoding="ascii").splitlines():
        if not re.fullmatch(r"(object-[a-f0-9]{64}(?:\.o)?|(?:cares|tls-portable|tls-asm)-[a-f0-9]{64}) [a-f0-9]{64}", line):
            raise ValueError("invalid native entry")
        name, pin = line.split()
        if name in seen:
            raise ValueError("duplicate native entry")
        seen.add(name)
        path = root / name
        check_entry(path)
        if name.startswith("object-"):
            actual = digest(path)
            yield NATIVE + "/" + name, path, actual
        else:
            sha = hashlib.sha256()
            yield from visit(path, sha)
            actual = sha.hexdigest()
        if actual != pin:
            raise ValueError(f"native entry digest mismatch: {name}")
    if len(seen) == 1 or seen != {p.name for p in root.iterdir()}:
        raise ValueError("empty or unexpected native inventory")


def manifest(compiler_hash, provider, binary=TN):
    files = {binary: compiler_hash, **provider}
    version = 3 if any(name.startswith((EXAMPLES + "/", LEGACY + "/examples/")) for name in files) else 2
    if any(name.startswith(LICENSES + "/") for name in files):
        version = 4
    if NATIVE + "/index" in files:
        version = 5
    if any(name.startswith("bin/native/") for name in files):
        version = 6
    record = {"format": version, "providers": ["OpenSSL 3.5.9", "c-ares 1.34.9"], "sha256": files}
    return (json.dumps(record, sort_keys=True, indent=2) + "\n").encode("utf-8")


def check_entry(path):
    info = path.lstat()
    attrs = getattr(info, "st_file_attributes", 0)
    if stat.S_ISLNK(info.st_mode) or attrs & getattr(stat, "FILE_ATTRIBUTE_REPARSE_POINT", 0):
        raise ValueError(f"linked entry: {path}")
    if not (stat.S_ISDIR(info.st_mode) or stat.S_ISREG(info.st_mode)):
        raise ValueError(f"unexpected file type: {path}")


def verify(out, expected=None):
    check_entry(out)
    actual = set()
    for path in out.rglob("*"):
        check_entry(path)
        if path.is_file():
            actual.add(path.relative_to(out).as_posix())
    root = "share/typednative"
    if not (out / root).exists() and (out / LEGACY).is_dir():
        root = LEGACY
    provider = {name.replace("share/typednative", root, 1): sha
                for name, _, sha in sources(out / root / "tls", out / root / "cares")}
    if (out / root / "examples").exists():
        for stem in PROGRAMS:
            for ext in ("tn", "expected"):
                name = f"{root}/examples/{stem}.{ext}"
                provider[name] = digest(out / name)
    # Pre-I2 packages have no license directory and retain their original digest.
    if root != LEGACY and (out / LICENSES).exists():
        provider.update((name, sha) for name, _, sha in legal_files(out / LICENSES))
    if root != LEGACY and (out / NATIVE).exists():
        native = out / NATIVE
        provider.update((name, sha) for name, _, sha in native_files(native, digest(native / "index")))
    if (out / "bin/native").exists():
        # Only allow extra paths explicitly covered by the release inventory.
        signed = json.loads((out / MANIFEST).read_bytes())
        if signed["format"] != 6:
            raise ValueError("missing standalone inventory")
        for name in actual:
            if name.startswith(("bin/native/", "share/typednative/audit/")):
                if name not in signed["sha256"]:
                    raise ValueError(f"unlisted standalone member: {name}")
                provider[name] = signed["sha256"][name]
    record = manifest(digest(out / TN), provider)
    if (out / MANIFEST).read_bytes() != record or (expected is not None and record != expected):
        raise ValueError("installation manifest mismatch")
    if actual != {TN, MANIFEST, *provider}:
        raise ValueError("unexpected installation contents")
    if not os.access(out / TN, os.X_OK):
        raise ValueError(f"not executable: {out / TN}")
    for name, sha in provider.items():
        if digest(out / name) != sha:
            raise ValueError(f"provider checksum mismatch: {name}")
    return record


def install(tn, root, out, cares=None):
    if cares is None:
        cares = Path(__file__).resolve().parents[2] / "third_party/cares"
    inputs = list(sources(root, cares))
    inputs.extend(legal_files(Path(__file__).resolve().parents[2]))
    provider = {name: sha for name, _, sha in inputs}
    record = manifest(digest(tn), provider)
    if out.exists() or out.is_symlink():
        check_entry(out)
        if any(out.iterdir()):
            return verify(out, record)
    out.parent.mkdir(parents=True, exist_ok=True)
    # Publish by sibling rename. An identical rerun only verifies existing files.
    with tempfile.TemporaryDirectory(dir=out.parent, prefix=".tn63-") as tmp:
        stage = Path(tmp) / "prefix"
        (stage / TN).parent.mkdir(parents=True)
        shutil.copyfile(tn, stage / TN)
        (stage / TN).chmod(0o755)
        for name, src, _ in inputs:
            dst = stage / name
            dst.parent.mkdir(parents=True, exist_ok=True)
            shutil.copyfile(src, dst)
            dst.chmod(0o644)
        (stage / MANIFEST).write_bytes(record)
        (stage / MANIFEST).chmod(0o644)
        verify(stage, record)
        if out.exists():
            out.rmdir()  # Only an empty prefix can be replaced on Windows.
        stage.rename(out)
    return record


def build_twice(out):
    env = os.environ.copy()
    for key in ("TN_TLS_PROVIDER_DIR", "TN_CARES_PROVIDER_DIR", "TN_TLS_PREBUILT_DIR", "TN_TLS_PREBUILT_SHA256"):
        env.pop(key, None)
    with tempfile.TemporaryDirectory(dir=out.parent, prefix="tn63-") as tmp:
        work = Path(tmp)
        env.update(TN_RUNTIME_CACHE_DIR=str(work / "rt"),
                   TEMP=tmp, TMP=tmp, TMPDIR=tmp)
        source = work / "probe.tn"
        source.write_bytes(PROBE.encode("utf-8"))
        hashes = []
        for run in (1, 2):
            # Distinct outputs require two links while sharing the provider cache.
            cwd = work / str(run)
            cwd.mkdir()
            exe = cwd / ("probe.exe" if os.name == "nt" else "probe")
            subprocess.run([out / TN, "build", "--backend", "llvm", "-O0", source, "-o", exe],
                           cwd=cwd, env=env, check=True)
            result = subprocess.run([exe], cwd=cwd, env=env, check=True, stdout=subprocess.PIPE)
            if result.stdout != b"ok":
                raise ValueError(f"build {run}: unexpected probe output {result.stdout!r}")
            hashes.append(digest(exe))
            print(f"build {run}: ok sha256={hashes[-1]}")
        print(f"byte_identical={hashes[0] == hashes[1]}")


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--out", type=Path, required=True, help="dedicated installation prefix")
    parser.add_argument("--tn", type=Path, help="native compiler, required for installation")
    parser.add_argument("--provider", type=Path, help="offline TLS directory (default: third_party/tls)")
    parser.add_argument("--cares", type=Path, help="offline c-ares directory (default: third_party/cares)")
    parser.add_argument("--verify", action="store_true", help="verify installed files without staging")
    parser.add_argument("--build-twice", action="store_true", help="build and run the installed crypto probe twice")
    args = parser.parse_args()
    if not args.verify and not args.tn:
        parser.error("installation requires --tn")
    if args.verify and (args.provider or args.cares):
        parser.error("--provider/--cares only applies to installation")
    out = args.out.absolute()
    try:
        if args.verify:
            record = verify(out)
            if args.tn and digest(args.tn) != digest(out / TN):
                raise ValueError("installed compiler differs from --tn")
        else:
            root = args.provider or Path(__file__).resolve().parents[2] / "third_party/tls"
            record = install(args.tn, root, out, args.cares)
        print(f"verified {out / TN} {MANIFEST} sha256={hashlib.sha256(record).hexdigest()}", flush=True)
        if args.build_twice:
            build_twice(out)
            verify(out, record)
    except (OSError, ValueError, subprocess.CalledProcessError) as exc:
        parser.exit(1, f"phase63: {exc}\n")


if __name__ == "__main__":
    main()
