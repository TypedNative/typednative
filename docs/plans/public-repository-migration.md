# TypedNative repository migration

**Plan only.** Keep the original repository private, including its refs,
reports, releases, signing records and Actions history. The export begins at
`8eb83bb97628af13b73afb6ec501a87a703bb09b`. Its first tree is
`9d5a5dc07335584f0de65787ede21e5b1b517f99`. Earlier engineering records
retain their historical context. Do not fetch the original history into
the export.

## Rehearsal

1. Record the original repository numeric ID and visibility privately.
   Confirm administrator access, the backup and the proposed names. Keep the
   existing private remote and the offline export separate during rehearsal.
2. After approval create a new **private**, empty repository under the same
   owner, for example `TypedNative/typednative-staging`. Do not create a fork
   or use an importer. Verify its distinct ID. Allow only the reviewed
   export main branch. Never mirror refs, caches, secrets or Actions artifacts.
3. Keep Pages disabled and `TN_PUBLISH_PAGES=false`. Check privacy, licenses,
   links, the manual and the qualification workflow on the approved SHA.
   Documentation and the attestation guard intentionally use the final
   address. Do not follow those links as evidence of a staging run.
4. Build twice per platform using [Phase 64](../../scripts/phase64/README.md).
   Preserve verified.json, the two archives and their checksums. Repeat SDK
   installation checks. An unsigned candidate is for testing only.

## Address cutover after separate approval

Reserve a maintenance window. Stop pushes, deployments and CI triggers.
Check that the organization may reuse the name. Confirm the destination
and archive names are available before renaming anything.

1. Rename the original to a private archive name such as
   `TypedNative/typednative-history`. Keep it private. Update every old
   clone, automation and credential binding explicitly. Verify the archive
   URL resolves to the original numeric ID. Reusing a name removes the
   [old redirect](https://docs.github.com/en/repositories/creating-and-managing-repositories/renaming-a-repository).
2. Rename the staged repository to `TypedNative/typednative` while private.
   Check both repository IDs again, the new origin URL, root, branch tips
   and visibility. Ensure no old clone can push to the new address.
3. Restore only reviewed settings, topics, security alerts and Discussions.
   Recheck canonical URLs and all gates. Create a fresh signed tag and
   private draft using the [signing procedure](../status/phase-65.md).
   Verify all asset digests. The old draft and tag stay in the archive.
4. Require separate authorization before changing visibility or publishing.
   Once public, apply branch and tag protections, enable private vulnerability
   reporting, publish the approved release and verify downloads and
   attestations. Enable Pages only after explicit approval.

## Stop and rollback

If reuse is blocked, leave both repositories private. Do not delete either.
Before publication, move the staged repository back to its temporary name
if needed, restore the original name if available, repair remote URLs and
verify IDs and permissions before resuming writes. If the canonical address
cannot be reused, select another address and update links, badges, workflow
guards and verification examples before qualifying a new candidate.
