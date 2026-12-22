#!/usr/bin/env python3
"""Build a portable Linux test directory. Run its run.sh in both ICU environments."""

import subprocess
import sys

import gen_tzdata
from linux_matrix import DRIVER, ROOT, build_matrix, options
from test_unicode_text import boundary_rows, normalization_rows

SUPPORT = ROOT / "scripts/text_linux"


def write_unicode(out):
    # Reuse the reference rules and source line numbers of the ctypes suite.
    # The guest needs neither Python nor the Unicode data files.
    with (out / "unicode.bin").open("wb") as dest:
        def numbers(values):
            dest.write((" ".join(map(str, values)) + "\n").encode("ascii"))

        def field(data):
            dest.write(str(len(data)).encode("ascii") + b":" + data)

        for line, inputs, forms in normalization_rows():
            numbers((line, 0))
            for value in inputs:
                field(value)
            numbers(index for form in forms for index in form)
        for mode, name in enumerate(("GraphemeBreakTest.txt", "WordBreakTest.txt"), 1):
            for line, value, expected in boundary_rows(name):
                numbers((line, mode))
                field(value)
                numbers(expected)
        dest.write(b"0 0")


def references(out, target):
    for script in ("gen_unicode_text.py", "gen_tzdata.py"):
        subprocess.run([sys.executable, ROOT / "scripts" / script, "--check"], check=True)
    subprocess.run([sys.executable, ROOT / "scripts/gen_tzdata.py", "--self-test"], check=True)
    subprocess.run(["node", ROOT / "scripts/gen_locale.cjs", "--check"], check=True)
    write_unicode(out)
    db = out / "tzdb"
    db.mkdir()
    for name in gen_tzdata.FILES:
        raw = (ROOT / "third_party/tzdb" / name).read_bytes()
        (db / name).write_bytes(raw.replace(b"\r\n", b"\n"))
    (out / "tzfiles").write_bytes((" ".join(gen_tzdata.FILES) + "\n").encode())
    command = ["clang", "-std=c11", "-O2", "-Wall", "-Wextra", "-Werror"]
    if target:
        command.append("--target=" + target)
    for name, flags in [("reference", []), ("reference-scalar", ["-DTN_REGEX_SCALAR"])]:
        subprocess.run([*command, *flags, "-I", ROOT / "crates/runtime-c/src",
                        SUPPORT / "reference.c", "-o", out / name], check=True)


def programs(out):
    subprocess.run(["node", ROOT / "scripts/test_locale.cjs", "--emit", out], check=True)
    tests = ROOT / "tests"
    text = tests / "text"
    # These fixtures end with print(). Their checked-in sidecars include
    # one editorial newline. Preserve all other output byte for byte.
    printed = [
        text / "normalization.tn", text / "graphemes.tn", text / "graphemes_gc.tn",
        *sorted(text.glob("regex_*.tn")),
        *(tests / "layers" / f"alloc_encoding_{name}.tn" for name in
          ("adapters", "base64", "hex", "module", "text", "utf16_le", "utf8", "window")),
        *sorted((tests / "layers").glob("alloc_encoding_phase60*.tn")),
    ]
    adapters = sorted((tests / "layers").glob("core_encoding_*.tn"))
    adapters += sorted((tests / "layers").glob("encoding_*.tn"))
    # Only the two println fixtures emit the sidecar's last newline.
    lines = {"encoding_borrowed_factory", "encoding_owning_inputs"}
    printed.extend(p for p in adapters if p.stem not in lines)
    corpus = [
        *(p for p in adapters if p.stem in lines),
        *printed,
        *(text / f"{name}.tn" for name in
          ("ascii", "chars", "chars_gc", "properties", "scalars", "utf8")),
        *(tests / "date" / f"{name}.tn" for name in
          ("date_basic", "date_invalid", "date_math", "date_time_math", "format",
           "now_in_parallel", "parse", "range_edges", "zones")),
    ]
    sources = [
        *corpus, out / "intl.tn", DRIVER / "duration_units.tn",
        *(DRIVER / f"text_{name}.tn" for name in
          ("words", "literal", "shape", "casing", "similarity")),
        *sorted(DRIVER.glob("locale_*.tn")), SUPPORT / "no_icu.tn",
    ]
    required = {
        "regex_class_repeat", "regex_unicode_atoms", "alloc_encoding_phase60_streaming",
        "locale_collation",
    }
    names = {s.stem for s in sources}
    if len(names) != len(sources):
        raise ValueError("Duplicate executable name in text suite")
    if missing := required - names:
        raise FileNotFoundError(f"Missing text fixtures: {sorted(missing)}")
    for source in sources:
        if source.parent == out:
            continue  # Intl supplies its own oracle.
        expected = source.with_suffix(".expected")
        output = b"ok" if source.name == "duration_units.tn" else b""
        if source in corpus or expected.exists():
            output = expected.read_bytes().replace(b"\r\n", b"\n")
        if source in printed:
            output = output.removesuffix(b"\n")
        (out / expected.name).write_bytes(output)
    return sources


def main():
    args = options(__doc__)
    out = args.out
    references(out, args.target_triple)
    sources = programs(out)
    common = [s.stem for s in sources if s.stem not in {"locale_collation", "no_icu"}]
    (out / "cases").write_bytes(("\n".join(common) + "\n").encode())
    # chars_gc intentionally retains temporary strings solely through traced
    # iterators. The no-GC variant keeps explicit owners across the same reads.
    build_matrix(args, sources, SUPPORT / "run.sh", no_gc_sources={
        ROOT / "tests/text/chars_gc.tn": SUPPORT / "no_gc/chars_gc.tn",
    })


if __name__ == "__main__":
    main()
