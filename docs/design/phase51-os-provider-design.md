# Phase 51 — the OS provider: from handles that grant nothing to a first working filesystem, environment and process

> **Status:** Design draft, 2026-11-21, **not normative**. It plans the *provider increment* that Phase 51 (rev 19) leaves
> blocked: the runtime and library work that makes `ProcessContext` grant something. It changes no frozen phase document.
> Every rule it would add to a phase is listed in section 7 and needs its own CHANGELOG entry and revision first.
>
> **Reads:** [Phase 51 specification](../plans/phase-51-os-filesystem-process-library.md) (rev 19, sections 2.1-2.3, 4, 6),
> [Design rev 5](typednative_phase_51_os_filesystem_process_library_rev5.md) (sections 3, 5, 13, 14, 17.3),
> `docs/status/phase-51.md`, the runtime (`crates/runtime-c/src/lib.rs`) and the standard-library skeleton
> (`crates/resolve/src/stdlib.rs`: `std.fs`, `std.env`, `std.process`, `std.context`).

## 1. Scope, non-goals, terminology, prior rules

### 1.1 The problem

Phase 51 specifies authority, the I/O protocols, the codecs and the portable `OpenOptions`, and all of that is implemented.
What is **not** implemented is any operation that touches the operating system: `FileSystemAuthority`, `ProcessAuthority`
and `EnvironmentView` are field-less handles, `std.net` is an empty module, and `FsError` has only the two arms the library
itself produces (`InvalidOptions`, `InvalidMode`). A program cannot open a file, read its arguments or start a process.
The specification names the blocked rules (P51-08, P51-10/P51-16, P51-11-R1, P51-13/P51-20, P51-22) and says they wait for
"the provider increment". This document is that increment's design.

### 1.2 In scope

1. How the runtime reaches the OS (the mechanism), and how a call is bracketed against the collector.
2. The first working slices: **environment and arguments**, **a confined filesystem** (`FsRoot`, `Dir`, `File`), and the
   **process core** (`Command`, `ChildProcess`), in that order.
3. The error domain, the path model and the confinement strategy the first slices use.
4. What can be verified on this repository's only exercised target (Windows) and what is written but unverified (POSIX).

### 1.3 Non-goals

- **Networking.** `std.net` is an empty module and the Phase 51 Design has no socket model. It needs its own Design (deferred,
  section 6).
- Everything in Design section 14.5 (memory mapping, recursive walk, watchers, atomic replacement, sessions, strong process
  containment, ACLs, sandbox enforcement, scheduling policies, lending iteration). The mechanism chosen here must not make
  them impossible, and none gets a rule.
- An evented, `io_uring` or IOCP provider. The Design allows them behind the same API (section 3.5); v1 ships one provider.
- A change to the I/O protocols of Phase 50 section 6.3 or to the codecs.

### 1.4 Terminology

| Term | Meaning |
|---|---|
| **the blocking provider** | The one v1 provider: each operation runs on the calling thread and returns when the OS call returns. Not named in the public API (the API never names a provider; Design 3.5). |
| **provider function** | A runtime C function `tn_os_*` that performs one OS operation and is declared to the library as `extern(native)`. |
| **module root** | The package's `src` (or its root); unrelated to `FsRoot`. |

### 1.5 Prior rules this design retains (no change)

- Authority is explicit and resource-bound; no ambient provider (spec 2.1, P51.2.1.u5/u6). `@trusted_access` keeps the four
  handles unforgeable outside their module (rev 16, P51.2.1.u8).
- `0` from a non-empty borrowed read is EOF (spec 2.4); positioned operations do not move the cursor (Design 6.5).
- `FsRoot` confinement is a security contract that a target may claim only after the conformance gate (Design 5.3, 17.3).
- Effects are static: calls that may suspend or perform opaque I/O are summarized conservatively (spec 2.3).

## 2. Decisions

IDs are local to this document (`OS-D<n>`). Status uses the AUTHORING states. "Verified" below means read in the code on
2026-11-21, not exercised.

| ID | Decision | Status |
|---|---|---|
| **OS-D1** | **One provider, blocking, on the calling thread.** No thread pool, no event loop. Rationale: it satisfies every semantic the Design requires (3.5), has no pending-operation state, and is the only one testable here. | CLOSED |
| **OS-D2** | **The mechanism is the runtime's `tn_os_*` functions plus `extern(native)` declarations in the library**, the same pattern as `tn_channel_*`, `tn_clock_monotonic_ns` and `tn_dl_*`. No new compiler feature. The functions have Windows (`*W` Win32 + `ntdll`) and POSIX branches; the POSIX branch is compiled on every `cargo test` by the stub-header check that `runtime-c/tests/posix_backend.rs` already runs. | CLOSED |
| **OS-D3** | **Return convention:** a provider function returns an `i64`; `>= 0` is the result, `< 0` is `-(kind)` of a closed set of error kinds. The raw OS code of the last failure is available through `tn_os_last_code()` (thread-local). The library maps the kind to `FsError` and attaches the code. | CLOSED |
| **OS-D4** | **A blocking provider call is bracketed against the collector.** The runtime documents that a thread that blocks without a safepoint must leave the registry (`tn_gc_thread_exit`, lib.rs:750). A provider function therefore marks the thread *parked in native code* for the duration of the syscall and back afterward, so a collection started by another thread does not wait for a read that may take unbounded time. The collector is non-moving, so a buffer handed to the OS is never relocated; it stays reachable through the caller's frame (conservative scan). The marking mechanism (a new `tn_gc_blocking_begin/end`, or `thread_exit`/`thread_enter`) is INTERNAL; the observable limit is "no deadlock between a blocked read and a collection". | CONSTRAINED |
| **OS-D5** | **`File` holds a raw OS handle (`u64`) and is `Movable`, `NeedsDrop`, not `Copyable`.** Drop closes it; an explicit `close(move self): Result<void, FsError>` exists for callers that need the close error (Design 5.6). No handle table: the move-only rule already forbids double close, and `@trusted_access` forbids forging. | CLOSED |
| **OS-D6** | **The cursor lives in the `File`, not in the OS.** Every transfer uses an explicit offset (`pread`/`pwrite` on POSIX; `ReadFile`/`WriteFile` with an `OVERLAPPED` offset on a synchronous Windows handle), so `ReadAt`/`WriteAt` never disturb the cursor on either OS (on Windows an `OVERLAPPED` offset *does* move the OS file pointer, which is why the OS pointer is never used). Cursor operations (`Reader`/`Writer`) read the TN-side cursor and advance it by the bytes transferred. Append mode uses the OS append flag (`O_APPEND` / `FILE_APPEND_DATA`), and `write_at` on an append-mode file is `FsError.InvalidMode`, which is the emitter P51-22 asks for. Non-seekable handles (pipes, child streams) are a different resource and have no cursor. | CLOSED |
| **OS-D7** | **`File` implements `Reader`/`Writer`/`ReadAt`/`WriteAt`/`Flush` with error domain `FsError`** (the provider's own domain; `IoError` stays the canonical small domain and callers compose with `Result.map_error`, spec 3). Short reads and writes are returned as they are; an interrupted call (`EINTR`) is retried inside the provider function, never surfaced. | CLOSED |
| **OS-D8** | **`FsError` is closed to: `InvalidOptions`, `InvalidMode`, `InvalidPath`, `NotFound`, `PermissionDenied`, `AlreadyExists`, `NotADirectory`, `IsADirectory`, `DirectoryNotEmpty`, `NoSpace`, `EscapesRoot`, `Unsupported`, `Other(i32)`.** `Other` carries the raw OS code. The kind-to-arm mapping is a table in the implementation (Windows `GetLastError`/`NTSTATUS`, POSIX `errno`); the arms, not the table, are the contract. | CLOSED |
| **OS-D9** | **A path is bytes in the platform's native text form, and text encodings are explicit conversions.** `Path` (owned) and `PathSlice` (borrowed) hold `u8` units: **raw bytes on POSIX** (any name is representable) and **WTF-8 on Windows** (UTF-8 extended to carry unpaired surrogates, so every Windows name round-trips; the runtime converts WTF-8 to UTF-16 for the `*W` calls). Valid UTF-8 text is always a valid path on both. Conversions are explicit and use the `core.encoding` codec machinery of Phase 50 (the same `DecodeCodec`/`EncodeCodec` contracts, so a user codec works): `Path.from_text(StringSlice)` (infallible), `Path.from_encoded(bytes, codec)` for any supported source encoding (UTF-8, UTF-16LE and any codec a user supplies, such as Latin-1), `PathSlice.to_text(): Result<String, PathEncodingError>`, `PathSlice.to_text_lossy()` and `PathSlice.encode(codec)` for the reverse direction. `EnvironmentView` offers both forms: `args()`/`var()` as lossy text and `args_os()`/`var_os()` as exact `Path`s. The portable separator is `/`. In a confined scope an **absolute path, a drive or `:` component, a backslash on Windows, an embedded NUL or an empty component** is `InvalidPath`. | CLOSED (owner decision 2026-11-21: several encodings must be supported) |
| **OS-D10** | **Confinement is handle-relative and per component.** `FsRoot.open_root(host_path)` opens a directory handle once; every later path resolves component by component *from a handle*, never by joining text. **Windows:** `NtCreateFile` with `OBJECT_ATTRIBUTES.RootDirectory`, each component opened with `FILE_OPEN_REPARSE_POINT`; **v1 rejects every reparse point it meets** (symlink, junction, mount point) with `EscapesRoot`. This is stricter than the Design, which allows a link that stays inside the root; the stricter rule is a safe subset. **Owner decision 2026-12-04: the stricter rule is final for v1** (no link is ever followed, so confinement never resolves a link target); following an in-root link would need a new owner decision, a spec revision and an adversarial suite. **POSIX (as built):** `openat` relative to the walked directory descriptor with `O_NOFOLLOW` (and `O_DIRECTORY` for a component), the per-component no-follow strategy, which is race-resistant without `openat2`; a directory opened as a file is `IsADirectory`, as on Windows. `..` is resolved by the library's stack of verified directory handles (an ascent closes and pops one), never by the kernel and never lexically. | CONSTRAINED |
| **OS-D11** | **The secure-root gate is a runtime outcome.** `open_root` returns `Err(FsError.Unsupported)` on a target whose confinement has not passed the conformance suite. In v1 that is every target except Windows (the only one this repository can run); the Linux branch is written, compiled on every test run, and stays `Unsupported` until the suite is run on a Linux host and the constant is flipped. This closes P51-16's "unavailable outcome" without a compile-time capability fact (OS-Q5). **Landed 2026-11-24:** Windows passed the I5 conformance suite (`crates/driver/tests/os_confinement.rs`), so its row may claim secure confinement; the Linux branch is still compiled only and keeps answering `Unsupported` (I6). **Landed 2026-11-24 (Linux):** the same suite, run under POSIX rules, passed on Linux (WSL2, glibc, ext4) and failed without `O_NOFOLLOW`, so `open_root` is enabled on `linux` as well; macOS and every other target keep answering `Unsupported` (Phase 51 rev 27). | CLOSED |
| **OS-D12** | **Environment and arguments come from the runtime, captured at entry.** The generated `main` today takes no `argc`/`argv` (no occurrence in `codegen-llvm`; verified by search, not by running). It must receive them and call `tn_process_init(argc, argv)` before the context is built. `EnvironmentView` then offers `args()`, `var(name)`, `vars()` and `current_dir()`; decoding from the OS encoding is **lossy** (invalid sequences become U+FFFD) in v1, and a raw form is deferred. The handles stay field-less; they carry no secret because `@trusted_access` already stops forgery. | CLOSED |
| **OS-D13** | **Effects need no new mechanism.** A call to a function with no MIR body (every `extern(native)`) already gets unlocalized opaque `memory`, `io` and `global` effects in the alias analysis (`analyses/src/alias.rs`, "Unknown callee", lines 532-545; verified by reading), and the summary propagates through the library wrappers. A `parallel` body that calls the provider is therefore rejected by the existing Phase 47 rule. A fixture must pin it. | CLOSED |
| **OS-D14** | **Cancellation is observed at the next operation boundary.** A blocking syscall cannot be interrupted, and there is no pending completion state, so the lifecycle of Design 3.4 (an in-flight operation owns the buffer until settlement) is satisfied trivially: an operation is settled before it returns. Structured cancellation (`CancelCheck`) takes effect between operations. This is the honest statement of P51-17 for the blocking provider. | CONSTRAINED |
| **OS-D15** | **Process core is `Command` / `ChildProcess` / `Stdio` / `ExitStatus`**, as in Design 13.1-13.4, with `IsolatedChild` only. Windows: `CreateProcessW` with inheritable pipe handles and `STARTF_USESTDHANDLES`; POSIX: `posix_spawn` with file actions. `output()` drains stdout and stderr concurrently into `ByteLimit`-bounded buffers (the Design's two-pipe settlement rule). **A `ChildProcess` carries a finish obligation:** it must be consumed by `wait`, `force_stop` or `detach`, and dropping one that was not is an **error** (owner decision 2026-11-21). `ManagedGroup` stays deferred. | CLOSED for the obligation; the diagnostic's stage is OS-Q6 |
| **OS-D16** | **A native test may declare parameters, and the harness passes them.** Owner decision 2026-11-21, option 2. A parameter is recognized **by type**, the way `main` recognizes `ProcessContext` (owned by module path, so a user type of that name is inert): `std.context.ProcessContext` (the same value `main` would get, so test code is written like application code) and `std.testing.TestEnv` (the per-test writable root, `scratch: FsRoot`, over `TN_NATIVE_TEST_DIR`, and the read-only package root, `package: FsRoot`, over `TN_TEST_PACKAGE_ROOT`, both already set by the runner). Each type may appear at most once, in any order; any other parameter type, a generic or a repeated one stays **E3208**. A test without parameters is unchanged. *Option 1 (a global `const context = get_context();`) is rejected by an existing rule:* a runtime-initialized global is **E4502** (Phase 45; no module initializer exists to run `get_context`), so the call could not execute before `main` and a `static let` would still need runtime initialization. | CLOSED |
| **OS-D17** | **`ProcessContext` gains a stdio slice** (owner decision 2026-11-21): `stdio: StdioAuthority`, a field-less `@trusted_access` handle like the other three. It yields `stdin()`, `stdout()` and `stderr()`, resources that implement `Reader`/`Writer`/`Flush` (no cursor, not seekable). Output goes through the **same C `stdout`/`stderr` streams that `print`/`println` use**, so a program that mixes the builtin `print` and `ctx.stdio.stdout()` keeps its order; `print` stays outside the capability model (a prelude builtin, unchanged). A hand-built `ProcessContext` was already `E4009`, so adding the field breaks no valid program. | CLOSED |
| **OS-D18** | **One provider error domain for every resource** (files, directories, stdio, pipes, child streams): the `FsError` of OS-D8. The name is a misfit for stdio and processes; renaming it to a neutral `OsError` is cosmetic and is OS-Q9, decided in I3 before the name spreads. | CONSTRAINED |

## 3. Observable behavior and invariants

1. **Nothing is ambient.** Without an authority value, no function in `std.fs`/`std.process`/`std.env` can be called;
   a `ProcessContext` can only come from the entry point. (Retained.)
2. **A provider call is atomic from the program's view:** it either completes with its result or fails with an `FsError`;
   there is no half-open resource. A `File` returned is open; a failed `open` leaves nothing to close.
3. **`..` cannot escape.** For any path accepted by a confined scope, the object finally opened lies under the root that
   scope was created from, including when another process renames or replaces components concurrently (the race the Design
   forbids a prefix check to answer, 5.3). Violations are `EscapesRoot`, never a silent success.
4. **Short transfers and EOF.** A read returns the bytes the OS delivered (possibly fewer than asked); `0` means EOF.
   A write returns the bytes accepted; `write_all` loops (Phase 50).
5. **Cursor independence.** `read_at`/`write_at` leave the cursor where it was, on every target.
6. **Close.** Dropping a `File` closes it and discards the close error; `close(move self)` returns it. A closed file cannot
   be used again (the move).
7. **No allocation in the provider.** A provider function allocates only C scratch memory freed before it returns (a UTF-16
   path copy); the caller owns every buffer that crosses the boundary. So the provider works unchanged under `TN_NO_GC`.

### Permitted divergence

- Which syscall implements an operation, and whether a short read is split or coalesced by the OS: IMPLEMENTATION-DEFINED
  within invariant 4.
- The numeric `Other(i32)` payload: target-specific by nature.
- Which source encodings ship in the standard library beyond UTF-8 and UTF-16LE: a user codec is always accepted (OS-D9).
- Timing and thread usage inside a call: INTERNAL.

## 4. Interactions with existing features

| Feature | Rule | Effect |
|---|---|---|
| Phase 50 section 6.3 (`core.io`, `alloc.io`) | `File` implements the shared protocols; the owned-buffer algorithms (`read_at_buf`, `write_at_all`) run unchanged over the blocking provider | retained |
| Phase 51 section 2.7 (`OpenOptions`) | validation runs first (already implemented); the provider receives a validated set | retained; `InvalidMode` gets its emitter (OS-D6) |
| Phase 47 (opaque effects, cancellation, `parallel`) | OS-D13, OS-D14 | retained; one fixture added |
| Phase 49 (`extern(native)`) | the provider functions are ordinary native declarations | retained |
| Phase 53 (dynamic-library provider) | precedent for a runtime provider with Windows/POSIX branches and a documented "verified on Windows only" row | retained as the model for the target-status table |
| Phase 18/20 (collector, `--no-gc`) | OS-D4 and invariant 7 | **needs a runtime entry** (the blocking bracket); no spec change if it stays INTERNAL |
| Phase 40 (`trusted`, `@trusted_access`) | provider wrappers are `trusted`; handles stay unforgeable | retained |
| Phase 32 section 5.6, Phase 44 section 25 (native tests) | OS-D16: a test may declare `ProcessContext` and `TestEnv` | **E3208 loosened** for those two types |
| Phase 33 (`target` facts) | OS-D11 avoids needing `target.has_secure_fs_root`; the closed fact set is not extended | retained |
| `ProcessContext` (spec 2.1) | OS-D12 makes the handles operative; OS-D17 adds the stdio slice | one added field |

## 5. Implementation increments

Each increment is a vertical slice with its own failing tests first and the full gate. All run on Windows here; the POSIX
branch of each is written in the same increment and checked by the existing header-stub compile, not executed.

| # | Increment | Needs | Verifiable now |
|---|---|---|---|
| **I1** | **Bootstrap, environment and standard streams.** `main` receives `argc`/`argv`; `tn_process_init`; `EnvironmentView.args/var/vars/current_dir` as lossy text (`args_os`/`var_os` need `Path` and arrived in Phase 51 rev 31 (2026-11-25)); `StdioAuthority` and the three stream resources (OS-D12, OS-D17). **I1a (environment) landed 2026-11-21 (Phase 51 rev 20); I1b (the stream resources and the blocking-call bracket of OS-D4) is next.** | OS-D2, OS-D12, OS-D17 | yes: a native test prints the arguments and a variable it sets, and reads a piped line |
| **I2** | **Runtime OS layer (landed 2026-11-22, runtime only: no source-visible rule, so no spec revision).** `tn_os_*` for open/read/write/seek-free positioned I/O/close/stat on a handle, the error mapping, `tn_os_last_code`, the collector bracket. No confinement yet: the functions take a *directory handle and a component*. | OS-D3, OS-D4, OS-D6, OS-D8 | yes: `crates/runtime-c/tests/os_*.rs` against temp files |
| **I3** | **`FsRoot` and `File` on Windows, and the test parameters.** `open_root`, `open`/`create`/`open_options`, the five protocols, `close`; the secure-root gate returns `Unsupported` elsewhere; `Path`/`PathSlice` and the encoding conversions (OS-D9); the harness passes `ProcessContext` and `TestEnv` to a test that declares them (OS-D16). **I3a/I3b landed 2026-11-22 (Phase 51 revs 22-24); I3c (test parameters, `std.testing.TestEnv`) landed 2026-11-24 (Phase 51 rev 25; Phase 32 rev 13, Phase 44 rev 34).** | I1, I2, OS-D5, OS-D7, OS-D9, OS-D10, OS-D11, OS-D16 | yes |
| **I4** | **Directory operations.** `open_dir`, `create_dir`, `remove_file`, `remove_dir`, `rename` (within the root), `metadata`, `read_dir` (names only), and the one-shot helpers `read_file`/`write_file`/`read_to_string`/`write_string` with `ByteLimit` (closes P51-11-R1: the result distinguishes limit exhaustion from `AllocError`). **Landed 2026-11-24 (Phase 51 rev 26; runtime `tn_os_create_dir`/`remove_file`/`remove_dir`/`rename`/`stat_at`/`list_dir`, the `std.fs` surface and `crates/driver/tests/os_dir.rs`).** | I3 | yes |
| **I5** | **The confinement conformance suite** (Design 17.3): junction and symlink escapes, `..` at every depth, components replaced between operations, a rename racing an open, an absolute path and a drive component. Passing it is what lets the Windows row say "secure". **Landed 2026-11-24: `crates/driver/tests/os_confinement.rs` (two tests). The static test covers `..` at every depth (including a last component that is InvalidPath), absolute/drive/backslash/alternate-stream/device names, a root-level and a depth junction refused by open/open_dir/create/create_dir/metadata/remove_file/remove_dir/rename (both directions), the junction listed by `read_dir`, file and directory symlinks when the host allows them, and a root opened through a junction whose `..` still cannot leave the target; the synchronized test replaces a held directory with a junction between operations (the held `Dir` keeps the verified object) and renames a file while it is open (the handle keeps the object).** **Recorded limits of the suite:** v1 still rejects every in-root reparse point (the suite pins the refusal, not an accepted in-root link); a component replaced *inside* one call is not interposed (not deterministic; replacement between operations is the handle-walk case the design names); the static test requires a host that can create junctions (privilege-free) and only exercises symlinks when developer mode allows them. | I3, I4 | yes: this host refuses to create symbolic links without developer mode, so the suite uses junctions (privilege-free) as the earlier `link escape` test of Phase 44 did |
| **I6** | **POSIX confinement run.** The POSIX branch executed on a Linux host and the gate flipped. **Unblocked 2026-11-24:** a WSL2 distro (real Linux kernel, ext4) now exists on this machine (`scripts/linux-probe.ps1`: the binaries are cross-built on Windows with zig, and `clang` in the distro is zig's), and the runtime's C layer (`runtime-c` tests `os_files`, `process_env`) passes there. The run found three runtime defects, now fixed: a symlink opened as a directory reported `NotADirectory` instead of `EscapesRoot` (`ENOTDIR` under `O_NOFOLLOW|O_DIRECTORY`), a second listing of one handle was empty (`dup` shares the directory offset; `rewinddir` added), and listing a non-directory was `Other` on Windows (now `NotADirectory` on both). **Done for Linux (Phase 51 rev 27):** the I5 suite (`os_confinement.rs`, host-dependent expectations chosen by the host) passed on Linux through the cross-built `tn`, including a directory replaced by a link between two operations and a file renamed while open, and failed when `O_NOFOLLOW` was removed (negative control); `open_root` is enabled on `linux`. **Not done:** macOS and other POSIX targets, other file systems and kernels, and a component replaced inside one call. Preparation landed: the POSIX `open` now refuses a directory opened as a file (`IsADirectory`, matching Windows and §2.14 item 5) and the branch is compiled by `posix_backend.rs` on every run; the Windows suite remains the evidence until a Linux run passes the equivalent cases. | a Linux host | **no** (recorded, like Phase 53's Linux row) |
| **I7** | **Process core** (`Command`, `ChildProcess`, `Stdio`, `output()`) with the finish obligation of OS-D15. **Landed 2026-11-24 (Phase 51 rev 28):** Windows and Linux, `IsolatedChild`, run-time finish obligation (OS-Q6), concurrent bounded `output()`; `run`, `Close` and `env_remove` followed in rev 29; `ManagedGroup` followed in rev 30 (owner decision 2026-11-24); a file-backed `Stdio` followed in rev 32 (owner decision 2026-11-25: `stdin_file`/`stdout_file`/`stderr_file`, `Stdio` unchanged); cooperative termination followed in rev 33 (owner decision 2026-11-25: `request_stop`, `SIGTERM` on POSIX, `Unsupported` on Windows); macOS remains. | I2, I3, OS-D15 | yes |

Order rationale: I1 is independent and unblocks every program that wants its arguments; I2-I5 are the filesystem and carry the
security gate; I7 follows I3 and uses the run-time drop check unless the owner chooses a compile-time one (OS-Q6).

## 6. Deferrals

| Item | Why the phase stays coherent | Closure |
|---|---|---|
| Networking (`std.net`: TCP, UDP, DNS, TLS) | the specification has no network rule; the module is a deliberate placeholder | its own Design, after I4 |
| Evented/`io_uring`/IOCP providers | the API is provider-neutral; the blocking provider meets every semantic rule | a measured need |
| In-root symlinks on Windows | rejecting all reparse points is a safe subset | the suite grows to cover them |
| Recursive walk, watchers, mmap, atomic replace, ACLs, process groups | Design 14.5 | their own increments |
| In-memory / test provider | useful, not required by any rule here | after I4 |

## 7. Open questions and the spec changes this design would need

| ID | Question | Impact | Resolution or safe deferral |
|---|---|---|---|
| **OS-Q1** | `open_project_root()` needs the build-declared `scope_path`; no `scope_path` exists in the compiler (search of `crates/` finds none). | the Design's headline example is blocked | *Resolved and implemented 2026-11-25:* Phase 44 rev 35 section 26 declares `scope_path` per target and Phase 51 rev 34 section 2.21 adds `open_project_root`/`open_scope` |
| **OS-Q2** | *Resolved 2026-11-21:* `ProcessContext` gains a stdio slice (OS-D17). Remaining: the Phase 51 revision that adds the field (spec 2.1) and the `StdioAuthority` name. | a Phase 51 rule change | at I1 |
| **OS-Q3** | *Resolved 2026-11-21:* option 2, test parameters recognized by type (OS-D16). *Landed 2026-11-24:* `std.testing.TestEnv`, the Phase 32 §5.6 / Phase 44 §25 revisions and the generated dispatcher (Phase 51 rev 25). | Phase 32, 44, 51 | resolved | at I3 |
| **OS-Q4** | *Resolved 2026-11-21:* byte-based `Path` with explicit encodings (OS-D9). Remaining: the conversion error type (`PathEncodingError`) and which codecs ship in the first revision (UTF-8 and UTF-16LE exist; others come from user codecs). | public spelling | at I3 |
| **OS-Q5** | Capability facts (`target.has_filesystem`, `has_secure_fs_root`, ...): the closed set of Phase 33 section 13 would grow. | a Phase 33 rev | OS-D11 makes it unnecessary for v1; revisit with a second provider |
| **OS-Q6** | *Decided 2026-11-21:* dropping a `ChildProcess` that was not waited, stopped or detached is an error (OS-D15). **Decided 2026-11-24 at I7: reported at run time** (the process ends with the message); the compile-time upgrade does not change the contract. (Was open: when it is reported.) A *compile-time* diagnostic needs a finish-obligation check the compiler does not have (the Design leaves `Encoder.finish` obligations as typestate to be decided); a *run-time* check in the drop terminates the process with `typednative: child process dropped without wait or detach`, which fits the abort policy of Phase 53 section 2.9 and needs nothing new. **Recommendation: run-time in v1**, with the compile-time diagnostic as a later upgrade that does not change the contract. | the stage of one diagnostic; blocks nothing else in I7 | decide at I7 |
| **OS-Q7** | Windows `OVERLAPPED` offsets on a synchronous handle are accepted by the OS, but the interaction with `FILE_APPEND_DATA` and with a handle opened by a different process is not verified. | OS-D6's append rule | measure in I2 before I3 builds on it |
| **OS-Q8** | The shape of `Other(i32)`: a payload variant, or a plain arm plus an accessor. | public spelling only | follows how enum payload variants print in the library today; decide in I3 |
| **OS-Q9** | Rename `FsError` to a neutral `OsError` now that stdio, pipes and child streams share it (OS-D18). | a public name, cheapest before `File` ships | decide at I3 |

### Spec changes this design implies (none made)

1. Phase 51: the `FsError` arms (OS-D8), `EnvironmentView` and `FileSystemAuthority` operations, the `File`/`FsRoot`/`Dir`
   rules, the blocking-provider statement of P51-17 (OS-D14), and P51-22's emitter (OS-D6) - one revision per increment, as the
   slice lands.
2. Phase 18: the blocking bracket, only if it becomes observable (OS-D4 keeps it INTERNAL).
3. Phase 32 section 5.6 and Phase 44 section 25: a `@test` function may declare `ProcessContext` and `TestEnv` parameters (E3208 narrows to any other parameter), from I3.
4. Phase 51 section 2.1: the stdio slice of `ProcessContext` (OS-D17), from I1; the path types and encoding conversions (OS-D9), from I3.

## 8. Readiness (AUTHORING checklist)

- [x] Every prospective rule traces to a decision above or to an existing Design/spec rule.
- [x] No OPEN item blocks I1-I5.
- [x] Each DEFERRED item has a clear boundary (section 6).
- [x] I6 (Linux): the C layer and the I5 suite pass on Linux (WSL2); macOS and other POSIX targets remain; `open_project_root` is blocked by OS-Q1; the stage of the child-drop diagnostic (OS-Q6) is the only open point of I7.
- [x] Failure stages and subjects: `FsError` arms carry the failing operation; confinement failures are `EscapesRoot` at the
  call that resolved the path.
- [x] Permitted divergence is classified (section 3).
- [x] Positive/negative/boundary cases: sketched per increment in section 5; the confinement cases (I5) are written in
  `crates/driver/tests/os_confinement.rs` (Windows passes; I6 keeps the POSIX clause open).

**Verdict: PARTIALLY READY.** I1 through I5 and I7 may proceed to specification and implementation (I7 with the run-time
drop check unless the owner prefers a compile-time one). I6 is done for Linux (the C layer and the I5 suite pass there; macOS and other POSIX targets remain) and the project-root convenience is blocked on OS-Q1. The next step, if this design is accepted, is the Phase 51 feature-plan
update (section 4's slice table) and a specification revision per increment, starting with I1.
