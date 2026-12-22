import hashlib
import subprocess
import unittest

from privacy import ROOT, findings


class Privacy(unittest.TestCase):
    def test_ignore(self):
        names = [".env", "nested/.env.local", ".npmrc", "private.key", "cert.pfx",
                 "secrets.json", "id_ed25519", "local.pem"]
        out = subprocess.check_output(["git", "check-ignore", "--no-index", *names,
                                       ".env.example", "main.tn"], cwd=ROOT)
        self.assertEqual(out.decode().splitlines(), names)

    def test_keys_are_bound_to_path_and_content(self):
        key = b"-----BEGIN " + b"PRIVATE KEY-----\nfixture"
        known = {(b"fixture.pem", hashlib.sha256(key).hexdigest())}
        self.assertFalse(list(findings(b"fixture.pem", key, known)))
        for path, body in [(b"other.pem", key), (b"fixture.pem", key + b"x")]:
            self.assertEqual(list(findings(path, body, known)), ["unreviewed key"])

    def test_redacted_categories(self):
        token = b"ghp_" + b"a" * 36
        data = token + b" C:" + b"/Users/example/test"
        self.assertEqual(list(findings(b"x/.env.local", data, set())),
                         ["sensitive filename", "token", "local path"])
        self.assertFalse(list(findings(b".env.example", b"", set())))


if __name__ == "__main__":
    unittest.main()
