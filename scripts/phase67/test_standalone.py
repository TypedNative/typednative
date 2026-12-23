"""I10 checks with local fixtures, without a network or a VM."""
import json
import shutil
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

import zig_runtimes
from standalone import imports, audit_imports, include_zig_file
from providers import ROOT, key, tree, validate
from install import MANIFEST, TN, digest, manifest, native_files, verify


class Standalone(unittest.TestCase):
    def test_pinned_zig_runtimes(self):
        files = [(name, b"!<arch>\n" + name.encode()) for name in zig_runtimes.FILES]
        with tempfile.TemporaryDirectory() as tmp, patch.object(zig_runtimes, "zig_runtimes", return_value=files):
            directory = Path(tmp) / "archives"
            pin = zig_runtimes.build(directory)
            self.assertEqual(list(zig_runtimes.verify(directory, pin)), files)
            with self.assertRaisesRegex(ValueError, "index digest"):
                list(zig_runtimes.verify(directory, "0" * 64))
            file = directory / files[0][0]
            file.write_bytes(files[0][1] + b"changed")
            with self.assertRaisesRegex(ValueError, "runtime digest"):
                list(zig_runtimes.verify(directory, pin))
            file.unlink()
            with self.assertRaisesRegex(ValueError, "inventory"):
                list(zig_runtimes.verify(directory, pin))

    def test_linux_bundle_keeps_supported_headers_and_notices(self):
        for target in ("generic-glibc", "x86-linux-gnu", "any-linux-any", "x86-linux-any",
                       "x86_64-linux-musl", "generic-musl", "any-windows-any"):
            self.assertTrue(include_zig_file(f"lib/libc/include/{target}/header.h"))
        for target in ("generic-netbsd", "any-darwin-any", "arm-linux-musl"):
            self.assertFalse(include_zig_file(f"lib/libc/include/{target}/sys/header.h"))
            self.assertTrue(include_zig_file(f"lib/libc/include/{target}/LICENSE.txt"))
        self.assertTrue(include_zig_file("lib/include/stdio.h"))

    def test_external_imports(self):
        with patch("standalone.output", return_value="NeededLibraries [\n  libLLVM.so\n]"):
            with self.assertRaises(ValueError):
                imports("tn")
        with patch("standalone.output", return_value=""):
            with self.assertRaises(ValueError):
                imports("zig")
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            (root / "bin").mkdir()
            with patch("subprocess.check_output", side_effect=["  Name: kernel32.dll\n",
                                                             "  Name: VCRUNTIME140.dll\n"]):
                with self.assertRaisesRegex(RuntimeError, "tn-sdk.exe needs external"):
                    audit_imports(root, Path("tn.exe"), Path("tn-sdk.exe"))

    def test_static_provider_abi_and_integrity(self):
        for abi in ("linux-gnu", "windows-gnu"):
            with self.subTest(abi=abi):
                self.check_static_provider(abi)

    def check_static_provider(self, abi):
        other = "windows-gnu" if abi == "linux-gnu" else "linux-gnu"
        suffix = ".a" if abi == "linux-gnu" else ".lib"
        obj_suffix = ".o" if abi == "linux-gnu" else ""
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            vendor = ROOT / "third_party"
            ssl = root / key(abi, "tls-portable", vendor / "tls")
            asm = root / key(abi, "tls-asm", vendor / "tls")
            dns = root / key(abi, "cares", vendor / "cares")
            for folder, names in [(ssl, ["libssl" + suffix, "libcrypto" + suffix, "complete", "include/openssl/configuration.h"]),
                                  (dns, ["libcares.a", "include/ares.h"])]:
                for name in names:
                    file = folder / name
                    file.parent.mkdir(parents=True, exist_ok=True)
                    file.write_bytes(b"test")
            shutil.copytree(ssl, asm)
            header = ssl / "include/openssl/configuration.h"
            header.write_bytes(b"#define OPENSSL_NO_ASM")
            index = root / "index"
            index.write_bytes("".join(f"{p.name} {tree(p)}\n" for p in (dns, ssl, asm)).encode())
            pin = digest(index)
            validate(root, pin, abi)
            self.assertEqual(len(list(native_files(root, pin))), 11)
            base = index.read_bytes()
            for count in range(1, 5):
                obj = root / ("object-" + str(count) * 64 + obj_suffix)
                obj.write_bytes(bytes([count]))
                index.write_bytes(index.read_bytes() + f"{obj.name} {digest(obj)}\n".encode())
                if count != 4:
                    with self.assertRaisesRegex(ValueError, "ABI"):
                        validate(root, digest(index), abi)
            validate(root, digest(index), abi)
            self.assertEqual(len(list(native_files(root, digest(index)))), 15)
            obj.write_bytes(b"changed")
            with self.assertRaisesRegex(ValueError, "digest mismatch"):
                list(native_files(root, digest(index)))
            for obj in root.glob("object-*"):
                obj.unlink()
            index.write_bytes(base)
            header.write_bytes(b"wrong")
            with self.assertRaisesRegex(ValueError, "profile mismatch"):
                validate(root, pin, abi)
            header.write_bytes(b"#define OPENSSL_NO_ASM")
            with self.assertRaisesRegex(ValueError, "ABI"):
                validate(root, pin, other)
            with self.assertRaisesRegex(ValueError, "digest mismatch"):
                validate(root, "0" * 64, abi)
            (ssl / ("libcrypto" + suffix)).write_bytes(b"oops")
            with self.assertRaisesRegex(ValueError, "digest mismatch"):
                list(native_files(root, pin))
            (dns / "libcares.a").unlink()
            with self.assertRaisesRegex(ValueError, "missing provider"):
                validate(root, pin, abi)

    def test_inventory(self):
        with tempfile.TemporaryDirectory() as tmp, patch("install.sources", return_value=[]):
            root = Path(tmp)
            entry = root / TN
            entry.parent.mkdir()
            entry.write_bytes(b"tn")
            entry.chmod(0o755)
            name = "bin/native/linux-gnu/zig"
            tool = root / name
            tool.parent.mkdir(parents=True)
            tool.write_bytes(b"zig")
            record = manifest(digest(entry), {name: digest(tool)})
            self.assertEqual(json.loads(record)["format"], 6)
            (root / MANIFEST).write_bytes(record)
            self.assertEqual(verify(root, record), record)
            tool.write_bytes(b"bad")
            with self.assertRaises(ValueError):
                verify(root, record)
            tool.write_bytes(b"zig")
            (tool.parent / "extra").touch()
            with self.assertRaises(ValueError):
                verify(root, record)


if __name__ == "__main__":
    unittest.main()
