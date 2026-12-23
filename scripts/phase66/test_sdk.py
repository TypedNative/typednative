"""Offline regressions for the user installer. Never touch the real user PATH."""
import argparse
import hashlib
import io
import json
import os
from pathlib import Path
import subprocess
import sys
import tarfile
import tempfile
import unittest
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parent))
import releases
import sdk
import bootstrap
import manager
import user_path
from install import manifest, NATIVE, TN


def sha(data):
    return hashlib.sha256(data).hexdigest()


class Paths(unittest.TestCase):
    def test_registry_edit_preserves_existing_entries(self):
        value = r"%USERPROFILE%\bin;D:\Other"
        path = r"C:\SDK folder\bin"
        added = user_path.windows_value(value, path, False)
        self.assertEqual(added, path + ";" + value)
        self.assertEqual(user_path.windows_value(added, path, False), added)
        self.assertEqual(user_path.windows_value(added, path, True), value)
        self.assertEqual(user_path.windows_value(value, path, True), value)

    def test_profile_round_trip(self):
        with tempfile.TemporaryDirectory() as tmp:
            profile = Path(tmp) / ".profile"
            original = b"# user config without trailing newline"
            profile.write_bytes(original)
            directory = "/tmp/our 'SDK' $HOME/bin"
            self.assertTrue(user_path.shell_path(profile, directory, False))
            self.assertFalse(user_path.shell_path(profile, directory, False))
            if os.name != "nt":
                command = '. "$1"; . "$1"; printf "%s" "$PATH"'
                result = subprocess.check_output(["sh", "-c", command, "sh", profile])
                self.assertEqual(result.decode(), directory + ":" + os.environ["PATH"])
            user_path.shell_path(profile, directory, True)
            self.assertEqual(profile.read_bytes(), original)

    @unittest.skipUnless(os.name == "nt", "Windows registry")
    def test_user_path_registry(self):
        import ctypes
        import winreg
        with patch.object(winreg, "OpenKey") as opened, patch.object(winreg, "QueryValueEx",
                return_value=(r"%USERPROFILE%\bin", winreg.REG_EXPAND_SZ)), \
                patch.object(winreg, "SetValueEx") as write, patch.object(ctypes, "windll"):
            self.assertTrue(user_path.windows_path(r"C:\TypedNative\bin", False))
            opened.assert_called_once_with(winreg.HKEY_CURRENT_USER, "Environment", 0,
                                           winreg.KEY_QUERY_VALUE | winreg.KEY_SET_VALUE)
            self.assertEqual(write.call_args.args[3:], (winreg.REG_EXPAND_SZ,
                             r"C:\TypedNative\bin;%USERPROFILE%\bin"))

    def test_binary_version(self):
        with patch("subprocess.check_output", return_value=b"tn 1.0.0\n"):
            sdk.check_binary("tn", "v1.0.0", Path("."))
            with self.assertRaises(ValueError):
                sdk.check_binary("tn", "v1.0.1", Path("."))

    def test_doctor_status(self):
        with patch("subprocess.check_output", return_value=b"doctor   Check toolchain"), \
                patch("subprocess.run") as run:
            run.return_value.returncode = 1
            self.assertEqual(sdk.doctor("tn", Path(".")), 1)
            self.assertEqual(run.call_args.args[0], ["tn", "doctor", "--verbose"])


class Lifecycle(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name).resolve()
        self.args = argparse.Namespace(prefix=self.root / "SDK folder", offline=self.root,
                                       version="v1.0.0", action="install", no_path=False)
        self.profile = self.root / ".profile"
        self.profile.write_text("# existing")
        self.enterContext(patch("install.sources", return_value=[]))
        self.enterContext(patch("sdk.check_binary"))
        self.enterContext(patch("sdk.doctor", return_value=0))
        self.enterContext(patch("user_path.edit", side_effect=lambda p, remove=False:
                                user_path.shell_path(self.profile, "/managed/bin", remove)))
        self.enterContext(patch("releases.TRUST", self.root))
        self.call("minisign", "-G", "-W", "-p", "release.pub", "-s", "key")
        self.call("ssh-keygen", "-q", "-t", "ed25519", "-N", "", "-f", "ssh")
        (self.root / "allowed_signers").write_text(
            'typednative-release namespaces="git" ' + (self.root / "ssh.pub").read_text())
        self.binary = self.args.prefix / "sdk" / TN
        self.bundle()

    def call(self, *args, data=b""):
        return subprocess.run(args, input=data, cwd=self.root, stdout=subprocess.PIPE,
                              stderr=subprocess.PIPE, check=True).stdout

    def bundle(self, binary=None, native=None, links=None):
        tag = self.args.version
        body = binary or tag.encode()
        files = native or {}
        record = manifest(sha(body), {name: sha(data) for name, data in files.items()})
        self.archive = self.root / f"tn-{tag[1:]}-{sdk.target()}.tar"
        with tarfile.open(self.archive, "w") as tar:
            for name, data in [(TN, body), *files.items(), ("phase63.json", record)]:
                item = tarfile.TarInfo(name)
                item.mode = 0o755 if name == TN else 0o644
                if links and name in links:
                    item.type = tarfile.LNKTYPE
                    item.linkname = links[name]
                    tar.addfile(item)
                    continue
                item.size = len(data)
                tar.addfile(item, io.BytesIO(data))
        digest = sha(self.archive.read_bytes())
        report = json.dumps(dict(version=tag[1:], revision="a" * 40,
                                 targets={sdk.target(): dict(tar=digest, manifest=sha(record))})).encode()
        (self.root / "verified.json").write_bytes(report)
        sums = (f"{sha(report)}  verified.json\n" +
                "".join(f"{digest}  tn-{tag[1:]}-{t}.tar\n" for t in releases.TARGETS)).encode()
        (self.root / "SHA256SUMS").write_bytes(sums)
        self.call("minisign", "-S", "-s", "key", "-m", "SHA256SUMS", "-x", "SHA256SUMS.minisig")
        payload = (f"object {'a'*40}\ntype commit\ntag {tag}\ntagger Example <a@test.invalid> 1 +0000\n\n"
                   f"TypedNative {tag}\n\nSHA256SUMS {sha(sums)}\n").encode()
        signature = self.call("ssh-keygen", "-Y", "sign", "-n", "git", "-f", "ssh", data=payload)
        (self.root / (tag + ".tag")).write_bytes(payload + signature)

    def test_signed_upgrade_to_native_sdk(self):
        self.assertEqual(sdk.manage(self.args), 0)
        self.args.action = "update"
        self.args.version = "v1.0.1"
        key = "object-" + "a" * 64
        data = b"object"
        files = {f"{NATIVE}/{key}": data, f"{NATIVE}/index": f"{key} {sha(data)}\n".encode()}
        self.bundle(native={**files, f"{NATIVE}/{key}": b"broken"})
        with self.assertRaisesRegex(ValueError, "native entry digest mismatch"):
            sdk.manage(self.args)
        self.assertEqual(self.binary.read_bytes(), b"v1.0.0")
        second = "object-" + "b" * 64
        files[f"{NATIVE}/index"] += f"{second} {sha(data)}\n".encode()
        files[f"{NATIVE}/{second}"] = data
        self.bundle(native=files, links={f"{NATIVE}/{second}": f"{NATIVE}/{key}"})
        self.assertEqual(sdk.manage(self.args), 0)
        obj = self.binary.parents[1] / NATIVE / key
        self.assertEqual(obj.read_bytes(), data)
        self.assertTrue(obj.samefile(obj.with_name(second)))
        obj.write_bytes(b"edited")
        self.args.action = "uninstall"
        with self.assertRaisesRegex(ValueError, "native entry digest mismatch"):
            sdk.manage(self.args)
        obj.write_bytes(data)
        self.assertEqual(sdk.manage(self.args), 0)

    def test_authenticated_upgrade_and_remove(self):
        self.assertEqual(sdk.manage(self.args), 0)
        self.args.action = "update"
        with patch("sdk.unpack", side_effect=AssertionError("redundant unpack")):
            self.assertEqual(sdk.manage(self.args), 0)
        self.args.version = "v1.0.1"
        self.bundle()
        for name in ("SHA256SUMS.minisig", "SHA256SUMS", "verified.json",
                     "v1.0.1.tag", self.archive.name):
            path = self.root / name
            old = path.read_bytes()
            path.write_bytes(b"tampered")
            with self.subTest(name=name), self.assertRaises((ValueError, subprocess.CalledProcessError)):
                sdk.manage(self.args)
            self.assertEqual(self.binary.read_bytes(), b"v1.0.0")
            path.write_bytes(old)
        rename = Path.rename

        def fail_swap(src, dest):
            if src.name == "new":
                raise PermissionError("simulated activation failure")
            return rename(src, dest)

        with patch.object(Path, "rename", fail_swap), self.assertRaises(PermissionError):
            sdk.manage(self.args)
        self.assertEqual(self.binary.read_bytes(), b"v1.0.0")
        self.assertEqual(sdk.manage(self.args), 0)
        self.assertEqual(self.binary.read_bytes(), b"v1.0.1")
        self.args.version = "v1.0.0"
        with self.assertRaisesRegex(ValueError, "downgrade"):
            sdk.manage(self.args)
        self.args.action = "uninstall"
        extra = self.binary.parent / "keep"
        extra.touch()
        with self.assertRaises(ValueError):
            sdk.manage(self.args)
        self.assertTrue(extra.exists())
        extra.unlink()
        self.assertEqual(sdk.manage(self.args), 0)
        self.assertFalse(self.args.prefix.exists())
        self.assertEqual(self.profile.read_text(), "# existing")

    def test_versioned_upgrade_switch_and_recovery(self):
        args = self.args
        prefix = args.prefix
        self.assertEqual(bootstrap.manage(args), 0)
        self.assertEqual(manager.active(prefix), "1.0.0")
        args.version = "v1.0.1"
        self.bundle()
        with patch.object(manager, "select", side_effect=PermissionError("activation failed")):
            with self.assertRaises(PermissionError):
                manager.commands(prefix, ["update", "1.0.1", "--offline", str(self.root)])
        self.assertEqual(manager.active(prefix), "1.0.0")
        self.assertEqual(manager.installed(prefix), ["1.0.0", "1.0.1"])
        with patch("sdk.unpack", side_effect=AssertionError("redundant unpack")):
            manager.commands(prefix, ["update", "1.0.1", "--offline", str(self.root)])
        self.assertEqual(manager.active(prefix), "1.0.1")
        with self.assertRaisesRegex(ValueError, "downgrade"):
            manager.commands(prefix, ["update", "1.0.0", "--offline", str(self.root)])
        manager.commands(prefix, ["use", "1.0.0"])
        with self.assertRaises(ValueError):
            manager.commands(prefix, ["uninstall", "1.0.0"])
        extra = manager.compiler(prefix, "1.0.1").parent / "keep"
        extra.touch()
        with self.assertRaises(ValueError):
            manager.commands(prefix, ["uninstall", "1.0.1"])
        extra.unlink()
        manager.commands(prefix, ["uninstall", "1.0.1"])
        self.assertEqual(manager.installed(prefix), ["1.0.0"])
        args.action = "uninstall"
        bootstrap.manage(args)
        self.assertEqual(self.profile.read_text(), "# existing")

    def test_migration_rollback(self):
        sdk.manage(self.args)
        self.args.action = "migrate"
        rename = Path.rename

        def fail(src, dest):
            if src.name == "new":
                raise PermissionError("activation failed")
            return rename(src, dest)

        with patch.object(Path, "rename", fail), self.assertRaises(PermissionError):
            bootstrap.manage(self.args)
        self.assertEqual(self.binary.read_bytes(), b"v1.0.0")
        bootstrap.manage(self.args)
        self.assertEqual(manager.compiler(self.args.prefix, "1.0.0").read_bytes(), b"v1.0.0")

    def test_launcher_runs_selected_binary(self):
        args = self.args
        source = self.root / "version.c"
        for version in ("1.0.0", "1.0.1"):
            source.write_text('#include <stdio.h>\nint main(void) { puts("tn ' + version + '"); }')
            program = self.root / "sample.exe"
            self.call("clang", str(source), "-o", str(program))
            args.version = "v" + version
            self.bundle(program.read_bytes())
            bootstrap.manage(args)
        self.assertEqual(self.call(self.binary, "--version").strip(), b"tn 1.0.0")
        self.assertEqual(self.call(self.binary, "+1.0.1", "--version").strip(), b"tn 1.0.1")
        (self.root / "package.tn.json").write_text('{"sdk":"1.0.1"}')
        self.assertEqual(self.call(self.binary, "--version").strip(), b"tn 1.0.1")
        self.assertEqual(self.call(self.binary, "+1.0.0", "--version").strip(), b"tn 1.0.0")

    def test_project_resolution(self):
        child = self.root / "nested"
        child.mkdir()
        (self.root / "package.tn.json").write_text('{"sdk":"1.2.3"}')
        self.assertEqual(manager.project_version(child), "1.2.3")
        manifest = child / "package.tn.json"
        manifest.write_text('{"compiler":"^1.0.0"}')
        self.assertIsNone(manager.project_version(child))
        manifest.write_text('{"sdk":"../1.2.3"}')
        with self.assertRaises(ValueError):
            manager.project_version(child)
        with self.assertRaises(ValueError):
            manager.commands(self.args.prefix, ["use", "../1.2.3"])

    def test_no_path_and_foreign_prefix(self):
        self.args.no_path = True
        self.args.prefix.mkdir()
        with self.assertRaises(ValueError):
            sdk.manage(self.args)
        self.args.prefix.rmdir()
        self.assertEqual(sdk.manage(self.args), 0)
        self.args.action = "uninstall"
        self.assertEqual(sdk.manage(self.args), 0)
        user_path.edit.assert_not_called()


if __name__ == "__main__":
    unittest.main()
