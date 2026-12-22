# Phase 64 — Release Readiness

> **Revision:** 1 · **Spec:** draft
> **Implementation status:** Partial — [evidence and remaining gates](../status/phase-64.md)

## Scope

Qualify a versioned TypedNative distribution for Windows x64 MSVC and Linux
x86-64 glibc. Use LLVM with GC enabled and disabled at both -O0 and -O2.
A single increment does not certify the release or promote experimental APIs.

## I1 — Offline distribution

Ship the native compiler and pinned OpenSSL and c-ares sources, including
their license files. The installation must work without a checkout, network,
provider overrides or prebuilt provider caches. Host build tools and the
platform SDK remain prerequisites. Keep the existing explicit overrides for
development. A recognized installation must never silently substitute build
tree sources for a missing installed provider.

Require a deterministic inventory with per-file SHA-256, rejection of corrupt
or unexpected contents, and repeatable installation into an identical prefix.
Use a disposable prefix and fresh runtime cache. Compile, link and execute a
combined DNS, archive and crypto example in all eight cells. Rebuild with
each provider absent and require E0803 even with cached outputs. Restore the
provider and verify successful replay.

## I2 — Phase 63 release gate

Reconcile the nine acceptance criteria with I1–I10, separate public operations
from experiments, and automate the advertised surface, interoperability,
negative cases, ownership, integration and portable fallback in CI.

## I3 — Reproducible candidate

Freeze the revision, toolchain versions and metadata. Build from versioned
inputs, run the full suite, compare independent package inventories and record
any platform-specific differences before publishing checksums.

## I4 — Platform coverage

Close the outstanding Linux ownership and I/O matrices, native FMA checks,
hosted network and HTTP/2 conformance. Record exceptions explicitly.

## I5 — Release candidate

Validate installation, upgrade, removal and documented examples from the
actual candidate artifacts. Record platform results and known limitations.
Publish only after the preceding gates are reviewed.
