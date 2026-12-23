"""Exercise the release tools with real disposable keys and no remote."""
import hashlib
import json
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import unittest

from sign import TARGETS, companions


class Signing(unittest.TestCase):
    def test_release(self):
        self.exercise(False)

    def test_compressed_release(self):
        self.exercise(True)

    def exercise(self, compressed):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)

            def call(*args, fail=False):
                result = subprocess.run(args, cwd=root, capture_output=True)
                self.assertEqual(result.returncode == 0, not fail, result.stderr)
                return result.stdout.decode().strip()

            def git(*args):
                return call("git", *args)

            git("init", "-q")
            git("config", "user.name", "Test")
            git("config", "user.email", "test@example.invalid")
            (root / "Cargo.toml").write_text('[workspace.package]\nversion="1.2.3"\n')
            (root / "editors/vscode").mkdir(parents=True)
            (root / "editors/vscode/package.json").write_text('{"version":"0.1.0"}')
            git("add", "Cargo.toml", "editors/vscode/package.json")
            git("commit", "--no-gpg-sign", "-qm", "fixture")
            rev = git("rev-parse", "HEAD")
            shutil.copyfile(Path(__file__).with_name("sign.py"), root / "sign.py")
            call("minisign", "-G", "-E", "-W", "-p", "release.pub", "-s", "mini.key")
            call("ssh-keygen", "-q", "-t", "ed25519", "-N", "", "-f", "tagkey")
            allowed = root / "allowed_signers"
            allowed.write_text('test namespaces="git" ' + (root / "tagkey.pub").read_text())
            report = root / "verified.json"
            targets = {}
            files = [report]
            for target in TARGETS:
                f = root / (f"tn-1.2.3-{target}.tar" + (".zst" if compressed else ""))
                f.write_bytes(target.encode())
                files.append(f)
                targets[target] = {"tar": hashlib.sha256(f.read_bytes()).hexdigest()}
                if compressed:
                    targets[target].update(zstd=targets[target]["tar"], bytes=123, tar="1"*64)
            extras = []
            for name, target in zip(companions("1.2.3", "0.1.0"), (*TARGETS, None, None)):
                asset = root / name
                asset.write_bytes(name.encode())
                if target:
                    targets[target]["manager"] = hashlib.sha256(asset.read_bytes()).hexdigest()
                extras.append(asset)
            hashes = {p.name: hashlib.sha256(p.read_bytes()).hexdigest() for p in extras}
            report.write_text(json.dumps(dict(version="1.2.3", revision=rev, targets=targets, companions=hashes,
                                              tree=git("rev-parse", "HEAD^{tree}"),
                                              **({"compression":"zstd"} if compressed else {}))))
            sums = root / "SHA256SUMS"
            sums.write_bytes(b"".join(f"{hashlib.sha256(f.read_bytes()).hexdigest()}  {f.name}\n".encode()
                                      for f in files))
            args = [".", "v1.2.3", "--revision", rev]
            sign = [sys.executable, "sign.py", "sign", *args, "--ssh-key", "tagkey",
                    "--minisign-key", "mini.key"]
            verify = [sys.executable, "sign.py", "verify", *args]
            call(*sign)
            call(*verify)
            call(*sign, fail=True)
            call(*verify[:-1], "0" * 40, fail=True)
            for f in [*files, *extras, *(Path(str(p) + ".minisig") for p in extras), sums, root / "SHA256SUMS.minisig", allowed, root / "release.pub"]:
                old = f.read_bytes()
                f.write_bytes(b"invalid")
                call(*verify, fail=True)
                f.write_bytes(old)
            # Even a valid signature from the release signer must bind these exact bytes.
            git("-c", "gpg.format=ssh", "-c", "user.signingkey=" + (root/"tagkey").as_posix(),
                "tag", "-f", "-s", "-m", "TypedNative v1.2.3\n\nSHA256SUMS " + "0"*64, "v1.2.3", rev)
            git("-c", "gpg.ssh.allowedSignersFile=" + allowed.as_posix(), "verify-tag", "v1.2.3")
            call(*verify, fail=True)
            git("tag", "-f", "v1.2.3", rev)
            call(*verify, fail=True)


if __name__ == "__main__":
    unittest.main()
