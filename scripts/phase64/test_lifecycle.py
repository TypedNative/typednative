"""Regression tests for staged package replacement and removal."""
import io
from pathlib import Path
import tarfile
import tempfile
import unittest
from unittest.mock import patch

from lifecycle import change
from install import TN, MANIFEST, NATIVE, digest, manifest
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

    def test_native_link_or_copy(self):
        archive = self.base / "native.tar"
        keys = ["object-" + letter * 64 for letter in "ab"]
        paths = [NATIVE + "/" + key for key in keys]
        data = b"object"
        index = "".join(f"{key} {sha(data)}\n" for key in keys).encode()
        files = {path: sha(data) for path in paths}
        files[NATIVE + "/index"] = sha(index)
        record = manifest(sha(b"compiler"), files)
        with tarfile.open(archive, "w") as tar:
            for name, body in [(TN, b"compiler"), (NATIVE + "/index", index),
                               (paths[0], data), (MANIFEST, record)]:
                item = tarfile.TarInfo(name)
                item.mode = 0o755 if name == TN else 0o644
                item.size = len(body)
                tar.addfile(item, io.BytesIO(body))
            link = tarfile.TarInfo(paths[1])
            link.type = tarfile.LNKTYPE
            link.linkname = paths[0]
            tar.addfile(link)
        prefix = self.base / "native"
        first, second = (prefix / path for path in paths)
        current = change(prefix, archive, digest(archive))
        self.assertTrue(first.samefile(second))
        change(prefix, current=current)
        with patch("lifecycle.os.link", side_effect=OSError("unsupported")):
            self.assertEqual(change(prefix, archive, digest(archive)), current)
        self.assertFalse(first.samefile(second))
        self.assertEqual(second.read_bytes(), data)

    def test_reject_unsafe_links_before_activation(self):
        archive = self.base / "bad.tar"
        a, b, c = [NATIVE + "/object-" + letter * 64 for letter in "abc"]
        for dest, source, kind in [(b, "../outside", tarfile.LNKTYPE),
                                   (b, TN, tarfile.LNKTYPE),
                                   (b, c, tarfile.LNKTYPE),
                                   (b, a, tarfile.SYMTYPE),
                                   ("extra", a, tarfile.LNKTYPE),
                                   (NATIVE + "/cares-" + "e"*64 + "/a.h", a, tarfile.LNKTYPE),
                                   (c, b, tarfile.LNKTYPE)]:
            with tarfile.open(archive, "w") as tar:
                for name in (TN, a):
                    tar.addfile(tarfile.TarInfo(name))
                if source == b:
                    prior = tarfile.TarInfo(b)
                    prior.type, prior.linkname = tarfile.LNKTYPE, a
                    tar.addfile(prior)
                link = tarfile.TarInfo(dest)
                link.type, link.linkname = kind, source
                tar.addfile(link)
            with self.subTest(dest=dest, source=source), self.assertRaisesRegex(ValueError, "invalid"):
                change(self.prefix, archive, digest(archive), self.old)
            self.assertEqual((self.prefix / TN).read_bytes(), b"old")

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
