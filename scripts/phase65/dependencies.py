"""Query OSV for public package coordinates only. Python 3.11+."""
from collections import Counter
import json
from pathlib import Path
import re
import sys
import time
import tomllib
import urllib.error
import urllib.request

ROOT = Path(__file__).resolve().parents[2]


def inventory(root):
    for file in ("Cargo.lock", "tools/Cargo.lock", "manual/tools/verifier/Cargo.lock"):
        for pkg in tomllib.loads((root / file).read_text(encoding="utf8"))["package"]:
            if "source" in pkg:
                if pkg["source"] != "registry+https://github.com/rust-lang/crates.io-index" or not pkg.get("checksum"):
                    raise ValueError(f"Review non-registry or unpinned package in {file}")
                yield "crates.io", pkg["name"], pkg["version"]
    npm = json.loads((root / "editors/vscode/package-lock.json").read_bytes())
    for path, pkg in npm["packages"].items():
        if path:
            if not pkg.get("resolved", "").startswith("https://registry.npmjs.org/") or not pkg.get("integrity"):
                raise ValueError("Review non-registry or unpinned npm package")
            yield "npm", pkg.get("name", path.split("node_modules/")[-1]), pkg["version"]
    for line in (root / "manual/requirements.txt").read_text().splitlines():
        name, version = line.split("==")
        yield "PyPI", re.sub(r"[-_.]+", "-", name.lower()), version
    for workflow in (root / ".github/workflows").glob("*.yml"):
        text = workflow.read_text(encoding="utf8")
        for name, version in re.findall(r"uses: (actions/[\w-]+)@([\w.-]+)", text):
            yield "GitHub Actions", name, version
        for name, version in re.findall(r"\b([\w-]+)==([0-9.]+)", text):
            yield "PyPI", name, version

    vendor = root / "third_party"
    for name, file, pattern in [
        ("openssl", "tls/README.md", r"OpenSSL \*\*([\d.]+)"),
        ("c-ares", "cares/README.md", r"c-ares ([\d.]+)"),
        ("libyaml", "libyaml/README.md", r"LibYAML ([\d.]+)"),
        ("brotli", "brotli/common.inc", r"Brotli v([\d.]+)"),
        ("libsodium", "sodium/sodium.inc", r"libsodium ([\d.]+)"),
        ("zlib", "zlib/inflate.inc", r"Modified zlib ([\d.]+)"),
        ("nghttp2", "nghttp2/nghttp2.inc", r'NGHTTP2_VERSION "([\d.]+)"'),
        ("blake3", "blake3/blake3.inc", r"BLAKE3 ([\d.]+)"),
    ]:
        text = (vendor / file).read_text(encoding="utf8")
        yield "OSS-Fuzz", name, re.search(pattern, text)[1]
    for name in ("lz4", "zstd"):
        text = (vendor / name / (name + ".inc")).read_text(encoding="utf8")
        parts = [re.search(r"#define " + name.upper() + "_VERSION_" + part + r"\s+(\d+)", text)[1]
                 for part in ("MAJOR", "MINOR", "RELEASE")]
        yield "OSS-Fuzz", name, ".".join(parts)
    for name, file in [("tomlc17", "tomlc17/README.md"), ("libyaml", "libyaml/README.md"),
                       ("blake3", "blake3/blake3.inc"), ("brotli", "brotli/common.inc")]:
        yield "Git", name, re.search(r"\b[0-9a-f]{40}\b", (vendor / file).read_text(encoding="utf8"))[0]


def batch(items):
    queries = [{"commit": version} if eco == "Git" else
               {"package": {"ecosystem": eco, "name": name}, "version": version}
               for eco, name, version in items]
    request = urllib.request.Request("https://api.osv.dev/v1/querybatch",
                                     json.dumps({"queries": queries}).encode(),
                                     {"Content-Type": "application/json"})
    for retry in range(3):
        try:
            with urllib.request.urlopen(request, timeout=45) as response:
                return json.load(response)["results"]
        except (urllib.error.URLError, TimeoutError):
            if retry == 2:
                raise
            time.sleep(2 ** retry)


def excluded_emitter(item, advisory, root):
    # This report concerns the upstream flow-mapping emitter. We ship only
    # parser sources. Reopen on a new revision or any source inventory change.
    if advisory != "OSV-2020-1611" or item not in {
        ("Git", "libyaml", "1ebd83d894d4fc476a23977e85a2164c28aadf6b"),
        ("OSS-Fuzz", "libyaml", "0.2.7"),
    }:
        return False
    files = list((root / "third_party/libyaml").rglob("*"))
    if {p.name for p in files} != {"api.c", "parser.c", "reader.c", "scanner.c",
                                  "yaml.h", "yaml_private.h", "README.md", "LICENSE"}:
        return False
    return not any(b"yaml_emitter_emit_flow_mapping_key" in p.read_bytes() for p in files)


def audit(items, query=batch, root=ROOT):
    items = sorted(set(items))
    print("Unique coordinates", dict(Counter(item[0] for item in items)), flush=True)
    alerts = 0
    for i in range(0, len(items), 100):
        chunk = items[i:i + 100]
        for item, result in zip(chunk, query(chunk), strict=True):
            if not isinstance(result, dict) or result.keys() - {"vulns"}:
                raise ValueError("Unexpected or incomplete OSV response")
            for vuln in result.get("vulns", []):
                if excluded_emitter(item, vuln["id"], root):
                    print("Excluded emitter", *item, vuln["id"])
                    continue
                print(*item, vuln["id"], flush=True)
                alerts += 1
    print("Unresolved OSV matches", alerts)
    return int(bool(alerts))


if __name__ == "__main__":
    sys.exit(audit(inventory(ROOT)))
