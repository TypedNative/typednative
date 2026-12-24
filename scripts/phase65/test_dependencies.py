import shutil
import tempfile
import unittest
from pathlib import Path

from dependencies import ROOT, audit, excluded_emitter, inventory


class AdvisoryChecks(unittest.TestCase):
    def test_inventory(self):
        packages = set(inventory(ROOT))
        for ecosystem in ("crates.io", "npm", "PyPI", "GitHub Actions", "Git", "OSS-Fuzz"):
            self.assertTrue(any(p[0] == ecosystem for p in packages), ecosystem)

    def test_manual_verifier_lock_is_checked_independently(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            for directory in ("tools", "manual/tools/verifier"):
                (root / directory).mkdir(parents=True)
            for file in ("Cargo.lock", "tools/Cargo.lock"):
                (root / file).write_text("package = []")
            (root / "manual/tools/verifier/Cargo.lock").write_text(
                '[[package]]\nname = "example"\nversion = "1"\nsource = "untrusted"\n')
            with self.assertRaisesRegex(ValueError, "manual/tools/verifier"):
                list(inventory(root))

    def test_incomplete_or_unknown_response_fails(self):
        for response in ([], [{}, {}], [{"next_page_token": "more"}], [{"error": "bad"}]):
            with self.assertRaises(ValueError):
                audit([("npm", "example", "1")], lambda items: response)

    def test_findings_fail(self):
        item = ("npm", "example", "1")
        self.assertEqual(audit([item], lambda items: [{}]), 0)
        self.assertEqual(audit([item], lambda items: [{"vulns": [{"id": "new"}]}]), 1)

    def test_exclusion_requires_parser_only(self):
        item = ("OSS-Fuzz", "libyaml", "0.2.7")
        advisory = "OSV-2020-1611"
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            vendor = root / "third_party/libyaml"
            shutil.copytree(ROOT / "third_party/libyaml", vendor)
            self.assertTrue(excluded_emitter(item, advisory, root))
            self.assertFalse(excluded_emitter(item, "other", root))
            (vendor / "emitter.c").touch()
            self.assertFalse(excluded_emitter(item, advisory, root))
            (vendor / "emitter.c").unlink()
            (vendor / "api.c").write_bytes(b"yaml_emitter_emit_flow_mapping_key")
            self.assertFalse(excluded_emitter(item, advisory, root))


if __name__ == "__main__":
    unittest.main()
