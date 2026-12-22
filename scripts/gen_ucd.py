#!/usr/bin/env python3
"""Generate the character-property tables of `std.text` (Phase 59) from the vendored UCD.

Reads `third_party/ucd/` and writes `crates/runtime-c/src/unicode_generated.c`. Pure standard-library
Python, offline, deterministic.

    python scripts/gen_ucd.py              # write the C file
    python scripts/gen_ucd.py --self-test  # check fixed code points
    python scripts/gen_ucd.py --cross-check  # compare with Python's unicodedata
"""

import os
import sys
import unicodedata

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
UCD = os.path.join(ROOT, "third_party", "ucd")
OUT = os.path.join(ROOT, "crates", "runtime-c", "src", "unicode_generated.c")

# The `GeneralCategory` order of Phase 59 section 2.4 item 1; the C tables store these indices.
CATEGORIES = ["Lu", "Ll", "Lt", "Lm", "Lo", "Mn", "Mc", "Me", "Nd", "Nl", "No", "Pc", "Pd", "Ps", "Pe",
              "Pi", "Pf", "Po", "Sm", "Sc", "Sk", "So", "Zs", "Zl", "Zp", "Cc", "Cf", "Cs", "Co", "Cn"]
PROPERTIES = ["alphabetic", "white_space", "uppercase", "lowercase"]
MAPS = ["upper", "lower", "title", "fold"]

# Differences against Python's unicodedata that a UCD change explains: (code point, property) -> reason.
KNOWN_CHANGES = {
    (0x019B, "upper"): "16.0 adds U+A7DC LATIN CAPITAL LETTER LAMBDA WITH STROKE as its capital",
    (0x0264, "upper"): "16.0 adds U+A7CB LATIN CAPITAL LETTER RAMS HORN as its capital",
    (0x0277, "upper"): "18.0 adds U+A7DD LATIN CAPITAL LETTER CLOSED OMEGA as its capital",
    (0x027C, "upper"): "18.0 adds U+A7E2 LATIN CAPITAL LETTER R WITH LONG LEG as its capital",
    (0xA7D3, "upper"): "17.0 adds U+A7D2 LATIN CAPITAL LETTER DOUBLE THORN as its capital",
    (0xA7D5, "upper"): "17.0 adds U+A7D4 LATIN CAPITAL LETTER DOUBLE WYNN as its capital",
    (0xAB4B, "upper"): "18.0 adds U+AB6C LATIN CAPITAL LETTER SCRIPT R as its capital",
    (0xAB4C, "upper"): "18.0 adds U+AB6D LATIN CAPITAL LETTER SCRIPT R WITH RING as its capital",
    (0x0295, "gc"): "UnicodeData 18.0.0 lists LATIN LETTER PHARYNGEAL VOICED FRICATIVE as Lo (15.1: Ll)",
    (0x1171E, "gc"): "UnicodeData 18.0.0 lists AHOM CONSONANT SIGN MEDIAL RA as Mc (15.1: Mn)",
}


def lines(name):
    with open(os.path.join(UCD, name), encoding="utf-8") as f:
        for raw in f:
            text = raw.split("#", 1)[0].strip()
            if text:
                yield [field.strip() for field in text.split(";")]


def code_range(text):
    if ".." in text:
        lo, hi = text.split("..")
        return int(lo, 16), int(hi, 16)
    return int(text, 16), int(text, 16)


def merge(points):
    """Sorted (first, last, value) ranges from a {code point: value} map, adjacent equal values joined."""
    out = []
    for cp in sorted(points):
        v = points[cp]
        if out and out[-1][1] == cp - 1 and out[-1][2] == v:
            out[-1][1] = cp
        else:
            out.append([cp, cp, v])
    return out


def load():
    data = {}
    gc = {}
    for fields in lines("extracted/DerivedGeneralCategory.txt"):
        lo, hi = code_range(fields[0])
        if fields[1] != "Cn":
            for cp in range(lo, hi + 1):
                gc[cp] = CATEGORIES.index(fields[1])
    data["gc"] = merge(gc)

    props = {p: {} for p in PROPERTIES}
    names = {"Alphabetic": "alphabetic", "Uppercase": "uppercase", "Lowercase": "lowercase",
             "White_Space": "white_space"}
    for source in ("DerivedCoreProperties.txt", "PropList.txt"):
        for fields in lines(source):
            if fields[1] in names:
                lo, hi = code_range(fields[0])
                for cp in range(lo, hi + 1):
                    props[names[fields[1]]][cp] = 1
    data["props"] = {p: merge(props[p]) for p in PROPERTIES}

    maps = {m: {} for m in MAPS}
    digits = {}
    for fields in lines("UnicodeData.txt"):
        cp = int(fields[0], 16)
        if fields[6]:
            digits[cp] = int(fields[6])
        upper, lower, title = fields[12], fields[13], fields[14]
        if upper:
            maps["upper"][cp] = int(upper, 16)
        if lower:
            maps["lower"][cp] = int(lower, 16)
        if title or upper:
            maps["title"][cp] = int(title or upper, 16)
    for fields in lines("CaseFolding.txt"):
        if fields[1] in ("C", "S"):
            maps["fold"][int(fields[0], 16)] = int(fields[2], 16)
    for m in MAPS:
        maps[m] = {cp: to for cp, to in maps[m].items() if cp != to}
    data["maps"] = maps

    zeros = sorted(cp for cp, v in digits.items() if v == 0)
    for z in zeros:
        assert all(digits.get(z + k) == k for k in range(10)), "decimal run at %04X" % z
    assert len(zeros) * 10 == len(digits), "a decimal digit outside a run of ten"
    data["digit_zeros"] = zeros
    data["version"] = open(os.path.join(UCD, "VERSION"), encoding="utf-8").read().strip()
    return data


def find(ranges, cp):
    lo, hi = 0, len(ranges)
    while lo < hi:
        mid = (lo + hi) // 2
        if ranges[mid][1] < cp:
            lo = mid + 1
        else:
            hi = mid
    if lo < len(ranges) and ranges[lo][0] <= cp <= ranges[lo][1]:
        return ranges[lo][2]
    return None


def category(data, cp):
    v = find(data["gc"], cp)
    return CATEGORIES[v] if v is not None else "Cn"


def has(data, prop, cp):
    return find(data["props"][prop], cp) is not None


def digit(data, cp):
    for z in data["digit_zeros"]:
        if z <= cp < z + 10:
            return cp - z
    return None


def mapped(data, m, cp):
    return data["maps"][m].get(cp, cp)


def self_test(data):
    checks = [
        (category(data, 0x41), "Lu"), (category(data, 0x378), "Cn"), (category(data, 0xE000), "Co"),
        (category(data, 0x10FFFF), "Cn"), (category(data, 0x1C5), "Lt"), (category(data, 0x20AC), "Sc"),
        (has(data, "alphabetic", 0xAA), True), (has(data, "white_space", 0x3000), True),
        (has(data, "alphabetic", 0x378), False), (has(data, "uppercase", 0x41), True),
        (has(data, "lowercase", 0x61), True),
        (digit(data, 0x966), 0), (digit(data, 0xFF19), 9), (digit(data, 0x41), None),
        (mapped(data, "upper", 0xDF), 0xDF), (mapped(data, "title", 0x1C6), 0x1C5),
        (mapped(data, "upper", 0x1C6), 0x1C4), (mapped(data, "fold", 0x212A), 0x6B),
        (mapped(data, "lower", 0x130), 0x69), (mapped(data, "upper", 0x61), 0x41),
        # Blocks newer than Python's database (15.1), values read from UnicodeData.txt / CaseFolding.txt.
        (category(data, 0x897), "Mn"), (category(data, 0x1C89), "Lu"), (mapped(data, "lower", 0x1C89), 0x1C8A),
        (mapped(data, "upper", 0x1C8A), 0x1C89), (mapped(data, "lower", 0xA7CB), 0x264),
        (category(data, 0x105C0), "Lo"), (digit(data, 0x10D40), 0), (mapped(data, "lower", 0x10D50), 0x10D70),
        (category(data, 0x88F), "Lo"), (category(data, 0xC5C), "Lo"), (mapped(data, "fold", 0xA7CE), 0xA7CF),
        (category(data, 0x558), "Lm"), (category(data, 0x208F), "Lm"), (category(data, 0x20C2), "Sc"),
        (category(data, 0x2E60), "Po"), (mapped(data, "fold", 0xA7DD), 0x277), (category(data, 0xB53), "Mn"),
        (data["version"], "18.0.0"),
    ]
    failed = [(i, got, want) for i, (got, want) in enumerate(checks) if got != want]
    for i, got, want in failed:
        print("self-test %d: got %r, want %r" % (i, got, want))
    print("self-test: %d/%d" % (len(checks) - len(failed), len(checks)))
    return not failed


def ages():
    out = {}
    for fields in lines("DerivedAge.txt"):
        lo, hi = code_range(fields[0])
        age = tuple(int(x) for x in fields[1].split("."))
        for cp in range(lo, hi + 1):
            out[cp] = age
    return out


def cross_check(data):
    limit = tuple(int(x) for x in unicodedata.unidata_version.split(".")[:2])
    age = ages()
    diffs = []
    compared = 0
    for cp in range(0x110000):
        if 0xD800 <= cp <= 0xDFFF or age.get(cp, (99, 0)) > limit:
            continue
        compared += 1
        ch = chr(cp)
        found = [("gc", unicodedata.category(ch), category(data, cp)),
                 ("digit", unicodedata.decimal(ch, None), digit(data, cp))]
        for m, fn in (("upper", str.upper), ("lower", str.lower), ("fold", str.casefold)):
            full = fn(ch)
            if len(full) == 1:
                found.append((m, ord(full), mapped(data, m, cp)))
        for prop, want, got in found:
            if want != got and (cp, prop) not in KNOWN_CHANGES:
                diffs.append("%04X %s python=%r ucd=%r" % (cp, prop, want, got))
    print("cross-check against unicodedata %s: %d code points, %d unexplained differences, %d allowlisted"
          % (unicodedata.unidata_version, compared, len(diffs), len(KNOWN_CHANGES)))
    for d in diffs[:50]:
        print("  " + d)
    return not diffs


def c_array(ctype, name, values):
    rows = ["static const %s %s[] = {" % (ctype, name)]
    for i in range(0, len(values), 12):
        rows.append("    " + ", ".join(str(v) for v in values[i:i + 12]) + ",")
    if not values:
        rows.append("    0,")
    rows.append("};")
    return rows


def write(data):
    out = ["/* Generated by scripts/gen_ucd.py from the vendored UCD %s. Do not edit. */" % data["version"],
           "#include <stdint.h>", "",
           "/* The link test's marker: the bytes are present only when the tables are linked. */",
           'static const char tn_ucd_version[] = "Unicode %s tables";' % data["version"], ""]
    gc = data["gc"]
    out += c_array("uint32_t", "tn_ucd_gc_first", [r[0] for r in gc])
    out += c_array("uint32_t", "tn_ucd_gc_last", [r[1] for r in gc])
    out += c_array("uint8_t", "tn_ucd_gc_value", [r[2] for r in gc])
    out.append("static const int64_t tn_ucd_gc_count = %d;" % len(gc))
    out.append("")
    for p in PROPERTIES:
        r = data["props"][p]
        out += c_array("uint32_t", "tn_ucd_%s_first" % p, [x[0] for x in r])
        out += c_array("uint32_t", "tn_ucd_%s_last" % p, [x[1] for x in r])
        out.append("static const int64_t tn_ucd_%s_count = %d;" % (p, len(r)))
        out.append("")
    out += c_array("uint32_t", "tn_ucd_digit_first", data["digit_zeros"])
    out.append("static const int64_t tn_ucd_digit_count = %d;" % len(data["digit_zeros"]))
    out.append("")
    for m in MAPS:
        pairs = sorted(data["maps"][m].items())
        out += c_array("uint32_t", "tn_ucd_%s_from" % m, [a for a, _ in pairs])
        out += c_array("uint32_t", "tn_ucd_%s_to" % m, [b for _, b in pairs])
        out.append("static const int64_t tn_ucd_%s_count = %d;" % (m, len(pairs)))
        out.append("")
    with open(OUT, "w", encoding="utf-8", newline="\n") as f:
        f.write("\n".join(out))
    print("wrote %s (%d bytes)" % (os.path.relpath(OUT, ROOT), os.path.getsize(OUT)))


def main():
    data = load()
    if "--self-test" in sys.argv:
        return 0 if self_test(data) else 1
    if "--cross-check" in sys.argv:
        return 0 if cross_check(data) else 1
    write(data)
    return 0


if __name__ == "__main__":
    sys.exit(main())
