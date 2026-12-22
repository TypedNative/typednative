#!/usr/bin/env python3
"""Run the native std.text implementation against its vendored Unicode conformance data."""

import argparse
import ctypes
import random
from pathlib import Path
import subprocess
import sys
import tempfile

ROOT = Path(__file__).resolve().parents[1]
UCD = ROOT / "third_party/ucd"
NATIVE = ROOT / "crates/runtime-c/src"

# Explicit exports also let ctypes load the test library on Windows.
BRIDGE = """
#ifdef _WIN32
#define EXPORT __declspec(dllexport)
#else
#define EXPORT
#endif
EXPORT double edit_similarity(const uint8_t *a, size_t n, const uint8_t *b, size_t m) {
    return tn_uc_similarity(a, n, b, m, 1);
}
EXPORT void *normalize(const uint8_t *input, size_t length, int form) {
    return tn_uxt_normalize(input, length, form);
}
EXPORT const uint8_t *normalized_bytes(const void *result) {
    return tn_uxt_normalized_bytes(result);
}
EXPORT size_t normalized_len(const void *result) {
    return tn_uxt_normalized_len(result);
}
EXPORT void normalized_free(void *result) { tn_uxt_normalized_free(result); }
EXPORT size_t next_grapheme(const uint8_t *input, size_t length, size_t start) {
    return tn_uxt_next_grapheme(input, length, start);
}
EXPORT size_t next_word(const uint8_t *input, size_t length, size_t start) {
    int32_t lexical;
    return tn_uxt_next_word(input, length, start, &lexical);
}
"""


def configure(path):
    library = ctypes.CDLL(str(path))
    size, pointer, data = ctypes.c_size_t, ctypes.c_void_p, ctypes.c_char_p
    library.normalize.argtypes = (data, size, ctypes.c_int)
    library.normalize.restype = pointer
    library.normalized_bytes.argtypes = (pointer,)
    library.normalized_bytes.restype = pointer
    library.normalized_len.argtypes = (pointer,)
    library.normalized_len.restype = size
    library.normalized_free.argtypes = (pointer,)
    library.normalized_free.restype = None
    library.next_grapheme.argtypes = (data, size, size)
    library.next_grapheme.restype = size
    library.next_word.argtypes = (data, size, size)
    library.next_word.restype = size
    library.edit_similarity.argtypes = (data, size, data, size)
    library.edit_similarity.restype = ctypes.c_double
    return library


def check_similarity(library):
    """Compare the native bit vectors against scalar DP on Unicode code points."""
    def reference(a, b):
        row = list(range(len(b) + 1))
        for i, left in enumerate(a, 1):
            prev, row = row, [i]
            for j, right in enumerate(b, 1):
                row.append(min(prev[j] + 1, row[-1] + 1, prev[j - 1] + (left != right)))
        return 1.0 - row[-1] / max(len(a), len(b), 1)

    rng = random.Random(134)
    cases = [("", ""), ("", "abc"), ("a" * 257, "b" * 257)]
    for size in (1, 15, 16, 17, 31, 63, 64, 65, 127, 128, 129, 193, 257):
        for alphabet in ("ab", "aéΩ💙漢\0", "".join(map(chr, range(32, 160)))):
            for delta in (0, 1, 17, 65):
                a = "".join(rng.choices(alphabet, k=size))
                b = "".join(rng.choices(alphabet, k=size + delta))
                cases.append((a, b))
                cases.append(("Ω" + a + "X", "Ω" + b + "X"))
    for distinct in (63, 64, 65):
        a = "".join(map(chr, range(256, 256 + distinct))) * 2
        cases.append((a, a[::-1]))
    for a, b in cases:
        expected = reference(a, b)
        x, y = a.encode(), b.encode()
        for left, right in ((x, y), (y, x)):
            got = library.edit_similarity(left, len(left), right, len(right))
            if got != expected:
                raise AssertionError((a, b, expected, got))
    print(f"Levenshtein: {2 * len(cases)} comparisons passed")


def normalized(library, text, mode):
    handle = library.normalize(text, len(text), mode)
    if not handle:
        raise MemoryError("Unicode normalization failed")
    try:
        return ctypes.string_at(library.normalized_bytes(handle), library.normalized_len(handle))
    finally:
        library.normalized_free(handle)


def cases(path):
    for line, raw in enumerate((UCD / path).read_text(encoding="utf-8").splitlines(), start=1):
        case = raw.partition("#")[0].strip()
        if case and not case.startswith("@"):
            yield line, case


def utf8(codepoints):
    return "".join(chr(int(point, 16)) for point in codepoints.split()).encode()


def normalization_rows():
    for line, case in cases("NormalizationTest.txt"):
        inputs = [utf8(field) for field in case.split(";")[:5]]
        nfd, nfc, nfkd, nfkc = (2, 2, 2, 4, 4), (1, 1, 1, 3, 3), (4,) * 5, (3,) * 5
        yield line, inputs, (nfd, nfc, nfkd, nfkc)


def check_normalization(library):
    comparisons = rows = 0
    for line, inputs, forms in normalization_rows():
        for mode, expected in enumerate(forms):
            for text, index in zip(inputs, expected):
                actual = normalized(library, text, mode)
                if actual != inputs[index]:
                    raise AssertionError(
                        f"NormalizationTest.txt:{line} mode {mode} for {text.hex()}: "
                        f"expected {inputs[index].hex()}, got {actual.hex()}"
                    )
                comparisons += 1
        rows += 1
    # Exercise counting sort with repeated combining classes and a leading
    # non-starter run. U+0315 has class 232, and U+0300/U+0301 both have 230.
    unordered = ("\u0315\u0300\u0301" * 64).encode()
    ordered = (("\u0300\u0301" * 64) + ("\u0315" * 64)).encode()
    if normalized(library, unordered, 0) != ordered:
        raise AssertionError("long combining run was not ordered stably")
    print(f"NormalizationTest.txt: {rows:,} rows, {comparisons:,} comparisons passed")


def boundary_rows(name):
    for line, case in cases("auxiliary/" + name):
        data, expected = bytearray(), []
        for token in case.split():
            if token == "÷":
                expected.append(len(data))
            elif token != "×":
                data.extend(utf8(token))
        yield line, bytes(data), expected


def check_boundaries(next_boundary, name):
    rows = 0
    for line, source, expected in boundary_rows(name):
        actual = [0]
        while actual[-1] < len(source):
            boundary = next_boundary(source, len(source), actual[-1])
            if not actual[-1] < boundary <= len(source):
                raise AssertionError(f"{name}:{line}: invalid offset {boundary}")
            actual.append(boundary)
        if actual != expected:
            raise AssertionError(f"{name}:{line}: expected {expected}, got {actual}")
        rows += 1
    print(f"{name}: {rows:,} rows passed")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--clang", default="clang")
    args = parser.parse_args()
    with tempfile.TemporaryDirectory(prefix="tn_unicode_text_") as scratch:
        source = Path(scratch) / "unicode_conformance.c"
        suffix = ".dll" if sys.platform == "win32" else ".dylib" if sys.platform == "darwin" else ".so"
        lib = source.with_suffix(suffix)
        source.write_text(
            "\n".join((NATIVE / name).read_text(encoding="utf-8") for name in (
                "unicode_generated.c", "unicode.c", "text_similarity.c",
                "unicode_text_generated.c", "unicode_text.c"
            )) + BRIDGE,
            encoding="utf-8",
        )
        pic = [] if sys.platform == "win32" else ["-fPIC"]
        subprocess.run(
            [args.clang, *pic, "-std=c11", "-O2", "-shared", "-Wall", "-Wextra", "-Werror",
             str(source), "-o", str(lib)], check=True,
        )
        library = configure(lib)
        try:
            check_similarity(library)
            check_normalization(library)
            check_boundaries(library.next_grapheme, "GraphemeBreakTest.txt")
            check_boundaries(library.next_word, "WordBreakTest.txt")
        finally:
            # Windows will not remove a shared library while it is loaded.
            if sys.platform == "win32":
                import _ctypes
                _ctypes.FreeLibrary(library._handle)


if __name__ == "__main__":
    main()
