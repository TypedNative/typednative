#!/usr/bin/env python3
"""Check status consistency across TypedNative tracking docs.

Single source of truth: each phase doc's `**Implementation status:**` banner.
Views checked against it:
  - docs/plans/README.md phase index (Status column) + S-track table
  - docs/IMPLEMENTATION_PLAN.md roadmap table (Status column) + S1 row

Usage (from repo root):
    python scripts/check_status.py [--self-test]

Exit 0 when every tracked status matches (after class normalization),
exit 1 with a mismatch list otherwise.
"""

import re
import sys
from pathlib import Path

REPO = Path(__file__).resolve().parent.parent
PHASES = REPO / "docs" / "plans"
README = PHASES / "README.md"
PLAN = REPO / "docs" / "IMPLEMENTATION_PLAN.md"

# Normalized classes.
DONE, DONE_DEF, PARTIAL, NOT_STARTED, DEFERRED, UNKNOWN = (
    "Done", "DoneWithDeferrals", "Partial", "NotStarted", "Deferred", "Unknown",
)


def normalize(cell: str) -> str:
    """Map a free-text status cell to a normalized class."""
    s = cell.strip().strip("`").replace("*", "").lower()
    if not s:
        return UNKNOWN
    if s.startswith("done"):
        return DONE_DEF if "deferr" in s or "gap" in s else DONE
    # The class word first: a status cell may carry a note that mentions another
    # class ("Not started (the feature Plan is partially ready)") and the note must
    # not reclassify the row.
    if s.startswith("not started"):
        return NOT_STARTED
    if s.startswith("deferr"):
        return DEFERRED
    if "partial" in s:
        return PARTIAL
    if "not started" in s:
        return NOT_STARTED
    if "deferr" in s:
        return DEFERRED
    return UNKNOWN


def banner_status(text: str) -> str:
    """Extract the normalized class from a phase doc's status banner."""
    m = re.search(r"\*\*Implementation status:\*\*\s*(.+)", text)
    if not m:
        return UNKNOWN
    line = m.group(1).strip().strip(">").strip()
    line = line.strip("*").strip()
    return normalize(line)


def split_row(line: str):
    """Split a markdown table row into stripped cells."""
    return [c.strip() for c in line.strip().strip("|").split("|")]


def canon_key(raw: str) -> str:
    """Canonicalize a phase number: '00' -> '0', '30.5' stays '30.5'."""
    raw = raw.strip()
    if "." in raw:
        return str(float(raw))
    return str(int(raw))


def parse_index_table(text: str):
    """Return {phase_key: (status_cell, line_no)} for the phase index table."""
    out = {}
    for i, line in enumerate(text.splitlines(), 1):
        if not line.startswith("| `phase-"):
            continue
        cells = split_row(line)
        if len(cells) < 4:
            continue
        m = re.match(r"`phase-(\d+(?:\.5)?)-[^`]*\.md`", cells[0])
        if not m:
            continue
        out[canon_key(m.group(1))] = (cells[3], i)
    return out


def parse_strack_table(text: str):
    """Return {track: (status_cell, line_no)} for README's Self-Hosting table."""
    out = {}
    in_table = False
    for i, line in enumerate(text.splitlines(), 1):
        if line.startswith("| Track |"):
            in_table = True
            continue
        if not in_table:
            continue
        if not line.startswith("|"):
            break
        cells = split_row(line)
        if len(cells) < 4 or cells[0] in ("Track", "---", ""):
            continue
        if re.fullmatch(r"S\d+", cells[0]):
            out[cells[0]] = (cells[3], i)
    return out


def parse_roadmap_table(text: str):
    """Return ({phase_key: (status_cell, line_no)}, {track: (status, line_no)})."""
    phases, tracks = {}, {}
    for i, line in enumerate(text.splitlines(), 1):
        if not line.startswith("|"):
            continue
        cells = split_row(line)
        if len(cells) < 4:
            continue
        # S-track table (4 columns: Track | Name | Depends | Status).
        if re.fullmatch(r"S\d+", cells[0]):
            tracks[cells[0]] = (cells[3], i)
            continue
        # Roadmap rows (5 columns: N | Name | Depends | Est | Status).
        if len(cells) < 5:
            continue
        if re.fullmatch(r"\d+(\.5)?", cells[0]):
            phases[cells[0]] = (cells[4], i)
    return phases, tracks


def collect():
    """Gather (banner, index, roadmap) status cells keyed by phase."""
    banners = {}
    for doc in sorted(PHASES.glob("phase-*.md")):
        # `docs/plans/` also holds feature Plans (`phase-NN-…-plan.md`), which
        # are not phase specifications and carry no status banner.
        if doc.name.endswith("-plan.md"):
            continue
        m = re.match(r"phase-(\d+(?:\.5)?)-", doc.stem)
        if not m:
            continue
        banners[canon_key(m.group(1))] = (
            banner_status(doc.read_text(encoding="utf-8")),
            doc.name,
        )
    index = parse_index_table(README.read_text(encoding="utf-8"))
    strack = parse_strack_table(README.read_text(encoding="utf-8"))
    phases, tracks = parse_roadmap_table(PLAN.read_text(encoding="utf-8"))
    return banners, index, strack, phases, tracks


def check():
    """Return a list of mismatch strings (empty when consistent)."""
    problems = []
    banners, index, strack, phases, tracks = collect()

    for key, (bclass, doc) in sorted(banners.items()):
        if bclass == UNKNOWN:
            # Legacy grandfather rule: per-file banners were deferred
            # (plan §2.2), so a missing banner is accepted only when the
            # two views already agree with each other.
            iclass = normalize(index[key][0]) if key in index else UNKNOWN
            pclass = normalize(phases[key][0]) if key in phases else UNKNOWN
            if iclass == UNKNOWN or iclass != pclass:
                problems.append(
                    f"{key}: no banner in {doc}; README-index={iclass}, "
                    f"roadmap={pclass} (add a banner or reconcile the views)"
                )
            continue
        if key in index:
            iclass = normalize(index[key][0])
            if iclass != bclass:
                problems.append(
                    f"{key}: banner={bclass} ({doc}) vs README-index={iclass} "
                    f"(README.md:{index[key][1]})"
                )
        else:
            problems.append(f"{key}: present in docs/plans/ but missing from README index")
        if key in phases:
            pclass = normalize(phases[key][0])
            if pclass != bclass:
                problems.append(
                    f"{key}: banner={bclass} ({doc}) vs roadmap={pclass} "
                    f"(IMPLEMENTATION_PLAN.md:{phases[key][1]})"
                )

    for key in sorted(set(index) - set(banners)):
        problems.append(f"{key}: README index entry has no docs/plans/phase-{key}-*.md")

    for track in sorted(set(strack) & set(tracks)):
        sclass = normalize(strack[track][0])
        tclass = normalize(tracks[track][0])
        if sclass != tclass:
            problems.append(
                f"{track}: README S-track={sclass} vs plan S-track={tclass}"
            )
    return problems


def self_test():
    """Parser unit checks with inline fixtures. Raises AssertionError on failure."""
    # canon_key()
    assert canon_key("00") == "0"
    assert canon_key("16") == "16"
    assert canon_key("30.5") == "30.5"
    # normalize()
    assert normalize("Done") == DONE
    assert normalize("Done (with recorded deferrals)") == DONE_DEF
    assert normalize("Done (blocked gaps recorded)") == DONE_DEF
    assert normalize("**Done** (with recorded deferrals, below) —") == DONE_DEF
    assert normalize("Partial") == PARTIAL
    assert normalize("Partial (increments 1–6)") == PARTIAL
    assert normalize("Not started") == NOT_STARTED
    # A note may mention another class; the leading class word decides.
    assert normalize("Not started (the feature Plan is partially ready)") == NOT_STARTED
    assert normalize("Deferred (partial coverage)") == DEFERRED
    assert normalize("Deferred") == DEFERRED
    assert normalize("") == UNKNOWN
    assert normalize("Done — with recorded, blocked deferrals. All") == DONE_DEF
    # banner_status()
    assert banner_status("> **Implementation status:** Done") == DONE
    assert banner_status("**Implementation status:** Partial (increment 1)") == PARTIAL
    assert banner_status("no banner here") == UNKNOWN
    # parse_index_table()
    idx = parse_index_table(
        "| File | Phase | Dependencies | Status | Remaining |\n"
        "|---|---|---|---|\n"
        "| `phase-16-owned-heap.md` | Owned Heap | 15, 8 | Done | — |\n"
        "| `phase-30.5-lexer-at-token.md` | Lexer | 30 | Done | — |\n"
    )
    assert idx["16"][0] == "Done", idx
    assert idx["30.5"][0] == "Done", idx
    # parse_roadmap_table()
    ph, tr = parse_roadmap_table(
        "| Phase | Name | Depends on | Est. | Status |\n"
        "|---|---|---|---|---|\n"
        "| 16 | Owned Heap | 15, 8 | 3–4w | Partial |\n"
        "| 30.5 | Lexer | 30 | <1w | Done |\n"
    )
    assert ph["16"][0] == "Partial", ph
    assert ph["30.5"][0] == "Done", ph
    print("self-test: all parser checks passed")


def run_pass_assertions():
    """Count `//@ run-pass` fixtures by oracle status.

    The sidecar oracle is `crates/driver/tests/codegen.rs::run_pass_expected_sidecars`
    (both backends). A fixture is either *asserted* (`<file>.expected` sidecar),
    *check-only* (a documented `//@ check-only: <reason>`), or *pending* (neither) —
    the incremental-migration counter. A check-only whose reason starts with
    `DEFECT:` is a known compiler/codegen defect that is documented rather than
    asserted; it is counted within `check_only` and also returned as `defects`
    so the open defects stay visible in the status report.
    """
    asserted = 0
    check_only = 0
    defects = 0
    pending = 0
    for path in sorted((REPO / "tests").rglob("*.tn")):
        text = path.read_text(encoding="utf-8", errors="replace")
        lines = text.splitlines()
        if not any(l.strip().startswith("//@ run-pass") for l in lines):
            continue
        if path.with_suffix(".expected").exists():
            asserted += 1
            continue
        reasons = [
            l.strip()[len("//@ check-only:"):].strip()
            for l in lines
            if l.strip().startswith("//@ check-only:")
        ]
        if reasons:
            check_only += 1
            if any(r.startswith("DEFECT:") for r in reasons):
                defects += 1
        else:
            pending += 1
    return asserted, check_only, defects, pending


def main():
    if "--self-test" in sys.argv:
        self_test()
        return 0
    if not README.exists() or not PLAN.exists():
        print("error: run from the repository root")
        return 2
    asserted, check_only, defects, pending = run_pass_assertions()
    print(
        f"run-pass output assertions: {asserted} asserted, {check_only} check-only "
        f"(documented; {defects} DEFECT), {pending} pending"
    )
    problems = check()
    if not problems:
        print("status check: all banners, index, and roadmap rows agree")
        return 0
    print(f"status check: {len(problems)} mismatch(es)")
    for p in problems:
        print(f"  - {p}")
    return 1


if __name__ == "__main__":
    sys.exit(main())
