"""Authenticate the release before handing the selected archive to the lifecycle code."""
import hashlib
import json
from pathlib import Path
import re
import shutil
import subprocess
import urllib.request

TRUST = Path(__file__).resolve().parents[1] / "phase65"
API = "https://api.github.com/repos/TypedNative/typednative"
DOWNLOAD = "https://github.com/TypedNative/typednative/releases/download"
VERSION = r"v(0|[1-9]\d*)\.(0|[1-9]\d*)\.(0|[1-9]\d*)"
TARGETS = ("x86_64-pc-windows-msvc", "x86_64-unknown-linux-gnu")


def version(tag):
    match = re.fullmatch(VERSION, tag, re.ASCII)
    if not match:
        raise ValueError("expected a tag such as v0.0.1")
    return tuple(map(int, match.groups()))


def fetch(url):
    with urllib.request.urlopen(url, timeout=60) as response:
        return response.read(2**20)


def available():
    releases = json.loads(fetch(API + "/releases?per_page=100"))
    tags = [r["tag_name"] for r in releases
            if not r["draft"] and re.fullmatch(VERSION, r["tag_name"], re.ASCII)]
    if not tags:
        raise ValueError("no published SDK found, specify --version")
    return sorted(tags, key=version, reverse=True)


def newest():
    return available()[0]


def signed_tag(tag, offline):
    if offline:
        path = offline / (tag + ".tag")
        if path.exists():
            return path.read_bytes()
        return subprocess.check_output(["git", "-C", TRUST, "cat-file", "tag", "refs/tags/" + tag])
    oid = json.loads(fetch(API + "/git/ref/tags/" + tag))["object"]["sha"]
    if not re.fullmatch("[0-9a-f]{40}", oid):
        raise ValueError("invalid tag object")
    data = json.loads(fetch(API + "/git/tags/" + oid))["verification"]
    return (data["payload"] + data["signature"]).encode()


def verify_tag(raw, tag, revision, sums, work):
    marker = b"-----BEGIN SSH SIGNATURE-----"
    payload, sep, signature = raw.partition(marker)
    header, _, body = payload.partition(b"\n\n")
    expected = f"TypedNative {tag}\n\nSHA256SUMS {hashlib.sha256(sums).hexdigest()}\n"
    if (not sep or header.decode().splitlines()[:3] !=
            ["object " + revision, "type commit", "tag " + tag] or body != expected.encode()):
        raise ValueError("tag does not bind this revision and checksum file")
    sig = work / "tag.ssh"
    sig.write_bytes(marker + signature)
    subprocess.run(["ssh-keygen", "-Y", "verify", "-f", TRUST / "allowed_signers",
                    "-I", "typednative-release", "-n", "git", "-s", sig],
                   input=payload, check=True, cwd=work)


def release(work, tag, target, offline):
    """Use private copies even for offline metadata. Never parse unverified checksums."""
    version(tag)
    base = f"{DOWNLOAD}/{tag}/"

    def read(name):
        return (offline / name).read_bytes() if offline else fetch(base + name)

    sums = read("SHA256SUMS")
    (work / "SHA256SUMS").write_bytes(sums)
    (work / "SHA256SUMS.minisig").write_bytes(read("SHA256SUMS.minisig"))
    subprocess.run(["minisign", "-V", "-H", "-p", TRUST / "release.pub", "-m", "SHA256SUMS",
                    "-x", "SHA256SUMS.minisig"], check=True, cwd=work)
    names = ["verified.json", *(f"tn-{tag[1:]}-{t}.tar" for t in TARGETS)]
    digests = {}
    for name, line in zip(names, sums.decode("ascii").splitlines(), strict=True):
        if not re.fullmatch("[0-9a-f]{64}  " + re.escape(name), line):
            raise ValueError("unexpected checksum inventory")
        digests[name] = line[:64]
    report = read("verified.json")
    if hashlib.sha256(report).hexdigest() != digests["verified.json"]:
        raise ValueError("invalid release report checksum")
    data = json.loads(report)
    rev = data["revision"]
    if not re.fullmatch("[0-9a-f]{40}", rev) or data["version"] != tag[1:]:
        raise ValueError("wrong release version or revision")
    verify_tag(signed_tag(tag, offline), tag, rev, sums, work)
    info = data["targets"][target]
    name = f"tn-{tag[1:]}-{target}.tar"
    if info["tar"] != digests[name] or not re.fullmatch("[0-9a-f]{64}", info["manifest"]):
        raise ValueError("target mismatch")
    return name, info, rev


def archive(work, tag, name, offline):
    if offline:
        return offline / name
    print("Downloading", name, flush=True)
    path = work / name
    with urllib.request.urlopen(f"{DOWNLOAD}/{tag}/{name}", timeout=120) as src, path.open("xb") as out:
        shutil.copyfileobj(src, out, 1024 * 1024)
    return path
