#!/usr/bin/env python3
"""Offline, checksum-pinned extraction of the official OpenSSL release.

Usage: python scripts/update_tls_provider.py /path/openssl-3.5.9.tar.gz
       python scripts/update_tls_provider.py --check
No network access. To update the pin, first review upstream advisories, licenses,
transitive versions and configuration compatibility, then change VERSION/SHA256
and run this script with the separately acquired official release archive.
"""
import argparse
import hashlib
import json
from pathlib import Path, PurePosixPath
import tarfile

VERSION = "3.5.9"
SHA256 = "603f5602e2eef00d77fbd429d34dcd5822bb301757a1bc9cdb24c670f1eb859a"
ROOT = Path(__file__).resolve().parents[1] / "third_party" / "tls"
DEST = ROOT / f"openssl-{VERSION}"


def included(path):
    # Configure still reads disabled-directory build.info metadata. Library-only
    # builds need no test/doc/demo payload; retain metadata and all notices.
    if path.parts[0] in {"test", "doc", "demos", ".github"}:
        return path.name == "build.info" or path.name.startswith(("LICENSE", "NOTICE"))
    return True


def hashes():
    return {p.relative_to(DEST).as_posix(): hashlib.sha256(p.read_bytes()).hexdigest()
            for p in sorted(DEST.rglob("*")) if p.is_file()}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("archive", nargs="?", type=Path)
    parser.add_argument("--check", action="store_true")
    args = parser.parse_args()
    manifest = ROOT / "manifest.json"
    if args.check:
        recorded = json.loads(manifest.read_text())
        if recorded["version"] != VERSION or recorded["archive_sha256"] != SHA256:
            parser.error("manifest release pin differs from updater pin")
        if recorded["files"] != hashes():
            parser.error("vendored files differ from the pinned release manifest")
        print(f"verified {len(recorded['files'])} unmodified release files")
        return
    if not args.archive:
        parser.error("provide the official release tar.gz (download separately)")
    if hashlib.sha256(args.archive.read_bytes()).hexdigest() != SHA256:
        parser.error("release SHA256 mismatch; nothing extracted")
    selected = {}
    with tarfile.open(args.archive, "r:gz") as archive:
        for member in archive.getmembers():
            path = PurePosixPath(member.name)
            if path.parts[0] != f"openssl-{VERSION}" or ".." in path.parts or path.is_absolute():
                parser.error(f"unsafe archive path: {path}")
            rel = PurePosixPath(*path.parts[1:])
            if member.isdir() or not included(rel):
                continue
            if not member.isfile():
                parser.error(f"unexpected non-file: {path}")
            selected[rel.as_posix()] = archive.extractfile(member).read()
    # Remove only files in the old manifest; never recursively delete a directory.
    if manifest.exists():
        for name in json.loads(manifest.read_text())["files"]:
            old = DEST / name
            if not old.resolve().is_relative_to(DEST.resolve()):
                parser.error("unsafe old manifest")
            if old.is_file():
                old.unlink()
    for name, contents in selected.items():
        out = DEST / name
        out.parent.mkdir(parents=True, exist_ok=True)
        out.write_bytes(contents)
    manifest.write_text(json.dumps({
        "provider": "OpenSSL", "version": VERSION, "archive_sha256": SHA256,
        "url": f"https://github.com/openssl/openssl/releases/download/openssl-{VERSION}/openssl-{VERSION}.tar.gz",
        "checksum_url": f"https://github.com/openssl/openssl/releases/download/openssl-{VERSION}/openssl-{VERSION}.tar.gz.sha256",
        "transitive_sources": "included in the official release; no separately fetched submodules",
        "omitted": ["test/doc/demo/CI payloads (build.info and license notices retained)"],
        "files": {name: hashlib.sha256(data).hexdigest() for name, data in sorted(selected.items())},
    }, indent=2) + "\n")
    (ROOT / "SHA256SUMS").write_text("".join(
        f"{hashlib.sha256(data).hexdigest()}  {name}\n" for name, data in sorted(selected.items())))
    print(f"vendored {len(selected)} unmodified release files")


if __name__ == "__main__":
    main()
