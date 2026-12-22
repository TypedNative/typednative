# Remaining owner return copies

Measured decision and limits: [RESULTS.md](RESULTS.md).
[Approved research plan](../../../docs/plans/owner-return-copies-plan.md).

This investigation pins the integrated compiler SHA25697fb0159... and x86_64
Windows layouts. A new compiler requires a deliberate new pin and a fresh run;
never modify old evidence to accept changed inputs. The normal programs are
production-source evidence; IR-only variants are diagnostics, not a shipped ABI.
C borrows only live buffers for one call and never retains their addresses.
Verification-only checksum-preserving mutations must be rejected.

Use a fresh directory instead of `target/final1` when reproducing:

```powershell
python projects/performance/owner_copies/run.py self-test
python projects/performance/owner_copies/run.py build --out projects/performance/owner_copies/target/final1
python projects/performance/owner_copies/inspect_copies.py --out projects/performance/owner_copies/target/final1
python projects/performance/owner_copies/sret_probe.py build --out projects/performance/owner_copies/target/final1
python projects/performance/owner_copies/construct_probe.py build --out projects/performance/owner_copies/target/final1
python projects/performance/owner_copies/verify.py --prepare-payloads --out projects/performance/owner_copies/target/final1
# Finish builds/tests before running the following serial timing stages.
python projects/performance/owner_copies/run.py measure --out projects/performance/owner_copies/target/final1 --n 1
python projects/performance/owner_copies/run.py measure --out projects/performance/owner_copies/target/final1/payload17 --n 17
python projects/performance/owner_copies/run.py measure --out projects/performance/owner_copies/target/final1/payload4096 --n 4096 --sizes 48 4096
python projects/performance/owner_copies/sret_probe.py measure --out projects/performance/owner_copies/target/final1
python projects/performance/owner_copies/construct_probe.py measure --out projects/performance/owner_copies/target/final1
python projects/performance/owner_copies/verify.py --out projects/performance/owner_copies/target/final1
```

The three-arm schedule has12 blocks/group, one observation/arm/block, cycling
six permutations twice. Two-arm IR comparisons have8 ABBA/BAAB blocks/group.
Do not time noinline binaries when their linked text is identical to normal.
All stock programs checksum their complete output and have no allocation-counter
calls; counted builds and full-field verification run separately.

To check this published report against its recorded run, use `verify.py --out projects/performance/owner_copies/target/final1 --report projects/performance/owner_copies/RESULTS.md`. A new timing run needs its own updated report.

Optional intermediate-state GC diagnostic, after `construct_probe.py build`:
`python projects/performance/owner_copies/root_stress.py --out <fresh-run-directory>`.
It creates a new `root_stress/` directory and refuses to overwrite it. This adds
collections to the existing IR prototype and verifies24 executions at O0/O2;
it measures no performance and does not validate production destination lowering.
See [lifetime/root delivery](../../../docs/status/owner-lifetime-root-validation.md).
