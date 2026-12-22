"""Offline package regressions. No compiler build or network needed."""
import json
from pathlib import Path
import tempfile
import unittest

from install import (CARES, DOCUMENTS, LEGACY, LICENSES, MANIFEST, TLS, TN,
                     cares_files, digest, install, manifest, verify)


class Distribution(unittest.TestCase):
    def test_inventory_and_corruption(self):
        root = Path(__file__).resolve().parents[2] / "third_party"
        with tempfile.TemporaryDirectory() as tmp:
            prefix = Path(tmp) / "prefix"
            compiler = Path(tmp) / "tn"
            compiler.write_bytes(b"test fixture")
            record = install(compiler, root / "tls", prefix, root / "cares")
            self.assertEqual(install(compiler, root / "tls", prefix, root / "cares"), record)
            files = json.loads(record)["sha256"]
            self.assertIn("share/typednative/tls/openssl-3.5.9/LICENSE.txt", files)
            self.assertIn(CARES + "/c-ares-1.34.9/LICENSE.md", files)
            index = prefix / CARES / "SHA256SUMS"
            original = index.read_bytes()
            index.write_bytes(original + b"bogus  ../outside\n")
            with self.assertRaisesRegex(ValueError, "source index"):
                cares_files(index.parent)
            index.write_bytes(original)
            extra = index.parent / "extra.h"
            extra.write_bytes(b"")
            with self.assertRaisesRegex(ValueError, "unexpected installation contents"):
                verify(prefix)
            extra.unlink()
            for name in (CARES + "/ares_config-linux.h", MANIFEST):
                path = prefix / name
                original = path.read_bytes()
                path.unlink()
                with self.assertRaises(OSError):
                    verify(prefix)
                path.write_bytes(original + b"X")
                with self.assertRaisesRegex(ValueError, "mismatch"):
                    verify(prefix)
                path.write_bytes(original)
            self.assertEqual(verify(prefix), record)

            self.assertEqual(json.loads(record)["format"], 4)
            for name in DOCUMENTS:
                path = prefix / LICENSES / name
                self.assertEqual(path.read_bytes(), (root.parent / name).read_bytes())
                path.write_bytes(b"modified")
                with self.assertRaisesRegex(ValueError, "manifest mismatch"):
                    verify(prefix)
                path.unlink()
                with self.assertRaises(OSError):
                    verify(prefix)
                del files[f"{LICENSES}/{name}"]
                path.write_bytes((root.parent / name).read_bytes())
            for name in DOCUMENTS:
                (prefix / LICENSES / name).unlink()
            (prefix / LICENSES).rmdir()
            with self.assertRaisesRegex(ValueError, "manifest mismatch"):
                verify(prefix)

            # Legacy inventories pin a different TLS README and directory.
            (prefix / TLS).parent.rename(prefix / LEGACY)
            readme = prefix / LEGACY / "tls/README.md"
            readme.write_bytes(readme.read_bytes().replace(b"typednative", b"typenative")
                               .replace(b"TypedNative", b"TypeNative"))
            provider = {name.replace("share/typednative", LEGACY, 1): sha
                        for name, sha in files.items() if name != TN}
            provider[LEGACY + "/tls/README.md"] = digest(readme)
            legacy = manifest(files[TN], provider)
            (prefix / MANIFEST).write_bytes(legacy)
            self.assertEqual(verify(prefix), legacy)
            readme.write_bytes(b"modified")
            with self.assertRaisesRegex(ValueError, "unrecognized TLS metadata"):
                verify(prefix)


if __name__ == "__main__":
    unittest.main()
