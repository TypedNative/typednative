"""Assemble test provider pins from a trusted, matching OpenSSL build."""
import hashlib
from pathlib import Path
import shutil

ROOT = Path(__file__).resolve().parents[2]
TLS = ROOT / "third_party/tls"


def files(path):
    for p in sorted(path.iterdir(), key=lambda p: p.name):
        if p.is_symlink():
            raise ValueError(p)
        if p.is_dir():
            yield from files(p)
        else:
            yield p


def source_id(system):
    sha = hashlib.sha256()
    for p in files(TLS):
        name = p.relative_to(TLS).as_posix()
        if system == "windows":
            name = name.replace("/", "\\")
        sha.update(name.encode() + b"\0")
        sha.update(p.read_bytes().replace(b"\r\n", b"\n") + b"\0")
    for path in ("tls_provider.rs", "tls_provider/openssl.rs"):
        sha.update((ROOT / "crates/link/src" / path).read_bytes().replace(b"\r\n", b"\n"))
    return sha.hexdigest()


def pin(root):
    sha = hashlib.sha256()

    def tree(path):
        for p in sorted(path.iterdir(), key=lambda p: p.name):
            name = p.name.encode()
            sha.update(len(name).to_bytes(8, "little") + name)
            if p.is_dir():
                sha.update(b"D")
                tree(p)
            else:
                sha.update(b"F" + p.stat().st_size.to_bytes(8, "little"))
                sha.update(p.read_bytes())
        sha.update(bytes(8))

    tree(root)
    return sha.hexdigest()


def assemble(build, dest, system, opt, provenance):
    """Use only with locally built, trusted artifacts. A pin binds bytes, not provenance."""
    dest.mkdir(parents=True, exist_ok=False)
    ext = "lib" if system == "windows" else "a"
    inputs = {f"lib{k}.{ext}": build / f"lib{k}.{ext}" for k in ("ssl", "crypto")}
    inputs["LICENSE.txt"] = TLS / "openssl-3.5.9/LICENSE.txt"
    for base in (TLS / "openssl-3.5.9", build):
        for p in (base / "include").rglob("*.h"):
            inputs[p.relative_to(base).as_posix()] = p
    record = []
    for name, src in sorted(inputs.items()):
        dst = dest / name
        dst.parent.mkdir(parents=True, exist_ok=True)
        shutil.copyfile(src, dst)
        record.append(f"{dst.stat().st_size}\t{name}\n")
    (dest / "complete").write_bytes("".join(record).encode())
    identity = f"{source_id(system)}\n{system}-x86_64:[]:{opt}:false\n{provenance}"
    (dest / "build-id").write_bytes(identity.encode())
    return pin(dest)

if __name__ == "__main__":
    import argparse

    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--build", type=Path, required=True)
    parser.add_argument("--system", choices=("windows", "linux"), required=True)
    parser.add_argument("--opt", choices=(0, 2), type=int, required=True)
    parser.add_argument("--provenance", required=True)
    parser.add_argument("--out", type=Path, required=True)
    args = parser.parse_args()
    dest = args.out / f"{args.system}{args.opt}"
    if dest.with_suffix(".pin").exists() or "\n" in args.provenance:
        parser.error("expected a new destination and a single-line build identity")
    digest = assemble(args.build, dest, args.system, args.opt, args.provenance)
    dest.with_suffix(".pin").write_bytes(digest.encode())
    print(dest, digest)
