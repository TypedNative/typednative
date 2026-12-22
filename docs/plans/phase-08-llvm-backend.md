# Phase 8 — LLVM Backend (Basic)

> **Revision:** 20 · **Spec:** frozen
> **Revision 20 (frozen):** addressed variables use their actual emitted slot indirection; struct descriptions use canonical offsets/alignment, including packed and over-aligned records. Native execution/debugger evidence is distinguished from object metadata validation (§5.8c–d); implementation is in progress.
> **Revision 19 (frozen):** section 5.8 also describes ranges (`start`, `end`) and interface values (`data`, `vtable`); vectors, matrices, SIMD values, function values, `unknown` and the full range remain undescribed.
> **Revision 18 (frozen):** section 5.8 also describes enums (a tag enumeration plus `Variant.n` payload fields; an enumeration type for a `@repr` enum) and `Result` (`is_ok`, `ok`, `err`); interface values and ranges remain undescribed.
> **Revision 17 (frozen):** section 5.8 also describes optional locals (`has_value` and `value`) and class handles (a pointer to the object with its fields); enums, `Result`, interface values and ranges remain undescribed.
> **Revision 16 (frozen):** section 5.8 also describes fixed-array, `Slice<T>` and non-empty tuple locals; class handles, enums, optionals and `Result` remain undescribed.
> **Revision 15 (frozen):** `-g` keeps debug information in an optimized build (`-g` at link, a PDB on Windows, `isOptimized: true`, readable symbols); optimized debugging is approximate by nature.
> **Revision 14 (frozen):** section 5.8 carries `Dwarf Version 4` on non-Windows triples (`CodeView` on Windows) and the compile unit is `FullDebug`; a POSIX target's debug info compiles to DWARF with functions and locals.
> **Revision 13 (frozen):** an unoptimized executable build names each user function symbol `tn::<source name>` (suffix `@<id>` on a name clash) so a debugger call stack is readable; optimized builds, shared libraries and `--emit-llvm` keep `tn_f<DefId>`.
> **Revision 12 (frozen):** section 5.8 emits a `DILexicalBlock` per lexical scope that holds a statement (nested by the `Stmt::Loc` scope chain) and scopes each variable to its block, so inner-block variables shadow outer ones and go out of view with the block.
> **Revision 11 (frozen):** section 5.8 also describes a `string` local (pointer and length) and a struct local with describable fields (members at natural-alignment offsets; a packed or over-aligned struct is left out). Other aggregates remain undescribed.
> **Revision 10 (frozen):** section 5.8 gives each statement its own source line
> (an instruction takes the location of the nearest preceding `Stmt::Loc` of its
> block), names a `DISubprogram` by the source name with the codegen name as its
> `linkageName`, and emits a `DILocalVariable`, a `DIBasicType` and a
> `llvm.dbg.declare` for each named scalar local. An `-O0` build links with `-g`
> (a PDB on Windows) and publishes the `.pdb` beside the executable. No program
> behavior changed.
> **Revision 9 (frozen):** `E0801` is the **ownership** code (Phase 09, "use of
> moved value"). This backend's internal failures — an unmapped MIR construct,
> the silent `i32` fallback, an unsupported module initializer — report
> **E9003** (LLVM; **E9002** is the C backend's ICE), so the §7 table no longer
> assigns E0801 to the backend. A08-04.
> **Revision 8 (frozen):** removed **E0802** from this phase's diagnostic table.
> It never had an emitter, and ABI/layout parity with the C backend is a
> differential property (aggregate/sret return, `read`/`write` passing —
> `llvm_aggregate_abi_matches_c`), not an in-compiler check. The code stays
> Phase 09's reserved move-during-access placeholder. A08-09.
> **Implementation status:** Partial (rev 20 debugger representation and native POSIX/VS Code evidence implemented/verified 2026-11-29) — detalhes e histórico: [`docs/status/phase-08.md`](../status/phase-08.md)
> **Dependencies:** Phase 6, Phase 7 (shared ABI/layout)
> **Inputs:** MIR + runtime library
> **Outputs:** LLVM IR / object files, linked executable, `--emit-llvm`
> **Estimate:** 4–5 weeks

---

## 1. Objective

Implement the **principal backend**: lower MIR to LLVM IR, optimize minimally, and link a native executable on Windows x86-64. It must share layout and ABI rules with the C backend so both are observationally equivalent.

---

## 2. Scope

**In scope**
- MIR → LLVM IR for primitives, aggregates, places, control flow, calls, strings, ranges.
- Target triple/data layout for `x86_64-pc-windows-msvc`.
- Runtime symbol declarations.
- Object emission and linking.
- Minimal debug information from spans.

**Out of scope**
- Aggressive optimization (Phase 29).
- Precise stack maps (post-MVP; conservative roots in Phase 18).
- GC metadata (Phase 18) and drops (Phase 16); hooks reserved here.

---

## 3. Data model / Interfaces

<a id="P08.3.1"></a>

```text
emit_llvm_text(mir_bodies, layout, runtime_api, triple) -> string   // textual .ll
compile_ir(ll_path, runtime_c_path, output, clang_args) -> exit status
link(output, system libs) // driven by clang
emit_llvm(mir_bodies, ...) -> string        // alias of emit_llvm_text for --emit-llvm
```

**Postconditions**
<a id="P08.3.2"></a>

- The emitted module is well-formed; verification is performed by `clang`/
  `opt -passes=verify` when compiling the textual IR.
<a id="P08.3.3"></a>

- Every external symbol is one of the runtime API or a declared extern.
- The object links with the runtime and MSVC system libraries via `clang`.

---

## 4. Type layout rules (shared with Phase 7)

<a id="P08.4.1"></a>

```text
size(bool)=1 align=1
size(iN/uN)=N/8 align=N/8
size(f32)=4 align=4 ; size(f64)=8 align=8
size(char)=4 align=4
string   = { ptr: i8*, len: i64 }          // slice of u8
Slice(T) = { ptr: T*, len: i64 }
Array(T,N)= [N x T]
Tuple    = LLVM struct of element types
Struct   = LLVM named struct (fields in declaration order, C-like layout)
Enum     = { i32 tag, [payload storage] }   // payload = union encoded as byte array
Optional = { i1 present, T value }
Result   = { i32 tag, union { T ok, E err } }
Range    = { T start, T end, i1 inclusive }
Func     = function pointer (params per ABI rules)
```
- Alignment follows the target's natural alignment; structs may be padded per the target layout function.
<a id="P08.4.2"></a>

- **Layout is computed by one shared function** used by both backends; Phase 22 makes it generic-aware.

<a id="P08.4.3"></a>

### 4.1 Value/ABI rules (frozen; identical to Phase 7)
- Small `copy` scalar types → by value.
- Non-`copy` aggregates and `write` access → passed as pointers.
- `read` of a non-`copy` aggregate → pointer.
- `move` of an aggregate → by value (memcpy semantics), moved-from local dead by MIR.
- Return of large aggregates → sret pointer (target ABI) or returned struct; must match C backend behavior.

---

## 5. Algorithm

### 5.1 Module setup
<a id="P08.5.1"></a>

```text
; textual module header
; ModuleID = 'typednative'
source_filename = "typednative"
target triple = "x86_64-pc-windows-msvc"     // overridable via --target-triple
; runtime `declare`s + %tn_string/%tn_closure typedefs
```
No native target machine is constructed; the textual IR is compiled by `clang`
(which owns target selection and optimization).

### 5.2 Function lowering
<a id="P08.5.2"></a>
<a id="P08.5.2b"></a>

```text
for each MIR body:
    fty = llvm_function_type(FnSig, abi_rules)
    f = add_function(fty, name)
    entry_alloca: for each MIR local, alloca its type in the entry block
    for block in RPO:
        position at block
        for stmt in block.stmts: lower_stmt
        lower_terminator
```

### 5.3 Places
<a id="P08.5.3"></a>

- A local is addressed as its entry-block `alloca`.
- `Field(f)` → `gep` to the field index.
- `Index(t)` → `gep` with the index operand.
- `Deref` → the pointer value of the access handle.
- `Downcast(v)` → bitcast/gep into the payload region.
<a id="P08.5.3b"></a>
<a id="P08.5.3c"></a>

- **Proven alignment (frozen, rev 5).** An omitted `align` on a
  load/store claims the type's ABI alignment (LangRef 22.1.0, `load`);
  the emitter may only claim what the storage provenance proves:
  - explicitly-aligned allocas (`@align(N)`, `@align` structs) claim
    their declared alignment — landed before rev 5;
  - a field access through a *direct local* of a non-packed struct is
    naturally aligned (C-like layout over an ABI-aligned alloca), so the
    default claim is sound; through a `@repr(packed)` struct the offset
    may be unaligned, so every user-body field load/store claims
    **`align 1`**;
  - module-level global/static storage is *declared* with an explicit
    alignment (`@g = internal global T v, align A`, `A` from
    `ty::size_align`) and whole-value loads/stores to `@g` claim the same
    `A`; `@align(N)` on the global binding itself still needs `ty` to
    record the attribute in the `Item::Global` checker (phase-32 §5.3;
    owner `ty` / Phases 32+45), as do offset-raised field claims (owner
    `ty` layout);
  - the synthetic drop/trace/move glue emitted for packed structs with
    owned fields still claims natural alignment at its leaf loads —
    recorded remainder (same owner: `codegen-llvm` glue emission);
  - `alias.scope`/`noalias`/TBAA are **not** emitted: no queryable
    disjointness proof exists yet (owner Phase 23 / G04).

### 5.4 Rvalues
<a id="P08.5.4"></a>
<a id="P08.5.4b"></a>

| MIR | LLVM |
|---|---|
| `Use(Copy(p))` | `load p` |
| `Use(Move(p))` | `load p` (no invalidation; MIR guarantees dead) |
| `Use(Const(c))` | literal |
| `Binary/Unary` | integer/float instructions; comparison → i1 |
| `Aggregate` | `insertvalue` chain or store to a temp; frozen: build via `insertvalue` |
| `Discriminant(p)` | load tag, truncate to i32 |
| `Payload(p)` | gep into payload region, load |
| `Cast` | integer/float extensions/truncations; no implicit numeric coercions |
| `Len(p)` | load `len` field |
| `ReadElement(p,i)` | gep `ptr[i]`, load |
| `Ref(place, _)` | `gep` producing a pointer (access handle) |

<a id="P08.5.4c"></a>
- **Integer arithmetic (rev 7, D3/RC-10).** A **scalar** integer `+`/`-`/`*` lowers
  to `llvm.{s,u}{add,sub,mul}.with.overflow.iN`; the overflow flag branches to
  `tn_arith_trap(0)`. `/`/`%` compare the divisor with zero (`tn_arith_trap(1)`)
  and, for signed types, `MIN / -1` (`tn_arith_trap(0)`); a shift count ≥ the
  width (`icmp uge`) calls `tn_arith_trap(2)`. The C backend (Phase 7 §4.3) calls
  the same runtime trap, so the abort matches (Phase 03 rev 17).

### 5.5 Statements
<a id="P08.5.5"></a>
<a id="P08.5.5b"></a>

- `Assign` → `store`.
- `SetDiscriminant` → store to the tag field.
- `StorageLive/Dead` → reserved: emit debug lifetime markers (`llvm.lifetime.start/end`) for optimization and debugging; semantics no-op.
- `ReadAccess/WriteAccess/EndAccess` → no-op in IR (already verified); optional metadata.
- `Drop` → call `drop_glue_T(ptr)` (no-op until Phase 16; declaration reserved).
- `Alloc` → call `tn_alloc(sizeof(T), align)` (Phase 16; initially stack or `tn_alloc` stub).
- `ResolveStorage` → no-op.

### 5.6 Terminators
<a id="P08.5.6"></a>
<a id="P08.5.6b"></a>

- `Goto` → `br`.
- `Switch` → `switch` (or chain of `icmp` for non-integer tags).
- `Call` → `call`; `void` ignores result; then `br target`.
- `Return` → `ret`.
- `Unreachable` → `unreachable`.

### 5.7 Calls and ABI
<a id="P08.5.7"></a>

- Direct calls to language functions by mangled name.
- Indirect calls through function pointers (`call` on a loaded pointer).
- Runtime functions declared `extern "C"`.
- Struct passing follows the target C ABI; verify against the C backend with a differential suite.

### 5.8 Native source debug information

<a id="P08.5.8"></a>

Every emitted user module carries `Debug Info Version = 3`, a FullDebug compile unit, source-named
DISubprograms with emitted linkage names and source locations. Windows triples carry CodeView;
non-Windows triples carry Dwarf Version 4 (rev 14). This reconciles the earlier LineTablesOnly prose
with revisions 10-19. Generated move/drop/trace/descriptor glue has no source debug information;
the user body calling it keeps its source locations. The runtime entry wrapper may have artificial,
line-zero subprogram/call-site metadata solely to anchor inlined user-main instructions in an
optimized debug build. That scope claims no user source statements or local variables. Other
synthetic helpers remain undescribed; no noinline/deoptimization/volatile retention is introduced
to manufacture debugger stops.

<a id="P08.5.8b"></a>

`Stmt::Loc(span, scope-chain)` (Phase 06 rev 8) sets the following instructions' source location.
Before a marker, a block uses its recorded call/storage-read/function anchor. DILexicalBlocks follow
the actual marker scope chains and LocalDecl.scope (rev 12); inner shadowing stops at its own block.
Metadata neither extends variable lifetime nor invents initialization/destruction facts from the
reserved StorageLive/StorageDead nodes. Subprogram source names are readable; linkageName records
the actual emitted symbol.

Scalar types, strings (actual ptr/len), structs, fixed arrays, slices, nonempty tuples, optionals,
class handles, enums, Result, supported ranges and interface values have descriptions as introduced
in revisions 10-19. The target's actual representation determines each member offset/size/alignment.
Vectors/matrices/SIMD, function values, unknown and the full range remain separate open families;
no fake scalar/aggregate type may stand in for an unsupported representation.

<a id="P08.5.8c"></a>

A named parameter/local with a describable source type receives a DILocalVariable (including its
parameter ordinal), source name and lexical scope. A direct emitted value slot uses DIExpression().
When the actual emitted slot holds the address of that value, the location uses the single actual
indirection, DIExpression(DW_OP_deref); it must never interpret address bits as aggregate fields.
Do not introduce loads/stores, volatile retention or ABI changes merely to expose a variable.

Struct descriptions, including packed and over-aligned structs, use canonical `ty` field offsets
and the emitter's size/alignment facts. Equal total sizes do not prove equal field offsets. Omit a
representation that cannot be described soundly; never compute natural offsets for a packed record.
Strings expose their actual pointer and byte length; no Unicode/string pretty-printer is implied.

<a id="P08.5.8d"></a>

An -O0 executable links with -g and publishes its PDB on Windows. Optimized -g retains native debug
information, marks the compile unit optimized and uses readable source function names (rev 15).
Optimizers may inline/remove code and make variables unavailable; debugging must report availability
truthfully, without fabricated values or a requirement that every optimized local survive.
Executed user instructions inlined into the synthetic entry retain valid user source locations and
inline-call chains anchored in its artificial scope; an unexecuted out-of-line copy alone does not
prove optimized source debugging works.

Non-Windows object validation checks FullDebug DWARF v4 and real layouts through Clang and native
object inspection. Cross-compiled ELF/Mach-O metadata is object evidence only, not proof of native
POSIX linking, stepping, threading or a POSIX VS Code session. Worker-thread validation must stop
actual runtime CPU workers at TypedNative source and inspect their native stack/locals. A main thread
or synchronous spawn fallback does not establish that acceptance criterion.

A real VS Code debugger validation runs the installed extension and a native engine and observes
source breakpoints, threads, stackTrace, scopes, variables, stepping and termination through native
DAP. Mock adapters and the run-only fallback do not satisfy this criterion. No scheduler, ownership,
layout or language lifetime rule changes as part of debug metadata support.

<a id="P08.5.8e"></a>

**Optional native-test executable-line instrumentation (rev20).** Only the explicit Phase44 coverage
mode emits this instrumentation. Eligible points are nonempty real-source Stmt::Loc spans attached
to emitted executable MIR work/terminators. Exclude synthetic harness/import lines, synthetic stdlib
sources and trailing location-only markers. Imported emitted user helpers are eligible. The point
table and emitted calls derive from the same SourceMap spans; IDs belong to that instrumented build.

At eligible points emit the side-effecting internal runtime ABI
`void tn_coverage_hit(const char *build_id, uint64_t point_id)`. Instrumented functions/calls must not
retain readonly/readnone/speculatable or nosync/memory restrictions invalidated by logger I/O and
synchronization. The default uninstrumented IR/runtime behavior and source ABI are unchanged.
Coverage mode/version, actual compilation inputs and point map enter program/cache identities;
a cached instrumented binary requires its matching point map. Conditional runtime-object variants
must also be distinct. Never reuse a noninstrumented artifact in coverage mode.

The runtime logger appends complete versioned build-ID/point-ID records to TN_COVERAGE_FILE under a
dedicated C11 atomic_flag lock and flushes each completed hit before returning. It may log repeated
hits; the reader deduplicates. It allocates no TypedNative/GC objects and does not rely on normal
exit to flush expected-abort hits. A missing log environment outside the runner may disable logging;
the coverage runner must supply and validate it. Open/write/flush errors produce a recognizable
coverage failure, disable further writes and fail collection, never a successful empty measurement.
Torn/foreign records are not hits. Retain actual program/test outcome classification separately.

### 5.9 Object emission and linking
<a id="P08.5.9"></a>

```text
write stem.ll                                 // textual IR
clang stem.ll tn_runtime.c -Wno-override-module -O{n} -o output(.exe)
// target flags forwarded from --target-triple/-cpu/-feature
```
`clang` parses the textual IR, runs target lowering/optimization, and links.

### 5.10 Template interpolation formatting (frozen, rev 4; shared with Phase 7)

<a id="P08.5.10"></a>

The textual form of an interpolated value — primitives, structs, tuples,
fixed arrays, and slices, including arbitrary nesting and the exact
delimiters — is **frozen in Phase 7 §4.8** and byte-identical between the
backends. The backend converts each interpolation part to a `%tn_string`
through the runtime helpers (`tn_bool_to_str`, `tn_i64_to_str`,
`tn_u64_to_str`, `tn_f64_to_str` through `double`, `tn_concat_str`) plus
in-IR aggregate access (`extractvalue` for struct/tuple/array values,
loaded `{ptr, len}` slices iterated by an in-IR loop); no formatting
decisions or state live in the runtime.

### 5.11 Function attributes (frozen, rev 5)

Attribute spellings follow LangRef 22.1.0 (`memory(...)`, `willreturn`,
`nosync`, `nounwind`, `norecurse`). Emission rules:

<a id="P08.5.11"></a>

- **`nounwind`** on every MIR-lowered function the backend defines: the
  backend never emits `invoke`/`landingpad`, the language has no exception
  surface, and the linked runtime is exception-free C (it may `abort()`,
  which `nounwind` explicitly permits).
- **`nosync`** on every MIR-lowered function the backend defines *and* on
  every runtime `declare`: the emitted IR contains no ordering atomics, no
  `volatile`, and no `convergent` operations, and the runtime contains no
  atomics/threads (single-threaded until Phase 47).
<a id="P08.5.11b"></a>
<a id="P08.5.11c"></a>

- **`willreturn`** on a defined function only when an emitted-module
  fixpoint proves that (a) its CFG has no cycle (no infinite loop), (b)
  it makes no indirect call, and (c) every direct callee returns: runtime
  helpers are whitelisted by name except `tn_bounds_check*` (whose
  failure path `abort()`s without returning — a non-returning call that
  is not UB would falsify the `willreturn` promise), intrinsic calls
  return, generated move/drop/trace glue is not whitelisted, and other
  MIR bodies are proven by the same fixpoint.
- **`norecurse`** on a defined function only when it is in no cycle of
  the direct-call graph and makes no indirect call.
- **`memory(none)` / `memory(read)`** on a defined function only when a
  scan of the emitted body finds no unknown call (only lifetime/math/
  reduce/saturating/memcpy-family intrinsics), no store outside
  alloca-derived pointers (`memory(none)` and `memory(read)` both allow
  alloca access; global/argument/heap writes disqualify both), and, for
  `read`, no non-alloca reads beyond what `memory(read)` grants; any
  non-alloca store or unknown call leaves the default
  `memory(readwrite)` (omitted). Callee-effect propagation
  (`memory(argmem: ...)`, `readonly` through summaries) requires
  queryable `FnEffects` — deferred to Phase 23 / G04. `nofree` is not
  emitted: the GC may free pre-existing memory during an allocation.
- **`"target-cpu"`/`"target-features"`** (phase-33) keep their landed
  spelling; `native` is filtered out of `target-cpu` because LLVM does
  not resolve the driver alias inside IR (see rev-5 CHANGELOG entry;
  owner Phase 33).

**Synthetic functions (frozen):** the runtime `main` wrapper and the
generated move/drop/trace/descriptor helpers and interface thunks are
emitted **without** function attributes. They are produced from templates,
not lowered from a MIR body, and omitting a valid attribute is conservative
(it can only forgo an optimization, never license a wrong transform). The
`willreturn`/`norecurse`/`memory(...)` fixpoint above treats them as
non-whitelisted callees, so a caller of glue is denied those attributes
too.

### 5.12 Print lowering (frozen, rev 6; shared with Phase 7 §4.9)

<a id="P08.5.12"></a>

A bare `print(x)` emits a call to the runtime helper selected from the
argument's integer kind and width, so the printed text is the value's exact
decimal form — unsigned for `u*`, signed for `i*`. This is the same shared
surface as Phase 7 §4.9 and must be byte-identical between backends.

| Source type | Declaration | Conversion before the call |
|---|---|---|
| `i8`, `i16`, `i32` | `declare void @tn_print_i32(i32)` | `sext` to `i32` |
| `i64` | `declare void @tn_print_i64(i64)` | identity |
| `u8`, `u16`, `u32`, `u64` | `declare void @tn_print_u64(i64)` | `zext` to `i64` |
| `f32`, `f64` | `declare void @tn_print_f64(double)` | `fpext` `f32` to `double` |
| `bool` | `declare void @tn_print_bool(i8)` | `zext i1` to `i8` |
| `string` | `declare void @tn_print_str(ptr, i64)` | `extractvalue` ptr/len |

- `@tn_print_u64` (rev 6) is the unsigned 64-bit printer; there is no
  narrower unsigned helper and no unsigned integer type in LLVM IR, so all
  unsigned widths `zext` to `i64` and call it.
- Every runtime `declare` above carries `nounwind nosync` per §5.11; no other
  attribute is added to a runtime declaration.

---

## 6. Invariants

1. Emitted module verifies (`clang`/`opt -passes=verify` while compiling it).
<a id="P08.6.2"></a>

2. No `Alloc`/`Drop` semantics beyond the Phase 16 hooks are invented here.
3. Layout/ABI identical to the C backend (differential tests).
4. Every MIR local has exactly one entry-block `alloca`.
<a id="P08.6.5"></a>

5. IR generation is deterministic.

---

## 7. Diagnostics

<a id="P08.7.1"></a>
<a id="P08.7.2"></a>
<a id="P08.7.3"></a>

| Code | Meaning |
|---|---|
| E9003 | LLVM backend internal error (unmapped MIR construct / ICE) |

---

## 8. Test plan

<a id="P08.8.1"></a>

| Category | Cases |
|---|---|
| run-pass | `User`/`greet`; arithmetic; branches; `while`; `for...of`; strings; structs; ranges |
| codegen-check | module verifies; object links |
| differential | LLVM vs C backend stdout for the full run-pass corpus |
| debug | `--emit-llvm` contains `DISubprogram` and `DILocation` |
| abi | struct-by-value, pointer-passing, sret cases match C |

---

## 9. Acceptance (DoD)

<a id="P08.9.1"></a>

1. A native executable runs correctly on Windows.
<a id="P08.9.2"></a>

2. All run-pass tests pass under LLVM.
<a id="P08.9.3"></a>

3. Differential tests match the C backend exactly.
<a id="P08.9.4"></a>

4. Verification (`clang`/`opt -passes=verify`) passes for every test.
<a id="P08.9.5"></a>

5. `--emit-llvm` includes basic debug metadata.

> _Estado de implementação: ver [status](../status/phase-08.md#7-movido-da-spec) (auditoria de aceitação §9.1)._

---

## 10. Risks & mitigations

| Risk | Mitigation |
|---|---|
| MSVC staticlib naming/linking | One known-good "hello" link path first; CI job. |
| Struct ABI mismatch | Shared ABI rules + differential tests. |
| alloca placement/loops | Entry-block alloca pattern; tests with loops. |
| LLVM version drift | Pin `clang` 22; textual IR is version-tolerant (opaque pointers, no native bindings). |

---

## 11. Frozen decisions

1. Target `x86_64-pc-windows-msvc` for the MVP.
2. Shared layout + ABI rules with the C backend.
3. Entry-block allocas for locals.
4. `Aggregate` via `insertvalue`.
5. Minimal DWARF from spans; expanded later.
6. Storage/access markers are no-ops in IR (verified in MIR).
7. No LLVM pass pipeline is run by the backend itself: only the mandatory
   verification performed by `clang`; optimization is Phase 29 (rev 2).
8. Enum payload layout is a byte-array payload with a tag (rev 2).

## 12. Open decisions

- Which optimization remarks/flags to expose in Phase 29.
