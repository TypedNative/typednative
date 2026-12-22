"""Public acceptance fixtures shared by native and installed guest runners."""
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
DRIVER = ROOT / "crates/driver/tests"
GROUPS = {
    "I1-I4": "binary archive crypto",
    "I5": "varint frames zip",
    "I6": "hash kdf password aead keys",
    "I7": "blake3 pq stream",
    "I8": "tar brotli fastlanes alp fsst",
    "I10": "queries ct",
}
LAYERS = {"core_io_completion": "42423342231316", "index_address_fixed_field": "truetrue4",
          "binary_read_u32": "2147483649537354"}


def fixtures():
    cases = [DRIVER / f"phase63_{name}.tn" for names in GROUPS.values() for name in names.split()]
    if len(set(cases)) != len(cases) or set(cases) != set(DRIVER.glob("phase63_*.tn")):
        raise ValueError("unclassified, missing or duplicate Phase 63 fixture")
    return cases + [ROOT / f"tests/layers/{name}.tn" for name in LAYERS] + [
        ROOT / "manual/examples/archive_crypto.tn"]


def verify_guest(exit_code, markers, executed, modes, release):
    if exit_code or markers != [*(f"passed {m}" for m in modes), "TN_VM_EXIT=0"]:
        raise SystemExit(f"Incomplete guest run {markers}, exit {exit_code}")
    if release:
        cases = fixtures()
        expected = [f"ok {p.stem}-{mode}" for mode in modes for p in cases]
        if executed != expected:
            raise SystemExit(f"Unexpected fixture sequence: {executed}, expected {expected}")
