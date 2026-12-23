# 09 — The standard library

> **Experimental library. Do not use in production.** The TypedNative
> implementations and their integration with native providers have not
> undergone an independent external security audit. Use test data and
> disposable keys. See the [security policy](../SECURITY.md).

Use this chapter to choose the right layer, find the module that owns an API, and understand its resource and platform contract. Start with [Types and collections](tutorials/types-and-collections.md) for a guided introduction; the provider contracts below cover hosted programs. The [stdlib example](examples/stdlib.tn) is a compact tour.

Authority: [Phase 50](../docs/plans/phase-50-core-standard-library.md) and [Phase 51](../docs/plans/phase-51-os-filesystem-process-library.md), both Partial. The library is embedded TypedNative source in [stdlib.rs](../crates/resolve/src/stdlib.rs), compiled with the program. A declared API or old revision note alone does not establish that its provider exists; the inventory below distinguishes current implementations from deferrals.

Browse [the generated API reference](api/index.md) for signatures and members.

## 9.1 Three layers

| Layer | Requirement | Responsibilities |
|---|---|---|
| `core.*` | No allocator or OS | Value protocols, iteration, raw-pointer types, atomics, byte I/O and encoding protocols |
| `alloc.*` | Allocator capability | Growable collections, owned text, smart pointers, buffers and codecs |
| `std.*` | Hosted target | Synchronization, process environment, files/directories, child processes, standard streams, clocks and dynamic libraries |

`core` cannot depend on `alloc` or `std`; `alloc` can depend on `core`; `std` can depend on both. A freestanding target rejects `std.*`. These roots are reserved to the library. Importing a module creates no OS authority and performs no arbitrary initialization.

Evidence: [freestanding rejection](../tests/layers/std_unavailable_freestanding.tn), [allocation layer using core](../tests/layers/alloc_uses_core.tn). Layer rules are [Phase 50 §2](../docs/plans/phase-50-core-standard-library.md).

## 9.2 Using the library

Import a module for qualified use or import an exported declaration by name:

```tn
import alloc.array;
import alloc.collections.Map;

function main(): void {
    let values = array.Array<i32>.new();
    values.push(3);
    let ages = Map<i32, i32>.new();
    ages.insert(1, 30);
    print(values.len());
}
```

A plain owning `let` can call `write self` methods. `let write` declares a write view; it is not required merely to mutate an owner. `try_new`, `try_push` and other `try_*` forms report allocation failure through `Result`; their infallible counterparts abort on allocation failure.

Packs declared beside their receiver type are active when that defining module is imported. Foreign packs require an explicit pack import, for example `import core.iter_adapters.IteratorMethods;`. Importing `core.iter` alone does not activate the adapters. See [7.4](07-modules-packages.md#74-extensions-and-imports) and [adapter activation fixture](../tests/layers/adapter_pack_still_opt_in_e5004.tn).

## 9.3 `core` (no allocation)

| Module | Main surface |
|---|---|
| `core.cmp` | `Ordering`, `Equatable`, `Comparable`, `same` for handle identity |
| `core.hash` | `Hashable`, `Hasher`, `DefaultHasher`; do not persist its implementation-defined hash as a portable format |
| `core.iter` | `Iterator<T>` and iteration protocol types |
| `core.iter_adapters` | Opt-in `IteratorMethods`: lazy `map`, `filter`, `take`, `skip`, `enumerate`, `fold` |
| `core.ops` | `Drop`, `Deref`, `DerefWrite`, `AsPtr` |
| `core.mem` | `swap`, `replace`, `black_box`, `alloc_count`, `free_count` |
| `core.atomic` | `Atomic<T>`, `AtomicOrdering` |
| `core.io` | `Reader<E>`, `Writer<E>`, `ReadAt<E>`, `WriteAt<E>`, `Flush<E>`; allocation-free completion helpers |
| `core.encoding` | Incremental `DecodeCodec<E,D>`, `EncodeCodec<E,D>` and step/status types |
| `core.testing` | `assert`, `assert_eq`, `assert_no_leak`, and `expect_abort` for native tests |
| `core.default`, `core.metadata` | `Default`, typed `TypeInfo` |
| `core.cancellation` | Cooperative cancellation check |
| `core.range`, `core.result`, `core.slice`, `core.ptr`, `core.numeric` | Range, result, sequence, pointer and numeric support |

`Ptr`, `NonNull`, `Slice` and range types are also nameable without an import. `black_box` is useful when measuring real work; allocation counters describe a runtime allocation domain, not every system allocation. Their GC/no-GC interpretation is specified in [Phase 50 §4.1](../docs/plans/phase-50-core-standard-library.md).

A borrowed reader may return a short count. For a nonempty buffer, zero means EOF; a writer returning zero is handled as `WriteZero` by completion helpers. Use `read_exact` / `write_all` when partial progress is not the application contract. Provider errors remain in their explicit error domain.

Evidence: [I/O and encoding fixtures](../tests/layers/), [native test harness](../crates/driver/tests/native_tests.rs).

## 9.4 `alloc` (the heap)

| Module | Types and operations |
|---|---|
| `alloc.array` | Growable `Array<T>`, [indexed edits, sorting and search](#editing-and-ordering-dynamic-arrays), `new`, `with_capacity`, `push`, `pop`, `get`, `len`, `capacity`, `reserve`, `resize`, `clear`, `slice`, `slice_mut`, `iter`, `iter_mut`, fallible forms |
| `alloc.string` | Owned `String`, `StringSlice`, UTF-8 validation and text operations |
| `alloc.collections` | `Map<K,V>`, `Set<T>`: insertion/removal/lookup, ordered iteration, capacity management; keys require `Hashable` |
| `alloc.rc`, `alloc.arc` | `Rc<T>`, `Arc<T>`, weak handles, reference counts, uniqueness and mutable access checks |
| `alloc.unique` | Single-owner `UniquePtr<T>` |
| `alloc.allocator` | `Allocator`, `ThreadSafeAllocator`, `Layout`, `DefaultAllocator`, `SystemAllocator`, `GcAllocator`, `AllocError`, local scratch allocators |
| `alloc.io` | Owned I/O buffers, buffered providers, `read_to_end`, `copy_to`, owned-buffer adapters |
| `alloc.encoding` | UTF-8, UTF-16LE/BE, UTF-32LE/BE, ASCII, Latin-1, Latin-9 (ISO-8859-15), Windows-1252, hex, Base64 and Base64URL. Incremental `Decoder`/`Encoder` and reader/writer adapters. |

`Array<T,N>` with the library name imported is the fixed-array alias `[T; N]`; `Array<T>` is the growable collection. Owned `[T]` and a borrowed `Slice<T>` have separate lifetime/access rules; do not treat every sequence as an interchangeable collection owner.

An explicitly annotated `let` can copy builtin `string` text into an owned `alloc.string.String`:

```tn
import alloc.string.String;

function main(): void {
    let source: string = "hello";
    let owned: String = source;
    print(source);
    print(owned.len());
    let empty = String.with_capacity(16);
    print(empty.len());       // 0
    print(empty.capacity());  // 16 bytes
}
```

The conversion copies once into exact byte capacity and performs no UTF-8 validation: builtin `string` is text by construction. Named sources remain usable. `String.with_capacity(n)` creates empty owned text with exactly `n` bytes of capacity, using `DefaultAllocator` (including an application's `@global_allocator`); allocation failure aborts. Implicit conversion is limited to annotated `let` initializers: arguments, returns and field initializers still need an explicitly converted local (`E0301` otherwise). Fresh template/clone sources have an unresolved temporary-release boundary: they remain `E2005` under `--no-gc`; named/literal conversions have no-GC fixtures. This conversion does not add indexing, slicing or `as_bytes` to builtin `string`.

Contract: [Phase 03 §5.11](../docs/plans/phase-03-type-system.md#511-string-methods-and-equality-rev-22). Implementation: [annotated-let checking](../crates/ty/src/check/stmt.rs), [conversion selection](../crates/ty/src/check/mod.rs), [HIR lowering](../crates/hir/src/lower.rs) and [`String.with_capacity` / `string_to_owned`](../crates/resolve/src/stdlib.rs). Evidence: [conversion/capacity](../tests/layers/string_to_owned_conversion.tn), [argument rejection](../tests/layers/string_to_owned_argument_e0301.tn), [no-GC named/literal sources](../tests/no_gc/string_to_owned.tn). These fixtures have not been rerun for this merge reconciliation.

```tn
import alloc.collections;

function main(): void {
    let ages = collections.Map<i32, i32>.new();
    ages.insert(1, 30);
    ages.insert(1, 31);
    match (ages.get(1)) {
        some(age) => { print(age); },
        none => { print("missing"); },
    }
}
```

Maps and sets preserve insertion order and use a hash index. `==`/ordering/hash behavior comes from protocol conformance, not a similarly named extension method.

Default constructors use the `DefaultAllocator` facade; an application can declare a root-package `@global_allocator`. `with_allocator` forms select a capability explicitly. `SystemAllocator` and local fixed-buffer/arena allocators exist; allocator pools are not implied. Under `--no-gc`, the runtime default is system-backed and default constructors remain usable; explicitly selecting `GcAllocator` is rejected. Consult [Phase 50 §5.11](../docs/plans/phase-50-core-standard-library.md) and [allocator delivery](../docs/status/no-gc-allocators-delivery.md) for lifetime and remap limits.

Collection-owned elements follow their `Drop` obligations. `for write v of array` is implemented through `iter_mut`; it is no longer necessary to teach mutable iteration only through `slice_mut()`. Evidence: [mutable array iteration](../tests/layers/for_write_array_iter_mut.tn), [system allocator](../tests/storage/allocator_system.tn), [arena release](../tests/no_gc/arena_release.tn).

The [Phase 60 codecs](../docs/plans/phase-60-text-encodings.md) are strict by default.
Choose a named lossy decoder, such as `Utf8LossyDecoder.new()` or `Utf16Decoder.be_lossy()`,
to emit U+FFFD for malformed input. Its `replacements()` count excludes U+FFFD already
present in the source text. Use `core.encoding.sniff_bom` to inspect a prefix,
`BomDecoder.new(fallback)` to recognize and consume a Unicode BOM, or
`Utf8BomDecoder.new()` to accept only the optional UTF-8 signature. Unicode encoders
also have named BOM constructors. Base64URL uses the unpadded canonical form by
default. The padded and either-padding readers are separate constructors.

### Editing and ordering dynamic arrays

For sorted keys use `alloc.collections.OrderedMap<K,V>` or `OrderedSet<T>`.
Both require `Comparable`. `insert` returns whether the key was new.
Replacing a map value releases the old value. Lookup by key uses binary
search. Insertion and removal shift up to O(n) elements. Traverse ascending
indices with `map.entry(i)` or `set.get(i)` and look up values with `map.get(key)`.

Use `iter()` for all entries and `range(start, end)` for keys in the half-open
interval [start, end). Empty and reversed intervals yield nothing. Items are
borrowed in ascending order. Finish using the iterator and its items before
changing the collection. Both `lower_bound(key)` (first key >= key) and
`upper_bound(key)` (first key > key) return a zero-based index or `len()`.
A range costs O(log n + k) for k results and needs no allocation.

```tn
import alloc.collections as c;

function main(): void {
    let scores = c.OrderedMap<i32, i32>.new();
    scores.insert(3, 30);
    scores.insert(1, 10);
    for entry of scores.range(1, 3) { print(entry.value); } // 10
    scores.remove(1);
}
```

```tn
import alloc.array;

function main(): void {
    let write a = array.Array<i32>.new();
    a.push(8);
    a.push(3);
    match (a.insert(1, 3)) {
        Ok(_) => {},
        Err(value) => { print(value); return; },
    }
    a.sort(); // [3, 3, 8]
    match (a.binary_search(3)) {
        Ok(first) => { print(first); }, // 0
        Err(at) => { print(at); },
    }
}
```

| Method | Result and behavior | Cost |
| --- | --- | --- |
| `insert(index, value)` | Moves the value before the index. Appending at `len()` is valid. Returns `Ok(())` or `Err(value)` for an invalid index. Growth follows `push`. | O(n) worst case |
| `remove(index)` | Transfers the removed element as `T?` and preserves order. Returns `none` out of range. | O(n) |
| `swap_remove(index)` | Transfers the removed element as `T?` and fills the gap with the last element. Returns `none` out of range. | O(1) |
| `swap(a, b)` | Returns `false` if either index is invalid. Equal valid indices succeed. | O(1) |
| `truncate(n)` | Drops elements beyond the first `n` and keeps capacity. Larger lengths have no effect. | O(removed count) |
| `reverse()` | Reverses the live elements in place. | O(n) |
| `sort()` | Sorts in place in ascending order using heapsort. Ties may change order. | O(n log n) |
| `binary_search(key)` | On ascending data returns `Ok(first_equal_index)` or `Err(insertion_index)`, including `Err(0)` for an empty array. | O(log n) |
| `stable_sort()` and `stable_sort_by(compare)` | Preserve tie order. Already ordered input returns in O(n) without allocation. | O(n log n) comparisons. From 256 items use two index runs and O(n) moves. Small arrays or unavailable workspace use binary insertion with O(n²) moves. |
| `sort_by(compare)` | Sorts in place using a custom order. Ties may change order. | O(n log n) |
| `binary_search_by(key, compare)` | Returns the first equal index or the insertion position in that order. | O(log n) |

Indices and lengths use `usize`. Both searches borrow the array and key.
Finish using borrowed views before editing. None of these operations requires
`Copyable`. Only `sort` and `binary_search` require `core.cmp.Comparable`.
Both algorithms use constant auxiliary storage. Supply a consistent total
order, including a policy for any floating-point NaNs.

Use the same comparator for both calls. It borrows two elements synchronously
and returns `core.cmp.Ordering`. For example, to order records by descending
score, import `alloc.array` and `core.cmp` and use the following calls.

```tn
let descending = (read a: Item, read b: Item) => b.score.compare(a.score);
items.sort_by(descending);
let position = items.binary_search_by(key, descending);
```

## 9.5 `std` (the hosted layer)

| Task | Start here |
| --- | --- |
| Read or write a standard stream | Import `std.stdio` and use `ctx.stdio.stdin()`, `stdout()` or `stderr()`. `std.io` is reserved. |
| Reuse connections or configure HTTPS | [Managed HTTP client](#http-client-quick-start) with `std.net.http.Client.builder(ctx.net)`. Import `std.net.http.tls.ClientSecurity` to enable `.tls(...)`. |
| Wait with a time budget | `time.Deadline.after(time.Duration.from_secs(5))`. Pass that deadline through each step. |
| Read CSV into structs | [Typed CSV input](#typed-csv-input-and-output) with `csv.decoder<T>(options)`. |
| Handle channel closure | [Bounded channels](#bounded-channels) with `send_or_closed` and `receive_or_closed`. |

```tn
import std.context;
import std.stdio;

function main(ctx: std.context.ProcessContext): i32 {
    let out = ctx.stdio.stdout();
    let bytes: [u8] = [79, 75, 10];
    let sent = try out.write_bytes(bytes) else { return 1; };
    if (sent != bytes.len()) { return 2; }
    let flushed = try out.flush() else { return 3; };
    return 0;
}
```

**Time units.** Import `std.time as time`. `Duration.from_secs(5)` and
`Duration.from_millis(5000)` represent the same interval as `Duration(5000000000)`
in nanoseconds. Both named constructors accept `u64` and saturate at the maximum
`u64` nanosecond count. For user input, `try_from_secs` and `try_from_millis`
return `none` on overflow. Zero is valid and produces an immediately expired
deadline. Use `Deadline.never()` for an unbounded wait.

**Choosing a variant.** Read the signature for ownership and error types.
These examples illustrate distinctions that affect the caller.

| Example | Contract |
| --- | --- |
| `json.parse_slice(view)`, `http.get_view(...)` | Borrow existing text for input. The result may still allocate. |
| `text.grapheme_indices_owned(move value)` | Transfer the input to keep it alive for iteration. |
| `json.stringify_into(write out, value)` | Append to caller storage. Reuse capacity by clearing the buffer between independent documents. |
| `send_async(token)` | Await the operation and use async methods on the response body. |
| `connect_host_happy_async_cancellable` | Await a connection attempt with explicit cancellation and deadline. The sync counterpart is `connect_host_happy_cancellable`. |


| Module | Current surface and limits |
|---|---|
| `std.context` | `ProcessContext`, a bootstrap bundle of explicit authority. Pass narrower capabilities to subsystems; `tn lint context` warns about exported context-taking functions (`W5101`) |
| `std.env` | Process-start environment capture. `args`, `var`, `vars`, `current_dir` are lossy UTF-8; `_os` variants preserve OS values in `Path` form |
| `std.stdio` | Standard-stream provider surface; use its bootstrap-provided handles with the shared `core.io` protocols |
| `std.fs` | `FileSystemAuthority`, confined `Dir`/`File` capabilities, `open_root`, `open_project_root`, `open_scope`, opening intent `Mode`, metadata, directory operations and one-shot file helpers on Windows/Linux |
| `std.process` | `ProcessAuthority`, `Command`, stream policy, `ChildProcess`, `ExitStatus`, bounded duplex capture, `Pipeline`, `run_piped` and `try_wait` on Windows/Linux |
| `std.time` | Implemented monotonic `Instant.now`, `since`, `elapsed`, saturating `Duration` operations and `bench`; the wall clock is `std.date.now`; sleep remains deferred |
| `std.date` | Calendar time (Phase 58): `Timestamp`, `Date`, `DateTime`; date-fns-style arithmetic, differences, boundaries and comparison; LDML and ISO 8601 `format`/`parse_*`; IANA zones (tzdb 2026f embedded) with `zone`, `to_zoned`, `from_zoned_with`; ambient `now()` and `local_zone()` |
| `std.text` | Unicode text foundations (Phase 59): `scalar`/`from_scalar`, iteration by scalar with `chars`/`char_indices`/`scalar_count`, one-scalar UTF-8 with `decode_utf8`/`push_char`, the `ascii_*` family, and UCD 18.0.0 properties (`general_category`, `is_alphabetic`, `is_whitespace`, `is_uppercase`, `is_lowercase`, `digit_value`, simple `to_upper`/`to_lower`/`to_title`/`fold_case`) |
| `std.regex` | Compiled UTF-8 patterns, search, replacement, splitting, captures and Unicode property classes |
| `std.json` | Owned JSON values, UTF-8 parsing with position errors, and compact serialization |
| `std.toml` | TOML parsing and serialization of an owned tree |
| `std.yaml` | YAML documents with owned scalars, sequences and mappings |
| `std.locale` | Numbers, dates, relative time, durations, lists, plural rules and collation for seven regional presets |
| `std.math` | Integer arithmetic and bits, float constants and classification, rounding, powers, exponentials, logarithms, inverse trigonometry, geometry, interpolation and approximate equality |
| `std.rand` | Reproducible seeded streams and operating system randomness |
| `std.log` | Filtered text and JSON Lines logging with typed fields and synchronized destinations |
| `std.tracing` | Explicit span contexts, monotonic durations and correlation fields for `std.log` |
| `std.metrics` | Local counters, gauges and histograms with configurable bounds |
| `std.csv` | Whole-input and incremental UTF-8 CSV, delimiters, header and width checks |
| `std.sync` | `Mutex`, `RwLock`, `Shared<T,Policy>`, `Channel<T>`, `Barrier`, `Semaphore`; blocking requires concurrent participants |
| `std.thread` | `JoinHandle` shape; not a complete general host-thread creation API |
| `std.testing` | Harness-provided `TestEnv`: confined per-test scratch and package directories |
| `std.dynlib` | Public ABI loader, `Library`, `LoadError`, typed `bind<F>` / `load<Api>`; see [08](08-public-abi.md) |
| `std.io` | Placeholder; standard streams live in `std.stdio` |
| `std.net` | Explicit `ProcessContext.net` authority; blocking and Task-based TCP/UDP, readiness, socket options, split halves, graceful close and bounded system name resolution on Windows/Linux |
| `std.net.http` | HTTP/2 client and router over TLS, HTTP/1.1 client/server streaming and WebSocket messages over blocking or Task-based transports |

Networking starts with `ctx.net.listen`, `connect`, `udp_bind` or `resolve`. Numeric endpoints use `SocketAddr`; resolution returns all usable addresses with the requested port. Deadline and cancellation forms use `std.time.Deadline` and `core.cancellation.CancelToken`. A timeout abandons an active system lookup without stopping it: the process-wide resolver retains that slot, with at most four workers and sixteen queued requests.

`TcpStream` implements the byte I/O protocols. Consuming `split()` returns a `TcpSplit` carrier: `take_reader()` and `take_writer()` each return their half once; dropping the carrier releases untaken halves. The halves support `alloc.io` adapters and may be transferred, but cannot be shared for concurrent same-direction calls. Dropping the writer sends FIN; the reader can continue draining. `close_gracefully(deadline)` consumes an unsplit stream, shuts down writes, drains until EOF or the deadline, and always closes. UDP preserves datagram boundaries: truncation consumes the packet and returns `MessageTooLarge`; an empty datagram is valid. See [Phase 51 §2.25–2.28](../docs/plans/phase-51-os-filesystem-process-library.md#P51.2.25.u1) and [network delivery](../docs/status/net-n3-n5-delivery.md) for contracts and evidence. These APIs use LLVM; the frozen C backend rejects network references with E9003.

The explicit `resolve_dns`, `resolve_dns_until` and `resolve_dns_cancellable` family uses pinned c-ares for cancellable DNS A/AAAA queries. Its cold Task forms are `resolve_dns_async`, `resolve_dns_async_until` and `resolve_dns_async_cancellable`, with the same arguments and result as system resolution. Names must be ASCII/A-label DNS names (labels of 1–63 letters, digits or interior hyphens; at most 253 characters before an optional final dot), or unscoped numeric IPv4/IPv6 addresses. Names are absolute even without the final dot: this family does not consult hosts/NSS, search suffixes or sorting probes. DNS authority is required; returned addresses grant no connection permission.

Cancellation, deadline expiry and disposal of a started DNS Task request teardown of its private query channel, including local retransmission, independently of server replies. This does not revoke packets already sent or server work. Both resolver families share four workers and sixteen queue slots. Invalid names return `InvalidInput`, no usable addresses return `AddressNotAvailable`, cancellation returns `Cancelled`, and expiry returns `TimedOut`; an already-cancelled token wins over an expired deadline at stop points. Other provider errors are `Other` with the captured c-ares code (allocation failure uses `ENOMEM`). The new family requires its offline provider at build/link time and never falls back to system resolution. Existing `resolve*` calls retain system resolver behavior and active-result abandonment. See [DNS cancellation](../docs/design/net-dns-cancellation-design.md).

`TcpStream` also implements `std.net.Transport<NetError>`. Delegate a reduced capability with `NetRestrictions.new()`, explicit operation/endpoint/port grants and `ctx.net.restrict(rules)`: restrictions intersect with every ancestor; DNS never grants a connection destination, and UDP retains its send policy. See [Transport and authority](../docs/design/net-transport-authority-design.md) and the separate [TLS contract](../docs/plans/net-tls-specification.md).

`std.net.tls` layers blocking TLS1.3 over that transport. Supply `TrustStore` or `ServerIdentity`, an explicit `VerificationTime.from_unix_seconds(...)`, DNS identity/SNI and ALPN when constructing `TlsClientConfig` or `TlsServerConfig`. `handshake_client`/`handshake_server` consume the transport and borrow the checked configuration; `_until` and `_cancellable` forms preserve the absolute deadline/token. The resulting stream implements Reader, Writer, Flush and Transport. Verification uses the supplied time before building the certificate chain, with explicit roots. Install the [offline provider bundle and native build tools](../third_party/tls/README.md) for native linking. Current acceptance evidence is in the [TLS delivery record](../docs/status/net-tls-implementation.md).

The asynchronous families use `connect_async`, `accept_async`, `read_async`, `write_async`, `send_to_async`, `recv_from_async`, `resolve_async` and `close_gracefully_async`, with `_until` and `_cancellable` forms where the operation waits. Calls construct cold `core.task.Task` values: execute them with `await` or `spawn` inside `task_scope`. A suspended operation keeps its socket, token and buffer loans until completion or Task disposal. Split reader/writer halves allow independent duplex tasks; calls that conflict on the same half remain rejected.

`readiness_async(Interest.Readable)` and its deadline/token forms return `Readiness { readable, writable }` hints. Retry the actual operation after readiness; another operation may consume the readiness first. Waiting parks the task on native events on Windows or `poll` on Linux, while sibling tasks continue on the same executor thread. DNS admission and completion use the existing four-worker/sixteen-queued-request pool; abandoning an active lookup releases the caller without canceling the system lookup.

Generic async byte transports implement the three `AsyncTransport<E>` Task slots: `read_async_cancellable`, `write_async_cancellable` and `shutdown_write_async_cancellable`. TLS `handshake_client_async`/`handshake_server_async` consume such a transport and return `AsyncTlsStream<T, E>`; deadline/token forms and async read/write/shutdown follow the same naming. The blocking and async streams share the TLS protocol driver. Configuration still supplies the application verification time and explicit roots. Dropping a started, pending TLS operation makes its stream terminal, since ciphertext may already have advanced; dropping an unstarted cold task leaves the stream usable. See the [async/events contract](../docs/design/net-async-events-design.md) and [implementation evidence](../docs/status/net-async-events.md).

#### HTTP client quick start

Start with a managed client for repeated requests. It shares configuration and
pools by origin. Use `std.net.http` in new imports. `std.http` is a compatibility
path. For HTTPS, [add explicit trust settings](#automatic-pooling-and-https).
Use `Client.new(ctx.net)` when managing individual exchanges or pools yourself.

```tn
import alloc.array;
import core.cancellation as cancel;
import std.context;
import std.net.http as http;
import std.time as time;

function main(ctx: std.context.ProcessContext): i32 {
    let client = try http.Client.builder(ctx.net).timeout(time.Duration.from_secs(5))
        .build() else { return 1; };
    let token = cancel.CancelToken.new();
    let response = try client.get("http://127.0.0.1:8080/health").send(token)
        else { return 2; };
    let bytes = try response.read_all(1048576) else { return 3; };
    if (response.status() != 200 || bytes.len() == 0) { return 4; }
    return 0;
}
```

Read the body to completion to allow connection reuse. For async I/O use
`try await ...send_async(token)` and `try await response.read_all(limit)`.

#### Single request with an explicit deadline

For a single GET, pass an absolute HTTP URL, a cancellation token and a deadline.
This example accepts up to 1 MiB of response bytes and checks the HTTP status.

```tn
import alloc.array as arrays;
import core.cancellation as cancel;
import std.context;
import std.net.http as http;
import std.time as time;

function main(ctx: std.context.ProcessContext): i32 {
    let token = cancel.CancelToken.new();
    let deadline = time.Deadline.after(time.Duration.from_secs(5));
    let response = try http.get(ctx.net, "http://127.0.0.1:8080/health", token, deadline) else { return 1; };
    if (response.status() != 200) { return 2; }
    let bytes = try response.read_all(1048576) else { return 3; };
    if (bytes.len() == 0) { return 4; }
    return 0;
}
```

For async code, use `try await http.get_async(...)` and `try await response.read_all(limit)`.
For a runtime `String`, pass `text.as_slice()` to `get_view` or `get_view_async`.
These shortcuts use a 16 KiB header limit and return the first response, including
redirects and error statuses. Invalid URLs and other schemes return `InvalidRequest`.
Use `Url.parse` for specific URL errors, `request_url_headers` for custom headers
or limits, and `std.net.http.tls.request` for HTTPS with explicit trust settings.

`read_all(limit)` collects the remaining body into an `Array<u8>` under the original
deadline and cancellation token. It accepts exactly `limit` bytes. An extra byte
returns `BodyLimit` and makes the exchange terminal. Use `read_body` for streaming.

#### Automatic pooling and HTTPS

Use `http.Client.builder(ctx.net)` for a reusable client. The builder accepts
a default timeout, ordered default headers, a header limit and a connection
limit per pool. Calling `build()` directly creates an HTTP client. For both HTTP
and HTTPS, import `ClientSecurity` and pass the TLS settings once.

`ClientTls.configure(move roots, when)` requires the trust store and verification
time policy. It defaults to no client identity and enabled session resumption.
For mutual TLS, chain `.client_identity(move identity)`. To disable resumption,
chain `.session_resumption(.Disabled)`. Both settings apply to sync and async
requests. The existing `ClientTls.new(roots, when, identity, resume)` is retained.

```tn
import core.cancellation as cancel;
import std.context;
import std.net.http as http;
import std.net.http.tls as https;
import std.net.http.tls.ClientSecurity;
import std.net.tls as tls;
import std.time as time;

function fetch(ctx: std.context.ProcessContext, move roots: tls.TrustStore): i32 {
    let settings = https.ClientTls.configure(move roots, tls.VerificationTime.system_clock());
    let client = try http.Client.builder(ctx.net)
        .tls(move settings)
        .timeout(time.Duration.from_secs(5))
        .pool_size(8)
        .header("Accept", "application/json")
        .build() else { return 1; };

    let token = cancel.CancelToken.new();
    let response = try await client.get("https://example.org/items")
        .send_async(token) else { return 2; };
    if (response.status() != 200) { return 3; }
    let items = try await response.json() else { return 4; };
    return 0;
}
```

Use `send(token)` and synchronous body methods for blocking I/O. The URL
selects TCP or TLS. HTTPS requires explicit trust settings. The client binds
the TLS identity and ALPN negotiation to each HTTPS origin. Request methods,
headers, uploads, JSON and per-request timeouts work in both modes.

For direct HTTPS requests, including file and multipart uploads, the managed
client offers `h2` and `http/1.1` through ALPN. Call `reply.is_http2()` on
the secure response to inspect the result. An HTTP/1.1 selection uses the
negotiated socket for the first request and the existing HTTP/1.1 pool
afterwards. Cleartext, proxies, WebSockets and the
low-level HTTP/1.1 pools keep their existing protocol. Cleartext HTTP/2 (h2c) is unsupported.

Blocking and async requests share one HTTP/2 session per origin and header
limit. Each session admits 64 active streams and up to 64 additional callers
waiting for a slot. Further callers receive ResourceLimit. The peer's lower
concurrency limit still governs transmission. Closing or cancelling a stream
releases its slot even if the response object remains alive. Consume or drop
unfinished responses so other requests can progress. Queued calls keep the
original deadline and cancellation token.

After GOAWAY, new requests use a new session. Accepted streams can finish on
the old one. The client retries once per dispatch on REFUSED_STREAM, including
streams above the GOAWAY last-stream ID, before a response starts. This
protocol retry is independent of the application retry budget. An ambiguous
reset does not trigger replay. File and multipart requests restart at byte
zero on a protocol retry. Keep the open files unchanged until sending finishes.

For both send modes, HTTP/2 requests another block only when the connection
and stream have send credit. Each block holds at most 16 KiB. File reads
run outside the connection lock, under the original deadline and cancellation
token. A complete early response (for example, 413) stops the upload.
The client computes Content-Length from the file sizes and multipart headers.
An unexpected end of file fails the request.

The client disables push, uses HPACK and charges decoded header
names and values plus 32 bytes per field against the configured limit.
Each stream buffers up to 65,535 bytes of DATA. Reading returns stream
credit independently of connection credit. A request retains its original
deadline and cancellation token through body reads. Dropping an unfinished
response resets its stream. Network progress is driven by send and read
calls, with no background reader. Both client modes wait on socket readiness
and notifications from other streams. A concurrent request for the same
origin waits for the ongoing protocol negotiation to finish or fail.
A caller that advances the shared TLS session wakes other readers so they
can check for buffered data without waiting for another network packet.

For HTTP/1.1 each client maintains separate sync and async pools keyed by normalized
origin and parser header limit. Each directory retains up to 64 entries and
can replace an idle entry when full. A pool allows 8 connections by default
(1–1024), 4096 waiters, 30 seconds idle time and a 5 minute connection
lifetime. One cancellation token and deadline cover queueing through body I/O.

Responses expose `status()`, `headers()`, `read_body`, `read_all(limit)`, `json()`
and `json_limit(limit)`. Finishing a body automatically releases its connection.
Bodyless responses release it on receipt. Status and headers remain available.
Dropping an unfinished response discards the connection and releases capacity.
For manual reservation, explicit return and shared pool budgets, use the
low-level client below.

#### Redirects, retries and compressed responses

Configure the managed HTTP or HTTPS client before calling `build()`.

```tn
let client = try http.Client.builder(ctx.net)
    .max_redirects(5)
    .retry(2, time.Duration.from_millis(100))
    .decompress(true)
    .build() else { return 1; };
```

Both send modes use one deadline and cancellation token across all attempts,
including pool waits, backoff and body reads. Low-level requests retain wire
semantics. The managed defaults are ten redirects, zero retries and automatic
decoding. Set the corresponding count to zero to disable following or retrying.

* Redirects accept relative locations and detect cycles. The maximum is 32.
  A 303 changes the method to GET except for HEAD. A 301 or 302 changes POST to
  GET. A 307 or 308 preserves the buffered request body. Crossing origins drops
  caller headers for the remainder of the chain. Clients with a TLS identity
  refuse cross-origin redirects. Only TLS-enabled clients may upgrade HTTP to
  HTTPS. Downgrades are rejected.
* Retry takes up to 16 additional attempts across the chain. Its initial delay
  doubles up to 30 seconds. GET, HEAD, OPTIONS, PUT and DELETE can retry on
  408, 502, 503 and 504 without Retry-After or selected transient network
  failures before a response. A returned response is never replayed on a body
  error. POST and PATCH are never retried.
* The client advertises gzip and deflate unless the caller supplied
  Accept-Encoding or Range. A single gzip or zlib-wrapped deflate coding is
  decoded incrementally after HTTP framing. Other or stacked codings pass
  through. Header snapshots describe the original wire bytes. Limits on
  `read_all` and `json_limit` apply to decoded bytes. Read through EOF to
  validate the checksum and allow connection reuse. Use `decompress(false)`
  for the original encoded body.

#### Forward proxies and conditional GET

Configure a forward proxy on the managed builder before calling `.tls(...)`.
For example, this client uses an HTTP proxy for HTTP origins.

```tn
let proxy = http.Proxy.http("http://127.0.0.1:3128").auth("Bearer example");
let client = try http.Client.builder(ctx.net).proxy(proxy).build() else { return 1; };
let result = try http.cached_get(write client, "http://example.test/data", 65536, token)
    else { return 2; };
```

Use `.proxy(proxy)` for a plaintext proxy. For an encrypted hop configure
`.tls(move origin_settings).proxy_tls(proxy, move proxy_settings)` with an
HTTPS proxy endpoint. Each hop verifies its own TLS identity. The client
pools connections to the TLS proxy per destination origin, separately for
sync and async requests. A completed reusable response returns its session
to the pool. Dropping an unread body discards the connection. Waiting for
a slot and retrying CONNECT share the request deadline and cancellation token. HTTP uses absolute-form and HTTPS
uses CONNECT followed by TLS to the origin. Both endpoints must pass network
policy. Restricted clients require numeric origin addresses.

Use `.auth("Basic ...")` for preemptive credentials or `.challenge("Bearer ...")`
to wait for a 407 advertising the configured scheme. Supply the complete
authorization value. The client retries authentication once and reconnects
for a challenged CONNECT. Credentials belong to the proxy request only.
Use a trusted hop and avoid sending secrets over plaintext.

`cached_get` and `cached_get_async` buffer up to the caller's body limit.
Use `cached_get_with` or `cached_get_with_async` with a header array between
URL and limit to select variants. Use the equivalent functions in
`std.net.http.tls` for TLS-enabled clients. The private LRU cache defaults
to 16 entries. A hit promotes just the matching variant without extending
its freshness. Promotion and eviction update a constant number of links.
Lookup uses a URL index and a variant index. For a fixed set of Vary names,
lookup takes constant time on average in the number of entries. Different
Vary layouts for one URL require separate probes. Hash collisions are
resolved by comparing the URL and the selected request headers. Cached
responses share immutable body bytes and parsed headers. Holding a response
after eviction keeps those buffers alive. A snapshot returned by `headers()`
retains just the headers. Revalidation can replace metadata without changing
earlier snapshots. Fresh exact hits skip request encoding when there is no
cookie jar and the request uses only defaults (`cached_get`) or only
caller-supplied headers (`cached_get_with`). These synchronous hits reuse
the cached buffers without heap allocation. Reuse the caller's header
array to avoid allocating it on each call. Changed headers still go through
wire validation. Set `.cache_size(n)` before
`.tls(...)` with 1 to 1024 entries. Call
`client.clear_cache()` to evict all entries. Freshness uses max-age or
Expires, Date and Age. A fresh hit sets `from_cache()`. Stale entries
with ETag or Last-Modified use conditional GET. A 304 merges metadata,
reuses the body and sets `revalidated()`. Read the bytes with `body()`.
Vary matches request headers, including repeated values and missing fields.
`Vary: *`, no-store, Set-Cookie, Content-Range and encoded responses prevent
storage. Cookie jars, credentials, ranges and caller-supplied conditions
bypass reuse. Mutations invalidate the client's cache.
Ordinary `send` remains streaming.
Explicit conditions also work through `.header("If-None-Match", ...)`
and return the original response including 304.

#### Session cookies and streaming uploads

The managed client accepts an optional in-memory `CookieJar`. Pass the same
jar to multiple builders to share a session. Dropping the original handle
does not invalidate a client. `jar.clear()` clears all shared copies.

```tn
let jar = try http.CookieJar.new() else { return 1; };
let client = try http.Client.builder(ctx.net).cookie_jar(jar).build()
    else { return 2; };
let file = try root.open_read("report.csv") else { return 3; };
let form = http.Multipart.new()
    .text("title", "Weekly report")
    .file("report", "report.csv", "text/csv", move file);
let response = try await client.post("http://localhost:8080/reports")
    .multipart(move form).send_async(token) else { return 4; };
```

Here `root` is an authorized filesystem root. For a raw file body use
`client.put(url).file(move file).send(token)`. Both forms support `send`
and `send_async` and consume an open regular `std.fs.File`. Use a fresh
file handle for another request. Name, filename and media type must not
contain control characters. Multipart writes its own Content-Type and
random boundary. Supplying another Content-Type is an error.

The client computes Content-Length from open file lengths and multipart
metadata. Reads start at offset zero and use a 64 KiB buffer. Replays use
the same handles and original lengths. Keep files unchanged until the
request completes. Short files fail with `BodyLengthMismatch`. Reads run
on a worker on Windows and Linux. Cancelling a wait releases the caller
even if a native read is still completing. The worker owns its handle
and buffer. The original deadline covers each read and network write.

The jar stores up to 128 cookies of up to 4096 bytes each. Responses update
it before redirects and retries. An explicit Cookie header overrides jar
selection. Cookies match the exact host and path prefix at a path boundary.
A Domain attribute must match the host exactly. Parent-domain sharing is
unsupported. Secure cookies require HTTPS. Max-Age takes precedence over
Expires (IMF-fixdate). This client has no browser script or navigation
context and does not enforce browser SameSite behavior. Use separate jars
for unrelated sessions.

#### Building a request

`Client.new(ctx.net)` retains a clone of the network authority. Reuse the client
for multiple requests. Each call creates a single-use `RequestBuilder`.
`send` and `send_async` open a new HTTP connection. For persistent requests
create a pool once per origin as shown below.

```tn
import core.cancellation as cancel;
import std.context;
import std.json as json;
import std.net.http as http;
import std.time as time;

function main(ctx: std.context.ProcessContext): i32 {
    let client = try http.Client.new(ctx.net) else { return 1; };
    let token = cancel.CancelToken.new();
    let item = try json.parse("{\"id\":42}") else { return 2; };
    let response = try await client.post("http://127.0.0.1:8080/items")
        .header("Accept", "application/json")
        .timeout(time.Duration.from_secs(5))
        .json(item)
        .send_async(token) else { return 3; };
    if (response.status() != 201) { return 4; }
    let result = try await response.json() else { return 5; };
    match (result) { .Object(_) => { return 0; }, _ => { return 6; }, }
}
```

For blocking I/O use `.send(token)` and `try response.json()` without `await`.
Choose `get`, `post`, `put`, `patch` or `delete` for literal URLs. For a runtime
URL, use `client.request_view("PUT", url.as_slice())` with `alloc.string` imported.

- `client.set_timeout(span)` sets the default for future builders (initially 30 seconds).
  `.timeout(span)` overrides it for one request. The budget starts when send runs
  and covers DNS, connect, upload, response headers and body I/O. The same token
  cancels these operations. Request construction and JSON conversion are synchronous.
- `.header(name, value)` appends a field in order. The HTTP encoder validates
  reserved names and values. `.header_limit(bytes)` overrides the 16 KiB limit.
- `.body(bytes)` copies a byte slice, `.text(value)` sends a string and `.json(value)`
  serializes a `JsonValue`. The last body wins. JSON supplies `Content-Type: application/json`
  unless an explicit content type is present. The encoder sets Content-Length,
  including zero for an explicit empty body. GET rejects a body. A serialization
  failure surfaces as `InvalidRequest` on send. Use `request_url_upload` for streaming.
- `response.json()` parses up to 1 MiB of remaining response data. `json_limit(bytes)`
  chooses another bound. `JsonBodyError.Http` carries the read error, including
  `BodyLimit`. `JsonBodyError.Parse` carries the JSON error with offset, line and column.
  Check `status()` separately, including when handling a JSON error response.

#### HTTPS and connection reuse with the builder

Import `std.net.http.tls as https`, `std.net.http.tls.ClientHttps` and
`std.net.http.tls.RequestHttps` to enable the TLS methods. Create `ClientTls`
once from a trust store, verification time, optional client identity and session
resumption preference. For one exchange, use `send_https(settings, token)` or
`await builder.send_https_async(settings, token)`. Both return a streaming response.

For repeated exchanges, bind the settings to a pool. The following example assumes
`client`, `roots`, `when` and `token` are available and the endpoint returns 204.

```tn
let settings = https.ClientTls.configure(move roots, when);
let url = try http.Url.parse("https://example.org/items/42") else { return 1; };
let limits = http.PoolOptions(4, 16384, time.Duration.from_secs(30), time.Duration.from_secs(300));
let pool = try client.https_pool_async(url, limits, settings) else { return 2; };
if (!pool.enable_wait_queue(16)) { return 3; }
let lease = try await client.delete("https://example.org/items/42")
    .send_https_pooled_async(pool, token) else { return 4; };
let cached = try https.return_pool_async(pool, move lease) else { return 5; };
```

| Transport | Create on client | Send on builder | Return consumed lease |
| --- | --- | --- | --- |
| HTTP | `pool(url, limits)` | `send_pooled(pool, token)` | `http.return_client(pool, move lease)` |
| HTTPS | `https_pool(url, limits, settings)` | `send_https_pooled(pool, token)` | `https.return_pool(pool, move lease)` |

Append `_async` to all three names for async transports. Only the send and body
I/O require `await`. Read the response with the existing `pooled_status`,
`pooled_headers` and `pooled_read_body` helpers before returning the lease.
Dropping a lease discards the connection. Return caches only reusable exchanges.
The pool fixes the network authority, origin and header limit. An explicit
`header_limit` must equal the pool limit. Enable the wait queue before first use
to wait when full. One deadline and cancellation token cover admission, DNS,
connect, TLS handshake, upload, headers and body reads.

#### HTTP transports and streaming

`std.net.http.request` and `request_async` connect through a supplied
`NetAuthority` to a numeric `SocketAddr`. Pass the Host authority and
origin-form target separately, including the port in Host when needed.
Use `send` or `send_async` to consume an already connected
`Transport<E>` or `AsyncTransport<E>`, including a negotiated HTTP/1.1 TLS
stream. Every operation uses the supplied absolute `Deadline` and a retained
reference to the same cancellation token, from connect through the final
body read.

The response exposes `status()` and `header_bytes()`, which returns the final
status line and header fields as raw bytes. `read_body(write buffer)` streams
into the caller's slice and returns zero at EOF for a nonempty buffer.
It handles Content-Length, chunked transfer, and closure-delimited bodies.
Up to 32 informational responses are skipped before the final response. Trailers are validated and exposed separately after the body is complete.
The header limit applies to outbound headers and cumulatively to inbound
response heads and trailers. Each response owns a single connection, and a
protocol or transport error leaves the body terminal.

Use `request_upload` or `request_upload_async` with `Method.Post` or
`Method.Put`. The corresponding `begin_upload` functions take a connected
transport. Pass an `Array<Header>` and either `BodyLength.Known(bytes)` or
`BodyLength.Chunked`. Each `write_body` sends the supplied slice under the
original request deadline. `finish_upload` completes framing and reads the
response head. Then use `status`, `header_bytes`, and `read_body`.
Await those upload and body operations on the asynchronous response.
A known length must match exactly. Empty writes leave the upload open.

`body_state()` reports the incoming body on a request or response. `Pending`
means the exchange is waiting for a head or for the server to send Continue.
`Open` means the reader can consume the body, and `Complete` means the parser
has reached the message boundary, including any trailers. An empty output slice
can return zero while the body is still open. On the server, beginning a final
response while the request body is unread makes that body `Abandoned`.
An exchange error before the inbound body reaches a terminal state reports
`Failed`. A later outbound error preserves `Complete` or `Abandoned`.

Use `request_headers` and `send_headers`, or their `_async` forms, to add
headers to GET and HEAD. Header order and duplicates are preserved for
ordinary fields. The client owns `Host`, `Connection` and body framing.
Reserved names and invalid header syntax produce `InvalidRequest`.
The configured limit includes custom fields. An interrupted transport
write makes the exchange terminal.

`headers()` and `trailers()` expose ordered fields with raw byte values and
case-insensitive `find_from(name, index)`. Trailers become accessible only
after completion of the chunked body. Indexed names and values borrow the
snapshot returned by the accessor. `HeaderFields` preserves every repeated
value separately. Combine values only for fields whose definition allows a
comma-separated list, such as `Accept`, and process each `Set-Cookie`
occurrence separately. See [RFC 9110 §5.3](https://www.rfc-editor.org/rfc/rfc9110.html#section-5.3).
`informational_head(index)` returns the full
wire bytes of an informational response from the same exchange.

Use `request_upload_expect` or `begin_upload_expect` and their `_async`
variants to send `Expect: 100-continue` under the original budget.
`upload_ready()` tells whether the client received permission to write the
body. If a final response arrives first, read it through the ordinary response
methods.

Use `latin9` with the encoding adapters or `Latin9Encoder` and `Latin9Decoder`
for incremental conversion. Byte `0xa4` represents the euro sign. Encoding
the displaced currency sign reports invalid input.

### Regional formatting

`locale.format(.PtBR).measure(1.5, .Kilometer)` returns `Ok("1,5 km")`.
The other units are `Meter`, `Kilogram`, `Liter`, `Celsius` and `Fahrenheit`.
Supply a value in that unit. Formatting leaves its magnitude unchanged.

Use `visit_segments` to process one range at a time. The callback updates
explicit caller state. Return `.Stop` to finish immediately or `.Continue`
to advance. This example measures the first word in UTF-8 bytes.

```tn
import std.locale as locale;

function main(): i32 {
    let br = locale.format(.PtBR);
    let size: usize = 0;
    try br.visit_segments("Olá, mundo!", .Words, write size,
        (write n: usize, span: locale.SegmentRange) => {
            n = span.end - span.start;
            return locale.SegmentAction.Stop;
        }) else (let error) {
            if (error is .Unavailable) { return 2; }
            return 1;
        };
    print(size); // 4
    return 0;
}
```

Switch to `.Sentences` to include sentence boundary whitespace.
`visit_segments_slice` accepts a `StringSlice`. Each range is relative to
that input, with inclusive `start` and exclusive `end`. Use
`input.slice(span.start, span.end)` to read the original bytes. The whole
input must stay available during a visit. No separate chunks are fed.
Empty input produces no calls. The operation closes its ICU iterator on
completion, stop or error. A failed visit may have already updated the state.
Inputs longer than 2,147,483,647 bytes return `TooLong`.

`segments(input, .Sentences)` returns owned strings, retaining boundary
whitespace. `.Words` excludes punctuation and uses ICU dictionaries for
scripts such as Thai. `segments_slice` accepts a UTF-8 view. All four operations
return `SegmentError.Unavailable` without ICU. The portable Unicode word
iterator remains independent of the regional provider.

```tn
import std.locale as locale;
import std.date as dt;

function main(): i32 {
    let br = locale.format(.PtBR);
    let amount = try br.fixed(1234.5, 2) else { return 1; };
    let day = try dt.date(2024, 2, 29) else { return 2; };
    let when = br.full_date(day);
    // amount is "1.234,50" and when is "quinta-feira, 29 de fevereiro de 2024".
    return 0;
}
```

Choose a `Format` enum variant with `locale.format(.PtBR)` or the full spelling
`locale.format(locale.Format.PtBR)`. For a tag supplied by the caller,
`locale.parse(string)` and `locale.parse_slice(StringSlice)` return `Locale?`.
They match the exact tags below with ASCII case folding. Other tags return
`none`. The `tag()` method returns the canonical tag. The process locale
is unchanged.

| Format | Tag | Number | Currency | Short date |
| --- | --- | --- | --- | --- |
| `.PtBR` | pt-BR | `12.345,5` | `R$ 12.345,50` | `29/02/2024` |
| `.PtPT` | pt-PT | `12 345,5` | `12 345,50 €` | `29/02/2024` |
| `.EnUS` | en-US | `12,345.5` | `$12,345.50` | `02/29/2024` |
| `.EnGB` | en-GB | `12,345.5` | `£12,345.50` | `29/02/2024` |
| `.EsES` | es-ES | `12.345,5` | `12.345,50 €` | `29/02/2024` |
| `.DeDE` | de-DE | `12.345,5` | `12.345,50 €` | `29.02.2024` |
| `.FrFR` | fr-FR | `12 345,5` | `12 345,50 €` | `29/02/2024` |

| Operation | `pt-BR` | `en-US` |
| --- | --- | --- |
| `integer(-1234567)` | `-1.234.567` | `-1,234,567` |
| `number(1234.5)` | `1.234,5` | `1,234.5` |
| `fixed(1234.5, 2)` | `1.234,50` | `1,234.50` |
| `date(day)` | `29/02/2024` | `02/29/2024` |
| `long_date(day)` | 29 de fevereiro de 2024 | February 29, 2024 |
| `full_date(day)` | quinta-feira, 29 de fevereiro de 2024 | Thursday, February 29, 2024 |
| `time(value)` | `18:05:07` | `6:05:07 PM` |
| `date_time(value)` | `29/02/2024 18:05:07` | `02/29/2024, 6:05:07 PM` |

`integer(i64)` and `unsigned(u64)` preserve every digit. `without_grouping()`
returns a new formatter with the same decimal separator. `number(f64)` rounds
to three decimal places and trims trailing fractional zeros. `fixed(f64, places)`
keeps exactly the requested number of places, from 0 through 18. Both round the
binary floating-point value and preserve the sign of negative zero. Both return
`Result<String, FormatError>` with `InvalidPrecision`, `NonFinite` or
`ConversionFailed` on error.

`currency(value)` uses two decimal places and the regional currency symbol.
It displays the given amount without exchange-rate conversion. `percent(ratio)`
multiplies by 100 and displays at most two fractional digits. Both accept
`f64` and return `Result<String, FormatError>`. For example, `br.percent(0.125)`
gives `12,5%`. The Portuguese (Portugal) and Spanish presets start grouping
at five digits. Portugal uses U+00A0 for grouping and France uses U+202F.
Space between currency or percent symbols and digits is U+00A0 where present.

```tn
let br = locale.format(.PtBR);
let n = try br.parse_number("1.234,56") else { return 1; };
let line = try br.currency(n) else { return 2; };
let amount = try br.parse_currency_slice(line.as_slice()) else { return 3; };
let ratio = try br.parse_percent("12,5%") else { return 4; };
```

`parse_integer` and `parse_unsigned` accumulate exact `i64` and `u64` values.
`parse_number`, `parse_currency` and `parse_percent` return `f64`. Each method
also has a `_slice` form accepting `StringSlice`. A leading sign is optional,
with minus allowed for signed targets only. Use ASCII digits and the exact
regional separators. Grouping is optional, but every group after the first
must have three digits. `without_grouping()` rejects group separators. The
currency and percent methods require the preset symbol and spacing. Parsing
consumes the whole input, rejects exponents and extra whitespace, and reports
`NumberError.ExpectedDigit`, `InvalidGrouping`, `Unexpected` or `OutOfRange`
with a zero-based UTF-8 byte offset. An offset at the input length denotes EOF.

For locale-aware ordering, `br.compare(left, right)` and `compare_slice`
return `Result<Ordering, CollationError>`. Select a reusable comparison
strength with `br.collation(.Base)` for primary differences, `.Accent` to
also consider accents or `.Variant` (default) to also consider case.
For example, Spanish treats ñ as a separate letter even at primary strength.
Canonical equivalents compare equal. Ordering uses the host ICU collation
data and can vary across versions. A missing provider returns `Unavailable`,
an input longer than `i32.MAX` bytes returns `TooLong` and ICU errors return
`Failed`. Numeric and calendar operations work independently of ICU.

The regional date methods above take a `std.date.Date` or `std.date.DateTime`.
Use `parse_date(input)` and `parse_date_time(input)` to read the corresponding
numeric formats. For example, `03/04/2026` means April 3 in `.PtBR` and
March 4 in `.EnUS`.

To display an instant, use `format_timestamp` for UTC or pass a `dt.Zone`
to `format_in_zone`. The following example continues inside `main` above.

```tn
let instant = try dt.parse_iso_timestamp("2026-01-01T01:02:03Z") else { return 3; };
let zone = try dt.utc_offset(-4) else { return 4; };
let local = try br.format_in_zone(instant, zone, "dd/MM/yyyy HH:mm:ss XXX") else { return 5; };
// local is "31/12/2025 21:02:03 -04:00".
```

`dt.utc_offset(hours)` and `dt.utc_offset_minutes(minutes)` accept fixed
offsets from -23:59 to +23:59. For example, 330 minutes gives +05:30.
Fixed offsets have no daylight saving transitions. Use `dt.zone` for IANA rules.

`format_date`, `format_date_time`, `format_timestamp` and `format_in_zone`
take a final pattern string. Use `HH` for 24-hour time or `hh` with `a` for
12-hour time. `MMMM` and `EEEE` select localized month and weekday names,
while `MMM` and `EEE` use the first three characters (four for French `juin` and `juil`). Quote literal text
as in `"EEEE, d 'de' MMMM 'de' yyyy"`. The functions in `std.date` use English.

Read custom patterns with `parse_date_with(input, pattern)`,
`parse_date_time_with(input, pattern)` and `parse_timestamp_with(input, pattern)`.
The last requires an explicit offset, for example `XXX` for `Z` or `-04:00`.
Parsing checks calendar dates and any supplied weekday. `DateError.Parse`
reports a zero-based byte offset.

#### Relative time, elapsed time, lists and plural rules

The same regional preset supports four more operations. Import `std.time` as
`time` for the duration example.

```tn
import std.locale as locale;
import std.time as time;

function main(): i32 {
    let br = locale.format(.PtBR);
    let ago = try br.relative_time(-2.0, .Day) else { return 1; }; // há 2 dias
    let relative = br.relative_time_format().numeric(.Auto);
    let next = try relative.format(1.0, .Day) else { return 2; }; // amanhã
    let elapsed = time.Duration.from_secs(3723);
    let clock = br.duration_format().style(.Digital);
    let label = clock.format(elapsed); // 1:02:03
    let names = br.list(["Ana", "Bia", "Caio"]); // Ana, Bia e Caio
    let choices = br.list_format().kind(.Disjunction);
    let pair = choices.format(["chá", "café"]); // chá ou café
    let en = locale.format(.EnUS);
    let ordinals = en.plural_rules().kind(.Ordinal);
    let category = ordinals.select_integer(22); // PluralCategory.Two
    return 0;
}
```

All four formatter types are reusable. Changing a setting returns a new value
and leaves the original intact.

| Type | Defaults | Options |
| --- | --- | --- |
| `RelativeTimeFormat` | `.Long`, `.Always` | `style(Style)`, `numeric(RelativeNumeric)` |
| `DurationFormat` | `.Short` | `style(DurationStyle)` |
| `ListFormat` | `.Long`, `.Conjunction` | `style(Style)`, `kind(ListType)` |
| `PluralRules` | `.Cardinal` | `kind(PluralType)` |

- **Relative time.** `relative_time(value, unit)` takes a signed `f64` and a
  `RelativeUnit` of `.Year`, `.Quarter`, `.Month`, `.Week`, `.Day`, `.Hour`,
  `.Minute` or `.Second`. The caller computes the difference. Negative
  values describe the past. `.Auto` uses regional phrases where available
  and falls back to numeric output. Nonfinite values return
  `FormatError.NonFinite`. `Style` selects `.Long`, `.Short` or `.Narrow`.
- **Durations.** `duration(value)` takes a `std.time.Duration` in nanoseconds.
  Days contain 24 hours. Text styles omit zero components except that a zero
  duration prints zero seconds. `.Digital` uses hours, minutes and seconds,
  with a localized decimal separator and up to nine fractional digits.
  Calendar components are explicit. For example, pass
  `locale.duration_parts(elapsed).with_unit(.Month, 2).negative()` to
  `format_parts`. Use `.Year`, `.Month` or `.Week` to set a count. These
  components do not change the elapsed nanoseconds.
- **Lists.** `list(items)` and `ListFormat.format(items)` read `[string]`.
  Choose `.Conjunction`, `.Disjunction` or `.Unit`. Use `format_array` for
  `Array<string>` or `format_strings` for `Array<String>`. Inputs retain
  their original order and contents, including empty items. The empty list
  produces an empty string.
- **Plural rules.** `plural(value)` and `select(value)` return a
  `PluralCategory` enum. Values include `.Zero`, `.One`, `.Two`, `.Few`,
  `.Many` and `.Other`. Individual regions use subsets of these categories.
  Counts use absolute magnitudes. For example, zero is `.One` in `.PtBR`
  and `.Other` in `.PtPT`. Use `select_integer` and `select_unsigned` for
  exact 64-bit counts. `select` and `select_range(start, end)` use the
  same three fractional places as `number`. Nonfinite inputs yield
  `.Other`. The caller supplies the text for each category.

The [generator](../scripts/gen_locale.cjs) records patterns from Node Intl
with ICU 78.3 and CLDR 48.0. Run `node scripts/gen_locale.cjs --check` to
verify them. These four APIs use embedded data without loading the host ICU.
They implement the options above, independently of JavaScript at runtime.

To compare these operations with Node Intl, set `TN_TEST_TN` to the absolute
path of the TypedNative compiler and run `node scripts/test_locale.cjs --matrix`
from the repository root. This checks all seven presets at `-O0` and `-O2`
with and without GC.

### Mathematics

Use `sqrt(9.0)` directly or `math.sqrt(9.0)` after `import std.math;`.
Both spellings refer to the same primitive. The following functions support
both forms.

- `sqrt`, `sin`, `cos`, `tan`, `floor`, `ceil`, `trunc` and `round` require
  floating-point inputs. Use a floating-point literal or explicitly convert
  an integer. Trigonometric angles are in radians.
- `abs`, `min`, `max` and `clamp` also accept integers.
- `dot`, `cross`, `length`, `length_squared`, `normalize`, `normalize_or_zero`
  and `transpose` use the same vector and matrix conventions in either form.

Completion lists overload groups such as `math.round_to`. Type the next
underscore to see explicit variants such as `math.round_to_f32`.

Component operations on `vec` and `simd` evaluate each argument once. Unsigned `abs` is the identity. Signed `abs`
traps on the most negative integer, including in any lane. `round(x)` rounds
ties away from zero and keeps the floating-point type. Use
`try_cast<i32>(round(x))` for a checked integer conversion.

```tn
import std.math;

function main(): void {
    let amount = math.round_to(1.125, 2, .HalfEven);
    println(amount);                                // 1.12
    println(math.round_to(1.125, 2, .HalfAwayFromZero)); // 1.13
    println(math.is_finite(math.PI));                // true
    println(math.signbit(-0.0));                     // true
}
```

`math.round_to(value, places, mode)` accepts `f32` or `f64` and returns the
same type. The explicit overloads are `round_to_f32` and `round_to_f64`.
`places` is a nonnegative `usize`. `math.RoundingMode` has five variants.

| Mode | Rule |
| --- | --- |
| `.HalfEven` | Nearest, with ties going to the even last retained digit |
| `.HalfAwayFromZero` | Nearest, with ties going away from zero |
| `.Floor` | Toward negative infinity |
| `.Ceil` | Toward positive infinity |
| `.Trunc` | Toward zero |

Rounding uses the exact binary input. For example, the `f64` literal `2.675`
is just below the decimal midpoint, so rounding it to two places with
`.HalfEven` gives `2.67`. The result is converted back to the nearest
representable float. Signed zeros, infinities and NaNs pass through. At 46
places for `f32` or 324 for `f64` and above, every input rounds back to
itself. For localized text with a fixed number of digits use `Locale.fixed`.

`is_nan`, `is_infinite`, `is_finite` and `signbit` accept both widths.
`PI`, `TAU`, `E` and `EPSILON` have type `f64`. The `f32` constants are
`PI_F32`, `TAU_F32`, `E_F32` and `F32_EPSILON`. Each of the prefixes
`F32_` and `F64_` provides `MIN` and `MAX` (finite limits), `MIN_POSITIVE`
(smallest positive normal) and `EPSILON` (spacing above one).

#### Powers, exponentials, logarithms and inverse trigonometry

```tn
import std.math;

function main(): void {
    println(math.powi(2.0, -3));   // 0.125
    println(math.cbrt(-27.0));     // -3
    println(math.log2(1024.0));    // 10
    println(math.atan2(1.0, 0.0)); // approximately 1.5708 radians
}
```

All functions in this group have `f32` and `f64` overloads. The result
has the selected width. Use matching float widths for `pow` and `atan2`.
The explicit suffixes `_f32` and `_f64` select a width, for example
`math.pow_f64(base32, exponent64)` widens the base. Use `powi` for
an `i32` exponent, including negative exponents.

| Call | Result and boundary behavior |
| --- | --- |
| `pow(x, y)` | Real power. A finite negative base with a finite nonintegral exponent gives NaN. A zero exponent gives one, even for a zero or NaN base. |
| `powi(x, n)` | Integer power. The entire `i32` range is supported, including odd exponents above 2²⁴ for `f32` bases. |
| `cbrt(x)` | Real cube root, including negative inputs. Preserves the sign of zero. |
| `exp(x)`, `exp2(x)` | Raise e or 2 to the power x. Overflow gives positive infinity. Underflow can give a subnormal or zero. |
| `ln(x)`, `log2(x)`, `log10(x)` | Natural, binary and decimal logarithms. Either signed zero gives negative infinity. Negative inputs give NaN. |
| `asin(x)`, `acos(x)` | Principal angle in radians in [−π/2, π/2] or [0, π], respectively. Inputs outside [−1, 1] give NaN. |
| `atan(x)` | Principal angle in radians. Positive and negative infinity map to π/2 and −π/2. |
| `atan2(y, x)` | Angle of (x, y) in [−π, π] radians. The y coordinate comes first. With negative x, +0 and −0 for y select π and −π respectively. |

These functions use the platform math library. Allow for rounding error
when comparing non-exact results.

#### Geometry and floating-point utilities

```tn
import std.math;

function main(): void {
    println(math.hypot(3.0, 4.0));          // 5
    println(math.degrees(math.PI));          // 180
    println(math.lerp(2.0, 10.0, 0.25));    // 4
    println(math.approx_equal(0.1 + 0.2, 0.3)); // true

    let limits = math.tolerance().absolute(1.0e-8).relative(0.01);
    println(math.approx_equal(0.0, 1.0e-9, limits)); // true
    println(math.approx_equal(99.0, 100.0, limits)); // true
}
```

These operations accept `f32` and `f64`. Use the same width for all
floating-point arguments. The numeric results retain that width.

| Call | Behavior |
| --- | --- |
| `hypot(x, y)` | Euclidean length. Avoids unnecessary overflow and underflow from squaring the inputs. Infinity takes precedence over NaN. |
| `degrees(radians)`, `radians(degrees)` | Convert angles in the indicated direction. Signed zeros keep their signs. |
| `signum(x)` | +1 for a positive sign, −1 for a negative sign, including ±0 and ±infinity. NaN stays NaN. |
| `copysign(magnitude, sign)` | Absolute magnitude of the first operand with the sign bit of the second. |
| `fract(x)` | Fractional part after truncation toward zero, with the input sign. `fract(-3.25)` is −0.25 and `fract(-3.0)` is −0. Infinity and NaN give NaN. |
| `fma(x, y, addend)` | Computes x × y + addend with one final rounding. |
| `lerp(start, end, t)` | Linear interpolation. At 0 and 1 the exact endpoints are returned. Values outside [0, 1] extrapolate. |

`approx_equal(a, b)` uses four times the input type's epsilon for both
absolute and relative tolerance. A custom `math.tolerance()` starts with
both limits at zero. Each call to `.absolute(limit)` or `.relative(limit)`
returns a new `Tolerance` and leaves the original unchanged. Limits are
nonnegative finite `f64` values. An invalid limit makes the comparison false.

For finite values the comparison succeeds when the absolute difference
is at most the absolute limit **or** the difference relative to the larger
magnitude is at most the relative limit. The two zeros compare equal.
Infinities compare equal only with the same sign. NaN never compares equal.

#### Vector interpolation and surfaces

```tn
import std.math;

function main(): void {
    let velocity = vec3(3.0, -4.0, 0.0);
    let normal = vec3(0.0, 2.0, 0.0);
    let bounce = math.reflect(velocity, normal);
    let tangent = math.slide(velocity, normal);
    let midpoint = math.lerp(velocity, bounce, 0.5);
    println(math.approx_equal(midpoint, tangent)); // true
    let color = clamp(math.fma(vec3(0.5), 2.0, vec3(0.25)), 0.0, 1.0);
    println(color.x); // 1
    let ray = math.refract(velocity, normal, 0.5);
    println(math.approx_equal(ray, vec3(0.3, -sqrt(0.91), 0.0))); // true
}
```

The `std.math` overloads below support matching vectors of 2, 3 or 4
components of `f32` or `f64`. Scalar operands use that same element type.

| Call | Behavior |
| --- | --- |
| `math.fract(v)` | Take the signed fractional part of each component. Negative integers give negative zero. |
| `math.degrees(v)` | Convert each angle from radians to degrees. |
| `math.radians(v)` | Convert each angle from degrees to radians. |
| `math.lerp(start, end, t)` | Interpolate each component with one scalar weight or a vector of weights. Values outside [0, 1] extrapolate. Weights 0 and 1 select the corresponding endpoints exactly. |
| `math.approx_equal(a, b)` | True only when every corresponding pair passes the scalar test. An optional third `Tolerance` argument applies to every pair. |
| `math.fma(x, y, addend)` | Compute `x * y + addend` with one rounding per component. Any operand can be a scalar. |
| `math.project_onto(v, n)` | Return the part of v parallel to the axis n. A zero axis gives zero. |
| `math.slide(v, n)` | Remove the component along the surface normal n. A zero normal leaves v unchanged. |
| `math.reflect(v, n)` | Reverse the component along n, preserving the length of v. A zero normal leaves v unchanged. |
| `math.refract(i, n, eta)` | Return a transmitted unit direction for incident direction i, normal n facing the incident medium and the incident-to-transmitted refractive index ratio eta. Total internal reflection gives zero. |

Supply finite vectors. Normals and axes need not be unit length. Refraction
normalizes the incident direction as well. A zero incident direction, a zero
normal or a nonpositive or nonfinite ratio returns a zero vector. At the
critical angle the transmitted direction is tangent to the surface.

The prelude function `clamp(v, low, high)` supports numeric `vec` and `simd`
values of any supported width. Each bound can be a scalar of the element
type or a value with the same type and width as v. Each argument is evaluated
once, including a scalar bound used by every lane.

The prelude functions `min(a, b)` and `max(a, b)` also work on numeric
`vec` and `simd` values of any supported width. Either operand can be
a scalar of the element type. Two vectors must have the same kind, width
and element type. Arguments are evaluated once, from left to right.

```tn
import std.math;

function main(): void {
    let part = math.fract(vec2(-1.25, 2.5));
    println(part == vec2(-0.25, 0.5)); // true
    let angle = math.radians(vec2(0.0, 180.0));
    println(angle.y == math.PI_F32); // true
    let rgb = ivec3(-1, 120, 260);
    println(min(255, max(rgb, 0)) == ivec3(0, 120, 255)); // true
}
```

#### Thresholds and range conversion

```tn
import std.math;

function main(): void {
    println(math.saturate(1.5)); // 1
    println(math.step(0.5, 0.5)); // 1
    let u = math.inverse_lerp(10.0, 20.0, 12.5);
    println(math.smoothstep(0.0, 1.0, u)); // 0.15625

    let samples = vec3(0.0, 50.0, 100.0);
    let low: f32 = -1.0;
    let high: f32 = 1.0;
    let scaled = math.remap(samples, 0.0, 100.0, low, high);
    println(scaled == vec3(-1.0, 0.0, 1.0)); // true
}
```

All five functions accept `f32`, `f64` and matching vectors with two,
three or four components. Each component is independent. A NaN input
propagates within its component.

| Call | Result |
| --- | --- |
| `math.saturate(value)` | Limit the value to [0, 1]. The lower endpoint is positive zero. |
| `math.step(edge, value)` | Return 0 below the edge and 1 at or above it. |
| `math.smoothstep(start, end, value)` | Interpolate from 0 to 1 along a cubic curve with zero slope at each endpoint. Hold the endpoint values outside the interval. Equal finite endpoints give `step(start, value)`. |
| `math.inverse_lerp(start, end, value)` | Return the position of the value in the interval. The start maps to 0 and the end to 1. |
| `math.remap(value, in_start, in_end, out_start, out_end)` | Compute the position with `inverse_lerp`, then apply `lerp` to the output interval. |

Intervals can descend. Use finite endpoints. A nonfinite input endpoint
gives NaN in the three interval functions. A zero-width input interval
also gives NaN in `inverse_lerp` and `remap`. Both functions extrapolate.
Use `math.saturate(math.inverse_lerp(start, end, value))` for a linear
weight limited to [0, 1].

For `step`, `smoothstep` and `inverse_lerp`, any argument can be a scalar
of the vector element type. For `remap`, choose a scalar or a vector
independently for the value, the input interval and the output interval.
The two endpoints of each interval must have the same type.

#### Reciprocal roots, oriented normals and animation curves

```tn
import std.math;

function main(): void {
    println(math.rsqrt(16.0)); // 0.25
    let normal = vec3(0.0, 1.0, 0.0);
    println(math.faceforward(normal, normal) == -normal); // true

    let elapsed: f32 = 0.25;
    let t = math.ease(elapsed, math.Easing.Quad, math.EaseMode.InOut);
    let start = vec2(0.0, 0.0);
    let control = vec2(4.0, 8.0);
    let end = vec2(8.0, 0.0);
    let position = math.quadratic_bezier(start, control, end, t);
    println(position == vec2(1.0, 1.75)); // true
}
```

Use `f32`, `f64` or matching vectors of 2, 3 or 4 components.

- `math.rsqrt(x)` computes `1 / sqrt(x)` per component. Signed zeros give
  signed infinities, positive infinity gives zero and negative inputs give NaN.
- `math.faceforward(normal, incident, reference)` returns `normal` when
  `dot(reference, incident) < 0` and `-normal` otherwise, including at
  perpendicular incidence. Omit `reference` to use `normal`. Scalars use
  multiplication. The result preserves the magnitude of the original normal.
  Use finite inputs whose dot product is representable.
- `math.smootherstep(start, end, value)` follows the interval rules of
  `smoothstep`. The quintic has zero first and second derivatives at both
  ends of a nondegenerate interval.

**Animation timing**

`math.ease(t, curve, mode)` clamps the input time to [0, 1] and returns
a weight. Pass the weight to `math.lerp` or one of the curves below.
A vector of times uses the same curve and mode for every component.

| Enum | Choices |
| --- | --- |
| `math.Easing` | `Linear`, `Quad`, `Cubic`, `Quart`, `Quint`, `Sine`, `Expo`, `Circ`, `Back`, `Elastic`, `Bounce` |
| `math.EaseMode` | `In` follows the base curve, `Out` mirrors it in time and weight, and `InOut` uses each on half the interval. |

The endpoints are exactly 0 and 1. `Back` and `Elastic` can move outside
the target interval. Apply `math.saturate` to the weight if overshoot is
undesirable. `Bounce` follows successive parabolic arcs.

**Interpolating points**

All points and tangents in one call have the same type. For a vector
path, use a scalar `t` to follow the path or a matching vector to sample
each component at a different time. These functions extrapolate outside
[0, 1]. The parameter controls progress along the segment and does not
guarantee constant speed.

| Call | Segment |
| --- | --- |
| `math.quadratic_bezier(start, control, end, t)` | Quadratic Bézier with one control point. |
| `math.cubic_bezier(start, control1, control2, end, t)` | Cubic Bézier with two control points. |
| `math.hermite(start, start_tangent, end, end_tangent, t)` | Cubic Hermite with derivatives with respect to the segment parameter at 0 and 1. |
| `math.catmull_rom(previous, start, end, next, t)` | Uniform Catmull–Rom from `start` to `end`. Each endpoint tangent is half the difference between its neighbors. |

#### 3D intersections and closest points

```tn
import std.math;

function main(): void {
    let origin = vec3(0.0, 0.0, 5.0);
    let ray = try math.Ray.new(origin, vec3(0.0, 0.0, -2.0)) else { return; };
    let ball = try math.Sphere.new(vec3(0.0), 1.0) else { return; };
    let t = try ball.intersect_ray(ray) else { return; };
    println(t); // 4
    println(ray.at(t) == ball.closest_point(origin)); // true
    println(ball.distance_to(origin)); // 4

    let camera = math.camera(math.GraphicsApi.Vulkan);
    let lens = math.Perspective.vertical(math.PI_F32 * 0.5, 1.0);
    let projection = try math.perspective(camera, lens.planes(0.5, 50.0)) else { return; };
    let view = try math.look_at(camera, origin, vec3(0.0), vec3(0.0, 1.0, 0.0)) else { return; };
    let frustum = try math.Frustum.from_matrix(camera, projection * view) else { return; };
    println(frustum.intersects_sphere(ball)); // true
}
```

Each primitive has an `f32` form for `vec3` and an `f64` form for
`vec<f64, 3>` named `Ray64`, `Plane64`, `Aabb64`, `Sphere64` or
`Frustum64`. Use consistent precision and coordinates throughout a query.
Constructors return an optional value. Supply finite coordinates.

| Constructor | Convention |
| --- | --- |
| `Ray.new(origin, direction)` | Normalizes a nonzero direction. `origin()` and `direction()` expose the stored values. `at(t)` evaluates the line at signed distance t. Ray queries use only t ≥ 0. |
| `Plane.from_point(point, normal)` | Normalizes a nonzero normal. `signed_distance(p)` is `dot(normal(), p) + constant()`. The positive side follows the normal. |
| `Plane.from_points(a, b, c)` | Orient the normal by the cross product of AB and AC. Supply three distinct, noncollinear points. |
| `Aabb.from_corners(a, b)` | Sort the coordinates independently into `minimum()` and `maximum()`. Flat boxes and point boxes are valid. |
| `Sphere.new(center, radius)` | Use a nonnegative radius, including zero. Read it back with `center()` and `radius()`. |
| `Frustum.from_matrix(camera, transform)` | Pass the forward, invertible world-to-clip matrix, usually `projection * view`. Use `projection * view * model` to query in model space. |

All five types provide `closest_point(p)` and `distance_to(p)` in Euclidean
units. Boxes, spheres and frustums are closed solids. They provide
`contains(p)`. An interior point is its own closest point and has distance
zero. Tangency counts as intersection.

| Receiver | Intersection methods |
| --- | --- |
| `Plane` | `intersect_ray`, `intersects_plane` |
| `Aabb` | `intersect_ray`, `intersects_plane`, `intersects_aabb` |
| `Sphere` | `intersect_ray`, `intersects_plane`, `intersects_aabb`, `intersects_sphere` |
| `Frustum` | `intersect_ray`, `intersects_plane`, `intersects_aabb`, `intersects_sphere`, `intersects_frustum` |

`intersect_ray(ray)` returns the first nonnegative distance or `none`.
A ray starting in a solid, on its boundary, or in a plane hits at zero.
The other intersection methods return a boolean. Coincident planes
intersect.

The camera selects the lower clip depth (0 or −1). Handedness, reversed
depth and a projection Y flip already live in the matrix. Infinite
perspectives have no far boundary. Frustum queries consider edges and
vertices as well as faces. As with the other geometry routines, nearly
parallel directions and points near a boundary are sensitive to rounding.
Choose the 64-bit forms when the scene needs more precision.

#### Vector movement

```tn
import std.math;

function main(): void {
    let position = vec3(0.0);
    let target = vec3(3.0, 4.0, 0.0);
    let next = math.move_toward(position, target, 2.5);
    println(math.distance(next, target)); // 2.5
    let x = vec3(1.0, 0.0, 0.0);
    let y = vec3(0.0, 1.0, 0.0);
    let z = vec3(0.0, 0.0, 1.0);
    println(math.degrees(math.signed_angle_to(x, y, z))); // 90
}
```

Use finite `f32` or `f64` vectors with matching widths and element types.
Distances, directions, limits and steps support 2, 3 and 4 lanes. Angles
support 2 and 3 lanes. Scalar limits and steps use the vector element type.

| Call | Behavior |
| --- | --- |
| `distance_squared(a, b)` | Sum of squared differences. Useful for comparing distances within the representable range. |
| `distance(a, b)` | Euclidean distance using the scaled norm. |
| `direction_to(a, b)` | Unit direction from a to b. Coincident points give zero. |
| `limit_length(v, limit)` | Preserve the direction and cap the length. A nonpositive limit gives zero. |
| `move_toward(a, b, step)` | Advance by at most step in world units. Stop at b. A nonpositive step leaves a unchanged. |
| `angle_to(a, b)` | Unsigned angle in radians in [0, π]. |
| `signed_angle_to(a, b)` | 2D angle in [−π, π]. From +X to +Y is positive. |
| `signed_angle_to(a, b, axis)` | 3D angle with sign from `dot(axis, cross(a, b))`. A negative value negates the angle. A zero axis gives zero. |

A zero direction gives zero for either angle function. Choose the 3D
axis explicitly to match the coordinate system. These functions do not
select a graphics API or a camera convention.

#### Comparing matrices

`math.approx_equal(a, b)` compares every corresponding element of two
matrices using the scalar rules for their precision. Both matrices must
have the same shape and element type (`f32` or `f64`). Rows and columns
can each range from 2 to 4. Storage order does not affect the comparison.

Pass a `Tolerance` as the third argument to reuse the same absolute and
relative limits for every element. Each pair can satisfy either limit.
One mismatch, a NaN or an invalid limit makes the result false.

```tn
import std.math;

function main(): void {
    let angles = math.degrees(vec2(0.0, math.PI_F32));
    println(math.approx_equal(angles, vec2(0.0, 180.0))); // true

    let a = mat<f32, 2, 3>(1.0, 0.0, 0.0, 1.0, 4.0, 100.0);
    let b = mat<f32, 2, 3>(1.0, 0.01, 0.0, 1.0, 4.0, 99.0);
    println(math.approx_equal(a, b)); // false
    let limits = math.tolerance().absolute(0.02).relative(0.01);
    println(math.approx_equal(a, b, limits)); // true
}
```

#### Square matrices

```tn
import std.math;

function main(): void {
    let transform = mat3(vec3(2.0, 0.0, 0.0), vec3(1.0, 4.0, 0.0), vec3(7.0, 3.0, 1.0));
    println(math.determinant(transform)); // 8
    let inverse = try math.affine_inverse(transform) else { return; };
    let point = vec3(1.0, 2.0, 1.0);
    println(inverse * (transform * point) == point); // true
}
```

Use square matrices of size 2, 3 or 4 with `f32` or `f64` elements. Operations
read the matrix by columns. They use `f64` internally and preserve the input
element type in the result.

| Call | Result |
| --- | --- |
| `math.determinant(m)` | Signed determinant. A zero pivot yields zero. Nonfinite input yields NaN. |
| `math.try_inverse(m)` | Optional inverse of a general square matrix, including a projection. |
| `math.affine_inverse(m)` | Optional inverse of a 2D homogeneous 3×3 or 3D homogeneous 4×4 transform. The last row must be exactly `[0, 0, 1]` or `[0, 0, 0, 1]`. Supports shear and nonuniform scale. |
| `math.orthonormalize(m)` | Optional orthonormal basis built from the columns in order, preserving orientation. All columns participate. To retain a transform's translation, apply this operation to its linear part alone. |

The optional operations return `none` on nonfinite input or numerical rank
loss. Inversion also rejects an inverse outside the finite output range.
The inverse test compares each pivot to 16 times `F64_EPSILON` times the
corresponding row peak after column scaling. Orthonormalization uses two
passes of modified Gram-Schmidt on unit input columns and rejects a residual
length at or below 16 times `F64_EPSILON`. A rounded determinant can underflow
even when the inverse exists. Use the optional result to test for success.

#### Transforming points, directions and normals

```tn
import std.math;

function main(): void {
    let m = mat3(vec3(2.0, 0.0, 0.0), vec3(1.0, 4.0, 0.0), vec3(5.0, 3.0, 1.0));
    let v = vec2(1.0, 2.0);
    let p = math.transform_point(m, v);
    let tangent = math.transform_direction(m, v);
    let normal = try math.transform_normal(m, vec2(2.0, -1.0)) else { return; };
    println(p == vec2(9.0, 11.0)); // true
    println(tangent == vec2(4.0, 8.0)); // true
    println(dot(tangent, normal) == 0.0); // true
}
```

Pass the matrix first. Both inputs must use the same element type, `f32` or
`f64`. The vector width determines which part of the matrix is linear.

| Vector | Linear matrix | Homogeneous affine matrix |
| --- | --- | --- |
| 2D | 2×2 | 3×3 |
| 3D | 3×3 | 4×4 |

With linear block L and translation t in the last column, the operations are

| Call | Result |
| --- | --- |
| `math.transform_point(m, p)` | Lp + t, equivalent to w = 1. For a linear matrix, t is zero. |
| `math.transform_direction(m, d)` | Ld, equivalent to w = 0. Scaling and shear can change the length. |
| `math.transform_normal(m, n)` | Optional inverse transpose of L applied to n. This preserves perpendicularity to transformed tangents under nonuniform scale and shear. |

Use affine matrices for homogeneous inputs. These helpers ignore the final
homogeneous row and perform no perspective division. A 3×3 matrix with a
3D vector uses all nine coefficients. With a 2D vector, its third column
provides translation for points only.

Points and directions can still be transformed by a singular linear map.
Normals return `none` if the linear block fails the inverse test, the normal
is nonfinite or the result exceeds the finite range. The inverse and dot
products use `f64` internally. The result keeps its computed magnitude.
Use `normalize_or_zero(normal)` when shading requires a unit normal.

#### Quaternion rotations

```tn
import std.math;

function main(): void {
    let x = vec3(1.0, 0.0, 0.0);
    let y = vec3(0.0, 1.0, 0.0);
    let z = vec3(0.0, 0.0, 1.0);
    let turn = try math.Quat.from_to(x, y) else { return; };
    println(math.approx_equal(turn.rotate(x), y)); // true

    let tilt = try math.Quat.from_axis_angle(x, math.PI_F32 / 2.0) else { return; };
    let combined = turn.then(tilt);
    println(math.approx_equal(combined.rotate(x), z)); // true

    let midway = math.slerp(math.Quat.identity(), turn, 0.5);
    println(math.approx_equal(midway.rotate(x), normalize_or_zero(x + y))); // true
}
```

Use `math.Quat` with `f32` and `math.Quat64` with `f64`. Both represent unit
Hamilton quaternions for active 3D rotations. Angles are in radians. A
positive quarter turn around +Z takes +X to +Y. The choice of graphics
API does not change this convention.

| Call | Result |
| --- | --- |
| `math.Quat.identity()` | The rotation that leaves every vector unchanged. |
| `math.Quat.from_axis_angle(axis, radians)` | Optional rotation around a nonzero axis. The axis is normalized internally. |
| `math.Quat.from_to(start, end)` | Optional shortest rotation from one nonzero direction to another. Opposite directions use a deterministic perpendicular axis. |
| `math.Quat.from_xyzw(v)` | Normalize a nonzero four-component vector with scalar part last. Returns an optional rotation. |
| `q.xyzw()` | Return the four components in x, y, z, w order. |
| `q.normalized()` | Return a renormalized copy. |
| `q.conjugate()`, `q.inverse()` | Reverse the rotation. The conjugate is the inverse for unit quaternions. |
| `q.rotate(v)`, `q.to_mat3()` | Rotate a 3D vector or get the equivalent 3×3 matrix. |
| `a.then(b)` | Apply a first, then b. The equivalent matrix is `b.to_mat3() * a.to_mat3()`. |
| `math.slerp(a, b, t)`, `a.slerp(b, t)` | Interpolate along the shortest rotation arc. |

The optional constructors return `none` for nonfinite inputs and zero
directions, axes or component vectors. The identity is valid for a zero
angle with a valid axis.

Interpolation returns a for t ≤ 0 and b for t ≥ 1. A NaN weight returns a.
The two signs of a quaternion describe the same rotation. Interpolation
can reverse the target's sign to take the shorter arc. Nearly identical
orientations use normalized linear interpolation to avoid loss of precision.

#### Translation, rotation and scale

```tn
import std.math;

function main(): void {
    let t = vec3(5.0, 0.0, 0.0);
    let q = try math.Quat.from_to(vec3(1.0, 0.0, 0.0), vec3(0.0, 1.0, 0.0)) else { return; };
    let m = math.compose_trs(t, q, vec3(2.0, 3.0, 4.0));
    let p = math.transform_point(m, vec3(1.0, 0.0, 0.0));
    println(math.approx_equal(p, vec3(5.0, 2.0, 0.0))); // true

    let parts = try math.decompose_trs(m) else { return; };
    parts.translation = vec3(0.0);
    println(parts.to_mat4()[3] == vec4(0.0, 0.0, 0.0, 1.0)); // true

    let sprite = math.PlanarTrs.identity();
    sprite.rotation = math.PI_F32 / 2.0;
    let rotated = math.transform_point(sprite.to_mat3(), vec2(1.0, 0.0));
    println(math.approx_equal(rotated, vec2(0.0, 1.0))); // true
}
```

`math.compose_trs(translation, rotation, scale)` builds a homogeneous
matrix. For column vectors the product is `T * R * S`. A point is scaled
along the local axes, rotated about the origin and finally translated.
The scale is a vector. Negative and zero components are allowed.

| Parts in `std.math` | Translation and scale | Rotation | Matrix |
| --- | --- | --- | --- |
| `Trs` | `vec3` | `Quat` | `mat4` |
| `Trs64` | `vec<f64, 3>` | `Quat64` | `mat<f64, 4, 4>` |
| `PlanarTrs` | `vec2` | `f32` radians | `mat3` |
| `PlanarTrs64` | `vec<f64, 2>` | `f64` radians | `mat<f64, 3, 3>` |

Each type has `identity()` and writable `translation`, `rotation` and
`scale` fields. Use `to_mat4()` for 3D or `to_mat3()` for 2D.

`math.decompose_trs(m)` returns optional parts of the corresponding type.
The last row must be exactly `[0, 0, 1]` or `[0, 0, 0, 1]`. Nonfinite
values, zero or overflowing axis lengths and shear return `none`.
The absolute dot product of each pair of normalized axes may be at most
32 times the element type's epsilon.

Several combinations of rotation and signed scales produce the same matrix.
The decomposition puts a reflection on X and keeps all other scales positive.
Compare the recomposed matrix when checking a round trip. Even with valid TRS
inputs, `parent * child` can introduce shear when the parent scale is
nonuniform. Keep the full matrix in that case.

#### Camera and projection

```tn
import std.math;

function main(): void {
    let c = math.camera(math.GraphicsApi.Vulkan);
    let eye = vec3(0.0, 0.0, 5.0);
    let target = vec3(0.0);
    let view = try math.look_at(c, eye, target, vec3(0.0, 1.0, 0.0)) else { return; };
    let lens = math.Perspective.vertical(math.PI_F32 / 3.0, 1.5).planes(0.5, 100.0);
    let projection = try math.perspective(c, lens) else { return; };
    let vp = math.Viewport.size(900.0, 600.0);
    let transform = projection * view;
    let screen = try math.project(c, transform, target, vp) else { return; };
    println(screen.xy == vec2(450.0, 300.0)); // true
    let world = try math.unproject(c, transform, screen, vp) else { return; };
    println(length(world - target) < 0.0001); // true

    c.depth_mode = math.DepthMode.Reverse;
    c.y_flip = math.YFlip.InViewport;
    let reversed = try math.perspective(c, lens.infinite(0.5)) else { return; };
    println(reversed[2].z == 0.0); // true
    let bounds = math.Orthographic.bounds(vec2(-3.0, -2.0), vec2(3.0, 2.0));
    let ortho = try math.orthographic(c, bounds.planes(0.0, 100.0)) else { return; };
    println(ortho[3].w == 1.0); // true
}
```

`math.camera(api)` returns a reusable `Camera` with editable enum fields.
These are starting conventions. Handedness can be chosen independently
of the graphics API. The default `depth_mode` is `DepthMode.Forward`.

| `GraphicsApi` | `handedness` | `depth_range` in NDC | `y_flip` | Screen origin |
| --- | --- | --- | --- | --- |
| `DirectX` | `Left` (+Z forward) | `ZeroToOne` | `InViewport` | Top left |
| `Vulkan` | `Right` (−Z forward) | `ZeroToOne` | `InProjection` | Top left |
| `OpenGL` | `Right` (−Z forward) | `NegativeOneToOne` | `Keep` | Bottom left |

Pass the same configuration to the view, projection and screen functions.
Use `math.Handedness`, `math.DepthRange`, `math.DepthMode` and `math.YFlip`
to override individual fields before building matrices. The view maps the
eye to the origin. Its basis vectors are rows in a matrix that acts on
column vectors. A world point uses `projection * view`. A local point uses
`projection * view * model`. For row-vector shaders, transpose the logical
matrix and use the corresponding multiplication order.

* `math.look_at(c, eye, target, up)` requires finite inputs, distinct eye
  and target, and a nonzero up direction. It rejects nearly parallel axes
  when the cross product of the unit directions has length at most eight
  times the element type's epsilon.
* `math.perspective(c, lens)` takes `Perspective.vertical(fov_y, aspect)`.
  Give the vertical field of view in radians strictly between 0 and π,
  and a positive width divided by height. The near distance defaults to
  0.1 and the far plane to infinity. Use `.planes(near, far)` for finite
  distances with 0 < near < far, or `.infinite(near)` for an infinite far plane.
* `math.orthographic(c, bounds)` takes `Orthographic.bounds(minimum, maximum)`
  with increasing 2D bounds. Signed distances along the forward axis default
  to 0 and 1. Use `.planes(near, far)` with finite near < far.
* `math.project(c, transform, point, viewport)` returns continuous screen
  coordinates and window depth. Offscreen points are not clamped.
  `math.unproject(c, transform, screen, viewport)` accepts the same forward
  matrix and inverts it internally. The third screen component is window
  depth, not distance from the camera.
* `Viewport.size(width, height)` uses positive dimensions, a zero origin
  and depth [0, 1]. Use `.at(x, y)` and `.depth(minimum, maximum)` with
  0 ≤ minimum < maximum ≤ 1. For binary64, use `Perspective64`,
  `Orthographic64`, `Viewport64`, `vec<f64, 3>` and `mat<f64, 4, 4>`.

All five functions return optional values. Invalid parameters, nonfinite
results or nonpositive homogeneous W return `none`. Unprojection also
fails for a singular transform or a point at infinity.

**Graphics integration.** The [Direct3D viewport](https://learn.microsoft.com/en-us/windows/win32/direct3d11/d3d10-graphics-programming-guide-rasterizer-stage-getting-started)
flips Y. The Vulkan profile flips Y in the projection for a positive
viewport height. To use [negative Vulkan viewport height](https://docs.vulkan.org/refpages/latest/refpages/source/VkViewport.html)
instead, choose `YFlip.InViewport`, set the GPU viewport y to the top plus
its height and pass a negative height to Vulkan. Keep TypedNative dimensions
positive. Apply the flip exactly once and check front-face winding.
The OpenGL profile uses the [default clip control](https://docs.gl/gl4/glClipControl).

`DepthMode.Reverse` swaps the projected depth endpoints. Keep near and far
in increasing order. For default window depth, clear to zero and use a
greater depth comparison for reverse Z. With forward Z, clear to one and
use a less comparison. The library only computes matrices and coordinates.
Configure depth testing and the [clip depth range](https://docs.vulkan.org/guide/latest/depth.html)
consistently in the renderer.

#### Integer arithmetic and bits

```tn
import std.math;

function main(): void {
    let n: u8 = 250;
    println(math.checked_add(n, 10) ?? 0); // 0, fallback for none
    println(math.wrapping_add(n, 10));     // 4
    println(math.saturating_add(n, 10));   // 255
    println(math.div_euclid(-7, 3));       // -3
    println(math.rem_euclid(-7, 3));       // 2
    println(math.div_ceil(7, 3));          // 3
    println(math.gcd(-54, 24));           // 6
    println(math.checked_lcm(6, 8) ?? 0); // 24
    println(math.rotate_left(n, 1));       // 245
}
```

These functions accept `i8`, `i16`, `i32`, `i64`, `isize` and their
unsigned counterparts. Binary arithmetic uses the same type for both
operands. Use a typed variable to select a width. Free integer literals
default to `i32`. The following families preserve the operand type.

| Policy | Operations | Boundary behavior |
| --- | --- | --- |
| Checked | `checked_add`, `checked_sub`, `checked_mul`, `checked_div`, `checked_rem`, `checked_neg`, `checked_abs` | Returns `T?`. Overflow, a zero divisor and signed `MIN / -1` or `MIN % -1` produce `none`. |
| Modular | `wrapping_add`, `wrapping_sub`, `wrapping_mul`, `wrapping_neg`, `wrapping_abs`, `wrapping_div`, `wrapping_rem` | Keeps the low bits. For `MIN` and −1, division returns `MIN` and remainder returns zero. |
| Saturating | `saturating_add`, `saturating_sub`, `saturating_mul`, `saturating_neg`, `saturating_abs`, `saturating_div` | Clamps to the representable range. Unsigned negation returns zero. Signed `MIN / -1` gives `MAX`. |

Division or remainder by zero traps outside the checked family.
`wrapping_add`, `wrapping_mul`, `saturating_add` and `saturating_sub`
also remain available without an import. The two existing saturating
primitives retain their SIMD overloads.

`div_euclid(a, b)` and `rem_euclid(a, b)` produce a quotient and remainder
with `a = b * q + r` and `0 <= r < |b|`, even for negative divisors.
`div_ceil(a, b)` rounds the quotient toward positive infinity.
Use `checked_div_euclid`, `checked_rem_euclid` and `checked_div_ceil`
to receive `none` for division by zero or signed `MIN / -1`.

`unsigned_abs`, `gcd` and `lcm` return the **unsigned** type of the same
width, so even the magnitude of a signed minimum fits. `gcd(0, 0)` is zero.
`lcm` is zero if either argument is zero and traps on overflow.
`checked_lcm` returns an unsigned optional and divides before multiplying.

| Bit operations | Result |
| --- | --- |
| `count_ones`, `count_zeros`, `leading_zeros`, `trailing_zeros` | A `u32` count. Both end counts on zero equal the operand width. |
| `rotate_left(value, count)`, `rotate_right(value, count)` | The original type. The `u32` count is reduced modulo the bit width. |
| `reverse_bits`, `swap_bytes` | The original type with bit order or byte order reversed. |

Signed inputs use their two's-complement bit pattern. Pointer-sized
values use the target width.

### Random numbers

```tn
import std.rand as rand;

function main(): i32 {
    let rng = rand.seeded(42);
    let die = try rng.range(1, 7) else { return 1; };
    println(die);
    return 0;
}
```

`seeded(seed: u64)` creates an independent SplitMix64 stream. All seeds,
including zero, are valid. The same seed and sequence of calls produce the
same results with or without GC. Use this stream for simulations and tests.
It is predictable and unsuitable for secrets.

| Method on `Rng` | Result |
| --- | --- |
| `next_u64()` | One full word. The first word for seed zero is `16294208416658607535`. |
| `next_u32()` | The high 32 bits of a fresh word. |
| `next_f64()` | The high 53 bits scaled into `[0, 1)`. |
| `below(upper)` | A uniform `u64` in `[0, upper)`, or `none` for zero. |
| `range(start, end)` | A uniform `u64` in `[start, end)`, or `none` when `start >= end`. |
| `fill(write bytes)` | Fills a writable byte slice in little-endian word order. Each call discards unused bytes of its final word. |

Bounded draws use rejection sampling and may consume several words.
Invalid bounds and empty slices leave the generator unchanged.

For fresh bytes from the operating system, call `system_fill` directly.

```tn
let bytes: [u8; 32] = [0; 32];
try rand.system_fill(write bytes[0..32]) else { return 1; };
let word = try rand.system_u64() else { return 2; };
```

`system_fill` and `system_u64` use the OS provider on each nonempty request.
`from_system()` draws a seed once and returns a deterministic `Rng`. All
three return `Result` with `RandomError.Unavailable` on provider failure.
A failed fill clears the entire requested slice, including any prefix
already written. An empty fill succeeds without calling the OS.

The LLVM driver links the provider on demand. It uses `BCryptGenRandom`
on Windows, `getrandom` on Linux and `/dev/urandom` on other supported Unix
targets. Calls can block. A provider error never selects a weaker source.

### Local metrics

```tn
import std.metrics as metrics;

function main(): i32 {
    let write requests = metrics.Counter.new();
    let write active = metrics.Gauge.new();
    let write latency = metrics.Histogram.new();

    requests.inc();
    if (!active.add(1.0)) { return 1; }
    if (!latency.observe(0.025)) { return 2; }
    if (!active.sub(1.0)) { return 3; }
    print(requests.value());
    return 0;
}
```

Each instrument starts at zero. Keep it for the lifetime of the workload.
Updates require a writable receiver and allocate no memory. Use external
synchronization if multiple tasks update the same instance. There is no
global registry or automatic delivery.

- `Counter.inc()` adds one. `add(amount)` accepts a `u64`. Both saturate
  at the maximum `u64`. Read the total with `value()`.
- `Gauge.set(value)`, `add(delta)` and `sub(delta)` accept `f64` values.
  They return false and preserve `value()` if the result would be nonfinite.
- `Histogram.observe(sample)` records one finite `f64`. Read the sample
  count and sum with `count()` and `sum()`. If the sum would become
  nonfinite or the count would overflow, the call returns false and
  leaves all buckets and totals unchanged.

The default histogram measures latency in seconds with upper bounds of
0.005, 0.01, 0.025, 0.05, 0.1, 0.25, 0.5, 1, 2.5, 5 and 10. For other
units, pass a slice of bounds. This example counts sizes in the interval
`(10, 50]` and prints 1.

```tn
let bounds: [f64; 3] = [10.0, 50.0, 100.0];
let write sizes = try metrics.Histogram.with_bounds(bounds[0..3]) else { return 4; };
if (!sizes.observe(50.0)) { return 5; }
let middle = try sizes.bucket(1) else { return 6; };
print(middle.count);
```

`with_bounds` copies the bounds and returns `BoundsError.Empty`,
`NonFinite` or `NotIncreasing` for invalid input. Each observation uses
binary search and updates one interval. `bucket_count()` counts the
configured bounds. `bucket(i)` returns a copy of the zero-based bucket
with its inclusive `upper_bound` and its individual `count`, or `none`
outside the range. The first bucket includes all values up to its bound.
`overflow_count()` counts samples above the last bound separately.

### Explicit tracing

`tracing.start_with(name, policy)` accepts `.Always`, `.Never` or
`tracing.Sampling.OneIn(n)`. Zero disables sampling. A child inherits the
decision. `sampled_record()` returns `none` for unsampled spans. Calling
`record()` explicitly still produces the log record.

Send `context.traceparent()` as the version 00 traceparent header. Pass
its UTF-8 view to `tracing.parse_traceparent` and create a child of the
returned context. Malformed or zero identifiers return `none`. Only the
sampling bit is forwarded. A remote context is untrusted metadata.

```tn
import std.tracing as tracing;
import std.log as log;

function main(): i32 {
    let logger = log.memory().json_lines();
    let base = log.context("api").request_id("r1");
    let request = try tracing.start("request") else { return 1; };
    let lookup = try request.child("lookup") else { return 2; };
    let ids = lookup.context();
    try logger.emit(base, .Info, ids.attach(log.message("cache hit"))) else { return 3; };
    let result = lookup.finish();
    try logger.emit(base, .Info, result.record()) else { return 4; };
    let summary = request.finish();
    try logger.emit(base, .Info, summary.record()) else { return 5; };
    return 0;
}
```

Pass a `tracing.Context` by value to a function or task. It remains usable
after suspension and after the original span ends. Both `span.child(name)`
and `ids.child(name)` keep the trace ID, allocate a new span ID and set
the immediate parent. No task-local or process-wide current span is set.

`trace_id()` and `span_id()` return owned lowercase hex strings of 32 and
16 digits. `parent_span_id()` returns `none` at the root. Starting a span
can fail with `TraceError.EmptyName` or `TraceError.RandomUnavailable`.
IDs come from the operating system through `std.rand`.

`finish()` consumes the span once. The result holds `name`, `context`
and a monotonic `duration`. Its `record()` uses the event `span.finished`,
the span name as the message and an unsigned `duration_ns`. Neither
finishing nor dropping a span writes to a sink. The caller chooses the
logger, level and delivery policy.

`ids.attach(record)` adds `trace_id`, `span_id` and, for children,
`parent_span_id`. The same fields appear on completion records. Ordinary
log filters, duplicate handling and field protection apply. Avoid setting
the same IDs manually on the log context when using these helpers.

### Logging

```tn
import std.context;
import std.log as log;

function main(ctx: std.context.ProcessContext): i32 {
    let logger = log.stderr(ctx.stdio);
    try logger.info("ready") else { return 1; };
    return 0;
}
```

The default threshold is `Info`. Levels in ascending severity are `Trace`,
`Debug`, `Info`, `Warn` and `Error`. Use `.level(log.Level.Off)` to disable
all output. The corresponding methods return `Result<void, log.LogError>`.
Use `event(level, message)` for a runtime level. Filtering precedes clock
access, formatting and delivery. Arguments are evaluated by the caller,
so guard expensive work with `enabled`.

```tn
let logger = log.stderr(ctx.stdio).level(log.Level.Debug).json_lines().timestamps();
if (logger.enabled(log.Level.Debug)) {
    let data = log.fields().text("path", "/health").put("status", 200).put("cached", true);
    try logger.record(log.Level.Debug, "request", data) else { return 1; };
}
```

Text records contain the level, a quoted message and an optional JSON object
of fields. JSON Lines uses `level`, `message` and `fields`. The optional
`timestamp` is UTC in ISO format from `std.date`. Quotes and line breaks
are escaped. Use `record_slice` for a borrowed `StringSlice`. The `put` method
accepts `std.json.ToJson` values. Field order and duplicate keys follow the
JSON object writer. A timestamp or nesting error prevents delivery.

- `log.memory()` accumulates records in `logger.sink.buffer`. Use `clear()` on the buffer to reuse its storage.
- `try log.file(dir, path)` creates or appends to a file relative to a directory capability. Opening returns `fs.OsError`. The logger owns the file.
- `log.writer(move dest)` accepts a `core.io.Writer<fs.OsError>`. It completes short writes and reports `LogError.WriteZero` or `LogError.Io`. A failing writer may already have written a prefix.
- `log.to(move dest)` accepts a custom `log.Sink`. Its `emit(write self, read line: strings.StringSlice)` receives one complete record including LF and returns `Result<void, log.LogError>`. Copy the line to retain it.

For concurrent producers, call `.shared()` once on the configured logger.
Use the same `std.sync.Shared` value for all producers. Each `write` closure
holds its mutex through formatting and delivery. The lock does not coordinate
independent loggers or processes. Do not re-enter the same lock from a sink.
Pooled workers require a thread-shareable destination, such as the file
logger. The owning `String` of `log.memory()` is local to one worker.

#### Context, categories and deferred fields

```tn
import std.log as log;

function main(): i32 {
    let logger = log.memory().json_lines();
    let app = log.context("net").text("service", "api")
        .filter("net.http", .Debug)
        .protect("token", .Omit)
        .max_bytes(4096);
    let http = try app.child("http") else { return 1; };
    let request = http.put("request_id", 42);
    let event = log.message("ready").named("request.completed").put("status", 200);
    try logger.emit(request, .Info, event) else { return 2; };
    try logger.lazy(request, .Debug, () => log.message("details").put("cached", true)) else { return 3; };
    return 0;
}
```

A `LogRecord` holds a message, optional event name and fields. Keep the
severity outside the payload so the logger can filter before calling a
builder. `emit` borrows an existing payload. `lazy` calls its zero-argument
builder once if enabled and never otherwise. Constructing a closure can
itself cost an allocation. Reuse a builder when measuring hot loops.
Both methods return `Result<Delivery, RecordError>`. `Filtered` means the
threshold suppressed the record. `Written` means the sink accepted a
complete line. `DeliveryFailed(cause)` preserves the underlying `LogError`.

The context is independent of the destination. `child("http")` appends a
dot-separated category and copies its parent's fields and policies. The
parent remains usable. Reuse the child across calls to avoid repeating
that copy. Empty category and event names omit those metadata keys.
`enabled_for(context, level)` uses the most specific category filter by
whole segments. Later declarations break ties. Empty filters are ignored.
The logger minimum applies when no rule matches. An explicit rule can
override the minimum, including an `Off` minimum. An event at `Off` is
always filtered. Legacy calls without a context use the original minimum.

#### Field policies and delivery

Policies apply to the context and event fields supplied to `emit` or
`lazy`. They leave the legacy `Fields` API unchanged.

- `protect("token", .Mask)` emits the string `[REDACTED]` for each matching
  field. `.Omit` removes the field and takes precedence. Matching is exact
  and case sensitive. A key matches at any depth. A dotted path such as
  `batch.rows.token` follows object keys through arrays without indices.
  A literal dot can match the same spelling. `allow("status")` starts a
  top-level allowlist. Additional calls extend it. Protection rules still
  apply inside allowed values. These policies do not sanitize the free-form
  message, category or event name. Avoid putting secrets in them.
- `duplicates(.Preserve)` keeps context fields first, then record fields.
  `.Reject` fails with `DuplicateKey`. `.LastWins` keeps the last occurrence
  at its original position. Both apply to nested objects and inspect keys
  before masking or omission. They scan subsequent keys, so use reasonable
  field counts for large objects.
- `non_finite(.Reject)` uses the same typed validation hook as
  `json.encode_with`. Any flagged value produces `NonFinite` even if its
  field would be hidden. The default is `.Null`.
- `max_fields(n)` counts object members visited across both sets, including
  hidden and duplicate keys. Suppressed subtrees are skipped.
  `max_depth(n)` counts containers inside a field, with scalars at depth
  zero. The JSON writer's nesting ceiling still applies. `max_bytes(n)`
  limits the complete UTF-8 line including escaping and LF. Zero is a
  real limit. Failures return `FieldLimit`, `DepthLimit` or `ByteLimit`.
  No partial record reaches the sink on a policy error. These limits do
  not cap temporary storage for arguments or formatting.
- For a writer implementing both `core.io.Writer<fs.OsError>` and
  `core.io.Flush<fs.OsError>`, use `try logger.flush() else ...` to
  propagate a flush error. A custom `Sink` still only needs `emit`.
  File flush has no user-space buffer to drain. Use
  `logger.sink.writer.sync_data()` or `sync_all()` for file synchronization.
  An I/O error may leave a prefix on the destination.

#### Operation context and multiple destinations

Use a context per request. `request_id`, `operation`, `component`, `version`,
`trace_id` and `span_id` are ordinary fields. Omit any you do not have.
Pass the context explicitly across task boundaries. `failure(code, cause)`
adds `error_code` and `cause`. `elapsed(start)` uses a monotonic instant,
and `duration(span)` accepts a measured interval. Both store `duration_ns`.
The optional UTC timestamp is independent of the duration.

```tn
import std.log as log;
import std.time as time;

function main(): i32 {
    let ctx = log.context("net.http").request_id("r42").operation("GET").protect("cause", .Mask);
    let start = time.Instant.now();
    let outputs = log.fanout(log.memory().level(.Warn), log.memory().format(.JsonLines));
    try outputs.second.config.reload("warn,net.http=info") else { return 1; };
    let report = outputs.lazy(ctx, .Info, () => log.message("finished").elapsed(start));
    match (report.second) { Ok(.Written) => { return 0; }, _ => { return 2; }, }
}
```

The two destinations can be any loggers, such as `log.stderr` and
`log.file(...).json_lines()` after checking the file open result. The
builder runs once if either output accepts the level. Both selected
destinations are attempted in order. Inspect `report.first` and
`report.second` independently. Each target counts writes, filtered
records and failures. A failure can leave a partial line on that sink.
`log.target(logger)` gives one logger the same filters and counters.

Reload accepts comma-separated lowercase levels or `category=level`
rules. A bare level overrides the logger minimum. Context filters override
that default, then output-specific category rules apply. The longest whole
category prefix wins, with the last rule breaking ties. An invalid rule
reports a zero-based byte offset and leaves the previous filter intact.
Use `reload_slice` for a value read explicitly by the application from an
environment variable or TOML. Reload requires exclusive access.

`log.structured(sink)` converts the protected JSON line to a borrowed
`JsonValue` for `StructuredSink.accept`. Keep this adapter in JSON mode.
`log.typed_writer<W, E>` retains the last `io.WriteAllError<E>` in
`logger.sink.last`. The ordinary logger reports a rejected destination
or a zero-length write. Inspect the typed result before the next write.

#### Bounded buffers, queues and files

`log.buffer().retain_bytes(n)` limits the combined capacities of the line
and path after each delivery or error. It is independent of `max_bytes`,
which rejects an oversize record. `log.history(records, bytes)` keeps the
most recent complete lines in memory. It evicts the oldest first and
rejects a single line larger than the byte budget.

```tn
import std.log as log;
import std.time as time;
import core.cancellation as cancel;

function main(): i32 {
    let q = try log.queue().max_records(64).max_bytes(65536)
        .format(.JsonLines).overflow(.Reject).build() else { return 1; };
    let token = cancel.CancelToken.signaled();
    let until = time.Deadline.after(time.Duration.from_secs(1));
    let ctx = log.context("api").protect("token", .Omit);
    let result = try q.submit(ctx, .Info, log.message("ready"), token, until) else { return 2; };
    let output = log.memory();
    q.close();
    try q.run(write output.sink, token, until) else { return 3; };
    try q.flush(token, until) else { return 4; };
    return 0;
}
```

`submit` renders a protected line on the producer. `offer` accepts
preformatted bytes as a string view and bypasses formatting and filtering.
An accepted record owns its bytes. Admission and delivery are separate.
The limits include the record being written. Overflow either rejects
with `Full`, reports `Discarded`, or waits for capacity under the caller's
deadline and token. A line that can never fit returns `TooLarge`.

For CPU work in `parallel for`, call `q.try_offer(line, token, deadline)`
or `q.try_submit(ctx, level, entry, token, deadline)`. These methods
still contend for the admission lock and check cancellation and deadline.
They never wait for capacity. On a full queue, `Wait` returns `Full`
and increments the rejection count. `Discard` still reports `Discarded`.

The compiler recognizes the synchronized queue and token borrows.
Build the record and context inside the iteration. Check admission results
or counters after joining. Keep `offer` and `submit` outside CPU loops
because they can wait for a consumer (E4720).

The application drives one consumer. `drain` writes a snapshot and
`run` waits for records until closed and empty. Start an independent
consumer before waiting on a full queue. Batch count, byte and interval
thresholds control when to drain. Each line still reaches the sink
individually in admission order, outside the queue lock.
`stats()` counts deliveries, failures, rejected and discarded entries,
discarded bytes, outstanding records and bytes, batches and lock acquisition
time. A competing consumer gets `Busy`. Failed lines are counted once.
The first sink error remains available through subsequent barriers.

`flush` waits for all prior admissions. It neither starts a worker nor
synchronizes a file to disk. `close` stops admission. `shutdown` combines
close and a barrier for a running consumer. Deadline and cancellation stop
waiting, including on backpressure. They cannot interrupt synchronous sink
I/O. Do not wait for your own delivery inside the sink.

`log.rotation("app.log").max_bytes(1048576).keep_files(5).open(dir)`
opens an append logger. `every` rotates by elapsed time, checked on writes.
A single oversized line stays intact in its own file. `logger.sink.reopen()`
picks up external rotation. Archives get numeric suffixes, skipping
collisions. `keep_files` (five by default), `keep_bytes` and `keep_for`
apply together to archives created by this writer during this run. Use
`prune()` to apply retention while idle. Use a dedicated directory with a
single writer. There is no interprocess coordination or sweeping on restart.

`log.volume(64).per_window(100, time.Duration.from_secs(1)).sample_every(2)`
limits 64 category or event keys. Pass the logger by exclusive borrow to
`policy.lazy`, with `.Category` or `log.VolumeKey.Event("timeout")` before
the callback. Filtering precedes deterministic sampling and quota checks.
A stride of zero suppresses all events. New keys over the count or length
limit are suppressed. `take_summary()` returns and clears counters without
emitting a log or resetting any quota.

#### Deferred scalar log fields

Use `log.lazy_fields<S, N>` for a known number of scalar fields and a
message that is already available. Supply the sink type and array length
explicitly. The callback returns a fixed array, in output order. Each
`log.Field` holds a string key and a `Text` (string), `Int` (i64) or
`Bool` (bool) value.

```tn
import std.log as log;

function request_fields(): [log.Field; 3] {
    return [log.Field.Text("path", "/health"), log.Field.Int("status", 200), log.Field.Bool("cached", true)];
}

function main(): i32 {
    let logger = log.memory().json_lines();
    let ctx = log.context("net.http");
    let build = () => request_fields();
    try log.lazy_fields<log.Memory, 3>(write logger, ctx, .Info, "request", build) else { return 1; };
    return 0;
}
```

Filtering happens before the callback. For a short line without inherited
fields, limits or field policies, the logger writes the array directly to
its local buffer. Larger lines may grow on the heap. The callback, closure
and sink may allocate independently. Contextual attributes, redaction,
duplicate checks and limits use the ordinary owned record path.
Use `logger.lazy` to defer the message itself, name an event or include
other types such as nested objects.

#### Reusing contextual log buffers

`emit` and `lazy` keep small lines and protection paths local to a single
call. Use `log.buffer()` when rendering large records repeatedly. The
same buffer can serve different contexts and destinations sequentially.

```tn
import std.log as log;

function main(): i32 {
    let logger = log.memory().json_lines();
    let app = log.context("api").protect("token", .Omit);
    let write buf = log.buffer();
    let ready = log.message("ready").put("port", 443);
    try logger.emit_into(write buf, app, .Info, ready) else { return 1; };
    try logger.lazy_into(write buf, app, .Debug, () => log.message("details")) else { return 2; };
    return 0;
}
```

Each call borrows the buffer exclusively. The line and field path are
cleared after the call, including on failure. The storage keeps its
capacity until the buffer is dropped. Clearing does not overwrite the
underlying bytes. Give each concurrent producer its own buffer. As for
other sinks, copy the borrowed line during `emit` if you need to retain it.
The buffer only covers formatting. Creating field values, building closures
or copying data inside a sink can still allocate.

### Bounded channels

Use `let pair = sync.channel<T>(capacity);` for separate `pair.sender` and
`pair.receiver` handles. `send` returns the original value on closure and
`receive` returns `none` after draining. Both have nonblocking `try_` forms.
Await `sender.send_async(value, token, deadline)` or
`receiver.receive_async(token, deadline)` for cancellable operations.
A failed registration, missing wait task or provider failure returns
`ChannelError.WaitUnavailable`. As with timeout and cancellation, a failed
send keeps the unsent value in `SendError<T>` for recovery via `into_value()`.
Closing or dropping either endpoint closes the ring. The final owner
discards remaining values. An async transfer first checks cancellation and its deadline, then tries
the queue directly. If blocked, it registers and checks again before
suspending so an intervening change cannot be lost. See the [capacity-one
example](../crates/driver/tests/channel_async.tn).

When another task can close the channel, use the recoverable operations.
Strict `send` requires the channel to stay open until delivery. Strict
`receive` requires a value to arrive before the closed queue drains.
Violating either precondition aborts. Capacity must be positive and fit
in memory.

```tn
import std.sync;

function main(): void {
    let q = sync.Channel<i32>.bounded(4);
    let sent = try q.send_or_closed(42) else (let e) {
        let unsent = e.into_value();
        print(unsent);
        return;
    };
    q.close();
    while (true) {
        let item = try q.receive_or_closed() else { break; };
        print(item);
    }
}
```

Closing wakes blocked senders and receivers. A failed send returns ownership
through `SendError<T>.into_value()`. A receiver can drain queued values before
getting `none`. Use `try_receive` for a nonblocking poll, where `none` can
also mean temporarily empty.

`bounded(n)` allocates a FIFO ring for exactly `n` elements, including values larger than 256 bytes. The capacity stays fixed. Zero and overflowing capacities abort. Closing is idempotent. Receivers can drain queued values after closure, and dropping the channel drops the remaining values in FIFO order.

| Operation | Result |
| --- | --- |
| `send(move value)` | Waits for space. Aborts on closure. |
| `try_send(move value)` | Returns immediately with success or a `SendError<T>` of kind `Full` or `Closed`. |
| `send_or_closed(move value)` | Waits for space or returns the unsent value on closure. |
| `receive()` | Waits for a value. Aborts when closed and drained. |
| `try_receive()` | Returns `none` if empty. |
| `receive_or_closed()` | Waits for data or returns `none` when closed and drained. |
| `send_cancellable(move value, token, deadline)` | Returns `Result<void, SendError<T>>`. |
| `receive_cancellable(token, deadline)` | Returns `Result<T, ChannelError>`. |

All recoverable sends return `Result<void, SendError<T>>`. Inspect `error.kind` and call `error.into_value()` to recover ownership, even for a non-copyable value. Dropping the error drops the value.

```tn
import std.sync;
import std.time;
import core.cancellation as cancel;
import alloc.string as strs;

function enqueue(
    write q: sync.Channel<strs.String>, move message: strs.String,
    read token: cancel.CancelToken, deadline: time.Deadline,
): strs.String? {
    let ok = try q.send_cancellable(move message, token, deadline) else (let error) {
        return error.into_value();
    };
    return none;
}
```

Pass an absolute monotonic `time.Deadline`, or `time.Deadline.never()` to wait until cancellation or a channel event. Both `CancelToken.new()` and `CancelToken.signaled()` wake blocked operations. Each attempt checks cancellation (`Cancelled`) and then expiry (`TimedOut`) before transferring a value. An interrupted receive leaves the queue intact. A drained, closed channel returns `Closed`. Blocking waits park the thread, so a peer must be able to make progress independently.

### Running commands and pipelines

```tn
import std.process.Command;
import std.process.Pipeline;
import std.time.Duration;

function main(ctx: std.context.ProcessContext): i32 {
    let version = try Command.builder("git").arg("--version").output(ctx.processes)
        else { return 1; };
    if (!version.success()) { return 2; }

    let plan = Pipeline.new()
        .command("git", ["--version"])
        .command("git", ["hash-object", "--stdin"])
        .timeout(Duration.from_secs(5))
        .output_limit(1048576);
    let result = try plan.output(ctx.processes) else { return 3; };
    if (!result.success()) { return 4; }
    return 0;
}
```

Use installed programs or explicit executable paths. For native OS paths
use `Command.builder_path(path.as_slice())`. Pass each argument separately
with `arg`, `args` or `arg_path`. No shell expands metacharacters. Set
`cwd`, `env`, `env_remove`, `env_clear` and `lifetime` on the builder.
For a custom pipeline stage use `.stage(move cmd)` with a configured
`Command`. The pipeline replaces its stream routing and preserves its lifetime
policy. Shorthand stages and the capture builder default to managed groups.

Call `.input(bytes)` with a byte slice to send a snapshot to the first
child. The caller can reuse the plan. Each call closes stdin after sending
the bytes and drains both output pipes while writing. The result owns final
stdout, shared stderr, the final status and every stage status in launch order.
Check `result.success()` for all stages. A nonzero exit is a normal result.
A spawn failure includes the zero-based stage index.

Each captured stream defaults to 8 MiB. Set both with `output_limit`, or
use `stdout_limit` and `stderr_limit` separately. `.cancellation(token)`,
`.deadline(until)` and `.timeout(span)` cover the whole run. The earliest
deadline wins. Launch is synchronous and cleanup waits for child exit.
Limit, timeout and cancellation errors carry partial output. If no process
started, the status list is empty and the final status is unavailable.

To supply your own pipe ends use `cmd.run_piped(ctx.processes,
PipeBindings.new().stdout(move writer).timeout(span))`. Drain the other
end concurrently for large outputs. Use `spawn_piped` for manual control.
`child.try_wait()` returns `Ok(none)` while running. A returned exit
status discharges the wait obligation.

### File permissions

```tn
let current = try file.permissions() else (let e) { return Err(e); };
let changed = file.set_permissions(current.with_readonly(true));
```

Use `file.metadata()` for the full record on the open handle.
`dir.permissions(path)` refuses links, including a final link, matching
`dir.set_permissions(path, permissions)`. Use `dir.metadata(path)` to inspect
the link itself. On Windows the portable setting is the read-only attribute.
It does not replace an ACL or determine effective access.

```tn
let policy = Permissions.unix().owner(Access.ReadWrite).group(Access.Read).build();
let changed = dir.set_permissions("report.txt", policy);
```

Import `std.fs.Permissions` and `std.fs.Access`. Unspecified classes start
with no access. The last assignment for a class wins. The example sets
0640 on POSIX. Windows returns `Unsupported` when applying a Unix mode.
`Permissions.try_from_mode(bits)` rejects bits above 07777, while
`from_mode` keeps the low twelve bits. On a POSIX snapshot,
`with_readonly(true)` removes all write bits and `with_readonly(false)`
sets owner write. Keep the original snapshot to restore all prior rights.
For private creation use `DirUnix.open_with_permissions` at open time.

### Directory watch scope

Import `std.fs as fs`. For directory watches, `fs.WatchOptions.default()` observes direct children.
`fs.WatchOptions.scope(.Direct)` spells out the same choice. Pass
`fs.WatchOptions.scope(.Recursive)` to include subdirectories. The boolean
constructor remains available. On overflow rescan the watched tree.

### Typed environment variables and arguments

Import `std.cli as cli` to declare arguments.
`cli.Parser.new("tool").flag("verbose").option("jobs")` declares long names only.
Pass a second argument to add a short form, as in `.option("jobs", "j")`.
The earlier empty short name is still accepted. Empty long names, duplicate
names and invalid short forms are rejected when parsing.

```tn
let port = std.env.arg_or<u16>(ctx.environment, 1, 8080);
let jobs = std.env.var_as<u32>(ctx.environment, "JOBS");
```

`arg_as<T>` and `var_as<T>` require a value. `arg_or<T>` and `var_or<T>`
take a default for missing inputs only. All four return
`Result<T, std.env.VarError>`. Index zero is the program name. The typed
functions use exact OS input and `core.parse.FromText`. Non-UTF-8 input
returns `NotText`. An empty string reaches the parser and can produce
`Parse(Empty)`. Use `std.cli` to declare named options and positionals.

### Async subprocesses and graceful shutdown

Inside an async function, use the same reusable builder or pipeline.

```tn
let plan = Command.builder("filter").arg("--quiet").input(bytes)
    .output_limit(1048576).deadline(until).cancellation(token);
let reply = await plan.output_async(ctx.processes);
```

`Pipeline.output_async` has the same ordered statuses, shared stderr,
partial output and cleanup as synchronous capture. Use
`await cmd.run_piped_async(ctx.processes, move ends)` with
`PipeBindings` for explicit pipes. Drain large outputs concurrently.
A launch runs on a worker. Native process creation already in progress
must return before cleanup can finish.

For manual ownership, use `await cmd.spawn_async(ctx.processes)`.
Pipe readers and child stdout/stderr offer `read_async(write buf)`,
`read_async_until(write buf, until)` and
`read_async_cancellable(write buf, token, until)`. Writers and child
stdin mirror these with `write_async` and a read-only slice. The count
can be partial. Zero on a nonempty read means EOF.

Stream views borrow the child through their last use. Finish pending
I/O before calling `wait`, `detach`, `force_stop` or `shutdown`. A callback
passed to `Command.run` may use `RunningChild` and its streams only
within the callback.

Children and signal watchers have `wait_async()`, `wait_async_until(until)`
and `wait_async_cancellable(token, until)`. On children, unbounded
`wait()` and `wait_async()` close piped stdin before waiting. For bounded
or cancellable waits, call `close_stdin()` explicitly if the child needs
EOF. Timeout and cancellation preserve the child and any still-open
stdin. Drain large stdout and stderr concurrently or use capture. Pending signal kinds take priority.

`Shutdown.new().grace_period(span).deadline(until).cancellation(token)`
configures `child.shutdown(options)` or `await child.shutdown_async(options)`.
Both take responsibility for reaping. They close stdin and request SIGTERM
on Linux. On Windows cooperation relies on EOF. Grace defaults to two
seconds. Grace expiry forces termination and returns the exit status.
Deadline expiry or cancellation forces cleanup and returns the wait error.

### HTTP and TLS by URL

`Url.parse` and `Url.parse_view` validate HTTP, HTTPS, WS and WSS URLs.
They expose a typed origin, an ASCII DNS name or a numeric IP endpoint, the
authority used as Host, the effective port and the request target. The request
target preserves encoded path and query, adds `/` for an empty path and leaves
the fragment accessible through `fragment()` for local use. `same_origin`
compares scheme, normalized name or binary address, and effective port.

Call `base.resolve(reference)` or `base.resolve_view(reference)` to resolve
a URI reference such as a Location field against the base URL. References can
supply a new scheme and authority, inherit the scheme with `//host/path`,
or use the base origin. The resolver removes literal dot segments from a
supplied path and preserves percent escapes and query bytes. A query-only
reference keeps the base path. An empty or fragment-only reference keeps the
base request target. The result carries the fragment from the reference when
present. These methods perform URL resolution locally. The caller decides
whether to follow a redirect.

Use `request_following_redirects` or `request_following_redirects_async` for
opt-in redirects, under `std.net.http` for HTTP and `std.net.http.tls` for HTTPS.
These entry points preserve GET or HEAD across 301, 302, 303, 307 and 308.
They return a redirect response as-is when it has no Location. Multiple
Location fields are rejected. The policy sets a limit of up to 32 hops and
can opt in to changing origin within the same scheme. A scheme change,
including an HTTPS downgrade, returns an error. After leaving the original
origin, subsequent hops omit all caller-supplied headers and the TLS client
identity. The same network capability, cancellation token and absolute
deadline apply throughout the chain and to the final response body.

Use `request_url`, `request_url_headers`, or `request_url_upload` and their
`_async` forms for HTTP. They derive Host and target from the URL. Hostnames
use the authorized resolver followed by Happy Eyeballs; IP literals connect
directly. The supplied deadline also covers the response and streamed body.

For sequential client exchanges, use `request_persistent_url` or its
`_async` variant. HTTPS uses `std.net.http.tls.request_persistent` and
`request_persistent_async` with the usual TLS options. Read the response to its
message boundary, then check `can_request_next()` and call
`next_request(url, method, headers, body, token, deadline)` on the same response
object. The new URL must have the same normalized origin. The next call
replaces the previous response state and uses the supplied token and deadline.
For POST or PUT, write the body and call `finish_upload()` as in a one-shot
exchange. Dropping an unfinished response releases the transport. The client
does not reuse connections after `Connection: close`, HTTP/1.0,
closure-delimited responses, or unexpected bytes buffered beyond the previous
response. The client checks the HTTP parser, the TLS engine when present,
and the socket for input pending at the reuse boundary. On TLS, unread records
can cause the connection to be discarded conservatively. A stopped or invalid
request detected before starting preserves the finished exchange. A transport
failure once I/O begins ends reuse. The caller gets the error directly and
chooses whether to retry.


For an origin-scoped HTTP/1.1 connection pool, use `new_client_pool` or
`new_client_pool_async`. HTTPS has `std.net.http.tls.new_pool` and
`new_pool_async`; its constructor binds the roots, identity, verification
policy and HTTP/1.1 ALPN for the life of the pool. Each pool snapshots the
network authority and accepts only URLs in its initial origin.

Reserve with `reserve_client` (or `std.net.http.tls.reserve_pool`), then pass
the lease to `request_on_lease`. The asynchronous variants use an `_async`
suffix. Use `pooled_status`, `pooled_headers`, and the `pooled_*_body`
operations on the lease. Return a completed exchange with `release_client`
(or `std.net.http.tls.release_pool`) to make its connection available again.
Dropping the lease discards its connection and frees the seat. Independent
tasks can reserve and return their own leases through a shared pool reference
using `try_reserve_client` and `return_client`, with `_async` suffixes for
asynchronous transports. HTTPS provides `try_reserve_pool` and `return_pool`
with the same variants. These reservations return immediately when either
limit is full. The pool protects its slots during reservation and return.
Each task owns its lease during request and response I/O. For a completed response that closes its connection, use
`pooled_wait_for_peer_close` or `pooled_wait_for_peer_close_async` before
returning the lease to confirm the peer's closure under the exchange budget.
HTTPS confirms the authenticated TLS shutdown.

`PoolOptions` sets the per-pool connection limit, header limit, maximum idle
time and maximum connection age. A full pool returns `Busy` immediately.
Expiry is checked on reservation, reuse and return. `expired_at_reserve`
counts only discards during reservation. A connection that fails the idle
probe may be replaced before a request starts. Errors after the start of a
request are returned without replay.

For a shared pool limit, call `PoolBudget.new(capacity)` with a positive
capacity and bind the budget using `pool.bind_budget(budget)` before the
pool allocates its first slot. HTTP and HTTPS pools can share the same budget
across origins. `budget.in_use()` counts outstanding reservations and idle
connections. Temporary sockets opened while racing connection attempts
under one reservation are outside this count. A reservation requiring a
new permit returns `GlobalBusy` immediately if the budget is full. An idle
connection retains its permit
until it closes. Call `pool.evict_idle()` to close that pool's cached
connections and return their permits. The result counts the connections
evicted.

To wait for capacity, call `pool.enable_wait_queue(limit)` before the first
reservation and use `reserve_client_wait` or `reserve_client_wait_async`.
HTTPS provides `reserve_pool_wait` and `reserve_pool_wait_async`.
`PoolBudget.with_wait_queue(capacity, waiters)` enables a shared waiter
limit across bound pools. A queued reservation is charged to the local
queue and to the configured shared queue. A full queue reports
`WaitQueueFull` or `GlobalWaitQueueFull`. The wait returns `TimedOut` or
`Cancelled` under the caller's original deadline and token. Availability
wakes current waiters, which compete for capacity without a FIFO guarantee.
Each queue supports up to 4,096 waiters. A pool with an ordinary
`PoolBudget.new` returns `GlobalBusy` when only the shared quota is full. If
another pool holds an idle connection, its permit becomes available when it
closes or that pool evicts it.

Import `std.net.http.tls` to use `request` and `request_async` for HTTPS, or
`connect_websocket` and `connect_websocket_async` for WSS. These calls take
explicit roots and a verification-time policy and authenticate the DNS name
or literal IP in the URL. Use `tls.VerificationTime.system_clock()` to sample
UTC at the start of each TLS handshake, or `from_unix_seconds(...)` for a
fixed instant. Both policies also work in transport-level client and server
configurations. Session resumption requires a fixed instant until resumed
authentication can be checked against a fresh clock snapshot. For a literal IP they require an exact `iPAddress` SAN and omit
SNI. They require ALPN `http/1.1`. At the transport level, use
`TlsClientConfig.new_for_ip` or `new_for_ip_with_options` with a `SocketAddr`.
`accept_request` and
`accept_websocket` in this submodule and their async variants consume
connections accepted from a TCP listener, using the configured TLS identity
and the same operation deadline and cancellation token.

For a validated `MethodToken`, use `request_url_with_method` in `std.net.http`
or `request_with_method` in `std.net.http.tls`, with `_async` variants for both.
Pass `none` for a request without a body or supply a known or chunked length and
stream it with `write_body` and `finish_upload`. These calls validate headers
before opening a connection and derive Host and the request target from the
URL. The HTTPS variant also accepts the TLS options from `request_with_options`.

Use `tls.TrustStore.from_system()` to snapshot platform trust anchors on
Windows or Linux. Use `from_pem` or `from_der` to select only application-supplied
anchors. Each TLS configuration retains the snapshot it receives.

To require offline revocation checks, call `store.with_required_crls(lists)`
with complete DER lists for the chain issuers. The resulting trust snapshot
checks each handshake and can be supplied to HTTPS, WSS or the TLS client
and server configurations. Missing, expired or unauthenticated CRLs surface
as `RevocationUnavailable` and a verified revocation as `CertificateRevoked`.
Required revocation checks and session resumption are mutually exclusive.

Create a named TLS server configuration with `TlsServerConfig.new_routed`.
Each `TlsServerRoute` has a `DomainName`, a server identity and optional client
trust roots. The default identity and its client policy apply when the client
omits SNI. For supplied SNI, the name must match a configured entry. Prepare
the configuration before publishing it with `TlsServerConfigSlot.replace()`.
`accept_request_from_slot` and `accept_websocket_from_slot`, with their async
variants, snapshot the current publication after accepting TCP. Each publication
starts with a fresh session cache. Handshakes that already hold a snapshot can
continue with their original identity and policy.

After consuming the response body, call `wait_for_peer_close()` to wait for
transport EOF within the original request deadline and cancellation scope.
For TLS streams this confirms the peer sent an authenticated `close_notify`.
Unexpected application bytes after the response boundary cause `InvalidResponse`.

Responses expose optional `status_code()` and `version()` accessors after a
final response. Requests expose `method_token()` and `version()`.
`MethodToken.parse` validates standard methods and extension tokens.
Use `request_url_with_method` or `request_url_with_method_async` to send a
token on a plain HTTP URL, with optional request-body framing. The token
is sent in its original case. HEAD responses have no readable body, and
CONNECT requires a separate tunnel API.
`StatusCode.from_number` accepts status codes from 100 through 599.

### HTTP/2 router over TLS

Import `std.net.http.tls as https` and configure `tls.TlsServerConfig`
with ALPN `h2`. Pass the TLS configuration and router once, then serve
connections on an existing listener.

```tn
let server = https.Http2Server.new(move config, move router);
let done = try await server.serve_async(write listener) else (let err) { return Err(err); };
```

Use `serve` for blocking handlers. Both loops accept connections sequentially
until cancelled or an error occurs. The first error is returned to the caller.
Use `serve_once` or `serve_once_async` to drive the accept loop yourself.
These methods return the number of requests dispatched on one connection.
The caller retains the listener and can reuse the server.

```tn
let server = https.Http2Server.new(move config, move router)
    .header_limit(8192)
    .max_requests_per_connection(50)
    .max_connections(10)
    .cancellation(token)
    .deadline(deadline);
let done = try server.serve(write listener) else (let err) { return Err(err); };
```

The header limit defaults to 16,384 decoded bytes per stream including 32
bytes per field. Valid limits range from 16 through 1,048,576. Each connection
serves up to 100 requests by default and sends GOAWAY at its request limit.
`max_connections` bounds a single run of the loop and defaults to unlimited.
Both counts must be positive. Limits are checked before accepting a connection.

There is no default time limit. `timeout(duration)` starts a new budget
before each accept. `deadline(absolute)` caps the entire run, including
subsequent accepts. The earlier limit wins. Cancellation and deadlines cover
accept, TLS, dispatch and response I/O. Handlers should observe `ctx.token`
and `ctx.deadline` during long work. The original `serve_http2` and
`serve_http2_async` functions remain available for borrowed configurations.

The server advertises 64 concurrent streams. `serve_async` and
`serve_once_async` dispatch each request in a structured child task.
Use async body methods in async handlers. The connection task waits for
socket readiness or a notification from a handler. A suspended body reader
resumes when data or EOF arrives. A writer resumes when its previous chunk
has drained. A reset, deadline or cancellation also ends the wait.

The synchronous server keeps a pool of native threads per connection.
Each of the 64 stream slots starts a worker on first use and reuses it
for later requests. Idle workers sleep until dispatch or connection shutdown.
Memory for those threads remains allocated for the life of the connection.

The synchronous server enables TCP_NODELAY. One thread drives TLS and HTTP/2
for the connection. It waits for socket readiness, worker notifications,
cancellation or the absolute deadline. Body readers sleep until data or EOF
arrives. Writers sleep while their previous chunk is pending. A reset or
connection shutdown also wakes blocked handlers. A plain cancellation token
acquires a shared wake event on first use by this server. The event remains
alive until the last token owner releases it.

Both modes let sibling streams progress while a handler waits for input
or for its send window to reopen, subject to connection-wide flow control.
TLS and HTTP/2 session access remains serialized. Protect mutable state
shared by handlers or middleware. The synchronous server joins its workers
before returning, so long-running handlers must check the token and deadline
even when they are doing work outside HTTP I/O.

### Streaming HTTP/2 routes

Use `route_stream` or `route_stream_async` to enter a handler after the
request headers arrive. These routes use the same parameters, middleware
and matching rules as `route` and `route_async`. The latter retain their
original behavior of discarding request DATA and dispatching at END_STREAM.

```tn
import std.net.http as http;
import std.net.http.tls.Http2Streaming;
import alloc.array;

async function echo(read ctx: http.RouteContext): http.RouteReply {
    let head = http.RouteReply.head(200);
    head.headers.push(http.Header("Content-Type", "application/octet-stream"));
    let started = try ctx.begin_response(head) else { return http.RouteReply.text(500, "headers"); };
    let buffer = array.Array<u8>.new();
    buffer.resize(8192, 0);
    while (true) {
        let n = try await ctx.read_body_async(write buffer.slice_mut())
            else { return http.RouteReply.text(500, "read"); };
        if (n == 0) { break; }
        let sent = try await ctx.write_body_async(buffer.slice()[0..n])
            else { return http.RouteReply.text(500, "write"); };
    }
    return http.RouteReply.streamed();
}

function register(write router: http.Router): bool {
    return router.route_stream_async("POST", "/echo", (ctx) => echo(ctx));
}
```

For blocking routes use `read_body` and `write_body`. Read into a nonempty
slice until zero signals EOF. Start a streamed reply once with an empty
body and return `RouteReply.streamed()` to finish it. HEAD, 204 and 304
use ordinary replies. Returning an ordinary response after committing
streaming headers resets that stream. Handlers can also read the input
incrementally and return a single ordinary reply.

Each stream buffers up to 65,535 incoming DATA bytes. The server restores
stream credit as handlers read, and drains unread input when they return.
A write copies at most 16 KiB at a time and waits for room before accepting
more. Successful writes allow the caller to reuse its buffer immediately.
The same deadline and token apply during those waits. A peer reset closes
only the affected stream. The connection token cancels all its handlers.
The HTTP/1.1 listener APIs remain separate.

### HTTP/1.1 server

Use `std.net.http.accept_request` or `accept_request_async` with a TCP
listener, or `receive_request` and `receive_request_async` with an already
connected transport. The legacy `std.http` import resolves to the same module
and types. WebSocket remains available from the same module.

Use `new_http_listener` to give a TCP listener a connection limit and an
exchange timeout. `accept_connection` and `accept_connection_async` wait
for capacity before calling TCP accept, under the caller's admission
deadline. Once accepted, the first request gets a fresh exchange deadline
covering the head, body and response. Dropping the managed connection closes
the transport and releases capacity. `exchange_mut` borrows its request,
and `next_connection_exchange` (or `_async`) advances in wire order after
the previous response finishes.

Obtain a `control_handle` to call `stop` from another task and wake a
pending accept. `drain` and `drain_async` stop admission and wait, up to the
given deadline, for managed connections and dispatched async handlers to
finish. Active exchanges
retain their own deadlines and tokens. The managed next-exchange operation
reports `Stopping` after stop. Dropping the listener closes the listening
socket and stops admission.

Use `serve` with a `ConnectionHandler` to run a blocking dispatch loop
or `serve_async` with an `AsyncConnectionHandler` to run concurrent handlers.
Each callback owns one admitted connection and can choose HTTP or HTTPS.
The connection limit also bounds concurrent async handlers, including
handlers which close their socket before returning. The positive admission
timeout applies to each attempt, including capacity wait. Admission timeouts retry and other admission failures stop the
listener and propagate to the caller. The async loop waits for its handlers
when it leaves. Use `drain_async` on a separate control handle to wait for
connections and running handlers until a caller-supplied deadline. A callback
should call `stop` and leave draining to its supervisor because its own slot
stays active until it returns. Pass finite deadlines and a cancellation token
to callback I/O. The drain deadline bounds the supervisor's wait.

To dispatch connections yourself, use `accept_socket` or
`accept_socket_async`. Each
returns an owned, admitted socket without reading the first request. Move
it to a worker, then call `open_connection` or `open_connection_async` to
start its first exchange. The listener can accept again once the socket
has been handed off and capacity is available. Dropping the admitted
socket releases its connection slot. An open started after the listener
stops returns `Stopping`. The combined `accept_connection` operations
also read the first request head before returning.

For HTTPS, pass the admitted socket to `std.net.http.tls.open_connection`
or its async variant with a server TLS configuration. The handshake uses
the supplied handshake deadline and requires ALPN HTTP/1.1. The first HTTP
exchange gets a fresh deadline after the handshake. The managed HTTPS
`next_connection_exchange` variants enforce the same stop policy.

Use `new_http_listener_with_timeouts` to configure four positive durations
in `ServerTimeouts`. The exchange timeout continues to cap all phases.

- `headers` covers the first request head. On subsequent exchanges it starts
  when a head is already buffered or the first byte arrives.
- `idle` starts after the previous response completes and bounds the wait
  for the first unbuffered byte. Already buffered requests proceed in order.
- `read_body` starts after a valid head and covers the body and trailers.
- `write_response` starts with the final response head and covers all
  body writes, flush and write-side shutdown. Interim and rejection writes
  have a write deadline capped by the same total exchange deadline.

The read and write budgets are absolute. Splitting the body into several
reads or writes does not extend them. The ordinary listener constructor uses
the exchange budget for every phase.

Use `http.Router.new()` for case-sensitive method and path dispatch.
Register `/users/:id` or `/users/{id}` and read `ctx.param("id")` in a
handler or middleware. Parameters capture one nonempty segment. Matching
ignores the query and preserves escapes and trailing slashes. More literal
segments win, then registration order. Duplicate shapes for the same
method and repeated parameter names are rejected. Unknown paths yield
404 and unsupported methods yield 405 with Allow.

Middleware runs in registration order before the handler. Return `none`
to continue or a reply to stop. For `serve_route_async`, mix synchronous
filters with `router.middleware_async((ctx) => async_guard(ctx))` where
`async_guard` is an async function with the same signature as guard.
Register a suspending handler with
`router.route_async("GET", "/users/:id", (ctx) => async_user(ctx))`.
Declare `async function async_user(read ctx: http.RouteContext): http.RouteReply`.
Both registration methods share matching and duplicate checks. Async
dispatch supports both kinds of handler. Synchronous dispatch returns
`InvalidState` for async middleware or a selected async handler. Long-running callbacks must cooperate
with `ctx.token` and `ctx.deadline`. The server checks them before and
after callbacks. Use the lower-level exchange API for streaming handlers.

```tn
let router = http.Router.new();
router.middleware((ctx) => guard(ctx));
let added = router.route("GET", "/hello", (ctx) => http.RouteReply.text(200, "hello"));
let sent = try http.serve_route<net.TcpStream, net.NetError>(router, write request)
    else { return 1; };
```

Here `guard` accepts `read ctx: http.RouteContext` and returns
`http.RouteReply?`. For an asynchronous request, await `serve_route_async`
with the same transport and error types.

A request exposes `method()`, `target()`, `authority()`, `header_bytes()` and
`read_body(write buffer)`. The server accepts HTTP/1.1 origin-form targets,
absolute HTTP and HTTPS targets, and `OPTIONS *`. `authority()` returns
the validated authority from an absolute target or the Host field in the other
forms. The server reads fixed-length or chunked bodies and sends `100 Continue` when the client
expects it and the request has a body. A nonempty buffer receiving zero bytes
marks the end of the body. The limit bounds the request head and trailers and
each response head. Use `accept_request_with_options` or `receive_request_with_options` (and
their `_async` forms) to set a body byte limit, accept HTTP/1.0 requests,
or let the application decide whether to send `100 Continue`. When
automatic continuation is disabled and `expects_continue()` is true,
call `continue_request()` before reading or send a final response. The
server answers `413` if the declared length or accumulated chunk lengths
exceed the configured limit. Optional HTTP/1.0 mode uses its version in the
response, with no chunked framing and one exchange per connection.

Call `begin_response(status, headers, length)` with `BodyLength.Known(bytes)`
or `BodyLength.Chunked`, send data with `write_body(bytes)`, then call
`finish_response()`. For HEAD or 304, `Known(n)` describes the representation
and no body is sent. An absolute deadline and the same cancellation token
cover accept, request reads and response writes. With the one-exchange
entry points, finishing a response shuts down the write side. Dropping the
request releases the transport. Await the I/O operations in the asynchronous
API.

For sequential HTTP/1.1 exchanges on the same server connection, use
`receive_persistent_request` or `receive_persistent_request_async` with an
already connected transport. Read the request through its message boundary,
finish the response, then call `next_request(token, deadline)` on the same
object. This changes its current request and retains any bytes already read
for the next message. Each call takes a fresh budget and applies the original
server limits. A cancelled or expired budget detected before advancing
leaves the finished exchange intact. EOF while waiting for a new head returns
`UnexpectedEof`; a read or framing failure makes the exchange terminal.
Use `begin_response_with_close(status, headers, length, true)` to announce a
final exchange and shut down writes after the response. HTTP/1.0, a request
with `Connection: close` or a response started before the request body is
complete also closes the connection. For asynchronous persistence,
`AsyncTransport` writes must publish the bytes they accept without a separate
flush or shutdown. Drop the request to release the transport after a terminal
error.

### WebSocket

Use `connect_websocket` or `connect_websocket_async` to open a TCP connection
and perform the HTTP/1.1 WebSocket upgrade. Use `upgrade_websocket` or
`upgrade_websocket_async` to consume an already connected transport, including
a TLS stream for secure WebSockets. Pass the Host authority and origin-form
target separately. The same absolute deadline and cancellation token apply
to the upgrade, all message reads and writes, and the close handshake.

`send_text` takes a string and `send_binary` takes a byte slice.
`receive` returns a complete `WebSocketMessage.Text`, `.Binary`, or `.Closed`.
The client reassembles fragmented messages, checks inbound text for valid UTF-8,
and answers pings while receiving. Await these operations on the asynchronous
connection. Pass a header limit and a message limit in bytes. The message
limit covers the assembled payload in either direction and accepts values
from 1 byte through 64 MiB. `close()` sends status 1000. Continue receiving
until `.Closed` to complete the handshake. The client acknowledges a close
initiated by the peer during `receive`.

On a server, use `accept_websocket` or `accept_websocket_async` with a
`TcpListener`. To consume an already connected transport, use
`upgrade_websocket_server` or `upgrade_websocket_server_async`.
Pass the exact origin-form target, including its query if applicable. Pass
`some(origin)` to require an exact `Origin` header value, or `none` to
accept requests regardless of origin. The server negotiates WebSocket
version 13 and enforces client masking. Both endpoints use the same message
API and limits. The server uses the supplied deadline and cancellation token
from TCP accept or entry into the upgrade through the last message operation.

Filesystem authority can open an explicit root with `open_root`, a named target scope with `open_scope`, or the implicit `project` scope with `open_project_root`. These return confined `Dir` values: `..` cannot escape the root and links are not followed. Other provider targets return `Unsupported` where specified. This confinement is an API contract, not a general process sandbox.

`FileSystemAuthority.open_scope(read self, read name: string): Result<Dir, OsError>` uses the running target's scope table; `open_project_root(read self): Result<Dir, OsError>` is `open_scope("project")`. Lookup uses nonempty `TN_PACKAGE_ROOT`, otherwise the OS-reported executable directory, then appends the scope's relative path. `tn run`/`tn test` supply the package root; an installed program without that override finds resources beside its executable, and `project` is that directory. The working directory does not select the resource base. A missing base/directory or dynamic unknown scope is `NotFound`; an undeclared literal name is `E4441`. Declaring a scope grants no authority: callers still need a supplied filesystem capability. See [7.6](07-modules-packages.md#76-buildtn) for declarations, `E4440`–`E4443`, cache identity and build-only installation. Authority and resolution contracts are [Phase 51 §2.21](../docs/plans/phase-51-os-filesystem-process-library.md#P51.2.21.u1); implementations are [scope lookup/base selection](../crates/resolve/src/stdlib.rs) and [literal-name validation](../crates/analysis/src/scope_names.rs), with [scope/install fixtures](../crates/driver/tests/scope_path.rs).

Process streams can be piped, inherited, discarded, closed or backed by an open `File`. `output()` drains stdout/stderr concurrently with bounds. `ManagedGroup` arranges descendant cleanup through a Job Object/process group; it is not a sandbox. `request_stop` sends `SIGTERM` on Linux and returns `Unsupported` on Windows. A child must be waited, stopped or detached; dropping an unsettled child aborts.

```tn
import std.sync;

function main(): void {
    let shared = sync.Shared<i32, sync.Mutex>.new(40);
    shared.write((write value) => { value += 2; });
    shared.read((value) => { print(value); });
}
```

`Shared<T, Policy>.new(move value)` takes ownership of a non-copyable value, including a `Map`, `Array` or `String`. A temporary can be passed directly. Both `Mutex` and `RwLock` keep the value in the wrapper across calls. The `read` and `write` closures borrow it for the duration of the call. Views and iterators must stay inside the critical section. Moving the wrapper transfers ownership, and dropping the final owner drops the current value once.

A parallel loop can capture a local `Shared<Map<K, V>, Policy>` by reference when the compiler can verify that the map came from `Map.new()` or `Map.with_capacity(...)` and retains its default allocator. Both type arguments must be transferable and shareable. Use the wrapper only through `read` and `write` with locally defined callbacks, and use the protected map through its collection methods. An unverified allocator, escaping access, direct field projection or whole-map replacement can prevent this proof. This rule does not give a raw map the `ThreadShareable` property.

On LLVM, directly invoked closures, synchronous lock callbacks and the joined parallel loop body can reuse stack storage for their environments. Closures that escape, suspend, have ambiguous uses or exceed the stack budget keep their ordinary storage rules. Captured owners still drop at their normal lifetime boundary.

### Partitioned concurrent maps

`std.sync.ConcurrentMap<K, V>` owns a fixed set of independently growing maps.
Each operation hashes its key and locks one partition. `new()` uses 16
partitions. `with_partitions(n)` accepts any positive count and treats zero
as one. The key must implement `core.hash.Hashable`.

```tn
import std.sync;

function main(): void {
    let counts = sync.ConcurrentMap<i32, i32>.new();
    counts.insert(42, 0);
    let write first: i64 = 0;
    let write last: i64 = 1000;
    parallel (grainsize: 1) for i in first..last {
        counts.update(42, (write value) => { value = value + 1; });
    }
    let total = try counts.get(42) else { return; };
    print(total);
}
```

| Operation | Result and ownership |
| --- | --- |
| `get(key)` | Returns a snapshot as `V?` when `V.Copyable`. A borrow of internal storage cannot outlive the lock. |
| `inspect(key, (read v) => { ... })` | Borrows the value without cloning its owned data. Works for non-Copyable values. |
| `inspect_view(key, (read slot) => { ... })` | Borrows the stored value as a one-element `Slice<V>`. Read `slot[0]` to access the original storage even for large inline values. |
| `contains_key(key)` | Tests membership for any value type. |
| `insert(key, value)` | Takes ownership of both arguments and drops any replaced entry. |
| `update(key, (write v) => { ... })` | Runs the callback once under the lock if present. Returns false on a miss. |
| `remove(key)` | Drops the entry and reports whether it existed. |
| `take(key)` | Removes the entry, drops the key and returns ownership of the value as `V?`. |

Both inspection methods return `false` on a miss. On a hit they call the visitor
once while holding the partition lock and return `true`. The map retains ownership.
Keep borrowed data inside the callback. Use `inspect_view` when the address matters
because the calling convention can pass an ordinary `read` aggregate by value.

```tn
import std.sync;
import alloc.string as strings;

function main(): void {
    let names = sync.ConcurrentMap<i32, strings.String>.new();
    let name: strings.String = "Ana";
    names.insert(1, move name);
    names.inspect(1, (read value) => { print(value.len()); });
}
```

Keep callbacks short and synchronous. Avoid reentering the map from a callback,
hash, equality comparison or destructor. A partition mutex is nonrecursive and
even different keys can select the same partition. Each operation is atomic.
Use `update` for a read-modify-write sequence. Two separate calls can interleave.

A pooled loop requires transferable, shareable key and value types. The compiler
checks the effects of the concrete hash, equality, destructor and callbacks.
Plain structs and enums can participate, including nested fields and generic
instances. Direct calls on the hasher supplied by the map use the effects of
`core.hash.DefaultHasher`. Calls through an arbitrary hasher retain the
interface's effect ceiling. Unresolved effects, suspension or opaque I/O can
still cause E4720 in CPU work. For a single hot key, measure against
`Shared<Map<...>, Mutex>` before choosing a partition count.

### OS resource lifetimes

OS resources depend on the authority/provider lifetime. OS I/O contributes suspension/opaque effects even if a particular call returns immediately; it cannot be placed in CPU `parallel` code merely because it is usually fast.

Contracts: [Phase 51 §2](../docs/plans/phase-51-os-filesystem-process-library.md). Provider evidence: [filesystem](../crates/driver/tests/os_fs.rs), [confinement](../crates/driver/tests/os_confinement.rs), [standard streams](../crates/driver/tests/os_stdio.rs), [processes](../crates/driver/tests/os_process.rs), [exact environment](../crates/driver/tests/os_env_exact.rs). These links describe repository coverage, not a fresh cross-platform test run.

Dates live in `std.date` (Phase 58), free functions in the style of date-fns. `date(2026, 1, 31)`, `date_time(...)` and `timestamp_from_unix_seconds(...)` validate and return `Result<_, DateError>`; there is no invalid value. `add_months(d, 1)` clamps to the end of the target month (2026-01-31 becomes 2026-02-28), differences truncate toward zero, and `earliest`/`latest`/`clamp_between` order values (`min`, `max` and `clamp` are prelude built-ins). `format(v, "EEEE, d MMMM yyyy")` takes an LDML pattern with English names, `format_iso` writes ISO 8601, and `parse_iso_*`/`parse_date(text, pattern)` report `Parse(index)` for malformed text. Zones come from the tzdb compiled into the runtime and are the same on every target: `zone("America/Sao_Paulo")` is case-sensitive, `to_zoned(t, z)` is total, and `from_zoned_with(v, z, how)` resolves a skipped or repeated wall time the way Temporal does (`Compatible`, `Earlier`, `Later`, or `Reject`, which returns `Nonexistent`/`Ambiguous`). `now()` and `local_zone()` need no authority; like `Instant.now()` they are allowed in `parallel` and rejected in `meta`. The zone tables (about 320 KB) are linked only into a program that reaches a zone operation.

Text by character lives in `std.text` (Phase 59). `for c of text.chars(s)` walks a `string` or `StringSlice` by Unicode scalar (`for c of s` is not defined); `char_indices` also gives each scalar's byte offset. `scalar(c)` and `from_scalar(n)` convert between a `char` and its number (`from_scalar` is `none` for a surrogate or above `0x10FFFF`), and `decode_utf8(bytes, at)` reports a malformed sequence at the same offset `StringSlice.from_utf8` does. The property functions answer from the Unicode Character Database 18.0.0; case mapping is the simple one-to-one mapping (`to_upper('ß')` is `'ß'`), with full string mappings described below. Locale-specific casing is separate. The Unicode property tables are linked when a program reaches a property lookup or similarity operation; the `ascii_*` family never needs them. No `std.text` function is evaluable in `meta`.

`text.normalize_unicode(input, form)` accepts a `string` or `StringSlice` and
returns an owned UTF-8 `String`. The `NormalizationForm` variants are `NFC`,
`NFD`, `NFKC` and `NFKD`. The compatibility forms can change distinctions
such as ligatures, width and enclosed digits.

`text.graphemes(input)` yields `Grapheme` values with an `as_slice()` view.
`grapheme_indices` also reports the zero-based UTF-8 byte offset, and
`grapheme_count` counts clusters without allocating. Iteration copies the input
once into shared storage. Use `graphemes_owned` or `grapheme_indices_owned` to
transfer an existing `String` in place. Each `Grapheme` keeps the shared storage
alive and creates its view without allocating. These operations use Unicode
18.0.0 and link their own data fragment only when used.
See [Phase 61](../docs/plans/phase-61-unicode-normalization-graphemes.md).

Word boundaries follow [UAX #29, revision 49](https://www.unicode.org/reports/tr29/tr29-49.html)
using the vendored Unicode 18.0.0 data. `text.words(input)` yields `Word`
values for segments containing at least one Unicode letter or number.
`text.word_indices(input)` yields `WordIndex { offset, value }` with byte
offsets. `text.word_count(input)` counts these words without allocating.
For example, `text.word_count("d’água 1.234,56!")` is 2.

Use `text.word_segments(input)` to keep punctuation, spaces and emoji.
It yields the same index type for every segment. Use `value.is_word()` to
check the filter and `value.as_slice()` to borrow the original bytes.
All accept `string` or `StringSlice`. The three iterators also accept owned
strings through `words_owned`, `word_indices_owned` and `word_segments_owned`.
Items retain their shared backing text, even after the iterator is dropped.
These are default boundaries without dictionary-based language tailoring.

A view from `s.as_slice()` borrows the bytes of an owned `String`. Finish using
the view, its copies, subslices and byte views before changing or moving `s`.
Use `s.as_slice().to_string()` for an independent copy. For example,
`let part = s.as_slice(); s.push_str(part);` is valid when this is the last
use of `part`. The standard `push_str` and `try_push_str` methods adjust their
input pointer on growth. A view used again after either call would still
refer to the old storage and is rejected.

Use `std.text` for literal search and transformation. Use `std.regex` for patterns.

```tn
import std.text as text;

function main(): void {
    let score = text.similarity("gato", "rato");                // 0.25
    let edit = text.similarity("gato", "rato", .Levenshtein);  // 0.75
    let updated = text.replace_all("azul azul", "azul", "verde");
    let pos = try text.index_of("ação!", "!") else { return; }; // byte 6
    print(pos);
}
```

Literal operations accept `string` arguments or `StringSlice` arguments.
For methods on owned strings or slices, import `std.text.StringText` or
`std.text.SliceText`. The methods accept literal keys and replacements.
Text results own their bytes and survive mutation of the input.

| Operation | Behavior |
| --- | --- |
| `index_of` / `find`, `last_index_of` | First or last UTF-8 byte offset as `usize?`, including overlapping candidates for the last match |
| `contains`, `starts_with`, `ends_with`, `equals` | Exact byte comparison |
| `find_all`, `count_matches` | Non-overlapping offsets or their count |
| `replace`, `replace_all` | Replace the first or every non-overlapping occurrence, with no replacement syntax |
| `substring(s, start, end)` | Half-open byte range, `none` on invalid bounds or a split scalar |
| `strip_prefix`, `strip_suffix` | Remove one occurrence or return `none` |
| `trim`, `trim_start`, `trim_end` | Remove Unicode whitespace at both ends or one end |
| `split`, `split_once` | Keep empty fields in an array of owned strings, or return an optional `TextPair` with `left` and `right` |
| `split_whitespace`, `lines` | Skip whitespace runs, or split on LF and CRLF without a phantom line after a final newline |
| `join(parts, separator)` | Combine an array of owned strings or a slice of string literals |
| `repeat(s, times)`, `reverse(s)` | Repeat the bytes or reverse extended grapheme clusters intact |
| `pad_start(s, width)`, `pad_end(s, width)` | Add one space per missing grapheme, optionally specifying a third `char` argument for the fill. Methods take an explicit fill. |

An empty search string matches every scalar boundary, including both ends.
For example, `text.replace_all("á", "", ".")` produces `.á.`.
`to_uppercase`, `to_lowercase` and `casefold` use full Unicode default mappings,
including expansions and contextual final sigma for lowercase. `capitalize`
titlecases the first scalar only. `equals_ignore_case` compares case-folded
text without normalization. `remove_accents` decomposes to NFD, removes
nonspacing marks with the Diacritic property, then recomposes to NFC.
`soundex` uses American Soundex on the remaining ASCII letters and returns
an empty string if there are none.

`similarity` returns an `f64` between 0 and 1. Select a `SimilarityAlgorithm`
as the third argument to override the default.

| Variant | Meaning |
| --- | --- |
| `.Trigram` (default) | Jaccard score of distinct trigrams. Runs of Unicode letters and numbers are lowercased with simple mapping and padded with two leading spaces and one trailing space. No trigrams gives 0. |
| `.Levenshtein` | One minus edit distance divided by the longer scalar count |
| `.DamerauLevenshtein` | The same normalization with unrestricted transpositions of adjacent scalars |
| `.JaroWinkler` | Jaro score with a shared-prefix bonus above 0.7 |

The last three variants compare case-sensitive Unicode scalars. Two empty inputs
score 1 for these variants. Call `normalize` explicitly for canonical equivalence.
`word_similarity(query, input)` finds the best contiguous trigram extent.
`strict_word_similarity` requires whole words. `fuzzy_match(query, input, threshold)`
checks the first score against an inclusive threshold and rejects values outside
0 through 1. These operations follow the model of
[PostgreSQL pg_trgm](https://www.postgresql.org/docs/current/pgtrgm.html)
using TypedNative Unicode data. Results may differ from database locale rules.
Edit comparisons and best-extent searches can take quadratic time. Use short
candidate strings for fuzzy search.

JSON uses an owned tree of `JsonValue` variants `Null`, `Bool`, `Number`, `String`, `Array`, and `Object`. Object members keep insertion order, including duplicate keys. `JsonNumber` holds its original spelling without rounding, including exponents and `-0`. `parse_number` validates a standalone number from a `StringSlice`, and `number_text` borrows its spelling.

`parse` takes a `string`, `parse_slice` takes a validated `StringSlice`, and `parse_bytes` validates an `alloc.array.Array<u8>` as UTF-8 before parsing. They return `Result<JsonValue, JsonError>`. The error exposes `kind`, `offset`, `line`, and `column`. The offset counts bytes from zero. Lines and byte columns start at one, with CRLF counted as one line ending. The parser rejects isolated UTF-16 surrogates in Unicode escapes. `stringify` returns a compact UTF-8 `Result<String, JsonWriteError>` and escapes embedded control characters. Both directions allow up to 128 nested arrays or objects.

`std.json` also provides `parse_document`, `parse_document_slice`, and `parse_document_bytes`. These return an owned `JsonDocument` with a private copy of the source and a flat node table in an arena. The document preserves member order, duplicate keys, decoded strings, and the original number spelling. Releasing the document releases its arena buffers. The node table uses 12-byte entries through a source length of 4 GiB minus one byte and keeps full-width offsets for larger inputs.

Begin traversal with `document_root`. `document_kind` identifies a node, `document_len` counts array elements or object members, and `document_first` and `document_next` traverse siblings in order. `document_bool` returns a boolean value. `document_key` and `document_text` return text handles for object keys, strings, and numeric lexemes. Pass the originating document with every `JsonNode` or `JsonText` handle. Use `document_text_equals`, `document_text_len`, and `document_text_byte` to read text in place, or `document_text_copy` for a `String` that can outlive the document.

`parse_document_owned(move input)` adopts a `String` without copying its bytes. It keeps the source's allocator. Supply a system-backed `String` when the input must stay outside the collector. The arena itself uses system memory in either runtime mode.

Use `reparse_document(write doc, input)` or `reparse_document_slice(write doc, input)` to replace the document in place and retain its buffer capacities. Obtain new handles after each call. On a parse error, the document contains a null root and its buffers remain available for a retry.

`document_text_append` appends an entire text range to a caller-owned `String`. `document_text_hash` continues a caller-supplied 64-bit FNV-1a state over that range. Both resolve the handle once and access the text inside the document.

`stringify_into` clears and reuses the caller's `String`. It leaves the buffer empty on a depth error. `stringify_document` and `stringify_document_into` write the document directly and preserve member order, duplicates and numeric lexemes. The `_into` form clears and retains the destination's capacity.

For repeated typed reads, `plan_fields` accepts an `Array<string>` of up to 64 distinct external names. Build it once and call `select_fields` for each object. Use the resulting indices, the same plan and the unchanged object with `selected_required`, `selected_optional` or `selected_or`. The field number is its position in the plan. Unknown members are ignored. Duplicate recognized keys produce an error when their field is read, and optional JSON null remains absent.

The document parser builds a structural index with one bit per source byte, rounded up to 64-bit words. It marks punctuation outside strings, unescaped quotes and the starts of unquoted values. The grammar pass uses it to skip whitespace and the count of value starts to reserve nodes. The index uses SIMD on supported targets and a scalar path elsewhere. Reparsing reuses the index capacity. `parse_document_bytes` validates UTF-8 before the index pass, skipping ASCII blocks during validation. The grammar pass still validates values and reports source positions.

Run `python scripts/bench_json.py twitter.json --tn <path-to-tn>` with the [simdjson benchmark fixture](https://raw.githubusercontent.com/simdjson/simdjson/master/jsonexamples/twitter.json). The benchmark reports the median throughput in GB/s for parsing into the owned tree and for serializing a prebuilt tree. Both timings include releasing each result. The fixture is embedded and warmed up before measurement. Pass `--count-allocations` to count heap allocations and frees per parse or stringify operation in a separate build. Pass `--compare-document` to compare `JsonValue` and `JsonDocument` on parse plus drop, with drop also measured in a separate timing pass. The two flags can be combined to compare allocations and frees. Pass `--compare-document-reuse` to compare copying the input, adopting a prebuilt `String`, and reparsing into retained buffers. Pass `--gc` to run the benchmark with the collecting runtime.

With the LLVM backend, `std.toml.parse` accepts a `string`, `parse_slice` accepts a UTF-8 `StringSlice`, and `parse_bytes` validates an `Array<u8>`. A successful document returns a `TomlValue.Table` with owned entries. Scalars retain their TOML types. Local dates, local times, local date-times and offset date-times use distinct variants. Time fractions retain nanosecond precision, and offsets are represented in signed minutes. `TomlError` contains a message, a 1-based line and a 1-based byte column. The parser follows [TOML 1.1](https://toml.io/en/v1.1.0) using the vendored tomlc17 backend, which limits a dotted path to ten components and arrays and tables to 16,384 items each.

`std.toml.stringify` takes a root `TomlValue.Table` and returns `Result<String, TomlWriteError>`. It writes root entries as assignments, nested tables as inline tables, and arrays of tables as arrays of inline tables. The tree retains values and types. Source comments and formatting are outside that representation. The writer rejects duplicate keys, invalid date and time fields, and containers outside the parser's size and nesting limits.

To convert a struct explicitly, implement `ToJson` and `FromJson` or `ToToml` and `FromToml` in the corresponding format. Call `to_value<T>` before `stringify` and `from_value<T>` after `parse`. Both formats provide conversions for `bool`, `i8`, `u8`, `i16`, `u16`, `i32`, `u32`, `i64`, `u64`, `isize`, `usize`, and `alloc.string.String`. Narrowing rejects out-of-range integers. JSON decodes `i64` from integer literals in range. Structs can compose other conversions by implementing the same interfaces.

Build an object or table with `put_field` and `put_optional`. Use the external name in both the writer and reader to rename a field. On decode, `required_field` reports missing fields and `field_or` uses the supplied default when the key is absent. `optional_field` returns `none` for absent keys in either format and for JSON `null`. `put_optional` omits `none`. Field helpers report duplicate keys and invalid values for the field they read, using its external name. Conversion errors use `JsonDecodeError` or `TomlDecodeError`.

#### Dates in JSON and TOML

Import `std.date` and the chosen format. Handwritten converters use
`to_value`, `from_value`, `put_field` and `required_field` as for other
scalars. Derive uses the same conversions, including inside containers.

| Type | JSON string | Native TOML field |
| --- | --- | --- |
| `date.Date` | `"2024-02-29"` | `2024-02-29` |
| `date.DateTime` | `"2024-02-29T12:30:00.000000001"` | `2024-02-29T12:30:00.000000001` |
| `date.OffsetDateTime` | `"2024-02-29T12:30:00.123456789-03:30"` | `2024-02-29T12:30:00.123456789-03:30` |
| `date.Timestamp` | `"2024-02-29T16:00:00.123456789Z"` | `2024-02-29T16:00:00.123456789Z` |

Use `OffsetDateTime` to retain the local clock and signed offset in minutes.
Construct it with `date.offset_date_time(local, minutes)` or
`date.parse_iso_offset_date_time(text)`. Offsets range from −23:59 to +23:59.
Zero is written as `Z`. Convert to an instant with `date.to_timestamp(value)`.
A `Timestamp` requires an offset on input and always writes UTC. The last two rows
above represent the same instant. Neither representation carries an IANA zone ID.

```tn
import std.date as date;
import std.json as json;
import std.toml as toml;
import alloc.string as strings;

@derive(Json, Toml)
struct Event {
    start: date.OffsetDateTime,
    recorded: date.Timestamp?,
}

function main(): i32 {
    let event = try toml.decode<Event>("start = 2024-02-29T12:30:00.123456789-03:30") else { return 1; };
    let wire = try json.encode<Event>(event) else { return 2; };
    let copy = try json.decode_slice<Event>(wire.as_slice()) else { return 3; };
    if (copy.start.offset_minutes != -210 || copy.start.local.nanos != 123456789) { return 4; }
    return 0;
}
```

A `DateTime` never infers a zone. JSON uses the ISO grammar of `std.date`.
TOML requires the matching native type. A standalone local time stays a
`TomlTime`, and a TOML document still needs a table at the root. The TOML
writer reports `InvalidDateTime` for years outside 0001–9999. Precision is
numeric, so trailing fractional zeros and the original choice of separator
need not survive a round trip. The TOML parser rejects nonzero digits
beyond the ninth decimal place.

For code constructing `TomlTime` directly, the fifth argument
`submicro_nanos` holds the remaining 0–999 nanoseconds. Append `0` to a
previous four-argument constructor call for microsecond precision.
The complete fraction is `microsecond * 1000 + submicro_nanos`.

#### Deriving conversions

Use `@derive(Json)`, `@derive(Toml)` or both formats on a nonempty struct or enum. Import each selected module in the same file. The compiler generates the same interfaces as the explicit conversions. A nested struct can implement those interfaces manually.

Select individual directions with `ToJson`, `FromJson`, `ToToml` and `FromToml`. For example, `@derive(ToJson, FromToml)` writes JSON and reads TOML. You can implement the other directions explicitly on the same type. Each format shorthand selects both directions. Selecting one direction twice is an error.

```tn
import std.json as json;
import std.toml as toml;
import alloc.string as strings;

@derive(Json, Toml)
struct Config {
    @serde(rename = "app-name") name: strings.String,
    @serde(default = 8080) port: u16,
    enabled: bool?,
}
```

Use `json.from_value<Config>(value)` and `toml.to_value<Config>(config)` as with a handwritten implementation. Defaults accept numeric, boolean and string literals and apply only to absent fields. Use `@serde(default_with=make_name)` for a zero-argument function that returns the field type. It runs only when no accepted spelling is present. A duplicate or malformed field still fails. Optional fields already default to `none`. Repeated external names within a direction are rejected. Unknown input fields are ignored by default.

Use `@serde(flatten)` to share the enclosing JSON object or TOML table with another struct.

```tn
import std.json as json;
import std.toml as toml;

@derive(Json, Toml)
struct Address {
    @serde(alias = "zip") postal_code: i32,
}

@derive(Json, Toml)
@serde(deny_unknown_fields)
struct Customer {
    id: i32,
    @serde(flatten) address: Address,
}
```

Both `{"id":1,"zip":123}` and `{"id":1,"postal_code":123}` decode to the same customer. Writing uses `postal_code` alongside `id`. TOML accepts the same two keys in the root table. The wrapper name `address` never appears in the data or in conversion error paths.

- Structs may use type and const arguments. You can import an exported struct by name or through a module alias, including through a chain of single-name `export import` declarations. Attributes and field types use the defining module’s scope. Each expanded struct needs derives for the directions in use. Other fields can still use handwritten conversions. Apply field attributes to the members of the flattened struct. The wrapper accepts `skip_serializing` to make the group input-only.
- Expansion follows field order and each declaration's own `rename_all`. Each direction checks its own names. An input alias can conflict with another readable field. Giving a field twice, including via two aliases, is a duplicate on input.
- If any participating declaration sets `deny_unknown_fields`, the reader checks the union of readable keys and aliases once. A regular nested object or table keeps its own policy.
- Recursive expansion is rejected. A derived type can expand up to 64 levels and 4,096 flattened groups per format.

**Optional groups and extra keys.**

```tn
import std.json as json;
import std.toml as toml;
import alloc.collections as c;
import alloc.string as s;

@derive(Json, Toml)
struct Page<T> {
    @serde(alias = "cursor") start: T,
    limit: i32,
}

@derive(Json, Toml)
struct Request {
    @serde(flatten) page: Page<i32>?,
    @serde(flatten) extra: c.Map<s.String, s.String>?,
}
```

Reading `{"label":"home"}` sets `page` to `none` and stores `label` in `extra`. Reading `{"cursor":1,"label":"home"}` reports a missing `limit`. Any readable key or alias activates the group, even a JSON null. The containing value must be an object or table even when no group is present. A present group follows normal decoding rules. An absent group writes no keys. A group that writes no keys will read back as absent.

A flattened `Map<String, T>` collects remaining keys after all readable names and aliases have been reserved, regardless of field order. It is an explicit destination for extra keys even under `deny_unknown_fields`. Duplicate keys and values incompatible with `T` are errors. Only one map can handle remaining keys per direction. A required map defaults to an empty map. An optional map reads as `none` when no extra keys remain. Both `none` and a present empty map write zero keys. An extra key activates every optional flattened group enclosing the map, so required siblings in those groups must also be present.

For a type with a flattened map, `json.encode` and `toml.encode` return `DuplicateKey` if a map key conflicts with a reserved name in that type, including an absent group's names. Derived encoders check each emitted child in its own scope, including enum payloads, optional values, arrays and map entries. Omitted fields skip this check. Validation uses the existing tree and runs no converter or skip predicate a second time. The infallible `to_value` conversion still constructs the raw tree without validating dynamic collisions.

Use `json.encode<T>(value)` or `toml.encode<T>(value)` for an owned `alloc.string.String` in a result with the format's write error. Use `decode<T>(text)` for a `string` and `decode_slice<T>(text.as_slice())` for an owned string. Both entry points call the existing parser and conversion interfaces, including handwritten implementations. The intermediate value tree is dropped on success and failure. A `JsonReadError` or `TomlReadError` distinguishes `Syntax` (parser error with line and column) from `Conversion` (detailed issue with path and cause). TOML writing still requires a table at the root.

```tn
import std.json as json;
import std.toml as toml;
import alloc.string as strings;

@derive(Json, Toml)
@serde(rename_all = "camelCase", deny_unknown_fields)
struct Account {
    @serde(alias = "id", alias = "old_id") user_id: u64,
    @serde(rename = "display-name") full_name: strings.String,
    @serde(skip) token: strings.String,
    @serde(skip, default = 3) retries: i32,
}

function main(): i32 {
    let account = try toml.decode<Account>("id=7\ndisplay-name='Ada'") else { return 1; };
    let text = try json.encode<Account>(account) else { return 2; };
    let copy = try json.decode_slice<Account>(text.as_slice()) else { return 3; };
    if (copy.user_id != 7 || copy.retries != 3) { return 4; }
    return 0;
}
```

- `rename_all` transforms struct keys, enum variant names and named enum payload keys. The supported rules are `camelCase`, `PascalCase`, `snake_case`, `SCREAMING_SNAKE_CASE`, `kebab-case`, `SCREAMING-KEBAB-CASE`, `lowercase` and `UPPERCASE`. The last two concatenate words. Explicit `rename` takes precedence. Case conversion leaves tag keys and positional keys such as `value0` unchanged.
- `alias` accepts another spelling on input for struct fields and enum variants. Repeat it for more spellings. Writers always use the canonical name. Name collisions are compile errors. Supplying two spellings of one field in the same input is a duplicate, even if the values agree.
- `@serde(default)` supplies the type's usual empty or zero value, including an empty dynamic array or map. Use a factory for types without an implicit default. Optional fields already default to `none`.
- `@serde(serialize_with=write_code, deserialize_with=read_code)` supplies a field converter per direction. The writer takes `read T` and returns a `JsonValue` or `TomlValue`. The reader takes a borrowed value tree and returns `Result<T, JsonDecodeIssue>` or `Result<T, TomlDecodeIssue>`. For an optional field, `T` is the present type. The derive handles omission and prefixes conversion errors with the input key. When targeting both formats, use `json_serialize_with`, `json_deserialize_with`, `toml_serialize_with` and `toml_deserialize_with` to select different functions. A quoted qualified name is allowed. See the [custom code and defaults example](../crates/driver/tests/serde_hooks.tn).
- `skip` omits a struct field on output and initializes it locally when reading. Use a literal `default`, or rely on `none` for optional fields, zero for numbers, false for booleans and empty strings, dynamic arrays or maps. Other skipped types require a suitable default or an optional field. Combining `skip` with `alias` or `rename` is invalid.
- `skip_serializing` keeps the field on input only. Its normal required, optional or default rules still apply.
- `skip_deserializing` keeps the field on output only. Reading uses the same local initialization rules as `skip`. An input key for this field is unknown unless another readable field accepts it. Input-only and output-only fields may share a wire name.
- `@serde(skip_serializing_if = is_zero, default = 0)` calls a predicate such as `function is_zero(read n: i32): bool { return n == 0; }` once per write. A true result omits the field. A qualified function name can be quoted, as in `skip_serializing_if = "filters.is_zero"`. The predicate borrows the whole field, including the optional wrapper if present. To read back an omitted field, make it optional or supply a default.
- `deny_unknown_fields` checks the current struct or selected enum variant. Aliases are accepted. Keys for skipped fields and other variants are rejected. Each nested declaration controls its own policy. The detailed error path uses the spelling found in the input.

The derive supports ordinary type parameters on structs and enums. The compiler preserves existing bounds and adds conversion bounds to the declaration only for parameters used by fields or enum payloads in each selected direction. For example, an input-only `T` in `@derive(Json)` needs only `FromJson`. A conditionally omitted field still needs the write interface. Structs and enums also accept `const N: usize`. Constant parameters do not acquire interface bounds. For `struct Fixed<T, const N: usize> { data: [T; N] }`, decoding requires exactly N elements, including an empty array for N = 0. Elements can own resources. Decoding moves them into the fixed array once the length matches. An invalid element or length drops all successfully decoded elements. Multiple lengths can coexist in one program. For example, `enum Packet<T, const N: usize> { Empty, Raw([T; N]) }` uses the same tagged encoding at each length. The caller selects the length through the target type. Variadic packs are unsupported.

```tn
import alloc.array as arrays;
import alloc.collections as collections;
import alloc.string as strings;
import std.json as json;
import std.toml as toml;

@derive(Json, Toml)
struct Report<T> {
    data: T,
    rows: arrays.Array<arrays.Array<f64>>?,
    scores: collections.Map<strings.String, f32>,
}

@derive(Json, Toml)
enum Event {
    Idle,
    Count(i32),
    Point { x: i32, y: i32 },
}
```

Enums use an object or table for the payload. Tuple fields use `value0`, `value1` and so on. Named fields use the selected case convention. Individual named payload fields accept the struct policies for rename, aliases, defaults, direction filters and hooks. A field cannot reuse a tag or another accepted input name. Flattening remains restricted to structs. Unit variants have an empty payload. The same layouts work in JSON and TOML.

| Enum attribute | JSON for `Event.Count(3)` |
| --- | --- |
| Default | `{"variant":"Count","value0":3}` |
| `@serde(tag="kind")` | `{"kind":"Count","value0":3}` |
| `@serde(tag="kind", content="body")` | `{"kind":"Count","body":{"value0":3}}` |
| `@serde(external)` | `{"Count":{"value0":3}}` |
| `@serde(untagged)` | `{"value0":3}` |

An internal tag reserves its spelling among payload fields. Adjacent tag and content keys must be distinct. An external wrapper has exactly one key. Untagged reading requires exactly one successful variant, so prefer disjoint payloads and use `deny_unknown_fields` to constrain the accepted keys. Decoders for multiple variants can run on the same input. See the [round trips and ambiguity checks](../crates/driver/tests/serde_representations.tn).

For arrays, use `to_array<T>` and `from_array<T>` with a convertible element type, or `put_array<T>` and `required_array<T>` for a field. Derived fields support nested `alloc.array.Array<T>` and `alloc.collections.Map<alloc.string.String, T>` with qualified module names or module aliases. Map keys are literal strings. Duplicate input keys are rejected. An optional collection can be omitted, while a present empty collection stays empty. Use `@serde(default)` to read a missing dynamic collection as empty, or `default_with` for a custom initial value.

For a field with two optional layers, match on the outer layer for presence
and on the inner layer for the actual value. Both spellings `i32??` and
`i32? ?` describe the same type. Ordinary single optional fields continue
to treat JSON null as absent.

| State of field `n` | JSON | TOML |
| --- | --- | --- |
| `none` | `{}` | key omitted |
| `some(none)` | `{"n":null}` | `n = []` |
| `some(some(7))` | `{"n":7}` | `n = [7]` |

JSON cannot distinguish additional consecutive optional layers or two
optional layers at one collection element. Use an explicit converter with
a distinct representation for these cases.

Fixed arrays, dynamic arrays, string-keyed maps and optional elements compose recursively. For example, a field can have type `[[T; N]; 2]`, `[i32; 2]?` or `arrays.Array<[strings.String?; 2]>`. A missing optional field is omitted. Inside a collection, JSON encodes an absent element as `null` and a present element as its value. TOML encodes each optional element as an array containing zero or one value. For a field of type `arrays.Array<i32?>`, JSON `[null, 7]` corresponds to TOML `[[], [7]]`. The TOML decoder rejects a wrapper with more than one item.

For a projection without a DOM implement `json.FromTokens` and call
`json.decode_direct<T>(input)` or `decode_direct_slice<T>(view)`.
The parser validates the entire document, then calls `T.from_tokens`
with the reader positioned immediately after the first token. Consume one
complete root, using `skip_token_value` for unneeded subtrees. See the
[projection example](../crates/driver/tests/json_cases.tn).

Detailed conversion failures also expose `segments.slice()` from root to
leaf. Match `.Key(name)` and `.Index(i)` to distinguish literal keys such
as `"[0]"` from an array index. `expected_length` and `actual_length`
are present for a fixed-array length mismatch.

When strict decoding rejects an unknown key, `json.from_value` and
`toml.from_value` return `UnknownField(key)`. The key is an owned
`alloc.string.String`, so it survives the input document. Add a branch for
this variant in exhaustive matches. The short error enums now contain an
owner. Borrow errors for inspection or transfer ownership when forwarding them.

For a conversion error from `decode` or `decode_slice`, inspect
`issue.position`. When present, its `line` and `column` identify the start
of the input value, counting lines and UTF-8 bytes from one. For example,
in `{"values":[1,false]}` the second element starts at column 14. The
position survives disposal of the input. Missing or ambiguous keys and
conversions directly from a value have no source position. When building
an issue manually, pass `none` for the last constructor argument.

Use `json.from_value_detailed<T>(value)` or `toml.from_value_detailed<T>(value)` for a `JsonDecodeIssue` or `TomlDecodeIssue` on failure. The issue carries an owned `path` such as `rows[0][1].name`, `expected`, `actual` and the original `cause`. Paths use the external field names, literal map keys and zero-based indices. Empty names and keys containing dots, brackets, quotes, backslashes or control characters use a quoted segment. For example, `table["a.b[1]"][0]` identifies the first element of one literal map key. `table.a.b[1][0]` traverses nested fields and indices. Syntax errors still come from the parser with line and column. The value trees do not retain source positions. Handwritten conversions inherit a default detailed method that preserves the error at the conversion boundary. The original `from_value` still reports the enclosing field.

JSON preserves unsigned 64-bit integers as decimal numbers. TOML uses an integer through `9223372036854775807`. Larger unsigned values use canonical decimal strings through `"18446744073709551615"`. When decoding unsigned integers, the string form is reserved for that upper range and disallows signs and leading zeroes. Pointer-sized conversions also check the target width.

Both formats support `f32` and `f64`. Narrowing to `f32` rounds and rejects finite overflow and nonzero values that round to zero. JSON accepts integer and fractional number tokens for floats. By default, encoding NaN or infinity as JSON yields `null` and cannot round-trip a required float. Use `json.encode_with<T>(value, .Reject)` for `JsonWriteError.NonFinite` or `.Null` for the default policy. The check follows emitted derived fields and collection elements. A handwritten `ToJson` implementation can override `finite_json` for its own representation. Custom field writers own their conversion policy. The check concerns finiteness only. Rounding to the nearest representable value still applies, for example at 2²⁴ + 1 for `f32` and 2⁵³ + 1 for `f64`. TOML preserves special floats and distinguishes them from integer values.

The [Settings conversion](../crates/driver/tests/typed_serde_cases.tn) shows both formats with a renamed field, a default port, and an optional flag.

Both `std.yaml` and `std.csv` provide `parse` for `string`, `parse_slice` for `StringSlice`, `parse_bytes` for a UTF-8 `Array<u8>`, and `stringify`. Use `stringify_into(write out, value)` to clear a caller-owned `String` and retain its capacity.

To process a document stream without retaining every tree, call
`yaml.visit_documents` or `yaml.visit_documents_slice`. The entire UTF-8 input
stays available during the visit. The callback borrows one document at a time.
Return `.Stop` to finish successfully without checking later documents.
With `.Continue`, later errors carry their original position. Earlier updates
to your state are retained.

```tn
import std.yaml;

function main(): i32 {
    let total: usize = 0;
    try yaml.visit_documents<usize>("one\n---\ntwo", write total,
        (write n: usize, read doc: yaml.YamlValue) => {
            n += 1;
            return yaml.DocumentAction.Continue;
        }) else { return 1; };
    print(total); // 2
    return 0;
}
```

Use `yaml.parse_all` or `parse_all_slice` to read multiple documents and
`stringify_all` to write them with explicit separators. An empty stream
yields zero documents. An invalid later document fails the entire read.
`yaml.decode<T>`, `decode_slice<T>` and `from_value<T>` accept `json.FromJson`
implementations. Non-string mapping keys fail conversion. `yaml.encode<T>`
uses `json.ToJson` and writes YAML-compatible flow syntax. It now rejects
non-finite floats with `json.JsonWriteError.NonFinite` by default. To keep
the previous conversion to null, use `yaml.encode_with<T>(value, .Null)`.
Reading that null into an optional field produces `none`. Custom ToJson
implementations must implement `finite_json` to report non-finite values.

On LLVM, `std.yaml.parse` reads a single document through the [vendored LibYAML event parser](../third_party/libyaml/README.md). `YamlValue` owns strings, sequences, and ordered mapping pairs. Mapping keys can themselves be values, and repeated keys remain separate pairs. Plain empty values, `null` and `~` resolve to null, lowercase `true` and `false` to booleans, and JSON-shaped numbers retain their input spelling. Other plain scalars and quoted or block scalars become strings. Anchors, aliases, explicit tags and additional documents produce errors. `YamlError` reports a kind and a 1-based line and character column. The writer emits flow-style YAML and preserves values through a round trip. It discards comments and source formatting and limits nesting to 128 levels, as does the reader.

`std.csv` returns a `CsvDocument` containing `CsvRow` values with arrays of `String` fields. Commas delimit fields. The reader accepts CRLF and LF record endings, quoted multiline fields, and doubled quotes. The writer emits CRLF and quotes fields that contain a comma, quote or line break. A blank record has one empty field. An empty constructed row is serialized the same way. By default the reader accepts any record width and treats the first row as data. `CsvError` provides a zero-based byte offset and 1-based line and byte column. The scanner uses SSE2 where available and a scalar path elsewhere.

**Reading CSV in blocks**

Use `csv.reader()` for the defaults or build a reader with `csv.options()`. Each call to `feed` takes a `Slice<u8>` and returns a `CsvDocument` with the complete records from that call. The input buffer can be reused immediately. The reader retains scratch space for the largest record seen. Blocks can end inside a UTF-8 character, a doubled quote, CRLF or a multiline field. An empty block has no effect. Call `finish()` once at EOF to get any final record without a line ending.

```tn
import std.csv as csv;
import alloc.array as arrays;
import alloc.string as strings;

function main(): i32 {
    let format = csv.options().delimiter(';').headers(.Required).columns(.Uniform);
    let write reader = try format.reader() else { return 1; };
    let a = try reader.feed(strings.string_view("id;name\r").as_bytes()) else { return 2; };
    let b = try reader.feed(strings.string_view("\n1;\"Ana; B.\"\n2;Lu").as_bytes()) else { return 3; };
    let c = try reader.finish() else { return 4; };
    if (a.rows.len() != 0 || b.rows.len() != 2 || c.rows.len() != 1) { return 5; }
    return 0;
}
```

- `delimiter` takes one ASCII character except NUL, double quote, CR and LF. It defaults to comma. The configured `stringify` and `stringify_into` use this delimiter for both separation and quoting.
- `headers(.Absent)` treats every record as data. `headers(.Required)` keeps the first row in the output and requires unique, case-sensitive names after unquoting. Empty names and names containing only spaces, tabs, CR or LF are invalid.
- `columns(.Flexible)` accepts variable widths. `columns(.Uniform)` infers the width from the first record, including a required header. `columns(csv.Columns.Fixed(3))` checks every record against a specified width.
- `max_record_bytes(n)` sets a read limit per logical record, including the header. The default is unlimited. Zero allows only empty records. Count raw UTF-8 bytes including separators, quotes, doubled quotes and embedded line breaks. The final LF or CRLF outside quotes does not count. The limit leaves writing unchanged and does not bound the total size of a batch.

For example, `csv.options().max_record_bytes(1048576).headers(.Required)` returns `LimitedOptions`. Its `reader()` validates the delimiter and returns a `LimitedReader`. Limited `feed`, `finish`, `parse`, `parse_slice` and `parse_bytes` use `LimitedReadError`. Match `.Read(cause)` for the original `ReadError` or `.RecordTooLarge(info)` for the first excess byte. The reader rejects that byte before buffering it. The `RecordLimitError` provides the zero-based `offset`, one-based `line` and byte `column`, the limit in `expected` and the byte count through that byte in `actual`. The reader closes on either error.

Header and width checks apply to reads. The same options support whole-input `parse`, `parse_slice` and `parse_bytes` (taking a `Slice<u8>`). Without a byte limit, configured operations and streaming reads return a `Result` with `ReadError`. Syntax errors wrap the original `CsvErrorKind` in `Syntax`. Positions use the same byte units as `CsvError` across all blocks. A `ColumnCount` error gives `expected` and `actual` and points at the first extra field or the end of a short record. An error discards the current batch. After an error or `finish()`, further calls return `Closed`.

#### Typed CSV input and output

The f32 and f64 codecs round-trip the exact spellings `nan`, `-nan`, `inf` and
`-inf`. NaN payloads and signs are not preserved. Other spellings follow
the usual numeric parser.

Use `csv.decoder<T>(options)` for both ordinary and byte-limited configurations.
For example, pass `csv.options().delimiter(';').max_record_bytes(4096)` to
the same function to bound each record across input blocks. The compatibility
entry point `csv.limited_decoder<T>(limitedOptions)` is also available.
For flat concrete records, use `@derive(Csv)` or the directional
`@derive(ToCsv)` and `@derive(FromCsv)`. Header names follow `@serde(rename)`
and `@serde(rename_all)`. Each field must occupy one cell. Nested containers
and conditional columns require explicit conversion.

```tn
import std.csv as csv;
import alloc.string as s;
import alloc.array;

@derive(Csv)
struct User {
    @serde(rename="id", alias="user_id", alias="legacy_id") key: i32,
    @serde(default="guest") nickname: s.String?,
    @serde(default=10) quota: i32,
}

function main(): i32 {
    let reader = try csv.decoder<User>(csv.options()) else { return 1; };
    let rows = try reader.feed(s.string_view("user_id,nickname\n1,\n2,\"\"\n3\n").as_bytes())
        else { return 2; };
    let tail = try reader.finish() else { return 3; };
    let wire = try csv.encode<User>(rows) else { return 4; };
    if (!wire.as_slice().equals(s.string_view("id,nickname,quota\r\n1,,10\r\n2,\"\",10\r\n3,guest,10\r\n"))) { return 5; }
    return 0;
}
```

| Input for `nickname` | `Row.cell_state("nickname")` | Decoded field |
| --- | --- | --- |
| Missing header or missing trailing field in a flexible row | `.Missing` | `"guest"` |
| Empty cell without quotes | `.Empty` | `none` |
| Two quotes `""` | `.Value` | Present empty string |
| Other text | `.Value` | Present string |

Only a missing column uses a default. `@serde(default)` supplies zero, false,
an empty owned string or `none` according to the field type. Use a literal
or `@serde(default_with=make_name)` for a different value. The factory runs
only when needed. Without a default, a missing optional becomes `none`
and a missing required field fails. Numeric and boolean fields reject
quoted empty strings. Strict width checks run before field defaults.

Aliases apply on input only. The decoder binds them once when reading the
header. Supplying both a canonical name and an alias, or two aliases of the
same field, fails even without data rows. The reported column identifies
the second match. Exact duplicate header text remains a `DuplicateHeader`
reader error. Output uses the canonical name.

For explicit conversions, use `csv.optional_as<T>(row, name)` or inspect
`row.cell_state(name)` first. Manual `ToCsv` implementations can use
`csv.put_optional` and implement `quote_empty(read self, column: usize)`
to distinguish a present empty string from absence at a zero-based column.
The default leaves empty fields unquoted. `CsvRow` itself stores only
decoded strings. Use the typed encoder to preserve optional presence.

For incremental output, `csv.encoder<T, W, E>(move sink, options)` owns a
`core.io.Writer<E>` and reuses one record buffer. The first `write_record`
writes the header once. Call `write_header()` for a header-only stream.
`writer()` borrows the destination for inspection. The encoder does not
flush a buffered destination. Choose a writer with the desired flush policy.

```tn
import core.io;
import std.csv;

@derive(ToCsv)
struct Entry { id: i32 }

function emit<W: io.Writer<E>, E>(move sink: W): i32 {
    let out = try csv.encoder<Entry, W, E>(move sink, csv.options().delimiter(';'))
        else { return 1; };
    try out.write_record(Entry(42)) else { return 2; };
    return 0;
}
```

A width mismatch returns `EncodeError.Record` before sending that record.
Short writes are retried. An output error may leave a partial record.
Inspect `EncodeError.Output` and restart with a new destination or recover
its contents externally. Further calls on this encoder return `Closed`.
See [the short-write and failure tests](../crates/driver/tests/csv_typed.tn).

`csv.encode<T>(records)` takes an `Array<T>` and writes the header
even for an empty batch. Use `csv.encode_with<T>(records, options)` for a
custom delimiter. Implement `csv.ToCsv` or `csv.ToCell` for explicit output.
Derived string fields accept empty cells. `Row.text` keeps its strict
empty-cell behavior. See the [typed example](../crates/driver/tests/csv_typed.tn).

Both CSV decoders accept a type that implements `csv.FromCsv`. Typed readers always validate
the first record as a header. Delimiter, width and record limits still
apply. The original readers keep their existing header behavior.

```tn
import std.csv as csv;
import alloc.string as s;
import alloc.array;

struct User { name: s.String, age: i32 }

User implements csv.FromCsv {
    function from_csv(read row: csv.Row): Result<Self, csv.FieldError> {
        let name = try row.text("name") else return;
        let age = try csv.value_as<i32>(row, "age") else return;
        return Ok(User(name, age));
    }
}

function main(): i32 {
    let write reader = try csv.decoder<User>(csv.options()) else { return 1; };
    let first = try reader.feed(s.string_view("age,name\n12,Ana\n9,Jo").as_bytes()) else { return 2; };
    let last = try reader.finish() else { return 3; };
    if (first.len() != 1 || last.len() != 1) { return 4; }
    return 0;
}
```

Each call returns an owned array of the records it completed. Process each
batch before reading more to bound memory. The decoder keeps the header,
current row and pending input. `row.text` returns an owned string.
`csv.value_as<T>` supports integers, floats, booleans and [custom types](../crates/driver/tests/csv_typed.tn)
implementing `csv.FromCell` with a borrowed `StringSlice`.

Match `DecodeError.Read` for syntax, header or width errors,
`RecordTooLarge` for the byte limit and `Field` for conversion failures.
`FieldError.kind` distinguishes `MissingColumn`, `EmptyCell`, `InvalidValue`
and `AmbiguousColumn`. It includes the requested name and one-based record
and column. The header is record 1. Embedded line breaks stay in the
same record. Column 0 means the name was absent from the header.
An error discards the current batch. Errors and `finish` close the decoder.

#### Regular expressions

`std.regex.compile` accepts a `string`, and `compile_slice` accepts a
`StringSlice`. Reuse the resulting `Regex` with `find` or `find_slice`.
A successful search returns `Result<RegexMatch?, RegexSearchError>`, with
`none` when the pattern does not match. `RegexMatch.span` is the full match.
`capture(0)` returns the same span and higher indices select groups by their
opening parentheses. A missing capture returns `none`. Spans use half-open
byte offsets into the original input. Pattern errors include a kind, zero-based
byte offset and one-based line and byte column.

This increment accepts literals, `.`, character classes and ranges, alternation,
numbered and noncapturing groups, anchors and greedy or lazy repetition.
Matching consumes Unicode scalar values. `\d`, `\w`, `\s` and word
boundaries use ASCII definitions by default. `(?u)` selects Unicode word
characters for `\w`, `\W`, `\b` and `\B`. `\X` consumes an extended
grapheme cluster and `\R` consumes a Unicode line ending, including CRLF as
one unit. `\G` anchors at the search cursor and `\Z` anchors at the absolute
end or before the final line ending. Use `[[:alpha:]]` for an ASCII POSIX class,
`[a-z&&[^aeiou]]` for intersection and `[a-z--[aeiou]]` for subtraction.
Adjacent members form a union before intersection and subtraction. Use `(?<name>...)` or `(?P<name>...)` for named
groups and `match.capture_named("name")` to look up their spans.
`\p{...}` and `\P{...}` accept Unicode 18.0.0 properties such as
`\p{L}`, `\p{Script=Greek}` and `\P{White_Space}`.
Exact blocks and cumulative character ages use `\p{Block=Basic_Latin}` and
`\p{Age=1.1}`. The escapes `\xHH`, `\uHHHH`, `\x{...}` and
`\u{...}` match a Unicode scalar. `\N{NAME}` takes a Unicode character
name or alias. `\Q...\E` quotes literal text, including in bracket classes.
To process non-overlapping matches one at a time, call `for_each_match`
or `for_each_match_slice`. The callback borrows a `RegexMatch` synchronously.
Return `true` to continue or `false` to stop. The result counts every visit,
including the one that stopped the scan. No match array is built. Captures
use UTF-8 byte offsets into the input. Empty matches advance by one scalar,
with a single final match at the end. Search errors such as `MatchLimit`
are propagated. Earlier calls to the callback may already have run.

```tn
import std.regex as re;

function main(): i32 {
    let rx = try re.compile("[0-9]+") else { return 1; };
    let seen = try rx.for_each_match("12 34", (read hit: re.RegexMatch) => hit.span.start == 0) else { return 2; };
    if (seen != 2) { return 3; }
    return 0;
}
```

`find_all` returns non-overlapping matches. `split` returns owned fields and
preserves empty fields. `replace` changes the first match and `replace_all`
changes every match. Use `$0`, `$1`, `$name`, `${name}` and `$$` in templates.
An unmatched optional group expands to empty text. Unknown references and
malformed templates report the byte offset of the dollar.
`(?i)` uses Unicode simple case folding. `(?m)` enables LF line anchors and
`(?s)` lets the dot match LF. Flags can be combined, scoped with `(?i:...)`
and cleared with `(?-i:...)`. Use `(?x)` for ASCII whitespace and
`#` comments outside classes and quoted text. `(?R)` treats CRLF as one
line ending and also recognizes lone CR and LF. Combine it with `m` for line
anchors or with `s` to allow the dot to consume line endings.
`(?=...)` and `(?!...)` test the text ahead. `(?<=...)` and `(?<!...)`
test for a match ending at the current position, including variable-width
patterns such as `(?<=a+)b`. Assertions are zero-width and can be nested.
Successful positive assertions can contribute captures. Variable-width
lookbehind tries earlier starts first and shares the operation's work budget.
`\1`, `\k<name>` and `(?P=name)` match the text of a previously closed capture.
The `i` flag at the reference controls case folding. Invalid references report
their byte position. A search using backreferences can return `MatchLimit`
when it exceeds the operation's backtracking budget.
`(?>...)` commits the first successful match inside the group. Possessive
repeats such as `*+`, `++`, `?+` and `{n,m}+` commit the greedy repetition.
Both use the same bounded matcher as backreferences.
Use `(?(1)yes|no)` to test whether capture 1 has participated,
`(?(<name>)yes|no)` for a named capture or `(?(?=pattern)yes|no)` for
an assertion. `(?|one|two)` starts each alternative at the same capture
number, and numbering resumes after the largest alternative.
Use `(?1)` or `(?&name)` to call a subpattern, and `(?0)` for
whole-pattern recursion. `(?(R)yes|no)` tests whether a call is active.
Calls can use groups declared in `(?(DEFINE)...)`. A successful call
restores the caller's captures on return.
See the [syntax and matching contract](../docs/plans/phase-62-regex.md).

### Experimental binary I/O, archives and authenticated messages

Use the examples below with synthetic inputs only. Do not rely on
`std.crypto` or the TLS bindings to protect real credentials or private data.
See [research use only](../SECURITY.md#research-use-only).

Use `core.encoding.decode_u32` with a four-byte array and
`encoding.ByteOrder.Little` or `encoding.ByteOrder.Big`. For a reader,
`core.io.read_u32` borrows it for as many reads as needed to fill four
bytes. Early EOF and source errors remain distinct. See the
[scripted reader](../crates/driver/tests/phase63_binary.tn).

The same encode/decode and read/write families support signed and unsigned
16, 32 and 64-bit integers and both floating widths. For variable lengths,
use `encoding.encode_varuint` (canonical unsigned LEB128) or
`encoding.encode_varint` (ZigZag first). Write only `bytes[..len]`.
The matching decoders return the value and consumed prefix length.
`io.read_varuint`, `io.write_varuint`, `io.read_varint` and `io.write_varint`
handle partial transfers. Truncation, overlong encodings and overflow
are errors. See [varints](../crates/driver/tests/phase63_varint.tn).

The [round trip](examples/archive_crypto.tn) compresses bytes, encrypts
the result, authenticates it before decompression and bounds the output.
Build with the LLVM backend and the OpenSSL provider available. The
sequence demonstrates the interfaces. Avoid compressing secrets together
with attacker-controlled input when the resulting size is observable.

* `std.archive.Compression` selects raw `Deflate`, `Zlib`, `Gzip`, `Zstd`,
  `Lz4` or `Brotli` explicitly. Both slice and streaming operations process one stream
  or frame. No automatic detection, external dictionaries or concatenation.
  For GZip the decoder checks the trailer
  and rejects trailing bytes, including a second member. `Limits.default()`
  allows 64 MiB of output and 16 MiB of codec working memory per operation.
  `compress` uses defaults. `compress_with_limits` and `decompress` take
  explicit limits. Single-stream codecs ignore the two ZIP entry budgets.

  `archive.create_zip(entries, limits)` accepts a slice of `ZipEntry` records
  with byte slices for name and data and a `ZipMethod` of `Stored` or `Deflate`.
  Directory names end with `/` and have empty data. The output budget includes
  headers. `archive.extract_zip(data, dir, limits)` requires an open `fs.Dir`.
  The defaults allow 1,024 entries, 64 MiB per entry and 64 MiB total output.
  A deflated entry must also fit in working memory alongside decoder state.
  Extraction validates the archive and CRCs before publication and creates
  entries exclusively. On failure inspect `reason` and `completed`. Already
  published entries and created parent directories can remain.
  Use portable relative ASCII names separated by `/`. Links, traversal,
  ambiguous names, encryption, ZIP64 and split archives are unsupported.
  See [ZIP examples](../crates/driver/tests/phase63_zip.tn).

  `archive.create_tar(entries, limits)` takes `TarEntry` values with name and
  data byte slices. `archive.extract_tar(data, dir, limits)` accepts POSIX
  USTAR regular files and directories only. Use a trailing slash and empty
  data for directories. Extraction shares the ZIP confinement and exclusive
  creation policy. It rejects links, GNU/PAX extensions and nonportable
  paths. The count is limited to 65,535 entries even if configured higher.
  TAR checksums cover headers only. Combine with a separate compression
  call when needed. See [TAR cases](../crates/driver/tests/phase63_tar.tn).

  `archive.compress(data, .Brotli)` selects Brotli quality 4 and an 18-bit
  window. The [streaming API](../crates/driver/tests/phase63_brotli.tn)
  checks the same budgets and requires EOF after the stream. Brotli has
  no built-in content checksum.

  **GZip accounting.**

  `max_output_bytes` counts the entire encoded member on compression,
  including its header and trailer, and actual decoded bytes on decompression.
  The encoder needs 23 bytes for empty input. A valid empty member decodes
  with a zero output limit. At the exact limit the decoder still verifies
  the trailer and checks for trailing input. A private one-byte probe can
  detect excess output without sending it to the caller.

  `max_working_bytes` charges a fixed 16 KiB allowance in both byte and
  stream APIs, plus the native state and each requested inflate allocation.
  The allowance covers 4,096 input bytes, 4,128 output bytes, the encoder's
  2 KiB match table and fixed bookkeeping. The decoder charges its 32 KiB
  window when it first needs to save history between steps. A small member
  can finish in one step without that allocation. The same member delivered
  one byte at a time can fail with `MemoryLimit` under the same budget.
  Allow for the full window to avoid this dependence on chunk boundaries.

  | Current GZip working budget in bytes | Windows x64 | Linux x86-64 glibc |
  |---|---:|---:|
  | Encoder | 16,512 | 16,536 |
  | Decoder opening or valid empty member | 23,664 | 23,696 |
  | Decoder including window | 56,432 | 56,464 |

  These budgets exclude caller buffers, result array storage, allocator
  overhead and runtime stack overhead beyond the fixed allowance. Output
  counts logical bytes. Array capacity may exceed the output limit and
  both old and new buffers can coexist during growth. For a tighter peak
  memory bound, stream to a destination with its own storage limit.

* `compress_stream` and `decompress_stream` accept a reader, writer, format,
  limits and writable progress counter. Progress counts acknowledged bytes
  even on error. Readers and writers supply deadline and cancellation
  behavior. A codec, source, destination or zero-write error can leave
  partial output. For cooperative cancellation, use
  `compress_stream_controlled` or `decompress_stream_controlled` with a
  `CancelToken` and absolute `Deadline` after the progress counter.
  They check before opening the codec, between calls and before success.
  A blocked reader or writer must support interruption itself.
  Stage the output until successful completion if integrity
  is required. See the [stream tests](../crates/driver/tests/phase63_archive.tn).
* `std.crypto.Key.generate()` creates a process-local AES-256-GCM key with
  OpenSSL. Move the key to transfer ownership. Drop releases the provider
  allocation. The process can hold 4,096 live keys. Replace a key after
  65,536 nonce reservations or on `KeyExhausted`. Never clone or restore live
  keys from a process snapshot. Symmetric keys cannot be imported or exported.
  For AES-128-GCM or ChaCha20-Poly1305 choose
  `crypto.Key.generate_with(.Aes128Gcm)` or
  `crypto.Key.generate_with(.ChaCha20Poly1305)`.
* `encrypt` and `decrypt` operate on whole messages. Plaintext and associated
  data each have a 1 MiB limit. Pass an empty slice for no associated data.
  The experimental envelope holds a suite byte, nonce, ciphertext and
  a 16-byte tag. Suites 1–4 (AES-256-GCM, AES-128-GCM, ChaCha20-Poly1305,
  AES-256-GCM-SIV) use 12-byte nonces. Suite 5 (XChaCha20-Poly1305) uses
  a 24-byte nonce. Choose the last two using `Key.generate_with(.Aes256GcmSiv)`
  or `Key.generate_with(.XChaCha20Poly1305)`. The suite and caller-supplied associated data are
  authenticated. A failed authentication releases no plaintext. The caller
  owns successful output and its copies. `crypto.equal_32` compares exactly
  32 bytes and returns false for any other length. See the
  [negative cases](../crates/driver/tests/phase63_crypto.tn).

### Compressed columns in std.archive

Start with `archive.pack_i64(values, archive.Limits.default())`. On success
pass the encoded byte slice and limits to `archive.unpack_i64`. Pack and unpack
operations return a `Result` with owned arrays. Use `import alloc.array;`
for array methods. Pack budgets count the complete encoded result. Unpack
budgets count the decoded values in bytes.

| Input | Functions | Encoding |
|---|---|---|
| `Slice<i64>` | `pack_i64`, `unpack_i64` | [FastLanes](../crates/driver/tests/phase63_fastlanes.tn) bitpacking relative to the signed minimum, blocks of 1,024 |
| `Slice<f64>` | `pack_f64`, `unpack_f64` | [ALP](../crates/driver/tests/phase63_alp.tn) decimal scaling with raw exceptions, preserving signed zero and NaN payloads |
| `Slice<Slice<u8>>` | `pack_strings`, `unpack_strings` | [FSST](../crates/driver/tests/phase63_fsst.tn) byte symbols and literal escapes, preserving embedded NULs and arbitrary bytes |

Short or high-entropy inputs may expand. String columns also check
`max_entries` and `max_entry_bytes` against original rows. They use a
bounded training sample of up to 32 KiB. Numeric columns carry a version,
type, count and CRC. String columns carry their symbol table, lengths and
CRC. These experimental TypedNative encodings are specific to this API.
They do not read Vortex files or Parquet pages. Decoding returns copies,
so no reference depends on the lifetime of the compressed input.

To count equal values without allocating a decoded array, call
`archive.count_i64(data, value, limits)`, `archive.count_f64(data, value, limits)`
or `archive.count_strings(data, needle, limits)`. Each returns
`Result<u64, ArchiveError>`. String equality compares complete byte sequences.
Numeric equality treats both zero signs as equal and never matches NaN.
The decoder still checks CRC, structure, decoded output limits and row
limits, including rows after a mismatch.

Use `archive.sum_i64(data, limits)` for a checked sum. An intermediate
overflow returns `Ok(none)` after validating the rest of the column.
`archive.sum_f64(data, limits)` adds in row order starting at positive zero.
See the [numeric query examples](../crates/driver/tests/phase63_queries.tn).

### Experimental source check for timing-sensitive functions

Place `@constant_time` alone on an ordinary module function. Use by-value
fixed-width integers or booleans, inferred local bindings, bitwise
operations (`&`, `|`, `^`, `~`), boolean negation and one final return.
Branches, calls, indexing, mutable assignments and other unsupported
constructs produce E3213. See the [example](../crates/driver/tests/phase63_ct.tn).
This opt-in check covers source constructs only. Optimizers and hardware
may change timing. Use established provider primitives for secret operations.

### Hashes, passwords and asymmetric keys

With `import std.crypto;` and a byte slice `data`, use
`crypto.digest(.Sha256, data)`. All provider operations return a `Result`.
For incremental input, open `crypto.Hasher.new(.Sha256)`, call `update` on
each chunk and call `finish` once. Import `alloc.array` for output slice
methods. [Hash examples](../crates/driver/tests/phase63_hash.tn) cover
SHA-256/384/512, SHA3-224/256/384/512, SHAKE128/256 and HMAC. SHAKE takes
the output length in bytes, up to 1 MiB. To authenticate data with a shared
key use `hmac` and `hmac_verify` or incremental `Hmac`. Verification checks
the complete tag and consumes the state.

* Use `hash_password(password)` to create a salted Argon2id record and
  `verify_password(password, record)` to check it. Passwords are 1–1024
  bytes. Record v1 is 60 bytes with a 12-byte profile header, 16-byte
  random salt and 32-byte digest. Preserve the entire record. Argon2id v19
  uses 64 MiB, three passes and four lanes. For explicit compatibility
  `hash_password_pbkdf2` selects PBKDF2-HMAC-SHA256 with 600,000 iterations.
  Unknown profiles fail with `InvalidParameters` before derivation. An
  incorrect password returns `Ok(false)`. See the
  [record tests](../crates/driver/tests/phase63_password.tn).
* Use [explicit derivation](../crates/driver/tests/phase63_kdf.tn) for key
  material. `hkdf` extracts and expands with a fixed digest, salt and info.
  Output is limited to 255 digest blocks. `pbkdf2` takes an iteration count
  and output length with limits of 1,024 bytes and ten million HMAC calls.
* Use `Ed25519PrivateKey.generate()` for signing and its `public_key()`
  for verification. Use `X25519PrivateKey.generate()` and `agree(peer)`
  with an X25519 public key for agreement. Authenticate the peer separately
  and feed the shared secret into a protocol-specific KDF.
* [Key interchange](../crates/driver/tests/phase63_keys.tn) accepts a
  single canonical RFC 8410 key in DER or PEM. PEM requires a final newline.
  Public keys use SPKI. Private keys use unencrypted PKCS#8 without attributes
  and require explicit `PrivateKeyExport.Allow` for export. The provider
  owns live keys. Protect and erase any private exports, derived bytes,
  shared secrets and caller-owned copies yourself.

### BLAKE3, authenticated streams and post-quantum keys

Use `crypto.blake3(data)` for a 32-byte unkeyed digest or
`crypto.blake3_xof(data, size)` for up to 1 MiB. The incremental form
`crypto.Blake3.new()` accepts repeated `update` calls followed by one
`finish()` or `finish_xof(size)`. See the [vectors](../crates/driver/tests/phase63_blake3.tn).

**Streams.** Use `StreamKey.generate()` and `StreamPush.new(key, write header)`
with a 24-byte header buffer. Retain the key for reading. The header and
encrypted messages follow libsodium secretstream XChaCha20-Poly1305.
Keep message boundaries in the enclosing protocol. Each `push(data, metadata)`
adds 17 bytes. Call `finish(data, metadata)` on the writer for the last
message, even for empty input. Data and metadata are each limited to 1 MiB
per call. Header generation uses the provider's system entropy source.
A fatal failure in that source can terminate the process.

Open `StreamPull.new(key, header)` and call `pull(message, metadata)` with
the same metadata in the same order. Each successful `StreamChunk` exposes
authenticated `bytes` and `is_final`. At EOF require `finish()` to succeed.
Treat earlier chunks as provisional if the application needs atomic delivery
of a complete stream. Reusing a header and replaying an entire valid stream
requires separate application-level replay protection.
See the [stream tests](../crates/driver/tests/phase63_stream.tn).

**Key encapsulation.** Generate `MlKem768PrivateKey` or
`X25519MlKem768PrivateKey` and share the result of `public_key().export_raw()`
after checking each result. The peer imports the public bytes with
`import_raw` and calls `encapsulate()`. Send only the ciphertext back to
the private key owner for `decapsulate`. ML-KEM-768 uses 1,184 public bytes,
1,088 ciphertext bytes and a 32-byte secret. The OpenSSL X25519MLKEM768
group uses 1,216, 1,120 and 64 respectively. This API leaves TLS negotiation
unchanged. Authenticate the peer and transcript, derive application keys
and confirm agreement before use. A modified ciphertext can yield a
different secret without a decoding error. Protect all returned secret bytes.

**Signatures.** Generate an `MlDsa65PrivateKey` and use `sign(message, context)`.
Its public key verifies with `verify(message, context, signature)`. Supply the
same context (0–255 bytes) to both operations. Public keys support raw import
and export. These private keys have no export API. See the
[post-quantum tests](../crates/driver/tests/phase63_pq.tn).

## 9.6 Protocols the library is built on

| Protocol | Contract |
|---|---|
| `Equatable` | `==` calls `equals`; `!=` negates it |
| `Comparable` | Ordering operators interpret `compare` and `Ordering`; equality still needs `Equatable` |
| `Hashable` | Required for map/set keys |
| `Iterator<T>` | `next(write self): T?`; adapters remain lazy |
| `Drop` | Explicit resource cleanup for owning structs |
| `Reader<E>` / `Writer<E>` | Shared byte protocol for memory buffers, files, standard streams and process pipes |

Use an `implements` block to establish conformance. An extension alone does not satisfy it. `core.cmp.same` tests handle identity; it is not value equality. Floating comparison retains the library's distinction between total ordering (`compare`, NaN last) and IEEE equality.

I/O error types are interface parameters in v1 (`Reader<E>`), not user-defined associated types. Owned completion APIs combine provider errors, allocation failure and byte-limit failure explicitly; a byte limit is not silent truncation. See [Phase 50 §6.3](../docs/plans/phase-50-core-standard-library.md).

## 9.7 Limits and deferrals

| Area | Boundary |
|---|---|
| OS support | Files/processes and project/named scope opening are implemented for Windows/Linux; macOS remains deferred |
| Networking | Windows/Linux TCP and UDP with blocking and Task-based I/O, explicit network authority, TLS 1.3 over Transport, and HTTP/2, HTTP/1.1 and WebSocket APIs in `std.net.http` |
| Time | Monotonic clock exists; wall clock, sleep and formatting are deferred |
| Dynamic collection naming | Broader Phase 54 collection migration remains pending; do not assume a shipped `Vec` replacement |
| Owned-array/text conversions | Annotated `string` to `String` conversion is implemented with the limits in [9.4](#94-alloc-the-heap); other conversion proposals still need the current [Phase 54](../docs/plans/phase-54-fixed-arrays-const-generics.md) status |
| Iterator conveniences | Use documented `iter`/`iter_mut` and slice forms; check each collection's protocol support rather than extrapolating from `Array` |
| Append files | Positioned writes on append handles report `OsError.InvalidMode` |
| Threads | The parallel executor pool is opt-in through `TN_PARALLEL_WORKERS`; default capacity is one |
| Failure | No panic unwinding; abort does not run cleanup hooks |

For exact implementation boundaries use [Phase 50 status](../docs/status/phase-50.md) and [Phase 51 status](../docs/status/phase-51.md), read together with the latest specification revisions. Neither Partial banner means that all library APIs are placeholders.
