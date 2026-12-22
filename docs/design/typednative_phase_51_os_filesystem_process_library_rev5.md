# TypedNative Design — Phase 51

## OS, Filesystem, Process & Composable I/O Library

**Status:** Normative design — Revision 5 (Phase 51 MVP freeze, error-composition + confinement hardening)  
**Scope:** OS authority, project paths, filesystem confinement, resource-bound I/O, byte streams, incremental encoding, positioned/concurrent I/O, process lifecycle, effects, cancellation and staged implementation.  
**Baseline:** Phase 50 Core Standard Library design; existing ownership, `trusted`, generic extensions, Layer C, lifecycle, and async/parallel designs.

**Consumer alignment (`P50-09`):** §2/§2.1/§6 record the resolved Phase 50 §6.3 ownership — `core.io`/`core.encoding` are allocation-free, `IoBuffer`/`IoBufferMut`/`IoWriteRegion` and the owned-buffer machinery live in `alloc.io`, `std` providers implement (never fork) the shared protocols, and the associated-error spelling is the interface type parameter (`Reader<E>`/`DecodeCodec<E,D>`). This docs-only alignment supersedes the rev-5 §2 module listing that placed those buffers under `core.io`; the revision number is unchanged (Phase 51 is not a frozen specification).

> **Central rule:** OS authority is explicit and composable. A resource captures the I/O authority and backend used to create it. Path resolution, filesystem authority, byte transport, encoding, buffering, cursor state and scheduling are independent concerns.
>
> 
> **Design status legend:** **Normative** = frozen semantic contract for the Phase 51 MVP. **Illustrative** = syntax/API sketch whose exact parser/API spelling may still be refined without changing the frozen semantics. **Deferred** = explicitly outside the MVP.

## Contents

1. Goals and non-goals
2. Architecture, error composition and module placement
3. Authority, providers, I/O lifecycle and target capabilities
4. Project paths, filesystem capabilities and open options
5. Filesystem confinement, security backends, paths and handles
6. Fundamental byte I/O
   - `ByteLimit`
   - borrowed `Reader` / `Writer`
   - owned `IoBuffer` / `IoBufferMut`
   - completion helpers
   - `ReadAt` / `WriteAt`
   - vectored I/O
   - static/dynamic dispatch
   - optimized `copy_to`
7. One-shot filesystem helpers
8. Codecs and fluent decode/encode adapters
9. Concurrency and memory disjointness
10. `task_scope` failure and settlement
11. Effect boundary: `task_scope` vs `parallel`
12. Examples
13. Process creation and lifecycle
14. MVP and deferred facilities
15. Correctness and regression tests
16. Cross-phase changes
17. Freeze contract, required dependencies and security gates
18. Non-normative design research notes

## Core contracts at a glance

```text
Authority              FsRoot / Dir / ProcessAuthority
Location               Path / PathSlice
File configuration     OpenOptions
Cursor byte I/O        Reader / Writer
Positioned byte I/O    ReadAt / WriteAt
Borrowed I/O memory    Slice<u8>
Owned I/O memory       IoBuffer / IoBufferMut
Uninitialized capacity IoWriteRegion
Allocating bounds      ByteLimit
Errors                  Result<T,E> + map_error(...)
I/O execution          resource-bound IoProvider
I/O lifecycle          Submitted → terminal settlement
I/O concurrency        task_scope
CPU parallelism        parallel / parallel for
Text/binary transforms Decoder / Encoder
Processes              Command / ProcessLifetimePolicy
```

---

# 1. Goals and non-goals

## 1.1 Goals

1. Keep OS authority out of invisible process-global service locators.
2. Let libraries receive only the filesystem, process or environment authority they need.
3. Provide one family of filesystem operations for configured paths, roots and subdirectories, without `read_root_file`/`read_scoped_file` variants.
4. Keep `Path` distinct from UTF-8 `String`; preserve native path representation.
5. Make byte I/O minimal and reusable across files, pipes, sockets and in-memory streams, with both caller-borrowed and operation-owned buffer paths.
6. Compose buffering, codecs, positional access, vectored access, optimized transfer and runtime I/O backends without duplicating every operation as `sync`/`async` APIs.
7. Support safe completion-based I/O (`io_uring`/IOCP-class backends), concurrent positioned I/O, explicit memory disjointness and structured task lifetime.
8. Give process creation an explicit authority and a structured execution path with portable cleanup semantics.
9. Make allocating/read-all operations explicitly bounded unless the caller deliberately requests an unlimited operation.
10. Preserve the same portable I/O semantics across threaded, evented, completion-based and test providers; backend choice may change performance and scheduling, not correctness.
11. Keep the MVP small and identify advanced facilities separately.

## 1.2 Non-goals for Revision 5

- Implementing every native OS syscall or mirroring libc.
- Promising that arbitrary child processes are sandboxed by the parent's `FsRoot`.
- Treating `Dir` relative operations as sufficient confinement without preventing symlink/reparse-point escapes.
- Embedding an application-global `IoProvider.current()` for convenience.
- Creating a second `AsyncReader`/`AsyncWriter` hierarchy.
- Implementing mmap, filesystem watchers, ACLs, all native process options or a comprehensive sandbox profile in the MVP.
- Replacing existing `task_scope`/`parallel` mechanisms with a separate I/O scheduler language.

---

# 2. Architecture, error composition and module placement

```text
compiler / language mechanisms
    ├── read / write / move / trusted
    ├── borrow + disjoint-region analysis
    ├── effects and suspension tracking
    ├── task_scope / parallel
    └── target capability predicates
                │
                ▼
core.io         core.encoding
    │              │
    ▼              ▼
alloc.io        alloc.encoding
    │              │
    └──────┬───────┘
           ▼
std.fs / std.process / std.env / std.os
           │
           ▼
    resource-bound IoProvider
           │
           ▼
      platform backend
```

**Normative:** The `core.io`/`core.encoding` contracts are now owned by **Phase 50** (§6.3, `P50-09` Revision 8), together with their `alloc.io`/`alloc.encoding` companions. `core.io`/`core.encoding` are **allocation-free** (borrowed protocols, `ByteLimit`, completion algorithms, codec protocols); `IoBuffer`/`IoBufferMut`/`IoWriteRegion` and the owned-buffer/allocating machinery belong to **`alloc.io`**/`alloc.encoding` (matching `core → alloc → std`; a `core` unit referencing an `alloc`-owned backing buffer is E5001). Phase 51 supplies OS-backed implementations and authority/lifecycle semantics; it must not fork the same protocols inside `std.fs` — `std` providers implement the shared protocols.

Suggested modules:

```text
core.io
    Reader, Writer, ReadAt, WriteAt
    ByteLimit
    Flush (optional), read_exact, write_all
    read_at_exact, write_at_all, copy_into
    default vectored operations

core.encoding
    DecodeCodec, EncodeCodec
    DecodeStep, EncodeStep
    codec input/output-domain contracts

alloc.io
    IoBuffer, IoBufferMut, IoWriteRegion
    ReadBuffer, WriteBuffer, buffer error/progress values
    BufReader, BufWriter, read_to_end
    copy_to / optimized transfer fallback

alloc.encoding
    Decoder<R,C>, Encoder<W,C>
    built-in codec adapters and fluent extensions

std.fs
    FileSystem, FsScope, FsRoot, Dir, File
    Path, PathSlice, Metadata, FileType
    OpenOptions
    receiver-based open/read/write helpers

std.process
    ProcessAuthority, Command, ChildProcess
    ProcessLifetimePolicy, ProcessOutput
    ProcessId, ExitStatus, Stdio

std.env
    EnvironmentView, Arguments

std.os
    native handle conversion and platform-specific facilities
```

`std` may expose convenient import paths/reexports without violating the underlying dependency direction `core → alloc → std`.

## 2.1 Explicit `Result` error composition

Phase 51 APIs compose many independent error domains:

```text
FsError
IoError
DecodeError
ProcessError
application-specific errors
```

TypedNative does not use hidden exception conversion or arbitrary implicit error widening to combine them.

**Normative associated-error spelling (Phase 50 §6.3.3, `P50-09`).** An I/O or codec implementer's error domain is carried by an **interface type parameter**, not an associated type: `Reader<E>`, `Writer<E>`, `ReadAt<E>`, `WriteAt<E>`, `Flush<E>`, `DecodeCodec<E,D>`, `EncodeCodec<E,D>`, with the canonical `IoError`/`DecodeError`/`EncodeError` enums. Associated types (`type Error`, `type OutputDomain`) remain out of scope in frozen Phase 24/27; the associated-type spelling is the recorded long-term residual (Phase 50 `P50-09-R1`). Cross-domain composition is explicit only via `Result.map_error`.

**Normative cross-phase requirement:** `Result<T,E>` provides an explicit `map_error` transformation:

```tn
extension<T, E> Result<T, E> {
    function map_error<E2>(
        move self,
        mapper: function(move E) -> E2,
    ) -> Result<T, E2>
}
```

The operation preserves the success payload and transforms only the residual/error payload:

```text
.Ok(value)
    → .Ok(value)

.Err(error)
    → .Err(mapper(error))
```

`map_error` is zero-semantic-overhead composition; monomorphized implementations should normally lower to the same control flow as constructing the destination error variant directly.

Example:

```tn
enum LoadError {
    Fs(FsError),
    Decode(DecodeError),
}

function load_config(
    fs: read FsScope,
    path: read PathSlice,
) -> Result<Config, LoadError> {
    let bytes =
        try fs
            .read_file(path, .limited(4 * 1024 * 1024))
            .map_error(.Fs)
        else return

    let config =
        try decode_config(bytes)
            .map_error(.Decode)
        else return

    return config
}
```

Here `.Fs` and `.Decode` are contextual enum-variant constructors when they satisfy the required mapper type. The fully explicit equivalent remains valid:

```tn
.map_error(|error| LoadError.Fs(error))
```

The propagation rule remains intentionally narrow:

```text
try operation() else return
```

propagates the residual **after** any explicitly requested transformation. `else return` does not itself search for arbitrary conversion paths.

Therefore:

```tn
try operation()
    .map_error(.Network)
else return
```

means:

```text
transform ErrorA → AppError.Network(ErrorA)
then propagate AppError unchanged
```

This separation keeps the control-flow construct simple:

```text
try ... else
    success/residual extraction

map_error(...)
    explicit residual type transformation
```

No `throw`, implicit exception hierarchy, global `From<E>` search or structural error-union inference is introduced by Phase 51.

---

# 3. Authority and runtime I/O model (51A)

## 3.1 `ProcessContext` is a bootstrap boundary

**Normative:** The runtime may provide `ProcessContext` to the application entry point. It is not the normal argument type for reusable libraries, nor an implicit global.

**Illustrative:**

```tn
function main(ctx: ProcessContext) -> Result<void, MainError> {
    let fs =
        try ctx.filesystem.open_project_root()
        else return

    let processes = ctx.process
    let env = ctx.environment.view()

    try run_application(fs, processes, env)
    else return
}

function run_application(
    fs: FsRoot,
    processes: ProcessAuthority,
    env: EnvironmentView
) -> Result<void, AppError> {
    // Receive only required authority.
}
```

Rules:

- `ProcessContext` exposes the bootstrap capabilities granted by the host/runtime.
- Library APIs must take the smallest relevant authority, not the entire context.
- A lint should flag forwarding `ProcessContext` through non-bootstrap library APIs; this is not a type-system prohibition.
- `args`, environment, cwd, executable location, filesystem authority and process-spawn authority are separate concepts.
- Module imports do not execute runtime initialization.

## 3.2 Capture authority at resource creation

**Normative:** `FileSystemAuthority` or a supplied filesystem root is associated with an `IoProvider`. A new `FsRoot`, `Dir`, `File`, pipe or child-process stream inherits the backend/authority required for its operation. Calls do not rediscover the backend through a global service locator.

```text
ProcessContext
    ├── FileSystemAuthority ── IoProvider
    │        └── FsRoot ── Dir ── File
    ├── ProcessAuthority ───── IoProvider
    │        └── ChildProcess ── Pipe
    └── EnvironmentView
```

**Semantic, not physical, representation guarantee:** An implementation may store a provider reference, a statically specialized backend, an index into an owned runtime table or a backend-specific handle. It need not place another pointer into every `File`. Provider state must outlive every resource and outstanding operation depending on it.

```text
forbidden: file.read() → IoProvider.current()
required:  file.read() → resource-bound provider
```

A resource may be transferred to another task only when its value and backend satisfy applicable `ThreadTransferable`/`ThreadShareable` contracts. `read self` alone does **not** grant cross-thread safety.

## 3.3 Static effects versus runtime dispatch

The external API need not change when `ThreadedIo`, `EventedIo`, `UringIo` or `IocpIo` is selected. The compiler must nevertheless receive a **conservative static effect contract** for calls that may suspend or execute opaque I/O. Runtime backend selection cannot silently change borrow legality.

For MVP, OS-backed reader/writer operations carry the applicable `MaySuspend` and `OpaqueIO` effect summary even if one particular backend sometimes completes without suspension. Specialized non-suspending implementations may be considered later if they expose distinct *effect contracts* rather than silently changing semantics.

Borrow and ownership obligations for pending I/O follow the single lifecycle contract in **§3.4**. Backend selection must not weaken that lifecycle.

## 3.4 I/O operation lifecycle and cancellation

All potentially pending provider operations use one normative lifecycle model:

```text
                      ┌──────────────→ Completed
                      │
Submitted ────────────┼──────────────→ Failed
                      │
                      └→ CancelRequested
                              │
                              ├────────→ Cancelled
                              ├────────→ Completed
                              └────────→ Failed
```

Terminal states are:

```text
Completed
Failed
Cancelled
```

`CancelRequested` is **not** terminal.

**Central rule:**

> Cancellation is a request, not a completed state.

Normative invariants:

1. Requesting cancellation does not invalidate resources, borrows, handles or memory still owned/used by the pending operation.
2. Ordinary completion may win a cancellation race. If completion succeeds or fails normally before cancellation is acknowledged, that result is semantically real.
3. `Cancelled` may be reported only after the provider can guarantee that the operation has entered the provider-defined cancelled terminal state.
4. Completed side effects are not rolled back merely because cancellation was requested.
5. Partial progress that the provider can prove occurred before a terminal state must be preserved in the terminal result when the operation contract supports progress reporting.
6. Borrowed memory remains borrowed until terminal settlement guarantees the provider/kernel can no longer access it.
7. A moved `IoBuffer` remains owned by the pending operation/provider until terminal settlement. The awaiting task may stop executing without making that memory available to its former owner.
8. Provider/resource leases required by an in-flight operation remain valid until terminal settlement.
9. Structured concurrency may impose additional settlement requirements for externally visible side effects before the enclosing scope is considered complete.
10. A separate explicitly detached API may transfer settlement responsibility; ordinary task cancellation does not imply detachment.

Memory ownership during a pending operation is therefore:

```text
borrowed Slice<u8>
    caller remains owner
    operation holds borrow until terminal settlement

move IoBuffer
    operation/provider becomes temporary owner
    original caller cannot access B
    terminal settlement returns/reclaims/drops/recycles B
```

All later sections refer to this lifecycle rather than redefining logical-versus-physical cancellation independently.

## 3.5 Provider-neutral execution semantics

The selected `IoProvider` may change:

```text
thread usage
event-loop strategy
submission batching
syscall choice
completion latency
cancellation acknowledgement latency
buffer registration/pooling
native transfer fast paths
```

but it must not silently change the portable semantics of the operation.

For the same resource/API contract, backend choice must preserve:

```text
borrow and ownership requirements
cursor ordering
EOF meaning
partial-progress accounting
initialized-buffer accounting
absolute `ReadAt` / `WriteAt` semantics
error/result ownership
structured cleanup obligations
static effect guarantees
```

A threaded provider, evented provider, io_uring-class provider, IOCP-class provider and deterministic/test provider may differ in performance and supported optional capabilities, but portable source code does not switch to `ThreadedFile`, `UringFile`, `IocpFile`, etc.

Unsupported optional capabilities are reported through the target/provider capability contract; they are not emulated by changing the meaning of an existing operation.

This preserves the architecture:

```text
same source-level resource/API
            │
            ▼
    resource-bound IoProvider
            │
    ┌───────┼────────┬──────────┐
    ▼       ▼        ▼          ▼
 threaded  evented  io_uring   IOCP
```

The provider remains explicit through resource creation rather than being passed to every I/O call or rediscovered through an ambient global.


## 3.6 Target capabilities

Portable availability is target-dependent:

```text
Target.has_filesystem
Target.has_secure_fs_root
Target.has_process_spawn
Target.has_positioned_io
Target.has_threaded_io
Target.has_required_atomics
```

The exact set and spelling of compiler-known target predicates remain subject to the target-capability registry. Unsupported operations must fail at compile time when statically known, or return a documented runtime unsupported result where capability is dynamically provided.

---

# 4. Project path scopes versus OS authority

## 4.1 Build-defined `scope_path`

**Normative:** A project/build configuration may declare named path scopes. They are **path values**, not additional filesystem methods or grants of authority.

Illustrative project JSON:

```json
{
  "scope_path": {
    "assets": "./assets/models",
    "config": "./config",
    "cache": "./.cache"
  }
}
```

The build exposes these through the project's configured/generated namespace (exact import/bootstrap spelling remains a build-system decision):

```tn
let model_path = path_join(project.paths.assets, "car.glb")
let config_path = path_join(project.paths.config, "app.json")
```

Rules:

- `project.paths.assets` is a path descriptor; it is **not** an implicit `FsRoot` or an OS capability.
- Scopes are resolved relative to an explicitly defined package/application resource base, not accidentally relative to the build machine's absolute source directory or process cwd.
- The build/packager must define relocation/materialization of scopes for installed artifacts.
- A scope cannot bypass an `FsRoot` boundary; resolving it outside the allowed root is an error.
- Scope values are suitable for Layer C observed-input/action identity where used by build generation; they do not introduce a second generation/cache system.
- A configured scope does not grant a library permission to read arbitrary host paths.

## 4.2 Compiler-provided source location

If added, compiler-known values such as `source.file` and `source.dir` are **location metadata**, not runtime filesystem authority. They may be useful for tools and tests but may not refer to deployable runtime paths.

Runtime `cwd` and executable directory are separate values obtained through explicitly granted process/environment/bootstrap APIs, not aliases for project scopes.

## 4.3 One filesystem API; receiver-based explicit authority

Avoid method families based on where a path originated:

```text
NO: read_root_file(...), read_scoped_file(...), read_absolute_file(...)
```

Define a common capability receiver implemented by confined filesystem scopes:

```tn
interface FsScope {
    function open(
        read self,
        path: read PathSlice,
    ) -> Result<File, FsError>

    function create(
        read self,
        path: read PathSlice,
    ) -> Result<File, FsError>

    function open_options(
        read self,
    ) -> OpenOptions

    function open_dir(
        read self,
        path: read PathSlice,
    ) -> Result<Dir, FsError>

    function read_file(
        read self,
        path: read PathSlice,
        limit: ByteLimit,
    ) -> Result<Array<u8>, FsError>

    function read_to_string(
        read self,
        path: read PathSlice,
        limit: ByteLimit,
    ) -> Result<String, FsError>

    function write_file(
        read self,
        path: read PathSlice,
        data: read Slice<u8>,
    ) -> Result<void, FsError>

    function write_string(
        read self,
        path: read PathSlice,
        text: read StringSlice,
    ) -> Result<void, FsError>
}
```

`FsRoot` and confined descendant `Dir` implement `FsScope`. The provider-level `FileSystem` remains conceptually distinct and does not automatically become an unrestricted scope.

Illustrative use:

```tn
let bytes =
    try fs.read_file(
        model_path,
        .limited(16 * 1024 * 1024),
    )
    else return

let assets =
    try fs.open_dir("assets")
    else return

let model =
    try assets.open("model.glb")
    else return

let config =
    try assets.read_to_string(
        "config.json",
        .limited(1024 * 1024),
    )
    else return
```

Receiver syntax does not weaken capability security: possession of the `FsScope` value is still required to perform the operation. It improves discoverability, IDE completion and composability while preserving the separation:

```text
path
    location only

FsScope receiver
    authority + confinement
```

Reusable libraries still receive the smallest capability they need. Receiver syntax is not an excuse to restore a global filesystem singleton or pass the entire `ProcessContext`.


## 4.4 `OpenOptions`

`open()` and `create()` are convenience operations with documented defaults. Systems code requiring explicit access/create semantics uses an options builder bound to the originating `FsScope`:

```tn
let file =
    try fs
        .open_options()
        .read(true)
        .write(true)
        .create(true)
        .open("data.bin")
    else return
```

Portable options include:

```tn
struct OpenOptions {
    read: bool,
    write: bool,
    append: bool,
    truncate: bool,
    create: bool,
    create_new: bool,
}
```

**Normative:** option validation occurs before invoking the platform open primitive. Invalid combinations return `FsError.InvalidOptions` rather than inheriting target-specific errno behavior.

Required validation includes:

```text
truncate == true
    requires write == true

append == true
    requires write == true

create_new == true
    conflicts with truncate == true

read == false
and write == false
and append == false
    invalid
```

`create_new` means exclusive creation: failure if the destination already exists.

Portable `OpenOptions` does not expose raw POSIX permission bits. Target-specific extensions may enrich the same builder explicitly:

```tn
import std.os.posix.OpenOptionsExt

let file =
    try fs
        .open_options()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open("secret.key")
    else return
```

A target extension must not change the meaning of the portable flags. POSIX creation modes, `umask`, Windows sharing flags and other native options remain platform-specific facilities.


---

# 5. Filesystem provider, confined root and directories (51B)

## 5.1 Distinct roles

```text
FileSystem   provider/implementation (OS, memory, archive, overlay, test)
FsRoot       authority confined to a particular provider subtree
Dir          descendant directory capability inheriting the same root boundary
File         owning file resource associated with that provider/backend
Path         owned native filesystem location
PathSlice    borrowed native filesystem location
```

A provider and an authority are not interchangeable. A `FileSystem` can serve many restricted `FsRoot` instances with different access rights.

## 5.2 Confinement invariant

**Normative:** All portable `Dir` values originate from an `FsRoot` and inherit its confinement. A `Dir` is *not* an unrestricted open directory disguised as a sandbox.

```text
FsRoot("/srv/app")
    ├── Dir("assets")
    │      └── Dir("models")
    └── Dir("config")
```

A relative `..` component may resolve inside the root but cannot escape it. Symlinks, junctions/reparse points and other redirecting path mechanisms must be checked during actual resolution. Merely normalizing text and checking the resulting prefix is insufficient.

```text
allowed: /srv/app/assets/../config/app.json
rejected: /srv/app/assets/../../../etc/passwd
rejected: /srv/app/assets/outside -> /etc; outside/passwd
```

The provider must use a platform mechanism capable of maintaining the confinement guarantee in the presence of filesystem mutation/races. If it cannot implement this contract securely, it must report that support is unavailable rather than silently downgrade to a vulnerable `realpath`/prefix-check scheme.

Portable `FsRoot` operations reject absolute path interpretation that would override the established root. An unrestricted native-handle or absolute-host-filesystem escape hatch, if granted, belongs in explicit `std.os.*` facilities.

**Important:** `FsRoot` constrains operations performed *through that capability*. It does not revoke ambient OS authority from arbitrary FFI or from a child process that has inherited broader host credentials.

## 5.3 Confinement backend requirements

`FsRoot` confinement is a security contract, not a convenience-path normalization feature.

A target/provider may advertise:

```text
Target.has_secure_fs_root
```

only when its implementation has a race-resistant strategy that satisfies the Phase 51 confinement conformance suite.

The following implementation is **not** sufficient:

```text
join root + user path
→ realpath/final-path query
→ textual prefix check
→ reopen by path
```

because a redirecting filesystem object may change between validation and use.

### Linux reference strategy

For Linux targets with suitable kernel support, the production reference strategy is handle-relative resolution rooted at the `FsRoot` directory descriptor using `openat2()`-class semantics.

For the current TypedNative contract, the candidate baseline is conceptually:

```text
root dirfd
+
openat2(relative_path)
+
RESOLVE_BENEATH
+
RESOLVE_NO_MAGICLINKS
```

with the operation rejected/retried according to the kernel result when safe beneath-root resolution cannot be established.

`RESOLVE_BENEATH` matches the TypedNative rule that an absolute path cannot override the established root. `RESOLVE_IN_ROOT` is reserved for a different chroot-like semantic where absolute paths are intentionally reinterpreted relative to the supplied root.

TypedNative does **not** require `RESOLVE_NO_SYMLINKS` for normal `FsRoot`, because ordinary symlinks are allowed when they resolve without escaping the capability root.

A Linux fallback that cannot provide equivalent race-resistant semantics must report secure `FsRoot` support as unavailable rather than silently degrading to path-prefix validation.

### Windows reference direction

Windows does not expose a single portable Win32 flag equivalent to the entire `openat2(..., RESOLVE_BENEATH)` contract.

A secure Windows backend therefore requires:

```text
directory-handle-relative traversal rooted in the FsRoot handle
+
explicit reparse-point handling at each relevant traversal boundary
+
final handle ownership tied to the verified traversal
```

Native handle-relative facilities such as `OBJECT_ATTRIBUTES.RootDirectory` / `NtCreateFile`-class resolution and explicit reparse-point controls are candidate implementation machinery.

The following is **not** accepted as a security implementation:

```text
CreateFile(path)
→ obtain final path string
→ textual prefix check
```

because that validates after path interpretation and cannot, by itself, prove race-resistant confinement for subsequent path operations.

The exact Windows provider algorithm remains an implementation security gate: until an implementation passes the confinement conformance suite, that target/provider must expose:

```text
Target.has_secure_fs_root == false
```

rather than claim a weakened `FsRoot`.

## 5.4 Confinement target/security matrix

The initial implementation matrix is:

| Target/provider | Secure strategy | Phase 51 status |
|---|---|---|
| Linux with required `openat2` support | root dirfd + `RESOLVE_BENEATH` + explicit magic-link restriction | production candidate; requires conformance suite |
| Windows | handle-relative traversal + explicit reparse handling | security implementation gate; must pass conformance before advertising support |
| Other native targets | target-equivalent race-resistant rooted traversal | unsupported until implemented and verified |
| In-memory/archive/test provider | provider-native capability graph with no escape edge | may advertise support if equivalent invariants are proven |

This matrix is an implementation minimum, not a permanent syscall mandate. A future backend may use a different mechanism if it proves the same semantic contract.

**Security priority:** inability to implement confinement securely is not a naming/spelling issue. It blocks that provider from implementing secure `FsRoot`.

## 5.5 Paths are not UTF-8 strings

```text
String      validated UTF-8 text
Path        owned filesystem path representation
PathSlice   borrowed filesystem path representation
```

Path representation must preserve target-supported path components; POSIX names may contain non-UTF-8 bytes, while Windows needs appropriate native-name handling. Conversions between text and paths are explicit and may be fallible. Pure path operations (`path_join`, `parent`, `filename`, lexical normalization) never inspect implicit cwd, environment, drives or filesystem metadata.

Path *resolution* against a provider/root is different from pure lexical manipulation.

## 5.6 Resource properties and handles

`File`, `Dir`, child-process streams and other owning resources normally have:

```text
Movable
NeedsDrop
not implicitly Copyable
```

OS handle exposure distinguishes:

```text
RawOsHandle      raw value; no ownership
owned File/Dir   TypedNative-owned OS resource
read File        borrowed access to owned resource
```

`as_raw_handle(read self)` does not transfer ownership; `into_raw_handle(move self)` does. Target-native concrete handle types live in `std.os.*`. The standard library must never infer pointer-ownership or C ABI safety from the presence of a raw handle.

Drop attempts resource cleanup in normal operation. Because OS close may fail, callers requiring observable close errors use an explicit fallible close/finish operation; drop cannot silently become a `Result`-returning API. Exactly-once ownership/cleanup rules apply.

## 5.7 Minimal metadata

```tn
struct Metadata {
    type: FileType,
    size: u64,
    created: Option<Timestamp>,
    modified: Option<Timestamp>,
    accessed: Option<Timestamp>,
    permissions: Permissions,
}
```

Unavailable/nonportable fields are `none`, not fabricated epochs or zeros. OS-specific inode/UID/GID/file IDs/full ACLs belong in target extensions.

---

# 6. Fundamental byte I/O contracts (cross-phase: `core.io`)

These protocols belong to the core-library layer (`core.io`/`core.encoding`); Phase 51 depends on them and specifies OS-backed implementations. The layer owner of every declaration is fixed by Phase 50 §6.3 (`P50-09`): `core.io`/`core.encoding` hold only the allocation-free borrowed protocols and codec contracts, while `IoBuffer`/`IoBufferMut`/`IoWriteRegion` and the owned-buffer completion pack live in `alloc.io` (§2).

The `type Error` / associated-type sketches below are **illustrative of an implementer's own error domain**; the resolved v1 spelling is the **interface type parameter** `Reader<E>`/`Writer<E>`/`ReadAt<E>`/`WriteAt<E>`/`Flush<E>`/`DecodeCodec<E,D>`/`EncodeCodec<E,D>` (Phase 50 §6.3.3; associated types remain out of scope in frozen Phase 24/27).


## 6.1 Byte limits for allocating and bounded operations

Operations that may grow owned memory or intentionally cap a byte transfer use an explicit limit value:

```tn
enum ByteLimit {
    Limited(u64),
    Unlimited,
}
```

Illustrative contextual spelling:

```tn
.limited(16 * 1024 * 1024)
.unlimited
```

The exact integer width/spelling may be refined, but the semantic distinction is normative.

Rules:

- `.Limited(n)` means the operation must not successfully consume/capture/allocate beyond `n` bytes for the bounded result.
- Reaching the bound before logical completion returns a documented limit error; the bound is not merely an allocation hint.
- `.Unlimited` is an explicit caller decision. APIs must not silently turn an omitted limit into unbounded memory growth.
- File metadata may be used to reserve capacity, but file length is not trusted as the safety bound because the file may change while being read.
- Allocation failure and limit exhaustion are distinct errors.
- On targets where the requested bound cannot fit an addressable allocation, checked size conversion fails rather than wrapping.

`ByteLimit` is suitable for:

```text
read_file
read_to_string
read_to_end / read_all
decoder read_all
copy_to transfer limits
subprocess capture limits
```

A transfer operation that does not allocate may still use the same semantic limit to cap bytes moved.


## 6.2 Borrowed cursor protocols

The smallest in-place I/O path remains caller-buffered:

```tn
interface Reader {
    type Error

    function read(
        write self,
        buffer: write Slice<u8>,
    ) -> Result<usize, Error>

    function read_vectored(
        write self,
        buffers: write Slice<Slice<u8>>,
    ) -> Result<usize, Error> {
        // Default fallback repeatedly calls read().
    }
}

interface Writer {
    type Error

    function write(
        write self,
        data: read Slice<u8>,
    ) -> Result<usize, Error>

    function write_vectored(
        write self,
        buffers: read Slice<Slice<u8>>,
    ) -> Result<usize, Error> {
        // Default fallback repeatedly calls write().
    }
}
```

Rules:

- Caller supplies borrowed buffers. Neither primitive scalar operation allocates.
- `read` and `write` may complete partially.
- `read` returning `0` for a **nonempty** buffer means EOF; empty-buffer calls may return `0` without implying EOF.
- **No spurious zero-progress reads:** a conforming `Reader` must not return `0` for a nonempty destination merely because data is not ready yet. A suspending/evented provider waits until progress, EOF or error. A deliberately nonblocking/polling API must use a distinct result/API surface rather than overloading `0`.
- Generic wrappers/codecs must preserve the same rule: transient internal lack of progress is handled internally and is not surfaced as false EOF.
- `read_vectored` follows the same rule when the aggregate writable capacity is nonzero.
- `write` returning `0` for nonempty data is zero progress; completion helpers must not loop forever.
- Cursor-oriented operations require `write self`; this serializes the logical cursor through ordinary borrow rules.
- Evented/proactor backends may suspend while preserving the same source-level contract.
- A borrowed buffer cannot be reused until the operation has completed or cancellation has been physically settled.

`Flush` remains distinct:

```tn
interface Flush {
    type Error

    function flush(write self) -> Result<void, Error>
}
```

`flush()` drains library buffering. Filesystem durability belongs to separate `File.sync()` / `sync_data()` semantics.

## 6.3 Owned `IoBuffer` handoff, initialization and completion I/O

Borrowed initialized slices remain the smallest in-place I/O path. Completion-oriented backends additionally need an ownership-transfer form whose writable capacity can safely outlive the awaiting task without zero-initializing memory that the kernel will overwrite.

The memory model distinguishes:

```text
capacity
    total allocated byte capacity

len
    initialized byte prefix visible to ordinary TypedNative code

spare capacity
    allocated but uninitialized byte region available for provider writes
```

`Slice<T>` always denotes initialized `T` values. Uninitialized I/O capacity must never be fabricated as `write Slice<u8>`.

Conceptual contracts:

```tn
interface IoBuffer: Movable {
    function len(read self) -> usize
    function capacity(read self) -> usize

    // Initialized bytes only.
    function bytes(read self) -> read Slice<u8>
}

interface IoBufferMut: IoBuffer {
    // Opaque write-only capacity token.
    function spare_capacity(
        write self,
    ) -> IoWriteRegion
}
```

`IoWriteRegion` is not an ordinary application-visible byte slice. It represents uninitialized spare capacity and exposes no public operation that can read those bytes or claim they are initialized.

Inside a trusted provider boundary, it may conceptually lower as:

```tn
struct IoWriteRegion {
    // Private backing-allocation state.
}

extension IoWriteRegion {
    trusted function as_raw_parts(
        read self,
    ) -> (RawPtr<u8>, usize)

    trusted function commit(
        move self,
        written: usize,
    )
}
```

`commit(written)` is valid only when the provider can prove that exactly `written` bytes of the region were initialized by the completed I/O operation. It advances the backing buffer's initialized length by that amount. Application code cannot invoke this hook to bless arbitrary memory as initialized.

Example progression:

```text
Array<u8>.with_capacity(65536)
    len = 0
    capacity = 65536
        │
        ▼
read_buf(move buffer)
        │
        ▼
provider obtains IoWriteRegion over [len, capacity)
        │
        ▼
kernel initializes 1024 bytes
        │
        ▼
trusted commit(1024)
        │
        ▼
ReadBuffer<Array<u8>>
    count = 1024
    buffer.len() = 1024
    buffer.capacity() = 65536
```

No zero-fill is required before the read.

The memory region exposed to the provider must remain address-stable for the duration of the handoff. Moving `B` may move the owner/handle, but must not relocate the kernel-visible allocation while the operation is pending.

Illustrative cursor operations:

```tn
function read_buf<B: IoBufferMut>(
    write self,
    buffer: move B,
) -> Result<
    ReadBuffer<B>,
    ReadBufferError<Error, B>
>

function write_buf<B: IoBuffer>(
    write self,
    buffer: move B,
) -> Result<
    WriteBuffer<B>,
    WriteBufferError<Error, B>
>
```

Completion/progress values:

```tn
struct ReadBuffer<B> {
    count: usize,
    buffer: B,
}

struct WriteBuffer<B> {
    count: usize,
    buffer: B,
}

struct ReadBufferError<E, B> {
    error: E,
    count: usize,
    buffer: B,
}

struct WriteBufferError<E, B> {
    error: E,
    count: usize,
    buffer: B,
}
```

**Partial-progress invariant for reads:** on both success and error, every byte counted in `count` that the provider reports as initialized must already be reflected in the returned buffer's initialized length. If a read begins at `old_len`, then after verified progress `count`:

```text
returned_buffer.len() == old_len + count
```

unless the operation contract explicitly consumes/rebases the buffer before submission. Uninitialized spare capacity remains inaccessible.

Therefore an error after partial progress does not discard valid input:

```text
error = ConnectionReset
count = 4096
buffer.len() = old_len + 4096
```

The caller may safely inspect the initialized bytes already returned.

**Partial-progress invariant for writes:** a moved `IoBuffer` remains logically intact. `WriteBuffer.count` / `WriteBufferError.count` reports how many initialized bytes were consumed by the operation. The returned buffer still exposes its original initialized contents so the caller can retry the remaining range or use a completion helper such as `write_all_buf`.

Owned-buffer submission follows the lifecycle in **§3.4**. In particular, moving `B` transfers its lifetime obligation to the pending operation/provider until terminal settlement; cancellation of the awaiting task does not make `B` reusable.

For reads, any initialized partial progress is committed before the buffer is returned/reclaimed. For writes, externally visible progress remains real even when cancellation was requested.


## 6.4 Generic completion algorithms

```tn
function read_exact<R: Reader>(
    write reader: R,
    buffer: write Slice<u8>,
) -> Result<void, ReadExactError<R.Error>>

function write_all<W: Writer>(
    write writer: W,
    data: read Slice<u8>,
) -> Result<void, WriteAllError<W.Error>>
```

`read_exact` advances through partial reads and returns `UnexpectedEof` if the requested bytes cannot be filled. `write_all` advances through partial writes and returns `WriteZero` on zero progress. Neither operation allocates.

Generic `copy_into` uses a caller-supplied buffer and guarantees no hidden transfer-buffer allocation:

```tn
copy_into(reader, writer, buffer)
```

Allocation-dependent helpers belong in `alloc.io`:

```text
read_to_end
BufReader<R>
BufWriter<W>
copy_to / convenience APIs
```

## 6.5 Positioned I/O

Both positional interfaces take `read self` even for writes because they do not mutate the logical cursor:

```tn
interface ReadAt {
    type Error

    function read_at(
        read self,
        offset: u64,
        buffer: write Slice<u8>,
    ) -> Result<usize, Error>

    function read_at_vectored(
        read self,
        offset: u64,
        buffers: write Slice<Slice<u8>>,
    ) -> Result<usize, Error> {
        // Default fallback uses read_at() and advances the absolute offset.
    }

    function read_at_buf<B: IoBufferMut>(
        read self,
        offset: u64,
        buffer: move B,
    ) -> Result<ReadBuffer<B>, ReadBufferError<Error, B>>
}

interface WriteAt {
    type Error

    function write_at(
        read self,
        offset: u64,
        data: read Slice<u8>,
    ) -> Result<usize, Error>

    function write_at_vectored(
        read self,
        offset: u64,
        buffers: read Slice<Slice<u8>>,
    ) -> Result<usize, Error> {
        // Default fallback uses write_at() and advances the absolute offset.
    }

    function write_at_buf<B: IoBuffer>(
        read self,
        offset: u64,
        buffer: move B,
    ) -> Result<WriteBuffer<B>, WriteBufferError<Error, B>>
}
```

`read self` means the receiver's cursor does not change; it does **not** mean the external filesystem state is immutable. Cross-task sharing still requires the concrete handle/provider to satisfy the appropriate `ThreadShareable` and effect contracts.

An implementation must provide true position-preserving semantics or an internally serialized emulation. It may not implement concurrent positional I/O as unprotected `seek + read/write` on a shared cursor.

**Normative absolute-offset invariant:** every `WriteAt` operation must honor the supplied absolute offset exactly or fail explicitly. A resource opened in append mode must not silently reinterpret:

```tn
file.write_at(0, data)
```

as an append operation.

Therefore `write_at`, `write_at_vectored`, `write_at_buf` and `write_at_all` on an append-mode resource return an explicit mode error such as `FsError.InvalidMode` unless the backend can genuinely guarantee the TypedNative `WriteAt` contract for that handle. Platform quirks must never leak through as silent offset changes.

## 6.6 Positioned completion algorithms

```tn
function read_at_exact<R: ReadAt>(
    read reader: R,
    offset: u64,
    buffer: write Slice<u8>,
) -> Result<void, ReadAtExactError<R.Error>>

function write_at_all<W: WriteAt>(
    read writer: W,
    offset: u64,
    data: read Slice<u8>,
) -> Result<void, WriteAtAllError<W.Error>>
```

They advance both the buffer window and absolute offset after partial progress. Errors include underlying I/O failure, `UnexpectedEof`, `WriteZero`, and offset arithmetic overflow. Partial progress is not rolled back.

## 6.7 Vectored I/O uses default methods, not sibling trait explosion

Vectored I/O is part of the existing protocol surface through **default methods** rather than separate mandatory interfaces such as:

```text
VectoredReader
VectoredWriter
VectoredReadAt
VectoredWriteAt
```

Generic implementations fall back to scalar `read`/`write`/`read_at`/`write_at`. OS-backed implementations may override the default with native scatter/gather operations. Existing generic code can therefore gain native vectored performance without changing its interface bounds.

All vectored operations remain partial. A short transfer stops the generic fallback at the first incompletely processed slice.


## 6.8 Static and dynamic dispatch boundary

Phase 48's interface-dispatch model applies directly to I/O protocols. The presence of generic methods does **not** invalidate dynamic use of the non-generic interface surface.

For `Reader`:

```text
Static + dynamic dispatch
    read(write self, write Slice<u8>)
    read_vectored(write self, ...)

Static-only generic dispatch
    read_buf<B: IoBufferMut>(write self, move B)
```

For positioned I/O:

```text
Static + dynamic dispatch
    read_at(...)
    read_at_vectored(...)
    write_at(...)
    write_at_vectored(...)

Static-only generic dispatch
    read_at_buf<B: IoBufferMut>(...)
    write_at_buf<B: IoBuffer>(...)
```

A dynamic/existential `Reader` vtable contains only methods representable in the dynamic dispatch surface. Generic methods remain available through concrete receivers or static generic constraints.

Attempting:

```tn
reader.read_buf(move buffer)
```

when `reader` is a dynamic interface object is a compile-time error with a diagnostic equivalent to:

```text
generic method `read_buf` cannot be invoked through
dynamic interface object `Reader`

use a concrete receiver or a static generic constraint
```

No `RawIoBuffer` erasure is required merely to keep `Reader` dynamically usable. Type erasure may be introduced later only for a demonstrated dynamic-owned-buffer use case.

Generic algorithms built solely on the non-generic primitives, such as `read_exact` and `copy_into`, remain usable with both concrete and dynamic interface values.


## 6.9 Optimized transfer / kernel fast path

`copy_into` remains the explicit no-hidden-allocation primitive. A higher-level transfer API may select native kernel paths when the source/target/provider combination supports them:

```tn
let count =
    try source.copy_to(write target, .limited(max_bytes))
    else return
```

Conceptually:

```text
copy_to(source, target)
    ↓
compatible direct-transfer capability?
    yes → provider-native fast path
    no  → generic buffered Reader → Writer fallback
```

Possible platform implementations include page-cache/file/socket transfer facilities, but the portable API is named for the semantic operation (`copy_to` / transfer), not for one OS primitive such as `splice`.

A generic `Writer` alone does not imply that bypassing its normal `write` path is safe. Wrappers such as encoders, compressors, checksummers or instrumented writers must not be silently bypassed. Direct transfer is only valid when both endpoints explicitly expose a compatible provider/backend transfer capability.

Native transfer may return partial progress or report that a particular endpoint combination is unsupported; the high-level helper can transparently continue through its generic fallback when semantics permit.

`copy_to` uses `ByteLimit` so callers can request a bounded transfer or explicitly choose `.unlimited`. Provider-native fast paths and generic fallbacks must honor the same limit exactly.

## 6.10 Buffer reuse and lending iteration

Borrowed block processing remains valid for simple/in-place code:

```tn
let file =
    try fs.open(input_path)
    else return

let buffer = Array<u8, 64 * 1024>()

while (true) {
    let count =
        try file.read(buffer.slice_mut())
        else return

    if (count == 0) { break }

    process_chunk(buffer.slice(0, count))
}
```

A future `read_chunks` or borrowed-line API returning a view into storage reused by the next operation requires a lending/streaming iteration contract. It cannot pretend to be a plain `Iterator<T>` if a returned borrow blocks the next mutation.

---

# 7. One-shot filesystem helpers (51B convenience, not primitives)

One-shot helpers are methods on the explicit `FsScope` capability:

```tn
let binary =
    try fs.read_file(
        path_join(project.paths.assets, "model.glb"),
        .limited(64 * 1024 * 1024),
    )
    else return

let text =
    try fs.read_to_string(
        path_join(project.paths.config, "app.json"),
        .limited(1024 * 1024),
    )
    else return

try fs.write_file(output_path, binary)
else return

try fs.write_string(report_path, text)
else return
```

The same calls work on a descendant `Dir`:

```tn
let assets =
    try fs.open_dir("assets")
    else return

let model =
    try assets.read_file(
        "models/car.glb",
        .limited(64 * 1024 * 1024),
    )
    else return
```

Semantics:

```text
read_file       open + read_to_end + close → owned bytes
read_to_string  open + read + UTF-8 validate + close → String
write_file      open/create/truncate + write_all + close
write_string    UTF-8 bytes + write_all + close
```

These helpers allocate as needed and must not replace streaming APIs for large or untrusted inputs. Allocating one-shot reads require an explicit `ByteLimit`; there is no silently unbounded default. Callers that intentionally accept unbounded growth must write `.unlimited` explicitly.

A `.Limited(n)` read that reaches `n` bytes before logical EOF fails with a documented limit error while preserving ordinary cleanup semantics. Metadata-based preallocation is permitted but never substitutes for the caller's limit because the file may grow concurrently.

`write_file` can leave a partially written/truncated destination on error; atomic replacement is a separate facility.

---

# 8. Codecs and fluent decode/encode adapters (51C / Phase 50 cross-phase)

**Normative:** byte transport remains `Reader`/`Writer`. Transformation/encoding logic is layered through incremental codec engines. Normal application code uses fluent adapters; codec authors use the lower-level `Decoder` / `Encoder` construction APIs.

The two tiers are intentional:

```text
Tier 1 — codec author / engine
    DecodeCodec / EncodeCodec
    DecodeStep / EncodeStep
    Decoder.new / Encoder.new

Tier 2 — application ergonomics
    reader.decode(.base64)
    reader.decode(.utf8)
    writer.encode(.base64)
    buffering / read_all / read_line / copy APIs
```

## 8.1 Core incremental codec contracts

The previous Revision 1 contract assumed every decoder produced UTF-8. Revision 2 generalizes the output domain because transforms such as Base64 produce arbitrary bytes while text decoders produce validated UTF-8 text.

Conceptually:

```tn
interface DecodeCodec {
    type Error
    type OutputDomain

    function decode(
        write self,
        input: read Slice<u8>,
        output: write Slice<u8>,
        final: bool,
    ) -> Result<DecodeStep, Error>
}

interface EncodeCodec {
    type Error
    type InputDomain

    function encode(
        write self,
        input: read Slice<u8>,
        output: write Slice<u8>,
        final: bool,
    ) -> Result<EncodeStep, Error>
}
```

The domain types are semantic markers/constraints, not necessarily physical wrapper allocations. Typical domains include:

```text
Bytes
Utf8Text
```

Examples:

```text
Base64Decode.OutputDomain = Bytes
HexDecode.OutputDomain    = Bytes
Utf8Decode.OutputDomain   = Utf8Text
Utf16Decode.OutputDomain  = Utf8Text

Base64Encode.InputDomain  = Bytes
Utf16Encode.InputDomain   = Utf8Text
```

```tn
struct DecodeStep {
    consumed: usize,
    produced: usize,
    status: DecodeStatus,
}

enum DecodeStatus {
    Continue,
    NeedInput,
    NeedOutput,
    Finished,
}
```

`EncodeStep` is analogous.

Rules:

- Codecs are incremental and stateful by construction.
- A codec reports exactly how much input it consumed and output it produced.
- `final: true` means no further input will follow.
- Text-producing decoders must never successfully expose malformed UTF-8 through the `Utf8Text` domain.
- Binary-producing decoders may output arbitrary bytes.
- Strict text handling is the default candidate; replacement behavior is explicit.
- BOM recognition is explicit rather than heuristic encoding guessing.
- Decode-only and encode-only codecs are valid.

## 8.2 Fluent built-in codecs

Built-in/common codecs should use the natural receiver API:

```tn
let file =
    try assets.open("payload.txt")
    else return

let decoded =
    file.decode(.base64)
```

Likewise:

```tn
let text =
    file.decode(.utf8)

let output =
    writer.encode(.base64)
```

The contextual values such as:

```text
.base64
.utf8
.utf16_le
.hex
```

are stdlib-provided codec values resolved through the language's existing contextual value/overload machinery. They are not compiler opcodes and do not freeze a universal closed codec set into the language.

Conceptually:

```text
file.decode(.base64)
    ↓
Decoder.new(file, Base64Decoder.new())

file.decode(.utf8)
    ↓
Decoder.new(file, Utf8Decoder.new())
```

The compiler does not implement Base64/UTF-8 specially; the standard library provides the codec implementations and ergonomic overloads/extensions.

## 8.3 User-defined codecs use the generic engine API

Third-party codec authors implement the generic contracts and construct wrappers explicitly:

```tn
let decoder =
    Decoder.new(file, MyDecoder.new())

let encoder =
    Encoder.new(output, MyEncoder.new())
```

A package may additionally provide a **named extension** with its own convenience constructor consistent with Phase 48, but the universal custom-codec path remains explicit. Merely importing a package/module must not globally inject contextual codec names.

Example:

```tn
let reader =
    Decoder.new(file, ShiftJisDecoder.new())
```

An explicitly activated named extension may add a convenience such as `Decoder.shift_jis(file)`, but stdlib-style `.decode(.base64)` contextual shorthand is reserved for the built-in/common codec surface unless an extension participates through the ordinary explicit overload rules.

The generic `Decoder` / `Encoder` API remains the universal extension mechanism; built-in `.decode(.name)` syntax is convenience, not a separate codec architecture.

## 8.4 Application-level streaming APIs hide codec state machines

Normal application code should not manually coordinate `DecodeStep`, `NeedInput`, or `NeedOutput`. `Decoder<R,C>` / `Encoder<W,C>` own that loop and any required buffering.

Example text pipeline:

```tn
let file =
    try fs.open(text_path)
    else return

let text =
    file
        .buffered(64 * 1024)
        .decode(.utf8)
```

A text-domain decoder may expose:

```text
read_line() -> Result<Option<String>, Error>
read_all(limit: ByteLimit) -> Result<String, Error>
```

`read_line()` allocates only the returned line and remains bounded by the decoder/line policy. `read_all()` accumulates the complete decoded output and therefore requires an explicit byte limit.

Illustrative use with the current `try ... else` / `Option<T>` direction:

```tn
while (true) {
    let next =
        try text.read_line()
        else (let error) {
            return .Err(error)
        }

    if (let line = next) {
        process_line(line)
    } else {
        break
    }
}
```

A byte-domain decoder remains byte-oriented and can itself participate in `Reader`-style streaming/composition where appropriate.

For the MVP, `read_line` may return an owning `String`. A zero-copy borrowed-line API remains deferred until a lending iteration contract exists.

## 8.5 Encoder finalization

Distinguish:

```text
flush()
    drains ordinary buffering

finish()
    finalizes codec state, emits trailing bytes/state, reports errors

sync()
    requests storage durability from File
```

Do not claim successful complete encoded output on drop when `finish()` can still fail. An explicit finish obligation/diagnostic remains desirable; exact typestate/lint encoding is open.

---

# 9. Concurrency and memory disjointness

## 9.1 Cursor operations are exclusive

```tn
file.read(buffer)       // write self
file.write(data)        // write self
```

Concurrent use of the same logical cursor requires explicit coordination or separate cursor-owning objects. Plain multiple `spawn` captures of `write file` are not legal.

## 9.2 Positional operations may share the handle

```tn
file.read_at(offset, buffer)   // read self + write buffer
file.write_at(offset, data)    // read self + read data
```

Sharing requires concrete handle/provider thread-property compatibility. `WriteAt` accepts concurrent calls but **does not** prove disjoint file offsets. An application must coordinate overlapping writes and handle interference from other processes.

## 9.3 Do not special-case arrays for filesystem tasks

A task may write to its own newly allocated buffer and **return** it. Collect completed task results after joining to avoid a shared mutable array.

Where direct in-place filling matters, first partition memory into statically proven disjoint mutable views using existing/general memory operations (e.g., `split_at_mut`), then move/borrow one view per task.

```tn
let storage = Array<u8>.filled(8192, 0)
let (left, right) = storage.slice_mut().split_at_mut(4096)

task_scope {
    spawn { try file.read_at_exact(0, left) else return }
    spawn { try file.read_at_exact(4096, right) else return }
}
```

This example is conditional on the borrow checker accepting the disjoint slice split and its scoped task captures, including all provider thread/lifetime constraints. No new filesystem-only `DisjointWrite<T>` trait is required.

A pattern like two dynamic `loaded[index] = ...` mutations is **not** automatically accepted simply because programmers expect indices to differ. Disjointness must be established statically by partition APIs or through another explicitly specified checked mechanism; mere bounds checks do not prove non-aliasing.

## 9.4 Memory concurrency versus filesystem concurrency

These are separate obligations:

```text
memory:
    disjoint mutable buffers / valid shared read borrows

filesystem:
    caller-chosen offsets / no unintended overlapping writes

runtime:
    handle and backend satisfy thread-transfer/share requirements

lifetime:
    borrowed buffers outlive pending I/O and cancellation cleanup
    owned IoBuffer handoffs transfer that lifetime obligation to the operation/provider
```

---

# 10. `task_scope` failure and I/O settlement

`task_scope` uses the operation lifecycle defined once in **§3.4**.

Normative scope algorithm:

```text
one spawned task reports failure
    ↓
record first observed failure
    ↓
request cancellation of unfinished sibling tasks
    ↓
settle child task states
    ↓
settle every borrowed-memory I/O obligation
    ↓
settle externally visible side effects required by structured semantics
    ↓
return/propagate primary failure + preserve additional failures
```

Additional scope rules:

1. Completed I/O is not rolled back.
2. Borrowed buffers/resources may not escape/release before their pending operations reach terminal settlement.
3. Owned `IoBuffer` operations may retain moved buffers outside the cancelled task body as defined by §3.4, but this does not implicitly detach externally visible side effects.
4. Every spawned task is logically joined/settled before scope exit unless a separate detached API explicitly transfers that obligation.
5. Error reporting preserves the first observed failure as primary and additional sibling/cleanup failures as secondary with stable presentation ordering.
6. Any conflict with the frozen async/parallel scope model requires an explicit cross-phase amendment rather than silent replacement.

This remains distinct from CPU `parallel`, whose deterministic canonical/topological error aggregation contract is unchanged.

`write_at_all` success is not transactionality, and cancellation does not undo partial writes.


---

# 11. Effect boundary: `task_scope` vs `parallel`

The lexical meaning of `spawn` remains contextual:

```text
inside task_scope:
    AsyncSpawn — may suspend; I/O concurrency

inside parallel / parallel for:
    ParallelSpawn — CPU node; must not suspend
```

**MVP static rule:**

```text
Effects(parallel body) ∩ { MaySuspend, OpaqueIO } = ∅
```

Names are subject to the canonical effect registry, but the enforcement must be performed by effect inference/checking, **not** a hand-maintained list of prohibited function names.

Therefore:

```tn
parallel {
    spawn { try file.read_at(0, buffer) else return } // compile error (I/O effect)
}
```

is rejected, while CPU-only parallel processing is permitted:

```tn
parallel for (let block of loaded) {
    process_cpu_heavy(block.bytes)
}
```

No duplicate I/O-specific scheduler is introduced. Target/backend selection remains a runtime matter constrained by static effect summaries.

---

# 12. Examples: normal, concurrent, CPU-parallel and mixed

The examples are **illustrative**. `join_all`, returned task results, partitioning and exact `task_scope` result syntax must be reconciled with the concurrency specification before being used as compiler conformance tests.

## 12.1 Normal binary read and write

```tn
let input =
    try fs.open(path_join(project.paths.assets, "input.bin"))
    else return
let output =
    try fs.create(path_join(project.paths.cache, "output.bin"))
    else return
let buffer = Array<u8, 64 * 1024>()

while (true) {
    let n =
        try input.read(buffer.slice_mut())
        else return
    if (n == 0) { break }
    try output.write_all(buffer.slice(0, n))
    else return
}

try output.sync() else return  // only if persistence is required
```

## 12.2 Normal built-in and custom codecs

Built-in codec convenience:

```tn
let input =
    try fs.open(path_join(project.paths.config, "app.txt"))
    else return

let text =
    try input
        .decode(.utf8)
        .read_all(.limited(16 * 1024 * 1024))
    else return

let payload =
    try fs.open(path_join(project.paths.assets, "payload.b64"))
    else return

let decoded_bytes =
    payload.decode(.base64)
```

Custom codec engines remain explicit:

```tn
let decoder =
    Decoder.new(input, CustomDecoder.new())

let encoder =
    Encoder.new(output, CustomEncoder.new())
```

Application code uses wrapper operations; codec implementations use the incremental step API.

## 12.3 Concurrent positioned reads into disjoint buffers

```tn
let file =
    try fs.open(path_join(project.paths.assets, "large.bin"))
    else return
let buffers = Array<u8>.filled(8192, 0)
let (first, second) = buffers.slice_mut().split_at_mut(4096)

task_scope {
    spawn { try file.read_at_exact(0, first) else return }
    spawn { try file.read_at_exact(4096, second) else return }
}

consume(buffers)
```

`file` is shared via its `read self` positional interface; buffers are disjoint writable regions. `read_at_exact` reports EOF if either requested range is unavailable.

## 12.4 Concurrent positioned writes to distinct ranges

```tn
let file =
    try fs.create(output_path)
    else return
try file.set_len(total_size) else return

task_scope {
    spawn { try file.write_at_all(0, header) else return }
    spawn { try file.write_at_all(4096, payload_a) else return }
    spawn { try file.write_at_all(8192, payload_b) else return }
}
```

The application must ensure nonoverlapping intervals if order-independent content is required. `write_at_all`, not `write_at`, is used for full-buffer intent. Set-length itself and preallocation are not durability guarantees.

## 12.5 Multiple independent files

```tn
task_scope {
    spawn { try fs.write_file(path_a, bytes_a) else return }
    spawn { try fs.write_file(path_b, bytes_b) else return }
    spawn { try fs.write_file(path_c, bytes_c) else return }
}
```

`fs` must be shareable under the provider's contract; each call opens its own file resource.

## 12.6 Concurrent I/O followed by CPU parallelism

```tn
// Conceptual result-bearing task_scope and join_all API.
let file =
    try fs.open(input_path)
    else return

let loaded = task_scope {
    let jobs = blocks.map(|block| {
        spawn {
            let bytes = Array<u8>.filled(block.size, 0)
            try file.read_at_exact(block.offset, bytes.slice_mut())
            else return
            return BlockData { index: block.index, bytes: move bytes }
        }
    })

    try join_all(jobs)
    else return
}

parallel for (let block of loaded) {
    process_cpu_heavy(block.bytes)
}
```

`task_scope` owns potential suspension and resource lifetime. `parallel` owns CPU work and is rejected if that body calls an operation with `MaySuspend` or `OpaqueIO` under the MVP rule.

---

# 13. Process creation and lifecycle (51D)

## 13.1 Spawn authority is explicit

```tn
let command = Command.new("clang")
    .args(["main.c", "-o", "main"])
    .cwd(project_dir)
    .stdout(.pipe)
    .stderr(.pipe)

let child =
    try command.spawn(processes)
    else return
let status =
    try child.wait()
    else return
```

`ProcessAuthority` is an explicit capability received from the bootstrap/application caller. Neither the existence of `Command` nor a `Path` to an executable grants authority to spawn it. Passing `FsRoot` as cwd does **not** sandbox arbitrary child syscalls or prevent the child inheriting broader OS rights; actual child confinement is an optional advanced platform/runtime facility.

## 13.2 Stdio configuration

`Stdio` supports the portable variants:

```text
inherit
pipe
discard
close
existing file/handle, with explicit ownership/borrow lifetime semantics
```

If a command borrows an existing handle, that borrow must remain valid through spawning and any subsequent child use that requires it. If ownership is moved to the command, it cannot remain accessible through the original owner. The exact `.file(...)` constructor overloads are a separate API-shape detail.

## 13.3 Manual and structured lifetimes

Manual:

```tn
let child =
    try command.spawn(processes)
    else return

let status =
    try child.wait()
    else return
```

Structured `run` is preferred when application code must interact with a live child:

```tn
try command.run(processes, |write child| {
    task_scope {
        spawn {
            try drain(child.stdout)
            else return
        }

        spawn {
            try drain(child.stderr)
            else return
        }
    }
})
else return
```

When multiple child streams are piped, sequentially draining one stream while leaving another unread can deadlock once the unread pipe fills. Manual access to simultaneous piped stdout/stderr therefore requires concurrent settlement. A lint should diagnose obvious sequential dual-pipe consumption patterns when statically recognizable; this is guidance, not a complete deadlock-proof type analysis.

The structured operation owns joining/reaping, pipe closure and cancellation cleanup. A manual `ChildProcess` must expose explicit `wait`, `force_stop` and `detach` transitions. Dropping a running manual child must have a documented policy and should trigger a diagnostic where a guaranteed join/stop/detach transition cannot be established.

## 13.4 `Command.output()` is bounded concurrent settlement

For the common capture case, application code should not manually coordinate multiple pipes:

```tn
let output =
    try command.output(processes)
    else return
```

`Command.output()` is a structured concurrent algorithm:

```text
spawn child with stdout(.pipe), stderr(.pipe)
    ↓
task_scope {
    drain stdout concurrently, bounded by stdout limit
    drain stderr concurrently, bounded by stderr limit
}
    ↓
wait/reap direct child
    ↓
settle and close pipe handles
    ↓
return ProcessOutput
```

Conceptually:

```tn
struct ProcessOutput {
    status: ExitStatus,
    stdout: Array<u8>,
    stderr: Array<u8>,
}
```

Capture limits are explicit/configurable. Unbounded capture is not an invisible default for untrusted subprocess output.

**Output-limit teardown invariant:** if either captured stream exceeds its configured limit:

```text
1. report ProcessError.OutputLimitExceeded
2. preserve bytes captured up to the configured bound
3. request cancellation of sibling drain work
4. terminate the child according to its ProcessLifetimePolicy
5. settle/close remaining pipe operations without violating I/O ownership
6. reap the direct child
7. return the primary limit error plus any cleanup/secondary errors
```

Partial diagnostic output is therefore not silently discarded merely because teardown was required.

## 13.5 Process lifetime policy and managed groups

Portable process lifecycle distinguishes direct-child management from best-effort standard subprocess-group management:

```tn
enum ProcessLifetimePolicy {
    IsolatedChild,
    ManagedGroup,
}
```

Semantics:

```text
IsolatedChild
    teardown targets the direct child only

ManagedGroup
    create an OS-managed group/job when supported
    structured teardown targets all processes still belonging
    to that group/job
```

Target mapping for the MVP:

```text
Windows:
    anonymous Job Object
    JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE-class semantics
    subject to documented platform assignment/breakaway constraints

POSIX:
    dedicated process group established during spawn
    group-directed termination for force-stop cleanup
```

`ManagedGroup` is designed for ordinary subprocess trees such as compiler/worker pipelines. It is **not** a sandbox and does not guarantee containment against descendants that explicitly escape through platform mechanisms such as creating a new POSIX session/process group or permitted Windows job breakaway.

A future stronger policy such as:

```text
ContainedTree
```

may use cgroups, PID namespaces, restrictive Job Object policy or other target facilities that can actually enforce non-escape semantics. Such containment remains deferred.

Terminology is precise:

```text
orphan/leaked descendant
    process still running after the intended owner exits

zombie
    terminated direct child whose exit state has not been reaped
```

Structured `run` / `output` always settle and reap their direct child. `ManagedGroup` additionally manages accessible descendants that remain in the configured OS group/job.

## 13.6 Portable termination and cancellation

Do **not** define portable `terminate()` as universally equivalent to POSIX `SIGTERM`.

```text
wait
    wait for natural direct-child completion

force_stop
    non-cooperative termination according to the configured lifetime policy
```

Optional cooperative strategies include close-stdin, application-protocol shutdown, POSIX signals and Windows console-control events where actually supported. They are not semantically equivalent and must not be represented as one guaranteed portable action.

Structured cancellation:

```text
request cancellation
→ optionally run configured cooperative strategy
→ close owned input/pipes as required
→ wait configured cleanup grace period if supported
→ force_stop according to lifetime policy if still running
→ settle outstanding I/O ownership
→ wait/reap direct child
```

Process-pipe and provider I/O during teardown follows the terminal-settlement rules in **§3.4**. Provider/process cleanup failures must be reported. A timeout may change which termination action is attempted, but it does not bypass I/O/resource settlement or direct-child reaping.


---

# 14. Minimal implementation scope and deferred features

## 14.1 MVP — 51A: authority + I/O context

- Explicit `ProcessContext` bootstrap with sliced authority.
- Resource-bound `IoProvider`; no ambient provider lookup.
- Conservative static I/O effects, target capability checks and provider-neutral portable semantics.
- Basic provider/resource lifetime safety.

## 14.2 MVP — 51B: path + filesystem core

- Build-configured path scopes as path values, `path_join`, path/string distinction.
- Portable `FsRoot`/`Dir` confinement (including symlink-race-safe behavior or explicit unsupported target).
- Receiver-based `FsScope.open/create/open_options/read_file/write_file/read_to_string/write_string` helpers; allocating read helpers require explicit `ByteLimit`.
- Minimal metadata and basic relative directory operations.
- Cursor and positioned `File` interfaces.

## 14.3 MVP — 51C: composable I/O + codec integration

- `Reader`, `Writer`, `ReadAt`, `WriteAt`, optional `Flush`.
- Borrowed-slice primitives plus `IoBuffer`/`IoBufferMut` owned handoff with explicit initialized-length/spare-capacity tracking.
- Default vectored methods on the base protocols with native override paths.
- `ByteLimit`; `read_exact`, `write_all`, `read_at_exact`, `write_at_all`, `copy_into`, high-level bounded/unbounded-explicit `copy_to`.
- Caller-provided chunk buffers; basic `BufReader`/`BufWriter`.
- Extensible incremental `DecodeCodec`/`EncodeCodec`, `Decoder`/`Encoder`, semantic byte/text output domains.
- Fluent built-in `.decode(.codec)` / `.encode(.codec)` adapters; generic constructor path for custom codecs.
- Phase 50 cross-phase specification amendment for protocol placement.

Additional bundled encodings may ship independently of the OS MVP.

## 14.4 MVP — 51D: process core

- Explicit process-spawn authority.
- `Command`, `ChildProcess`, `Stdio`, exit status.
- `ProcessLifetimePolicy` with `IsolatedChild` and `ManagedGroup`.
- `spawn`, `wait`, `force_stop`, `detach` and structured `run`.
- `Command.output()` with bounded concurrent stdout/stderr draining and direct-child reaping.
- Environment/cwd configuration without hidden globals.
- Safe cancellation/teardown with honest managed-group guarantees.

## 14.5 Deferred advanced facilities

```text
memory mapping
selective/deterministic recursive walk
filesystem watchers
atomic file replacement and temporary-file transactions
advanced process sessions / uid / gid controls
strong contained-process-tree facilities (cgroups, PID namespaces, restrictive Job containment)
advanced Windows console-control / breakaway tuning
fine-grained ACL / native metadata / extended attributes
system-wide sandbox enforcement / runtime permission prompts
advanced provider scheduling policies
lending chunk/line iteration syntax
high-level subprocess pipeline DSL
```

Deferral does not permit designing the MVP in a way that makes these impossible later.

---

# 15. Required correctness and regression tests

## 15.1 Authority, paths, confinement

- Same receiver-based bounded `scope.read_file(path, limit)` API works through `FsRoot` and descendant `Dir`.
- `OpenOptions` rejects invalid portable flag combinations before the platform open call.
- Exclusive creation fails when the destination already exists.
- Target-specific option extensions do not change portable flag semantics.
- Named build scopes are path values; they do not grant ambient OS access.
- `..` within root allowed; beyond-root escape rejected.
- Symlink/reparse-point escape and time-of-check/time-of-use mutation attacks rejected or secure `FsRoot` support is unavailable.
- Linux secure-root conformance exercises `..`, relative symlinks, absolute symlinks, magic links and concurrent rename/mount/path mutation against the rooted resolver.
- Windows secure-root conformance exercises reparse-point redirects and concurrent replacement/traversal races against the handle-relative implementation.
- A provider may not advertise `Target.has_secure_fs_root` until the target-specific confinement suite passes.
- Absolute path does not override a restricted root.
- Source location and project resource scopes remain separate after packaging/relocation.
- Native non-UTF-8 paths round-trip on supporting platforms.

## 15.2 I/O protocol and completion

- `read` and `write` can return short counts; generic loops handle them.
- A nonempty `read` never returns zero for transient no-progress; zero remains unambiguous EOF on the blocking/suspending Reader surface.
- Evented/completion providers preserve the same EOF and partial-progress semantics as threaded providers.
- Allocating/read-all operations reject limit exhaustion distinctly from allocation failure.
- `.unlimited` allocation/transfer behavior is explicit in source; omission never means unbounded growth.
- Zero-length read returns zero without falsely signaling EOF to the caller's algorithm.
- `read_exact`/`read_at_exact` report `UnexpectedEof`.
- `write_all`/`write_at_all` report zero progress instead of looping forever.
- Positioned loops advance absolute offset correctly and reject arithmetic overflow.
- Positioned operations do not mutate cursor state, including under concurrent access.
- Writer `flush` does not masquerade as file `sync`.
- Provider remains valid until all in-flight operations release it.
- `Slice<u8>` is never constructed over uninitialized spare capacity.
- `Array<u8>.with_capacity(N)` can be handed to `read_buf` without zero-filling its spare capacity.
- Successful `read_buf` advances initialized length by exactly committed progress.
- `ReadBufferError.count` preserves initialized partial input and the returned buffer length reflects that progress.
- `WriteBufferError.count` preserves the original initialized buffer and reports consumed progress.
- Dynamic `Reader` values dispatch `read`/`read_vectored`, while generic `read_buf<B>` requires static dispatch.
- `WriteAt` operations on append-mode resources honor the absolute offset contract or return `InvalidMode`; they never silently append.
- Owned `IoBuffer` handoff prevents caller reuse while pending and returns/reclaims ownership only after safe settlement.
- Vectored default methods match scalar semantics and native overrides preserve partial-transfer behavior.
- `copy_to` never bypasses semantic wrappers unless endpoints expose an explicitly compatible direct-transfer capability.

## 15.3 Borrow, threads and cancellation

- Concurrent `read_at`/`write_at` require shareable handles/backends and legal buffer captures.
- Two disjoint split mutable slices may be processed by scoped tasks when their thread properties permit.
- Two unproven dynamic array indices are not accepted as inherently disjoint.
- `task_scope` failure requests sibling cancellation and settles according to the single §3.4 operation lifecycle before return.
- Cancellation-request races cover all three outcomes: acknowledged cancellation, ordinary success after request, and ordinary failure after request.
- A cancellation request racing with ordinary completion may yield successful/ordinary failure completion; resources and side effects are still accounted for.
- Provider choice may alter cancellation acknowledgement latency but not the ownership/settlement contract.
- First observed failure preserved; extra errors retained in stable display order.
- Borrowed in-flight I/O may not use freed buffers after task cancellation or scope exit.
- Owned-buffer operations may retain the moved buffer/provider lease after logical task cancellation without retaining a caller borrow.
- `parallel` rejects `MaySuspend`/`OpaqueIO`; `task_scope` accepts I/O under its ordinary rules.
- A blocking provider and an evented provider preserve the same source-level API and effect soundness.

## 15.4 Encoding

- UTF-8 split across chunk boundaries decodes correctly (e.g., `F0 9F 98` followed by `80`).
- Truncated final multibyte sequence is rejected in strict mode.
- Replacement mode works only when selected explicitly.
- Text-domain decoders never successfully produce malformed UTF-8 text.
- Binary codecs such as Base64 may produce arbitrary bytes without being forced through a UTF-8 contract.
- Built-in codecs work through fluent `reader.decode(.codec)` / `writer.encode(.codec)` adapters.
- A third-party codec works through `Decoder.new` / `Encoder.new` and optional named extensions without compiler modification.
- Encoder finalization writes trailing encoding state and reports failure.
- `read_to_string` performs UTF-8 validation and no implicit heuristic encoding detection.

## 15.5 Process

- No process creation without explicit `ProcessAuthority`.
- `Command.output()` drains piped stdout and stderr concurrently and cannot deadlock merely because either pipe fills.
- Output-limit failure preserves bounded partial output, terminates according to lifetime policy, settles pipes and reaps the direct child.
- `ManagedGroup` targets standard descendants remaining in the configured POSIX process group / Windows Job Object without claiming hostile non-escape containment.
- Structured `run` completes/reaps child and closes pipes under success, error and cancellation.
- Manual `spawn` follows explicit wait/stop/detach ownership rules.
- Forced termination has platform-appropriate contract without fictitious universal graceful signal.
- Output capture limit failure safely tears down child.
- Child inherited pipe preventing EOF is governed by cleanup timeout policy.
- `cwd` based on `FsRoot` is not represented as child syscall sandboxing.

---

# 16. Cross-phase changes to record

| Existing design | Phase 51 dependency or required update |
|---|---|
| Phase 50 — Core Standard Library | Add/freeze `core.io`, `core.encoding` and their `alloc` wrappers; preserve `core → alloc → std`; no new compiler-special `Decoder`/`Encoder` types. Resolved at Phase 50 §6.3 (`P50-09`): `core` owns the allocation-free borrowed protocols/codecs; `alloc.io` owns `IoBuffer`/`IoBufferMut`/`IoWriteRegion` and the allocating wrappers; `std` providers implement the shared protocols. |
| Result / enum extraction / `try ... else` | Freeze `Result.map_error(mapper)` as the explicit residual-type composition mechanism used by Phase 51; `else return` propagates the already-transformed residual and does not perform arbitrary conversion search. |
| Interfaces / generic methods / named extensions | Formalize associated error/domain types, default vectored methods, contextual built-in codec overloads and generic codec extension activation; imported optional extensions remain explicit. |
| Ownership / lifecycle / pointers / `trusted` | Reuse `read`/`write`/`move`, `NeedsDrop`, raw-handle transfer, trusted raw-to-safe conversions, borrowed buffer lifetime rules and owned `IoBuffer` handoff; `IoWriteRegion.commit` is trusted provider-only initialization proof. |
| Fixed and dynamic arrays / slices | Keep `Slice<u8>` as the no-allocation borrowed byte view; define address-stable owned regions for `IoBuffer`; define/check nonoverlapping mutable slice partitions through the general borrow model. |
| Build generation / project configuration (Layer C) | Resolve `scope_path` using declared inputs, stable build identity and deployable resource-base semantics; no second path generator or implicit authority. |
| Globals and module initialization | Do not derive authority from importing `std.fs`; no ambient runtime provider or hidden import side effects. |
| Async and parallel | Record fail-fast `task_scope` integration, conservative suspension/opaque I/O effects, static `parallel` restriction, backend capability/lifetime handling and any required amendment to existing frozen cancellation rules. |
| FFI and native ABI | `RawOsHandle`/platform APIs are explicit foreign boundaries; safe wrappers preserve ownership and validation. Secure `FsRoot` backends may use target-native rooted-open facilities behind `trusted`, but must pass the confinement conformance gate before advertising support. |

**Specification numbering audit:** The provided Phase 50 draft calls its fixed-array material “Phase 47”, whereas the supplied changelog also lists `phase-47-async-parallel.md` under Phase 47. This document deliberately names those cross-phase dependencies by **subject** rather than silently selecting one conflicting numeric label. Resolve the phase index in the canonical project before freezing cross-references or updating the frozen changelog.

---

# 17. Freeze contract, required dependencies and security gates

## 17.1 Normative freeze set

1. `ProcessContext` is bootstrap-only by convention/lint; reusable APIs receive sliced capabilities.
2. Resource operations use the provider/backend bound at creation; no ambient `IoProvider.current()`.
3. Paths and configured `scope_path` values describe location, never authority.
4. `FsRoot` provides confinement, and every descendant portable `Dir` inherits it.
5. `FileSystem` (provider), `FsRoot` (authority), `Dir` (scoped directory) and `File` (resource) remain distinct.
6. `FsRoot` and `Dir` expose filesystem operations through receiver-based `FsScope` methods.
7. `OpenOptions` is the full portable file-open configuration path; invalid flag combinations fail before platform open, and native-only options arrive through explicit target extensions.
8. `Reader`/`Writer` retain minimal borrowed initialized-`Slice<u8>` cursor primitives with `write self`.
9. `Slice<T>` always denotes initialized values; uninitialized I/O spare capacity is represented by opaque `IoWriteRegion`, never a fake mutable slice.
10. `IoBuffer` exposes initialized bytes; `IoBufferMut` exposes write-only spare capacity for owned completion I/O.
11. `IoWriteRegion` raw lowering and `commit(written)` are trusted provider-only operations; `commit` advances initialized length only for bytes proven written by the completed operation.
12. Owned `read_buf`/`read_at_buf` require `IoBufferMut`; owned write operations require readable `IoBuffer`.
13. Read/write owned-buffer errors preserve partial `count` and return the buffer; read error progress is reflected exactly in initialized length.
14. All pending I/O follows the single §3.4 lifecycle; `CancelRequested` is non-terminal, cancellation may race ordinary completion, and ownership/lifetime remains valid until terminal settlement.
15. `ReadAt`/`WriteAt` retain position-preserving `read self` semantics subject to concrete thread safety.
16. Every `WriteAt` operation either honors the supplied absolute offset or fails explicitly; append-mode handles must never silently append a positioned write.
17. Vectored I/O is expressed as default methods on the existing base protocols; native implementations may override them.
18. Phase 48 dispatch rules apply: non-generic Reader/Writer/ReadAt/WriteAt methods may dynamically dispatch; generic owned-buffer methods are static-only without invalidating the interface's dynamic surface.
19. `read_exact`, `write_all`, `read_at_exact`, `write_at_all` provide completion-on-success, not transactions or durability.
20. `copy_into` is the explicit caller-buffer/no-hidden-allocation copy primitive.
21. High-level `copy_to` may select provider-native direct transfer only when endpoints permit semantic bypass; otherwise it falls back generically.
22. Shared-array task mutation requires proven disjoint borrows; runtime index intentions alone do not prove disjointness.
23. `task_scope` owns I/O concurrency and structured cancellation; owned-buffer handoff may decouple memory reclamation from a cancelled task without pretending side effects have stopped.
24. `parallel` remains CPU-only in the MVP, enforced through static effects.
25. Raw byte transport never takes text-encoding parameters.
26. `DecodeCodec`/`EncodeCodec` are incremental library protocols with explicit semantic input/output domains, allowing binary transforms and validated text codecs.
27. Built-in/common codecs use fluent `.decode(.codec)` / `.encode(.codec)` adapters implemented by the standard library, not compiler opcodes.
28. User-defined codecs use `Decoder.new` / `Encoder.new` and may opt into named-extension ergonomics.
29. Application code should not manually drive `DecodeStep` loops; `Decoder`/`Encoder` wrappers own the state machine.
30. Process spawn requires explicit authority.
31. `Command.output()` drains piped stdout/stderr concurrently, with explicit bounds, deterministic settlement, direct-child reaping and partial-output preservation on limit failure.
32. `ProcessLifetimePolicy.IsolatedChild` manages only the direct child; `ManagedGroup` maps to an OS group/job and cleans up accessible standard descendants without promising hostile non-escape containment.
33. Structured `run`/`output` always settle and reap their direct child; orphan/leaked descendants and zombies are distinct lifecycle concepts.
34. Portable teardown does not invent universal graceful signaling.
35. Project resource scopes are relocatable/deployment-aware and separate from source-location constants.
36. Examples and normative APIs use `Option<T>` and `try ... else` rather than `T?` / postfix `?`.
37. `ByteLimit` makes bounded versus deliberately unlimited byte growth/transfer explicit; allocating/read-all APIs do not silently default to unbounded memory growth.
38. Reaching a finite byte limit before logical completion is an operation error, not merely an allocation hint; allocation failure remains distinct.
39. `Reader.read` preserves the simple nonempty-buffer rule `0 == EOF`; providers/wrappers may not surface transient zero progress as false EOF.
40. Runtime/backend selection may change scheduling, batching, performance and cancellation latency, but not portable ownership, EOF, progress, positioned-I/O, cleanup or static-effect semantics.
41. Cancellation is a request that can race ordinary completion; successful/ordinary-error completion after a cancellation request remains semantically real and must be settled/accounted for.
42. `Result.map_error(mapper)` is the explicit error-domain composition mechanism used by Phase 51; `try ... else return` never performs arbitrary hidden error conversion.
43. `FsRoot` is a security contract: a provider may advertise secure-root support only after a race-resistant target strategy passes the confinement conformance suite.
44. Linux `openat2`-class beneath-root resolution is the reference production strategy for the current root semantics; textual `realpath`/prefix validation is insufficient.
45. Windows secure-root support requires validated handle-relative traversal with explicit reparse-point handling; until that implementation passes conformance, secure-root support remains unavailable rather than weakened.


## 17.2 Required cross-phase dependencies

These are not optional naming choices; Phase 51 implementation depends on them being recorded in the canonical cross-phase specifications.

### Result error composition

The core/library Result design must expose:

```tn
Result<T,E>.map_error<E2>(
    mapper: function(move E) -> E2,
) -> Result<T,E2>
```

with the ownership semantics defined in §2.1.

Contextual enum constructors such as:

```tn
.map_error(.Fs)
```

may be used when they satisfy the mapper type. The explicit lambda form remains semantically equivalent.

### Async/task-scope settlement

The canonical async specification must agree with the lifecycle in §3.4 and the structured scope rules in §10. If a previously frozen rule differs, the discrepancy requires an explicit amendment before implementation.

## 17.3 Security implementation gates

Security gates have higher implementation priority than naming, storage or convenience decisions.

### Secure `FsRoot`

Before a target/provider may expose:

```text
Target.has_secure_fs_root == true
```

it must have:

1. a documented rooted-resolution strategy;
2. no path-string prefix-check fallback represented as secure confinement;
3. symlink/reparse-point escape tests;
4. concurrent rename/replacement/race tests;
5. target-specific adversarial regression tests;
6. a failure mode that reports unsupported security semantics rather than silently weakening the contract.

Initial gates:

```text
Linux
    implement and validate openat2-class rooted resolution

Windows
    implement and validate handle-relative + reparse-aware traversal

Other native targets
    unavailable until an equivalent rooted strategy passes conformance
```

A provider that fails this gate may still expose unrestricted/native filesystem facilities through the appropriate authority, but it may not claim `FsRoot` confinement.

## 17.4 Non-semantic / implementation freedom

The following may still be refined without reopening Phase 51 semantics:

- Exact public naming and physical association of `FileSystemAuthority`, `FsScope`, `IoProvider` and environment capability types.
- Exact public spelling/storage width of `ByteLimit` and limit-exhaustion error names.
- Exact concrete representation of `IoWriteRegion` and provider-internal raw-parts glue.
- Pooling/recycling policy for owned I/O buffers.
- Exact direct-transfer capability negotiation and whether `copy_to` is surfaced as a method, generic extension or free algorithm.
- Provider storage/ownership strategy in zero-cost statically specialized versus dynamic cases.
- Detailed target capability registry beyond the frozen secure-root semantic gate.
- Final interface associated-type syntax.
- Exact project JSON/build syntax and packaging resource-base mapping.
- Exact `Encoder.finish` obligation diagnostics/typestate and bundled codec inventory.
- Exact contextual-value/overload spelling for built-in `.decode(.base64)` / `.decode(.utf8)` and codec domain-marker types.
- Lending iteration protocol for zero-copy lines and reusable chunks.
- Exact result-bearing `task_scope`/`join_all` surface, provided it preserves §3.4/§10 semantics.
- Fine-grained native process options, cleanup grace-period defaults and advanced contained-tree facilities.

These choices must not weaken the frozen invariants on explicit authority, secure confinement, initialized memory, owned-buffer progression, partial I/O progress, absolute positioned I/O, dispatch boundaries, multi-pipe settlement, direct-child reaping or managed-group honesty.

---

# 18. Non-normative design research notes

This section records external design lessons that informed the backend-neutral I/O refinements retained by Revision 5. It is rationale, not a compatibility goal.

Zig 0.16 moved blocking/nondeterministic operations behind an explicit I/O interface, separated streaming from positional file operations, unified generic reader abstractions, uses vectored reader operations with defaults, makes allocating reads accept explicit limits, and treats cancellation as a request that may race successful completion.

TypedNative imports the architectural lessons, not Zig's surface API.

## 18.1 Ideas imported

```text
backend-neutral source API
    → TypedNative resource-bound IoProvider

streaming vs positional I/O
    → Reader/Writer vs ReadAt/WriteAt

vectored I/O as part of base abstraction
    → default vectored methods, native override

initialized vs spare buffer state
    → IoBuffer/IoBufferMut/IoWriteRegion

generic stream transfer with backend optimization
    → copy_to with native direct-transfer hook/fallback

explicit limits for allocating reads
    → ByteLimit

cancellation may race completion
    → completion/result/resource accounting remains mandatory
```

## 18.2 Ideas deliberately not copied

TypedNative does not pass an `IoProvider`/I/O context into every resource method. The provider is bound when authority/resources are created:

```text
Zig-like explicit call-site context
    file.operation(io, ...)

TypedNative
    fs/resource captures provider
    file.operation(...)
```

Both reject an ambient hidden provider; TypedNative chooses less repetitive call-site syntax.

TypedNative also does not adopt an explicit `EndOfStream` result solely because another I/O abstraction does. Its borrowed `Reader` keeps:

```text
nonempty read returns 0
    → EOF
```

and instead prohibits spurious zero-progress results. Evented providers suspend until progress/EOF/error, while any true nonblocking polling API must use a distinct contract.

Finally, TypedNative does not expose a Reader's internal buffering indices as part of the public protocol. Buffering remains compositional through `BufReader`/`BufWriter`, while uninitialized-capacity safety is enforced by `IoWriteRegion`.

## 18.3 Revision 5 hardening rationale

Revision 5 adds no new I/O backend family. It closes four design-quality gaps discovered during review:

```text
error composition
    explicit Result.map_error instead of hidden conversion

secure confinement
    target/provider security gate instead of generic prose only

cancellation
    one normative state machine instead of repeated local definitions

document navigation
    contents + quick-reference for a large frozen design
```

The security gate is intentionally stricter than ordinary implementation freedom: inability to provide race-resistant rooted traversal means that provider does not implement secure `FsRoot`.

## 18.4 Revision 5 conclusion


The external comparison strengthens, rather than replaces, the Phase 51 architecture:

```text
authority explicit
provider resource-bound
one backend-neutral API
borrowed + owned buffer paths
streaming + positioned operations
vectored defaults
explicit byte limits
optimized semantic transfer
cooperative cancellation with mandatory settlement
```

The purpose of these lessons is to reduce accidental backend coupling while preserving TypedNative's stronger ownership and initialized-memory model.

