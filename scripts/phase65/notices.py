"""Check the offline SDK inventory or regenerate notices with --write."""
import argparse
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
VENDOR = ROOT / "third_party"
SOURCES = {
    "BLAKE3": "blake3/blake3.inc",
    "Brotli": "brotli/LICENSE",
    "c-ares": "cares/c-ares-1.34.9/LICENSE.md",
    "LibYAML": "libyaml/LICENSE",
    "LZ4": "lz4/LICENSE",
    "nghttp2": "nghttp2/COPYING",
    "libsodium": "sodium/sodium.inc",
    "OpenSSL": "tls/openssl-3.5.9/LICENSE.txt",
    "Text::Template (OpenSSL build tool)": "tls/openssl-3.5.9/external/perl/Text-Template-1.56/LICENSE",
    "tomlc17": "tomlc17/LICENSE",
    "Time Zone Database": "tzdb/LICENSE",
    "Unicode Character Database": "ucd/license.txt",
    "zlib": "zlib/LICENSE",
    "Zstandard": "zstd/LICENSE",
}


def render():
    if {p.name for p in VENDOR.iterdir() if p.is_dir()} != {s.split("/")[0] for s in SOURCES.values()}:
        raise ValueError("Review third_party inventory before packaging")
    parts = ["# TypedNative third-party notices",
             "Original TypedNative code is available under MIT OR Apache-2.0. "
             "The following components retain their own terms. Preserve applicable "
             "notices when redistributing programs incorporating these components.",
             "Regenerate with python scripts/phase65/notices.py --write."]
    for name, path in SOURCES.items():
        text = (VENDOR / path).read_text(encoding="utf-8")
        if name == "BLAKE3":
            text = text[text.index("CC0 1.0 Universal"):].split("*/", 1)[0]
        elif name == "libsodium":
            text = text[text.index(" * ISC License"):].split("*/", 1)[0]
            text = "\n".join(line.removeprefix(" *").lstrip() for line in text.splitlines())
        text = "\n".join(line.rstrip() for line in text.strip().splitlines())
        parts.extend(["## " + name, "Source: third_party/" + path, "~~~text\n" + text + "\n~~~"])
    return ("\n\n".join(parts) + "\n").encode()


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--write", action="store_true")
    path = ROOT / "THIRD_PARTY_NOTICES.md"
    if parser.parse_args().write:
        path.write_bytes(render())
    elif path.read_bytes() != render():
        raise SystemExit("Outdated SDK notices")
