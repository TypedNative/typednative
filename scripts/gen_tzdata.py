#!/usr/bin/env python3
"""Generate the zone tables of `std.date` (Phase 58) from the vendored tzdb.

Reads `third_party/tzdb/` (the zic source format and CLDR `windowsZones.xml`) and writes
`crates/runtime-c/src/tzdata_generated.c`. Pure standard-library Python, offline, deterministic.

For each zone the output is the list of UTC offsets in effect after each transition up to
`HORIZON` (2038-01-01T00:00:00Z) and, when the zone's last line follows rules that never end,
those rules ("footer") for instants from `HORIZON` on. Abbreviations are not kept: `std.date`
only needs offsets.

    python scripts/gen_tzdata.py              # write the C file
    python scripts/gen_tzdata.py --check      # compare without rewriting
    python scripts/gen_tzdata.py --self-test  # check fixed instants (offline)
    python scripts/gen_tzdata.py --cross-check-wsl  # compare every zone with zic/zdump in WSL
"""

import os
import re
import subprocess
import sys
import tempfile
import xml.etree.ElementTree as ET

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
TZDB = os.path.join(ROOT, "third_party", "tzdb")
OUT = os.path.join(ROOT, "crates", "runtime-c", "src", "tzdata_generated.c")
FILES = ["africa", "antarctica", "asia", "australasia", "europe", "northamerica",
         "southamerica", "etcetera", "backward"]
HORIZON = 2145916800  # 2038-01-01T00:00:00Z
MONTHS = ["jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec"]
WEEKDAYS = ["sun", "mon", "tue", "wed", "thu", "fri", "sat"]
MAX_YEAR = 9999

# Day-spec kinds shared with the C evaluator.
FIXED, LAST, GE, LE = 0, 1, 2, 3
# Time types shared with the C evaluator.
WALL, STANDARD, UNIVERSAL = 0, 1, 2


def days_from_civil(y, m, d):
    y -= m <= 2
    era = y // 400
    yoe = y - era * 400
    doy = (153 * (m + (-3 if m > 2 else 9)) + 2) // 5 + d - 1
    doe = yoe * 365 + yoe // 4 - yoe // 100 + doy
    return era * 146097 + doe - 719468


def year_of(seconds):
    z = seconds // 86400 + 719468
    era = z // 146097
    doe = z - era * 146097
    yoe = (doe - doe // 1460 + doe // 36524 - doe // 146096) // 365
    y = yoe + era * 400
    doy = doe - (365 * yoe + yoe // 4 - yoe // 100)
    mp = (5 * doy + 2) // 153
    m = mp + 3 if mp < 10 else mp - 9
    return y + (m <= 2)


def parse_time(text):
    """`[-]h[:mm[:ss]][suffix]` -> (seconds, type)."""
    if text == "-":
        return 0, WALL
    kind = WALL
    if text[-1].isalpha():
        suffix = text[-1].lower()
        text = text[:-1]
        if suffix == "s":
            kind = STANDARD
        elif suffix in "ugz":
            kind = UNIVERSAL
        elif suffix in "wd":
            kind = WALL
    sign = 1
    if text.startswith("-"):
        sign = -1
        text = text[1:]
    parts = text.split(":")
    total = 0
    scale = 3600
    for part in parts:
        total += int(float(part) * scale) if part else 0
        scale //= 60
    return sign * total, kind


def parse_month(text):
    return MONTHS.index(text[:3].lower()) + 1


def parse_day(text):
    """-> (kind, weekday, day)."""
    low = text.lower()
    if low.startswith("last"):
        return LAST, WEEKDAYS.index(low[4:7]), 0
    for op, kind in ((">=", GE), ("<=", LE)):
        if op in low:
            wd, day = low.split(op)
            return kind, WEEKDAYS.index(wd[:3]), int(day)
    return FIXED, 0, int(text)


def day_number(year, month, spec):
    kind, wday, day = spec
    if kind == FIXED:
        return days_from_civil(year, month, day)
    if kind == LAST:
        nm = days_from_civil(year + (month == 12), 1 if month == 12 else month + 1, 1)
        last = nm - 1
        return last - ((last + 4 - wday) % 7)
    base = days_from_civil(year, month, day)
    if kind == GE:
        return base + ((wday - (base + 4)) % 7)
    return base - (((base + 4) - wday) % 7)


class Rule:
    def __init__(self, fields):
        _, self.name, frm, to, _, month, day, at, save = fields[:9]
        self.frm = -MAX_YEAR if frm.lower().startswith("mi") else int(frm)
        tl = to.lower()
        if tl.startswith("o"):
            self.to = self.frm
        elif tl.startswith("ma"):
            self.to = MAX_YEAR
        else:
            self.to = int(to)
        self.month = parse_month(month)
        self.day = parse_day(day)
        self.at, self.at_type = parse_time(at)
        self.save, _ = parse_time(save)

    def local_day(self, year):
        return day_number(year, self.month, self.day)

    def instant(self, year, stdoff, save):
        local = self.local_day(year) * 86400 + self.at
        if self.at_type == UNIVERSAL:
            return local
        if self.at_type == STANDARD:
            return local - stdoff
        return local - stdoff - save


class ZoneLine:
    def __init__(self, fields):
        self.stdoff, _ = parse_time(fields[0])
        rules = fields[1]
        self.rules = None
        self.fixed = 0
        if rules == "-":
            pass
        elif re.match(r"^-?\d", rules):
            self.fixed, _ = parse_time(rules)
        else:
            self.rules = rules
        until = fields[3:]
        self.until = None
        if until:
            year = int(until[0])
            month = parse_month(until[1]) if len(until) > 1 else 1
            day = parse_day(until[2]) if len(until) > 2 else (FIXED, 0, 1)
            at, kind = parse_time(until[3]) if len(until) > 3 else (0, WALL)
            self.until = (day_number(year, month, day) * 86400 + at, kind)

    def until_utc(self, save):
        if self.until is None:
            return None
        local, kind = self.until
        if kind == UNIVERSAL:
            return local
        if kind == STANDARD:
            return local - self.stdoff
        return local - self.stdoff - save


def read_sources():
    rules, zones, links = {}, {}, {}
    current = None
    for name in FILES:
        with open(os.path.join(TZDB, name), encoding="utf-8") as f:
            for raw in f:
                line = raw.split("#", 1)[0]
                fields = line.split()
                if not fields:
                    continue
                if fields[0] == "Rule":
                    rules.setdefault(fields[1], []).append(Rule(fields))
                    current = None
                elif fields[0] == "Zone":
                    current = fields[1]
                    zones[current] = [ZoneLine(fields[2:])]
                elif fields[0] == "Link":
                    links[fields[2]] = fields[1]
                    current = None
                elif current is not None:
                    zones[current].append(ZoneLine(fields))
                else:
                    raise ValueError(f"stray line in {name}: {raw!r}")
    return rules, zones, links


def compile_zone(lines, rules):
    """-> (first_offset, [(utc, offset)], footer) where footer is (stdoff, [Rule]) or None."""
    transitions = []
    first_offset = None

    def emit(t, offset):
        nonlocal first_offset
        if t is None:
            first_offset = offset
            return
        if transitions and transitions[-1][0] == t:
            transitions[-1] = (t, offset)
        else:
            transitions.append((t, offset))
        # Drop a transition that does not change the offset.
        if len(transitions) >= 2 and transitions[-1][1] == transitions[-2][1]:
            transitions.pop()
        elif len(transitions) == 1 and transitions[0][1] == first_offset:
            transitions.pop()

    start = None
    footer = None
    prev_stdoff, prev_total = 0, 0
    # Explicit transitions run to `horizon`: 2038, or past the last finite year of the last line's
    # rules (Asia/Gaza has dated rules into the 2080s); the never-ending rules apply from there.
    horizon = HORIZON
    if lines[-1].rules is not None:
        finite = [r.to for r in rules[lines[-1].rules] if r.to != MAX_YEAR]
        if finite and max(finite) >= 2038:
            horizon = days_from_civil(max(finite) + 1, 1, 1) * 86400
    for index, line in enumerate(lines):
        last = index == len(lines) - 1
        if line.rules is None:
            save = line.fixed
            emit(start, line.stdoff + save)
            start = line.until_utc(save)
            prev_stdoff, prev_total = line.stdoff, line.stdoff + save
            continue
        rs = rules[line.rules]
        # Every year of the rule set up to the line end, so the save in effect at the start is known
        # however old the last transition before it is.
        y0 = max(min(r.frm for r in rs), 1800) - 1
        if line.until is not None:
            y1 = year_of(line.until[0]) + 1
        else:
            y1 = max([2038] + [r.to + 1 for r in rs if r.to != MAX_YEAR])
        events = []
        for y in range(max(y0, -MAX_YEAR), y1 + 1):
            for r in rs:
                if r.frm <= y <= r.to:
                    events.append((r.local_day(y) * 86400 + r.at, y, r))
        events.sort(key=lambda e: e[0])
        # The save in effect at the line start: every rule transition at or before the start. Like
        # zic, a transition at the same local wall time as the boundary takes effect at the boundary,
        # so it is also tested with the offsets in effect just before the start.
        save = 0
        i = 0
        while i < len(events) and start is not None:
            _, y, r = events[i]
            here = r.instant(y, line.stdoff, save)
            before = r.instant(y, prev_stdoff, prev_total - prev_stdoff)
            if here <= start or before <= start:
                save = r.save
                i += 1
            else:
                break
        emit(start, line.stdoff + save)
        for _, y, r in events[i:]:
            t = r.instant(y, line.stdoff, save)
            until = line.until_utc(save)
            if until is not None and t >= until:
                break
            if last and t >= horizon:
                break
            save = r.save
            emit(t, line.stdoff + save)
        if last and any(r.to == MAX_YEAR for r in rs):
            footer = (line.stdoff, [r for r in rs if r.to == MAX_YEAR], horizon)
        start = line.until_utc(save)
        prev_stdoff, prev_total = line.stdoff, line.stdoff + save
    return first_offset, transitions, footer


def footer_offset(footer, t):
    """The offset at `t >= HORIZON` from the never-ending rules (mirrors the C evaluator)."""
    stdoff, rs, _ = footer
    year = year_of(t)
    # Steady state: the save of the rule that comes last in a year.
    events = []
    for y in (year - 1, year, year + 1):
        for r in rs:
            events.append((r.local_day(y) * 86400 + r.at, y, r))
    events.sort(key=lambda e: e[0])
    save = events[-1][2].save
    current = save
    for _, y, r in events:
        if r.instant(y, stdoff, save) <= t:
            current = r.save
        save = r.save
    return stdoff + current


def offset_at(zone, t):
    first, transitions, footer = zone
    if footer is not None and t >= footer[2]:
        return footer_offset(footer, t)
    offset = first
    lo, hi = 0, len(transitions)
    while lo < hi:
        mid = (lo + hi) // 2
        if transitions[mid][0] <= t:
            lo = mid + 1
        else:
            hi = mid
    if lo > 0:
        offset = transitions[lo - 1][1]
    return offset


def windows_map():
    tree = ET.parse(os.path.join(TZDB, "windowsZones.xml"))
    out = {}
    for node in tree.iter("mapZone"):
        if node.get("territory") == "001":
            out[node.get("other")] = node.get("type").split()[0]
    return sorted(out.items())


def compile_all():
    rules, zones, links = read_sources()
    compiled = {name: compile_zone(lines, rules) for name, lines in zones.items()}
    return compiled, links


def c_string(s):
    return '"' + s.replace("\\", "\\\\").replace('"', '\\"') + '"'


def generate(check=False):
    compiled, links = compile_all()
    with open(os.path.join(TZDB, "version"), encoding="utf-8") as f:
        version = f.read().strip()
    zone_names = sorted(compiled)
    zone_index = {n: i for i, n in enumerate(zone_names)}
    all_names = sorted(set(zone_names) | set(links))

    def resolve(name):
        seen = set()
        while name in links and name not in compiled:
            if name in seen:
                raise ValueError(f"link cycle at {name}")
            seen.add(name)
            name = links[name]
        return zone_index[name]

    times, offsets, rule_rows, zone_rows, footer_from = [], [], [], [], []
    for name in zone_names:
        first, transitions, footer = compiled[name]
        start = len(times)
        for t, o in transitions:
            times.append(t)
            offsets.append(o)
        rule_start = len(rule_rows)
        stdoff = 0
        footer_from.append(footer[2] if footer is not None else HORIZON)
        if footer is not None:
            stdoff = footer[0]
            for r in footer[1]:
                kind, wday, day = r.day
                rule_rows.append((r.month, kind, wday, day, r.at, r.at_type, r.save))
        zone_rows.append((first, start, len(transitions), stdoff, rule_start,
                          len(rule_rows) - rule_start))
    lines = [
        "/* Generated by scripts/gen_tzdata.py from the vendored tzdb " + version + ". Do not edit. */",
        "#include <stdint.h>",
        "",
        f"const char tn_tzdata_version[] = {c_string(version)};",
        "",
        "/* Transition instants (UTC seconds) and the offset in effect from each. */",
        "const int64_t tn_tzdata_times[] = {",
    ]
    for i in range(0, len(times), 8):
        lines.append("    " + ", ".join(f"{t}LL" for t in times[i:i + 8]) + ",")
    lines.append("    0LL };")
    lines.append("const int32_t tn_tzdata_offsets[] = {")
    for i in range(0, len(offsets), 12):
        lines.append("    " + ", ".join(str(o) for o in offsets[i:i + 12]) + ",")
    lines.append("    0 };")
    lines.append("/* Never-ending rules: month, day kind (0 fixed, 1 last, 2 >=, 3 <=), weekday,")
    lines.append("   day, at (seconds), at type (0 wall, 1 standard, 2 universal), save. */")
    lines.append("const int32_t tn_tzdata_rules[][7] = {")
    for row in rule_rows:
        lines.append("    {" + ", ".join(str(v) for v in row) + "},")
    lines.append("    {0, 0, 0, 0, 0, 0, 0} };")
    lines.append("/* Zones: first offset, first transition, transition count, footer stdoff,")
    lines.append("   first rule, rule count. */")
    lines.append("const int32_t tn_tzdata_zones[][6] = {")
    for row in zone_rows:
        lines.append("    {" + ", ".join(str(v) for v in row) + "},")
    lines.append("};")
    lines.append(f"const int32_t tn_tzdata_zone_count = {len(zone_rows)};")
    lines.append("/* Per zone: the instant from which the never-ending rules apply. */")
    lines.append("const int64_t tn_tzdata_footer_from[] = {")
    for i in range(0, len(footer_from), 8):
        lines.append("    " + ", ".join(f"{t}LL" for t in footer_from[i:i + 8]) + ",")
    lines.append("};")
    lines.append("/* Canonical names, indexed like the zones. */")
    lines.append("const char* const tn_tzdata_zone_names[] = {")
    for name in zone_names:
        lines.append(f"    {c_string(name)},")
    lines.append("};")
    lines.append("/* Every name (zones and links), sorted bytewise, with its zone. */")
    lines.append("const char* const tn_tzdata_lookup_names[] = {")
    for name in all_names:
        lines.append(f"    {c_string(name)},")
    lines.append("};")
    lines.append("const int32_t tn_tzdata_lookup_zones[] = {")
    for i in range(0, len(all_names), 16):
        lines.append("    " + ", ".join(str(resolve(n)) for n in all_names[i:i + 16]) + ",")
    lines.append("};")
    lines.append(f"const int32_t tn_tzdata_lookup_count = {len(all_names)};")
    wmap = [(w, resolve(i)) for w, i in windows_map() if i in compiled or i in links]
    lines.append("/* CLDR windowsZones (territory 001): Windows name -> zone. */")
    lines.append("const char* const tn_tzdata_windows_names[] = {")
    for w, _ in wmap:
        lines.append(f"    {c_string(w)},")
    lines.append("};")
    lines.append("const int32_t tn_tzdata_windows_zones[] = {")
    for i in range(0, len(wmap), 16):
        lines.append("    " + ", ".join(str(z) for _, z in wmap[i:i + 16]) + ",")
    lines.append("};")
    lines.append(f"const int32_t tn_tzdata_windows_count = {len(wmap)};")
    rendered = "\n".join(lines) + "\n"
    if check:
        with open(OUT, encoding="utf-8") as f:
            if f.read() != rendered:
                raise SystemExit("Regenerate tzdata_generated.c with scripts/gen_tzdata.py")
    else:
        with open(OUT, "w", encoding="utf-8", newline="\n") as f:
            f.write(rendered)
    print(f"tzdb {version}: {len(zone_rows)} zones, {len(all_names)} names, "
          f"{len(times)} transitions, {len(rule_rows)} footer rules, {len(wmap)} Windows names")


def utc(y, mo, d, h=0, mi=0, s=0):
    return days_from_civil(y, mo, d) * 86400 + h * 3600 + mi * 60 + s


def self_test():
    compiled, links = compile_all()

    def zone(name):
        while name not in compiled:
            name = links[name]
        return compiled[name]

    cases = [
        # (zone, utc instant, expected offset)
        ("America/New_York", utc(2026, 3, 8, 6, 59, 59), -18000),
        ("America/New_York", utc(2026, 3, 8, 7, 0, 0), -14400),
        ("America/New_York", utc(2026, 11, 1, 5, 59, 59), -14400),
        ("America/New_York", utc(2026, 11, 1, 6, 0, 0), -18000),
        ("America/New_York", utc(2045, 7, 1), -14400),
        ("America/New_York", utc(2045, 1, 1), -18000),
        ("America/Sao_Paulo", utc(2018, 11, 4, 2, 59, 59), -10800),
        ("America/Sao_Paulo", utc(2018, 11, 4, 3, 0, 0), -7200),
        ("America/Sao_Paulo", utc(2019, 1, 1, 12), -7200),
        ("America/Sao_Paulo", utc(2026, 1, 1, 12), -10800),
        ("Australia/Lord_Howe", utc(2026, 1, 1), 39600),
        ("Australia/Lord_Howe", utc(2026, 7, 1), 37800),
        ("Europe/London", utc(2026, 7, 1), 3600),
        ("Europe/London", utc(2026, 1, 1), 0),
        ("Europe/Dublin", utc(2026, 1, 1), 0),
        ("Europe/Dublin", utc(2026, 7, 1), 3600),
        ("UTC", utc(2026, 7, 1), 0),
        ("Asia/Tokyo", utc(1950, 1, 1), 32400),
        ("Asia/Kolkata", utc(2026, 1, 1), 19800),
    ]
    failures = 0
    for name, t, expected in cases:
        got = offset_at(zone(name), t)
        if got != expected:
            failures += 1
            print(f"FAIL {name} {t}: {got} != {expected}")
    print(f"self-test: {len(cases) - failures}/{len(cases)} passed")
    return failures == 0


def cross_check_wsl(first_year=1850, last_year=2060):
    """Compare every canonical zone with zic + zdump from the WSL distro `tn-linux`."""
    compiled, _ = compile_all()
    with tempfile.TemporaryDirectory() as tmp:
        for name in FILES:
            with open(os.path.join(TZDB, name), "rb") as src:
                data = src.read()
            with open(os.path.join(tmp, name), "wb") as dst:
                dst.write(data)
        drive, rest = os.path.splitdrive(tmp)
        wsl_tmp = "/mnt/" + drive[0].lower() + rest.replace("\\", "/")
        script = (f"set -e; d=$(mktemp -d); cd '{wsl_tmp}'; zic -d \"$d\" {' '.join(FILES)}; "
                  f"cd \"$d\"; for z in {' '.join(sorted(compiled))}; do "
                  f"echo \"@@ $z\"; TZDIR=\"$d\" zdump -v -c {first_year},{last_year} \"$z\" | grep -v NULL || true; done; rm -rf \"$d\"")
        result = subprocess.run(["wsl", "-d", "tn-linux", "-e", "sh", "-c", script],
                                capture_output=True, text=True)
    if result.returncode != 0:
        print(result.stderr)
        return False
    mismatches = 0
    checked = 0
    zone = None
    zone_name = None
    bad_zones = {}
    pattern = re.compile(r"^\S+\s+\w+ (\w+)\s+(\d+) (\d+):(\d+):(\d+) (-?\d+) UT = .* gmtoff=(-?\d+)")
    for line in result.stdout.splitlines():
        if line.startswith("@@ "):
            zone_name = line[3:].strip()
            zone = compiled[zone_name]
            continue
        m = pattern.match(line)
        if not m:
            continue
        month, day, h, mi, s, year, gmtoff = m.groups()
        t = utc(int(year), parse_month(month), int(day), int(h), int(mi), int(s))
        checked += 1
        got = offset_at(zone, t)
        if got != int(gmtoff):
            mismatches += 1
            bad_zones[zone_name] = bad_zones.get(zone_name, 0) + 1
            if mismatches <= 20:
                print(f"MISMATCH {line}: generated {got}")
    for name in sorted(bad_zones):
        print(f"  {name}: {bad_zones[name]}")
    print(f"cross-check: {checked} zdump instants, {mismatches} mismatches")
    return mismatches == 0 and checked > 0


if __name__ == "__main__":
    if "--self-test" in sys.argv:
        sys.exit(0 if self_test() else 1)
    if "--cross-check-wsl" in sys.argv:
        sys.exit(0 if cross_check_wsl() else 1)
    generate(check="--check" in sys.argv)
