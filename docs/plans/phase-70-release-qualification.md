# Phase 70 — v0.0.2 release qualification

> **Revision:** 1 · **Implementation status:** Done
>
> The [published research preview](../status/phase-70-i6.md) targets Windows x64 and Linux x86-64 with glibc.
> GitHub Releases is the only distribution channel. Keep the VSIX alongside
> the SDK. Follow the [security policy](../../SECURITY.md).

1. **I1 · Qualify the source revision.** Run the general compiler and tools
   suites, language corpus, editor tests, distribution and first-use tests,
   privacy and dependency checks. Keep the existing native platform gates.
   A hosted pass requires all jobs on the same commit. Neither a previous
   revision nor a locally linted workflow qualifies a new revision.
2. **I2 · Rebuild both distributions.** Start from the clean approved commit.
   Check reproducibility, platform imports, third-party notices and source
   obligations, including the native toolchains. Package both VSIX files.
3. **I3 · Qualify the actual packages.** Use disposable trust in clean guests.
   Check installation, upgrade from v0.0.1, rollback, removal, SDK and editor
   discovery and the signed VSIX handoff. Exercise GC and owned builds at
   -O0 and -O2. Record desktop and simulated tests separately.
4. **I4 · Prepare release notes and the manual.** Document migration, platform
   limits, experimental status and the absence of independent security review.
5. **I5 · Sign the approved revision and prepare the draft** only with explicit
   authorization. Bind the SSH tag, checksums, offline tag file, installers,
   compressed archives and VSIX files to the same revision.
6. **I6 · Publish and verify** only after approval. Check Pages, public
   downloads, online installation and artifact attestations.

Any change to the candidate requires renewed validation before signing.
See the [I1 source qualification](../status/phase-70.md), [I2 reproduction record](../status/phase-70-i2.md),
[I3 installation rehearsal](../status/phase-70-i3.md), [I4 release documentation](../status/phase-70-i4.md)
[I5 signed draft](../status/phase-70-i5.md) and [I6 public verification](../status/phase-70-i6.md).
