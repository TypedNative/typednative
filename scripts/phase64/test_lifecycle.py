"""Regression tests for staged package replacement and removal."""
import io
from pathlib import Path
import tarfile
import tempfile
import unittest
from unittest.mock import patch

from lifecycle import change
from install import TN, MANIFEST, digest, manifest
from reproduce import sha


class Lifecycle(unittest.TestCase):
    def setUp(self):
        work = tempfile.TemporaryDirectory()
        self.addCleanup(work.cleanup)
        self.base = Path(work.name).resolve()
        self.prefix = self.base / "installed"
        provider = patch("install.sources", return_value=[])
        provider.start()
        self.addCleanup(provider.stop)
        self.old = change(self.prefix, *self.bundle(b"old"))

    def bundle(self, data, extra=None):
        archive = self.base / "tn.tar"
        entries = [(TN, data), (MANIFEST, manifest(sha(data), {}))]
        if extra:
            entries.append((extra, b"unexpected"))
        with tarfile.open(archive, "w") as out:
            for name, body in entries:
                item = tarfile.TarInfo(name)
                item.size = len(body)
                item.mode = 0o755
                out.addfile(item, io.BytesIO(body))
        return archive, digest(archive)

    def test_update_and_uninstall(self):
        bundle = self.bundle(b"new")
        with self.assertRaises(ValueError):
            change(self.prefix, *bundle)
        new = change(self.prefix, *bundle, self.old)
        self.assertNotEqual(self.old, new)
        self.assertEqual((self.prefix / TN).read_bytes(), b"new")
        self.assertEqual(change(self.prefix, *bundle, new), new)
        with self.assertRaises(ValueError):
            change(self.prefix, current=self.old)
        change(self.prefix, current=new)
        self.assertFalse(self.prefix.exists())

    def test_preserve_modified_prefix(self):
        for name in ("empty", "local.txt"):
            extra = self.prefix / name
            if name == "empty":
                extra.mkdir()
            else:
                extra.touch()
            with self.assertRaises(ValueError):
                change(self.prefix, current=self.old)
            self.assertTrue(extra.exists())
            extra.rmdir() if extra.is_dir() else extra.unlink()
        (self.prefix / TN).write_bytes(b"local")
        with self.assertRaises(ValueError):
            change(self.prefix, *self.bundle(b"new"), self.old)
        self.assertEqual((self.prefix / TN).read_bytes(), b"local")

    def test_failed_publication_restores_previous(self):
        rename = Path.rename

        def fail_stage(path, dest):
            if path.name == "new":
                raise PermissionError("in use")
            return rename(path, dest)

        with patch.object(Path, "rename", fail_stage), self.assertRaises(PermissionError):
            change(self.prefix, *self.bundle(b"new"), self.old)
        self.assertEqual((self.prefix / TN).read_bytes(), b"old")
        self.assertEqual(sorted(p.name for p in self.base.iterdir()), ["installed", "tn.tar"])

    def test_bad_archives_leave_prefix_intact(self):
        for path in ("../outside", "x\\y", "C:stream", "/absolute", "extra", TN):
            with self.subTest(path=path), self.assertRaises(ValueError):
                change(self.prefix, *self.bundle(b"new", path), self.old)
        self.assertFalse((self.base / "outside").exists())
        self.assertEqual((self.prefix / TN).read_bytes(), b"old")


if __name__ == "__main__":
    unittest.main()
