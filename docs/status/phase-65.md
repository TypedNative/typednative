# Phase 65 — Launch evidence

This repository starts at source snapshot `8eb83bb97628af13b73afb6ec501a87a703bb09b`.
Earlier status reports, benchmarks and abbreviated commit IDs describe
pre-export development. Those IDs are historical labels, not checkout
instructions. Prior CI runs, releases and signatures do not qualify this
history. Use the full revision from the new candidate report for each gate.
See the [migration plan](../plans/public-repository-migration.md).

## I1 — Privacy

Run `python -B scripts/phase65/privacy.py` after staging changes. Use
`--history` on a full clone to check distinct blobs and commit messages reachable
from HEAD. A finding prints a category and object ID. Inspect matching paths
locally with `git ls-files -s` or `git rev-list --objects HEAD`. Never paste
credentials into reports. Revoke confirmed credentials before cleanup.

The source export retained the snapshot tree, licenses and attributions
without importing ancestor objects, tags, CI refs or remote configuration.
Audit the entire new history and review any newly introduced refs separately.
The fixture list binds SHA-256 to repository paths for test keys, generators
and upstream OpenSSL examples. Review changes individually. Never deploy these keys.

This pattern check is supplemental. It does not inspect hidden refs, Actions logs,
external assets or encrypted payloads. Before making the repository public,
review prior reports, author addresses and hosted logs, and run a dedicated
secret scanner. Use a GitHub noreply address for future commits if desired.

```yaml
spec_ref: "Phase 65 rev 1 draft"
files_changed:
  - path: scripts/phase65
    why: offline index and history checks
  - path: .gitignore
    why: prevent accidental staging of local secrets
  - path: docs, projects/performance, tools/benchmarks
    why: track the phase and remove workstation identifiers
invariants_preserved: [history, test vectors]
spec_gaps_found: []
tests_added: [test_privacy.py]
commands_run:
  - {cmd: "python -B scripts/phase65/test_privacy.py", result: pass, note: null}
  - {cmd: "python -B scripts/phase65/privacy.py", result: pass, note: index}
metrics_exceeded: []
open_risks: [historical metadata, hosted logs]
```

## I2 — Distribution licenses

The SDK now carries LICENSE-MIT, LICENSE-APACHE and THIRD_PARTY_NOTICES.md.
The MIT attribution uses “TypedNative contributors”. Format 4 covers these
documents in the hashed inventory. Formats 2 and 3 are accepted for upgrades.
For each vendor change, review the upstream terms and update the inventory
with `python -B scripts/phase65/notices.py --write`. Review the resulting diff.
The inventory covers the 13 vendor directories and OpenSSL's bundled Perl tool.

The VSIX assembles the original terms, SDK notices and installed production
npm and host Cargo dependency licenses in LICENSE.txt. The release LSP uses
remapped paths. The Windows archive was inspected for build artifacts and
user paths. The previous package included 39 build cache files, now excluded.

Windows validation used an older SDK archive and a local development compiler.
The installed hello program passed with GC and without GC at O0 and O2.
Packaging regressions exercise Windows and Linux archive layouts with fixture
binaries. Native Linux execution, independent candidate builds, hosted CI,
external review of attribution and publication remain separate work.

```yaml
spec_ref: "Phase 65 rev 1 draft"
files_changed:
  - {path: "LICENSE-*, THIRD_PARTY_NOTICES.md, README.md, crates", why: licensing}
  - {path: "scripts/phase63, scripts/phase64", why: inventory and upgrade compatibility}
  - {path: "editors/vscode", why: extension notices and clean packaging}
  - {path: "scripts/phase65, .github/workflows", why: inventory drift checks}
invariants_preserved: [MIT OR Apache-2.0, old installation verification, Git history]
spec_gaps_found: []
tests_added: [missing documents, empty files, tampering, deterministic archives, VSIX contents]
commands_run:
  - {cmd: "python -B scripts/phase65/notices.py", result: pass, note: offline}
  - {cmd: "python -B scripts/phase63/test_distribution.py", result: pass, note: Windows}
  - {cmd: "python -B scripts/phase63/test_release.py", result: pass, note: Windows}
  - {cmd: "python -B scripts/phase64/test_reproduce.py", result: pass, note: fixture binaries}
  - {cmd: "python -B scripts/phase64/test_lifecycle.py", result: pass, note: Windows}
  - {cmd: "node scripts/verify-package.mjs", result: pass, note: win32-x64}
  - {cmd: "actionlint .github/workflows/phase65-inventory.yml", result: pass, note: local}
metrics_exceeded: []
open_risks: [hosted qualification, release signing]
```

## I3 — Public documentation

The README and manual share the compiled hello example. The Windows
x86-64 build before export ran it through `tn run` and a separate
optimized no-GC executable. The manual suite executed 16 programs with GC
and the marked hello program without GC at each of O0 and O2. The guided
course also passed its Windows verification, including native tests and a
package. See the [status chapter](../../manual/10-status.md) for the three
compiler cases checked separately.

Strict builds covered 36 HTML pages. Local preview checked 5,675 links and
assets and the simulated Pages configuration checked 5,360. Both passed.
These are local checks. Before public launch, confirm the private reporting
form with a non-maintainer account or establish a verified private alternative.
No contact address, release date or response deadline is assumed.

```yaml
spec_ref: "Phase 65 rev 1 draft"
files_changed:
  - {path: "README.md, CONTRIBUTING.md, SECURITY.md", why: visitor and reporting guidance}
  - {path: manual, why: align setup and compiler examples and verify public links}
  - {path: docs, why: correct historical citations and record evidence}
invariants_preserved: [compiler behavior, license choice, historical commits]
spec_gaps_found: []
tests_added: [README example parity, entry point links, reviewed source access]
commands_run:
  - {cmd: "cargo build --locked --release -p driver --bin tn", result: pass, note: Windows}
  - {cmd: "manual/examples/verify.ps1", result: pass, note: 34 executions}
  - {cmd: "manual/tutorial/verify.ps1", result: pass, note: TN_MANUAL_TN set to release build}
  - {cmd: "python manual/tools/test_site.py", result: pass, note: 11 tests}
  - {cmd: "python -m mkdocs build --strict", result: pass, note: local and Pages prefix}
  - {cmd: "python manual/tools/check_site.py target/manual-site", result: pass, note: local}
  - {cmd: "python manual/tools/check_site.py target/phase65-pages --base-path /typednative", result: pass, note: simulated}
metrics_exceeded: []
open_risks: [hosted checks, private contact availability]
```

## I4 — Candidate qualification

Use the [qualification workflow](../../.github/workflows/phase65-qualification.yml)
on a reviewed revision. A push to `ci/phase65` runs it without changing
the default branch or deploying Pages. The manual workflow also runs on push.
Validate both run conclusions and the exact Git SHA. Check the native FMA
probe, HTTP/2 conformance, ownership, release matrix and both SDK artifacts.
Skipped, cancelled or incomplete required jobs leave qualification open.
The public site requires separate opt-in after Pages setup.

Run `python -B scripts/phase65/dependencies.py` on a trusted checkout.
This sends public dependency names and versions or upstream commit IDs to OSV.
The report covers Cargo registries, npm, documentation requirements, cramjam,
GitHub Actions tags and selected native projects. A missing match provides
limited evidence, especially for native projects and floating action tags.
System toolchains, Unicode, CLDR and tzdb data still need separate review.
The first run flagged Brotli, serde_json, minimatch and LibYAML. The first
three were updated to 1.2.1, 1.0.157 and 11.0.21 (vsce only). The two
[OSV-2020-1611](https://osv.dev/vulnerability/OSV-2020-1611) matches refer to the same
LibYAML emitter. Only the parser subset is bundled. The exclusion is restricted
to the reviewed coordinates, source inventory and absence of the affected function.

Hosted checks exposed Clang warning compatibility, missing Linux math linkage,
Windows symlink privilege assumptions and overlapping release test directories.
On Windows a signaled channel or I/O event could leave the executor blocked
waiting for a pool callback. For a single ungrouped operation the executor now
waits directly on the event and optional cancellation handle. The regression
repeats the cross-thread wake and tests expiration and separate cancellation.

To qualify a clean native install, use Python 3.12+ in the native build shell
with the [Phase 64 prerequisites](../../scripts/phase64/README.md).

```sh
python -B scripts/phase65/sdk.py --out target/sdk-native
```

Use a fresh output directory. Add `--previous PATH` for the Phase 64 verified
archive directory to test upgrade, removal and clean install. On the Windows
cross-build host add `--qemu` and select a separate output directory to run
the glibc SDK on the existing Ubuntu image. Each installation checks binary I/O,
provider discovery, hello, archive/crypto and Brotli at O0 and O2 with and
without GC. The runner records a local passed.json only after successful removal.
These test artifacts are unsigned. They do not replace the two independent
builds required for a release.

```yaml
spec_ref: "Phase 65 rev 1 draft"
files_changed:
  - {path: crates/runtime-c, why: direct Windows wait and portable native tests}
  - {path: crates/driver/tests/os_links.rs, why: validate both Windows privilege outcomes}
  - {path: scripts/phase63, why: isolate integration test outputs}
  - {path: scripts/phase65, why: advisory and installed SDK checks}
  - {path: scripts/phase64, why: reuse upgrade and guest verification}
  - {path: .github/workflows, why: hosted qualification and optional Pages}
  - {path: "tools, editors/vscode, third_party/brotli", why: dependency updates}
invariants_preserved: [history, SDK format, GC and no-GC support]
spec_gaps_found: []
tests_added: [advisory coverage, emitter exclusion, installed Brotli matrix]
commands_run:
  - {cmd: "python -B scripts/phase65/dependencies.py", result: pass, note: 254 coordinates}
  - {cmd: "cargo test --manifest-path tools/Cargo.toml --workspace --locked --release", result: pass, note: 157 tests}
  - {cmd: "npm test", result: pass, note: 104 tests}
  - {cmd: "npm run package", result: pass, note: win32-x64}
  - {cmd: "actionlint", result: pass, note: local workflow validation}
metrics_exceeded: []
open_risks: [visibility, private security reporting, signed distribution]
```

## I5 — Local signing and public verification

The release target is `v0.0.1`. No tag was imported. Rebuild the SDKs and
verified.json from the approved export commit, sign their SHA256SUMS with
Minisign and bind its digest and the commit to a new SSH tag. Keep the
release unpublished until the tag and all assets have been verified.
No Authenticode signature is embedded. Publication is still pending.

From a trusted checkout containing these scripts and the signed tag, install
Python 3.11+, Git with SSH signing support, OpenSSH and Minisign (tested with
2.0.1). Compare the following public identities through an independent trusted
channel before relying on the checkout.

- Minisign Ed25519 `RWSYgwgQdy+SgqLTDNKNcG7Vb0jjK+2w+peYeb+6sNrTev9CjVIhoa2A`
- SSH Ed25519 `SHA256:iWpsF2ysoop0IkwXs2GZM6EZUuLlUBjcJ1hEtMf7V8A`

Place the two tar files, verified.json, SHA256SUMS and SHA256SUMS.minisig in
one directory. Keep the original bytes. After the new tag exists, compare
its target with the full revision approved for this release and run the
following from a trusted checkout before installation. The verifier checks
both signatures, all three digests and the report revision and tree.

```sh
revision=$(git rev-parse --verify 'refs/tags/v0.0.1^{commit}') || exit 1
python3 -B scripts/phase65/sign.py verify SDK_DIRECTORY v0.0.1 --revision "$revision"
```

For future candidates run [independent builds](../../scripts/phase64/README.md)
and the installation matrix first. Generate SHA256SUMS in binary-safe mode
with lowercase SHA-256, two spaces, basename and LF per line, in the order
verified.json, Windows tar, Linux tar. Review the full revision independently.
Use `sign.py sign` with the same arguments plus `--minisign-key` and
`--ssh-key` pointing outside the checkout. The local PowerShell wrapper
`scripts/phase65/sign-local.ps1 -Directory SDK_DIRECTORY -Tag TAG -Revision COMMIT`
uses the maintainer's preconfigured Windows DPAPI profile and Git for Windows.
Use only trusted binaries on PATH. Never run signing from an unreviewed tree.
Back up the encrypted keys and recovery credentials separately before release.
DPAPI depends on the Windows profile. A copy of DPAPI files alone is insufficient.
Anyone running as that user can potentially sign. A failed operation can leave
a detached signature or tag. Inspect these before retrying. Never replace a
published tag. Test with `python -B scripts/phase65/test_sign.py` in isolation.

After public release, dispatch [verification](../../.github/workflows/phase65-attest.yml)
on main with the signed tag and full commit. Only the second job receives
OIDC and attestation permissions. The custom predicate records signature and
digest verification for externally built archives and report. It does not
assert that GitHub hosted their original builds. Verify each file with

```sh
gh attestation verify FILE -R TypedNative/typednative --signer-workflow TypedNative/typednative/.github/workflows/phase65-attest.yml --predicate-type https://github.com/TypedNative/typednative/attestations/release-verification/v1
```

Hosted issuance remains untested until the repository and assets are public.
Review Actions history and artifacts before changing visibility.

## Export qualification

For the initial snapshot, both the Git and working tree Gitleaks scans
reported the same 129 matches. All matched previously reviewed lines.
The privacy check found no unreviewed key. Re-run on the release revision.
Never treat this baseline as an automatic exception list.

Run [independent builds and smoke checks](../../scripts/phase64/README.md)
and retain the revision-specific report with the candidate. Native Linux and
Windows-to-glibc builds are compared within each toolchain. Hosted evidence
must come from the destination repository. Record the new run URLs only
after they exist.
