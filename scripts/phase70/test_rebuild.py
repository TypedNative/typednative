"""Regression checks for comparing and auditing the unsigned candidate."""
import hashlib
import io
import json
from pathlib import Path
import tarfile
import tempfile
import unittest
from unittest.mock import patch

import verify_pair as gate


class Reproduction(unittest.TestCase):
    def test_same_source_different_vsix_or_sdk_fails(self):
        first = {"revision": "a", "artifacts": {"sdk": "1", "vsix": "2"}}
        gate.compare(first, dict(first))
        for name in ("sdk", "vsix"):
            second = dict(first, artifacts={**first["artifacts"], name: "3"})
            with self.subTest(name=name), self.assertRaisesRegex(ValueError, "artifacts"):
                gate.compare(first, second)

    def test_manager_imports_do_not_expand_the_lsp_allowlist(self):
        with patch.object(gate, "output", return_value="  Name: USER32.dll"):
            self.assertEqual(gate.windows_imports(Path("tn-sdk.exe")), ["user32.dll"])
            with self.assertRaisesRegex(ValueError, "review native"):
                gate.windows_imports(Path("typednative-lsp.exe"))

    def test_no_external_crt_or_missing_import_table(self):
        for report in ("", " Name: kernel32.dll\n Name: vcruntime140.dll"):
            with patch.object(gate, "output", return_value=report), self.assertRaises(ValueError):
                gate.windows_imports(Path("tn.exe"))

    def test_tampered_member_and_different_hardlink(self):
        for link in (False, True):
            with self.subTest(link=link), tempfile.TemporaryDirectory() as tmp:
                path = Path(tmp) / "sdk.tar"
                with tarfile.open(path, "w") as archive:
                    data = b""
                    files = {"empty": hashlib.sha256(data).hexdigest(), "bad": "0" * 64}
                    for name, payload in (("phase63.json", json.dumps({"sha256": files}).encode()),
                                          ("empty", data), ("bad", b"changed")):
                        item = tarfile.TarInfo(name)
                        if link and name == "bad":
                            item.type = tarfile.LNKTYPE
                            item.linkname = "empty"
                            payload = b""
                        item.size = len(payload)
                        archive.addfile(item, io.BytesIO(payload))
                with self.assertRaisesRegex(ValueError, "invalid .*bad"):
                    gate.audit_tar(path, {"files": 3}, Path(tmp))


if __name__ == "__main__":
    unittest.main()
