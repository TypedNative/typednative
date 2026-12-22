#!/usr/bin/env python3
"""Re-run each gap's executable probe against the current compiler and compare.

Gap texts go stale: a gap gets fixed by another lane and nobody records it, or a
"fixed" gap quietly regresses. `audit_consolidate.py` only reads text, so it cannot
see either. This script runs a minimal program per gap and compares the observed
outcome with the outcome the defect had while the gap was open.

  docs/ledger/probes.tsv        gap_id <TAB> command <TAB> probe file <TAB> outcome while OPEN [<TAB> flags [<TAB> env]]
  docs/ledger/probes/<id>.tn    the program
  docs/ledger/closed.tsv        the recorded state (corrigido / mitigado / parcial)

Commands: `check` (tn check), `fmt` (tn fmt), and `run-c` / `run-llvm` (tn run --backend ...).
Outcomes: accepts | rejects:<CODE> | note:<CODE> | warn:<CODE> (check only) | nospan:<CODE> | prints:<stdout> |
crash | timeout. `note:<CODE>` is a run that exited 0 and printed a note for
that code (`note[N2002]`); it takes precedence over `accepts`/`prints:`.
`warn:<CODE>` is the same for a warning (`warning[E0501]`) and takes precedence
over `accepts`, but not over `note:`.
`nospan:<CODE>` is a run rejected with that code whose header location is not a
real span (the `<unknown>:` / `$t` shape); it takes precedence over
`rejects:<CODE>`. A probe recorded as `rejects:<CODE>` still matches the finer
`nospan:<CODE>` (the same rejection, observed more precisely); the reverse is a
fix, not a match.
Optional 5th column: extra `tn` flags, space-separated, placed before the file (e.g. `--strict-memory`).
Optional 6th column: environment variables for the run, space-separated KEY=VALUE (e.g. `TN_GC_THRESHOLD=1`).
A run that exits 1 with a `typednative:` runtime message is the outcome `trap`.
The outcome cell may list alternatives separated by ` or ` (e.g. `rejects:E0703 or timeout`): on Windows a
probe that aborts sometimes hangs in the crash handler instead of exiting, so both count as the defect.
A defect outcome may carry a message fingerprint, `rejects:<CODE>#<phrase>`: it reproduces only when a
diagnostic with that code also contains `<phrase>`. A message-only fix keeps the code, so only this form
lets reverify see it (the gap is then recorded closed by hand in closed.tsv; the probe stays as the guard).
A defect outcome may also be a cascade, `rejects:<CODE>+<CODE2>`: the first error is <CODE> (what classify
reports) and <CODE2> must also be reported. A fix keeps the first code and drops <CODE2>.

Verdict per probe:
  OPEN       the gap is open (or partial) and the defect still reproduces
  DRIFT      the gap is recorded open/partial but the defect no longer reproduces:
             probably fixed - verify, then add a row to closed.tsv
  REGRESSION a gap recorded corrigido/mitigado reproduces the defect again
  ok         recorded closed and the defect does not reproduce

Usage (repo root, after `cargo build -p driver`):
    python scripts/reverify_gaps.py [--strict] [--gap A13-02] [--tn path/to/tn]
Exit 1 on any REGRESSION; with --strict also on any DRIFT.
"""

import argparse
import os
import re
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path

REPO = Path(__file__).resolve().parent.parent
LEDGER = REPO / "docs" / "ledger"
PROBES = LEDGER / "probes"
TIMEOUT = 60
# Probe executables are built under the repository's target/ (one directory to exclude
# from an antivirus scan), not in the system temp directory.
PROBE_ROOT = REPO / "target" / "tn_probes"


def default_tn() -> Path:
    exe = "tn.exe" if os.name == "nt" else "tn"
    return REPO / "target" / "debug" / exe


def load_probes():
    rows = []
    for line in (LEDGER / "probes.tsv").read_text(encoding="utf-8").splitlines():
        if not line.strip() or line.startswith("#"):
            continue
        cols = line.split("\t")
        if len(cols) >= 4:
            flags = cols[4].split() if len(cols) >= 5 else []
            env = dict(kv.split("=", 1) for kv in cols[5].split() if "=" in kv) if len(cols) >= 6 else {}
            rows.append((cols[0].strip(), cols[1].strip(), cols[2].strip(), cols[3].strip(), flags, env))
    return rows


def load_states():
    """gap id -> recorded state (aberto when absent from closed.tsv)."""
    closed = {}
    path = LEDGER / "closed.tsv"
    if path.exists():
        for line in path.read_text(encoding="utf-8").splitlines():
            if line.strip() and not line.startswith("#"):
                cols = line.split("\t")
                if len(cols) >= 2:
                    closed[cols[0].strip()] = cols[1].strip()
    return closed


def suppress_crash_dialogs() -> None:
    """Windows: a probe that aborts must not wait on Windows Error Reporting (tens of
    seconds, or a dialog). The error mode is inherited by every child process."""
    if os.name == "nt":
        import ctypes
        # SEM_FAILCRITICALERRORS | SEM_NOGPFAULTERRORBOX | SEM_NOOPENFILEERRORBOX
        ctypes.windll.kernel32.SetErrorMode(0x0001 | 0x0002 | 0x8000)


def kill_tree(proc: subprocess.Popen) -> None:
    if os.name == "nt":
        subprocess.run(["taskkill", "/F", "/T", "/PID", str(proc.pid)],
                       stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    else:
        proc.kill()
    try:
        proc.wait(timeout=5)
    except subprocess.TimeoutExpired:
        pass


def observe(tn: Path, command: str, probe: Path, flags=(), env=None):
    """Run one probe in a scratch directory; return (outcome, output text)."""
    PROBE_ROOT.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(prefix="tn_probe_", dir=PROBE_ROOT, ignore_cleanup_errors=True) as tmp:
        target = Path(tmp) / "probe.tn"
        shutil.copyfile(probe, target)
        if command == "check":
            args = [str(tn), "check", *flags, "probe.tn"]
        elif command == "fmt":
            args = [str(tn), "fmt", *flags, "probe.tn"]
        elif command in ("run-c", "run-llvm"):
            args = [str(tn), "run", "--backend", command.split("-")[1], *flags, "probe.tn"]
        else:
            return f"error:unknown command {command}", ""
        # CREATE_NO_WINDOW: a probe that aborts must not raise a Windows error dialog,
        # which would hang the run until the timeout.
        proc = subprocess.Popen(args, cwd=tmp, stdin=subprocess.DEVNULL, stdout=subprocess.PIPE, stderr=subprocess.PIPE,
                                env={**os.environ, **(env or {})},
                                creationflags=0x08000000 if os.name == "nt" else 0)
        try:
            out, err = proc.communicate(timeout=TIMEOUT)
        except subprocess.TimeoutExpired:
            kill_tree(proc)
            return "timeout", ""
        text_out = out.decode("utf-8", errors="replace").replace("\r\n", "\n")
        text_err = err.decode("utf-8", errors="replace").replace("\r\n", "\n")
        return classify(command, proc.returncode, text_out, text_err), text_out + "\n" + text_err


def classify(command: str, returncode: int, text_out: str, text_err: str) -> str:
    """Turn a finished probe into one of the documented outcomes."""
    combined = text_out + "\n" + text_err
    if "overflowed its stack" in combined or "panicked at" in combined or returncode not in (0, 1):
        return "crash"
    if returncode == 0:
        # A transition note (`note[N2002]`) is a diagnostic, not program output:
        # it only reaches stderr. Observing it is more precise than `accepts`.
        note = re.search(r"\bnote\[([EWN]\d{4})\]", text_err)
        if note:
            return "note:" + note.group(1)
        # A warning on a successful run (`warning[E0501]`) is observed as `warn:` so a
        # fix that adds a warning is not mistaken for the defect `accepts`.
        warning = re.search(r"\bwarning\[([EWN]\d{4})\]", text_err)
        if command == "check" and warning:
            return "warn:" + warning.group(1)
        return "accepts" if command == "check" else "prints:" + text_out.strip()
    if command != "check" and "typednative:" in text_err and not re.search(r"\b[EWN]\d{4}\b", combined):
        return "trap"
    # A rejection is named by its first *error*: a warning printed before it (`W0301`) is
    # not what rejected the program.
    code = re.search(r"\berror\[([EWN]\d{4})\]", combined) or re.search(r"\b([EWN]\d{4})\b", combined)
    if not code:
        return "rejects:?"
    found = code.group(1)
    # A rejection whose rendering has no real source location (`<unknown>:`) or
    # still names the compiler temporary (`$t`) is a stronger observation than
    # the bare code; it takes precedence over `rejects:<CODE>`.
    header = re.search(
        r"(?m)^([^\n]*?)(?:error|warning|note|performance note)\[" + found + r"\]",
        combined,
    )
    if header and ("<unknown>" in header.group(1) or "$t" in header.group(0)):
        return "nospan:" + found
    return "rejects:" + found


def message_has(text: str, code: str, phrase: str) -> bool:
    """True when a diagnostic line for `code` in the output contains `phrase`."""
    return any(f"[{code}]" in line and phrase in line for line in text.splitlines())


def matches_defect(seen: str, defect: str, text: str = "") -> bool:
    """Whether the observed outcome reproduces the recorded defect.

    `rejects:<CODE>` is the coarser form of `nospan:<CODE>`: a probe recorded
    before the harness distinguished the no-span shape still reproduces the same
    rejection, so the finer observation matches it. The reverse does not hold:
    a recorded `nospan:<CODE>` that now renders with a real span is fixed.
    `rejects:<CODE>#<phrase>` also needs a diagnostic for `<CODE>` in `text` that
    contains `<phrase>`: a message-only fix keeps the code, so only the message
    tells the defect from the fix.
    """
    for alt in defect.split(" or "):
        base, sep, phrase = alt.partition("#")
        if sep and not message_has(text, base.split(":", 1)[1], phrase):
            continue
        # `rejects:<CODE>+<CODE2>` is a cascade: the first code is <CODE> (what classify
        # reports) and <CODE2> is reported too. A fix keeps <CODE> and drops <CODE2>.
        if base.startswith("rejects:") and "+" in base:
            first, *rest = base.split(":", 1)[1].split("+")
            if seen == "rejects:" + first and all(f"[{c}]" in text for c in rest):
                return True
            continue
        if seen == base:
            return True
        if base.startswith("rejects:") and seen == "nospan:" + base.split(":", 1)[1]:
            return True
    return False


def verdict(state: str, matches_defect: bool) -> str:
    is_open = state in ("aberto", "parcial")
    if is_open:
        return "OPEN" if matches_defect else "DRIFT"
    return "REGRESSION" if matches_defect else "ok"


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--strict", action="store_true", help="exit 1 on DRIFT as well as REGRESSION")
    ap.add_argument("--gap", help="run a single gap id")
    ap.add_argument("--tn", help="path to the tn binary (default: target/debug/tn)")
    ap.add_argument("--self-test", action="store_true", help="check the verdict table and outcome classifier, then exit")
    args = ap.parse_args()

    if args.self_test:
        cases = [("aberto", True, "OPEN"), ("aberto", False, "DRIFT"),
                 ("parcial", True, "OPEN"), ("parcial", False, "DRIFT"),
                 ("corrigido", True, "REGRESSION"), ("corrigido", False, "ok"),
                 ("mitigado", True, "REGRESSION"), ("mitigado", False, "ok")]
        wrong = [c for c in cases if verdict(c[0], c[1]) != c[2]]
        observations = [
            # A note on an accepting run outranks the bare `accepts`.
            ("check", 0, "", "probe.tn:1:1: note[N2002]: normalized\n", "note:N2002"),
            # No note: unchanged.
            ("check", 0, "", "", "accepts"),
            # A warning on an accepting check outranks the bare `accepts`; on a run the
            # program output still decides.
            ("check", 0, "", "probe.tn:4:5: warning[E0501]: unreachable code\n", "warn:E0501"),
            ("run-c", 0, "71", "probe.tn:9:5: warning[E0501]: unreachable code\n", "prints:71"),
            ("run-c", 0, "78\n", "", "prints:78"),
            # The defect-time A20-04 shape: no location and a `$t` name.
            ("check", 1, "", "<unknown>: error[E2001]: '$t' requires managed storage\n",
             "nospan:E2001"),
            # The fixed A20-04 shape: a real location (even with an <unknown> child note).
            ("check", 1, "",
             "probe.tn:9:12: error[E2001]: `allocation site` requires managed storage\n"
             "  <unknown>: note[N0000]: implicit GC fallback is disabled\n",
             "rejects:E2001"),
            ("check", 1, "", "probe.tn:2:3: error[E0301]: mismatch\n", "rejects:E0301"),
        ]
        wrong_obs = [c for c in observations if classify(*c[:4]) != c[4]]
        matching = [
            ("rejects:E9002", "rejects:E9002", True),
            # A recorded reject is the coarser form of the same no-span defect.
            ("nospan:E9002", "rejects:E9002", True),
            # A note is new behaviour, not the recorded acceptance defect.
            ("note:N2002", "accepts", False),
            # The reverse direction is a fix: a real span is not the no-span defect.
            ("rejects:E2001", "nospan:E2001", False),
            ("accepts", "accepts or rejects:E0002", True),
        ]
        fingerprint = "probe.tn:1:18: error[E3506]: type `Result` takes 0 type argument(s), 1 supplied\n"
        fingerprint_matching = [
            ("rejects:E3506", "rejects:E3506#takes 0 type argument", True),
            ("rejects:E3506", "rejects:E3506#takes 2 type argument", False),
        ]
        cascade = "probe.tn:8:9: error[E0206]: no field\nprobe.tn:8:46: error[E0301]: mismatched types\n"
        cascade_matching = [
            ("rejects:E0206", "rejects:E0206+E0301", cascade, True),
            ("rejects:E0206", "rejects:E0206+E0301", "probe.tn:8:9: error[E0206]: no field\n", False),
        ]
        wrong_match = [c for c in matching if matches_defect(c[0], c[1]) != c[2]]
        wrong_match += [c for c in cascade_matching if matches_defect(c[0], c[1], c[2]) != c[3]]
        wrong_match += [c for c in fingerprint_matching if matches_defect(c[0], c[1], fingerprint) != c[2]]
        print("self-test:", "all verdicts and outcomes correct"
              if not wrong and not wrong_obs and not wrong_match
              else f"WRONG verdicts={wrong} outcomes={wrong_obs} matches={wrong_match}")
        return 1 if wrong or wrong_obs or wrong_match else 0

    suppress_crash_dialogs()
    tn = Path(args.tn) if args.tn else default_tn()
    if not tn.exists():
        print(f"error: {tn} not found; run `cargo build -p driver` first", file=sys.stderr)
        return 2

    states = load_states()
    rows = [r for r in load_probes() if not args.gap or r[0] == args.gap]
    counts = {"OPEN": 0, "DRIFT": 0, "REGRESSION": 0, "ok": 0}
    print(f"{'gap':14} {'state':10} {'verdict':11} observed (defect-time outcome)")
    for gap, command, rel, defect, flags, env in rows:
        probe = LEDGER / rel
        if not probe.exists():
            print(f"{gap:14} {'?':10} {'MISSING':11} probe file {rel} not found")
            counts["REGRESSION"] += 1
            continue
        state = states.get(gap, "aberto")
        seen, text = observe(tn, command, probe, flags, env)
        v = verdict(state, matches_defect(seen, defect, text))
        counts[v] += 1
        shown = seen if len(seen) <= 60 else seen[:57] + "..."
        print(f"{gap:14} {state:10} {v:11} {shown}   (defect: {defect[:40]})")
    print()
    print("  ".join(f"{k}={n}" for k, n in counts.items()))
    if counts["DRIFT"]:
        print("DRIFT: the defect no longer reproduces; verify and record the fix in "
              "docs/ledger/closed.tsv.")
    if counts["REGRESSION"]:
        print("REGRESSION: a gap recorded as closed reproduces again.")
    bad = counts["REGRESSION"] > 0 or (args.strict and counts["DRIFT"] > 0)
    return 1 if bad else 0


if __name__ == "__main__":
    sys.exit(main())
