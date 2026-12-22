"""Regression for Cargo reusing a newer binary from a sibling checkout."""

import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import unittest

from cargo_checkout import environment


class CheckoutTests(unittest.TestCase):
    def test_switching_trees_preserves_each_binary(self):
        parent = Path(__file__).resolve().parents[1] / "target" / "test-scratch"
        parent.mkdir(parents=True, exist_ok=True)
        with tempfile.TemporaryDirectory(dir=parent) as tmp:
            base = Path(tmp).resolve()
            shared = str(base / "shared")
            inherited = dict(os.environ, CARGO_TARGET_DIR=shared,
                             CARGO_BUILD_BUILD_DIR=shared, TN_TEST_TN="foreign")
            for name in ("first", "second"):
                root = base / name
                (root / "src").mkdir(parents=True)
                (root / "scripts").mkdir()
                shutil.copyfile(Path(__file__).with_name("cargo_checkout.py"),
                                root / "scripts/cargo_checkout.py")
                (root / "Cargo.toml").write_text(
                    '[package]\nname="canary"\nversion="0.1.0"\nedition="2021"\n[workspace]\n',
                    encoding="utf-8")
                (root / "src/main.rs").write_text(
                    f'fn main(){{println!("{name}");}}', encoding="utf-8")

            stamps = {}
            for name in ("first", "second", "first", "second"):
                root = base / name
                env = environment(root, inherited)
                self.assertNotIn("TN_TEST_TN", env)
                self.assertEqual(Path(env["TN_RUNTIME_CACHE_DIR"]), root / "target/tn_incr-rt")
                self.assertEqual(Path(env["TN_TEST_SCRATCH"]), root / "target/test-scratch")
                result = subprocess.check_output(
                    [sys.executable, root / "scripts/cargo_checkout.py",
                     "run", "--quiet", "--offline"], env=inherited, cwd=base, text=True)
                self.assertEqual(result.strip(), name)
                binary = root / "target/debug" / ("canary.exe" if os.name == "nt" else "canary")
                stamp = binary.stat().st_mtime_ns
                self.assertEqual(stamps.setdefault(name, stamp), stamp)
            self.assertFalse(Path(shared).exists())
            self.assertEqual(inherited["TN_TEST_TN"], "foreign")


if __name__ == "__main__":
    unittest.main()
