"""Regression checks for the Phase 70 installation gate."""
from pathlib import Path
import tempfile
import unittest

from guest_windows import markers as windows_markers
from lifecycle_linux import markers
from rehearsal import check_files
from rebuild import digest


class Lifecycle(unittest.TestCase):
    def test_same_size_substitution(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            file = root / "editor.vsix"
            file.write_bytes(b"first")
            report = {"artifacts": {file.name: {"bytes": 5, "sha256": digest(file)}}}
            check_files(root, report)
            file.write_bytes(b"other")
            with self.assertRaisesRegex(ValueError, "candidate mismatch"):
                check_files(root, report)

    def test_windows_guest_requires_clean_machine_and_ordered_matrix(self):
        rows = ["I3 clean guest Windows Server"]
        rows.extend(f"I3 {stage} {opt} {mode}" for stage in ("clean", "upgraded", "rollback")
                    for opt in ("-O0", "-O2") for mode in ("gc", "owned"))
        rows.insert(5, "I3 legacy tools ready")
        rows.extend(["TN_I3_PASS", "TN_VM_EXIT=0"])
        windows_markers("\r\n".join(rows))
        for i, row in enumerate(rows):
            with self.subTest(missing=row), self.assertRaises(ValueError):
                windows_markers("\n".join(rows[:i] + rows[i + 1:]))
            with self.subTest(duplicate=row), self.assertRaises(ValueError):
                windows_markers("\n".join(rows + [row]))
        rows[4], rows[5] = rows[5], rows[4]
        with self.assertRaises(ValueError):
            windows_markers("\n".join(rows))

    def test_guest_must_finish_every_mode_once(self):
        rows = [f"I3 {stage} {opt} {mode}" for stage in ("clean", "upgraded", "rollback")
                for opt in ("-O0", "-O2") for mode in ("gc", "owned")]
        rows += ["TN_I3_PASS", "TN_VM_EXIT=0"]
        markers("\r\n".join(rows))
        for i, row in enumerate(rows):
            with self.subTest(row=row), self.assertRaises(ValueError):
                markers("\n".join(rows[:i] + rows[i + 1:]))
            with self.subTest(duplicate=row), self.assertRaises(ValueError):
                markers("\n".join(rows + [row]))


if __name__ == "__main__":
    unittest.main()
