"""Check the actual manual WebAssembly and file picker against disposable trust."""
from pathlib import Path
import json
import shutil
import subprocess
import sys
import tempfile

ROOT = Path(__file__).resolve().parents[2]


def test(site, real):
    subprocess.run(["node", Path(__file__).with_name("verify.mjs"), site, real], check=True)


if __name__ == "__main__":
    with tempfile.TemporaryDirectory(prefix="tn-verify-") as tmp:
        root = Path(tmp)
        keys = root / "scripts/phase65"
        keys.mkdir(parents=True)
        for name in ("manual/tools/build_verifier.py", "scripts/phase65/sign.py",
                     "tools/Cargo.toml", "editors/vscode/package.json"):
            (root / name).parent.mkdir(parents=True, exist_ok=True)
            shutil.copyfile(ROOT / name, root / name)
        shutil.copytree(ROOT / "manual/tools/verifier", root / "manual/tools/verifier")
        subprocess.run(["minisign", "-G", "-E", "-W", "-p", keys / "release.pub",
                        "-s", root / "mini.key"], check=True, stdout=subprocess.DEVNULL)
        sys.path.insert(0, str(keys))
        from sign import companions, mini
        names = companions("0.0.2", "0.1.0")
        (root / "verified.json").write_text(json.dumps(dict(companions=names)))
        sums = root / "SHA256SUMS"
        sums.write_bytes(b"test")
        for name in names:
            (root / name).write_bytes(name.encode() * 100)
        mini(sums, "v0.0.2", root / "mini.key")
        (root / "mini.key").unlink()
        subprocess.run([sys.executable, "-B", root / "manual/tools/build_verifier.py", root], check=True)
        test(root, Path(sys.argv[1]).resolve())
