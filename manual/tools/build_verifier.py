"""Build a self-contained local verification page from the trusted manual checkout."""
import argparse
import base64
import html
import json
from pathlib import Path
import subprocess
import sys
import tomllib

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
sys.path.insert(0, str(ROOT / "scripts/phase65"))
from sign import companions


def build(site):
    source = HERE / "verifier"
    target = ROOT / "target/manual-verifier"
    subprocess.run(["cargo", "build", "--locked", "--release", "--target", "wasm32-unknown-unknown",
                    "--manifest-path", source / "Cargo.toml", "--target-dir", target], check=True)
    module = (target / "wasm32-unknown-unknown/release/tn_verify.wasm").read_bytes()
    version = tomllib.loads((ROOT / "tools/Cargo.toml").read_text())["workspace"]["package"]["version"]
    editor = json.loads((ROOT / "editors/vscode/package.json").read_bytes())["version"]
    page = (source / "verify.html").read_text(encoding="utf8")
    page = page.replace("@@MODULE@@", base64.b64encode(module).decode("ascii"))
    page = page.replace("@@VERSION@@", html.escape(version))
    page = page.replace("@@ASSETS@@", json.dumps(companions(version, editor)))
    page = page.replace("@@LICENSE@@", html.escape((source / "LICENSE.minisign").read_text(encoding="utf8")))
    site.mkdir(parents=True, exist_ok=True)
    (site / "verify.html").write_text(page, encoding="utf8")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("site", type=Path)
    build(parser.parse_args().site)
