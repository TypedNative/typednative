"""Prevent incomplete or duplicate runs from being counted as passes."""
import unittest
import os
import sys
from tempfile import TemporaryDirectory
from unittest.mock import patch
from pathlib import Path

import release
from release_cases import fixtures, verify_guest


class Release(unittest.TestCase):
    def test_inventory(self):
        self.assertEqual(len(fixtures()), 25)
        with patch.object(Path, "glob", return_value=[]):
            with self.assertRaises(ValueError):
                fixtures()

    def test_public_then_integration_uses_fresh_directories(self):
        def create_output(*cmd, **kwargs):
            path = cmd[cmd.index("--out") + 1]
            path.mkdir(parents=True, exist_ok=False)

        with TemporaryDirectory() as tmp, patch.object(release, "fixtures", return_value=[]), \
                patch.object(release, "provider_env", return_value={}), \
                patch.object(release, "run", side_effect=create_output):
            root = Path(tmp)
            release.public("tn", root, root)
            release.integration("tn", root, root, root)
            for mode in release.MODES:
                self.assertTrue((root / mode).is_dir())
                self.assertTrue((root / "integration" / mode).is_dir())
            with self.assertRaises(FileExistsError):
                release.integration("tn", root, root, root)

    def test_no_pass_report_after_failure(self):
        with TemporaryDirectory() as tmp, patch.dict(os.environ, {}, clear=False):
            args = ["release.py", "--tn", __file__, "--runtime", __file__, "--out",
                    str(Path(tmp) / "results"), "--bundles", tmp, "--baseline", tmp]
            with patch.object(sys, "argv", args), patch.object(release, "provider_env",
                    return_value={"TN_TLS_PREBUILT_SHA256": "fixture"}), \
                    patch.object(release, "public", return_value={}), \
                    patch.object(release, "contracts", side_effect=RuntimeError("failed contract")):
                os.environ.pop("PYTHONOPTIMIZE", None)
                with self.assertRaisesRegex(RuntimeError, "failed contract"):
                    release.main()
            self.assertFalse((Path(tmp) / "results/passed.json").exists())

    def test_guest(self):
        modes = ("O0-gc", "O0-no-gc", "O2-gc", "O2-no-gc")
        markers = [f"passed {m}" for m in modes] + ["TN_VM_EXIT=0"]
        cases = [f"ok {p.stem}-{m}" for m in modes for p in fixtures()]
        verify_guest(0, markers, cases, modes, True)
        for records in (cases[:-1], cases + cases[:1], list(reversed(cases))):
            with self.assertRaises(SystemExit):
                verify_guest(0, markers, records, modes, True)
        for code, lines in ((1, markers), (0, markers[:-1]), (0, markers[1:])):
            with self.assertRaises(SystemExit):
                verify_guest(code, lines, cases, modes, True)


if __name__ == "__main__":
    unittest.main()
