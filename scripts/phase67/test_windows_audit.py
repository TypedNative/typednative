"""Negative checks for the companion and driver release gates."""
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

from test_windows_package import audit_imports
from windows_package import MARKERS, audit


class WindowsAudit(unittest.TestCase):
    def test_missing_embedded_components_or_notices(self):
        for name in [*MARKERS, "THIRD_PARTY.txt"]:
            with self.subTest(name=name), self.assertRaises(ValueError):
                audit(name, b"")

    def test_driver_cannot_depend_on_external_or_companion_dlls(self):
        with tempfile.TemporaryDirectory() as directory:
            native = Path(directory)
            (native / "bin").mkdir()
            (native / "bin/libLLVM-23.dll").touch()
            for dll in ("VCRUNTIME140.dll", "libLLVM-23.dll", "other.dll"):
                with self.subTest(dll=dll), patch(
                    "subprocess.check_output", return_value=f"  Name: {dll}\n"
                ), self.assertRaisesRegex(RuntimeError, "tn.exe needs external"):
                    audit_imports(native, Path("tn.exe"))


if __name__ == "__main__":
    unittest.main()
