# Phase 70 · I1 source qualification

The [plan](../plans/phase-70-release-qualification.md) covers the v0.0.2
research preview. I1 requires a local pass and a hosted pass.
Use the [qualification runs](https://github.com/TypedNative/typednative/actions/workflows/phase70-qualification.yml?query=branch%3Aci%2Fphase70)
to verify the exact revision. Only a green final job qualifies its SHA. Keep the signing keys and release environment out of both.

## Hosted result

[All 24 jobs](https://github.com/TypedNative/typednative/actions/runs/51592075130)
passed on `f8eb313b1d3a8c25cec02e08700e20a832da992f`. The Windows and Linux
compiler workspaces passed 3,179 and 3,171 tests with 10 and 7 ignored.
Both platforms passed 2,719 corpus cases, 116 extension tests and VSIX startup.
The [I2 report](phase-70-i2.md) records the local package builds.
The [I3 desktop rehearsal](phase-70-i3.md) found a Linux launch defect.
Repeat source and package qualification before signing a corrected pair.

## Hosted check

Push the approved candidate to `ci/phase70` or select a trusted revision in
[Phase 70 source qualification](../../.github/workflows/phase70-qualification.yml).
Record the run URL and SHA. The workflow has read-only repository permissions
and runs on pushes to `ci/phase70` or by manual dispatch. Its final job requires seven successful results.

- Scan full history before running the other jobs.
- Reuse Phase 65 for privacy, notices, dependency advisories, the installed
  SDK, the Phase 63 release suite and the Phase 64 platform matrix. The
  latter includes networking, HTTP/2, math and collections.
- Run the Linux data, text and serialization workflows on the same revision.
- Check packaging, signing with disposable test keys, the manual and its
  offline verifier.
- Run the compiler, tools, corpus, SDK manager and editor on Windows x64
  and Linux x86-64 glibc. Run compiler and tools jobs in
  parallel so a compiler failure cannot hide editor results. Build a VSIX for
  each host in the runner. Both halves must pass on both operating systems.

A skipped or cancelled dependency blocks the result. Repeat qualification
after changes to the candidate. Keep the approval for publishing separate.

## Reproduce locally

Use a full checkout with the signed v0.0.1 tag, the repository Rust toolchain,
LLVM 22 including opt, Python 3.14, Node 24 and the platform build dependencies
listed in the workflow. On Windows, use a Visual Studio x64 developer shell
and run scripts/build-env.ps1. Install the locked editor dependencies with
`npm ci --ignore-scripts --no-audit` in editors/vscode on a clean checkout.
Run `npm audit --package-lock-only --ignore-scripts` there too.

```sh
python -B scripts/phase70/test_history.py
python -B scripts/phase70/history.py
python -B scripts/phase65/test_privacy.py
python -B scripts/phase65/privacy.py
python -B scripts/phase65/privacy.py --history
python -B scripts/phase65/notices.py
python -B scripts/phase63/test_distribution.py
python -B scripts/phase64/test_reproduce.py
python -B scripts/phase64/test_lifecycle.py
python -B scripts/phase65/test_dependencies.py
python -B scripts/phase65/dependencies.py
python -B scripts/phase70/suite.py
python -B scripts/phase70/distribution.py
```

The suite accepts `--legacy-offline DIRECTORY` with the original v0.0.1
tar for this host, SHA256SUMS, SHA256SUMS.minisig, verified.json and the
raw annotated tag object in v0.0.1.tag. Otherwise it fetches the four assets
from the published release and reads the tag from Git. The manager verifies
them before installation into a temporary prefix with PATH changes disabled.
The distribution checks require Minisign 2.0.1, OpenSSH, the dependencies from
manual/requirements.txt and the wasm32-unknown-unknown Rust target.

Use Gitleaks 8.30.1. The history check compares the complete multiset of
commit, rule, file and line ranges to the immutable [Phase 65 snapshot](phase-65.md#export-qualification).
Every change requires private review, including a repeated finding at the
same location in a different commit. There are no directory exclusions.
Review other refs separately before publishing them. Keep raw reports private.

## Hosted regressions

The initial hosted checks exposed these differences from the local run.

- Pin Minisign 2.0.1 and verify its digest before generating disposable
  Ed25519 keys. Keep the platform-specific abort code and PDB helpers off Unix.
- Supply the C runtime's host libraries when linking tests directly. Use
  native Unix headers for the POSIX probe and select the stub explicitly.
  The Linux C prelude requests the declarations used in strict C11 mode.
- Link the staged Linux C host by exact library basename so it uses its
  origin-relative search path. Preserve explicit import paths for other hosts. Check zero for successful POSIX unloads.
  Keep the retained test binary separate from the standalone source directory.
- Allocate primitive string bytes independently of region storage in GC
  builds. A copied handle can outlive nested regions. The existing language
  test checks the output and the new runtime regression checks the storage.
- Test generated LSP files with native absolute paths. Require the HTTP/2
  test client to receive the server's successful GOAWAY before closing TLS.
  Pass explicit test file patterns to Node 24 on both platforms.
  The DNS timeout fixture now allows 1.5 seconds for worker startup and
  checks both c-ares submissions as well as packets received by the stub.
- Keep the hover request pending with the LSP worker's test delay instead
  of relying on the time to analyze 3,000 declarations. The native child
  reports its PID directly before sleeping. Check that cancellation stops
  both owned processes and leaves the unrelated process alive.

## Local evidence

The local run used the individual commands behind these jobs, with locked
Cargo dependencies and the existing editor installation. Windows hosted the
general suite. A glibc Linux guest under QEMU also exercised the native
manager. Neither result qualifies the final packages for distribution.

- The full Cargo run completed with 3,170 passes, six failures and ten
  intentionally ignored tests, including benchmarks, stress and the separate
  h2spec gate. Two driver targets accounted for all failures. The CLI lost
  `--keep-native-tests` and the entry point still removed the requested
  bodies before build and run. The extended F0b check now requires E0301
  from check, build and run. Five workspace tests inherited TN_INCR_DIR.
  Their subprocesses now isolate cache overrides before applying each test's
  settings. The final driver rerun passed 96 tests with both parent overrides
  set, including every failed case. We reran affected targets after fixes,
  including 427 analysis and backend tests, and checked the WebSocket client.
  A single full run of the resulting revision remains a hosted requirement.
- The language corpus passed 2,719 cases. The tools workspace passed 169.
  The first project ran and all 116 editor tests ran with current and legacy
  SDK discovery. Existing VSIX archives passed structure checks for both hosts.
  The Windows archive also passed the language server startup test.
- The manager checks used the signed v0.0.1 SDK on Windows and Linux, including
  migration, tamper rejection, removal and builds at -O0 and -O2 with GC on
  and off. The v0.0.2 upgrade rehearsal belongs to I3.
- Distribution and manual checks passed 45 tests and verified 23,929 local
  references across 105 pages. The WebAssembly verifier accepted valid test
  signatures and rejected altered or mismatched files. The history, privacy,
  dependency and earlier packaging regressions passed 21 tests.
- Gitleaks reported 129 matches from the reviewed root and zero new findings.
  The independent repository privacy checks inspect the index and history.
- OSV checked 353 distinct coordinates across six sources. The only exclusion,
  OSV-2020-1611, concerns the omitted LibYAML emitter. The existing check
  validates its absence against both upstream coordinates. The npm audit
  reported zero alerts for 147 dependencies. The manager inventory verified
  checksums, license identifiers and notices for 72 Windows and 70 Linux crates.
  These automated checks do not establish the security of the implementation.
  No independent security audit has been performed. Avoid production use.

```yaml
spec_ref: "Phase 70 rev 1, status draft"
files_changed:
  - path: ".github/workflows/"
    why: "Consolidate the source checks behind a manual read-only workflow."
  - path: "scripts/phase70/"
    why: "Share local and hosted history, distribution and native checks."
  - path: "scripts/phase65/"
    why: "Include the offline verifier lockfile in the inventory."
  - path: "crates/"
    why: "Restore the native test option and resolve rustfmt and Clippy findings."
  - path: "manual/07-modules-packages.md"
    why: "Explain how to check native test bodies without executing them."
  - path: "docs/"
    why: "Record the plan, evidence and remaining approval steps."
invariants_preserved: [existing platform gates, signed legacy SDK, no publication]
spec_gaps_found: []
tests_added: [native test CLI parsing, history fingerprint and failure handling, verifier lockfile inventory]
commands_run:
  - cmd: "cargo test --workspace --locked --no-fail-fast"
    result: fail
    note: "Six failures in two targets. Both passed in the focused rerun below."
  - cmd: "cargo test --locked -p driver --bin tn --test f0b --test native_tests --test workspace_target"
    result: pass
    note: "96 passed with parent cache overrides set."
  - cmd: "cargo fmt --all -- --check"
    result: pass
  - cmd: "cargo clippy --workspace --locked --all-targets --all-features -- -D warnings"
    result: pass
  - cmd: "cargo check --workspace --locked --all-targets"
    result: pass
  - cmd: "cargo build --locked -p codegen-c"
    result: pass
  - cmd: "tn test tests"
    result: pass
  - cmd: "python -B scripts/phase70/distribution.py"
    result: pass
  - cmd: "python -B scripts/phase65/dependencies.py"
    result: pass
  - cmd: "python -B scripts/phase70/history.py"
    result: pass
  - cmd: "actionlint"
    result: pass
metrics_exceeded: []
open_risks: [recheck the hosted result for each SHA, final package qualification pending]
```
