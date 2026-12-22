#!/usr/bin/env python3
"""Generate Unicode property sets and aliases for std.regex."""

import argparse
from collections import defaultdict
from pathlib import Path

from gen_ucd import UCD, code_range, lines

OUT = Path(__file__).resolve().parents[1] / "crates/runtime-c/src/regex_unicode_generated.c"
NAME_OUT = OUT.with_name("regex_names_generated.c")
MAX = 0x10FFFF


def key(name):
    return "".join(ch.lower() for ch in name if ch not in " _-\t\r\n")


def merge_ranges(ranges):
    result = []
    for start, end in sorted(ranges):
        if result and start <= result[-1][1] + 1:
            result[-1] = (result[-1][0], max(end, result[-1][1]))
        else:
            result.append((start, end))
    return tuple(result)


def complement(ranges):
    start = 0
    for lo, hi in merge_ranges(ranges):
        if start < lo:
            yield start, lo - 1
        start = hi + 1
    if start <= MAX:
        yield start, MAX


def without(ranges, blocked):
    index = 0
    for lo, hi in merge_ranges(ranges):
        while index < len(blocked) and blocked[index][1] < lo:
            index += 1
        start = lo
        while index < len(blocked) and blocked[index][0] <= hi:
            first, last = blocked[index]
            if start < first:
                yield start, first - 1
            start = max(start, last + 1)
            if last > hi:
                break
            index += 1
        if start <= hi:
            yield start, hi


def load():
    names = {}
    properties = {}

    def add(namespace, canonical, aliases, ranges):
        identifier = (namespace, canonical)
        properties[identifier] = merge_ranges(ranges)
        for alias in aliases:
            names[namespace, key(alias)] = identifier

    values = defaultdict(dict)
    for namespace, short, *aliases in lines("PropertyValueAliases.txt"):
        values[namespace][short] = (short, *aliases)

    categories = defaultdict(list)
    for field, value, *_ in lines("extracted/DerivedGeneralCategory.txt"):
        categories[value].append(code_range(field))
    categories["Cn"] = list(complement(
        row for name, ranges in categories.items() if name != "Cn" for row in ranges
    ))
    for short, aliases in values["gc"].items():
        if len(short) == 1:
            ranges = [r for k, v in categories.items() if k.startswith(short) for r in v]
        elif short == "LC":
            ranges = categories["Lu"] + categories["Ll"] + categories["Lt"]
        else:
            ranges = categories[short]
        add("gc", short, aliases, ranges)

    script_ids = {key(alias): short for short, aliases in values["sc"].items() for alias in aliases}
    scripts = defaultdict(list)
    for field, name, *_ in lines("Scripts.txt"):
        scripts[script_ids[key(name)]].append(code_range(field))
    scripts["Zzzz"] = list(complement(r for ranges in scripts.values() for r in ranges))
    scx = defaultdict(list)
    overridden = []
    for field, members, *_ in lines("ScriptExtensions.txt"):
        region = code_range(field)
        overridden.append(region)
        for short in members.split():
            scx[short].append(region)
    overridden = merge_ranges(overridden)
    for short, aliases in values["sc"].items():
        add("sc", short, aliases, scripts[short])
        add("scx", short, aliases, [*without(scripts[short], overridden), *scx[short]])

    blocks = {key(name): code_range(field) for field, name, *_ in lines("Blocks.txt")}
    block_ranges = list(blocks.values())
    for short, aliases in values["blk"].items():
        block = next((blocks[key(name)] for name in aliases if key(name) in blocks), None)
        if short == "NB":
            add("blk", short, aliases, complement(block_ranges))
        elif block is not None:
            add("blk", short, aliases, [block])
        else:
            raise ValueError(f"missing block {short}")

    age_ranges = defaultdict(list)
    for field, age, *_ in lines("DerivedAge.txt"):
        age_ranges[age].append(code_range(field))
    cumulative = []
    for age in sorted(age_ranges, key=lambda v: tuple(map(int, v.split(".")))):
        cumulative.extend(age_ranges[age])
        add("age", age, values["age"][age], cumulative)
    add("age", "NA", values["age"]["NA"], complement(cumulative))

    binary = defaultdict(list)
    for file in ("DerivedCoreProperties.txt", "PropList.txt", "emoji/emoji-data.txt",
                 "DerivedNormalizationProps.txt"):
        for row in lines(file):
            if len(row) == 2 or (len(row) == 3 and not row[2]):
                field, name = row[:2]
                binary[key(name)].append(code_range(field))
    for short, long, *other in lines("PropertyAliases.txt"):
        if key(long) in binary:
            add("binary", long, (short, long, *other), binary[key(long)])
    add("binary", "Any", ["Any"], [(0, MAX)])
    add("binary", "ASCII", ["ASCII"], [(0, 127)])
    add("binary", "Assigned", ["Assigned"], complement(categories["Cn"]))
    add("binary", "Word", ["Word"], [
        *properties["binary", "Alphabetic"], *properties["binary", "Join_Control"],
        *properties["gc", "M"], *properties["gc", "Nd"], *properties["gc", "Pc"],
    ])
    return names, properties



def case_folding():
    mappings = {}
    for scalar, status, target, *_ in lines("CaseFolding.txt"):
        if status in ("C", "S"):
            mappings[int(scalar, 16)] = int(target, 16)
    groups = defaultdict(list)
    for source, target in mappings.items():
        assert target not in mappings
        groups[target].append(source)
    members, index = [], []
    for canonical, equivalents in sorted(groups.items()):
        start = len(members)
        members.extend((canonical, *sorted(equivalents)))
        length = len(members) - start
        index.extend((scalar, start, length) for scalar in members[start:])
    output = ["static const uint32_t rx_fold_members[] = {"]
    for start in range(0, len(members), 12):
        output.append("    " + " ".join(f"0x{cp:X}," for cp in members[start:start + 12]))
    output += ["};", "typedef struct { uint32_t scalar, start, length; } rx_fold_entry;",
               "static const rx_fold_entry rx_fold_index[] = {"]
    ordered = sorted(index)
    for start in range(0, len(ordered), 6):
        output.append("    " + " ".join(f"{{0x{cp:X},{at},{n}}}," for cp, at, n in ordered[start:start + 6]))
    return output + ["};"]

def generate():
    version = (Path(UCD) / "VERSION").read_text().strip()
    names, properties = load()
    sets = sorted(set(properties.values()))
    ids = {ranges: i for i, ranges in enumerate(sets)}
    ranges = []
    slices = []
    for entries in sets:
        begin = len(ranges)
        ranges.extend(entries)
        slices.append((begin, len(ranges)))

    word = ids[properties["binary", "Word"]]
    output = [f"/* Generated by scripts/gen_regex_unicode.py from UCD {version}. */",
              "#include <stdint.h>",
              f"enum {{ RX_UNICODE_WORD = {word * 2} }};",
              "typedef struct { uint32_t first, last; } rx_unicode_range;",
              "static const rx_unicode_range rx_unicode_ranges[] = {"]
    for begin in range(0, len(ranges), 6):
        output.append("    " + " ".join(f"{{0x{a:X},0x{b:X}}}," for a,b in ranges[begin:begin + 6]))
    output += ["};", "static const rx_unicode_range rx_unicode_sets[] = {"]
    for begin in range(0, len(slices), 9):
        output.append("    " + " ".join(f"{{{a},{b}}}," for a,b in slices[begin:begin + 9]))
    output += ["};", "typedef struct { const char *name; uint32_t set; } rx_unicode_alias;",
               "static const rx_unicode_alias rx_unicode_aliases[] = {"]
    tags = {"binary": "b", "gc": "g", "sc": "s", "scx": "x", "blk": "k", "age": "a"}
    for namespace, alias in sorted(names, key=lambda entry: tags[entry[0]] + entry[1]):
        index = ids[properties[names[namespace, alias]]]
        output.append(f'    {{"{tags[namespace]}{alias}", {index}}},')
    return "\n".join(output + ["};", ""] + case_folding() + [""])



def generate_names():
    names = {}
    ranges = []
    for field, name in lines("extracted/DerivedName.txt"):
        first, last = code_range(field)
        if name.endswith("*"):
            ranges.append((name[:-1], first, last))
        else:
            assert first == last
            names[name] = first
    for field, alias, *_ in lines("NameAliases.txt"):
        point = int(field, 16)
        assert alias not in names or names[alias] == point
        names[alias] = point

    out = ["/* Generated by scripts/gen_regex_unicode.py from the vendored UCD. */",
           "#include <stdint.h>"]
    pages, index = [[]], []
    used = 0
    for name, code in sorted(names.items()):
        assert name.isascii() and '"' not in name and '\\' not in name
        if used + len(name) + 1 > 4095:
            pages.append([])
            used = 0
        index.append((len(pages) - 1, used, code))
        pages[-1].append(name)
        used += len(name) + 1
    for i, page in enumerate(pages):
        out.append(f"static const char rx_name_page_{i}[] =")
        for offset in range(0, len(page), 5):
            quoted = " ".join(f'"{name}\\0"' for name in page[offset:offset + 5])
            out.append("    " + quoted)
        out.append(";")
    out.append("static const char *const rx_name_pages[] = {")
    for i in range(0, len(pages), 8):
        out.append("    " + " ".join(f"rx_name_page_{j}," for j in range(i, min(i + 8, len(pages)))))
    out += ["};", "typedef struct { uint16_t page, offset; uint32_t scalar; } rx_name_entry;",
            "static const rx_name_entry rx_names[] = {"]
    for start in range(0, len(index), 8):
        out.append("    " + " ".join(f"{{{page},{at},0x{cp:X}}}," for page, at, cp in index[start:start + 8]))
    out += ["};", "typedef struct { const char *prefix; uint32_t first, last; } rx_name_range;",
            "static const rx_name_range rx_name_ranges[] = {"]
    for name, first, last in ranges:
        out.append(f'    {{"{name}",0x{first:X},0x{last:X}}},')
    return "\n".join(out + ["};", ""])

def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--check", action="store_true")
    args = parser.parse_args()
    for path, source in ((OUT, generate()), (NAME_OUT, generate_names())):
        if args.check:
            if path.read_text(encoding="utf-8") != source:
                raise SystemExit(f"Regenerate {path.name} with {Path(__file__).name}")
        else:
            path.write_text(source, encoding="utf-8", newline="\n")


if __name__ == "__main__":
    main()
