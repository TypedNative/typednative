# Phase 63 — Archives and Cryptography

> **Revision:** 1 · **Spec:** draft
> **Implementation status:** Done (with recorded deferrals) — [status, evidence and work allocation](../status/phase-63.md)

## 1. Objective and boundary

Provide bounded compression and authenticated encryption for files, messages
and existing byte streams. Keep binary conversion in the existing layers.
Use the LLVM hosted targets Windows x64 and Linux x86-64 with glibc.
Estimate by increments in the [delivery plan](../status/phase-63.md).
The proposed release minimum and the complete stable surface have separate
acceptance criteria. Dates do not imply readiness.

Retain [Phase 37](phase-37-relocation-generated-type-ops.md) for moves and
destructors, [49](phase-49-ffi-native-abi.md) for native boundaries,
[50 §6.3](phase-50-core-standard-library.md) for I/O and encoding,
[51 §§2.1–2.4 and 2.24](phase-51-os-filesystem-process-library.md) for authority,
short operations and runtime fragments, and [60](phase-60-text-encodings.md)
for codec behavior. The public library contract adds no new syntax,
implicit conversion, compiler attribute, public ABI or C backend work.
The [I10 source checker](../status/phase-63-i10.md) is a separate experiment. Existing callers and HTTP wire behavior remain valid.

## 2. Decision Matrix

CLOSED fixes an outcome within this draft. OPEN blocks only the indicated
increment until its owner records the decision and a reference test.
Examples use proposed spellings. No example implies a shipped symbol.

| ID | State | Decision, source and rationale | Rules |
|---|---|---|---|
| D1 | CLOSED | Extend Phase 50 byte protocols and conversions. A separate binary module would duplicate buffering and EOF handling. | P63.1 |
| D2 | CLOSED | One public `std.archive` with distinct byte formats and containers. Phase 51 directory authority governs extraction. | P63.2–4 |
| D3 | CLOSED | A movable opaque owner keeps key bytes at one address. Phase 37 moves alone give no erasure guarantee. | P63.5 |
| D4 | CLOSED | Follow the [AEAD interface](https://www.rfc-editor.org/rfc/rfc5116.html) for whole messages. Authentication precedes plaintext delivery. | P63.6 |
| D5 | CLOSED | Keep password verification separate from general key derivation. Reuse the OS random source and the offline provider. | P63.5–7 |
| D6 | CONSTRAINED | Internal codecs and providers can vary subject to wire compatibility, limits, deterministic errors and Phase 51 linking. | P63.2–8 |
| D7 | CLOSED | [GZip accounting](../work/63-D7.md) and ABI limits tested. New codecs require their own budgets. | P63.3 |
| D8 | CLOSED | [Generated keys and AES-256-GCM v1](../work/63-D8.md) with process-local nonce reservations and no key import or export. | P63.5–6 |
| D9 | CONSTRAINED | I7 uses libsodium secretstream with caller-preserved message boundaries and explicit finalization. No custom transport framing. Typed compression and compiler experiments have separate checks. | P63.9 |

## 3. Data model and interfaces

<a id="P63.1"></a>

**Binary operations.** `core.encoding` owns `ByteOrder { Little, Big }` and
allocation-free byte conversions. `core.io` owns reader and writer completion
using `read_exact` and `write_all`. `alloc.io` supplies reusable buffers.
Integer widths 16, 32 and 64 use explicit byte order. Signed values use
two's complement. Floating-point conversions preserve bit patterns.
Unsigned varints use shortest-form unsigned LEB128. Signed values use ZigZag
followed by the same encoding. Reject overlong, overflowing or truncated
encodings. Preserve provider errors and distinguish EOF from zero write progress.
The first increment covers a single 32-bit read.

<a id="P63.2"></a>

**Byte formats.** `Compression { Deflate, Zlib, Gzip, Zstd, Lz4 }` selects
raw DEFLATE, zlib wrapping, gzip, a Zstandard frame or an LZ4 frame respectively.
ZIP is a container with named entries. Never guess another format on failure.
A byte operation consumes a borrowed slice and returns owned bytes on success.
A streaming adapter borrows its reader or writer and reports progress.
A terminal failure releases native state. Finalization must report errors.
A zero-length input to the compressor produces a valid encoding of empty data.
An empty encoded input is truncated. The single-member decoder rejects trailing
input including another member. HTTP retains its own existing framing rules.

<a id="P63.3"></a>

**Limits.** A default call and a call with explicit options use the same
checks. `Limits` contains finite `u64` budgets for total output, working memory,
entries and per-entry output. A builder overrides one field at a time.
Check requested sizes, conversions to host widths and running sums before
allocation, expansion or writes. Charge codec state, scratch, dictionaries,
windows and internal metadata to working memory. Charge returned bytes to
output. Reject an unsupported budget before decoding if it cannot be enforced.
Validate actual output independently of declared lengths. At the exact limit,
confirm end of stream, size and all required checksums without publishing an
extra byte. A successful bounded copy alone cannot prove completion.
A short read is progress. Zero on a nonempty read before a required trailer
is truncation. Stop on cancellation or deadline without resetting either
between chunks. Streaming destinations may retain a reported prefix on error.

<a id="P63.4"></a>

**ZIP.** Support stored and raw DEFLATE entries. Reject unsupported methods,
encrypted entries and unsupported size extensions before publishing files.
Check directory records against local entries, offsets, data bounds, sizes
and CRC. Extract relative to an explicit `fs.Dir`. Reject absolute paths,
drive prefixes, traversal, NUL, alternate streams, ambiguous platform names,
duplicate destinations, links and reparse points. Use confined operations
throughout, including parent traversal and final publication. Default to
exclusive creation. Verify each temporary entry before publishing it.
On failure remove only the current temporary output and report completed
entries. Never silently overwrite or roll back unrelated data.

<a id="P63.5"></a>

**Secrets.** `Key` is a movable, noncopyable owner of provider storage with
a fixed payload address. Moving transfers the handle and invalidates the
source. No implicit clone, dereference to raw bytes, formatting of contents,
serialization, reflection of key bytes or logging of secrets. A failed
constructor cleans partially acquired storage. Each successful owner releases
its native resource exactly once through deterministic drop in both memory
modes, including early returns. Explicitly clear owned sensitive buffers
before releasing them using [provider cleanup](https://docs.openssl.org/3.5/man3/OPENSSL_malloc/).
This guarantee covers the owned buffers only. It excludes caller copies,
registers and spills. Compare fixed-length secret data with a
[content-independent primitive](https://docs.openssl.org/3.5/man3/CRYPTO_memcmp/).
Generate keys with the OS random source. Entropy failure aborts the operation.
Seeded test randomness cannot substitute for it.

<a id="P63.6"></a>

**Authenticated messages.** One-shot `Key.encrypt` accepts plaintext and
optional associated data. It returns a typed sealed message with the
algorithm, nonce, ciphertext and authentication tag. `Key.decrypt` takes that
message and matching associated data. Bind metadata to the authenticated
operation. The high-level API manages nonce uniqueness per key. No public
nonce override on that path. Reject incompatible keys, malformed lengths and
unknown algorithms. Keep intermediate plaintext private until
[final verification](https://docs.openssl.org/3.5/man3/EVP_EncryptInit/) succeeds.
On failure wipe it and return one authentication error for failed verification.
No callback, reader, file, log or decompressor receives unverified bytes.
Compression is an explicit, separate operation. Never turn it on automatically
for secret data mixed with external input. See [RFC 8725 §3.6](https://www.rfc-editor.org/rfc/rfc8725.html#section-3.6).

<a id="P63.7"></a>

**Hashing and credentials.** Incremental and one-shot hashes agree for any
chunking. Hash and MAC are distinct operations. Verify passwords using a
password record with algorithm, salt, parameters and digest. Validate resource
bounds before allocation. Use Argon2id for new password records and allow
PBKDF2 for explicit compatibility. Keep HKDF and explicit PBKDF2 derivation
separate from password verification. Distinguish signing and agreement keys.
Private key export requires explicit authorization by the caller.

<a id="P63.8"></a>

**Integration.** Detect module identity through resolution. Each runtime
fragment has its own cache identity covering source, dependencies, target,
options and provider version. Programs without these imports gain no new
libraries. Crypto alone links libcrypto without activating TLS. TLS plus
crypto resolves libcrypto once. Archive plus HTTP resolves each shared
codec symbol once. Verify cold and warm builds and dependency invalidation.
Only share internal primitives whose ownership, timing and error contracts
match. Never expose provider pointers through the public API.

<a id="P63.9"></a>

**Later work.** Byte codecs stand alone. Typed storage must round-trip bit
patterns including signed zero and NaN payloads. Never reinterpret owners,
addresses or handles as serializable bytes. A compressed element cannot yield
a reference to a nonexistent object. Preserve the ordinary reduction order
unless a caller explicitly permits reassociation. Test bitwise storage fidelity
separately from numeric equivalence. Authenticated streaming must reject
reordering, duplication, removal, metadata tampering and truncation before
claiming completion. No custom stream protocol in this revision.

## 4. Caller examples and worked path

Proposed call sites inside a fallible function with borrowed `bytes` and
`plain` and a caller-owned `key` of type `crypto.Key`. The snippets use
pseudocode for error propagation and caller-defined handlers.

```typescript
import std.archive;
import std.crypto;

let packed = try archive.compress(bytes, .Gzip);
let limits = archive.Limits.default().max_output_bytes(1048576);
let unpacked = try archive.decompress(packed, .Gzip, limits);

let message = try key.encrypt(plain);
match (key.decrypt(message)) {
    Ok(data) => consume(data),
    Err(.AuthenticationFailed) => reject_message(),
    Err(other) => report_error(other),
}
```

Example through the pipeline. A caller imports `std.archive` and selects
`.Gzip` with an output limit of 3. Resolution finds the module and enum.
Type checking borrows the source. MIR tracks the result and cleanup on
both exits. LLVM calls the linked archive fragment. The driver selects
the provider independently of HTTP. Decoding a valid member containing
`abc` returns exactly three bytes after trailer validation. A fourth byte
yields `OutputLimit`. A missing trailer yields `Truncated` even at three
bytes. Both failures release the decoder and expose no owned result.

## 5. Diagnostics and conformance

Runtime failures are typed results. Invalid programs retain diagnostics of
the owning phase at the offending expression. The library allocates no new compiler diagnostic codes.
E3213 belongs to the experimental I10 source checker. The names below describe required distinctions.

| Scenario | Observable result | Test |
|---|---|---|
| Short input, zero-progress write, provider error | UnexpectedEof, WriteZero or original cause | T1 chunks and boundary widths |
| Wrong wrapper, missing trailer, checksum mismatch | InvalidFormat, Truncated, Integrity | T2 independent encoded fixtures |
| Total, entry count, individual bytes, memory | OutputLimit, EntryLimit, EntrySizeLimit, MemoryLimit | T3 below, equal, above and overflow |
| Unsafe path, collision or unsupported method | InvalidPath, AlreadyExists, Unsupported | T4 confined directory with external sentinel |
| Use after key move, implicit copy or serialization | Compile-fail with expected source location | T5 ownership and disclosure |
| Entropy failure, wrong tag, key or associated data | RandomFailure or AuthenticationFailed, no output | T6 known answers and modified inputs |
| Password cost outside policy | InvalidParameters before expensive work | T7 reference records and bounds |
| Missing required provider | Explicit build or initialization failure | T8 link combinations and cache replay |
| Deadline or cancellation | Original termination cause, cleanup exactly once | T9 partial I/O and early return |

## 6. Acceptance

The release candidate must pass the [release checklist](../status/phase-63.md#release-gate)
for every advertised operation. Stable completion additionally requires all
P0 increments, documented APIs and defaults, independent vectors, negative
and boundary tests, and no regressions across the four LLVM profiles on
both targets. Performance claims require the same inputs, hardware and
settings. Experimental and research work remains opt-in outside this contract.
