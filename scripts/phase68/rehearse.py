"""Create test trust in a throwaway Git repository. Never use these keys for releases."""
import argparse
from pathlib import Path
import subprocess
import json
import shutil
import sys
import tempfile

ROOT = Path(__file__).resolve().parents[2]


def prepare(work):
    if work.exists() or not work.is_relative_to(ROOT / "target"):
        raise ValueError("use a new directory under target")
    subprocess.run(["git", "clone", "--shared", "--no-checkout", ROOT, work], check=True)

    def run(*args):
        subprocess.run(args, cwd=work, check=True)

    run("git", "remote", "remove", "origin")
    run("git", "config", "user.name", "Local SDK test")
    run("git", "config", "user.email", "test@example.invalid")
    run("git", "restore", "--source=HEAD", "--", "Cargo.toml", "crates", "tools", "third_party/zstd", "scripts/phase65/sign.py")
    keys = work / "scripts/phase65"
    run("minisign", "-G", "-E", "-W", "-p", keys / "release.pub", "-s", ".git/mini.key")
    run("ssh-keygen", "-q", "-t", "ed25519", "-N", "", "-f", ".git/tagkey")
    (keys / "allowed_signers").write_text('typednative-release namespaces="git" ' +
                                          (work / ".git/tagkey.pub").read_text(), encoding="utf8")
    (work / ".git/rehearsal").touch()


def sign(work, folder, baseline=False):
    if (not work.is_relative_to(ROOT / "target") or not (work / ".git/rehearsal").is_file()
            or subprocess.check_output(["git", "remote"], cwd=work).strip()):
        raise ValueError("missing rehearsal checkout")
    shutil.copyfile(ROOT / "scripts/phase65/sign.py", work / "scripts/phase65/sign.py")
    info = json.loads((folder / "verified.json").read_bytes())
    rev = info["revision"]
    tag = "v" + info["version"]
    subprocess.run(["git", "cat-file", "-e", rev + "^{commit}"], cwd=work, check=True)
    # An A/B comparison needs two signed payloads for the same version.
    # Give the legacy variant its own refs, never replace a tag.
    with tempfile.TemporaryDirectory(dir=work.parent) as tmp:
        checkout = work
        if baseline:
            if "compression" in info:
                raise ValueError("expected an uncompressed baseline")
            checkout = Path(tmp)
            subprocess.run(["git", "clone", "--shared", "--no-checkout", ROOT, checkout], check=True)
            for args in (["remote", "remove", "origin"], ["config", "user.name", "Local SDK test"],
                         ["config", "user.email", "test@example.invalid"]):
                subprocess.run(["git", *args], cwd=checkout, check=True)
        subprocess.run([sys.executable, "-B", work / "scripts/phase65/sign.py", "sign", folder, tag,
                        "--revision", rev, "--minisign-key", work / ".git/mini.key",
                        "--ssh-key", work / ".git/tagkey"], cwd=checkout, check=True)
        raw = subprocess.check_output(["git", "cat-file", "tag", "refs/tags/" + tag], cwd=checkout)
    (folder / (tag + ".tag")).write_bytes(raw)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("work", type=Path)
    parser.add_argument("--sign", type=Path)
    parser.add_argument("--baseline", action="store_true", help="sign plain TAR in temporary refs")
    args = parser.parse_args()
    if args.baseline and not args.sign:
        parser.error("--baseline requires --sign")
    if args.sign:
        sign(args.work.resolve(), args.sign.resolve(), args.baseline)
    else:
        prepare(args.work.resolve())
