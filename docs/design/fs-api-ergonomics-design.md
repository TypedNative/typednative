# Filesystem ergonomics: open intent as a value

> **Status:** Design draft, revision 4, 2026-12-02. **Implemented and closed (2026-12-03):** the
> normative text is Phase 51 rev 52 (section 2.37, `Mode`, `remove`, `metadata`, `read_dir`, `watch` in
> `Dir`), rev 53 (section 2.38, `AsPath`) and rev 54 (section 2.39, close errors and the decisions on
> FE-Q3, FE-Q4, FE-Q6, FE-Q7 and FE-7). Section 8 records how each decision was taken; this document is
> kept as the design record and is not normative.
> It also depended on the Phase 46 rev 29 pattern shorthand, which landed with revision 4.
> Revision 4 replaces the options-struct-per-operation shape of revision 3. It keeps one idea from the
> research report (`reports/API de filesystem ergonômica.md`): the intent of `open` is a closed value, `Mode`,
> instead of six booleans. It rejects the report's other goal, reducing the verb count for its own sake:
> the number of functions is a consequence of a clear API, not the criterion.
> No frozen specification other than Phase 46 rev 29 is changed. Normative changes need CHANGELOG entries and
> revisions in Phase 51 (and Phase 50 for any codec facade).

## 1. Scope and retained rules

Baseline: Phase 51 rev 51 (filesystem increments F1-F5). The design keeps, unchanged:

- confinement to the opened `Dir` (§2.14): `..` never leaves the root, a link is never followed, an intermediate
  link is `EscapesRoot`;
- explicit authority (DESIGN 3.9): no ambient filesystem, a scope is opened through `ctx.filesystem`;
- `rename` never replaces an existing destination; a read limit is an error, never a truncation (§2.16);
- drop releases and discards the close error; `close(move self)` reports it;
- walk order, pruning and depth (§2.33); watch lifecycle and overflow (§2.36);
- `OsError` stays closed, and `InvalidOptions` stays in it (`Permissions` with a contradictory `mode` still
  uses it); only `open` stops producing it for most invalid combinations.

## 2. Principles applied

1. **Intent is a value.** A choice the caller makes (how to open, what to remove) is an enum the caller writes,
   checked when the program is compiled, not a boolean list validated at run time.
2. **Orthogonal axes, no cartesian product of names.** Each independent decision is one field; combinations are
   values, not functions or structs.
3. **Composition over helpers.** Content moves through the existing `core.io`/`alloc.io` protocols
   (`read_to_end`, `write_all`); a codec is a separate step on bytes.
4. **A shortcut exists only for a distinct use.** Opening, transferring and releasing a whole file in one call is
   such a use (the file is never visible to the caller), so the whole-file pair stays; a shortcut that only
   renames another call does not.
5. **No renaming as simplification.** `metadata`, `create_dir`, `read_dir` keep their names.

## 3. Opening: `Mode`

### 3.1 The type

```tn
export enum Mode {
    Read,
    Write { writes: Writes, existing: Existing, absent: Absent },
    Update { writes: Writes, existing: Existing, absent: Absent },   // read and write
}
export enum Writes { AtCursor, AtEnd }        // AtEnd = append mode: every write goes to the end
export enum Existing { Keep, Truncate, Fail } // Fail = the file must be new (create_new)
export enum Absent { Fail, Create }
```

`open` becomes `dir.open(path, mode)`. Three axes are separated that `OpenOptions` mixed:

- **access**: the variant (`Read`, `Write`, `Update`);
- **where writes go**: `writes` (append is a property of the handle, so it applies to a new file too);
- **what to do with the file that is there, or not**: `existing` and `absent`.

The implementation reads the fields with the structured-variant pattern and the shorthand Phase 46 rev 29 added:

```tn
match (mode) {
    .Read => { flags = FLAG_READ; },
    .Write { writes, existing, absent } => { flags = FLAG_WRITE | write_flags(writes, existing, absent); },
    .Update { writes, existing, absent } => { flags = FLAG_READ | FLAG_WRITE | write_flags(writes, existing, absent); },
}
```

### 3.2 Coverage of today's combinations

`OpenOptions.validate` (`OpenOptionsMethods` in `crates/resolve/src/stdlib.rs`) accepts 28 of the 64 boolean
combinations. Their fate:

| Today (R W A T C N = read, write, append, truncate, create, create_new) | `Mode` | Status |
|---|---|---|
| `R` | `Read` | preserved |
| `W`, `WC` | `Write { AtCursor, Keep, Fail/Create }` | preserved |
| `WN`, `WCN` | `Write { AtCursor, Fail, Create }` | preserved; `WCN` was a redundant spelling |
| `WT`, `WTC` | `Write { AtCursor, Truncate, Fail/Create }` | preserved |
| `WA`, `WAC` | `Write { AtEnd, Keep, Fail/Create }` | preserved |
| `WAN`, `WACN` | `Write { AtEnd, Fail, Create }` | preserved; `WACN` redundant |
| `WAT`, `WATC` | `Write { AtEnd, Truncate, Fail/Create }` | preserved; the research report wrongly called append+truncate invalid: it means "empty, then always write at the end" |
| `RW...` (the ten forms above with read) | `Update { ... }` | preserved, same mapping |
| `RC`, `RN`, `RCN` | none | **removed by decision**: a read-only open that creates the file; an empty created file only being read is almost certainly a mistake. Removed by owner decision, 2026-12-02 (FE-Q8) |
| none | `existing: .Fail, absent: .Fail` | **the one remaining invalid value**: it can never open anything. `open` reports `InvalidOptions` for it |

Every distinct behaviour except `RC`/`RN`/`RCN` has exactly one value; redundant spellings disappear.
Checked on 2026-12-02 with a compiled sketch (outside the repository) that maps every `Mode` value to the six
flags: the 28 accepted combinations are 23 distinct behaviours once `create` is folded into `create_new`;
`Mode` produces 21 of them (`Read`, 10 `Write`, 10 `Update`), the missing two being `RN` and `RC`, and the
`Fail`/`Fail` value maps to `InvalidOptions`.
`InvalidOptions` from `open` shrinks from four rules to one value.

### 3.3 Spelling

All fields are always written (no default parameters, no omitted fields):

```tn
let log = try dados.open(caminho, Mode.Write {
    writes: .AtEnd,
    existing: .Keep,
    absent: .Create,
}) else {
    return;
};
```

The value names its policies; the call has two arguments, the target and the intent. Verified on 2026-12-02 with
the current compiler: construction of a structured variant with contextual `.Variant` fields, `is Mode.Write`,
and matching it with the shorthand and with `f: p` / `f: _` (Phase 46 rev 21 and rev 29).

`open_read(path)` stays as the one opening shortcut: it is `open(path, Mode.Read)`, the most common call, with no
policy to name. `create(path)` is removed, because its policy (`Truncate`, `Create`) is a choice that belongs in
the value. Whether to keep it as an alias for a revision is FE-Q4.

## 4. The rest of `Dir`

| Operation | Proposed | Change |
|---|---|---|
| `open(path, Mode)`, `open_read(path)` | §3 | replaces `OpenOptions` and `create` |
| `open_dir(path)`, `create_dir(path)` | unchanged | |
| `remove(path, Removal)` with `Removal { File, EmptyDir }` | replaces `remove_file`/`remove_dir` | explicit kind; a mismatch is `IsADirectory`/`NotADirectory` as today |
| `rename(from, to)` | unchanged | |
| `metadata(path)` | reports a final link as `LinkEntry`; `metadata_no_follow` removed | the only difference today is whether a final link fails; links are never followed either way |
| `read_dir()` | returns `Array<DirEntry>` (name and kind); `read_dir_entries` removed | a name-only caller reads `entry.name` |
| `walk(...)`, `watch(...)`, `symlink`, `read_link`, `set_permissions` | unchanged signatures | `watch` moves from the `DirWatch` extension into `Dir` |
| `read_file(path, limit)`, `write_file(path, data)` | kept (principle 4) | `read_to_string`/`write_string` removed: decoding is a separate step (§5) |

`Watcher.close(move self)` becomes fallible like `Dir`/`File`, which requires the runtime to propagate the native
result. `Walk`, `last_code` and `error_of` leave public discovery (and `std.cli.Spec`/`Hit`); the visibility
mechanism is still to be chosen.

## 5. Content and codecs

Two paths, both with the real signatures:

```text
whole file:   dir.read_file(path, limit) -> bytes -> decode
streaming:    dir.open(path, mode) -> read_to_end(write file, limit) / write_all(write file, read data) -> close
```

- `alloc.io.read_to_end<R: Reader<E>, E>(write reader: R, limit: ByteLimit): Result<Array<u8>, ReadToEndError<E>>`
  takes the reader by `write` and needs a limit.
- `core.io.write_all<W: Writer<E>, E>(write writer: W, read data: Slice<u8>): Result<void, WriteAllError<E>>`
  takes no limit; `WriteAllError` keeps `WriteZero` next to `Source(E)`, and no conversion may collapse it into an
  `OsError`.
- UTF-8 needs no new facade: `StringSlice.from_utf8(bytes)` validates and returns a view, `try_to_string` copies
  it. Another representation goes through the existing codecs (`alloc.encoding`); a one-shot batch facade for
  them remains FE-Q7.

The whole-file errors (`ReadFileError`, `ReadTextFileError`, `WriteFileError`) shrink to `ReadFileError` and
`WriteFileError` once `read_to_string`/`write_string` go; flattening them into one `FileError` remains FE-Q3.

## 6. Complete examples

### 6.1 Read a text file, append a log line

```tn
import std.context.ProcessContext;
import std.fs.Mode;
import core.io.ByteLimit;
import core.io as cio;
import alloc.string.StringSlice;

function main(ctx: ProcessContext): void {
    let dados = try ctx.filesystem.open_scope("dados") else { return; };

    let bytes = try dados.read_file(caminho("entrada.txt"), ByteLimit.Limited(65536)) else {
        println("falha na leitura");
        return;
    };
    let texto = try StringSlice.from_utf8(bytes.slice()) else {
        println("entrada nao e UTF-8");
        return;
    };
    println(texto.len());

    let write log = try dados.open(caminho("app.log"), Mode.Write {
        writes: .AtEnd,
        existing: .Keep,
        absent: .Create,
    }) else {
        return;
    };
    match (cio.write_all(write log, texto.as_bytes())) {
        Ok(_) => {},
        Err(.WriteZero) => { println("o arquivo parou de aceitar bytes"); },
        Err(.Source(erro)) => { println("erro do sistema"); },
    }
    try log.close() else { println("falha ao fechar"); };
}
```

`caminho(...)` stands for today's explicit conversion to `PathSlice`; FE-1 (`AsPath`) removes it once
`string implements` is fixed (FE-Q1).

### 6.2 Inspect, list, remove

```tn
let info = try dados.metadata(caminho("atalho")) else { return; };
if (info.kind is .LinkEntry) {
    println("e um link; nao sera seguido");
}

let entradas = try dados.read_dir() else { return; };
for entrada of entradas {
    if (entrada.kind is .DirectoryEntry) {
        println(entrada.name.len());
    }
}

try dados.remove(caminho("velho.txt"), .File) else { println("nao removido"); };
try dados.remove(caminho("vazio"), .EmptyDir) else { println("diretorio nao vazio ou ausente"); };
```

These sketches are not compile-verified as a whole; §3.3 lists what was verified.

## 7. Migration

| Existing | Proposed | Breaks |
|---|---|---|
| `OpenOptions(...)` + `open` | `open(path, Mode...)` | yes, call shape |
| `create(path)` | `open(path, Mode.Write { AtCursor, Truncate, Create })` | yes (FE-Q4) |
| `RC`/`RN`/`RCN` | none | yes, by decision (FE-Q8) |
| `remove_file`/`remove_dir` | `remove(path, Removal)` | yes |
| `metadata_no_follow` | `metadata` | yes |
| `read_dir` (names), `read_dir_entries` | `read_dir` (entries) | yes |
| `read_to_string`/`write_string` | `read_file`/`write_file` + `from_utf8` or a codec | yes |
| `Watcher.close(): void` | `Result<void, OsError>` | yes, runtime change |
| `DirWatch` extension, public plumbing | inherent `watch`, hidden helpers | import/visibility |

The API is days old; its users are the corpus and the tests.

## 8. Open decisions

| ID | Decision | Status |
|---|---|---|
| FE-Q1 | `string implements I` is accepted with no effect (E0302/E2406) | **fixed (2026-12-02)**: method calls and `T: I` bounds reach the implementation (ledger `FE-Q1-STRING-IMPLEMENTS`); a primitive still does not convert to an interface value |
| FE-Q2 | names of the whole-file pair | `read_file`/`write_file` kept |
| FE-Q3 | flatten the whole-file errors into one `FileError` (loses open-versus-transfer) | **decided (owner, 2026-12-03): not flattened**; `ReadFileError`/`WriteFileError` keep the `Open` arm separate (Phase 51 rev 54, §2.39 item 5) |
| FE-Q4 | remove `create` and the old names at once, or keep aliases for one revision | **decided (owner, 2026-12-03): removed without aliases**; `open_read(path)` stays as the short form of `open(path, Mode.Read)` (Phase 51 rev 54, §2.39 item 5) |
| FE-Q5 | options-literal syntax | **closed**: no options structs; `Mode` uses structured variants that compile today |
| FE-Q6 | must `write_file` success include a successful close? | **decided (owner, 2026-12-03): yes**; a close failure after a good write is `Write(Source(e))`, a write error wins when both fail (Phase 51 rev 54, §2.39) |
| FE-Q7 | one-shot batch facade for non-UTF-8 codecs (names, ownership, bounds) | **decided (owner, 2026-12-03): not added** until a concrete use shows the need (Phase 51 rev 54, §2.39 item 5) |
| FE-Q8 | remove the read-only creating opens `RC`/`RN`/`RCN` | **decided (owner, 2026-12-02): removed** |
| FE-Q9 | `Removal` explicit vs detecting the entry kind | explicit (owner, 2026-12-02) |

A separate defect recorded here: a generic method returning a borrowed `PathSlice` from a `Path` produced invalid
LLVM IR (E0803). Isolated on 2026-12-02: it was the FE-Q1 itable thunk loading a `string` receiver as a nominal
aggregate (`load %tn_s12`), fixed with FE-Q1; reverting that one line brings the E0803 back.
`tests/interfaces/as_path_borrowed_slice.tn` covers the shapes (interface `read` result, generic method of a generic
struct, bounded method and free function, `Path` and `string` implementers).

## 9. Order

1. Fixtures for the `Mode` spelling and the coverage table (§3.2) against a library sketch (done in a scratch sketch; FE-Q8 decided).
2. Phase 51 revision (CHANGELOG first): `Mode`, `remove`, `metadata`, `read_dir`, the whole-file pair, `watch`,
   fallible `Watcher.close`; the corpus and tests migrate in the same change.
3. FE-Q1 fixed in the compiler, then `AsPath` (FE-1) as its own revision.
4. FE-Q3/Q6/Q7 when their owners decide. **Done (2026-12-03, Phase 51 rev 54):** all four remaining decisions taken, the fallible `Watcher.close` (FE-6) landed and FE-7 recorded (`Walk` private; `last_code`/`error_of` stay exported for `std.process`/`std.stdio`).

**Readiness:** ready for step 1. The only language feature `Mode` needed (field shorthand in a structured-variant
pattern) landed in Phase 46 rev 29; everything else in §3 already compiles.
