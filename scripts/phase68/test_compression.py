"""Exercise the exact distribution encoder on small deterministic inputs."""
from pathlib import Path
import tempfile
import unittest

from release import compress, digest


class Compression(unittest.TestCase):
    def test_roundtrip_and_mismatch(self):
        with tempfile.TemporaryDirectory() as work:
            path = Path(work) / "example.tar"
            path.write_bytes(bytes(range(256)) * 5000)
            info = dict(bytes=path.stat().st_size, tar=digest(path))
            a, b = Path(work) / "a", Path(work) / "b"
            compress(path, a, info)
            self.assertEqual(digest(a), info["zstd"])
            compress(path, b, info)
            self.assertEqual(a.read_bytes(), b.read_bytes())
            self.assertLess(a.stat().st_size, info["bytes"])
            with self.assertRaisesRegex(ValueError, "size"):
                compress(path, Path(work) / "bad", dict(info, bytes=1))
            with self.assertRaisesRegex(ValueError, "mismatch"):
                compress(path, Path(work) / "bad", dict(info, tar="0" * 64))


if __name__ == "__main__":
    unittest.main()
