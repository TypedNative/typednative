# Phase 70 · I6 public verification

[TypedNative v0.0.2 Developer Preview](https://github.com/TypedNative/typednative/releases/tag/v0.0.2)
was published as a GitHub prerelease on 2026-12-24 UTC. It is a research
project co-developed with AI. No independent security audit has validated
the standard library. Do not use it in production.

## Release identity

| Item | Verified value |
| --- | --- |
| Release ID | `496682673` |
| Source | [`acc2c141b1f9f74a44164c6d574f3861b7e2c953`](https://github.com/TypedNative/typednative/commit/acc2c141b1f9f74a44164c6d574f3861b7e2c953) |
| Annotated SSH tag | `9fbd7e01c5bfb23b688bdc5bc1dfee53e61bfdbb`, GitHub verification valid |
| Main at publication | `c8405db6774e8d25c75ae098c5bae93c42555a91` |
| Anonymous downloads | 17/17, 154,828,494 bytes |
| Detached Minisign signatures | 8/8 |
| GitHub release verification attestations | 7/7 subjects |

The public tag is the object exported in [I5](phase-70-i5.md).
The [qualified inventory](phase-70-acc2c14.json) pins the eight files.
All 17 downloads, including detached signatures and the offline tag,
matched the signed draft by name, size and SHA-256. GitHub-generated
source archives are outside this inventory.

The [attestation workflow](https://github.com/TypedNative/typednative/actions/runs/51684555206)
verified the SDKs, installers, VSIX files and `verified.json`. This
predicate records release verification. It does not attest that GitHub
built the binaries. GitHub CLI verified the signer workflow, predicate
type and digest for each file. The signed predicates also identified
`v0.0.2` and the exact qualified source commit.

## Public installation

| Host | Bundled toolchain | GC -O0 / -O2 | Owned -O0 / -O2 |
| --- | --- | --- | --- |
| Windows x64, temporary user profile on a developer machine | LLVM-MinGW | Pass / pass | Pass / pass |
| Ubuntu 24.04.5 x86-64, glibc 2.39, QEMU WHPX | Zig | Pass / pass | Pass / pass |

Both installers used the public release with `install --version v0.0.2`,
a fresh prefix and `--no-path`. Neither used an offline SDK archive.
The Linux guest used QEMU user networking. Both checked the installed
version, ran doctor, initialized and checked a project, ran the greeting
in all four modes, passed the starter test and removed the installation.
The [clean Windows Server Core run](phase-70-i3.md#signed-windows-guest-replay)
tested the same signed SDK offline, including migration and rollback.

The [manual workflow](https://github.com/TypedNative/typednative/actions/runs/51684467649)
deployed the [public manual](https://typednative.github.io/typednative/).
The [verification page](https://typednative.github.io/typednative/verify.html)
passed 12 file selection and drag-and-drop checks under Node using the
public installer and VSIX pairs. Cases included missing, mixed, duplicate,
renamed and modified inputs.

## Repeat verification

Use a trusted checkout with the signed tag. Follow the
[I5 instructions](phase-70-i5.md#repeat-verification) with a directory
containing only the 17 published assets. For each of the seven subjects,
replace `FILE` with the downloaded filename and inspect the signed tag
and revision in the JSON result.

```sh
gh attestation verify FILE -R TypedNative/typednative --signer-workflow TypedNative/typednative/.github/workflows/phase65-attest.yml --predicate-type https://github.com/TypedNative/typednative/attestations/release-verification/v1 --format json
```

## Engineering record

```yaml
spec_ref: "Phase 70 rev 1, I6"
files_changed:
  - path: "README.md, RELEASE_NOTES.md, manual/ (including walkthrough tests), editors/vscode/README.md, .github/badges/preview.svg"
    why: "Point new users to the published preview and keep legacy setup discoverable."
  - path: "docs/"
    why: "Record the published release and verification results."
invariants_preserved: [signed revision, annotated tag, exact asset bytes, research warning]
spec_gaps_found: []
tests_added: [public download and installer validation]
commands_run:
  - cmd: "scripts/phase70/verify_signed.py on anonymous downloads"
    result: pass
  - cmd: "gh attestation verify for each subject"
    result: pass
  - cmd: "Online setup and first project in four modes on Windows and Ubuntu"
    result: pass
  - cmd: "Public verifier with production signatures and negative cases"
    result: pass
metrics_exceeded: []
open_risks: [independent security review]
```
