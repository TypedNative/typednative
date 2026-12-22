"""Compare Phase 60's text codecs with the corresponding Python codecs."""

import argparse
from pathlib import Path
import subprocess
import tempfile


SAMPLE = "Aé€😀\ufffd\U0010ffff"
CP1252_C1 = {0x81, 0x8D, 0x8F, 0x90, 0x9D}
LEGACY = (
    ("Ascii", "ascii", bytes(range(128))),
    ("Latin1", "latin-1", bytes(range(256))),
    ("Windows1252", "cp1252", bytes(range(256))),
)
UNICODE = tuple(
    (f"Utf{width}", order, f"utf-{width}-{order}")
    for width in (16, 32)
    for order in ("le", "be")
)


def literal(data):
    return "[" + ", ".join(map(str, data)) + "]"


def fixtures():
    cases = []
    for codec, python_name, source in LEGACY:
        if codec == "Windows1252":
            text = "".join(chr(b) if b in CP1252_C1 else bytes([b]).decode(python_name) for b in source)
        else:
            text = source.decode(python_name)
        utf8 = text.encode()
        cases.append((f"{codec}Decoder", "new", False, source, utf8))
        cases.append((f"{codec}Encoder", "new", True, utf8, source))
    for codec, order, python_name in UNICODE:
        encoded = SAMPLE.encode(python_name)
        cases.append((f"{codec}Encoder", order, True, SAMPLE.encode(), encoded))
        cases.append((f"{codec}Decoder", order, False, encoded, SAMPLE.encode()))
    return cases


def program(cases):
    parts = ["import alloc.encoding as enc;\nimport core.encoding as codec;\n"]
    for index, (name, factory, encode, source, expected) in enumerate(cases):
        action = "encode" if encode else "decode"
        error = "EncodeError" if encode else "DecodeError"
        parts.append(f"""
function case_{index}(): bool {{
    let c = enc.{name}.{factory}();
    let storage: [u8] = {literal(bytes(len(expected)))};
    let write out: Slice<u8> = storage;
    let step = try codec.{action}_into<enc.{name}, codec.{error}, codec.Utf8Text>(
        write c, {literal(source)}, write out,
    ) else {{ return false; }};
    match (step.status) {{ .Finished => {{}}, _ => {{ return false; }} }}
    println(step.produced);
    for i of 0..step.produced {{ println(out[i]); }}
    return true;
}}
""")
    parts.append("\nfunction main(): i32 {\n")
    for index in range(len(cases)):
        parts.append(f"    if (!case_{index}()) {{ return {index + 1}; }}\n")
    parts.append("    return 0;\n}\n")
    return "".join(parts)


def run(tn, backend, no_gc):
    cases = fixtures()
    with tempfile.TemporaryDirectory(prefix="tn_phase60_") as work:
        directory = Path(work)
        source = directory / "encoding_crosscheck.tn"
        executable = directory / "encoding_crosscheck.exe"
        source.write_text(program(cases), encoding="utf-8")
        args = [str(tn), "build", "--backend", backend, str(source), "-o", str(executable)]
        if no_gc:
            args.append("--no-gc")
        build = subprocess.run(args, capture_output=True, text=True)
        if build.returncode:
            raise SystemExit(build.stderr)
        outcome = subprocess.run([str(executable)], capture_output=True, text=True)
    if outcome.returncode:
        raise SystemExit(f"TypedNative codec case {outcome.returncode} failed\n{outcome.stderr}")
    values = iter(map(int, outcome.stdout.split()))
    for name, method, _, _, expected in cases:
        actual = bytes(next(values) for _ in range(next(values)))
        if actual != expected:
            raise SystemExit(f"{name}.{method}: expected {expected.hex()}, got {actual.hex()}")
    if next(values, None) is not None:
        raise SystemExit("unexpected trailing output")
    print(f"{len(cases)} codec comparisons passed ({backend}), 5 documented CP1252 differences")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--tn", type=Path, default=Path("target/debug/tn.exe"))
    parser.add_argument("--backend", choices=("llvm", "c"), default="llvm")
    parser.add_argument("--no-gc", action="store_true")
    args = parser.parse_args()
    run(args.tn.resolve(), args.backend, args.no_gc)


if __name__ == "__main__":
    main()
