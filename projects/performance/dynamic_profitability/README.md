# Dynamic-loop profitability research

See [RESULTS.md](RESULTS.md) for findings and the decision not to integrate.
This directory benchmarks generated code; application implementation is unchanged.

- `spike*.py`: immutable IR prototype preparation cohorts (own output directories).
- `pilot_hint.py`, `pilot_safe_fast.py`: two-block exploratory comparisons.
- `confirm_safe_fast.py`: eight-block confirmation, including overlap above cutoff.
- `extend_checks.py`: threshold boundaries and above-cutoff overlaps for all builds.
- `verify.py`: independent hashes/logs/oracle/ordering/median/call-path verification.

Verify retained artifacts from the repository root:

```powershell
python projects/performance/dynamic_profitability/verify.py
```

Preparation/timing scripts refuse to overwrite an existing result. For a new
campaign choose a fresh output directory in a copy of the script and retain its
hash, rather than altering archived input/output artifacts. Do not run timed work
alongside compiler builds or corpus sweeps. Raw logs/manifests are under `target/`;
command exits and review/ledger records are under `reports/dynamic-profitability/`.
These scripts are not production compiler machinery or a public benchmark API.
