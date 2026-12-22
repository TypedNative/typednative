#!/usr/bin/env python3
"""Check that converting docs/plans/phase-*.md to format v2 lost no content.

For every modified `docs/plans/phase-*.md` (vs HEAD):
  1. every non-blank line removed from the spec must appear verbatim
     (after whitespace normalization) in docs/status/phase-NN*.md;
  2. rule anchors `<a id="..."></a>` must be unique within the spec;
  3. the spec must carry a `**Implementation status:**` line.

Usage (repo root): python scripts/check_restructure.py [phase-file ...]
Exit 0 when clean, 1 with a violation list otherwise.
"""

import re
import subprocess
import sys
from pathlib import Path

REPO = Path(__file__).resolve().parent.parent


def norm(s: str) -> str:
    return re.sub(r"\s+", " ", s).strip()


def git_show(rel: str):
    r = subprocess.run(["git", "show", f"HEAD:{rel}"], cwd=REPO,
                       capture_output=True, text=True, encoding="utf-8")
    return r.stdout if r.returncode == 0 else None


def status_text(spec: Path) -> str:
    m = re.match(r"phase-(\d+(?:\.\d+)?)", spec.name)
    if not m:
        return ""
    out = []
    for p in (REPO / "docs" / "status").glob(f"phase-{m.group(1)}*.md"):
        out.append(p.read_text(encoding="utf-8", errors="replace"))
    return norm("\n".join(out))


def changed_specs():
    r = subprocess.run(["git", "status", "--porcelain", "docs/plans"], cwd=REPO,
                       capture_output=True, text=True)
    files = []
    for line in r.stdout.splitlines():
        path = line[3:].strip()
        if re.search(r"docs/plans/phase-[^/]+\.md$", path) and line[:2].strip() in ("M", "MM", "AM"):
            files.append(REPO / path)
    return files


def main(argv) -> int:
    specs = [Path(a) for a in argv] or changed_specs()
    bad = 0
    for spec in specs:
        rel = spec.relative_to(REPO).as_posix() if spec.is_absolute() else spec.as_posix()
        old = git_show(rel)
        if old is None:
            continue
        new = (REPO / rel).read_text(encoding="utf-8", errors="replace")
        new_lines = {norm(l) for l in new.splitlines() if l.strip()}
        st = status_text(REPO / rel)
        missing = []
        for l in old.splitlines():
            n = norm(l)
            if not n or n in new_lines:
                continue
            if n in st:
                continue
            missing.append(n)
        anchors = re.findall(r'<a id="([^"]+)"></a>', new)
        dup = sorted({a for a in anchors if anchors.count(a) > 1})
        has_status = re.search(r"\*\*Implementation status:\*\*", new) is not None
        problems = []
        if missing:
            problems.append(f"{len(missing)} linha(s) removida(s) sem cópia no status file")
        if dup:
            problems.append(f"âncoras duplicadas: {', '.join(dup[:5])}")
        if not has_status:
            problems.append("sem linha **Implementation status:**")
        if not st:
            problems.append("status file ausente")
        if problems:
            bad += 1
            print(f"FAIL {rel}: " + "; ".join(problems))
            for m in missing[:5]:
                print(f"     - {m[:140]}")
        else:
            print(f"ok   {rel} (anchors={len(anchors)})")
    print(f"{len(specs)} spec(s) checked, {bad} with violations")
    return 1 if bad else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
