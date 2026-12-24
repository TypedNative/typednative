"""Check the complete ancestry without printing findings or storing secret material."""
import argparse
import hashlib
import json
from pathlib import Path
import subprocess
import tempfile

ROOT = Path(__file__).resolve().parents[2]
# Exact location multiset in the immutable, reviewed Phase 65 public snapshot.
# Include the commit ID, so a later match fails even on the same path and line.
SNAPSHOT = "8eb83bb97628af13b73afb6ec501a87a703bb09b"
REVIEW = "f88bf163161e9c7a8f5586d71792bb8b30a985a3b1e60f7f2a3206052d2ddf94"


def fingerprint(rows):
    locations = sorted((r["Commit"], r["RuleID"], r["File"].replace("\\", "/"),
                        r["StartLine"], r["EndLine"]) for r in rows)
    return hashlib.sha256(json.dumps(locations, separators=(",", ":")).encode()).hexdigest()


def check(status, rows):
    if status != 10 or not rows:
        raise ValueError(f"Incomplete Gitleaks scan (exit {status}), expected the reviewed snapshot")
    new = [row for row in rows if row["Commit"] != SNAPSHOT]
    for row in new:
        print("Review", row["Commit"][:12], row["RuleID"], row["File"], row["StartLine"])
    if new or fingerprint(rows) != REVIEW:
        raise ValueError("Gitleaks report differs from the reviewed snapshot. Inspect privately.")
    print(f"Gitleaks: {len(rows)} exact historical matches, 0 new")


def scan(exe):
    shallow = subprocess.check_output(["git", "rev-parse", "--is-shallow-repository"], cwd=ROOT)
    if shallow.strip() != b"false":
        raise ValueError("Fetch full Git history before running Gitleaks")
    version = subprocess.check_output([exe, "version"], text=True).strip()
    if version != "8.30.1":
        raise ValueError("Use Gitleaks 8.30.1 for the reviewed rule set")
    with tempfile.TemporaryDirectory() as tmp:
        report = Path(tmp) / "history.json"
        # No repository ignore file or inline allow marker may hide a new finding.
        result = subprocess.run([exe, "git", "--redact=100", "--no-banner",
                                 "--ignore-gitleaks-allow", "--gitleaks-ignore-path", tmp,
                                 "--log-opts=--full-history --diff-merges=first-parent HEAD", "--exit-code=10",
                                 "--report-format=json", "--report-path", report, str(ROOT)], cwd=tmp)
        if not report.is_file():
            raise RuntimeError(f"Gitleaks failed before reporting (exit {result.returncode})")
        check(result.returncode, json.loads(report.read_bytes()))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--gitleaks", default="gitleaks")
    scan(parser.parse_args().gitleaks)
