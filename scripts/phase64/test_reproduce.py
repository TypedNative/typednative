"""Small package regressions, without compiling or downloading a toolchain."""
import json
import os
from pathlib import Path
import tarfile
import tempfile
import unittest
from unittest.mock import patch

from reproduce import EXAMPLES, PROGRAMS, LINUX, WINDOWS, MANIFEST, package, sha
from install import DOCUMENTS, LICENSES, NATIVE, native_files


class Reproduction(unittest.TestCase):
    def test_portable_metadata(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            for target, name in ((WINDOWS, "bin/tn.exe"), (LINUX, "bin/tn")):
                reports = []
                for index in (1, 2):
                    src = root / (target + str(index))
                    src.mkdir()
                    for doc in DOCUMENTS:
                        (src / doc).write_bytes(doc.encode())
                    for source in PROGRAMS.values():
                        (src / source).parent.mkdir(parents=True, exist_ok=True)
                        (src / source).write_bytes(b"example")
                    binary = src / "compiler"
                    binary.write_bytes(b"fixture")
                    os.utime(binary, (index, index))
                    dest = src / "archive.tar"
                    with patch("reproduce.sources", return_value=[]):
                        reports.append(package(src, binary, target, dest))
                    with tarfile.open(dest) as tar:
                        samples = [f"{EXAMPLES}/{stem}.{ext}" for stem in PROGRAMS
                                   for ext in ("tn", "expected")]
                        self.assertEqual(tar.getnames(), [name, *[f"{LICENSES}/{d}" for d in DOCUMENTS], *samples, MANIFEST])
                        self.assertEqual(tar.getmember(name).mode, 0o755)
                        self.assertEqual(tar.getmember(name).mtime, 0)
                        record = json.load(tar.extractfile(MANIFEST))
                        self.assertEqual(record["format"], 4)
                        self.assertEqual(record["sha256"][name], sha(b"fixture"))
                self.assertEqual(reports[0], reports[1])

    def test_dedup_scope_and_reproducibility(self):
        with tempfile.TemporaryDirectory() as tmp, patch("reproduce.sources", return_value=[]):
            root = Path(tmp)
            for doc in DOCUMENTS:
                (root / doc).write_bytes(b"same")
            for source in PROGRAMS.values():
                (root / source).parent.mkdir(parents=True, exist_ok=True)
                (root / source).write_bytes(b"same")
            binary = root / "compiler"
            binary.write_bytes(b"same")
            a, b, c = [NATIVE + "/tls-portable-" + k * 64 for k in "abc"]
            other = NATIVE + "/tls-asm-" + "d" * 64
            entries = []
            for n, (part, body) in enumerate([(a + "/include/x.h", b"same"),
                                               (b + "/include/x.h", b"same"),
                                               (c + "/include/x.h", b"changed"),
                                               (b + "/include/y.h", b"same"),
                                               (other + "/include/x.h", b"same")]):
                f = root / str(n)
                f.write_bytes(body)
                entries.append((part, f, sha(body)))
            with patch("reproduce.native_files", return_value=entries):
                for target in (LINUX, WINDOWS):
                    dest = root / "sdk.tar"
                    one = package(root, binary, target, dest, (root, "pin"))
                    self.assertEqual(one, package(root, binary, target, dest, (root, "pin")))
                    with tarfile.open(dest) as tar:
                        links = [(m.name, m.linkname) for m in tar if m.islnk()]
                        self.assertEqual(links, [(b + "/include/x.h", a + "/include/x.h")])

    def test_native_inventory(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            key = "object-" + "b" * 64
            (root / key).write_bytes(b"obj")
            entry = f"{key} {sha(b'obj')}\n"
            index = root / "index"
            index.write_bytes(entry.encode())
            pin = sha(index.read_bytes())
            paths = [p for p, _, _ in native_files(root, pin)]
            self.assertEqual(paths, [NATIVE + "/index", NATIVE + "/" + key])
            with self.assertRaisesRegex(ValueError, "index digest"):
                list(native_files(root, "0" * 64))
            (root / "unexpected").touch()
            with self.assertRaisesRegex(ValueError, "unexpected"):
                list(native_files(root, pin))
            for invalid in ("", entry * 2, "../" + entry, entry.replace("object-", "other-")):
                index.write_bytes(invalid.encode())
                with self.subTest(index=invalid), self.assertRaises(ValueError):
                    list(native_files(root, sha(index.read_bytes())))

    def test_missing_licenses(self):
        with tempfile.TemporaryDirectory() as tmp, patch("reproduce.sources", return_value=[]):
            root = Path(tmp)
            binary = root / "compiler"
            binary.write_bytes(b"fixture")
            with self.assertRaises(FileNotFoundError):
                package(root, binary, LINUX, root / "missing.tar")
            (root / DOCUMENTS[0]).touch()
            with self.assertRaisesRegex(ValueError, "empty or invalid license"):
                package(root, binary, WINDOWS, root / "empty.tar")

    def test_invalid_inputs(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            binary = root / "compiler"
            for encoding in ("utf-8", "utf-16-le"):
                binary.write_bytes(str(root).encode(encoding))
                with self.assertRaisesRegex(ValueError, "checkout path"):
                    package(root, binary, LINUX, root / "package.tar")
            binary.write_bytes(b"fixture")
            with patch("reproduce.sources", return_value=[("data", binary, "0" * 64)]):
                with self.assertRaisesRegex(ValueError, "invalid source"):
                    package(root, binary, LINUX, root / "package.tar")


if __name__ == "__main__":
    unittest.main()
