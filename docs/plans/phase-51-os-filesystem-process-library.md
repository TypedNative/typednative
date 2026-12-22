# Phase 51 — OS, Filesystem, I/O, and Process Library

> **Revision:** 91 · **Spec:** frozen
> **Implementation status:** Partial — rev 91 (§2.53, CLI, watch and client TLS), rev 90 (§2.52, child stream lifetimes and EOF), rev 89 (§2.51, permissions and typed inputs), rev 88 (§2.50, async subprocesses and signals), rev 87 (§2.49, structured subprocesses, Windows tested), rev 86 (§2.29 item 4, transport input probe); rev 85 (§2.47, DNS over HTTPS); rev 84 (§2.47, authenticated DNS over TLS); rev 83 (§2.26 item 12, Windows TCP Fast Open); rev 82 (§2.47, internationalized DNS names); rev 81 (§2.26 item 12, TCP Fast Open); rev 80 (§2.26 item 11, advanced TCP settings); rev 79 (§2.26 item 10, UDP packet information); rev 78 (§2.26 item 1, opt-in port sharing); rev 77 (§2.26 item 5, source-specific multicast); rev 76 (§2.26 item 5, multicast option queries); rev 75 (§2.26 item 9, connected UDP); rev 74 (§2.26 item 3, TCP option getters); rev 73 (§2.47, explicit DNS options); rev 72 (§2.26 item 8, raw IP sockets); rev 71 (§2.25, passing connected sockets); rev 70 (§2.25, Unix-domain streams); rev 69 (§2.28, asynchronous Happy Eyeballs); rev 68 (§2.28, Happy Eyeballs connection racing); rev 67 (§2.26 items 6 and 7, unicast IP and TCP keepalive); rev 66 (§2.26 item 5, UDP multicast); rev 65 (§2.26 item 4, socket buffers and UDP broadcast); rev 64 (§2.9 item 5: the wall clock is an ambient read, implemented by Phase 58 rev 2); rev 63 (§2.48, `std.os.unix` and `DirUnix.open_with_permissions`) is implemented and verified on Windows and Linux (WSL2). rev62 (§2.47, explicit cancellable DNS with c-ares) implemented and verified on Windows/Linux O0/O2 GC/no-GC; complete prepared-provider Windows gate passed (docs/status/net-dns-cancellation.md).  rev 61 (§2.46, `Dir.hard_link`) is implemented and verified on Windows; rev 60 (§2.45, `File.lock`/`try_lock`/`unlock` whole-file locks) is implemented and verified on Windows; rev 59 (§2.44, `Dir.set_times` and `Metadata.accessed_ns`) is implemented and verified on Windows; rev 58 (§2.43, `replace`, `Dir.sync`, `create_temp`, `write_file_atomic`) is implemented and verified on Windows; rev 57 (§2.42, `create_dir_all`, `remove_all`, `copy_file`) is implemented and verified on Windows; rev 56 (§2.41, `File.flush` no longer syncs; `File.sync_all` / `File.sync_data`) is implemented and verified on Windows; rev55 std.net async/events implemented and verified on Windows/Linux O0/O2 GC/no-GC; complete prepared-provider Windows gate passed (docs/status/net-async-events.md). rev 54 (§2.39, close errors of `write_file` and `Watcher.close`) is implemented and verified on Windows; rev 53 (§2.38, `AsPath` for the `std.fs` path parameters) is implemented and verified on Windows and Linux; rev 52 (§2.37, opening intent `Mode` and the consolidated directory surface) is implemented and verified on Windows and Linux; rev 51 (§2.36, directory watching) is implemented and verified on Windows and Linux; rev 50 (§2.35, signals) is implemented and verified on Windows and Linux; rev 49 (§2.34, unnamed pipes) is implemented and verified on Windows and Linux; rev 48 (§2.33, directory walk) is implemented and verified on Windows and Linux; rev47 TLS client/server implemented and validated on Windows/Linux with application verification time; rev 46 (§2.31, entry kinds, permissions and symbolic links) is implemented and verified on Windows and Linux (symlink creation success on Linux only); rev45 Transport/authority implemented and Windows/Linux verified (full-run/replay limits in delivery). Rev40–43 validation is historical evidence. Details: [`docs/status/phase-51.md`](../status/phase-51.md)

<!-- revision-notes -->
> **Revision:** 64 (2026-12-04, spec change; specified, not implemented): §2.9 item 5 no longer defers the wall clock: `std.date.now()` and `std.date.local_zone()` (Phase 58) are ambient read-only clock reads with the classification of `Instant.now()`; calendar fields and time zones are Phase 58.
> **Revision:** 63 (2026-12-04, spec change; implemented): §2.48 adds the module `std.os.unix` with the extension `DirUnix.open_with_permissions(path, mode, permissions: u32)`: a file the call creates starts with `permissions` (before the umask) in the same system call; an existing file keeps its own; Windows answers `Unsupported`; bits outside `0o7777` are `InvalidOptions`. It adapts the owner decision OPEN-FSX-Q2 (2026-11-29), whose `OpenOptionsUnix.mode(u32)` named a type rev 52 removed. New runtime entry `tn_os_open_mode`.
> **Revision:** 61 (2026-12-04, spec change; implemented): §2.46 adds `Dir.hard_link(existing, new_path)`: a second name for a regular file inside the root (`IsADirectory` for a directory, `EscapesRoot` for a link or a destination outside the root, `AlreadyExists` for an existing destination). New runtime entry `tn_os_hard_link` (`FileLinkInformation` on a handle opened without following a link; `linkat` with no flags after the link check).
> **Revision:** 60 (2026-12-04, spec change; implemented): §2.45 adds whole-file locks on an open `File`: `lock(kind)` waits, `try_lock(kind)` answers `false` when another handle holds a conflicting lock, `unlock()` releases (releasing when none is held is not an error); `LockKind { SharedLock, ExclusiveLock }`. New runtime entry `tn_os_lock` (`LockFileEx`/`UnlockFileEx` over the whole range; POSIX `flock`).
> **Revision:** 59 (2026-12-04, spec change; implemented): §2.44 adds `Metadata.accessed_ns` and `Dir.set_times(path, FileTimes)` (`none` leaves a time unchanged; a link is `EscapesRoot`). New runtime entry `tn_os_set_times`.
> **Revision:** 58 (2026-12-04, spec change; implemented): §2.43 adds `Dir.replace` (atomic rename onto an existing file), `Dir.sync` (directory fsync; `Ok` on Windows), `Dir.create_temp` (exclusive, retried names) with `TempFile`, and `Dir.write_file_atomic` (temporary file, `sync_all`, `replace`, directory sync; the temporary is removed on failure).
> **Revision:** 57 (2026-12-04, spec change; implemented): §2.42 adds `Dir.create_dir_all`, `Dir.remove_all` (links removed, never followed; each level opened through the verified handle above) and `Dir.copy_file` (overwrites, copies permissions, safe onto itself). Library only.
> **Revision:** 56 (2026-12-04, spec change; implemented): §2.41 makes `File.flush` a successful no-op (a `File` keeps no user-space buffer) and adds `File.sync_all` and `File.sync_data` as the durability calls; on a file opened without a write intent both succeed without calling the system. §2.39 item 4 now names `sync_all`/`sync_data` instead of `flush`.
> **Revision:** 54 (2026-12-03, spec change; implemented): §2.39 makes `Dir.write_file` report a failed close (a write error wins when both fail) and `Watcher.close` return `Result<void, OsError>`; a `close` consumes its handle even when it fails, and a successful close promises no durability. FE-Q4, FE-Q3, FE-Q7 and FE-7 are recorded as decided.
> **Revision:** 53 (2026-12-02, spec change; implemented): §2.38 adds `std.path.AsPath` (implemented by `string`, `Path` and `PathSlice`) and makes every public path parameter of `std.fs` a generic parameter bounded by it; a `PathSlice` argument is unchanged.
> **Revision:** 52 (2026-12-02, spec change; implemented): §2.37 replaces `OpenOptions` with `Mode` (`Read`, `Write {writes, existing, absent}`, `Update {...}`), removes the read-only creating opens (FE-Q8), `create`, `remove_file`/`remove_dir` (now `remove(path, Removal)`), `metadata_no_follow` (`metadata` reports a final link), `read_dir_entries` (`read_dir` returns entries), `read_to_string`/`write_string`, and moves `watch` into `Dir`.
> **Revision:** 51 (2026-12-01, spec change; implemented): §2.36 adds `Dir.watch` returning a `Watcher` (`next`, `next_until`, `next_cancellable`) of `WatchEvent` hints (`Created`, `Removed`, `Modified`, `Renamed`, `Overflow`) with `WatchError` (`InvalidState` once the watched directory is gone), recursive or not, confined like every path, the watcher owning its own handle. Windows and Linux; other targets `Unsupported`. No closed enum changes.
> **Revision:** 50 (2026-12-01, spec change; implemented): §2.35 adds signals: `ProcessContext.signals` (`SignalAuthority`), `watch` over a `SignalSet` returning a `SignalWatcher` (`wait`, `wait_until`, `wait_cancellable`, `SignalError`), every watcher seeing every signal of its kinds, the previous disposition restored on the last close and not replaced on POSIX without `take_over`, `cancel_on`, and `ChildProcess.send_signal` (POSIX; `Unsupported` on Windows). No closed enum changes.
> **Revision:** 49 (2026-11-30, spec change; implemented): §2.34 adds unnamed pipes: `ProcessAuthority.pipe()` returning a `PipePair` carrier of a `PipeReader` and a `PipeWriter` (`Reader`/`Writer`/`Flush`, `Drop`, end of stream only after every write end is gone, `OsError.BrokenPipe` on a write with no reader), the deadline and token forms with `PipeError`, and `Command.spawn_piped` taking the ends as moved parameters (the parent's copy closed when the call returns). No closed enum changes. The Windows spike showed that a pipe end cannot be overlapped and also handed to a child, so Windows ends are synchronous and timed calls poll at about 1 ms.
> **Revision:** 48 (2026-11-30, spec change; implemented): §2.33 adds `Dir.walk` and `Walker` over F1's `read_dir_entries`: depth-first, sorted by name bytes, links and other kinds yielded and never descended, `max_depth`, `directories`, `Stop`/`Skip` error policy with a path in `WalkError`, `skip_directory`; no closed enum changes; `Dir.try_clone` is a reopen with its own enumeration state (one runtime function), handle-authority confinement under mutation, error paths relative to the start (empty = the start directory), first listing in the first `next`.
> **Revision:** 47 (2026-11-29): §2.32 adopts the separate blocking TLS client/server contract with explicit trust and application verification time. This was specification-only at adoption; subsequent implementation and Windows/Linux acceptance are recorded in [the TLS delivery](../status/net-tls-implementation.md).
> **Revision:** 46 (2026-11-29, spec change; implemented): §2.31 adds `EntryKind.LinkEntry`, `Dir.read_dir_entries`, `Dir.metadata_no_follow`, `Permissions` with a read path (`Metadata.mode`, `Metadata.permissions()`) and `set_permissions`, `Dir.symlink`/`read_link` (links are created and read, never followed) and `OsError.BrokenPipe`. Two closed enums gain an arm; six files are migrated with it.
> **Revision:** 45 (2026-11-29): §2.29–2.30 promote Transport and monotonic numeric authority restrictions. Implementation was in progress at adoption and is now delivered; see [the Transport/authority record](../status/net-transport-authority-delivery.md).
> **Revision:** 44 (2026-11-29): §2.25 item 3 limits deadline/token forms to `connect`; listener setup has no such forms, while `accept` retains them.
> **Revision:** 43 (2026-11-29): split uses a single-extraction carrier, avoiding borrowed tuple bindings and experimental partial moves.
> **Revision:** 42 (2026-11-29): split returns an owning tuple, destructurable without experimental partial moves.
> **Revision:** 41 (2026-11-29): clarify exclusive UDP binding before implementation; TCP retains its existing implicit reuse policy.
> **Revision:** 40 (2026-11-29): §2.26–2.28 promote UDP/options, concurrent split and bounded DNS; implementation in progress, not a delivery claim.
<details><summary>Notas de revisão (histórico; podem conter regras normativas — texto original preservado, ver também o status file §8)</summary>

> **Revision:** 39 (frozen) - rev 39 (2026-11-29, spec change; **implemented**): §2.25 adds `std.net` TCP: `SocketAddr`, `NetError`, `NetAuthority` (`ProcessContext.net`), `TcpListener` and `TcpStream` with deadline and token forms. Rev 38 item 2 is refined: the fragment links when a source of the program names the module, not when the module is loaded (weak stand-ins in the runtime keep the others linking).
> **Revision:** 38 (frozen) - rev 38 (2026-11-29, spec change; **not implemented**): §2.24 adds the runtime fragment of a standard-library module: embedded C compiled to its own cached object and linked, with the module's system libraries, only into a program that loads the module (first user: `std.net`, whose surface is a later revision).
> **Revision:** 37 (frozen) - rev 37 (2026-11-29, spec change; **implemented**): §2.23 adds `core.cancellation.CancelToken` (a shared, irreversible flag; polled `new()` and event-backed `signaled()`), `Deadline.never()`, `ChildProcess.wait_cancellable` (`WaitError.Cancelled`) and `Command.output_cancellable` (`ProcessError.Cancelled`). `cancellation.check()` does not observe a token (Phase 47 H3b).
> **Revision:** 36 (frozen) - rev 36 (2026-11-29, spec change; **implemented**): §2.22 adds `std.time.Deadline` (a monotonic point built on `Instant`), `ChildProcess.wait_until` (`WaitError`; the child stays alive and owed on `TimedOut`) and `Command.output_until` (`ProcessError.TimedOut`). A cancellation token, `run` with a deadline and a wall clock stay deferred.
>
> **Revision:** 35 (frozen) - rev 35 (2026-11-25, spec change; **implemented**): §2.21 item 2: without `TN_PACKAGE_ROOT` the resource base of a scope is the directory of the running executable (Phase 44 §26 item 6, rev 36).

> **Revision:** 34 (frozen) - rev 34 (2026-11-25, spec change; **implemented**): §2.21 adds `FileSystemAuthority.open_project_root()` and `open_scope(name)`, opening a `build.tn` `scope_path` (Phase 44 §26) as a confined `Dir`; a string-literal name no scope declares is E4441. Closes OS-Q1.
>
> **Revision:** 33 (frozen) - rev 33 (2026-11-25, spec change; **implemented**): §2.20 adds cooperative termination: `ChildProcess.request_stop` and `RunningChild.request_stop` ask the child to end (`SIGTERM`, to the group under `ManagedGroup`, on POSIX; `Unsupported` on Windows) and return at once. macOS and `open_project_root` remain deferred.
>
> **Revision:** 32 (frozen) - rev 32 (2026-11-25, spec change; **implemented**): §2.19 adds a file-backed `Stdio`: `Command.stdin_file`, `stdout_file` and `stderr_file` connect a child stream to an open `File` (the child gets its own duplicate of the handle; the OS file offset is shared). Cooperative termination and macOS remain deferred.
>
> **Revision:** 31 (frozen) - rev 31 (2026-11-25, spec change; **implemented**): §2.18 adds the exact environment: `EnvironmentView.args_os`, `var_os`, `vars_os` (`OsVar`) and `current_dir_os`, returning `Path` values in the form the OS holds them (raw bytes on POSIX, WTF-8 on Windows). Closes the deferral of §2.13 item 6. The lossy `args`/`var`/`vars`/`current_dir` are unchanged.
>
> **Revision:** 30 - rev 30 (2026-11-24, spec change; **implemented**): §2.17 item 9 adds `ProcessLifetimePolicy` (`IsolatedChild`, `ManagedGroup`) and `Command.lifetime`: a Windows Job Object or a POSIX process group, torn down by `force_stop`, `stop`, the `output()` limit and, after the direct child is reaped, by `wait`/`run`/`output()`. Not a sandbox. A file-backed `Stdio`, cooperative termination and macOS remain deferred.
>
> **Revision:** 29 - rev 29 (2026-11-24, spec change; **implemented**): §2.17 adds `Command.run` (the structured form: the child is reaped when the body returns), `Stdio.Close` and `Command.env_remove`. `ManagedGroup`, a file-backed `Stdio`, cooperative termination and macOS remain deferred.
>
> **Revision:** 28 - rev 28 (2026-11-24, spec change; **implemented**): §2.17 adds the process core of increment I7: `Command`, `Stdio` (`Inherit`, `Pipe`, `Discard`), `ChildProcess` with `wait`, `force_stop` and `detach` and a run-time finish obligation (OS-Q6), `ExitStatus`, and `Command.output()` as bounded concurrent settlement of stdout and stderr. `IsolatedChild` only; Windows and Linux.
>
> **Revision:** 27 - rev 27 (2026-11-24, spec change; **implemented**): §2.14 enables `open_root` on Linux as well as Windows (macOS and every other target stay `Unsupported`), adds item 6 (where confinement is claimed and what its conformance evidence covers) and the POSIX path rule of item 2. The I5 suite passed on Linux (WSL2, glibc, ext4) and failed without `O_NOFOLLOW`; three runtime defects it found are fixed. Closes increment I6 for Linux.
>
> **Revision:** 26 - rev 26 (2026-11-24, spec change; **implemented**): §2.16 adds the directory operations of increment I4 to `Dir` - `create_dir`, `remove_file`, `remove_dir`, `rename` (no replacement of an existing destination), `metadata` (`Metadata`/`EntryKind`) and `read_dir` (names only, no `.`/`..`, unspecified order) - all on the §2.14 component walk, so `..` cannot leave the root and a link is `EscapesRoot`; and the one-shot helpers `read_file`/`read_to_string` (a `ByteLimit`, with `ReadFileError`/`ReadTextFileError` keeping limit exhaustion, allocation failure and I/O failure distinct, closing **P51-11-R1**) and `write_file`/`write_string` (create-or-truncate, write all, close). The conformance suite (I5), POSIX execution (I6) and the process core (I7) remain.
>
> **Revision:** 25 (frozen) - rev 25 (2026-11-24, spec change; **implemented**): §2.15 adds the native-test parameters of OS-D16: an `@test` may take `std.context.ProcessContext` and/or `std.testing.TestEnv`, each at most once and in any order; `TestEnv` exposes the per-test scratch root (`TN_NATIVE_TEST_DIR`) and the package root (`TN_TEST_PACKAGE_ROOT`) as `Dir` values opened through `FileSystemAuthority.open_root`, so the Windows-only target gate applies. The generated test dispatcher constructs both and passes them in declaration order; a missing variable is `NotFound` and an `open_root` failure is propagated. Phase 32 §5.6 owns the E3208 shape rules and Phase 44 §25 the runner. This is the test-parameter slice (I3c); the directory operations (I4), the conformance suite (I5), POSIX execution (I6) and the process core (I7) remain.
>
> **Revision:** 24 (frozen) - rev 24 (2026-11-22, spec change; **implemented**): §2.14 adds the file resources: `FileSystemAuthority.open_root`, `Dir` (`open_dir`, `open`, `open_read`, `create`, `close`) and `File` (the five I/O protocols over `OsError`, `len`, `set_len`, `position`, `set_position`, `close`), the per-component walk with `..` that cannot leave the root (`EscapesRoot`), links never followed, the cursor kept by the file, and `InvalidMode` for a positioned write on an append file. Windows only (OS-D11). Fourth slice of the OS provider increment.
>
> **Revision:** 23 - rev 23 (2026-11-22, spec change; **implemented**): §2.13 adds `std.path`: `Path`/`PathSlice` as bytes (raw on POSIX, WTF-8 on Windows), the checked `to_text`, the lossy `to_text_lossy`, `join`, and explicit conversions through the `core.encoding` codecs (`path_from_encoded`, `path_encode`) with `PathEncodingError` (`NotText`, `InvalidInput`, `OutputTooLarge`). `args_os`/`var_os` are deferred with the exact capture of the arguments. Third slice of the OS provider increment, second half.
>
> **Revision:** 22 - rev 22 (2026-11-22, spec change; **implemented**): §2.12 closes the error domain and renames it: `FsError` becomes `OsError` (the domain is shared by files, directories, standard streams, pipes and child streams), with the closed arm set `InvalidOptions`, `InvalidMode`, `InvalidPath`, `NotFound`, `PermissionDenied`, `AlreadyExists`, `NotADirectory`, `IsADirectory`, `DirectoryNotEmpty`, `NoSpace`, `EscapesRoot`, `Unsupported` and `Other(i32)`. Every earlier mention of `FsError` below the revision notes reads `OsError`. Third slice of the OS provider increment, first half.
>
> **Revision:** 21 - rev 21 (2026-11-21, spec change; **implemented**): §2.11 adds the standard streams: `ProcessContext.stdio` (`StdioAuthority`) yielding `Stdin` (a `Reader`), `Stdout` and `Stderr` (a `Writer` and `Flush`) with error domain `FsError`, which gains `Other(i32)`; reads are byte streams ending at `0`, writes share the C streams `print` uses, and a blocking read neither stalls a collection nor loses its roots. Second slice of the OS provider increment.
>
> **Revision:** 20 (frozen) - rev 20 (2026-11-21, spec change; **implemented**): §2.10 gives `EnvironmentView` its operations - `args`, `var`, `vars`, `current_dir` - over a process-start capture made by the generated entry (`main` receives `argc`/`argv`), with lossy UTF-8 decoding in this revision. First slice of the OS provider increment (`docs/design/phase51-os-provider-design.md`). The standard streams, `Path`, `FsRoot`/`File` and the process core are later revisions.
>
> **Revision:** 19 (frozen) - rev 19 (2026-11-20, spec change; **specified, not implemented**): §2.9 specifies the monotonic clock of `std.time`: `Instant` (nanoseconds, `i64`), `Duration` (unsigned
> nanoseconds, `u64`, saturating), `Instant.now()` over the runtime provider `tn_clock_monotonic_ns` (QPC on Windows,
> `clock_gettime(CLOCK_MONOTONIC)` on POSIX), infallible (a provider failure aborts), read-only in `parallel`, **E4213** in
> `meta`; and the behavior of the library helper `bench`. The wall clock is deferred. The `bench` signature and placement
> are open (OPEN-51-T1). Nothing is implemented; the class stays Partial.
>
> **Revision:** 18 (frozen) — rev 18 (A51-07): the lint of P51.2.1.u4 exists. `tn lint context` runs the type check and reports, as the warning **W5101**, every exported function or method (a function, or a method of an exported `extension`, `implements`, `interface` or `class`) whose parameter type is, or is built from, the recognized `std.context.ProcessContext` (`ProcessContext?`, `[ProcessContext]`, `Result<ProcessContext, E>`, a tuple). The entry point `main` and private functions are not reported, a user type merely named `ProcessContext` is inert (the recognition is by owning module path), and the run ends with the count and exit status 0, since the rule is a lint and not a type-system prohibition. Implementation: `crates/driver/src/lint.rs`; tests in `crates/driver/tests/lint.rs`. No change to what compiles.
>
> **Revision:** 17 (frozen) — rev 17 (A51-06, A51-07): `decode_all` is the whole-stream entry: `Decoder.decode` loops over `read_bytes` until the source ends (the differential `encoding_decode_all_differential` reads one byte per call and decodes 6, 3, 2 and 2 bytes), so the name matches the semantics. The lint of P51.2.1.u4 ("the context is not a library parameter type") has no implementation; `tn lint` covers only `trusted`. It stays a recorded rule, not a type-system prohibition. No behaviour change.
>
> **Revision:** 16 (rev 16 closes **L1**: the four handle structs `FileSystemAuthority`, `ProcessAuthority`, `EnvironmentView` and `ProcessContext` carry `@trusted_access`, so constructing one outside the defining module and `trusted` code is **E4009** (P51.2.1.u8, CHANGELOG 2026-10-23, A51-02); the phase stays Partial.)
> **Revision:** 15 (rev 15 closes the §2.5/§5 rule that application code cannot bless memory: `IoWriteRegion.commit`/`as_raw_parts` and `IoBufferMut.spare_capacity` carry the Phase 40 §7 **`@trusted_access`** attribute on both the interface declaration and the implementation, so invoking `commit` outside a `trusted` provider boundary is **E4009** — including a call resolved through the interface (A51-01, RC-14, D8, CHANGELOG 2026-10-17). No other rule changes; the phase stays Partial.)

> **Revision:** 14 (status: **P51-19** closes - 51C-R6 (§2.8) fixes the dispatch boundary (non-generic `Reader`/`Writer`/`ReadAt`/`WriteAt` methods dispatch dynamically through an interface value; the generic owned-buffer surface stays static-only in `alloc.io` with no erasure), proven by `io_dispatch_boundary.tn` with the generic refusal as **E2506**; the named-local interface-value materialization defect found on the way is recorded in §7.3; the phase stays Partial. rev 13 (status: the **ready-set audit** in 6 records that the specified set is landed (51A, 51B's portable options, and 51C including the inventory's fluent one-shot entries) and that every remaining increment carries no normative rule - so the phase stays Partial at the ready-set boundary; 7.1's closing paragraph, the 51C slice row and the I4a row are corrected accordingly. rev 12 lands the inventory's **write side** - `writer.encode_all(.codec, capacity, input)` on `Writer<EncodeError>` with `EncodeAllError<E>` and the same two domain-split drivers - and records two extension-receiver gaps found while writing it: a `write self` extension on an interface-value receiver never resolves, and a `write`-bound receiver binding does not admit a `read self` one. rev 11 lands the inventory's **fluent one-shot entry** - `reader.decode_all(.codec, capacity, out)` on `io.Reader<DecodeError>`, where the contextual value names the codec and the codec stays in the call's own frame, with `DecodeAllError<E>` and the two domain-split drivers; the *streaming* erased shape stays refused by **E0301**, and a qualified nested generic type argument in an expression-position type group is recorded as a Phase 01 grammar gap. rev 10 records the codec inventory's default constructors (`X.new()` as an associated function per shipped codec, used through the owning adapter and the step engine) and the two verified blockers a single `Codec`-valued selector meets - the domain marker splits (`Utf8Text` vs `Bytes`) and a *returned* erased interface value is **E0301** by the interface-value escape rule; the sound routes are a trusted constructor over stable storage or per-codec typed use. rev 9 records **P51-09**'s grammar blocker closed - Phase 46 rev 18 lands the `.Variant` construction shorthand, so the contextual codec value `file.decode(.base64)` parses and the expectation selects the variant; what remains for the increment is the inventory's own naming surface (a `Codec` value type with the fluent extensions); rev 8: the integer width conversions are complete — Phase 52 52B's narrowing half lands (`docs/plans/CHANGELOG.md`), so the conversion §7.2 recorded as missing in both directions exists: a *narrower* target is a runtime range test whose failure is `none`, never a diagnostic, which retires the **E3003** trigger the widening slice had left in place. The landed `utf16_le` codec is unchanged — it derives each emitted byte from the unit's own two bytes, which needs no conversion at all, and the checked narrowing would cost an unwrap per byte — and §7.2's residual narrows to the *implicit* proof-based narrowing of Design §20–22 (P52-09); rev 7 (the UTF-16LE inventory entry lands — the first whose unit is wider than a byte, and the one rev 6 recorded as blocked: `alloc.encoding` ships `Utf16LeDecoder`/`Utf16LeEncoder`, unblocked by Phase 52's 52B widening slice (§7.2), which supplies the only conversion the unit assembly needs — a `u8` widens to `u16` exactly, so the two bytes of a code unit assemble into the unit the surrogate tests need. Decoding is little-endian with no BOM handling (a leading U+FEFF is a code point like any other), combines a surrogate pair into one code point and emits its UTF-8, and is strict: an unpaired or out-of-order surrogate is `InvalidInput`, an odd trailing byte or a pair the stream ends inside is `IncompleteInput`. Encoding is the direction back over the `Utf8Text` marker, and both are incremental — each holds the unit, or the partial UTF-8 sequence, in flight, so a chunk boundary may fall inside one, which the fixture's one-byte-at-a-time adapter case exercises. The bytes written come from the unit's own two bytes: a *narrowing* conversion is still 52B-R2's, so the bit arithmetic stays inside `u8` (`alloc_encoding_utf16_le_differential` `1652195169322617242401591521282022022012012650223302172324612160222199765240195`)); rev 6 (the hex inventory entry lands — `alloc.encoding` ships `HexDecoder`/`HexEncoder`, lowercase and byte-clean (no value ever leaves `u8`): two characters per byte, strict decoding (an odd count at the end is `IncompleteInput`, a character outside the alphabet is `InvalidInput`), and a stateless encoder that fills whatever room the output region has (`alloc_encoding_hex_differential` `1254545061021142111202201`); and the inventory’s next entry, `utf16_le`, is **blocked and recorded** (§7.2): assembling a 16-bit unit from two bytes needs an integer width conversion, and the language has none — `try_cast` is same-width only (**E3003** “between different widths is not implemented”) and the `as` cast form does not parse, so a codec over 16-bit units cannot be written until Phase 52’s construction-cast slice provides width conversions); rev 5 (the built-in base64 codec pair lands — `alloc.encoding` ships `Base64Decoder`/`Base64Encoder`, the first entries of the codec inventory Design §8.2 names: the decoder is incremental (it holds the quantum in flight, so a chunk boundary inside one is fine) and strict (a byte outside the standard alphabet, a padded quantum that is not the stream’s end, a stream ending mid-quantum, and a non-zero trailing bit are all `InvalidInput`, with `IncompleteInput` for the truncated tail), and the encoder emits the padded tail from `final`, which is the §8.5 finalization obligation `Encoder.finish` carries; recorded policies: the standard alphabet only (no URL-safe variant), whitespace is not skipped, and decoding is canonical; `alloc_encoding_base64_differential` (`890121490103616141095661610211411022111201201202201610297`) covers both padding shapes, all four rejections, and the adapter driving the decoder one byte at a time; the fluent `.decode(.base64)` spelling and a `Codec.new()` constructor remain P51-09’s); rev 4 (the ready set's conformance trace lands — every rule this document specifies is now traced to the evidence that covers it (the entry rule and the authority carrier to `process_context.tn`/`entry_signature_is_validated`, the byte-I/O rules to `alloc_io_read_to_end.tn`/`alloc_io_read_buf.tn`/`core_io_protocols.tn`/`core_io_completion.tn`, owned settlement to `alloc_io_read_buf.tn`/`alloc_io_buffer.tn`, the portable options to `fs_open_options.tn`), the three rules with no surface to violate yet (provider lifetime, effect summaries, import side effects) are recorded as binding the provider increment instead of being claimed as tested, and the increment's limitations are explicit — a handle is a field-less library struct, so ordinary code can *fabricate* one and the context is zero-initialized with no capability behind it (**L1**/**L2**/**L3** in §6), which the provider increment must close); rev 3 (the 51B portable-option half lands — `std.fs` declares `FsError` (with the two arms the portable rules need: `InvalidOptions` and `InvalidMode`; the provider arms arrive with the provider increment) and `OpenOptions` with the validating `OpenOptionsMethods` extension, so the combinations Design §4.4 / freeze item 7 fixes — `truncate` and `append` require `write`, `create_new` conflicts with `truncate`, and a request with no access at all is invalid — are rejected *before* any platform open as `InvalidOptions` rather than a target errno (`fs_open_options.tn`, both backends `0011110`); the confined `FsRoot`/`Dir` operations, path encoding and the one-shot helpers remain blocked on P51-10/P51-16/P51-11-R1); rev 2 (the 51A bootstrap slice lands — `std.context.ProcessContext` plus the three authority handles (`FileSystemAuthority`/`ProcessAuthority`/`EnvironmentView`) exist as field-less library handles, a *built* program's `main` may take exactly one `ProcessContext` and the runtime hands it a zero-initialized one (the MVP grants no capability, so nothing is reachable through the handles yet), the entry signature is validated as **E5101** (a check-only run keeps accepting a parameterized `main`, which two existing directive fixtures rely on), and an older-phase C-backend gap was filled on the way: a field-less struct zero-initialized as `{0}` is invalid C, so an empty aggregate now carries a placeholder member — the closure-environment rule — and zero-initializes with `{}`; `process_context_differential` `7` and `entry_signature_is_validated` lock it); drafted from the frozen Design `typednative_phase_51_os_filesystem_process_library_rev5.md` and Feature Plan `phase-51-os-filesystem-process-library-plan.md`; the portions the Plan marks ready are specified, the blocked ones are recorded rather than invented)

</details>
> **Dependencies:** Phase 50 §6.3 (the `core.io`/`core.encoding` + `alloc.io`/`alloc.encoding` contract, P50-09), Phase 24/48 (protocol and extension lookup, activation), Phase 37/40 (lifecycle, relocation, the `trusted` raw boundary), Phase 42–45 (declared build inputs, no import-time initialization), Phase 46 (`Result`/@must_handle), Phase 47 (effects, thread legality, cancellation), Phase 49 (raw OS FFI)
> **Inputs:** Design rev 5 §§3–17; Feature Plan rev 5 §§2–8
> **Outputs:** the normative rules below, the decision ledger (§6), the implementation increments (§8), and the AUTHORING readiness verdict (§9)
> **Estimated effort:** tracked by the Feature Plan's slices 51A–51D

---

## 0. Relationship to the frozen phases and to this feature's own artifacts

This document is the Phase 51 Specification. It consumes, and must not weaken, the
frozen surfaces it references:

- **Phase 50 §6.3** owns byte-I/O and codec *ownership*: `core.io`/`core.encoding`
  hold the allocation-free borrowed protocols and codec contracts, `alloc.io`/
  `alloc.encoding` hold the owning wrappers, and a `std` provider **implements** that
  surface rather than forking it. This phase adds providers and facilities, not a
  second I/O surface.
- **Phases 1/3/46** own `Result`, `T?`, `try … else` and residual binding; this phase
  composes error domains only through `Result.map_error` (Phase 48's generic
  extension) and never invents a second conversion mechanism.
- **Phases 37/40** own drop/relocation and the `trusted` raw boundary. A provider's
  raw handle use stays inside `trusted`; `IoWriteRegion.commit` is provider-only.
- **Phase 47** owns effects, thread legality and cancellation semantics; this phase
  reconciles with it (recorded as P51-17/P51-12, §6) instead of assuming a
  suspension model of its own.
- **Phases 42–44** own build inputs and product identity: a `scope_path` names a
  declared input and grants no authority.

The **Design rev 5** is the source of the decisions; where the Design and this
document disagree, this document is authoritative for Phase 51 rules, and the
Design is amended in the next revision.

## 1. Scope, terminology, and non-goals

Terminology used normatively below:

| Term | Meaning |
|---|---|
| **authority** | A value that grants the right to perform a class of OS operations. Authority is acquired explicitly and never implied by an import, a path string, or a module name. |
| **provider** (`IoProvider`) | The backend that performs an operation. A resource carries the provider it was created with. |
| **confinement** | The property that every portable descendant of an `FsRoot` resolves to a location inside that root, fail-closed, including through symlinks/reparse points. |
| **borrowed I/O** | An operation over caller-supplied **initialized** storage (`Slice<u8>`). |
| **owned completion I/O** | An operation that takes ownership of a buffer's *spare capacity* and returns the buffer with its initialized length advanced. |

**v1 non-goals** (Design §1.2, retained): no ambient `IoProvider.current()`; paths and
`scope_path` are not capabilities; no hidden OS access on import; no second filesystem
API for project paths; no `AsyncReader`/`AsyncWriter` type hierarchies; no
transactional/durable `write_all`; no universal graceful child termination;
mmap/watchers/ACLs/comprehensive sandboxing are out of the MVP; no parallel/`task_scope`
replacement; no error conversion beyond `Result.map_error`. The Design §14.5 list
(memory mapping, recursive walk, watchers, atomic replacement, sessions/uid/gid,
strong process containment, console tuning, extended attributes, sandbox enforcement,
provider scheduling policies, **lending chunk/line iteration**, pipeline DSLs) is
**deferred**: this phase must not be designed so they become impossible, and they
receive no normative rule here.

## 2. Specified rules

Each rule below traces to an accepted Design decision (cited) and is normative.
Rules for the blocked slices are deliberately absent (see §5).

### 2.1 Authority is explicit and resource-bound (51A-R1, 51A-R2)

Source: Design §§3.1–3.2, 4.1–4.3; Plan 51A-R1/R2.

<a id="P51.2.1.u1"></a>
<a id="P51.2.1.u2"></a>
<a id="P51.2.1.u3"></a>

- The bootstrap context arrives only through the **entry point**: a *built* program's
  `main` **MUST** take no parameter, or exactly one of the recognized
  `std.context.ProcessContext` (owned by module path, so a user type of that name is
  inert). Any other signature is **E5101**, reported at the declaration; a check-only
  run does not apply the rule, because nothing executes its `main`. The runtime hands
  it a zero-initialized context while the MVP grants no capability, so every handle is
  present but inoperative.

<a id="P51.2.1.u4"></a>

- The context's slices (`FileSystemAuthority`, `ProcessAuthority`, `EnvironmentView`)
  **MUST** be what a reusable API receives; the context itself is not a library
  parameter type (a lint, not a type-system prohibition). `tn lint context` implements it and reports **W5101** (rev 18).

<a id="P51.2.1.u5"></a>

- A program acquires OS authority through an explicit carrier: the runtime-provided
  bootstrap context (`ProcessContext`) or an authority value passed into it. An
  **import MUST NOT** grant authority, and there is **no** ambient provider lookup
  (`IoProvider.current()` is forbidden).

<a id="P51.2.1.u6"></a>

- Every operation **MUST** be performed through the provider bound to the *receiver*
  at its creation. A new `FsRoot`, `Dir`, `File`, pipe, or child stream inherits the
  provider and authority of its creator; calls do not rediscover a backend.

<a id="P51.2.1.u7"></a>

- A build-declared `scope_path` **MUST** be a path *value*: it names a declared input
  and grants no OS access. Referencing an undeclared scope is a build/configuration
  diagnostic, not a runtime permission failure.
- Reusable APIs **SHOULD** take the smallest authority they need, not the whole
  bootstrap context; forwarding `ProcessContext` into a non-bootstrap API is a lint
  concern, not a type-system prohibition.

<a id="P51.2.1.u8"></a>

- **Enforced (rev 16, closes §6 L1):** the handles are field-less library structs carrying
  the Phase 40 §7 **`@trusted_access`** attribute (`FileSystemAuthority`, `ProcessAuthority`,
  `EnvironmentView`, `ProcessContext`), so constructing one outside its defining module and
  outside `trusted` code is **E4009**. Only the runtime's entry contract grants a handle.

### 2.2 A provider outlives its resources (51A-R3)

Source: Design §3.2 (semantic-representation guarantee).

<a id="P51.2.2.u1"></a>

- The provider state of a resource **MUST** outlive every resource and every
  outstanding operation that depends on it. How that is represented (a provider
  reference, a statically specialized backend, an index into an owned runtime table,
  a backend-specific handle) is **INTERNAL**.

<a id="P51.2.2.u2"></a>

- Transferring a resource to another task **MUST** be permitted only when its value
  and backend satisfy the applicable `ThreadTransferable`/`ThreadShareable`
  contracts; a `read` receiver alone grants no cross-thread safety (Phase 47).

### 2.3 Effects are static even when the backend is chosen at runtime (51A-R4)

Source: Design §3.3; Plan 51A-R4.

<a id="P51.2.3.u1"></a>

- An OS-backed reader/writer operation **MUST** carry the applicable `MaySuspend` and
  `OpaqueIO` effect summary in this phase's v1, even when a particular backend happens
  to complete without suspending. A backend that completes synchronously **MUST NOT**
  silently change borrow legality or the call's effect contract.
- Runtime backend selection therefore **MUST NOT** alter the static effect contract of
  a call; a specialized non-suspending implementation may exist later only as a
  distinct effect contract.

### 2.4 Byte I/O is short, and `0` on a nonempty borrowed read is EOF (51C-R1)

Source: Design §§6.1–6.2; Plan 51C-R1. Already realized by Phase 50 §6.2/§6.3;
restated here because providers must obey it.

<a id="P51.2.4.u1"></a>

- A borrowed read/write **MUST** be a short operation: it reports the bytes actually
  transferred and **MUST NOT** loop to completion on the caller's behalf. Completion
  is the algorithms' job (`read_exact`, `write_all`, `read_at_exact`, `write_at_all`,
  `copy_into`, `copy_to`).

<a id="P51.2.4.u2"></a>
<a id="P51.2.4.u3"></a>

- A borrowed `read` that returns `0` for a **nonempty** request **MUST** mean end of
  input. A provider **MUST NOT** report transient no-progress as `0`; a polling API
  would need a distinct contract and is out of scope.

<a id="P51.2.4.u4"></a>

- `Slice<T>` always denotes **initialized** elements. Uninitialized spare capacity
  **MUST NOT** be fabricated as a `write Slice<u8>`; it is addressable only through
  the owning `IoWriteRegion` token inside a `trusted` provider boundary.

<a id="P51.2.4.u5"></a>

- An allocating or bounded helper **MUST** take an explicit `ByteLimit`. Exhausting a
  `.Limited(n)` cap **MUST** be reported as a distinct limit failure, never as a silent
  truncation and never conflated with an allocation failure.

### 2.5 Owned completion keeps the caller's buffer inaccessible until settlement

Source: Design §6.3; Plan 51C-R5.

<a id="P51.2.5.u1"></a>

- During an owned completion operation the caller's buffer **MUST** be inaccessible to
  ordinary code. The result reports the exact count initialized, so
  `buffer.len() == committed` and `buffer.capacity()` is unchanged.

<a id="P51.2.5.u2"></a>

- The committed prefix is advanced only by the provider's proof that exactly those
  bytes were initialized by the completed operation; application code **MUST NOT** be
  able to bless arbitrary memory as initialized.

<a id="P51.2.5.u3"></a>

- The kernel-visible allocation **MUST** remain address-stable for the duration of the
  handoff; moving the owner may move the handle but not relocate that storage.

### 2.6 Imports have no side effects (51A-R5)

Source: Design §3.1, Phase 45; Plan §6.

<a id="P51.2.6.u1"></a>

- Importing a module **MUST NOT** create a provider, acquire authority, perform I/O, or
  run any other runtime initialization. Bootstrap is explicit (the entry point's
  context or an explicit call).

### 2.7 Portable open options are validated before any provider call (51B-R2)

Source: Design §4.4; Feature Plan §3 (51B) with freeze item 7.

<a id="P51.2.7.u1"></a>
<a id="P51.2.7.u8"></a>

- The portable flag set is `OpenOptions { read, write, append, truncate, create,
  create_new }`. Target-specific options arrive only through explicit extensions, and
  an extension **MUST NOT** change a portable flag's meaning.

<a id="P51.2.7.u2"></a>
<a id="P51.2.7.u3"></a>
<a id="P51.2.7.u4"></a>
<a id="P51.2.7.u5"></a>
<a id="P51.2.7.u6"></a>

- Validation **MUST** run before a platform open primitive is invoked, and an invalid
  combination **MUST** be reported as `OsError.InvalidOptions`, never as a
  target-specific errno. The invalid combinations are exactly: `truncate` requires
  `write`; `append` requires `write`; `create_new` conflicts with `truncate`; and a
  request with none of `read`/`write`/`append` is invalid.

<a id="P51.2.7.u7"></a>

- `create_new` means exclusive creation: the operation fails when the destination
  already exists. That is observable only once a provider exists, so this revision
  fixes the rule and not its test.

### 2.8 Non-generic I/O methods dispatch dynamically; generic owned-buffer methods are static-only (51C-R6)

Source: Design §6.8; Plan P51-19 (CLOSED).

<a id="P51.2.8.u1"></a>

- `core.io`'s `Reader`/`Writer`/`ReadAt`/`WriteAt`/`Flush` declare no generic
  method (Phase 50 §6.3.1/§6.3.2), so each stays object-safe (Phase 27 §5.2,
  Phase 48 §5.10): for a concrete `E`, a `Reader<E>` (and likewise `Writer<E>`/
  `ReadAt<E>`/`WriteAt<E>`/`Flush<E>`) value dispatches its non-generic methods
  dynamically through the value's itable.

<a id="P51.2.8.u2"></a>

- The generic owned-buffer surface (`read_buf`/`write_buf`/`read_at_buf`/
  `write_at_buf` over `B`) lives in `alloc.io` as a static generic surface
  (Phase 50 §6.3.1, Phase 48): no generic method rides a vtable, and no
  erasure/`RawIoBuffer` is needed for MVP dynamic use.

<a id="P51.2.8.u3"></a>

- An interface that declares any generic method is not object-safe, so no
  dynamic value of it forms (**E2506** at the value formation). A generic
  method therefore can never be invoked through a dynamic interface value.

### 2.9 `std.time`: the monotonic clock and `bench` (rev 19)

**Status: items 1-4 implemented (2026-11-20).** `bench` is `std.time.bench<T>(name, iterations, samples, f)` returning `BenchResult` (the OPEN-51-T1 proposal, adopted as built; the closure is a value, so a function item is wrapped in `() => ...`); it prints the line of item 4 and is checked by `crates/driver/tests/bench_and_testing.rs`. The clock is `STD_TIME` in `crates/resolve/src/stdlib.rs` over `tn_clock_monotonic_ns` in `crates/runtime-c`; the fixtures are `tests/time/*` and `crates/runtime-c/tests/clock.rs`. Recorded: a `read self` method call on a captured local inside `parallel for` is E4701 even for a plain user extension (a region-analysis limitation that predates the clock), so the parallel fixture calls `Instant.now()` and reads fields. Decision record:
[`docs/design/testing-timing-benchmarking-design.md`](../design/testing-timing-benchmarking-design.md) (§7-§9).

<a id="P51.2.9.1"></a>
1. **Surface.** `Instant` is a monotonic point in time of unspecified epoch, one `i64` of nanoseconds; `Duration` is a
   non-negative span, one `u64` of nanoseconds. `Instant.now()`, `elapsed(read self)`, `since(read self, earlier)`,
   and for `Duration` the constructor `zero()`, the readers `as_nanos`/`as_micros`/`as_millis`/`as_secs` (floor) and
   `saturating_add`/`saturating_sub`. `Duration` arithmetic saturates at zero and at `u64::MAX`, never wraps;
   `elapsed` and `since` never produce a negative `Duration` (an instant later than the reading saturates at zero).
   Both types are `Copyable` with no drop obligation. No `Equatable`, `Comparable` or textual form is required in v1
   (use the `as_*` readers).

<a id="P51.2.9.2"></a>
2. **Provider.** The runtime function `tn_clock_monotonic_ns(): i64` is a Phase 51 OS provider in the shared runtime
   text: `QueryPerformanceCounter` (the frequency read once and cached, the conversion free of overflow for the
   supported uptime) on Windows, `clock_gettime(CLOCK_MONOTONIC)` elsewhere. `Instant.now()` is **infallible** at the
   language level: a provider error aborts with a `typednative: clock ...` message (Phase 53 §2.9) and never returns a
   fabricated value. Importing `std.time` has no side effect (§2.6). The LLVM backend is the gate; the frozen C backend
   may refuse the surface with **E9003**.

<a id="P51.2.9.3"></a>
3. **Effects.** `Instant.now()` is **read-only** for the effect analysis of Phase 47: it may be called inside a
   `parallel` region without **E4701**. The analysis recognizes it by the **owning module path** (`std.time`), as
   `core.ops.Drop` and `core.cmp.Equatable` are recognized, not by a general purity attribute. In a `meta` body or any
   compile-time evaluation it is **E4213** (a run-time observation, never a constant), and in a `build.tn` expression it
   keeps the build evaluator's non-folding rule (E4432).

<a id="P51.2.9.4"></a>
4. **`bench`.** A library helper over `Instant`, `core.mem.black_box` (Phase 50 §4.1.1) and the allocation counters
   (Phase 18 §14); it is not a test and not a language builtin. It runs a warm-up of at least one call and
   `max(1, iterations / 10)` calls, then `samples` batches of `iterations` calls timing each batch with one pair of
   readings, and reports the **median** and **minimum** per-iteration nanoseconds, the sample count and the allocations
   per iteration (the counter delta over the measured samples divided by `iterations`; churn in a collecting build, a
   count in the no-GC mode). The result of the closure is passed through `black_box`; `bench` allocates nothing inside
   the measured region. It prints one line per call, `name: median <ns> ns, min <ns> ns, samples <n>, allocs/iter
   <n>`, and returns the same values. There is no auto-calibration, no outlier rejection, no baseline comparison and
   no standard deviation (deferred until `core.numeric` has `sqrt`); `bench` inside `parallel` is not supported.
   `@bench` and `tn bench` are deferred; `tn test` never runs a benchmark.

<a id="P51.2.9.5"></a>
5. **The wall clock (rev 64).** The real-time clock and the local zone are ambient reads with the classification of
   `Instant.now()` (item 3): no authority, allowed in `parallel`, E4213 in `meta`; their surface, calendar fields and
   time zones are Phase 58 (`std.date.now()`, `local_zone()`). **Not in this rule:** `sleep`, timers and
   `Equatable`/`Comparable`/formatting of `Instant` and `Duration` are deferred, each until a consumer needs it.

<a id="P51.2.9.6"></a>
6. **OPEN-51-T1 - the `bench` signature (adopted as built, 2026-11-20; the owner may still choose the three-argument form).** Proposed: `bench<T>(name: string, iterations: u64, samples: u64, f: function() -> T): BenchResult`
   in `std.time`, with `BenchResult { median_ns, min_ns, samples, allocations_per_iter }`; the alternative is three
   arguments with a fixed sample count and a separate `std.bench` module. One signature is fixed with its smoke test.

Tests (written with the implementation): `now` is non-decreasing over repeated calls; `elapsed`/`since` are non-negative;
`Duration` conversion (floor) and saturation; the two existing `std.time` import fixtures still compile after the
placeholder is replaced; `Instant.now` in `parallel` (no E4701) and in `meta` (E4213); a runtime harness
(`crates/runtime-c/tests/clock.rs`) for the Windows and, where available, POSIX provider; no test asserts a precise
duration, an epoch or a calendar value; a smoke package parses the `bench` output line and asserts non-negative values,
never a timing threshold.

### 2.10 The environment view (rev 20)

Source: Design rev 5 section 3.1 ("`args`, environment, cwd ... are separate concepts"); `docs/design/phase51-os-provider-design.md`
OS-D12.

<a id="P51.2.10.u1"></a>

1. **Operations.** `EnvironmentView` (a handle of `std.env`, still obtainable only from the entry's `ProcessContext`)
   offers, all with a `read` receiver: `args(): Array<String>`, `var(name: string): String?` (the name is the built-in `string`), `vars(): Array<EnvVar>`
   and `current_dir(): String?`. `EnvVar` is `{ name: String, value: String }`. The strings are owned `alloc.string.String`
   values.

<a id="P51.2.10.u2"></a>

2. **Capture.** The arguments and the variables are captured **once at process start** by the generated entry; a later
   change to the process environment is not observable. `current_dir` is read at the call. The first argument is the program
   name exactly as the operating system gave it.

<a id="P51.2.10.u3"></a>

3. **Names.** A `var` name that is empty or contains `=` or NUL names no variable and yields `none`. Comparison is
   case-insensitive on Windows and exact elsewhere.

<a id="P51.2.10.u4"></a>

4. **Decoding (implementation-defined within this bound).** The text is converted to UTF-8; an unrepresentable sequence
   becomes U+FFFD. The exact form is the filesystem increment's `args_os`/`var_os`.

<a id="P51.2.10.u5"></a>

5. **Effects.** The operations are opaque to the effect analysis (Phase 47): they may not appear in a `parallel` body.

<a id="P51.2.10.u6"></a>

6. **Targets.** A target whose entry does not capture `argc`/`argv` (the frozen C backend) reports an empty `args()` on a POSIX
   host; `vars()` and the Windows arguments come from the operating system on first use.

Tests: the arguments the program was started with (including one with a space and one empty), a variable present, absent,
empty and with an invalid name, `vars()` containing a variable the test set, `current_dir()` equal to the directory the
process started in, a non-UTF-8 byte in a POSIX argument becoming U+FFFD (skipped on Windows), a case-insensitive lookup
on Windows and an exact one elsewhere, and a `parallel` body calling `args()` rejected.

### 2.11 The standard streams (rev 21)

Source: `docs/design/phase51-os-provider-design.md` OS-D4, OS-D17, OS-D18.

<a id="P51.2.11.u1"></a>

1. **The slice and the resources.** `ProcessContext` carries a fourth handle, `stdio: std.stdio.StdioAuthority`. Its
   methods `stdin(): Stdin`, `stdout(): Stdout` and `stderr(): Stderr` return field-less `@trusted_access` resources,
   so a resource exists only if obtained from the authority (E4009 otherwise).

<a id="P51.2.11.u2"></a>

2. **Protocols.** `Stdin implements core.io.Reader<OsError>`; `Stdout` and `Stderr` implement `Writer<OsError>` and
   `Flush<OsError>`. `OsError` has the arm `Other(i32)`, the raw OS code of a failed call.

<a id="P51.2.11.u3"></a>

3. **Reads and writes.** A read returns what the OS delivered (at most the buffer length) and `0` at end of input,
   including a closed pipe; standard input is a byte stream with no newline translation; an empty buffer returns `0`
   without a read. A write writes the whole slice; `Stdout` and `Stderr` use the streams `print` uses, so the two keep
   their order, and are text-mode on Windows.

<a id="P51.2.11.u4"></a>

4. **Blocking.** A blocking read does not stall another thread's collection and keeps its own stack scanned
   (implementation-defined mechanism, observable guarantee: no deadlock and no lost object).

<a id="P51.2.11.u5"></a>

5. **Effects.** The operations are opaque to the effect analysis (Phase 47): not allowed in a `parallel` body.

Tests: reading a piped input in several chunks to end of input, an empty input, a closed input, bytes written to
standard output and error arriving in order with `print`, a flush, a vectored read and write, `OsError.Other` carrying a
code (a write to a closed stream), a blocked reader not stalling a collection (a runtime harness with two threads), and
a `parallel` body calling a stream operation rejected.

### 2.12 The error domain (rev 22)

Source: `docs/design/phase51-os-provider-design.md` OS-D8, OS-D18.

<a id="P51.2.12.u1"></a>

1. **One domain.** Every provider resource - files, directories, the standard streams, pipes and child streams -
   reports failure in `std.fs.OsError`. A caller composes it with an application error explicitly, with `Result.map_error`
   (Phase 50 section 6.3.3); there is no implicit conversion.

<a id="P51.2.12.u2"></a>

2. **The arms are closed.** `OsError` has exactly: `InvalidOptions`, `InvalidMode`, `InvalidPath`, `NotFound`,
   `PermissionDenied`, `AlreadyExists`, `NotADirectory`, `IsADirectory`, `DirectoryNotEmpty`, `NoSpace`, `EscapesRoot`,
   `Unsupported` and `Other(i32)`. A `match` over it is exhaustive without a wildcard, so adding an arm is a revision of this
   phase.

<a id="P51.2.12.u3"></a>

3. **`Other` carries the raw code.** `Other(code)` is the operating-system code of the failed call (a Win32 error or
   NTSTATUS on Windows, `errno` elsewhere). It is the only arm with a target-specific payload; the kind-to-arm mapping is
   implementation-defined, and a failure that fits no named arm is `Other`.

<a id="P51.2.12.u4"></a>

4. **What the arms mean.** `InvalidOptions` and `InvalidMode` are section 2.7's. `InvalidPath`: a name component the provider
   cannot accept (empty, containing a separator or a NUL, `.`/`..` where a single name is required, or malformed for the
   platform). `EscapesRoot`: a path that would leave the root of a confined scope, a link met during resolution included.
   `Unsupported`: a capability the target does not provide. The remaining arms are the usual meanings of the names.

Tests: `tests/layers/os_error_arms.tn` matches every arm exhaustively; `tests/layers/fs_open_options.tn` keeps the portable
option rules on the renamed type.

### 2.13 Paths (rev 23)

Source: `docs/design/phase51-os-provider-design.md` OS-D9.

<a id="P51.2.13.u1"></a>

1. **A path is bytes.** `std.path.Path` (owned) and `PathSlice` (borrowed) hold `u8` units in the platform's native text
   form: raw bytes on POSIX, WTF-8 on Windows. Valid UTF-8 text is a valid path on both targets. The portable separator is
   `/`. A path imposes no structure: it is not validated when built, and resolving it is the file system's job.

<a id="P51.2.13.u2"></a>

2. **Building.** `Path.new`, `Path.from_str(string)`, `Path.from_text(StringSlice)` (infallible), `Path.from_bytes(Slice<u8>)`
   (the bytes as they are), `join(PathSlice)` (inserts one `/` when the left side is non-empty and does not end in one),
   `len`, `is_empty`, `as_slice`; and on `PathSlice`: `len`, `is_empty`, `as_bytes`, `to_path` and `equals` (byte equality).

<a id="P51.2.13.u3"></a>

3. **Text is a checked conversion.** `PathSlice.to_text` returns the `String` when the bytes are valid UTF-8 and
   `Err(PathEncodingError.NotText)` otherwise. `to_text_lossy` always succeeds: each byte that does not begin a well-formed
   UTF-8 sequence becomes one U+FFFD.

<a id="P51.2.13.u4"></a>

4. **Other encodings are explicit and use the codec contracts.** `path_from_encoded<C, E, D>(source, write codec)` runs a
   `core.encoding.DecodeCodec` whose output is UTF-8 and returns a `Path`; `path_encode<C, E, D>(source, write codec)` runs an
   `EncodeCodec` whose input is UTF-8 over the text form of a path and returns the bytes. Any codec works, the built-in
   UTF-16LE or one the application supplies. The type arguments are explicit, as for `decode_into`. The output region is four
   bytes per input byte plus eight.

<a id="P51.2.13.u5"></a>

5. **Failures.** `PathEncodingError.NotText`: the path to encode is not valid UTF-8. `InvalidInput`: the codec rejected its
   input, or the input ended inside a sequence (a `Finished` status is required). `OutputTooLarge`: the codec needed more
   than the output region.

<a id="P51.2.13.u6"></a>

6. **Exact environment (rev 31).** `EnvironmentView.args_os` and `var_os` return the exact form; see section 2.18.

Tests: `tests/layers/path_text.tn`, `path_lossy.tn` and `path_encoded.tn` (UTF-16LE both ways, a user Latin-1 codec, an odd
byte count, `NotText`).

### 2.14 The file resources (rev 24)

Source: `docs/design/phase51-os-provider-design.md` OS-D5 to OS-D7, OS-D10, OS-D11.

<a id="P51.2.14.u1"></a>

1. **A confined root.** `FileSystemAuthority.open_root(host: PathSlice)` opens a host directory and returns a `Dir` whose
   handle every later path resolves from. A target whose confinement has not passed its conformance suite returns
   `Err(OsError.Unsupported)`; Windows and Linux are enabled (rev 27), macOS and every other target are not. An empty host path is `InvalidPath`; a missing one
   is `NotFound`.

<a id="P51.2.14.u2"></a>

2. **Paths are walked.** A path is split at `/`, empty components and `.` are dropped, and each component is resolved
   against a directory handle, never joined into text. `..` returns to the handle the walk came from; **above the
   starting directory it is `EscapesRoot`**. An empty path, a path starting with `/`, a component that is a drive, contains
   `:` or a backslash (Windows) or a NUL, and a last component that is `..` or absent are `InvalidPath`. A symlink,
   junction or mount point met anywhere in the walk is `EscapesRoot` and is never followed. Under POSIX rules a backslash
   and a colon are ordinary bytes of a name: the walk reaches a name that does not exist (`NotFound`).

<a id="P51.2.14.u3"></a>

3. **`Dir`.** `open_dir(path)`, `open(path, OpenOptions)`, `open_read(path)`, `create(path)` (write, create, truncate) and
   `close(move self)`. Dropping a `Dir` closes it and discards the close error; `close` returns it.

<a id="P51.2.14.u4"></a>

4. **`File`.** Movable, not copyable. `Reader`, `Writer`, `Flush`, `ReadAt` and `WriteAt` over `OsError`; `len`,
   `set_len`, `position`, `set_position`, `close(move self)`. The cursor is the file's: `read_bytes` and `write_bytes` use
   and advance it; `read_at` and `write_at` leave it alone. A short transfer is returned as it is and `0` for a non-empty
   read is the end of the file. A file opened for append writes at the end regardless of the cursor, and `write_at` on it is
   `InvalidMode`.

<a id="P51.2.14.u5"></a>

5. **Failures.** Every failed call is the `OsError` arm of its kind (section 2.12): a missing name `NotFound`; an existing
   one under `create_new` `AlreadyExists`; a directory opened as a file `IsADirectory`; a file opened as a directory
   `NotADirectory`; a refusal `PermissionDenied`; a full disk `NoSpace`; anything else `Other(code)`. Section 2.7's option
   rules are checked first (`InvalidOptions`).

<a id="P51.2.14.u6"></a>

6. **Where confinement is claimed (rev 27).** `open_root` is enabled only on a target where the conformance suite
   (`crates/driver/tests/os_confinement.rs`, Design 17.3) has run and passed: Windows (NTFS; junctions and symlinks) and Linux
   (glibc, ext4, under WSL2; symlinks). The suite covers `..` at every depth, absolute paths, names that are special on one
   host and ordinary on the other, links at the root and at depth refused by every operation, a root opened through a link, a
   directory replaced by a link between two operations, and a file renamed while open. It does not cover a component replaced
   inside one call, other file systems or kernels, or macOS; those targets answer `Unsupported` until their own run.

Tests: `crates/driver/tests/os_fs.rs` (an end-to-end program: create, write, read with the cursor and positionally,
append, `set_len`, nested directories, `..`, every failure, a junction), `crates/runtime-c/tests/os_files.rs` (the layer
below), `crates/driver/tests/os_confinement.rs` (the conformance suite, Windows and Linux) and
`tests/layers/fs_root_missing.tn`.

### 2.15 Native-test parameters (rev 25)

Source: `docs/design/phase51-os-provider-design.md` OS-D16.

<a id="P51.2.15.u1"></a>

1. **Recognized parameters.** A native test (Phase 32 §5.6, Phase 44 §25) may declare parameters only
   of `std.context.ProcessContext` and `std.testing.TestEnv`. Each type appears at most once, in any
   order, with read access (unmarked or `read`). Any other type, an optional/array/generic form, a
   `write` or `move` parameter, or a repeated type is **E3208**. A test without parameters is
   unchanged.

<a id="P51.2.15.u2"></a>

2. **The values.** `ProcessContext` is the same value `main` would receive: the runtime's process
   capture is already initialized, and the four authority handles are the zero-initialized values of
   the entry rule. `std.testing.TestEnv` carries two `Dir` roots:
   - `scratch: Dir` over `TN_NATIVE_TEST_DIR`, the per-test writable directory the runner creates;
   - `package: Dir` over `TN_TEST_PACKAGE_ROOT`, the package root (or the file's directory for a
     single-file test). Tests treat it as read-only by convention; the handle itself is not read-only.

<a id="P51.2.15.u3"></a>

3. **Construction and failures.** `TestEnv.new(context: ProcessContext): Result<TestEnv, OsError>`
   reads the two variables and opens each root through `FileSystemAuthority.open_root`, so
   `EscapesRoot`, `InvalidPath` and the target gate of §2.14 apply (Windows and Linux; `Unsupported`
   elsewhere). A missing variable is `NotFound`; an `open_root` failure is propagated.

<a id="P51.2.15.u4"></a>

4. **Passing.** The generated dispatcher constructs the context and, when the test declares it, the
   `TestEnv`, then calls the test with the values in declaration order. The construction is a trusted
   harness step; the test body cannot construct the authority types itself (E4009). A `TestEnv` value
   owns its two `Dir` handles and closes them when dropped.

Tests: `crates/driver/tests/native_tests.rs` (`test_parameters_receive_the_process_context_and_a_test_env`,
`package_test_parameters_receive_the_context_and_test_env`, and the E3208 misuse cases).

### 2.16 Directory operations and one-shot helpers (rev 26)

Source: `docs/design/phase51-os-provider-design.md` OS-D5, OS-D7, OS-D8; increment I4.

<a id="P51.2.16.u1"></a>

1. **Directory operations.** On a `Dir`, every path follows §2.14 item 2 (component walk, `..` cannot leave the root, a link is `EscapesRoot`):
   - `create_dir(path)` creates one directory; an existing name is `AlreadyExists` and a missing parent is `NotFound`;
   - `remove_file(path)` removes a file; a directory is `IsADirectory`;
   - `remove_dir(path)` removes an empty directory; a non-empty one is `DirectoryNotEmpty` and a file is `NotADirectory`;
   - `rename(from, to)` moves or renames one entry inside the root. The destination must not exist: an existing one is `AlreadyExists`, and this operation never replaces it. A missing destination parent is `NotFound`;
   - `metadata(path)` returns `Metadata { len: usize, kind: EntryKind, modified_ns: i64, read_only: bool }`, where `EntryKind` is `FileEntry`, `DirectoryEntry` or `OtherEntry`. It does not open the object for I/O; a link is `EscapesRoot`;
   - `read_dir()` lists this directory's entries as `Path` names only, without `.` and `..`, in an unspecified order. It does not recurse and does not follow links: a link appears as its own name and fails when used.

<a id="P51.2.16.u2"></a>

2. **One-shot read helpers.** `read_file(path, limit)` and `read_to_string(path, limit)` open, transfer and close in one call on the confined `Dir`. They read until end of file or until the `ByteLimit` cap. The result distinguishes the failures: `ReadFileError`/`ReadTextFileError` have `Open(OsError)` for the open and `Read(...)` for the transfer, carrying the existing `alloc.io.ReadToEndError`/`ReadAllError` (`LimitExceeded`, `Alloc(AllocError)`, `Source(OsError)`; `InvalidUtf8` for the text form). A cap the content exceeds is `LimitExceeded`, never a truncation; an allocation failure is `Alloc`, never a limit failure. This closes **P51-11-R1**.

<a id="P51.2.16.u3"></a>

3. **One-shot write helpers.** `write_file(path, data)` and `write_string(path, text)` create the file when absent and truncate it when present (the `create` options), write every byte (`write_all`), and close. `WriteFileError` has `Open(OsError)` and `Write(WriteAllError<OsError>)`; a close failure after a successful write is discarded, as the drop rule of §2.14 item 3 states (superseded by §2.39 item 1: the close is observed).

Tests: `crates/runtime-c/tests/os_files.rs` (the six runtime operations and their arms) and
`crates/driver/tests/os_dir.rs` (the end-to-end program).

### 2.17 The process core (rev 28)

Source: `docs/design/phase51-os-provider-design.md` OS-D15, OS-Q6; Design 13.1-13.4, 14.4.

<a id="P51.2.17.u1"></a>

1. **Authority.** Starting a process takes a `ProcessAuthority` (the `processes` slice of `ProcessContext`). `Command` is a
   description: building one grants nothing and starts nothing. `Command.new(program)`, `Command.from_path(PathSlice)`, `arg(text)`, `arg_path(PathSlice)`,
   `cwd(PathSlice)`, `env(name, value)`, `env_clear()`, `stdin(Stdio)`, `stdout(Stdio)` and `stderr(Stdio)` configure it.
   `env` sets a variable and `env_remove` removes one, in call order, on top of the inherited environment (or of the empty
   one after `env_clear`). A program name without a directory is looked up on the child's `PATH`.

<a id="P51.2.17.u2"></a>

2. **Stdio.** `Inherit` (the parent's stream), `Pipe` (a pipe whose parent end is exposed by the child), `Discard` (the
   null device) or `Close` (the child gets no handle for the stream; a read or write by the child fails). The default is `Inherit` for `spawn`. Every handle the child does not need is closed in the child: it
   inherits only the three standard streams.

<a id="P51.2.17.u3"></a>

3. **`ChildProcess`.** `spawn` returns `Result<ChildProcess, OsError>`. A spawn failure is an `OsError` (section 2.12):
   `NotFound` for a program that does not exist, `PermissionDenied` for one that may not be run, `InvalidPath` for an empty
   program name or a NUL in a name, and `NotFound` also for a working directory that does not exist; `Other(code)` for anything else. The child exposes `stdin()`, `stdout()` and `stderr()`
   (views over the pipes, valid until the child is consumed; reading a stream that is not piped is `InvalidMode`),
   `close_stdin()` (the child sees end of input) and `id()`. A write to a child that has already ended is an `OsError`, never
   a fatal signal: on POSIX the runtime ignores `SIGPIPE` from the first spawn on.

<a id="P51.2.17.u4"></a>

4. **The finish obligation.** A `ChildProcess` is consumed by exactly one of `wait(move self)`, `force_stop(move self)` and
   `detach(move self)`. Dropping one that is neither terminates the process with the message `typednative: child process
   dropped without wait or detach` (the abort policy of Phase 53 section 2.9); it is never silently ignored, because a
   dropped running child would be left unreaped. `wait` blocks until the child ends and returns its `ExitStatus`;
   `force_stop` ends the child without cooperation (`TerminateProcess` on Windows, `SIGKILL` on POSIX) and then reaps it,
   returning the status; `detach` releases the child and keeps it running.

<a id="P51.2.17.u5"></a>

5. **`ExitStatus`.** `success()` is true for exit code zero. `code()` is the exit code, absent when the child was ended by a
   signal; `signal()` is the signal number (POSIX only, absent on Windows).

<a id="P51.2.17.u6"></a>

6. **`output()`.** `Command.output(authority, stdout_limit, stderr_limit)` spawns with `stdout` and `stderr` piped (its
   `stdin` is the null device), drains **both streams concurrently** into buffers bounded by the
   `ByteLimit`s, waits for and reaps the direct child, and returns `ProcessOutput { status, stdout, stderr }`. If a stream
   exceeds its limit, the child is force-stopped and reaped, the bytes captured up to the limit are kept, and the call
   returns `Err(ProcessError.OutputLimitExceeded(output))`. A spawn failure is `Err(ProcessError.Os(error))`. Unbounded
   capture is spelled `ByteLimit.Unlimited` and is never the default.

<a id="P51.2.17.u7"></a>

7. **Policy and scope.** The default lifetime policy is `IsolatedChild`: `force_stop` targets the direct child only
   (`ManagedGroup` is item 9). A file-backed `Stdio` is section 2.19 (rev 32) and cooperative termination is section 2.20 (rev 33). Windows and Linux are implemented; macOS answers `Unsupported` until its own run. A detached child on POSIX
   stays a zombie until this process exits.

<a id="P51.2.17.u8"></a>

8. **`run` (rev 29).** `Command.run(authority, body)` spawns the command with its configured streams and calls `body` with a
   `RunningChild`: a borrowed view with `id()`, `stdin()`, `stdout()`, `stderr()`, `close_stdin()` and `stop()` (ends the child
   without its cooperation). When `body` returns, `run` closes the child's input, waits for it and reaps it, and returns its
   `ExitStatus`; a spawn failure is `Err(OsError)` and `body` is not called. The child cannot outlive `run`, so there is no
   finish obligation to meet. Draining several piped streams concurrently is the body's responsibility (a body that reads
   them one after the other can deadlock once the unread pipe fills); `output()` is the ready-made concurrent form.

<a id="P51.2.17.u9"></a>

9. **`ManagedGroup` (rev 30).** `Command.lifetime(ProcessLifetimePolicy)` selects `IsolatedChild` (default) or `ManagedGroup`.
   A `ManagedGroup` child belongs to an OS-managed group: a Job Object on Windows (created suspended, assigned, then resumed) and
   a process group on POSIX. `force_stop`, `RunningChild.stop()` and the termination `output()` performs on a limit end every
   process still in the group; `wait`, `run` and `output()` tear the group down after the direct child is reaped, and
   `output()` also ends it when the direct child ends while a captured stream is still held open by a descendant. `detach`
   releases the child and its group and leaves them running. It is not a sandbox: a descendant that creates a new POSIX
   session or process group, or a Windows process allowed to break away from the job, escapes it.

Tests: `crates/runtime-c/tests/os_process.rs` (the runtime layer on a real child), `crates/driver/tests/os_process.rs` (an
end-to-end program: spawn, pipes, exit codes, `output()` with both streams and the limit, a missing program, the drop
obligation) and the POSIX run through `scripts/linux-probe.ps1`.

### 2.18 The exact environment (rev 31)

Source: `docs/design/phase51-os-provider-design.md` OS-D9, OS-D12.

<a id="P51.2.18.u1"></a>

1. **`args_os`.** `EnvironmentView.args_os(): Array<Path>` returns the program name and every argument in the form the operating
   system holds them: raw bytes on POSIX, WTF-8 on Windows (the UTF-16 command line split by the rules of
   `CommandLineToArgvW`, unpaired surrogates carried as three-byte sequences). `args()` is the lossy text of the same values.

<a id="P51.2.18.u2"></a>

2. **`var_os` and `vars_os`.** `var_os(name: PathSlice): Path?` returns the value of the variable called `name`, or `none`; a
   name that is empty or contains `=` or NUL is never a variable, and Windows compares names case-insensitively (the rule of
   `var`). `vars_os(): Array<OsVar>` returns every variable as `OsVar { name: Path, value: Path }` in the order the operating
   system lists them.

<a id="P51.2.18.u3"></a>

3. **`current_dir_os`.** `current_dir_os(): Path?` returns the working directory at the call, or `none` when the OS cannot
   report it.

<a id="P51.2.18.u4"></a>

4. **Capture.** The runtime captures the exact form once, at process start, next to the lossy one; the strings live in memory
   the program never frees, so a `Path` handed out is an owned copy and the capture stays valid under `TN_NO_GC`.

Tests: `crates/runtime-c/tests/process_env.rs` (the exact capture and the exact lookup) and `crates/driver/tests/os_env_exact.rs`
(an end-to-end program run with an argument and a variable that are not valid text).

### 2.19 A file-backed `Stdio` (rev 32)

Source: `docs/design/phase51-os-provider-design.md` OS-D15, Design 13.2.

<a id="P51.2.19.u1"></a>

1. **Setters.** `Command.stdin_file(move file: File)`, `stdout_file(move file: File)` and `stderr_file(move file: File)`
   connect the child's stream to an open file. `Stdio` is unchanged. A later call of `stdin`/`stdout`/`stderr` with a `Stdio`
   replaces a file set earlier for the stream, and a file replaces a `Stdio`.

<a id="P51.2.19.u2"></a>

2. **Ownership.** The command keeps the `File` (it closes when the command is dropped). At spawn the child receives its own
   duplicate of the handle (inheritable on Windows, a duplicated descriptor on POSIX), so the parent's `File` stays valid and
   independent. Both refer to one open file, so **the OS file offset is shared**: the child starts at the file's current OS
   offset and moves it. `read_at`/`write_at` do not move that offset.

<a id="P51.2.19.u3"></a>

3. **Scope.** The files apply to `spawn` and `run`; `output()` captures stdout and stderr and gives the child the null device as
   input, so it ignores them. Windows and Linux; no new diagnostic code (a failed duplication is the ordinary `OsError`).

Tests: `crates/runtime-c/tests/os_process.rs` (a child reads one file and writes another; the parent's handles stay usable and
share the offset) and `crates/driver/tests/os_process.rs` (the same through `std.process` and `std.fs`).

### 2.20 Cooperative termination (rev 33)

Source: `docs/design/phase51-os-provider-design.md` OS-D15, Design 13.4.

<a id="P51.2.20.u1"></a>

1. **`request_stop`.** `ChildProcess.request_stop(read self): Result<void, OsError>` and `RunningChild.request_stop()` ask the
   child to end and return at once without consuming the child. The child may handle, delay or ignore the request; the caller
   waits and escalates to `force_stop` (`stop` in a `run` body). It is distinct from `stop`/`force_stop`, which end the child
   without its cooperation.

<a id="P51.2.20.u2"></a>

2. **Per target.** POSIX sends `SIGTERM` to the child, or to its whole group under `ManagedGroup`. Windows answers
   `Unsupported`: a console control event reaches a child only if it shares a console and has a process group of its own,
   which would change every child's `Ctrl-C` behavior.

Tests: `crates/driver/tests/os_process.rs` (a child that handles `SIGTERM` ends with its own code 42 on Linux; on Windows the
request is `Unsupported` and `force_stop` ends the child). Negative control: with the signal not sent the child exits 0.

### 2.21 Project scopes (rev 34)

**Status: implemented (2026-11-25).** Source: Design 4.1, `docs/design/phase51-os-provider-design.md` OS-Q1; the declaration is
Phase 44 section 26.

<a id="P51.2.21.u1"></a>

1. **Surface.** `FileSystemAuthority.open_project_root(read self): Result<Dir, OsError>` opens the scope `project` and
   `open_scope(read self, read name: string): Result<Dir, OsError>` opens the named scope of the running program's target.
   Both return the same confined `Dir` as `open_root` (section 2.14): `..` cannot leave the scope directory and a link is never
   followed. They exist on the targets where `open_root` does (Windows and Linux); elsewhere they answer `Unsupported`.

<a id="P51.2.21.u2"></a>

2. **Resolution.** The scope's host path is the resource base joined with the scope's relative path (Phase 44 section 26
   item 6). The resource base is `TN_PACKAGE_ROOT` when set and non-empty (development), otherwise the directory containing
   the running executable (rev 35). A program with no determinable base, or whose scope directory does not exist, gets
   `NotFound`; a name that is not in the program's table gets `NotFound` too.

<a id="P51.2.21.u3"></a>

3. **Undeclared scope (E4441).** When the argument of `open_scope` is a string literal that the target does not declare, the
   call is the build/configuration diagnostic **E4441** at the argument, not a runtime failure (section 2.1). A non-literal
   argument is checked at run time (item 2).

<a id="P51.2.21.u4"></a>

4. **No authority.** A scope is a name for a directory. Obtaining the `Dir` still requires the `FileSystemAuthority` the program
   received; a library cannot reach the project directory unless it is handed that authority or a `Dir`.

Tests: `crates/driver/tests/scope_path.rs`: `open_project_root` and `open_scope("assets")` read a file under `tn run`;
`NotFound` without `TN_PACKAGE_ROOT`; E4441 for a literal undeclared name; a non-literal unknown name is `NotFound`;
`..` from a scope `Dir` is `EscapesRoot`.

### 2.22 Deadlines and process timeouts (rev 36)

Source: owner decision 2026-11-29 (a deadline first, a token later). Sections 2.9 and 2.17.

<a id="P51.2.22.u1"></a>

1. **`Deadline`.** `std.time.Deadline` is a point on the monotonic clock, one `i64` of nanoseconds like `Instant`;
   it is `Copyable` with no drop obligation. `Deadline.after(Duration)` is now plus the span (saturating at the largest
   representable instant), `Deadline.at(Instant)` names an instant, `remaining(read self): Duration` is the span left
   (zero once reached) and `expired(read self): bool` is true when none is left. A deadline is never built on a wall
   clock: the wall clock (`SystemTime`) stays deferred (section 2.9 item 5).

<a id="P51.2.22.u2"></a>

2. **`wait_until`.** `ChildProcess.wait_until(write self, deadline): Result<ExitStatus, WaitError>`, with
   `WaitError { Os(OsError), TimedOut }`. If the child ends by the deadline it is reaped, `self` is finished and the call
   returns its `ExitStatus`. If the deadline passes first the call returns `Err(WaitError.TimedOut)` **and the child keeps
   running**: `self` is not consumed, the finish obligation of section 2.17 item 4 still holds, and the caller may call
   `wait_until` again, `request_stop`, `force_stop` or `detach`. A deadline already expired still reports a child that has
   already ended. Using a `ChildProcess` whose `wait_until` succeeded is `Os(InvalidMode)`. The child's input is not
   closed by this call.

<a id="P51.2.22.u3"></a>

3. **`output_until`.** `Command.output_until(authority, stdout_limit, stderr_limit, deadline)` is `output` with a
   deadline for the whole call. If the child and both streams finish by the deadline the result is that of `output`. If the
   child is still running when it passes, the child is force-stopped and reaped (`IsolatedChild`: the direct child; a
   `ManagedGroup` ends the group), both pipes are drained and dropped, and the call returns
   `Err(ProcessError.TimedOut(output))` with the bytes captured up to then and the status of the stopped child. A stream
   that exceeded its limit is still `OutputLimitExceeded`, which takes precedence. A spawn failure is
   `Err(ProcessError.Os(error))`. `ProcessError` gains the arm `TimedOut(ProcessOutput)`.

<a id="P51.2.22.u4"></a>

4. **Per target.** The runtime waits on the remaining span in whole milliseconds, rounded up: Windows with
   `WaitForSingleObject` on the process (and a timer thread for the capture), POSIX with a bounded poll of `waitid` and
   `poll` (a capture checks the deadline at least every 50 ms). The span is clamped to 2^31-2 ms (about 24.8 days); a longer
   deadline behaves as that. As with `output` (item 7 of section 2.17), a descendant of an `IsolatedChild` that holds a
   captured stream open after the direct child ends can keep the capture open past the deadline; `ManagedGroup` closes
   that case.

<a id="P51.2.22.u5"></a>

5. **Not in this rule.** `core.cancellation` as an observable request (Phase 47 increment H; the token itself is section 2.23);
   a deadline on `Command.run` (its body is arbitrary code and is not interruptible); a wall clock; `sleep`; a deadline on
   file or pipe reads. Each waits for a consumer.

Tests: `crates/driver/tests/os_process.rs` (the `deadline` scenario) and `crates/runtime-c/tests/os_process.rs`: a child that
sleeps is stopped by `output_until` with its captured prefix; `wait_until` times out and the child is then ended by
`force_stop`; a generous deadline returns the status; an expired deadline still sees an ended child. Negative control: with
the runtime wait ignoring the span the timeout tests do not return `TimedOut`.

### 2.23 The cancellation token and cancellable process waits (rev 37)

Source: owner decision 2026-11-29 (a library token, polled and signaled). Sections 2.17 and 2.22; Phase 47 section 35.2.

<a id="P51.2.23.u1"></a>

1. **`CancelToken`.** `core.cancellation.CancelToken` is a handle to a shared flag that goes from clear to set once and never back. It is
   `@thread_safe` (it may be shared by reference across threads and `clone`d into them), not `Copyable`, and has a drop obligation: the state
   is freed when the last owner drops. `CancelToken.new()` is **polled**: it owns no operating-system resource and is observed by reading the
   flag. `CancelToken.signaled()` is the **low-latency** form: it also owns an event (Windows manual-reset event, POSIX pipe) that `cancel`
   raises, so a wait blocked on it wakes at once; if the system refuses the event the token is a polled one and every contract below still holds.
   `clone(read self)` returns a handle to the same state, `cancel(read self)` sets the flag (idempotent, callable from any thread, and it
   raises the event), `is_cancelled(read self): bool` reads it. A token is a request, not a rollback: it stops nothing by itself.

<a id="P51.2.23.u2"></a>

2. **What observes it.** In this revision a token is observed by `wait_cancellable` and `output_cancellable` (items 3 and 4) and by code that
   calls `is_cancelled`. `cancellation.check()` does **not** observe a token (Phase 47 increment H3b: a checkpoint outside the body of a pooled
   `parallel for`). `std.time.Deadline.never()` is a deadline that does not expire (it is the largest representable instant), for a wait bounded
   only by the token.

<a id="P51.2.23.u3"></a>

3. **`wait_cancellable`.** `ChildProcess.wait_cancellable(write self, read token: CancelToken, deadline): Result<ExitStatus, WaitError>`
   is `wait_until` that also ends when `token` is set. `WaitError` gains the arm `Cancelled`. If the child ends first it is reaped and its
   status returned (an ended child wins over an already set token and over an expired deadline); otherwise the call returns `Err(WaitError.Cancelled)`
   or `Err(WaitError.TimedOut)`, whichever was observed first, and in both cases the child keeps running and `self` is not consumed, exactly as
   `TimedOut` in section 2.22 item 2.

<a id="P51.2.23.u4"></a>

4. **`output_cancellable`.** `Command.output_cancellable(authority, stdout_limit, stderr_limit, read token, deadline)` is `output_until`
   that also ends when `token` is set: the child is force-stopped and reaped, both pipes are drained and dropped, and the call returns
   `Err(ProcessError.Cancelled(output))` with the bytes captured so far and the status of the stopped child. `ProcessError` gains the arm
   `Cancelled(ProcessOutput)`. Precedence: a stream over its limit (`OutputLimitExceeded`) first, then whichever of the deadline and the token
   was observed first; a child that had ended before either was observed is the ordinary result.

<a id="P51.2.23.u5"></a>

5. **Per target.** A signaled token wakes a blocked wait at once (Windows: the event is one of the handles of the wait; POSIX: the pipe is one of
   the descriptors of the `poll`). A polled token is read at the existing wait steps: at most 5 ms for `wait_cancellable` on POSIX and 50 ms for a
   capture on both targets and for `wait_cancellable` on Windows. A token passed to a wait observes only the flag it holds; a cancellation that
   precedes the call is observed by the first check.

<a id="P51.2.23.u6"></a>

6. **Not in this rule.** A token observed by `cancellation.check()`, by `parallel`/`concurrent`/`spawn` or by a file or socket read (H3b and
   the consumers that follow); `Command.run` with a token; a token that can be reset; a parent/child token tree. Each waits for a consumer.

Tests: the `cancel` cases of `crates/runtime-c/tests/os_process.rs` (the flag shared by clones, a set token ending a poll, an ended child
winning, a token set from another thread waking a poll and a capture, polled and signaled) and of `crates/driver/tests/os_process.rs`.
Negative control: with the runtime ignoring the token the cancellable waits do not return `Cancelled`.

### 2.24 Runtime fragments of standard-library modules (rev 38)

Source: `docs/design/net-provider-design.md` (NET-D4: `std.net` is a standard-library module whose C part lives in the runtime). Implemented for `std.net` by rev 39; see §2.25 and its refinement of the linking rule below.

<a id="P51.2.24.u1"></a>

1. **Fragment.** A standard-library module may own a runtime fragment: a C text embedded in the compiler beside the runtime. It is compiled to its
   own object through the runtime-object mechanism (the same cache directory; the key is the fragment text, `-O`, PIC, the target flags and the
   `clang --version`; `TN_RUNTIME_CACHE=0` disables it). It may use runtime internals (the collector bracket, the event of a signaled
   `CancelToken`); its symbols are `tn_`-prefixed and reserved (E4925).

<a id="P51.2.24.u2"></a>

2. **When it links.** The driver links the object, and the module's system libraries for the target (for `std.net` on Windows, `ws2_32`), only into a
   program in which a source outside the standard library **names the module** (`std.net`, or a `.net` member; rev 39: loading the module is not enough,
   because `ProcessContext.net` loads `std.net` in every program that imports `std.context`, and its function bodies call the fragment's symbols). The
   runtime carries weak definitions of those symbols that answer `Unsupported`, so any other program links nothing extra and still links.

<a id="P51.2.24.u3"></a>

3. **Frozen C backend.** A program that loads such a module is refused with E9003 (ENG-5.3).

<a id="P51.2.24.u4"></a>

4. **Not in this rule.** The surface of `std.net` (`NetAuthority`, `NetError`, `SocketAddr`, the `net` field of `ProcessContext`), which needs its own
   revision before the first increment; a table of third-party native libraries (libuv, a TLS library), which needs its own revision if the N0 spike
   chooses one.

Tests (with the first fragment): a program that does not load the module has no fragment object and no extra system library on its link line; a
program that loads it has both; the C backend answers E9003. Negative control: linking the fragment unconditionally fails the first.

### 2.25 `std.net`: TCP (rev 39)

Source: `docs/design/net-provider-design.md` (NET-D5 to NET-D11, N1).

<a id="P51.2.25.u1"></a>

1. **Addresses.** `SocketAddr` is a `Copyable` value: a family (`IpFamily.V4` or `V6`), 16 address bytes, a `u16` port and a `u32` IPv6 scope. `SocketAddr.parse(text)`
   accepts exactly four decimal octets without leading zeros for IPv4 (`127.0.0.1:80`) and the RFC 5952 forms for IPv6 in brackets (`[::1]:80`, `[fe80::1%3]:80`); it
   rejects shorthand (`1.2.3`), octal and hexadecimal octets, a port above 65535 and a missing port, with `NetError.InvalidInput`. There is no default address:
   `any_v4(port)`, `any_v6(port)`, `loopback_v4(port)`, `loopback_v6(port)` and `v4(a, b, c, d, port)` are the constructors. `is_loopback` unwraps an IPv4-mapped IPv6 address.

<a id="P51.2.25.u2"></a>

2. **Errors.** `NetError` is a closed enum: `InvalidInput`, `InvalidState`, `AddressInUse`, `AddressNotAvailable`, `ConnectionRefused`, `ConnectionReset`,
   `ConnectionAborted`, `NotConnected`, `TimedOut`, `Cancelled`, `HostUnreachable`, `NetworkUnreachable`, `PermissionDenied`, `MessageTooLarge`, `Unsupported`, `Other(i32)`.
   `TimedOut` and `Cancelled` are distinct arms; a would-block or interrupted condition never surfaces.

<a id="P51.2.25.u3"></a>

3. **Authority.** `ProcessContext.net` is a `NetAuthority`. `connect(self, addr)` has the forms
   `connect_until(addr, deadline: Deadline)` and `connect_cancellable(addr, token: CancelToken, deadline: Deadline)`, as `Command.output` has.
   The deadline is converted to the remaining milliseconds on every call. `listen(self, addr, backlog)` and
   `listen_with_options` (§2.26 item 1) perform synchronous listener setup; neither waits for an incoming connection
   nor offers deadline/token forms. Waiting for a connection is `TcpListener.accept`, with the forms in item 4.

<a id="P51.2.25.u4"></a>

4. **Streams.** `TcpListener` has `accept`, `accept_until`, `accept_cancellable` and `local_addr`. `TcpStream` has `read_until`, `read_cancellable`, `write_until`, `write_cancellable`,
   `shutdown_write` (idempotent), `local_addr`, `peer_addr` and `close(move self): Result<void, NetError>`; it implements `core.io.Reader<NetError>`, `Writer<NetError>` and
   `Flush<NetError>` over the plain forms, and closes on drop. `read` returns `0` only at the end of the stream. A listener sets the platform's address-reuse behavior itself
   (`SO_EXCLUSIVEADDRUSE` on Windows, `SO_REUSEADDR` elsewhere) and offers no option for it.

<a id="P51.2.25.u5"></a>

5. **Timeout and cancellation.** A call ends with `TimedOut` or `Cancelled` within its deadline or at once when the token is set (a signaled token wakes the wait in under 2 ms at
   the 99th percentile on the tested hosts; a polled token within 20 ms). After it, a `read` or `accept` that consumed no bytes leaves the socket usable; a `write` returns the bytes
   already accepted (`Ok(n)` with `n` smaller than the length) and the socket stays usable; a `connect` leaves no socket. One `send` is capped at 64 KiB, so a short write is observable
   on every target. The call is bracketed against the collector like every blocking provider call.

<a id="P51.2.25.u6"></a>

6. **Not in this rule.** UDP, socket options, `split`, name resolution, the allow-list of an authority and TLS (design N3 to N5 and later); a socket shared by two threads at once.

Tests: `crates/runtime-c/tests/net.rs` (the bridge conformance suite on loopback), `crates/driver/tests/net.rs` (a TypedNative program through `std.net`) and the Linux run of both through
`scripts/linux-probe.ps1`. Negative control: with the 64 KiB cap removed the write-timeout case returns the whole buffer on Windows.

<a id="P51.2.25.unix"></a>
**Unix-domain streams.** `NetAuthority.listen_unix(path, backlog)` binds a pathname socket and returns a `UnixListener`.
`connect_unix`, `connect_unix_until` and `connect_unix_cancellable` connect to the supplied pathname and return a `UnixStream`.
Listener `accept` has the same deadline and cancellation forms. Connect and accept also have cold asynchronous forms,
and streams implement `AsyncTransport<NetError>`. A `UnixStream` implements `Transport<NetError>`, including
byte-oriented I/O, half-close and consuming close. Both resource types close their socket on drop. The OS file persists after
listener close, and the caller removes it through its filesystem authority. Listen does not replace an existing path.

Pathnames are absolute local host paths, nonempty, NUL-free, and at most 107 bytes before the terminator. Linux uses the raw
pathname bytes. Windows accepts UTF-8 drive-absolute paths on a provider supporting AF_UNIX. These operations require
unrestricted network authority and normal OS filesystem access. Restricted IP authorities return `PermissionDenied`.
The OS resolves path components and applies filesystem permissions.

<a id="P51.2.25.pass"></a>
**Passing connected sockets.** A `UnixStream` can `send_stream(move stream: PassedStream)` and `receive_stream()`,
including `_until` and `_cancellable` forms. `PassedStream` has `Unix(UnixStream)` and `Tcp(TcpStream)` variants.
Sending consumes the supplied stream on either result. After successful send, the receiver owns a kernel reference
and the local sender closes its original. Receipt checks that exactly one close-on-exec descriptor names a connected
Unix or TCP byte stream. Invalid messages fail with `InvalidInput` and release any received descriptors.
The one-byte transfer record is consumed by `receive_stream`; applications must agree which records carry a stream.
The record carries the library write-half state. The kernel socket determines its type.
Holding the Unix channel permits delegation through that channel. Received sockets are owned by the caller.
The Linux implementation uses SCM_RIGHTS. Other platforms return `Unsupported`.

### 2.26 Network N3: datagrams and closed socket options (rev 40)

Source: `docs/design/net-provider-design.md`, NET-D6/D8/D11 and N3. The library types below are in `std.net`; no raw socket/OS type crosses the C boundary.

<a id="P51.2.26.u1"></a>
1. `SocketBindOptions` is a Copyable value with `v6_only: bool`; `new()` means false, explicitly selecting dual stack on IPv6. True on an IPv4
   address is `InvalidInput`. `NetAuthority.listen_with_options(addr, backlog, options)` retains the TCP listener contract;
   `listen(addr, backlog)` uses the defaults. `udp_bind(addr)` and `udp_bind_with_options(addr, options)` return `Result<UdpSocket, NetError>`.
   Both apply v6-only before bind. TCP retains implicit platform-correct reuse; UDP binds exclusively (SO_EXCLUSIVEADDRUSE on Windows,
   no SO_REUSEADDR on POSIX). Reuse-address policy remains implicit.
   `listen_reuse_port(addr, backlog, options)` and `udp_bind_reuse_port(addr, options)` explicitly request port sharing.
   On Linux the provider applies `SO_REUSEPORT` before bind. Each socket in the sharing group must opt in and the
   kernel enforces the same effective user ID. The requested local endpoint requires the ordinary listen or UDP bind
   authority, including the usual dual-stack checks. Other providers return `Unsupported`.

<a id="P51.2.26.u2"></a>
2. `UdpSocket` owns one native handle, closes on drop and has explicit consuming `close`, plus `local_addr`. `send_to(data, addr)` returns
   `Result<usize, NetError>`; `recv_from(write buffer)` returns `Result<UdpReceive, NetError>`, where `UdpReceive` has `len: usize` and `from: SocketAddr`.
   Each send/receive has `_until(..., Deadline)` and `_cancellable(..., read token, Deadline)` forms. One operation represents exactly one datagram,
   including an empty datagram: receive length zero is a message, not EOF. Sending must not split or silently shorten a datagram. A short native send
   is an error (`MessageTooLarge`); receiving a truncated message consumes it and returns `MessageTooLarge`, never success with a silently truncated prefix.
   A zero-capacity receive can therefore receive an empty message, but rejects a nonempty one as truncated. Buffers may contain the received prefix on error.

<a id="P51.2.26.u3"></a>
3. UDP waits observe deadline/token and keep the socket usable after timeout/cancellation; an already stopped call must not consume/send a queued message.
   On Windows, disable `SIO_UDP_CONNRESET` so ICMP port-unreachable does not become a spurious receive error. Datagram family mismatch is `InvalidInput`;
   IPv4-mapped IPv6 addressing follows the explicitly selected IPv6 dual-stack socket, not a hidden wildcard fallback.
   `TcpStream.set_nodelay(bool)` and `set_keepalive(bool)` return `Result<void, NetError>`; keepalive uses provider defaults until explicitly tuned as described in item 7.
   `TcpStream.nodelay()` and `keepalive()` return the effective provider flags as `Result<bool, NetError>`.
   Option/setup errors propagate through the existing closed `NetError` mapping. UDP does not implement byte-stream `Reader`/`Writer`.

<a id="P51.2.26.u4"></a>
4. On `TcpStream` and `UdpSocket`, `set_send_buffer_size(i32)` and `set_receive_buffer_size(i32)` request strictly positive buffer
   sizes in bytes. Nonpositive values return `InvalidInput`. `send_buffer_size()` and `receive_buffer_size()` return the effective
   size reported by the OS, which may differ from the request. `UdpSocket.set_broadcast(bool)` and `broadcast()` control and
   query the provider`s broadcast flag. Sending still requires the socket`s existing destination authority.

<a id="P51.2.26.u5"></a>
5. `UdpSocket.join_multicast(group, interface)` and `leave_multicast(group, interface)` change membership for a multicast address
   in the socket`s family, with the group`s port equal to the socket`s local port. `MulticastInterface.V4` identifies an
   interface by its IPv4 address and `V6` by its interface index. Zero selects the provider default. A nonzero IPv6 group
   scope must match the supplied index. Joining requires `NetOperation.UdpJoinMulticast` in each restricted ancestor for
   the group, local port and IPv6 interface scope. Leaving releases the membership. Dropping the socket releases its memberships.
   `set_multicast_interface(interface)`, `set_multicast_loop(bool)` and `set_multicast_hops(u8)` configure multicast in the socket family. The loopback setting follows the provider: [Winsock applies it on receipt and POSIX applies it on send](https://learn.microsoft.com/en-us/windows/win32/winsock/ip-multicast-2). Sending to a group still requires `UdpSend`. Multicast does not imply shared-port binding.
   `multicast_interface()` reports `MulticastInterfaceSelection.Default` when the provider selects the interface, or
   `V4Address(a,b,c,d)` / `InterfaceIndex(u32)` for a configured interface. `multicast_loop()` and `multicast_hops()`
   read the provider's effective flag and multicast TTL or hop limit.
   `join_multicast_source(group, source, interface)` joins only the given unicast source address at the selected group
   and interface. `leave_multicast_source` removes that source membership. Source and group use the socket's IP family.
   A source has port zero. A nonzero IPv6 source scope must match the interface. The join requires the same
   `UdpJoinMulticast` authority as a group join. The provider owns and applies source filtering. Unsupported providers
   return `Unsupported`.

<a id="P51.2.26.u6"></a>
6. `TcpStream` and `UdpSocket` support `set_unicast_hops(IpFamily, u8)` and `unicast_hops(IpFamily)` for the IPv4 TTL and IPv6
   hop limit. The setter accepts 1 through 255. `set_traffic_class(IpFamily, u8)` and `traffic_class(IpFamily)` control the
   native traffic-class field where the provider exposes it. The getters return the effective provider setting. Traffic class
   returns `Unsupported` on Windows, where portable IP TOS/traffic-class control requires a separate QoS integration.
   An explicit family lets dual-stack callers select which protocol to configure.

<a id="P51.2.26.u7"></a>
7. TCP keepalive has separate getters and setters for `keepalive_idle_seconds`, `keepalive_interval_seconds` and
   `keepalive_probe_count`. Setters accept positive `i32` values, subject to provider bounds. Each changes one parameter.
   The enable flag remains controlled by `set_keepalive(bool)`. Missing provider options return `Unsupported`.

<a id="P51.2.26.u8"></a>
8. `NetAuthority.open_raw(local, protocol)` opens a `RawSocket` for a single IPv4 or IPv6 IP protocol from 1 through 254.
   It needs unrestricted network authority and OS permission to open a raw socket. The local and destination addresses
   have port zero. `send_to` sends one protocol payload with an IP header supplied by the provider. `recv_from`
   returns a `RawReceive` with the sender and the count of provider-delivered bytes. IPv4 receives include the IP header
   and IPv6 receives expose the bytes delivered by the provider`s IPv6 raw socket.
   Synchronous and asynchronous waits offer deadline and cancellation forms. Truncation reports `MessageTooLarge`.
   The OS can restrict individual protocols or sends. The socket closes on drop and also supports consuming `close`.

<a id="P51.2.26.u9"></a>
9. `NetAuthority.udp_connect(local, remote)` binds with the default UDP options and associates a new socket with
   a fixed unicast peer. The address families must match and the remote port must be nonzero. The authority must allow
   `UdpBind` for the local endpoint and `UdpSend` for the remote endpoint. Association sets the provider's UDP peer
   without a handshake. The returned `ConnectedUdpSocket` exposes `local_addr`, `peer_addr`, consuming `close`,
   and single-datagram `send` and `recv` with synchronous and asynchronous deadline and cancellation variants.
   The receive result is a byte count. The provider rejects other senders, and successful receives verify the source
   to exclude datagrams already queued between bind and association. Zero-length datagrams and truncation use item 2's rules.

<a id="P51.2.26.u10"></a>
10. `UdpSocket.enable_packet_info()` enables destination and ingress interface metadata on the bound socket.
    `recv_packet` returns `UdpPacketInfo` with `len`, `from`, the original destination IP and local UDP port in
    `destination`, and the OS interface index in `interface_index`. The destination scope is zero and the
    interface index is separate. IPv4 delivered to a dual-stack socket reports an IPv4 destination and retains the
    ordinary IPv4-mapped source representation. Receive has synchronous and asynchronous deadline and cancellation
    variants. It requires enablement and returns `InvalidState` if the provider did not supply the metadata.
    Ordinary receive, empty datagrams and payload truncation follow items 2 and 3.

<a id="P51.2.26.u11"></a>
11. On Linux, `TcpStream` exposes `set_user_timeout_millis(i32)` and `user_timeout_millis()` for `TCP_USER_TIMEOUT`.
    The value is nonnegative, and zero restores the provider default. This bounds how long the connection tolerates
    unacknowledged data or data blocked by a zero receive window. Per-operation deadlines still apply independently.
    `set_cork(bool)` and `cork()` expose `TCP_CORK` for batching outgoing data. `set_quick_ack(bool)` and `quick_ack()`
    expose `TCP_QUICKACK` and query the effective setting at the time of the call. TCP can change that setting as the
    connection progresses. Providers without these options return `Unsupported`.

<a id="P51.2.26.u12"></a>
12. `NetAuthority.listen_fast_open(addr, backlog, options)` opts a TCP listener into `TCP_FASTOPEN` on
    Linux and Windows. The positive backlog also sets the requested Fast Open queue length on Linux.
    Winsock takes an enable flag and manages the Fast Open queue. The listener requires the ordinary
    `Listen` capability. `connect_fast_open(addr, initial)` and its synchronous and asynchronous deadline and
    cancellation variants require `Connect`, require nonempty initial data and return `FastOpenConnection`.
    The result owns an established `stream` and reports `initial_sent`, the prefix the provider accepted.
    The caller sends any remainder over the stream. Linux may fall back to ordinary TCP and report zero
    accepted bytes, for example when it lacks a Fast Open cookie. On Windows, `ConnectEx` reports the bytes it
    sent, which can include bytes sent after connection establishment. Neither provider reports how many of the
    accepted bytes were carried in the SYN. The bridge submits at most 64 KiB of initial bytes. Cancellation or
    timeout closes the pending socket after any overlapped operation has settled. An initial prefix may already
    have reached the peer on error. Applications must account for replay of early data under RFC 7413.
    Providers without the option return `Unsupported`.

Tests: loopback IPv4/IPv6, endpoint/port records, zero-length datagrams, truncation, zero-capacity receive, timeout/cancellation with reusable sockets,
explicit dual-stack/v6-only behavior, Windows reset suppression, option failures and exact resource release. Only loopback/localhost in tests.

### 2.27 Network N4: split ownership and graceful close (rev 40)

Source: network design §3.7. The currently exclusive `TcpStream` does not become shareable.

<a id="P51.2.27.u1"></a>
1. `split(move self): Result<TcpSplit, NetError>` consumes a connected stream and returns a trusted owning carrier.
   `take_reader(write self): Result<TcpReadHalf, NetError>` and `take_writer(write self): Result<TcpWriteHalf, NetError>` each transfer their
   direction once; a repeated extraction returns `InvalidState`. Carrier drop releases only untaken directions. No experimental partial moves
   or owning tuple destructuring is required. Internal raw-handle/availability fields are trusted, not application-fabricated ownership.
   Success transfers the single native connection into shared lifetime state with exactly two owners; failure drops/closes the consumed original stream.
   Each half is movable between threads but is not concurrently shareable for same-direction calls. It has explicit consuming `close` and drop;
   the read half implements `Reader<NetError>` and read deadline/token forms, the write half `Writer<NetError>`/`Flush<NetError>` and write deadline/token forms.
   Neither half clones the socket or starts a helper thread. Each operation borrows its owning half, so teardown cannot race that half's active call.

<a id="P51.2.27.u2"></a>
2. Read and write halves can operate simultaneously with independent deadlines/tokens. Windows uses one persistent socket event mask, coordinated
   enumeration under a short connection mutex and direction-specific wake events; neither direction may replace the other's mask or erase its readiness.
   No mutex is held while waiting. Linux polls each direction independently on the shared descriptor and its token. Cancellation of one direction does
   not close/cancel the other; writes preserve accepted byte counts. Last-owner teardown closes native resources once, after all borrowers finish.
   Closing/dropping the writer sends one idempotent write shutdown (FIN), leaving the reader able to drain. Releasing the reader does not stop the writer.
   Explicit half-close reports its shutdown error and, if last owner, the final close error; drop ignores errors.

<a id="P51.2.27.u3"></a>
3. `TcpStream.close_gracefully(move self, deadline)` and `close_gracefully_cancellable(move self, read token, deadline)` perform write shutdown,
   drain reads to EOF with one shared monotonic budget/token, then close the stream on success or error. They return `Result<void, NetError>`.
   Timeout/cancellation does not leave a socket behind; an I/O error takes precedence over an error from final close. This does not guarantee delivery
   beyond the OS/TCP contract. Adapter conformance includes `read_to_end`, `BufReader` and `copy_to`; no implicit graceful waiting is added to drop.

Tests: simultaneous bidirectional pressure, independent cancellation, forced dispatch/wait-arm interleavings, FIN/read/write coexistence,
half release in both orders, one final close, setup failure rollback and bounded graceful close. Do not test a freed handle by violating safe borrowing.

### 2.28 Network N5: bounded system name resolution (rev 40)

Source: network design §3.8. This is system name resolution, not a new DNS protocol, DNS cache or allow-list authority.

<a id="P51.2.28.u1"></a>
1. `NetAuthority.resolve(name: string, port: u16)` returns `Result<Array<SocketAddr>, NetError>`; `_until(name, port, Deadline)` and
   `_cancellable(name, port, read token, Deadline)` have the same result. Names contain 1..=1024 UTF-8 bytes, no NUL, ASCII controls, space or DEL;
   invalid UTF-8 is also `InvalidInput` at the bridge. The system naming policy handles other characters (Windows `GetAddrInfoW`, POSIX `getaddrinfo`).
   Resolution returns all native IPv4/IPv6 stream endpoints in system order (duplicates may remain), with the requested numeric port and IPv6 scope.
   Unsupported families are skipped; no usable endpoint is `AddressNotAvailable`. There is no silent result truncation.

<a id="P51.2.28.u2"></a>
2. A separate process-wide resolver pool has at most **4 workers and 16 queued jobs**. Admission waits under the original deadline/token without
   allocating overflow jobs or spawning replacement workers. Queue and execution time share that budget. Queued cancellation removes/frees the job;
   active cancellation returns promptly but keeps its worker occupied until the OS lookup actually returns. Native request/result storage outlives
   abandoned callers and never points into caller stack or GC-managed output memory. Late results are freed exactly once; caller/worker publication
   and cleanup are synchronized. Pool initialization rolls back partial resource creation and does not publish incomplete state.
   A plain no-deadline call may wait indefinitely under complete resolver stall; bounded callers still return on deadline/token.

<a id="P51.2.28.u3"></a>
3. Error mapping: bad input/flags/service/socket type -> `InvalidInput`; no name/no usable result -> `AddressNotAvailable`; unsupported family ->
   `Unsupported`; allocation failure -> `Other(ENOMEM)`; `EAI_SYSTEM` uses the native socket/errno mapping. Temporary/other resolver failures use
   `Other(native resolver code)` with the code captured on the calling thread. Admission saturation is backpressure, not a new error arm or `WouldBlock`.
   At process exit, stop admission and discard queued jobs; do not join indefinitely or free storage beneath active workers. Active workers retain
   native state until completion/process exit. Provider unloading, a resolver-specific public error type and destination attenuation are deferred.

<a id="P51.2.28.happy"></a>
**TCP candidate racing.** `connect_happy`, `connect_happy_until` and `connect_happy_cancellable` accept a slice of one to 32
numeric endpoints. Endpoints must be canonical with nonzero ports. Each endpoint is checked against the connect authority before
an attempt starts. Denied candidates are skipped and an entirely denied list returns `PermissionDenied`. The first permitted address
sets the initially preferred family. The dialer alternates families while preserving order within each family, starts the next
attempt after 250 ms, and advances immediately if all pending attempts have failed. The first observed successful connection wins.
Other attempts are closed before return. A cancellation or absolute deadline applies across all attempts. If every attempt fails,
return the last observed socket error. The `connect_host_happy` family first resolves the name through the system resolver,
under the same authority and deadline, and then races the returned candidates. This API uses a complete resolution result.

The `connect_happy_async` and `connect_host_happy_async` families offer the same plain, deadline and cancellable forms as cold Tasks.
Polling starts the race, and the executor waits on the pending sockets and the next launch time. Dropping a started Task abandons
its pending attempts and releases their sockets. A winning socket stays owned by the Task until the result is taken.

Tests: fake resolver blocks 4 workers, fills 16 queue slots, rejects overflow by timeout without a fifth worker/extra job; queued/active cancellation,
capacity reuse, late-result cleanup and publication races; real localhost results and numeric ports/families on Windows/Linux. No external DNS dependency.

### 2.29 Blocking Transport (rev 45)

Source: approved `net-transport-authority-design.md`, NTA-D1–D4.

<a id="P51.2.29.u1"></a>
1. `std.net.Transport<E>` extends `core.io.Reader<E>`, `Writer<E>`, `Flush<E>`.
   It requires `read_cancellable(write self, write Slice<u8>, read CancelToken, Deadline): Result<usize,E>`,
   `write_cancellable(write self, read Slice<u8>, read CancelToken, Deadline): Result<usize,E>`,
   `flush_cancellable(write self, read CancelToken, Deadline): Result<void,E>`,
   `shutdown_write_cancellable(write self, read CancelToken, Deadline): Result<void,E>` and
   `close(move self): Result<void,E>`. Whole receivers, nominal conformance, generic dispatch;
   `TcpStream` implements `Transport<NetError>`. UDP and split halves do not.

<a id="P51.2.29.u2"></a>
2. One absolute budget covers all retries. A pending call checks cancellation before an already
   expired deadline. Empty transfer/no-work flush/idempotent successful shutdown bypass budget
   waits only after terminal-state checks. Nonempty reads return zero only at orderly EOF;
   nonempty writes make positive progress or return an error. TCP writes after successful
   write shutdown return InvalidState, including empty writes. Read remains available.
   TCP no-buffer flush is immediate. First budgeted shutdown checks token/deadline before
   its existing native shutdown; successful repeats return Ok without another wait.

<a id="P51.2.29.u3"></a>
3. Consuming close releases on success or error; drop performs no protocol wait. Protocol write
   shutdown is explicit. Generic Transport does not promise recovery after a failed operation:
   TCP retains §2.25; TLS follows the separate state/error specification in §2.32, not a new NetError arm.

<a id="P51.2.29.u4"></a>
4. `Transport.input_idle(read self): bool` and
   `AsyncTransport.input_idle_async_transport(read self: Self): bool` let a
   protocol check for already available input at a message boundary. Both
   complete immediately, consume no bytes, and default to false for providers
   that cannot establish the condition. `TcpStream` returns true only for a
   nonblocking peek that reports would-block. TLS additionally requires an
   established stream with no terminal or buffered record state. Any queued
   ciphertext can conservatively prevent reuse. A true result is a snapshot
   and can become stale before the next operation.

### 2.30 Attenuated network authority (rev 45)

Source: approved `net-transport-authority-design.md`, NTA-D5–D10.

<a id="P51.2.30.u1"></a>
1. `NetAuthority.restrict(read self, read NetRestrictions): Result<NetAuthority,NetError>` creates
   an independent owned immutable restriction snapshot, intersected with all ancestor policies.
   It cannot broaden or mutate the parent. Root `ProcessContext.net` remains unrestricted.
   `clone(read self): Result<NetAuthority,NetError>` preserves exactly the same rights and reports
   native reference-capacity failure; safe code cannot mint or mutate authority.
   No retroactive revocation. Empty restrictions deny every operation.

<a id="P51.2.30.u2"></a>
2. `NetOperation` has Connect, Listen, UdpBind, UdpSend and UdpJoinMulticast. `NetRestrictions.new()` denies all;
   `allow(write self, operation, addr: SocketAddr, first: u16, last: u16): Result<void,NetError>`
   adds an exact numeric IP/scope and inclusive port range (addr.port is ignored).
   `allow_resolve(write self)` independently grants DNS. Within a layer, matching rules are a
   union; layers intersect. Invalid ranges, malformed address storage, port-zero ranges and
   wildcard destinations for Connect/UdpSend are InvalidInput. Rules are copied, never borrowed.

<a id="P51.2.30.u3"></a>
3. Validate every numeric address before matching: V4 has zero unused bytes/scope; V6 scope is
   exact. IPv4-mapped V6 with zero scope compares as V4, while OS I/O uses the validated original.
   No other prefix is implicitly IPv4. Connect variants check their final numeric endpoint before
   native creation, irrespective of DNS/name/cache origin. Listen/options and UDP bind/options
   check local endpoints first. Denied calls return PermissionDenied without creating a socket.
   Resolve permission authorizes lookup, never use of the returned endpoints.

<a id="P51.2.30.u4"></a>
4. A local wildcard rule covers concrete local addresses in its family (V6 wildcard scope zero),
   but a concrete rule cannot authorize wildcard bind. Dual-stack IPv6 wildcard requires both
   IPv6 and IPv4 wildcard grants at that port in every layer. Restricted binds with port zero
   are denied; root ephemeral binds remain valid. A listener grants accepting/replying to any peer
   on the authorized local endpoint; this is not a remote-peer filter.

<a id="P51.2.30.u5"></a>
5. UDP sockets retain an owned snapshot of the effective policy for sends and multicast joins. Every send variant
   checks the final numeric destination before native send, even after parent/rule storage is
   destroyed. Bind/receive never implies a send or reply grant. Existing connected TCP streams
   retain their granted rights. GC/no-GC cleanup releases all snapshots exactly once.

### 2.31 Entry kinds, permissions and symbolic links (rev 46)

Source: `docs/design/os-fs-process-completion-design.md` revision 2, increment F1 (FSX-D1, D3, D4, D6; owner approvals 2026-11-29). Implemented and verified on Windows and Linux (the symbolic-link creation success path is verified on Linux only; this repository's Windows host lacks the privilege).

<a id="P51.2.31.u1"></a>

1. **Entry kinds.** `EntryKind` gains `LinkEntry`: a symbolic link, or on Windows a junction (a mount point). Any other reparse point (a cloud placeholder, say) is `OtherEntry`. `Dir.read_dir_entries(read self): Result<Array<DirEntry>, OsError>` lists the directory as `read_dir` does, with `DirEntry { name: Path, kind: EntryKind }`, the kind taken from the listing itself and, where the listing does not carry it, from one no-follow status call; `read_dir` is unchanged. `Dir.metadata_no_follow(read self, path): Result<Metadata, OsError>` reports a link as `LinkEntry` and does not follow it; `metadata` is unchanged and still answers `EscapesRoot` for a link (item 5).

<a id="P51.2.31.u2"></a>

2. **Permissions.** `Permissions` is `{ read_only: bool, mode: u32? }`. `mode` holds the low twelve permission bits and is `some` only on POSIX targets. `Metadata` gains `mode: u32?` and `Metadata.permissions(read self): Permissions`, so a caller can read before it writes. `Dir.set_permissions(read self, path, read permissions)` and `File.set_permissions(read self, read permissions)` act on the verified handle and never on text. On POSIX a `mode` that is `some` is authoritative and `read_only` is the derived fact `(mode & 0o222) == 0`; a `Permissions` whose `read_only` disagrees with its `mode` is `InvalidOptions`. With `mode` `none`, POSIX clears the three write bits (`read_only` true) or, for false, restores only the owner write bit (`0o200`) relative to the current mode (a file at `0o444` becomes `0o644`-class, never group- or world-writable by this call). On Windows `mode` `some` is `Unsupported`, and `read_only` sets or clears `FILE_ATTRIBUTE_READONLY`; a directory accepts the attribute and it does not change what can be created inside it. A change needs the right to change the entry; its absence is `PermissionDenied`.

<a id="P51.2.31.u3"></a>

3. **How a mode is applied on Linux.** The runtime takes an `O_PATH|O_NOFOLLOW` handle first (a file already at mode 0 cannot be reopened, and `fchmod` on an `O_PATH` descriptor is `EBADF`), then calls `fchmodat2(AT_SYMLINK_NOFOLLOW)` when the kernel has it and otherwise `chmod` on `/proc/self/fd/N` of that handle. When neither exists the answer is `Unsupported`. Both fail closed with `EOPNOTSUPP` when the entry has become a symbolic link; that is reported as `EscapesRoot`. A mode is never applied to a path built from text. Setting permissions right after creating a file leaves the window of the creation mode (the process umask); a creation mode is not part of this section (design OPEN-FSX-Q2).

<a id="P51.2.31.u4"></a>

4. **Creating and reading links.** `LinkKind` is `FileLink`, `DirectoryLink` or `AutoLink` (the variants are module-level values, so the names avoid `File`). `Dir.symlink(read self, target: PathSlice, link: PathSlice, kind: LinkKind): Result<void, OsError>` creates a symbolic link named `link` (resolved like any path, so its parent is verified) whose stored text is `target`. The target text must be relative, must have no drive or root prefix, and must not climb above the directory that holds the link when its `..` components are counted lexically; otherwise `EscapesRoot`. `Dir.read_link(read self, path): Result<Path, OsError>` returns the stored text exactly (raw bytes on POSIX, WTF-8 on Windows): it is not resolved, normalized or checked against the root, except that the separator is `/` on every target. A path that names something that is not a link is `InvalidPath`. `remove_file` removes a link itself (it never follows it, so the target is untouched). On Windows creating a link needs the symbolic-link privilege or Developer Mode; without it the answer is `PermissionDenied`, not `Unsupported`. `AutoLink` on Windows opens the target without following links inside the root to choose the file or directory flavor and falls back to `File` when the target does not exist. Reading a junction on Windows returns its target with the `\??\` prefix removed.

<a id="P51.2.31.u5"></a>

5. **No operation follows a link.** Creating and reading links does not change the confinement rule of section 2.14: every portable operation that meets a link while resolving a path (including `open`, `metadata`, `read_dir_entries` on a path through it, `set_permissions` and `symlink` with a parent that is a link) answers `EscapesRoot`. Only `metadata_no_follow`, `read_link`, `remove_file` and `read_dir_entries` (which lists a link as an entry without opening it) name a link itself. Following links that stay inside the root remains deferred.

<a id="P51.2.31.u6"></a>

6. **`BrokenPipe`.** `OsError` gains `BrokenPipe` (`EPIPE`, `ERROR_BROKEN_PIPE`, `ERROR_NO_DATA` on a pipe whose reader is gone). No operation of this section produces it; it is declared here so a closed set changes once, and the pipe increment uses it. `OsError` has fourteen arms after this revision.

<a id="P51.2.31.u7"></a>

7. **The breaking additions.** `EntryKind.LinkEntry` and `OsError.BrokenPipe` are new arms of closed enums, so an exhaustive `match` over either stops compiling until the arm is added. The corpus is migrated in the same change: `tests/layers/fs_open_options.tn`, `tests/layers/os_error_arms.tn` and the driver tests `os_confinement.rs`, `os_dir.rs` (which also matches `EntryKind`), `os_fs.rs` and `os_process.rs`. No standard-library code matches either enum exhaustively. No further closed-set change is made by the increments that follow this one (errors that are not an `OsError` condition use per-operation enums).

Tests: runtime tests on temporary trees for the listing kinds, `metadata_no_follow`, `set_permissions` (POSIX mode, the disagreement case, Windows `read_only` both ways and `mode` `Unsupported`) and `read_link`; the confinement suite gains a case per operation (a link in the path, `..`, a component replaced by a link between two calls); a symlink-creating test skips with a printed reason where creation is denied (this repository's Windows host answers error 1314, so a junction stands in for the listing and `read_link` cases there); the POSIX fallback from `fchmodat2` to `/proc/self/fd/N` is run on Linux. Negative controls: with the confinement check removed from `set_permissions` the link-in-path case succeeds; with the Windows listing left on `FileIdBothDirectoryRestartInfo` a junction is reported as a directory.

### 2.32 TLS over Transport (rev 47)

<a id="P51.2.32.u1"></a>
The owning contract for `std.net.tls` is [TLS specification revision 8](net-tls-specification.md).
It defines blocking client/server TLS1.3 over §2.29 Transport, explicit certificates/trust roots,
explicit fixed or per-handshake verification time, SAN/SNI/ALPN, owned configuration and typed errors, bounded
handshake work and terminal state/shutdown/close. TLS mints or broadens no network authority.
The contract is adopted and implemented. Client/server TLS1.3 over Transport has Windows/Linux
and GC/no-GC acceptance, retaining application verification time. See
[the TLS integration record](../status/net-tls-implementation.md) for implementation evidence,
subsequent gate results and retained prior snapshots. Earlier native spikes remain feasibility evidence only.

### 2.33 Directory walk (rev 48)

Source: `docs/design/os-fs-process-completion-design.md` revision 2, increment F2 (FSX-D2; owner request 2026-11-30; the review of the same day settled the three points marked below). Implemented (`Dir.walk`, `Walker`, `Dir.try_clone`; runtime `tn_os_reopen`) and verified on Windows and Linux (WSL2): the end-to-end walk program, the reopen runtime test with concurrent listings, and the Linux negative control (a `dup` instead of the reopen gives 768 wrong listings in the concurrent test). Not covered by a test: the per-level open-handle bound is by construction (one handle per level), not counted.

<a id="P51.2.33.u1"></a>

1. **Surface.** `Dir.walk(read self, path: PathSlice, options: WalkOptions): Result<Walker, OsError>` opens the start directory `path` and returns a `Walker`. `path` is resolved like any path of section 2.14 (a link in it is `EscapesRoot`, a non-directory is `NotADirectory`), except that the single component `.` as the **whole** path names the directory `self` itself (item 6); every other operation keeps rejecting an empty or `.`-only path. `walk` performs only the open; **the first listing happens in the first `next`**, so a failure to list the start directory appears there, not in `walk`. `Walker.next(write self): WalkStep?` ends with `none`; a `WalkStep` is `Entry(WalkEntry)` or `Failed(WalkError)`. `WalkEntry { path: Path, kind: EntryKind, depth: usize }`: `path` is relative to the start directory with its components joined by `/` on every target, and `depth` is 1 for a direct child. `WalkError { path: Path, error: OsError }` names the directory (or the entry being opened) the error is about, **relative to the start directory by the same rule, and the empty path means the start directory itself** (the empty `Path` is a value of this field only; it is still not a valid argument anywhere). The `Walker` owns every handle it uses and its drop closes each once; the `Dir` it started from is not borrowed afterwards.

<a id="P51.2.33.u2"></a>

2. **Options.** `WalkOptions { max_depth: usize?, directories: bool, on_error: WalkErrors }`; `WalkErrors` is `Stop` or `Skip`. `max_depth` `none` is unlimited; `some(n)` yields entries of depth at most `n` and never opens a directory of depth `n` (`some(0)` performs no listing and yields nothing, `some(1)` lists the start directory only). `directories` `true` yields a directory entry before its contents (pre-order); `false` still descends but does not yield directories. Files, links and every other kind are always yielded. `WalkOptions.default()` is `none`, `true`, `Stop`.

<a id="P51.2.33.u3"></a>

3. **Order.** Depth-first, pre-order, and within one directory sorted by the entry name as bytes (WTF-8 on Windows, whose byte order is code-point order; raw bytes on POSIX). On a tree nobody changes, the sequence depends only on the tree and never on the file system's listing order. Each directory is listed once with `read_dir_entries` and the sorted list is held until the directory is finished, so memory is the sum of the sibling lists along the current path and at most one directory handle is open per depth level.

<a id="P51.2.33.u4"></a>

4. **Links are not followed; what authority means.** An entry of kind `LinkEntry` (a symbolic link, or on Windows a junction) or `OtherEntry` is yielded and **never descended**; only a `DirectoryEntry` is opened, with `open_dir` on the walker's own handle of its parent, one component at a time, so the walker never traverses a path that leaves the start directory lexically or through a link. A directory replaced by a link between its listing and its open is `EscapesRoot` for that entry (an error step, item 5), never a descent. **Confinement is by authority of the handles, not by current location** (review point 2): a directory the walker has already opened stays listable even if another process moves it elsewhere, and its entries are then yielded under their old relative path; the walker does not re-verify where an open handle now lives.

<a id="P51.2.33.u5"></a>

5. **Errors and a changing tree.** A failure to list or open a directory, including a name that vanished between the listing and the open (`NotFound`), is a `Failed(WalkError)` step carrying that directory's path. With `Stop` the failure is yielded once and every later `next` is `none`; with `Skip` the walk continues with the next sibling and the failed directory's contents are not visited; a failure of the **start** directory ends the walk under either policy (it has no sibling). The tree is **not** snapshotted: the kind of an entry is the one its listing reported and may be stale when the caller acts on it, entries may be yielded or skipped as the tree changes, and an object renamed during the walk may appear under two paths or none. The only uniqueness promise is per listing: one directory listing never yields the same name twice, and no (directory path, name) pair is yielded twice. It is **not** a promise about object identity (review point 2).

<a id="P51.2.33.u6"></a>

6. **Pruning, the start directory and independent enumeration.** `Walker.skip_directory(write self): bool` skips the contents of the directory most recently yielded by `next`; it returns false and does nothing when the last step was not a yielded `DirectoryEntry`, which includes every walk with `directories` `false`. Walking the directory a `Dir` itself names needs a second handle to it, and that handle must have **its own enumeration state**, because a directory listing advances a position held by the open handle: a `dup`ed descriptor on POSIX and a `DuplicateHandle` handle on Windows share it, so two walkers (or a walker and a `read_dir_entries` call) over duplicated handles would interfere (review point 1). `Dir.try_clone(read self): Result<Dir, OsError>` is therefore a **reopen of the same directory object**, never a duplicate: POSIX `openat(fd, ".", O_RDONLY | O_DIRECTORY | O_CLOEXEC)` (a new open file description, close-on-exec set atomically by the same call, nothing inherited), Windows `NtCreateFile` with an empty name relative to the directory handle (`ReOpenFile` answers access denied for a directory handle), no inheritance. One new runtime function, `tn_os_reopen`. The result is the same directory object with an independent offset and an independent lifetime, so closing either `Dir` does not affect the other. **A walker lists only through handles it owns exclusively** (the start handle is its own reopen or open, every subdirectory handle is opened by it), never through a handle the caller still uses. The alternative to `try_clone` (accepting only subdirectory paths in `walk`) is withdrawn on the owner's recommendation of 2026-11-30.

<a id="P51.2.33.u7"></a>

7. **What does not change.** No closed enum gains an arm (`EntryKind` and `OsError` keep section 2.31's set). `read_dir`, `read_dir_entries` and the confinement rules of section 2.14 are unchanged. Under `--no-gc` the walker's state is released by its drop (it holds only `Dir` values and arrays).

Tests: a fixture tree with files, nested directories, an empty directory and a link: exact order including pre-order directories and a name that sorts differently by bytes than by case folding; `max_depth` 0, 1, 2 and `none` (0 lists nothing); `directories` false; `skip_directory` on a yielded directory, on a file and with `directories` false; a link (a junction on this Windows host, a symlink on Linux) yielded as `LinkEntry` and not descended, and a directory replaced by a link between listing and open (`EscapesRoot`); a removed or unreadable directory (`Stop` ends after one `Failed`, `Skip` continues with the siblings, a failing start directory ends under both); the error path of the start directory is the empty path and of a nested one is relative and `/`-joined; the first listing failure appears in `next`, not in `walk`; a 5000-entry directory and a 40-deep chain with at most one open handle per level (counted through the runtime); `walk` on a path through a link and on a file (`EscapesRoot`, `NotADirectory`); `root.walk(".", ...)`; **two walkers over the same `Dir`, each in its own thread, both yield the identical full sequence**, and a walker plus a concurrent `read_dir_entries` on the same `Dir` do not disturb each other (on POSIX the case that fails with `dup`); `try_clone`: same object, independent close, close-on-exec set (a spawned child does not inherit it). Negative controls: replace the reopen by `dup` and the two-walker test fails on POSIX; with the link check removed from the descent the junction fixture is entered; with the sort removed the order test fails; with `Skip` treated as `Stop` the sibling test fails.

### 2.34 Pipes (rev 49)

Source: `docs/design/os-fs-process-completion-design.md` revision 2, increment F3 (FSX-D5; owner request 2026-11-30). The F3 spike ran on Windows before these rules were written (item 7); the design's first sketch (named pipes with overlapped I/O) did not survive it. Implemented (`tn_os_pipe_*`, `ProcessAuthority.pipe`, `PipePair`, `PipeReader`, `PipeWriter`, `PipeError`, `Command.spawn_piped`) and verified on Windows and Linux (WSL2): the runtime test `os_pipe` (data, end of stream, broken pipe, deadlines, polled and signaled tokens, data winning over token and deadline, a full-pipe timed write, a megabyte between two threads) and the end-to-end program (`crates/driver/tests/os_pipe.rs`: a pair, timed forms, a child reading and a child writing a program-made pipe, `a | b`, a failing spawn closing its ends). Not covered: a clean negative control for the parent's closed end (with the close disabled the program hangs, because the children never see the end of the stream); the Linux latency figures were not measured.

<a id="P51.2.34.u1"></a>

1. **Surface.** `ProcessAuthority.pipe(read self): Result<PipePair, OsError>` creates an unnamed one-way pipe. A pair is a carrier, as `TcpSplit` is, because the tuple form needs the consuming tuple unpack: `PipePair.take_reader(write self): Result<PipeReader, PipeError>` and `take_writer` return each end once; a second take is `PipeError.InvalidState`. Dropping a pair closes the ends not taken. `PipeReader` is a `Reader<OsError>`, `PipeWriter` a `Writer<OsError>` and `Flush<OsError>` (a pipe has no user-space buffer, so `flush` is `Ok`); each owns its end (`Drop`) and has `close(move self): Result<void, OsError>`. Both ends are created non-inheritable; a child receives its own duplicate (item 4).

<a id="P51.2.34.u2"></a>

2. **Stream semantics.** `read_bytes` returns at least one byte, or `0` for a non-empty buffer **only after every write end is gone** (the `PipeWriter` and any duplicate a child still holds); a zero-length buffer returns `0`. `write_bytes` returns the bytes taken, at least one for non-empty data; writing when every read end is gone is `OsError.BrokenPipe` and never a process-fatal signal (POSIX: `SIGPIPE` is ignored from the first pipe or spawn; Windows: `ERROR_NO_DATA`/`ERROR_BROKEN_PIPE`). The plain forms block without a limit. One owner uses an end at a time: every operation takes `write self`.

<a id="P51.2.34.u3"></a>

3. **Deadline and token forms.** `PipeReader.read_until(write self, write buffer, deadline)` and `read_cancellable(write self, write buffer, read token, deadline)`, `PipeWriter.write_until` and `write_cancellable`, return `Result<usize, PipeError>` with `PipeError { Os(OsError), TimedOut, Cancelled, InvalidState }`. Order of decision, evaluated first on entry and again each time the wait wakes: data (or end of stream, or a broken pipe) wins over an expired deadline and over a set token; then a set token is `Cancelled`; then an expired deadline is `TimedOut`. A deadline already passed still performs that one check. A timed write returns as soon as **any** bytes fit (the count may be less than the data), and `TimedOut` only when none fit by the deadline. A set token is observed at once when it was made `signaled()` and within 20 ms when it is polled, as for `wait_cancellable` (section 2.23).

<a id="P51.2.34.u4"></a>

4. **Handing an end to a child.** `Command.spawn_piped(read self, read authority, move stdin: PipeReader?, move stdout: PipeWriter?, move stderr: PipeWriter?): Result<ChildProcess, OsError>`. A `some` end replaces what the command configured for that stream (including `stdin_file`); `none` keeps it. The child gets its own duplicate; **the parent's end is closed when the call returns, on success and on failure**, which is what lets the reading side see the end of the stream when the child exits. `Command` itself is unchanged and `spawn`, `run` and `output` keep their signatures. `run_piped` is not part of this revision (recorded limit); `spawn_piped` plus `wait` covers it.

<a id="P51.2.34.u5"></a>

5. **Errors.** The runtime reports kinds of section 2.31 only; the two timed outcomes use two result codes outside the kind range. No closed enum changes: `OsError.BrokenPipe` already exists (rev 46) and `PipeError` is a new enum of this module.

<a id="P51.2.34.u6"></a>

6. **Mechanisms (normative for observable behavior, informative for the calls).** Windows: a synchronous anonymous pipe (`CreatePipe`, 64 KiB, non-inheritable). A timed read polls `PeekNamedPipe` and reads at most the bytes reported, then waits on a high-resolution timer (1 ms) together with the token event; a timed write reads the room left in the pipe (`NtQueryInformationFile`, `FilePipeLocalInformation`: the write quota still available and the pipe state) and writes at most that many bytes, which cannot block; a pipe whose reader has gone reports `FILE_PIPE_CLOSING_STATE`, and the write then returns the broken-pipe error at once. POSIX: `pipe` with `FD_CLOEXEC`; a timed read waits with `poll` on the end and the token descriptor, a timed write waits for `POLLOUT` and writes at most `PIPE_BUF` (4096) bytes, so the end never needs `O_NONBLOCK`, which a child inheriting it would share.

<a id="P51.2.34.u7"></a>

7. **What the spike measured (Windows 11, this repository's host).** An end created `FILE_FLAG_OVERLAPPED` cannot be reopened synchronously (`ReOpenFile` fails with `ERROR_PIPE_BUSY` on the client end and `ERROR_ACCESS_DENIED` on the server end), and a child must receive a synchronous handle, whereas a pair created before the program knows which end goes to a child cannot choose its flags. So no end is overlapped. The first sketch for a bounded write, `PIPE_NOWAIT` set around the call, also failed: once the pipe holds data `SetNamedPipeHandleState` refuses the change with `ERROR_PIPE_BUSY`, and the write then blocks in the wait mode. Cost of the chosen design: data is noticed by a timed read within about one millisecond (a high-resolution timer wait measured 1.05 ms; a plain 1 ms wait 15 ms), and a blocked timed call wakes about a thousand times a second. A plain (no deadline, no token) call does neither: it blocks in the system call.

<a id="P51.2.34.u8"></a>

8. **What does not change.** No closed enum gains an arm. `Stdio.Pipe`, `ChildProcess.stdin()`/`stdout()` and `output()` are unchanged. macOS is `Unsupported` as for the rest of the process library; the POSIX mechanism is verified on Linux only.

Tests: a pair passing bytes in both chunk shapes and ending when the writer closes; end of stream only after a duplicate is also gone; `BrokenPipe` and a process that survives it; a timed read that times out with the elapsed time bounded, one that returns data written by another thread while it waits, a token that cancels at once (signaled) and within 20 ms (polled), data winning over a set token and over an expired deadline; a timed write against a full pipe that times out, then succeeds after the reader drains; a pipe handed to a child as stdin (the child echoes what the parent wrote) and as stdout (the parent reads what the child wrote), the end of the stream arriving when the child exits, the same pipe connecting two children (`a | b`), and the parent's end closed after `spawn_piped` on success and on a failing spawn (no leaked handle: the end of the stream still arrives); the second `take` is `InvalidState`; no-GC release of the carrier and both ends.

### 2.35 Signals (rev 50)

Source: `docs/design/os-fs-process-completion-design.md` revision 2, increment F4 (FSX-D7; OPEN-FSX-Q3 decided 2026-11-29: a separate `ProcessContext` field). The F4 spike ran on Windows and Linux before these rules were written (item 8). Implemented (`tn_os_signal_*`, `tn_os_child_send_signal`, `SignalAuthority`, `SignalSet`, `SignalWatcher`, `SignalCancel`, `SignalError`, `Signal`, `ChildProcess.send_signal`) and verified on Windows and Linux (see the status file).

<a id="P51.2.35.u1"></a>

1. **Surface.** `ProcessContext` gains `signals: SignalAuthority`, a field-less `@trusted_access` handle like the other slices (the native-test harness literal of Phase 32/44 gains the field; no rule of those phases changes). `Signal { Interrupt, Terminate, Hangup }`. `SignalSet.of(Signal)`, `with(Signal)`, `take_over()` and `contains(Signal)` build a set of kinds. `SignalAuthority.watch(read self, read kinds: SignalSet): Result<SignalWatcher, OsError>`; an empty set is `InvalidOptions`. `SignalWatcher.wait(write self)`, `wait_until(write self, Deadline)` and `wait_cancellable(write self, read token: CancelToken, Deadline)` return `Result<Signal, SignalError>` with `SignalError { Os(OsError), TimedOut, Cancelled }`; `close(move self)` and `Drop` end the watcher. These types live in `std.process` beside `ChildProcess`.

<a id="P51.2.35.u2"></a>

2. **Delivery.** Every watcher of a kind sees every signal of that kind that arrives after `watch` returns. Kinds pending together are returned one per wait, lowest kind first; repeated signals of one kind before a wait may coalesce into one event (at least one is kept). A wait returns a pending signal before it reports an expired deadline or a set token. A handler never runs program code: it sets a pending bit per watcher and wakes it (POSIX: one byte on a non-blocking pipe; Windows: an event), which is async-signal-safe. At most 64 watchers and `cancel_on` registrations exist at once; one more is `OsError.Other`.

<a id="P51.2.35.u3"></a>

3. **Installation and the previous disposition.** The handler of a kind is installed when its first watcher appears and the previous disposition is restored when the last one goes, so after every watcher has closed the process reacts to the signal as before. POSIX: a disposition another party chose (a handler, or `SIG_IGN` as `nohup` leaves `SIGHUP`) is not replaced silently: `watch` answers `Unsupported` unless the set asked for `take_over()`, and the replaced disposition comes back on the last close. Windows: the runtime adds one console control handler while any watcher exists; Windows offers no way to read the handlers already installed, so `take_over` changes nothing there. The runtime handler answers only kinds that some watcher waits for and passes the others on to the next handler (the default ends the process).

<a id="P51.2.35.u4"></a>

4. **Kinds per target.** POSIX: `Interrupt` is `SIGINT`, `Terminate` is `SIGTERM`, `Hangup` is `SIGHUP`. Windows: `Interrupt` is `CTRL_C_EVENT`; `Terminate` is `CTRL_BREAK_EVENT`, `CTRL_CLOSE_EVENT`, `CTRL_LOGOFF_EVENT` and `CTRL_SHUTDOWN_EVENT`; a set naming `Hangup` is `Unsupported`. For the close, logoff and shutdown events Windows ends the process shortly after the handler returns, so a program has no guaranteed time to act on them. A console control event reaches only processes attached to the console or the process group it was sent to.

<a id="P51.2.35.u5"></a>

5. **`cancel_on`.** `SignalAuthority.cancel_on(read self, read kinds: SignalSet, read token: CancelToken): Result<SignalCancel, OsError>` sets `token` when a signal of `kinds` arrives, while the returned `SignalCancel` lives (`close(move self)`, `Drop`). The registration holds its own reference to the token. It follows items 2 and 3 (it counts as a watcher of its kinds).

<a id="P51.2.35.u6"></a>

6. **Sending.** `ChildProcess.send_signal(read self, read signal: Signal): Result<void, OsError>` does not consume the child. POSIX sends the signal to the child, or to its group under `ManagedGroup` (section 2.17 item 9). Windows answers `Unsupported`: a console control event needs the child in a process group of its own, which would change how every child receives Ctrl-C (the same decision as `request_stop`, section 2.20).

<a id="P51.2.35.u7"></a>

7. **Process-global state.** Signal dispositions are per process. Native tests in one binary run in separate processes (Phase 44 section 25), so a test may watch signals; two threads of one program that watch the same kind each see it (item 2).

<a id="P51.2.35.u8"></a>

8. **The spike (2026-12-01).** Windows: a process created with `CREATE_NEW_PROCESS_GROUP` and without a console receives `CTRL_BREAK_EVENT` from `GenerateConsoleCtrlEvent` sent by its parent and by itself (group id = its process id); console control handlers run newest first and a handler returning `TRUE` hides the older ones, which is why the runtime handler passes on unwatched kinds; no API reads the existing handlers. Linux: a `sigaction` handler writing to an array of non-blocking pipes delivers to every watcher, survives 70000 signals against a full pipe, reads a previous handler through `sigaction(sig, 0, &old)` and restores it.

### 2.36 Watching a directory (rev 51)

Source: `docs/design/os-fs-process-completion-design.md` revision 2, increment F5 (FSX-D8). The F5 spike ran on Windows and Linux before these rules were written (item 7). Implemented (`tn_os_watch_*`, `Dir.watch`, `WatchOptions`, `Watcher`, `WatchEvent`, `WatchError`) and verified on Windows and Linux (see the status file).

<a id="P51.2.36.u1"></a>

1. **Surface.** `Dir.watch(read self, read path: PathSlice, read options: WatchOptions): Result<Watcher, OsError>` watches the directory `path` names beneath this one; `WatchOptions { recursive: bool }`. `path` follows section 2.14 (a link anywhere in it is `EscapesRoot`; `..` cannot leave the root) and must name a directory below the `Dir`: the empty path, `.` alone and a last component of `..` are `InvalidPath`, because Windows can only open the watched directory again from its parent (item 7). `Watcher.next(write self)`, `next_until(write self, Deadline)` and `next_cancellable(write self, read token: CancelToken, Deadline)` return `Result<WatchEvent, WatchError>` with `WatchEvent { Created(Path), Removed(Path), Modified(Path), Renamed(Path, Path), Overflow }` and `WatchError { Os(OsError), TimedOut, Cancelled, InvalidState }`; `close(move self)` and `Drop` end the watcher. The `Watcher` owns a handle of its own, so the `Dir` it came from may be closed while it lives.

<a id="P51.2.36.u2"></a>

2. **Events are hints.** Paths are relative to the watched directory, `/`-separated, in the target's byte form (WTF-8 on Windows). Events may coalesce or repeat (a recursive watch can report an entry both from its own event and from the scan of a new directory, item 4); there is no ordering guarantee between directories; `Renamed` is paired when both halves arrive together and an unpaired half is `Removed` or `Created`; `Modified` covers content and size changes. `Overflow` means events were lost and the caller should rescan; two in a row are reported once.

<a id="P51.2.36.u3"></a>

3. **The end of the watched directory.** When the watched directory is removed (or, on Linux, moved away from its parent) the watcher reports `Overflow`, then every later call returns `InvalidState`. Events queued before that are still delivered first.

<a id="P51.2.36.u4"></a>

4. **Recursive watches.** Windows watches the subtree natively. Linux adds one watch per directory, opening each from its parent's verified descriptor with `O_NOFOLLOW` (a link is never entered); a directory created later is watched as soon as its creation is seen and then scanned, and every entry found is reported as `Created`, which closes the create-then-watch race. A directory renamed inside the tree rebuilds the watches below the root and reports `Overflow`. Linux keeps one open descriptor per watched directory, so a large tree counts against the process descriptor limit and the inotify watch limit; a directory that cannot be watched is reported as `Overflow`.

<a id="P51.2.36.u5"></a>

5. **Deadlines and tokens.** A wait returns a queued event before it reports an expired deadline or a set token. A signaled token ends a wait at once; a polled token is read in 20 ms slices.

<a id="P51.2.36.u6"></a>

6. **Targets.** Windows (`ReadDirectoryChangesW`) and Linux (`inotify`). Other targets, macOS included, answer `Unsupported`.

<a id="P51.2.36.u7"></a>

7. **The spike (2026-12-01).** Windows: `NtCreateFile` relative to the verified parent without `FILE_SYNCHRONOUS_IO_*` gives an asynchronous directory handle; `ReOpenFile` on a directory fails with `ERROR_ACCESS_DENIED` and an empty relative name with `STATUS_OBJECT_TYPE_MISMATCH`, so the parent is needed. A subtree watch does not report changes reached through a junction inside it. A completion of zero bytes is the overflow. After the directory is removed the next arm fails (`ERROR_ACCESS_DENIED`). Linux: `inotify_add_watch` on `/proc/self/fd/N` works without `IN_DONT_FOLLOW` (the magic link must be followed); a flood gives `IN_Q_OVERFLOW`; a change behind a symlink is not reported. While the watcher holds the directory open, removing it produces no event at all on the directory (the inode lives on), which is why the parent is watched for the directory's name.

### 2.37 Opening intent and the consolidated directory surface (rev 52)

Source: `docs/design/fs-api-ergonomics-design.md` revision 4 (owner decisions FE-Q2, FE-Q5, FE-Q8, FE-Q9; 2026-12-02). This section replaces parts of §2.14, §2.16, §2.31 and §2.36; where they disagree, it governs.

<a id="P51.2.37.u1"></a>

1. **`Mode`.** `Dir.open(read self, read path: PathSlice, read mode: Mode): Result<File, OsError>` replaces the `OpenOptions` form. `Mode` is the enum `Read`, `Write { writes: Writes, existing: Existing, absent: Absent }` and `Update { writes, existing, absent }` (read and write), with `Writes { AtCursor, AtEnd }` (`AtEnd` is append mode: every write goes to the end, a new file included), `Existing { Keep, Truncate, Fail }` (`Fail`: the file must not exist) and `Absent { Fail, Create }`. `Read` opens an existing file and never creates one. `existing: Fail` with `absent: Fail` can open nothing and is `InvalidOptions`; it is the only invalid value. `OpenOptions` and its `validate` are removed. `InvalidOptions` stays in `OsError` (`set_permissions` still produces it).
2. **Combinations removed.** The read-only opens that created a file (`read` with `create` or `create_new` and without `write`) have no `Mode` value (owner decision FE-Q8). Every other combination §2.14 accepted maps to exactly one value; the redundant `create` plus `create_new` spelling is `existing: Fail, absent: Create`.
3. **Shortcuts.** `open_read(path)` stays and is `open(path, Mode.Read)`. `create(path)` is removed; its policy is `Mode.Write { writes: .AtCursor, existing: .Truncate, absent: .Create }`.
4. **`remove`.** `Dir.remove(read self, read path: PathSlice, how: Removal): Result<void, OsError>` with `Removal { FileOnly, EmptyDirOnly }` replaces `remove_file` and `remove_dir`, with their results unchanged: removing a directory as `FileOnly` is `IsADirectory`, a file as `EmptyDirOnly` is `NotADirectory`, a non-empty directory is `DirectoryNotEmpty`. The kind is explicit (FE-Q9); it is not detected.
5. **`metadata`.** `Dir.metadata(path)` reports a final link as `LinkEntry` without following it (the former `metadata_no_follow`); `metadata_no_follow` is removed. A link in an intermediate component stays `EscapesRoot`.
6. **`read_dir`.** `Dir.read_dir(read self): Result<Array<DirEntry>, OsError>` returns name and kind (the former `read_dir_entries`, which is removed). The order stays unspecified; `walk` keeps its sorted order.
7. **Whole-file helpers.** `read_file` and `write_file` stay (FE-Q2); `read_to_string`, `write_string` and `ReadTextFileError` are removed. Text is decoded or encoded as a separate step (`StringSlice.from_utf8`, the `alloc.encoding` codecs).
8. **`watch`.** `Dir.watch` is a method of `Dir` itself; the `DirWatch` extension is removed. Its behaviour is §2.36's.
9. **Not in this revision.** A fallible `Watcher.close` (FE-6; landed in rev 54, §2.39), hiding `Walk`/`last_code`/`error_of` from public discovery (FE-7), `AsPath` (FE-1, blocked by FE-Q1; landed in rev 53, §2.38), a flat `FileError` (FE-Q3) and a batch codec facade (FE-Q7).

### 2.38 `AsPath` (rev 53)

Source: `docs/design/fs-api-ergonomics-design.md` revision 4, FE-1, after the FE-Q1 compiler fix; owner decisions of 2026-12-02. This section changes the parameter types §2.14, §2.16, §2.31, §2.33, §2.36 and §2.37 give; their behaviour is unchanged.

<a id="P51.2.38.u1"></a>

1. **The interface.** `std.path` exports `interface AsPath { function as_path(read self): read PathSlice; }`. The result borrows the receiver; nothing is copied or validated. It is implemented by `string` (its bytes as they are), `Path` (`as_slice()`) and `PathSlice` (itself), and by no other type in this revision.

<a id="P51.2.38.u2"></a>

2. **`std.fs` path parameters.** Every public path parameter of `std.fs` is a generic parameter bounded by `AsPath`: `FileSystemAuthority.open_root(host)` and the `Dir` methods `walk`, `open_dir`, `open`, `open_read`, `create_dir`, `remove`, `rename` (both paths, independently), `metadata`, `set_permissions`, `symlink` (both paths, independently), `read_link`, `read_file`, `write_file` and `watch`. The method takes the `PathSlice` its argument's `as_path` returns and behaves exactly as before; a call that passed a `PathSlice` is unchanged.

<a id="P51.2.38.u3"></a>

3. **A bound, not a value.** `AsPath` is used as a generic bound. A primitive (`string` included) does not convert to an interface value, so a parameter of type `AsPath` would not accept a literal; no such parameter is declared.

<a id="P51.2.38.u4"></a>

4. **Not in this revision.** `Path.join`, `Command.from_path`/`arg_path`/`cwd`, `std.env` and the other modules keep their `PathSlice` parameters. `text.String` and `StringSlice` are not implementers; a text value reaches a path through `Path.from_text`.

### 2.39 Close errors and the decisions on the remaining ergonomics questions (rev 54)

Source: `docs/design/fs-api-ergonomics-design.md` revision 4, FE-Q6, FE-6, FE-Q4, FE-Q3, FE-Q7 and FE-7; owner decisions of 2026-12-03. This section changes §2.16 item 3 and §2.36 item 1.

<a id="P51.2.39.u1"></a>

1. **`write_file` observes the close.** `Dir.write_file` opens, writes every byte and then closes the file in every case, and its result follows the write and the close:

   | Write | Close | Result |
   |---|---|---|
   | succeeded | succeeded | `Ok` |
   | succeeded | failed | `Err(WriteFileError.Write(WriteAllError.Source(e)))`, `e` the close error |
   | failed | succeeded | the write error |
   | failed | failed | the write error; the close still ran |

   An open failure is `WriteFileError.Open`, as before. A close error is reported in the `Write` arm, so the arms still separate "could not open" from "a later operation failed"; they do not separate the transfer from the close.

<a id="P51.2.39.u2"></a>

2. **`Watcher.close`.** `Watcher.close(move self): Result<void, OsError>` releases every resource of the watcher, also after a failure, and reports the first real failure of the teardown. Ending the pending read is part of the teardown, not an error: on Windows a cancelled or already finished request is expected. Dropping a `Watcher` releases the same resources and discards the error.

<a id="P51.2.39.u3"></a>

3. **A close consumes its handle.** `File.close`, `Dir.close` and `Watcher.close` give up the handle before the operating system is asked to close it, so a failed close is never retried and the drop of the consumed value does nothing. On POSIX, repeating `close` after a failure may close a descriptor already reused by another open; the library never does.

<a id="P51.2.39.u4"></a>

4. **A close is not a durability promise.** A successful close reports the errors the operating system delivers at close; it does not mean the data reached the storage device. Durability needs `File.sync_all` or `File.sync_data` (§2.41, rev 56) before the close, and `write_file` does not sync.

<a id="P51.2.39.u5"></a>

5. **Decisions recorded.** FE-Q4: the removed names (`create`, `remove_file`, `remove_dir`, `metadata_no_follow`, `read_dir_entries`, `read_to_string`, `write_string`) are gone without aliases, and `open_read(path)` stays permanently as the short form of `open(path, Mode.Read)`. FE-Q3: `ReadFileError` and `WriteFileError` keep their `Open` arm separate from the operation that followed; no flat `FileError`. FE-Q7: no batch facade for codecs other than UTF-8 until a concrete use shows the need. FE-7: `Walk` is already private; `last_code` and `error_of` stay exported because `std.process` and `std.stdio` call them, until the language has a visibility limited to the standard library.


### 2.40 std.net asynchronous operations and readiness (revision55)

Adopt the owner-approved docs/design/net-async-events-design.md revision1 sections2-7. Add cold *_async, *_async_until and *_async_cancellable operations on the specified TCP/UDP/split resources and NetAuthority; readiness exposes portable hints rather than WouldBlock or OS flags. Listener/bind setup remains immediate. Async DNS preserves4 workers/16 queued jobs and native-only late-result ownership; caller abandonment does not cancel the underlying OS lookup. AsyncTransport and AsyncTlsStream provide generic async TLS with one shared protocol/driver implementation and ready/blocking adapters. The existing pinned TLS provider, error/poisoning/clock/checkpoint contracts remain unchanged, including application verification time before chain selection. No AsyncReader/AsyncWriter hierarchy, thread-per-operation executor or polling-yield fallback is introduced. Existing blocking contracts and authority/borrowed-buffer/partial-progress rules remain valid. Adopted implementation/acceptance in progress; phase remains Partial.

### 2.41 `flush` and durability (rev 56)

Owner decision (2026-12-04). It resolves the conflict between rev 54's §2.39 item 4, which made `File.flush` the durability call, and the approved Design (rev 5: "`flush()` drains library buffering. Filesystem durability belongs to separate `File.sync()` / `sync_data()` semantics").

<a id="P51.2.41.u1"></a>

1. **`flush` drains buffers only.** `File.flush(write self): Result<void, OsError>` returns `Ok` and calls nothing: a `File` keeps no user-space buffer, the same reason a pipe's and a TCP stream's `flush` are `Ok`. A buffering wrapper (`BufWriter`) still writes its buffer to the file when flushed. A successful `flush` promises no durability.

<a id="P51.2.41.u2"></a>

2. **`sync_all`.** `File.sync_all(read self): Result<void, OsError>` asks the operating system to write the file's data and metadata to the storage device and waits for it: `FlushFileBuffers` on Windows, `fsync` on POSIX. A failure is the mapped `OsError`.

<a id="P51.2.41.u3"></a>

3. **`sync_data`.** `File.sync_data(read self): Result<void, OsError>` is `sync_all`, except that the system may skip metadata not needed to read the data back: `fdatasync` on Linux. Windows has no data-only flush in the portable API, so there it is `sync_all`.

<a id="P51.2.41.u4"></a>

4. **A file opened without a write intent.** On a file opened with `Mode.Read` (no write and no append intent) both calls return `Ok` without calling the system: there is nothing to make durable. This keeps the result the same on every target (measured: Windows refuses `FlushFileBuffers` on a read-only handle with `PermissionDenied`, while Linux accepts `fsync` on it).

<a id="P51.2.41.u5"></a>

5. **Out of scope.** Syncing a directory (needed to make a create or rename durable on POSIX), an atomic `write_file`, and `sync` on `Dir` are not part of this revision; they wait for the atomic-write increment.

### 2.42 Tree operations: `create_dir_all`, `remove_all`, `copy_file` (rev 57)

Owner direction (2026-12-04): finish the common filesystem operations that Rust, Go and Zig provide. All three are library code over the confined operations of §2.14 and §2.16; none adds a runtime entry or follows a link.

<a id="P51.2.42.u1"></a>

1. **`Dir.create_dir_all(path): Result<void, OsError>`** creates the directory `path` names and every missing directory before it, one component at a time from the left. Empty components and `.` are skipped; `..` is resolved by the walk and cannot leave the root (`EscapesRoot`). A component that already exists as a directory is accepted, so the call is idempotent; one that exists as another kind is `AlreadyExists` when it is the last component and `NotADirectory` before it; one that is a link is `EscapesRoot`. An empty or absolute path is `InvalidPath`. A failure leaves the directories already created in place.

<a id="P51.2.42.u2"></a>

2. **`Dir.remove_all(path): Result<void, OsError>`** removes the entry `path` names and, when it is a directory, everything beneath it, depth first. Each entry is examined with `metadata`, which reports a link without following it; a link (on Windows also a junction) is removed itself, never what it points at. Each directory level is opened through the verified handle of the level above, so a directory replaced by a link between the listing and the descent is `EscapesRoot` and nothing outside the root is touched (the race of CVE-2022-21658 cannot reach outside). A last component that is empty, `.` or `..` is `InvalidPath` before anything is removed; a missing entry is `NotFound`. The first failure stops the walk and leaves what was not yet removed. On Windows a read-only file inside the tree is `PermissionDenied`; the read-only fact is not cleared.

<a id="P51.2.42.u3"></a>

3. **`Dir.copy_file(from, to): Result<usize, OsError>`** copies the bytes of the file `from` names into `to`, creating `to` or overwriting it, then gives `to` the permissions `metadata(from)` reports (the read-only fact, and the mode on POSIX); it returns the number of bytes copied. The destination is opened without truncation, written from the start and cut to the copied length at the end, so copying a file onto itself (under any spelling) leaves it unchanged. A source that is a directory is `IsADirectory`; a link in either path is `EscapesRoot`; a write that makes no progress is `NoSpace`. Timestamps and other metadata are not copied, and the copy is not atomic: a failure may leave `to` partly written.

Tests: `crates/driver/tests/os_fs_tree.rs` (every result above, a link at the root and a link inside the removed tree pointing outside the root; the host checks that the link target survived). Negative control (run, reverted): treating a link as a directory in `remove_all` makes it `EscapesRoot` and leaves the tree.

### 2.43 Atomic replacement, directory sync and temporary files (rev 58)

Owner direction (2026-12-04): finish the common filesystem operations. Two new runtime entries (`tn_os_rename_replace`, `tn_os_sync_dir`) and a name seed (`tn_os_temp_seed`); the rest is library code over the confined operations.

<a id="P51.2.43.u1"></a>

1. **`Dir.replace(from, to): Result<void, OsError>`** moves `from` onto `to` in one step, replacing an existing `to`, so a reader sees the old entry or the new one and never neither (`renameat` on POSIX, `FileRenameInformation` with `ReplaceIfExists` on Windows). A missing `to` is created. `from` must not be a directory and an existing `to` must not be one (`IsADirectory` either way); a missing `from` is `NotFound`; links are not followed (a link in a path is `EscapesRoot`, as for `rename`). `Dir.rename` keeps refusing an existing destination.

<a id="P51.2.43.u2"></a>

2. **`Dir.sync(): Result<void, OsError>`** makes the creations, removals and renames inside the directory durable: `fsync` on the directory handle on POSIX. On Windows a directory handle cannot be flushed and NTFS journals directory changes itself, so the call returns `Ok` without a system call.

<a id="P51.2.43.u3"></a>

3. **`Dir.create_temp(prefix): Result<TempFile, OsError>`** creates a new file named `prefix` followed by sixteen lowercase hexadecimal digits, exclusively (`Mode.Update` with `existing: .Fail`, `absent: .Create`), open for reading and writing, and returns `TempFile { file: File, path: Path }` with the path relative to the directory. `prefix` may name a directory below this one. A name that exists is retried with another, at most 64 times, then `AlreadyExists`. The digits come from `tn_os_temp_seed` (monotonic clock, a per-process counter and a stack address mixed by splitmix64): they are not a secret, and safety does not depend on them, because the creation is exclusive and no link is followed, so a guessed name only makes one attempt fail. Nothing removes the file when the value is dropped.

<a id="P51.2.43.u4"></a>

4. **`Dir.write_file_atomic(path, data): Result<void, OsError>`** replaces the file `path` names with `data` so that a reader, or a crash after the call returns, sees the old content or the new one and never a part: it creates a temporary file `.<name>.tmp-<digits>` beside `path` (item 3), writes all of `data`, calls `sync_all`, closes it, moves it onto `path` with `replace` (item 1) and then syncs the containing directory (item 2). On any failure before the move completes the temporary file is removed and `path` is untouched; a failure of the final directory sync is reported after the replacement happened. A last component that is empty, `.` or `..`, or a path ending in `/`, is `InvalidPath`; an existing directory at `path` is `IsADirectory`; a missing parent is `NotFound`. The new file gets the default permissions of a created file, not those of the file it replaces.

Tests: `crates/driver/tests/os_fs_atomic.rs` (every result above, a link at the root, the content left on disk, and that no `.tmp-` file of an atomic write survives, failed attempts included). Negative control (run, reverted): without removing the temporary file when the replacement fails, `.sub.tmp-…` stays behind and the test fails.

### 2.44 Times (rev 59)

Owner direction (2026-12-04): finish the common filesystem operations.

<a id="P51.2.44.u1"></a>

1. **`Metadata.accessed_ns: i64`** is the last access time in nanoseconds since the Unix epoch, next to `modified_ns`. File systems may update it lazily or not at all (`relatime`, `noatime`, the NTFS update delay), so it is a hint, not a record of every read.

<a id="P51.2.44.u2"></a>

2. **`Dir.set_times(path, times: FileTimes): Result<void, OsError>`** with `FileTimes { accessed_ns: i64?, modified_ns: i64? }` sets the access and modification times of the entry `path` names, a file or a directory; a time that is `none` is left unchanged, and when both are `none` nothing is called. The entry is resolved like any path and never through a link: a final link is `EscapesRoot` (Windows opens the entry without following a reparse point; POSIX checks with `fstatat` and changes with `utimensat(AT_SYMLINK_NOFOLLOW)`, so a link put in its place after the check gets its own times changed and nothing outside the root is touched). A missing entry is `NotFound`. Times before 1970 are negative and accepted. Windows stores 100-nanosecond ticks, so a value is truncated to that resolution there. The creation time is not part of this revision.

Tests: `crates/driver/tests/os_fs_times.rs` (both times, one time left unchanged, nothing to change, a directory, a missing entry, a link whose target is checked untouched, a time before 1970 checked by the host). Negative control (run, reverted): ignoring the mask on Windows overwrites the access time with the epoch and the test fails.

### 2.45 Whole-file locks (rev 60)

Owner direction (2026-12-04): finish the common filesystem operations.

<a id="P51.2.45.u1"></a>

1. **`File.lock(kind: LockKind): Result<void, OsError>`** waits until the handle holds a whole-file lock of `kind`, with `LockKind { SharedLock, ExclusiveLock }`: many handles may hold a shared lock at once, one handle an exclusive lock, and the exclusion holds between handles of one process and between processes. **`File.try_lock(kind): Result<bool, OsError>`** does not wait: `true` when the lock is taken, `false` when another handle holds a conflicting lock. **`File.unlock(): Result<void, OsError>`** releases the lock; releasing when none is held is not an error. Closing the file releases its lock. The waiting forms run as a blocking call (the collector does not wait for them).

<a id="P51.2.45.u2"></a>

2. A handle holds one lock. Locking a handle that already holds one is implementation-defined (POSIX `flock` changes the kind; Windows takes a second lock that needs its own release), so a program unlocks first. A lock does not depend on the opening intent: a handle opened only for reading may take an exclusive lock.

<a id="P51.2.45.u3"></a>

3. The specification promises only the exclusion between lock calls. On POSIX the lock is advisory (`flock`, the lock of the open file description, so two handles of one process exclude each other) and does not stop reads or writes. On Windows it is `LockFileEx` over the whole range, which is mandatory: while one handle holds a lock, reads and writes of the file through other handles fail. A program that wants the same behavior on both reads and writes only through the handle that holds the lock. `flock` on a network file system may be emulated with POSIX record locks; that is outside this revision.

Tests: `crates/driver/tests/os_fs_lock.rs` (two handles of one file: an exclusive lock refuses a shared and an exclusive `try_lock`; two shared locks coexist and refuse an exclusive one; a repeated `unlock`; closing the holder releases it). Negative control (run, reverted): without `LOCKFILE_EXCLUSIVE_LOCK` the exclusive lock becomes a shared one and the test fails.

### 2.46 Hard links (rev 61)

Owner direction (2026-12-04): finish the common filesystem operations.

<a id="P51.2.46.u1"></a>

1. **`Dir.hard_link(existing, new_path): Result<void, OsError>`** gives the file `existing` a second name `new_path`; both names reach one file, a change through one is read through the other, and removing one name leaves the file reachable through the other. Both paths are resolved like any path and stay inside the root (a destination above it is `EscapesRoot`). The source must be a regular file: a directory is `IsADirectory`, a link (final, or a component of the path) is `EscapesRoot` and is never followed or linked itself. An existing destination is `AlreadyExists`; a missing source is `NotFound`. A failed call creates nothing.

<a id="P51.2.46.u2"></a>

2. Windows sets `FileLinkInformation` on a handle opened without following a reparse point, with the destination directory as the root handle; POSIX checks the source with `fstatat(AT_SYMLINK_NOFOLLOW)` and calls `linkat` with no flags, which names the source itself. A file system without hard links (FAT) reports its own error (`Other` or `Unsupported`); names on two volumes are not linkable.

Tests: `crates/driver/tests/os_fs_hardlink.rs` (both names reach the file and a write through one is read through the other; removing the first name keeps the file; an existing destination, a directory, a missing source, a destination above the root, a directory link and a path through it are refused and the host checks nothing was created inside or outside the root).

### 2.47 Explicit cancellable DNS (rev 62)

Adopt owner-approved docs/design/net-dns-cancellation-design.md revision1, DNS-C1 and sections Contract/Names/Lifecycle/Dependency/Acceptance (the Portuguese section titles are authoritative). Add NetAuthority.resolve_dns, resolve_dns_until, resolve_dns_cancellable, resolve_dns_async, resolve_dns_async_until and resolve_dns_async_cancellable with the existing resolve argument/result/access categories. Existing resolve* retain system resolution and active-result abandonment under section2.28; the new family never silently falls back to that backend.

The new family resolves absolute DNS A/AAAA names via pinned c-ares, independent of hosts/NSS/search suffixes; optional terminal dot, ASCII/A-label hostname syntax and unscoped numeric IPv4/IPv6 inputs follow the approved design. Invalid input -> InvalidInput; no usable addresses -> AddressNotAvailable; token/deadline -> Cancelled/TimedOut; Other captures the provider error code (ENOMEM for allocation failure). DNS permission does not authorize route-probing connections: disable provider sorting probes.

Share the existing process-wide4 workers/16 queued jobs; one private channel per active DNS query, no event thread per query or replacement workers. Cancellation and deadline stop local query processing/retransmission and release the channel without needing a server reply. Started Task disposal requests the same teardown; cold Task construction/disposal starts no lookup. Do not promise revocation of already-sent packets or work shared in a remote resolver. Serialize channel process/cancel/destroy and publication; callbacks run only native bookkeeping, never application/managed code, and do not create new queries. Worker capacity is recovered after channel teardown, independently of server progress; legacy system jobs may still occupy their own slots. One absolute budget spans admission/execution; authority and stop precedence remain as specified in the approved design.

Acceptance: local UDP/TCP controlled DNS, prove active query received before cancelling, no retransmission/late publication, recover all4 slots before releasing stalled server, independent siblings, allocation/setup/queue/conclusion races and exactly-once cleanup. Prove cold Tasks, GC roots and no-GC balance plus public/native O0/O2 GC/no-GC Windows/Linux. Existing resolver assertions remain unchanged. No normative claim of cancellation for the legacy system family.

<a id="P51.2.47.options"></a>
**DNS options.** The `resolve_dns_with_options` and `resolve_dns_async_with_options` families support plain, deadline and
cancellable forms. `DnsOptions.new()` selects system nameservers, UDP with TCP fallback, no search list, and `ndots = 1`.
Setting `server` replaces the nameservers for the query with one numeric endpoint and an explicit nonzero DNS port.
IPv6 server addresses are unscoped. Up to six ASCII search suffixes without trailing dots are allowed. A fully qualified
name ending in a dot bypasses search. `ndots` ranges from 0 through 15. `DnsTransport.Tcp` uses TCP for the query.
The destination port requested by the caller is applied to the returned endpoints independently of the DNS server port.
The same resolve authority, cancellation, deadlines and native result ownership apply. An explicit server also requires
`Connect` for the DNS endpoint, and `UdpSend` when UDP with TCP fallback is selected. Workers own copied options.

<a id="P51.2.47.idna"></a>
**Internationalized names.** `DomainName.parse(string)` returns an owned name whose
`as_ascii()` view contains lowercase DNS A-labels. Conversion uses the host ICU
UTS #46 nontransitional ToASCII profile with STD3, BiDi, ContextJ and ContextO checks.
An optional final root dot is preserved. The UTF-8 input limit is 4096 bytes and the
ASCII name is at most 253 bytes excluding the optional final dot. Invalid names return
`InvalidInput`. A host without the required ICU provider returns `Unsupported`.
The provider is loaded on demand on Windows and Linux.

`resolve_dns_domain` and `resolve_dns_domain_async` have deadline and cancellation
variants and use the same `DnsOptions` and authority checks as the text entry points.
TLS callers can pass a `DomainName` to `TlsClientConfig.new_for_domain` or
`new_for_domain_with_options`. TLS still requires an expected name without a trailing dot.

<a id="P51.2.47.dot"></a>
**Authenticated DNS over TLS.** `std.net.tls.resolve_dns_tls_cancellable` and
`resolve_dns_tls_async_cancellable` take a numeric resolver endpoint, a
`TlsClientConfig`, a validated `DomainName`, the output endpoint port, a token and
an absolute deadline. Both `Resolve` and `Connect` to the resolver endpoint must be
authorized. The resolver port is explicit (typically 853). TLS authenticates the
configuration's expected name with its trust store and verification time.
An absent ALPN selection is accepted, and a selection must be `dot`.

Each operation opens one authenticated connection, sends A and AAAA questions in
sequence and returns the answer endpoints with the caller's port. Messages use the
two-byte framing of [RFC 7858](https://www.rfc-editor.org/rfc/rfc7858.html). Responses
must match the ID and question. A bounded CNAME chain in the answer is followed.
NXDOMAIN and an absent family contribute no addresses. An empty result returns
`DnsTlsError.Network(AddressNotAvailable)`. The error type also distinguishes TLS
failures and invalid replies. A single deadline and token cover connect, handshake
and both exchanges. There is no cleartext fallback or search suffix expansion.

<a id="P51.2.47.doh"></a>
**DNS over HTTPS.** `std.net.tls.DnsHttpsResolver.new` takes a numeric server
endpoint, a validated origin `DomainName`, an origin-form path with optional fixed
query parameters, a trust store and a verification time. The origin determines
TLS identity and the HTTP Host header. The server endpoint is authorized for
`Connect` and the caller also needs `Resolve`. The two cancellable resolve methods
use one deadline and token across both A and AAAA exchanges. They use the same
address and error contract as DoT.

The client sends [RFC 8484](https://www.rfc-editor.org/rfc/rfc8484.html) POST
requests with ID zero and media type `application/dns-message`, one HTTPS
connection per question. It requires the server to negotiate HTTP/1.1 via ALPN and supports HTTP/1.x replies
with a fixed length, chunked transfer coding or a TLS-delimited body. Response
metadata is limited to 16 KiB and each DNS body to 65535 bytes. It accepts status
200 and checks the response media type, ID and question. It rejects redirects,
conflicting framing and non-identity content encoding. It performs no search
suffix expansion or fallback to a cleartext resolver.

### 2.48 `std.os.unix` and the creation mode (rev 63)

Owner decision OPEN-FSX-Q2 (2026-11-29): a creation mode is a POSIX-only extension in a minimal `std.os.unix`.

<a id="P51.2.48.u1"></a>

1. **`std.os.unix`** is a module of operations that exist only on POSIX targets. Its pack `DirUnix` extends `std.fs.Dir` and is reached only by importing it (`import std.os.unix.DirUnix;`); nothing in `std.fs` changes behaviour.

<a id="P51.2.48.u2"></a>

2. **`DirUnix.open_with_permissions(path, mode: Mode, permissions: u32): Result<File, OsError>`** opens `path` exactly as `Dir.open(path, mode)` does, and a file the call creates starts with the permission set `permissions` (the low twelve POSIX bits, then reduced by the process umask) in the same system call, so there is no window in which the file exists with the default `0o666`. An existing file keeps its own permissions. `permissions` above `0o7777` is `InvalidOptions`. On Windows the call answers `Unsupported` before the path is resolved and creates nothing. The decided spelling `OpenOptionsUnix.mode(u32)` named a type rev 52 replaced with `Mode`, so the extension is on `Dir`.

Tests: `crates/driver/tests/os_fs_unix_mode.rs` (a new file at `0o600`, an existing file left at `0o644`, a new file at `0o640` in a subdirectory with the umask only clearing bits, bits outside `0o7777`, a path through a link refused; on Windows every call `Unsupported` and nothing created). Negative control (run, reverted): without the Windows guard the path is resolved first and the test fails.

### 2.49 Structured capture and pipelines (rev 87)

1. `Command.builder(program)` and `Command.builder_path(path)` create reusable
   capture plans. Arguments, cwd, environment overrides and lifetime configure
   one command. `input` copies bytes, replacing previous input. An empty input
   closes stdin. A child closing its input early ends the feed. Both output
   streams continue to drain. The default per-stream limit is 8 MiB.
   `output_limit` sets both limits. Later per-stream setters override them.
2. `Pipeline.new()` accepts `command(program, args)` and `stage(move command)`.
   The latter preserves the command lifetime, working directory, arguments and
   environment. Capture owns all stream routing. The builder and shorthand
   stages default to ManagedGroup. The default of Command.new stays IsolatedChild.
   Standard output feeds the next process through an OS pipe. The parent
   captures final stdout and one shared stderr across stages. Ordering between
   stderr writers is unspecified. No shell interprets program names or arguments.
3. `output(authority)` returns PipelineOutput or PipelineError. Empty pipelines
   fail with Empty. Spawn carries a zero-based index and the OS error. Other
   OS failures carry Os. Nonzero exit codes are normal results. The statuses
   array follows launch order and status describes the last launched stage.
   On cancellation or timeout before any launch, statuses is empty, success()
   is false and status.raw is -1. Otherwise success() requires every exit to
   succeed. OutputLimitExceeded, Cancelled and TimedOut carry captured prefixes
   and the statuses of all launched children. A limit triggers on the first
   excess byte. Equality alone does not exceed the limit.
4. Capture, process launch and all stages share the earlier of the absolute
   deadline and the timeout measured from entry. Both default to unbounded.
   Check cancellation before expiration at stop points and between launches.
   A native spawn in progress is synchronous. Cleanup may outlast a deadline.
   Stop all surviving children and reap every started child on failure.
5. `Command.run_piped(authority, move bindings)` consumes PipeBindings with
   optional stdin/stdout/stderr ends. Unspecified streams retain the command
   policy. A configured output Pipe without a supplied end is InvalidOptions.
   Release parent copies before waiting. On timeout or cancellation stop and
   reap the child before returning WaitError. The caller services external peers.
6. `ChildProcess.try_wait()` reports none while running without closing stdin.
   A completed child is reaped once and returns some(status). Subsequent waits
   report InvalidMode. Existing wait_until and wait_cancellable keep their
   non-consuming timeout and cancellation behavior.

### 2.50 Async processes, shutdown and signals (rev 88)

Launch copies command bytes before worker submission. Async capture shares the synchronous limits, stage order, deadline and cleanup contract. Pipe operations allow partial progress. A timed or cancelled child wait preserves ownership. Structured shutdown closes stdin, requests termination where supported and escalates after the grace interval. Cancellation and the absolute deadline bound cooperation and require cleanup. Signal waits consume pending kinds before reporting cancellation.

### 2.51 Permissions and typed process inputs (rev 89)

File.metadata and File.permissions observe the open handle. Dir.permissions uses the same confined resolution as Dir.set_permissions and refuses links. Permissions.try_from_mode rejects values above 0o7777. Permissions.from_mode keeps its masking contract. Permissions.unix starts at zero and assigns owner, group and others independently. Applying a Unix mode on Windows remains Unsupported. with_readonly(true) clears write bits and false sets owner write on POSIX. Neither changes execute or special bits.

std.env.arg_as<T> uses the captured exact argument at a zero-based index (program at zero) and core.parse.FromText. The errors Missing, NotText and Parse distinguish absent, invalid UTF-8 and rejected input. arg_or<T> and var_or<T> default only on absence. The original text, OS and CLI APIs remain available.

### 2.52 Child stream lifetimes and EOF (rev 90)

ChildStdin, ChildStdout and ChildStderr borrow their ChildProcess or RunningChild. The owner must outlive the last use, including suspended operations. A structured callback may not retain the child or its streams. An unbounded wait closes piped stdin before waiting, synchronously or asynchronously. Bounded and cancellable waits remain observations until they reap a completed child. Explicit close_stdin signals EOF when using these waits. Structured shutdown takes responsibility for cleanup even on timeout and cancellation.

### 2.53 CLI, watch and HTTP client TLS settings (rev 91)

A parser flag or option declared with a long name alone is equivalent to
passing an empty short name. The same validation and diagnostics apply.
WatchOptions.default() observes direct children. WatchOptions.scope accepts
Direct or Recursive. The positional boolean constructor remains available.

ClientTls.configure takes ownership of a trust store and requires an explicit
verification time policy. The default is no client identity and resumption
enabled. Named identity and resumption settings apply to blocking and async
requests. The original four-input constructor remains available.

## 3. The cross-phase I/O contract this phase consumes (Phase 50 §6.3)

Phase 51 **consumes** these surfaces and **MUST NOT** fork them:

| Owner | Surface |
|---|---|
| `core.io` | `Reader<E>`, `Writer<E>`, `ReadAt<E>`, `WriteAt<E>`, `Flush<E>`; `ByteLimit`; `IoError`; the completion algorithms and their error enums |
| `core.encoding` | `DecodeCodec<E, D>`, `EncodeCodec<E, D>`, `DecodeStep`/`EncodeStep`, the status enums, the `Bytes`/`Utf8Text` domain markers, `DecodeError`/`EncodeError`, the allocation-free step engines |
| `alloc.io` | `IoBuffer`/`IoBufferMut`/`IoWriteRegion`; `ReadBuffer`/`WriteBuffer` and their errors; the owned-buffer completion pack; `BufReader`/`BufWriter`; `read_to_end`/`read_all`; `copy_to` |
| `alloc.encoding` | `Decoder<R, C>`/`Encoder<W, C>` and the built-in codecs |

<a id="P51.3.u1"></a>

The canonical error domains `IoError`/`DecodeError`/`EncodeError` are composed only
with `Result.map_error`; a `std` provider **MUST** implement the shared protocols
rather than declare its own `Reader`/`Writer`/`DecodeCodec`. The provider-facing
failure forms that the MVP still owes are listed in §6 (P51-11-R1).

## 4. Slices and what each still needs

| Slice | Specified here | Still blocked |
|---|---|---|
| **51A** authority/effects | §§2.1–2.3, 2.6, and the entry rule (§2.1) — landed as **I2** rev 2 | provider-specialization equivalence and the per-target capability table (**P51-08**), and the cancellation/settlement lifecycle (**P51-17**, Design §3.4) |
| **51B** filesystem | §2.7 - the portable option set and its validation, landed as **I3a** (rev 3) | confinement backends and the secure-root gate (**P51-10/P51-16**), path encoding, the `FsScope` operations |
| **51C** byte/codec I/O | §2.4, §2.5, §2.8 (51C-R6); the contract of §3; the codec inventory (**revs 5–7**: base64, hex and UTF-16LE, both directions) | the fluent adapter spelling (**P51-09**: landed as the contextually named one-shot entries, Phase 51 revs 10-12; the streaming form is barred by **E0301** - see §7.1) and the lending iteration (Design §14.5, deferred) |
| **51D** process | nothing normative | explicit spawn authority signatures, stdio transfer, lifetime policy, teardown/reap (**P51-13/P51-20**) |

## 5. Invalid cases and their stages

<a id="P51.5.u1"></a>
<a id="P51.5.u2"></a>

| Failure | Stage | Required behavior |
|---|---|---|
| An import is presumed to grant authority, or a call looks up a provider globally | source/type check | reject: there is no such ambient operation (§2.1) |
| A `scope_path` names an undeclared scope | build/configuration | diagnose the missing declared input, not a runtime permission failure (§2.1) |
| Uninitialized spare capacity is fabricated as a `write Slice<u8>`, or `IoWriteRegion.commit` is invoked outside a `trusted` provider boundary | type/lowering boundary | reject: **E4009** — `commit`/`as_raw_parts`/`spare_capacity` carry `@trusted_access` (Phase 40 §7), effective on the interface declaration as well as the implementation (§2.4, §2.5) |
| A nonempty borrowed read returns `0` for transient no-progress | provider contract | reject: `0` is EOF on this surface (§2.4) |
| A `.Limited(n)` cap is exceeded, or the cap cannot be represented | library result | report the limit failure; never truncate silently and never conflate it with an allocation failure (§2.4) |
| A `parallel` body may suspend or perform opaque I/O | effect/access analysis | reject before execution, by Phase 47's static rule (§2.3) |
| Two tasks write overlapping borrowed buffers | access/lifetime analysis | reject; a runtime index intention is not a proof of disjointness (Phase 47) |
| An implicit error conversion between `IoError`/`DecodeError`/an application domain | type check | reject; compose explicitly with `Result.map_error` (§3) |
| A *built* program's `main` takes more than one parameter, or one that is not the recognized `std.context.ProcessContext` | build (`tn build`/`tn run`), entry signature | reject with **E5101**; a check-only run does not apply the rule (§2.1) |
| An invalid portable option combination (`truncate`/`append` without `write`, `create_new` with `truncate`, or no access at all) | library call, before any platform open | report `OsError.InvalidOptions`; never a target-specific errno (§2.7) |
| A generic method is invoked through a dynamic interface value (e.g. an owned-buffer `read_buf<B>` through a `Reader` value) | type check, at the value formation | reject: an interface declaring any generic method is not object-safe, so no dynamic value of it forms (**E2506**); the owned-buffer surface stays static-only (§2.8) |

Diagnostic codes for the blocked slices are not allocated here (the Feature Plan §4
requires them at freeze time; the Phase 50 `E50xx` range stays Phase 50's).

## 6. Decision ledger

**Resolved so far:** the Plan's ready set (the principles of §2), the 51A bootstrap slice (rev 2), and 51B’s portable option set (rev 3, §2.7). **Landed declarations:** `std.context.ProcessContext`; `FileSystemAuthority`/`ProcessAuthority`/`EnvironmentView`; `OsError` (only the arms `InvalidOptions`/`InvalidMode` — the provider arms are pending); `OpenOptions` and its validation; `Base64Decoder`/`Base64Encoder`, `HexDecoder`/`HexEncoder` and `Utf16LeDecoder`/`Utf16LeEncoder` with their recorded policies (standard alphabet, no whitespace skipping, canonical decoding; lowercase hex, strict digits; little-endian UTF-16 with no BOM handling and strict surrogate structure), plus the helpers that carry them. `utf16_le` **landed at rev 7** — the widening slice §7.2 records is what unblocked it. The
Phase-50-owned halves of P51-11 and P51-18 are resolved by Phase 50 §6.3 (P50-09).

**Limitations of the current increment** (recorded, not hidden; each names what closes it):

- **L1 — closed (rev 16).** The four handle structs are `@trusted_access`, so
  `FileSystemAuthority()`, `ProcessAuthority()`, `EnvironmentView()` and a whole
  `ProcessContext` are **E4009** outside the defining module and `trusted` code
  (P51.2.1.u8).
- **L2 — the context grants nothing.** The runtime hands the entry a zero-initialized
  context and no OS provider exists, so §2.2’s lifetime rule and §2.3’s effect
  summaries have no surface to bind yet.
- **L3 — `OsError` is not closed.** Only `InvalidOptions` and `InvalidMode` are
  declared. `InvalidOptions` is produced by the portable-option rules; `InvalidMode` is the
  forward arm of Design §6.5 (a positioned write on an append-mode resource must honor the
  absolute offset or fail, never silently append) and has **no emitter until a file resource
  with `write_at` exists** (open rule P51-22 below). The provider arms are not declared yet.

**Open — blocking rules this document therefore does not state:**

| ID | Question | Owner | Closure |
|---|---|---|---|
| **P51-08** | Exact authority/capability names and ownership, provider specialization, the target registry, and the effect spelling. **Partially closed (rev 2):** the 51A names and placement are fixed — `ProcessContext` in `std.context`, the slices `FileSystemAuthority`/`ProcessAuthority`/`EnvironmentView` in `std.fs`/`std.process`/`std.env` (the Design §2 table), all field-less handles whose representation stays INTERNAL. | Phase 51 Design + Phase 47 effects | **Remaining:** provider-specialization equivalence (`ThreadedIo`/`EventedIo`/`UringIo`/`IocpIo`), a per-target capability table, and the effect spelling |
| **P51-09** | The contextual codec-value spelling `file.decode(.base64)` (Design 8.2). |
Phase 46 (rev 18) + Phase 24 (rev 13/14) + Phase 22 (rev 8) + Phase 51 51C | **Landed:** the
contextual *value* surface (Phase 46 rev 18), the interface-value bound/dispatch/instance rule (Phase
24 rev 13, Phase 22 rev 8), the by-reference dynamic argument (Phase 24 rev 14), the inventory's
default constructors (rev 10) and **both fluent one-shot entries** - `Reader<DecodeError>.decode_all`
(rev 11) and `Writer<EncodeError>.encode_all` (rev 12), each taking the codec *value* so the
contextual value names it, with the two domain-split drivers per direction. **Remaining:** the
*streaming* spelling (`decode(.codec)` returning an owning `Decoder`) is not expressible - the
adapter's codec must be part of its own storage, and a codec returned as an *erased* interface value
is **E0301** - so streaming keeps the typed generic constructor. Two extension-receiver gaps are
recorded (Phase 24 5.2/5.3 with Phase 48): a `write self` extension on an interface-value receiver
never resolves, and a `write`-bound receiver binding does not admit a `read self` one; and a Phase 01
grammar gap stands (a qualified nested generic type argument in an expression-position type group is
**E0002**). |
| **P51-22** | The emitter of `OsError.InvalidMode`: `write_at`, `write_at_vectored`, `write_at_buf` and `write_at_all` on an append-mode resource return it unless the backend can guarantee the absolute-offset contract (Design §6.5; Plan §4). | Phase 51 51B | the first file resource that implements `WriteAt` lands, with a test that an append-mode handle's `write_at` is `InvalidMode` and never appends |
| **P51-10/P51-16** | Confinement backend requirements, the symlink/reparse race rule, and the secure-root target gate and its “unavailable” outcome. | Phase 51 51B | the confinement conformance suite and the target matrix |
| **P51-11-R1** | One-shot allocating helpers' result forms (distinguish `ByteLimit` exhaustion from `AllocError`). | Phase 51 51B + Phase 50 I5 | **CLOSED (rev 26):** the helpers land with `ReadFileError`/`ReadTextFileError`, whose `Read` arm keeps `LimitExceeded`, `Alloc` and `Source` distinct. |
| **P51-12/P51-15/P51-17** | `task_scope`/cancellation settlement, error composition, and the frozen-Phase-47 reconciliation. | Phase 51 + Phase 47 | rule-by-rule comparison with Design §3.4/§10 and a frozen-phase amendment record |
| **P51-13/P51-20** | Process lifetime, `Stdio`, bounded capture and teardown/reap. | Phase 51 51D | the 51D signature set and the target matrix |
| **P51-19** | The static/dynamic dispatch boundary (Design §6.8): non-generic `Reader`/`Writer`/`ReadAt`/`WriteAt` methods dispatch dynamically, generic owned-buffer methods are static-only. | Phase 51 51C | **CLOSED (rev 14):** 51C-R6 (§2.8) with `io_dispatch_boundary.tn`; no erasure/`RawIoBuffer` needed for MVP dynamic use. |

**Deferred** (excluded from the MVP without leaving it incomplete): the Design §14.5
list, notably **lending chunk/line iteration** (P51-11-R3).

**Already landed by Phase 50** (kept as the consumer record): P51-11's
associated-error syntax spelling, P51-18's layer placement, the borrowed/owned byte
contracts, the completion algorithms, `BufReader`/`BufWriter`, `read_to_end`/`read_all`,
`copy_to`/`copy_into`, and the `Decoder`/`Encoder` adapters with the UTF-8 pair.

## 7. Verified gaps in the surrounding language

### 7.1 The fluent codec spelling - the contextual-value form landed (Phase 46 rev 18)

[Phase 60](phase-60-text-encodings.md) extends the one-shot inventory with UTF-16BE,
UTF-32, ASCII, Latin-1, Windows-1252 and Base64URL. BOM handling and replacement
decoding use explicit typed constructors.

Design §8.2 writes the built-in codec surface as a *contextual value*:
`file.decode(.base64)` / `writer.encode(.utf8)`, with `.base64`/`.utf8`/`.hex`/…
described as “stdlib-provided codec values resolved through the language's existing
contextual value/overload machinery”.

<a id="P51.7.1.u1"></a>

**The value form landed at Phase 46 rev 18**, so the gap this section recorded is closed: a
leading `.` in expression position is a *contextual enum value*, resolved by the type its position
expects, so `file.decode(.base64)` parses and the expectation (`Codec`) selects the variant - the
property a bare name cannot give, since two enums that share a variant name stay distinct. The value
is fieldless-only, and a position with no resolvable expectation is **E0306**, so the qualified
spelling is always available where a site is ambiguous. The form this section used to show as
rejected is now the accepted one:

```tn
let o: Ordering = .Less;   // `Ordering` is the expectation that selects the variant
```

The inventory followed: Phase 51 revs 10-12 ship `Codec`, a default constructor per shipped
codec, and the fluent one-shot entries `reader.decode_all(.codec, n, out)` and
`writer.encode_all(.codec, n, bytes)`, each keeping the codec in its own call's frame. The *streaming*
spelling remains unreachable - a returned erased interface value is **E0301** - so the typed generic
constructor `alloc.encoding.Decoder<...>.new(reader, codec, capacity)` stays its v1 form.


### 7.2 Integer width conversions — the `utf16_le` blocker, resolved (widening rev 7, narrowing rev 8)

Design §8.2 names `utf16_le` in the built-in inventory. Rev 6 recorded it as unwritable: a
UTF-16LE stream supplies two bytes per unit, and assembling them into a 16-bit value needed a
width conversion the language did not have — `try_cast<T>(v)` was **same-width only** and the
`as` cast form does not parse (**E0002**), so there was no route to a 16-bit unit at all.

<a id="P51.7.2.u1"></a>

Both directions exist now. Phase 52's 52B slice made a *wider* target exact by construction
(rev 7: `try_cast<u16>(byte)` yields `some(unit)`), and its narrowing half (rev 8) makes a
narrower one a runtime range test whose failure is `none` rather than a diagnostic, so
`try_cast<u8>(wide)` is available as well.

Neither direction is *needed* by the landed codec. It derives each emitted byte from the
unit's own two bytes, so it never forms the wide value at all, and the checked narrowing
would cost an unwrap per byte; the codec therefore keeps the byte-level form, and a future
codec that wants a 16-bit value can have one.

What stays open is the *implicit* narrowing Design §20–22 permits after a proof
(`i16.contains(value)`, or explicit `MIN`/`MAX` comparisons) — a lossless assignment the
compiler proves, rather than a checked conversion — whose proof strength is **P52-09**'s, and
the checked float conversions of Design §19, which are 52B-R3/**P52-10**'s.

### 7.3 Interface-value materialization from a named local is defective (implementation gap, no rule)

> _Estado de implementação: ver [status](../status/phase-51.md#7-movido-da-spec)._

## 8. Implementation increments

<a id="P51.8.I4a.u1"></a>
<a id="P51.8.I4.u1"></a>

| Increment | Content | Entry condition |
|---|---|---|
| **I1 — the ready set's conformance trace** | **Landed (rev 4):** see the trace below. | none — the surface exists |
| **I1b — the authority rules' checks** | The no-ambient-provider, resource-bound-provider, `scope_path`-grants-nothing and import-side-effect checks. Each needs an authority surface to violate, so they land with I2 rather than before it. | P51-08 |
| **I2 — 51A surface** | **Partially landed (rev 2):** `std.context.ProcessContext` + the three handles, the entry rule (**E5101**), and both backends constructing and passing a zero-initialized context. Remaining: a real provider behind the handles, and the grant/lifetime semantics. | P51-08's remaining halves (provider equivalence, target table) |
| **I3a — 51B portable options** | **Landed (rev 3):** `OsError`’s portable arms, `OpenOptions`, and the validating extension, tested directly (`fs_open_options_differential` `0011110`). | none — pure data, no authority |
| **I3 — 51B filesystem** | Path values, `FsRoot`/`Dir`, confinement + the target gate, the `FsScope` operations, the one-shot helpers, `File` cursor/positioned interfaces. | P51-10/P51-16, P51-11-R1 |
| **I4a — the codec inventory** | **Partially landed (revs 5–7):** base64, hex and UTF-16LE in both directions, driven through the landed generic constructor path (`Decoder<…>.new(reader, codec, capacity)`), with the incremental/quantum, finalization and strictness properties tested, and the inventory's naming surface with its fluent one-shot entries landed at revs 10-12 (see **I4**). | none — the generic path is the shipped spelling |
| **I4 — 51C remainder** | The codec inventory's naming surface: a `Codec` value type with the
fluent `.decode(codec)`/`.encode(codec)` extensions, and a `Codec.new()` constructor. Landed: the
default constructors (rev 10) and both one-shot entries, `decode_all` (rev 11) and `encode_all` (rev
12). Remaining: the streaming spelling, held by the erased-value escape rule P51-09 records, and the
extension-receiver gaps that keep the entries on temporaries rather than `write`-bound locals. The
dispatch boundary (P51-19) closes at rev 14 (51C-R6, §2.8, `io_dispatch_boundary.tn`). |
P51-09 |
| **I5 — 51D process** | `Command`/`ChildProcess`/`Stdio`, lifetime policy, teardown/reap. | P51-13/P51-20 |

> _Estado de implementação: ver [status](../status/phase-51.md#7-movido-da-spec)._

**Conformance trace for the specified rules (I1, rev 4).**

| Rule | Covering evidence |
|---|---|
| §2.1 authority is explicit and resource-bound, and the entry rule | `process_context.tn` + `process_context_differential` (`7`); `entry_signature_is_validated` (**E5101**) |
| §2.4 short byte I/O, `0`-as-EOF, the `ByteLimit` distinction | `alloc_io_read_to_end.tn` + its differential, `alloc_io_read_buf.tn`, `core_io_protocols.tn`, `core_io_completion.tn` |
| §2.5 owned completion settles before the caller sees the buffer | `alloc_io_read_buf.tn` (commits exactly the reported count; a failed read commits nothing and returns the buffer), `alloc_io_buffer.tn` |
| §2.7 portable options validate before the platform call | `fs_open_options.tn` + `fs_open_options_differential` (`0011110`) |
| §2.2 a provider outlives its resources | **no surface yet** — no provider exists, so the rule binds the provider increment |
| §2.3 effects are static under runtime backend selection | **no surface yet** — no OS-backed operation is declared, so there is no summary to check |
| §2.6 imports have no side effect | **no surface yet** — a hidden bootstrap would have to reach an OS provider, and none exists |

> _Estado de implementação: ver [status](../status/phase-51.md#7-movido-da-spec)._

## 9. Readiness (AUTHORING checklist)

- [x] Every rule written here traces to an accepted Design decision (§§2.1–2.6 cite
  their source sections).
- [x] No `OPEN` item blocks the portion written: §2 and §3 are exactly the Plan's
  ready set.
- [x] Every `DEFERRED` item has a boundary: Design §14.5, restated in §1.
- [x] Applicable semantics, effects, ownership, and the runtime/compile-time boundary
  are determined for the written rules.
- [x] Relevant invalid conditions have a failure stage and subject (§5).
- [x] Cross-feature interactions are checked against Phase 50 §6.3, Phases 1/3/46,
  37/40, 42–45, 47 and 49 (§§0, 3).
- [x] Permitted divergence is bounded: representation choices are marked INTERNAL
  (§2.2); nothing observable is left to the implementer.
- [x] Positive/negative/boundary cases exist for the written rules (§5 and §8's I1).
- [x] Two independent authors can derive compatible rules for §§2–3 (no names, no
  result forms, and no spellings are left to them).

**PARTIALLY READY.** §2 (the authority, effect, byte-I/O, ownership and portable-option principles) and
§3 (the consumed cross-phase contract) may be implemented and tested now, as increment
**I1**. §§4's 51A signatures, 51B, 51D and the cancellation/settlement rules are
**blocked** by the ledger items in §6; no normative rule is written for them, and this
document must be revised before any is.

