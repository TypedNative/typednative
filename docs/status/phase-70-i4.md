# Phase 70 · I4 release documentation

The [draft release notes](../../RELEASE_NOTES.md) and the manual separate
the published v0.0.1 SDK from the unpublished v0.0.2 candidate. The
[migration guide](../../manual/migration.md) covers manual and
managed installations, project pins, rollback and removal. The
[installation guide](../../manual/tutorials/installation.md) covers
signature verification, offline installation and the optional VSIX.

## Candidate identity

The [hosted qualification](https://github.com/TypedNative/typednative/actions/runs/51630710962)
passed all 24 jobs on `acc2c141b1f9f74a44164c6d574f3861b7e2c953`.
The [manual workflow](https://github.com/TypedNative/typednative/actions/runs/51630710746)
also passed on that commit. Those runs predate these I4 documentation edits.
Keep the qualified source SHA separate from later documentation revisions.

Two clean builds on the same Windows host produced the eight identical
unsigned files in the [acc2c14 inventory](phase-70-acc2c14.json).
Use that inventory for this revision. The original [I2 inventory](phase-70-i2.json)
records the earlier f8eb313 pair. The original Linux VSIX fails the debugger
test. Do not sign that pair or a diagnostic replacement.

For a repeat check, follow the [I2 prerequisites](phase-70-i2.md#rebuild)
and use the directory containing both independent builds.

```powershell
py -3 -B scripts/phase70/rebuild.py --rev acc2c141b1f9f74a44164c6d574f3861b7e2c953 --out $out --verify-only --expect docs/status/phase-70-acc2c14.json
```

The I3 replay used the acc2c14 inventory instead of the historical default
in `rehearsal.py`. It verified both builds and all eight files in the test
copy. The rehearsal used disposable keys and test managers. It used the
VSIX files from the rebuild without editor substitutions.

| Rehearsal | Windows x64 | Ubuntu x86-64 |
| --- | --- | --- |
| Fresh prefix, upgrade and rollback in four GC and optimization combinations each | 12/12 | 12/12 |
| Reactivation and uninstall | Passed | Passed |
| Installed VSIX in Code 1.151.1 | 6/6 | 6/6 |

The editor journey used default settings. Both hosts stopped at line 7 and
inspected scalar, struct and array values. Windows used an isolated profile
and PATH on a developer host. Ubuntu 24.04.5 ran in QEMU with glibc 2.39.
The Linux recording CLI covered negative cases separately.

## Release boundary

The remaining clean Windows guest check is distinct from a fresh installation
on the developer host. Keep the candidate unpublished. I5 requires approval
for official signing and draft preparation. I6 requires separate publication
approval and public download checks. A different candidate SHA or changed
package needs fresh qualification.

## Engineering record

```yaml
spec_ref: "Phase 70 rev 1, status draft"
files_changed:
  - path: "README.md and RELEASE_NOTES.md"
    why: "Explain the preview, distribution limits and changes while retaining the published instructions."
  - path: "manual/ and mkdocs.yml"
    why: "Guide installation, migration, rollback and editor setup. Check examples and filenames."
  - path: "docs/"
    why: "Record the qualification boundary and synchronize the phase status."
  - path: "AGENTS.md and docs/ledger/"
    why: "Record the required probe run and two verified historical fixes."
invariants_preserved: [qualified SDK and VSIX bytes, v0.0.1 anchors, trust anchors, no publication]
spec_gaps_found: []
tests_added: [standalone quick start consistency, download inventory and migration commands]
commands_run:
  - cmd: "Manual quick start extracted from RELEASE_NOTES.md on Windows and in Ubuntu QEMU"
    result: pass
    note: "Fresh managed SDK, tn doctor, init, check, run, test and optimized executable."
  - cmd: "scripts/phase70/distribution.py"
    result: pass
    note: "53 tests passed. Strict MkDocs and offline verifier passed. 106 pages, 24,200 local references, zero link errors."
  - cmd: "scripts/reverify_gaps.py and scripts/audit_consolidate.py"
    result: pass
    note: "Two open probes and no regressions. Manually verified two stale records and checked both again in strict mode."
metrics_exceeded: []
open_risks: [fresh Windows guest, independent security review, official signing and publication approval]
```
