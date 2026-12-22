#!/usr/bin/env python3
"""Re-embed each converted spec's original `Revision` banner text (kept verbatim in
docs/status/phase-NN.md §8) inside the spec as a collapsed <details> block.

Revision notes sometimes carry normative rules (found by the design/code audit), so
nothing from them may leave the spec. Idempotent (marker comment). Usage:
    python scripts/restore_revision_notes.py [phase-file ...]
"""
import re, sys
from pathlib import Path

REPO = Path(__file__).resolve().parent.parent
MARK = "<!-- revision-notes -->"

def main(argv):
    specs = [Path(a) for a in argv] or sorted((REPO / "docs/plans").glob("phase-*.md"))
    done = 0
    for spec in specs:
        raw = spec.read_bytes().decode("utf-8")
        nl = "\r\n" if "\r\n" in raw else "\n"
        text = raw.replace("\r\n", "\n")
        if MARK in text or "**Implementation status:**" not in text or "docs/status/" not in text:
            continue
        m = re.match(r"phase-(\d+(?:\.\d+)?)", spec.name)
        st = REPO / "docs/status" / f"phase-{m.group(1)}.md"
        if not st.exists():
            continue
        s = st.read_text(encoding="utf-8")
        sec = s.split("## 8", 1)
        if len(sec) < 2:
            continue
        blocks = re.findall(r"~{3,}text\n(.*?)\n~{3,}", sec[1], flags=re.S)
        if not blocks:
            continue
        body = "\n".join(blocks[0].splitlines())
        flat = re.sub(r"[>\s*]", "", body)
        # skip when the original revision line was only "Revision: N (frozen)"
        if len(re.sub(r"Revision:\d+(\(frozen\))?", "", flat)) < 20:
            continue
        lines = body.splitlines()
        quoted = [l if l.startswith(">") else "> " + l for l in lines]
        block = [MARK,
                 "<details><summary>Notas de revisão (histórico; podem conter regras normativas — "
                 "texto original preservado, ver também o status file §8)</summary>", ""] + quoted + ["", "</details>", ""]
        out, inserted = [], False
        for l in text.split("\n"):
            out.append(l)
            if not inserted and l.startswith("> **Implementation status:**"):
                # find end of the header quote block lazily: insert right after this line
                out.append("")
                out.extend(block[:-1])
                inserted = True
        if inserted:
            spec.write_bytes(("\n".join(out)).replace("\n", nl).encode("utf-8"))
            done += 1
            print("restored", spec.name)
    print(done, "spec(s) updated")

if __name__ == "__main__":
    main(sys.argv[1:])
