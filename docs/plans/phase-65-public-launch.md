# Phase 65 — Public Launch

> **Revision:** 1 · **Spec:** draft
> **Implementation status:** Partial — [evidence and pending work](../status/phase-65.md)

The release candidate inherits the platform requirements of Phase 64.
Each increment has an independent review and commit.

1. **Privacy.** Preserve existing history. Check the Git index for credential
   filenames, key material, common tokens and workstation paths. Review reachable
   history offline. Keep test vectors scoped to reviewed paths and contents.
2. **Licensing.** Retain MIT OR Apache-2.0 for original work. Include both
   licenses, attribution and applicable third-party terms in offline packages.
   Verify integrity, deterministic packaging and upgrades from earlier formats.
3. **Public documentation.** Prepare the README, security reporting, contribution
   guide and manual for visitors.
4. **Qualification.** Review visibility, logs, dependency advisories, hosted CI
   and the installed candidate on both platforms.
5. **Publication.** Authenticate checksums, sign, tag and publish approved assets.

The [migration plan](public-repository-migration.md) keeps the original
repository private. I1 and I2 do not authorize a visibility change or a release.
