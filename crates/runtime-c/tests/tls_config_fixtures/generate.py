"""One-time TEST ONLY fixture generation; tests never need Python or a crypto CLI.

Existing EC bytes come from driver/tests/tls_fixtures. New private keys are test
material only. Committed bytes, fixed dates and local names make execution fixed.
Regeneration intentionally changes newly generated RSA/EC keys and signatures.
"""
from pathlib import Path
from datetime import datetime, timezone
from cryptography import x509
from cryptography.hazmat.primitives import hashes, serialization as s
from cryptography.hazmat.primitives.asymmetric import ec, rsa
from cryptography.x509.oid import NameOID

HERE = Path(__file__).resolve().parent
BASE = HERE.parents[2] / "driver/tests/tls_fixtures"


def put(name, data):
    (HERE / name).write_bytes(data)


def key_formats(prefix, key):
    for suffix, encoding in [("pem", s.Encoding.PEM), ("der", s.Encoding.DER)]:
        put(f"{prefix}-pkcs8.{suffix}", key.private_bytes(encoding, s.PrivateFormat.PKCS8, s.NoEncryption()))
        put(f"{prefix}-traditional.{suffix}", key.private_bytes(encoding, s.PrivateFormat.TraditionalOpenSSL, s.NoEncryption()))


def cert(name, key, ca=False, signing=None):
    subject = x509.Name([x509.NameAttribute(NameOID.COMMON_NAME, "TLS configuration TEST ONLY")])
    builder = (x509.CertificateBuilder().subject_name(subject).issuer_name(subject)
               .public_key(key.public_key()).serial_number(120)
               .not_valid_before(datetime(2020, 1, 1, tzinfo=timezone.utc))
               .not_valid_after(datetime(2040, 1, 1, tzinfo=timezone.utc))
               .add_extension(x509.BasicConstraints(ca=ca, path_length=None), critical=True))
    if signing is not None:
        builder = builder.add_extension(x509.KeyUsage(True, False, False, False, False, signing, signing, False, False), critical=True)
    certificate = builder.sign(key, hashes.SHA256())
    put(name, certificate.public_bytes(s.Encoding.PEM))


ec_key = s.load_pem_private_key((BASE / "server-key.pem").read_bytes(), None)
key_formats("ec", ec_key)
for name in ["root", "server"]:
    put(f"{name}.der", x509.load_pem_x509_certificate((BASE / f"{name}.pem").read_bytes()).public_bytes(s.Encoding.DER))

# SEC1 retains the original public point while its private scalar becomes zero.
sec1 = bytearray(ec_key.private_bytes(s.Encoding.DER, s.PrivateFormat.TraditionalOpenSSL, s.NoEncryption()))
assert sec1[:7] == bytes.fromhex("30770201010420")
sec1[7:39] = bytes(32)
# Wrap the invalid SEC1 inside the original PKCS#8 container, preserving its point.
pkcs8 = bytearray(ec_key.private_bytes(s.Encoding.DER, s.PrivateFormat.PKCS8, s.NoEncryption()))
original = ec_key.private_bytes(s.Encoding.DER, s.PrivateFormat.TraditionalOpenSSL, s.NoEncryption())
# PKCS#8's inner SEC1 omits named-curve parameters; locate only the scalar.
scalar = original[7:39]
offset = pkcs8.index(scalar)
pkcs8[offset:offset + 32] = bytes(32)
put("ec-zero-pkcs8.der", pkcs8)
import base64
encoded = base64.b64encode(pkcs8)
put("ec-zero-pkcs8.pem", b"-----BEGIN PRIVATE KEY-----\n" + b"\n".join(encoded[i:i+64] for i in range(0, len(encoded), 64)) + b"\n-----END PRIVATE KEY-----\n")

for suffix, encoding in [("pem", s.Encoding.PEM), ("der", s.Encoding.DER)]:
    put(f"encrypted.{suffix}", ec_key.private_bytes(encoding, s.PrivateFormat.PKCS8, s.BestAvailableEncryption(b"TEST ONLY")))
    put(f"public.{suffix}", ec_key.public_key().public_bytes(encoding, s.PublicFormat.SubjectPublicKeyInfo))
put("encrypted-traditional.pem", ec_key.private_bytes(s.Encoding.PEM, s.PrivateFormat.TraditionalOpenSSL, s.BestAvailableEncryption(b"TEST ONLY")))
put("openssh.pem", ec_key.private_bytes(s.Encoding.PEM, s.PrivateFormat.OpenSSH, s.NoEncryption()))
cert("ca-no-keyusage.pem", ec_key, True)
cert("ca-bad-keyusage.pem", ec_key, True, False)
for prefix, key in [("rsa", rsa.generate_private_key(65537, 2048)), ("p384", ec.generate_private_key(ec.SECP384R1()))]:
    key_formats(prefix, key)
    cert(f"{prefix}-cert.pem", key)
    put(f"{prefix}-cert.der", x509.load_pem_x509_certificate((HERE / f"{prefix}-cert.pem").read_bytes()).public_bytes(s.Encoding.DER))
