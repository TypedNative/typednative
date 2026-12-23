"""Bind a local SDK release to its checksums, Git revision and SSH tag."""
import argparse
import hashlib
import json
from pathlib import Path
import re
import subprocess
import tomllib

HERE = Path(__file__).resolve().parent
TARGETS = ("x86_64-pc-windows-msvc", "x86_64-unknown-linux-gnu")


def git(*args):
    return subprocess.check_output(["git", *args]).decode().strip()


def require(ok, what):
    if not ok:
        raise ValueError(what)


def digest(path):
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def companions(version, editor):
    require(re.fullmatch(r"[0-9]+\.[0-9]+\.[0-9]+", editor), "invalid VSIX version")
    return [f"tn-sdk-{version}-windows-x64.exe", f"tn-sdk-{version}-linux-x64",
            f"typednative-win32-x64-{editor}.vsix", f"typednative-linux-x64-{editor}.vsix"]


def inventory(folder, tag, revision):
    require(re.fullmatch(r"v\d+\.\d+\.\d+", tag), "invalid tag")
    require(re.fullmatch("[a-f0-9]{40}", revision), "expected full commit ID")
    report = folder / "verified.json"
    checksums = folder / "SHA256SUMS"
    require(report.is_file() and not report.is_symlink(), "missing or linked report")
    info = json.loads(report.read_bytes())
    compressed = "compression" in info
    require(not compressed or info["compression"] == "zstd", "unsupported compression")
    suffix = ".tar.zst" if compressed else ".tar"
    files = [report, *(folder / f"tn-{tag[1:]}-{t}{suffix}" for t in TARGETS)]
    for path in [checksums, *files]:
        require(path.is_file() and not path.is_symlink(), f"missing or linked {path}")
    hashes = [digest(p) for p in files]
    expected = "".join(f"{h}  {p.name}\n" for h, p in zip(hashes, files)).encode()
    require(checksums.read_bytes() == expected, "checksum or inventory mismatch")
    require(info["revision"] == revision and info["tree"] == git("rev-parse", revision + "^{tree}"),
            "revision mismatch")
    version = tomllib.loads(git("show", revision + ":Cargo.toml"))["workspace"]["package"]["version"]
    require(tag == "v" + version == "v" + info["version"], "version mismatch")
    require(set(info["targets"]) == set(TARGETS), "target mismatch")
    for target, value in zip(TARGETS, hashes[1:]):
        entry = info["targets"][target]
        require(entry["zstd" if compressed else "tar"] == value, "report hash mismatch")
        if compressed:
            require(re.fullmatch("[a-f0-9]{64}", entry["tar"]) and 0 < entry["bytes"] < 1 << 30,
                    "invalid expanded archive metadata")
    if "companions" in info or version != "0.0.1":
        editor = json.loads(git("show", revision + ":editors/vscode/package.json"))["version"]
        names = companions(version, editor)
        require(set(info.get("companions", {})) == set(names), "missing release companions")
        for name in names:
            asset = folder / name
            require(asset.is_file() and not asset.is_symlink() and
                    digest(asset) == info["companions"][name], f"wrong companion {name}")
        for target, name in zip(TARGETS, names):
            require(info["targets"][target]["manager"] == info["companions"][name],
                    "installer differs from the SDK audit")
    return checksums, f"TypedNative {tag}\n\nSHA256SUMS {digest(checksums)}"


def mini(path, tag, key=None):
    info = json.loads((path.parent / "verified.json").read_bytes())
    assets = [path, *(path.parent / name for name in info.get("companions", {}))]
    if key:
        for asset in assets:
            sig = Path(str(asset) + ".minisig")
            require(not sig.exists() and not sig.is_symlink(), "signature already exists")
        # The default authenticated comment binds each companion to its
        # original filename. The signed Git tag still binds the checksum set.
        comment = [] if len(assets) > 1 else ["-t", f"TypedNative {tag}"]
        subprocess.run(["minisign", "-S", "-s", key, *comment, "-m", *assets], check=True)
    for asset in assets:
        subprocess.run(["minisign", "-V", "-H", "-p", HERE / "release.pub",
                        "-m", asset, "-x", str(asset) + ".minisig"], check=True)
        if key and asset != path:
            comment = Path(str(asset) + ".minisig").read_text(encoding="utf8").splitlines()[2]
            require(re.fullmatch(r"trusted comment: timestamp:\d+\tfile:" + re.escape(asset.name) +
                                 r"\thashed", comment), f"missing signed filename for {asset.name}")


def verify_tag(tag, revision, message):
    ref = "refs/tags/" + tag
    git("-c", "gpg.ssh.allowedSignersFile=" + (HERE / "allowed_signers").as_posix(),
        "verify-tag", ref)
    header, body = git("cat-file", "tag", ref).split("\n\n", 1)
    require(header.splitlines()[:3] == ["object " + revision, "type commit", "tag " + tag],
            "unexpected SSH tag target or name")
    require(body.startswith(message + "\n-----BEGIN SSH SIGNATURE-----\n"), "tag digest mismatch")


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("action", choices=["sign", "verify"])
    p.add_argument("directory", type=Path)
    p.add_argument("tag")
    p.add_argument("--revision", required=True, help="approved full Git commit ID")
    p.add_argument("--minisign-key", type=Path)
    p.add_argument("--ssh-key", type=Path)
    a = p.parse_args()
    path, message = inventory(a.directory, a.tag, a.revision)
    if a.action == "sign":
        require(a.minisign_key and a.ssh_key, "both signing keys required")
        require(not git("tag", "--list", a.tag), "refusing to replace tag")
        mini(path, a.tag, a.minisign_key)
        git("-c", "gpg.format=ssh", "-c", "user.signingkey=" + a.ssh_key.resolve().as_posix(),
            "tag", "-s", "-m", message, a.tag, a.revision)
    else:
        mini(path, a.tag)
    verify_tag(a.tag, a.revision, message)
    print("Verified", a.tag, a.revision)


if __name__ == "__main__":
    main()
