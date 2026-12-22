# Crate review — `codegen-llvm`

Review target: `crates/codegen-llvm/` only. Read-only review; no build, test, or
git operation was run (a parallel reviewer holds the target lock). Where the
report states that emitted IR is invalid, the claim was checked against the
pinned `docs/llvm.txt` (LLVM `llvmorg-22.1.0` LangRef) **and** against the host
`clang` 22.1.0 by assembling the same constructs through `clang -x ir -` on
stdin (no files written, no repository state touched).

---

## 1. Scope and metrics

| File | Lines | Role |
|---|---:|---|
| `src/lib.rs` | 202 | Public surface: `BackendInputs<'a>`, `LlvmResult`, `llvm_float`, `Generator` state (~40 fields), `BodyFacts`, `DbgRegion`, `global_name`/`global_symbol` |
| `src/runtime.rs` | 327 | Entry point `emit()`: target attrs, data layout, `!llvm.module.flags`, module typedefs, assembly order; `RUNTIME_C` / `runtime_source()` (the C runtime linked behind the IR); `emit_main` (synthetic `@main`); `llvm_attr_value` escaping |
| `src/types.rs` | 1098 | Type mapping `llvm_type`, enum layout, matrix/vector shapes, struct/class/vtable/itable/env types, GC trace glue (`emit_trace_value`), descriptors, `cmp_predicate`/`vec_binop_name` |
| `src/items.rs` | 796 | Runtime `declare`s, extern fn/global decls, move helpers (`tn_move_*`), range-move loop helpers, drop glue (`tn_drop_*`), `tn_typeinfo`/`tn_reflection` descriptors, collect passes |
| `src/body.rs` | 5365 | Statement/terminator/rvalue lowering, places, calls (direct/indirect/virtual/interface), strings + interpolation, atomics, print, drop/trace recursion, transpose glue; plus the §5.11 attribute fixpoint scanner (`scan_body_facts`, `apply_function_attrs`) |
| `src/globals.rs` | 318 | Slice descriptors + `tn_trace_slice_*` loops, top-level `let` globals, `static let` storage, folded initializers, `zero_init_value` |
| `src/debug.rs` | 212 | DWARF `LineTablesOnly`: `DIFile`/`DICompileUnit`/`DISubroutineType`/`DISubprogram`/`DILocation` and the `!dbg` attachment pass |
| **Total** | **8,316** | 7 files (lib + 6 modules) |

**PROJECT_STRUCTURE.md accuracy.** The Backends table row for
`codegen-llvm` reads "same five modules", which is wrong twice over:
`codegen-c` has 6 files (lib + 5 modules) and `codegen-llvm` has **7** (lib +
`types`, `items`, `body`, `globals`, `runtime`, **`debug`**). `debug.rs` has no
row anywhere in the table, and the module-split paragraph ("moved from
`lib.rs`") is stale for it. The rest of the row is accurate: the crate does
expose `emit`/`runtime_source`/`RUNTIME_C` (`crates/codegen-llvm/src/lib.rs:25`)
and the LLVM `BackendInputs` record really does carry the target CPU/feature
overrides (`crates/codegen-llvm/src/lib.rs:38-39`) that the C backend receives
through `link::target_args`.

---

## 2. Responsibility and API surface

- `pub fn emit(mir: &Mir, inputs: &BackendInputs) -> LlvmResult` — the single
  entry point, re-exported from `lib.rs:25`. Returns textual IR plus a
  `Vec<Diagnostic>`; the driver reports the diagnostics and aborts before
  linking (`crates/driver/src/pipeline.rs:1346-1352`).
- `pub fn runtime_source() -> String` and `pub const RUNTIME_C: &str` — the C
  translation unit clang compiles alongside the IR
  (`crates/link/src/lib.rs:318-339`).
- `pub struct BackendInputs<'a>` — 9 borrowed fields (no `CheckResult`), plus
  `pub fn llvm_float(value: f64, single: bool) -> String`.
- Everything else is crate-private: `Generator`, `BodyFacts`, `DbgRegion`, the
  six modules. No external dependencies (`crates/codegen-llvm/Cargo.toml`:
  `diag`, `ast`, `hir`, `resolve`, `span`, `ty`, `mir`, `runtime-c`).

The surface is intentionally minimal and matches the phase-08 §3 data model
(`emit_llvm_text` → string; no native target machine). The `emit()` function
is the only place the module is assembled, and the assembly order (header →
intrinsic decls → globals → bodies → loop metadata → debug metadata) is
explicit and deterministic (`crates/codegen-llvm/src/runtime.rs:174-225`),
which satisfies phase-08 invariant 5 (deterministic IR).

---

## 3. Architecture and design assessment

**Emit strategy.** Single-pass, string-building MIR walker. Each body is
emitted into one `String` buffer in entry-block-alloca form
(`crates/codegen-llvm/src/body.rs:84-114`), then two *textual post-passes*
rewrite that buffer: an alloca hoist that moves every `= alloca` line into
`bb0` (`body.rs:141-156`), and finally attribute insertion and `!dbg`
attachment (`body.rs:5286-5364`, `debug.rs:153-186`). The hoist has a
documented, correct motivation (stack-resident scratch across allocation calls
so the conservative GC sees them) and is scoped to one function's text, so the
`find("bb0:\n")` anchor cannot escape into a neighbouring glue function.

**Module split.** The split is real and readable: type mapping is separated
from body lowering, globals from items, and debug info from both. `body.rs`
(5,365 lines) is the outlier by a wide margin (64% of the crate) — it holds
statement lowering, rvalue lowering, calls, strings/interpolation, atomics,
drop/trace recursion, matrix transposition *and* the §5.11 fixpoint. This is a
maintainability risk rather than a correctness one, but every one of the
findings below that touches emitted IR lives in that file.

**Type mapping.** `llvm_type` (`types.rs:684-804`) is a total function over
`TyKind` with one guarded `i32` fallback that reports **E0801** rather than
emitting a silently wrong module (`types.rs:797-802`, `lib.rs:157-165`), which
is the right call. The mapping is structurally faithful to the C backend:
`string`/`Slice`/`RawColumn`/`TypeSet` → `{ ptr, i64 }` (C: `tn_string`,
`{ptr,len}` slices), `Optional` → `{ i1, T }` (C: `struct { uint8_t present;
T value; }`, `crates/codegen-c/src/items.rs:577-584`), `Result` → `{ i1, ok,
err }` (C: `crates/codegen-c/src/items.rs:585-593`), fixed arrays → `[N x T]`,
enums → `{ i32 tag, [pad], [payload bytes], [tail] }`. Packed structs use
LLVM's `<{ … }>` form, which LangRef 22.1.0 defines as "alignment of the
struct is one byte, and … no padding between the elements"
(`docs/llvm.txt:4806-4811`) — exactly C's `__attribute__((packed))`, and the
emitter correctly downgrades field accesses in that case to `align 1`
(`body.rs:398-410`, `body.rs:4442-4450`, matching phase-08 §5.3 rev 5).
Anonymous struct types are used where the C backend emits named typedefs
(`%tn_closure` vs `tn_closure`, inline `{ ptr, ptr }` vs `tn_iface`); the two
are ABI-equal and the runtime-facing structs match field for field (see §5).

**Aggregate construction** is frozen to `insertvalue`/`insertelement` chains
(`body.rs:2131-2179`, `body.rs:3722-3789`, `body.rs:925-942`), per phase-08
frozen decision 4. `Aggregate` in the spec's rvalue table is covered by
`StructCtor`/`TupleCtor`/`ArrayCtor`/`EnumCtor`.

**Runtime layout parity.** The `%tn_reflection`/`%tn_typeinfo`/`%tn_string`/
`%tn_closure` aliases emitted at `runtime.rs:201-203` and the
`%tn_typeinfo`/`%tn_reflection` globals at `items.rs:713-716`/`items.rs:788-792`
are field-for-field identical to the C backend's `tn_reflection`, `tn_typeinfo`
(`crates/codegen-c/src/items.rs:709-723`) and to `runtime-c`'s `tn_string`. A
sibling review's claims that `tn_typedesc` is `{ i64, i64, ptr }` in the LLVM
backend "disagreeing with `runtime-c`", and that `%tn_closure = { ptr, ptr }`
disagrees with the runtime, are **not correct**: `runtime-c`'s `tn_typedesc`
*is* `{ size_t size; size_t align; void (*trace)(…); }` (`crates/runtime-c/src/lib.rs:36-40`),
which on x86-64 is exactly `{ i64, i64, ptr }`, and the closure pair is
documented in the runtime itself as "code first, then the environment (the
layout both backends already use for every closure call)"
(`crates/runtime-c/src/lib.rs:573-577`). The only real disagreement is the
descriptor `size` *value*, which is dead in the runtime — see P3-1.

**Coupling.** `BackendInputs` is narrow, but the *code* imports `ast`/`hir`
types in three places the task names, and this is not an LLVM-specific defect
(§4, P2-3).

---

## 4. Findings

`[P1] The critical-section lock/unlock helpers are called without a declaration` — crates/codegen-llvm/src/body.rs:584

> **COORDINATOR VERIFICATION (2026-10-11): NOT REPRODUCED — withdrawn.** The
> declarations *are* present in the emitted module, just not from
> `items.rs::emit_runtime_decls` (lines 6-93). `emit_extern_decls`
> (`crates/codegen-llvm/src/items.rs:94-107`) emits a `declare` for every entry of
> `tables.extern_fns` whose `is_import` is set, and the compiler-known
> `std.sync` lock primitives are registered there. Evidence:
> 1. `cargo run -q -p driver -- build --backend llvm --emit-llvm tests\parallel\shared_stats.tn`
>    prints `declare void @tn_mutex_lock(ptr)` … `declare void @tn_rwlock_write_unlock(ptr)`
>    alongside the matching `call void @tn_mutex_lock(ptr %t29), !dbg !1000004`;
> 2. the four differentials the review expected to be red pass:
>    `cargo test -p driver --test codegen shared` → `4 passed; 0 failed`
>    (`shared_critical_section`, `shared_stats_in_parallel`, `shared_rwlock`,
>    `shared_place_use`), as does the whole suite (966 `.tn` fixtures + 1363 Rust tests).
> The finding's *underlying observation* — that the lock declarations come from the
> extern-import table rather than the runtime-declaration list, unlike every other
> `tn_*` runtime symbol — is a fair **P3 consistency** note, not a blocking defect.
`emit_critical_section` emits `call void @tn_mutex_lock(ptr …)`,
`@tn_mutex_unlock`, `@tn_rwlock_read_lock`, `@tn_rwlock_read_unlock`,
`@tn_rwlock_write_lock`, `@tn_rwlock_write_unlock` (the policy table at
`body.rs:579-583`, the calls at `body.rs:584` and `body.rs:613`), but
`emit_runtime_decls` (`items.rs:6-84`) declares every other runtime symbol it
calls and **not these six**; they exist in the runtime
(`crates/runtime-c/src/lib.rs:695-743`) but only as C definitions, which cannot
declare a symbol in the `.ll` module. Verified on this host: `clang
-x ir -` rejects `call void @tn_mutex_lock(ptr null)` with
"`error: use of undefined value '@tn_mutex_lock'`" when no `declare` precedes
it, and accepts the same module once the declaration is present — so any
program using `Shared<T, Mutex|RwLock>.read/write` cannot be built by the
principal backend, while the C backend links fine. The four
`check_both` differential fixtures that exercise exactly this path
(`crates/driver/tests/codegen.rs:11912-11945`, `11947-11959`, which
`expect("llvm backend")` and therefore fail loudly) should be red unless
clang is absent on the machine — I did not run the suite.
Fix: add the six `declare void @tn_…_lock/unlock(ptr) nounwind nosync` lines to
`emit_runtime_decls`, and extend the driver's differential set to cover both
policies on both backends.

`[P1] `index_slice`/`index_slice_unchecked` hardcode `sext i32` for the index operand` — crates/codegen-llvm/src/body.rs:4338

> **COORDINATOR VERIFICATION (2026-10-11): CONFIRMED, with a minimal reproducer.** A
> fixture `let xs: [i32] = [10, 20, 30]; let i: i8 = 1; print(`${xs[i]}`);` (plus `u8`
> and `i16` variants) passes `tn check` with no diagnostic, runs correctly on the C
> backend (`203010`), and fails to build on LLVM:
> `target/tn_build/index_probe.ll:132:19: error: '%t9' defined with type 'i8' but expected 'i32'`
> from `%t10 = sext i32 %t9 to i64` — surfaced as `error[E0803]: clang failed to compile
> the generated LLVM IR`. So this is a hard backend-blocking divergence for any
> non-`i32`/`i64` slice index, exactly as described.
Both paths widen a non-`i64` index with `sext i32 {idx} to i64` where `i32` is
a literal, not the operand's type, so an `i8`/`i16`/`u8`/`u16` index produces
`sext i32 %t, …` on an operand whose type is not `i32` — clang 22.1.0 rejects
that with "`%t defined with type 'i8' but expected 'i32'`" (verified with
`clang -x ir -`). The scenario is reachable: the checker accepts *any* integer
index (`crates/ty/src/check.rs:13645-13659` unifies the index with a fresh
integer variable) and MIR forwards the operand unchanged
(`crates/mir/src/lower.rs:2469-2474`), so `let s: []i64 = [10, 20]; let k: i8
= 1; print(s[k]);` type-checks and compiles on the C backend but fails LLVM
verification. Every sibling site does this correctly — `index_array`
(`body.rs:4299-4307`), `AccessIndexRef` (`body.rs:234-241`), `IndexAddr`
(`body.rs:2618-2625`), `IndexSet` (`body.rs:809-816`), `Gather`/`Scatter`
(`body.rs:3018-3023`) and `SliceTail`/`SliceRange` (`body.rs:3233-3240`,
`3303-3313`) all use the operand's own LLVM type — so this is a copy-paste
defect in exactly two functions. Fix: use `self.llvm_type(self.operand_ty(index))`
in both, and add a differential fixture that indexes a slice with an `i8`/`u16`
index.

`[P2] The `memory(...)` attribute fixpoint does not classify atomic memory operations` — crates/codegen-llvm/src/body.rs:5216
`scan_body_facts` recognizes only three instruction shapes: `%tN = alloca |
getelementptr | bitcast ptr | load | call`, a bare `store ` line, and a bare
`call ` line. Every atomic form the emitter produces falls through
unclassified: `store atomic …` (emitted at `body.rs:716-719`) does not match
the `store ` prefix, `load atomic …` (`body.rs:3136`) does not match `load `,
and `%tN = atomicrmw …` / `%tN = cmpxchg …` (`body.rs:3127`, `body.rs:3150`)
match none of the `%tN = …` sub-forms. A body whose only memory effect is an
atomic on a by-reference parameter (whose slot is a `gep` from a *loaded*
pointer, hence not alloca-derived) or any heap-backed place therefore ends up
with `memory(none)` (the `else` branch at `body.rs:5272-5279`). LangRef is
explicit that writing a location described by `memory(none)` is "immediate
undefined behavior" (`docs/llvm.txt:2207-2218`), so the promise is unsound and
LLVM is licensed to delete or reorder the access. Scenario: `fn bump(write
self a: Atomic<i64>) -> i64 { return a.fetch_add(1); }` — the parameter is
`ptr`, the RMW targets a `gep` from the loaded pointer, and the emitted
`define` claims `memory(none)`. Fix: recognize the four atomic opcodes in the
scanner and classify their pointer operand the way `store`/`load` are
classified; add a fixture that asserts no `memory(` tier on an atomic body.

`[P2] Synthetic `@main` hardcodes the entry point's return type as `i32` — **latente, não provável** (o `call i32` está mesmo no IR para um `main() -> i64`, mas o clang aceita e as duas backends correm limpas; o efeito só é visível no texto do IR, que o vocabulário das sondas não classifica)` — crates/codegen-llvm/src/runtime.rs:314
The non-unit branch emits `%r = call i32 @tn_f{}(…)` and `ret i32 %r` with no
conversion, while the C backend emits `return (int)tn_f{}(…)`
(`crates/codegen-c/src/runtime.rs:142`) and therefore accepts any scalar or
pointer return. E5101 constrains only the entry's *parameters*
(`crates/driver/src/pipeline.rs:814-825`), and nothing in the specs fixes the
entry's return type, so `fn main() -> i64 { … }` type-checks, builds on the C
backend, and produces a type-invalid `call i32` on LLVM. Fix: emit the call
with the entry body's own LLVM return type (`body.ret`) and convert to `i32`
with the same truncation the C cast performs — or reject a non-`i32`/unit
entry return with a diagnostic on both backends, which is the spec gap that
should be closed first.

`[P2] PROJECT_STRUCTURE.md layering rule 1 is violated by both backends and is unsatisfiable as written` — crates/codegen-llvm/src/lib.rs:93
`Generator` carries `fn_access: HashMap<resolve::DefId, Vec<hir::HirAccess>>`
(`lib.rs:93`), `cmp_predicate`/`vec_binop_name` map `ast::BinOp`
(`types.rs:945-969`, `types.rs:981`), and `body.rs` matches `hir::{Const,
AtomicOp, AtomicOrder, SyncPolicy, ReduceOp, MaskTestOp, MathBinaryOp}` (e.g.
`body.rs:579-583`, `body.rs:1300`, `body.rs:2499-2507`, `body.rs:3429-3433`,
`body.rs:3460-3474`) — with `ast` and `hir` in `Cargo.toml` dependencies. This
is **not** an LLVM-specific defect: `codegen-c` does the identical thing
(`crates/codegen-c/src/lib.rs:101`, `src/lib.rs:149`, `src/body.rs:964`,
`1362`, `1930`, `1986`, `1517`, `1564`). The root cause is that the MIR data
model itself embeds frontend value enums — `hir::MathUnaryOp/MathBinaryOp/
ReduceOp/MaskTestOp/AtomicOp/AtomicOrder/SyncPolicy/HirAccess`,
`ast::BinOp/UnOp/RegionRequest/SpawnKind` (`crates/mir/src/data.rs:305-338`,
`452-457`, `476`, `760`, `806`, `824`) — so *no* consumer of `(&Mir,
&BackendInputs)` can avoid the imports. Consequence: any review enforcing
rule 1 literally reports a false positive on both backends, while the risk the
rule actually targets (a backend reaching into a frontend *analysis pass*) is
never expressed. Fix: reword rule 1 to forbid frontend passes/queries rather
than value types (or move those enums into `mir`), so the documented boundary
describes the real one.

`[P2] Bare `print` of a `char`: loud failure on LLVM, silent no-op on C` — crates/codegen-llvm/src/body.rs:4671
`emit_print` has no `TyKind::Char` arm, so `print(c)` for a `char` operand
falls into the catch-all and reports **E0801** ("cannot print this type with
the LLVM backend"), while the C backend's `print_call` maps the same type to
`(void)0` (`crates/codegen-c/src/body.rs:2607`) and prints nothing. Phase-08
§5.12's frozen helper table lists `i8/i16/i32/i64/u*/f32/f64/bool/string` and
omits `char` even though the interpolation path formats it
(`body.rs:1474-1494`), so neither backend implements a rule and the two
disagree — a divergence for any fixture that prints a character. Fix: decide
the rule (the natural one is `zext`/`sext` to `i32` and `@tn_print_i32`, i.e.
the code point) and add it to §5.12 on both backends with a differential
fixture.

`[P3] Closure-env and class descriptors carry a `size` that neither backend computes the same way` — crates/codegen-llvm/src/types.rs:455
`emit_env_types` computes the env descriptor's size as the **sum of the capture
field sizes**, while `closure_ctor` allocates a **GEP-derived** size
(`body.rs:3906-3912`: `getelementptr %tn_env{id}, ptr null, i32 1` →
`ptrtoint`), and the C backend uses `sizeof(tn_env{id})`
(`crates/codegen-c/src/types.rs:453`); `@tn_desc_class{}` uses
`class_size + 8` (`types.rs:73-76`) against C's `sizeof(tn_c{})`
(`crates/codegen-c/src/types.rs:69`). All three disagree whenever padding is
involved (e.g. captures `i8`+`i64` sum to 9 but the object is 16 bytes). It is
inert today — the runtime reads `o->size` and `d->trace`, never `d->size`
(`crates/runtime-c/src/lib.rs:127-128`, and `tn_desc_bytes = { 0, 1, … }` at
`runtime-c/src/lib.rs:665` proves it) — which is also why the sibling report's
"the two backends disagree on a dead `size` field" is accurate in fact but not
in impact. Fix: either use the GEP-derived/`sizeof` value on both sides so the
shared ABI struct is not silently wrong, or delete the field from both
descriptors.

`[P3] Codegen diagnostics carry no span` — crates/codegen-llvm/src/lib.rs:161
Every diagnostic this crate emits is `Diagnostic::error(code, msg)` with no
label: `lib.rs:161` (E0801 unmapped type), `body.rs:1780`, `body.rs:2151`,
`body.rs:3808`, `body.rs:4388`, `body.rs:4672`, `body.rs:4149`,
`body.rs:4168`, and `items.rs:286` (E2508). `diag::Diagnostic` makes labels
optional and its renderers handle the span-less case, so nothing crashes, but
the Phase-0 invariant "diagnostics always have ≥ 1 span"
(`docs/IMPLEMENTATION_PLAN.md`, Phase 0) is broken, and the user gets a
caret-less message with no location for an error that is always triggered by
some source construct — the §9.4 sweep found 8 such non-emittable fixtures
this way. Fix: thread the nearest available span (`stmt`/operand/local span)
into these errors, at least for the source-triggered ones (print limits, slice
literal in value position, unmapped type).

`[P3] `zero_init_value` silently zeroes leaked `Infer`/`Param`/`Unknown`/`Error` types` — crates/codegen-llvm/src/globals.rs:309
The arm at `globals.rs:309-311` returns `"0"` for exactly the type kinds that
`llvm_type` treats as an internal invariant violation and reports as **E0801**
(`types.rs:797-802`). It is not currently reachable without also raising the
error, because every emit site calls `llvm_type` for the same `TyId` first
(`globals.rs:107` and `globals.rs:154` for storage, `body.rs:290` for
assignments, `globals.rs:233` for each aggregate element), and the driver
aborts on the error — so this is a latent inconsistency rather than a live
miscompile. It matters because the fallback is only three lines away from
silently emitting a zeroed `i32` for a leaked parametric type on a future emit
path. Fix: call `self.note_unsupported(ty)` in that arm, mirroring
`llvm_type`'s contract.

`[P3] `Return(Some(unit))` derives unit-ness from the operand, not the function's declared type` — crates/codegen-llvm/src/body.rs:985
`emit_term` decides between `ret void` and `ret <ty> <v>` from the *operand's*
type (`body.rs:977-991`), while the value-less path correctly uses
`current_ret` and emits `unreachable` for a dead path (`body.rs:999-1007`).
On the same dead path (`Return(Some(op))` where `op` is unit-typed inside a
value-returning body) the two paths disagree: one emits `unreachable`, the
other emits `ret void` in a function declared to return a value, which is
invalid IR. MIR is expected not to produce that form (the reachable case is
frozen E0502), so this is a hardening item, not a live defect. Fix: gate the
`Return(Some(..))` branch on `current_ret` as well, or assert that the operand
type matches it.

---

## 5. Spec conformance

Governing spec: `docs/plans/phase-08-llvm-backend.md` rev 6 (frozen, Partial),
audit §9.1. Checked against the pinned LangRef (`docs/llvm.txt`,
`llvmorg-22.1.0`) rather than memory.

**Conformant (spot-checked against LangRef):**

- **Module header.** `target datalayout` strings are the clang-22-canonical
  Windows/Linux forms (`runtime.rs:169-173`); `!llvm.module.flags` uses
  behavior values 1 (Error) for `wchar_size` and 2 (Warning) for
  `Debug Info Version`, exactly the documented triplet form
  (`runtime.rs:184-200`, `docs/llvm.txt:8737-8771`). §5.8's Windows
  `CodeView` flag and `Debug Info Version = 3` are both present and gated on a
  CU existing.
- **Hex float literals.** `llvm_float` emits `0x` + 16 hex digits for both
  `float` and `double` (`lib.rs:54-61`), which is precisely LangRef's
  "bfloat, half, float, and double are represented using the 16-digit form …
  and must be exactly representable" (`docs/llvm.txt:4888-4892`).
- **Packed structs.** `<{ … }>` with `align 1` field accesses matches LangRef's
  packed-struct rule (`docs/llvm.txt:4806-4811`) and phase-08 §5.3 rev 5.
- **Function attributes.** `nounwind`, `nosync`, `willreturn`, `norecurse`,
  `memory(none|read)` all exist with those spellings in 22.1.0
  (`docs/llvm.txt:2185-2194`, `2365-2396`); `willreturn`'s fixpoint
  (`body.rs:5296-5319`) is a least fixpoint seeded only by the runtime
  whitelist + returning intrinsics, with `tn_bounds_check*` excluded because
  its failure path aborts — exactly the frozen §5.11 rule. Synthetic glue is
  unattributed, per §5.11.
- **Intrinsics.** `llvm.memcpy/memset/memmove.p0…i64` with `i1 immarg`
  (`items.rs:36-40`), `llvm.sqrt/fabs/sin/cos/floor/ceil/round/trunc` (declared
  dynamically, `body.rs:3489-3490`), `llvm.{s,u}{add,sub}.sat.{i8…i64,vNiM}`
  (`body.rs:2962-2969` — spellings confirmed at `docs/llvm.txt:18949-18952`),
  `llvm.vector.reduce.{add,smin,smax,umin,umax,and,or,fmin,fmax}.vN…`
  (`body.rs:2282`, `2508`, `2532` — spellings confirmed at
  `docs/llvm.txt:20430`, `20528`).
- **Float min/max parity.** `llvm.minnum` follows IEEE-754-2008 minNum and
  "matches the recommended behavior for the libm function `fmin`"
  (`docs/llvm.txt:17482-17514`); the LLVM path adds a zero-sign correction
  (`body.rs:1146-1191`) that reproduces the runtime's C rules exactly — min
  returns -0 when *either* operand is -0 (`or` of the bit patterns) and max
  only when *both* are (`and`), matching `crates/runtime-c/src/lib.rs:917-932`.
  The claim in the code that x86 may pick the other zero on an equality is
  LangRef's own caveat. Parity is real for qNaN and signed zero.
- **Atomics.** Ordering map `Relaxed→monotonic`, `Acquire→acquire`,
  `Release→release`, `AcqRel→acq_rel`, `SeqCst→seq_cst` (`body.rs:709-715`,
  `3095-3101`) is the documented mapping; the failure ordering demotion
  (release→monotonic, acq_rel→acquire) at `body.rs:3105-3109` is required
  because LLVM rejects those failure orderings.
- **`!llvm.loop`.** `!N = distinct !{!N, !{!"llvm.loop.vectorize.enable", i1
  b}}` (`body.rs:184-195`) matches the documented loop-metadata form
  (`docs/llvm.txt:7728-7739`), gated by the `mir_loops` verdict.
- **DWARF.** `DICompileUnit(... emissionKind: LineTablesOnly)`,
  `!DISubroutineType(types: !{null})`, `DISubprogram(... type: !N,
  spFlags: DISPFlagDefinition, unit: !N)`, `DILocation(line:, column:, scope:)`
  and `!llvm.dbg.cu` (`debug.rs:52-103`) match the documented node shapes
  (`docs/llvm.txt:6418-6444`, `6841-6867`, `6918`), and §5.8's frozen
  anchor order (call span → read span → definition span) is implemented
  verbatim in `dbg_anchor` (`debug.rs:192-212`).
- **Aggregate/ABI parity.** Optional/Result/enum/range/slice layouts match the
  C backend's typedefs (see §3); class objects, vtables and itables use the
  same `{ptr vtable, fields…}` base-first layout as
  `crates/codegen-c/src/types.rs:43-72`.

**Deviations recorded (all pre-existing and documented in the phase banner,
not new findings):**

1. §4's `Result = { i32 tag, union { T ok, E err } }` — implemented as
   `{ i1, ok, err }` on *both* backends (`types.rs:714-718`,
   `crates/codegen-c/src/items.rs:585-593`), i.e. the spec table is stale, not
   the code.
2. §4's `Range = { T start, T end, i1 inclusive }` — the `inclusive` flag is a
   *type-level* property (`TyKind::Range(inner, inclusive)`), so the value is
   `{ T, T }` on both backends (`types.rs:738-744`,
   `crates/codegen-c/src/types.rs:620-622`).
3. §4's `Func = function pointer` — an internal closure is the fat
   `%tn_closure` (`types.rs:791-796`), justified by Phase 49 §2.6.
4. §5.5's `Alloc` → `tn_alloc(sizeof(T), align)` — `Stmt::Alloc` is a no-op in
   both backends (`body.rs:549`). Verified inert: `Stmt::Alloc` is never
   *constructed* by MIR lowering (only consumed by analyses, `verify`, `dump`),
   so it is a reserved form, exactly as §5.5's "(Phase 16 hooks)" language
   anticipates.
5. §5.8 promises line tables only; that is what is emitted — no type debug
   info, no lexical blocks, no `inlinedAt`.
6. §5.11's `nofree` is correctly *not* emitted (the GC may free during
   allocation), and `alias.scope`/`noalias`/TBAA are correctly absent (§5.3
   rev 5 defers them to Phase 23 / G04).

---

## 6. Test coverage

- **No in-crate unit tests.** `grep '#\[test\]'` over `crates/codegen-llvm/src`
  returns nothing; `types.rs`, `body.rs`, `items.rs`, `globals.rs`,
  `runtime.rs`, `debug.rs` and `lib.rs` have no `#[cfg(test)]` modules. Every
  guarantee about this crate is asserted from `crates/driver/tests/codegen.rs`.
- **Differential corpus.** `check_both` builds and executes the same program
  through both backends and asserts byte-identical stdout
  (`crates/driver/tests/codegen.rs:214-220`). The suite is the only execution
  evidence for the crate (`tn test` is check-only by design — phase-08 §9.1
  item 2), and it covers: aggregate/string/optional/enum/range/atomic
  lowering, closures and itables, reflection descriptors
  (`codegen.rs:5860-5934`), GC thresholds, and the phase-08-specific IR
  assertions.
- **LLVM-specific assertions.** `llvm_function_attributes_proven_and_conservative`
  (`codegen.rs:8482-8556`) pins the exact attribute strings for a pure leaf, a
  loop body, a bounds-checked slice index and a global reader — including the
  *negative* cases (no `willreturn` on a loop or a bounds-checked body, no
  `memory(...)` with an unknown call);
  `llvm_function_attributes_denied_on_recursion` (`codegen.rs:8582`) pins the
  negative fixpoint; `llvm_emit_llvm_carries_debug_line_tables`
  (`codegen.rs:8689-8733`) pins `!llvm.dbg.cu`, `LineTablesOnly`,
  `DISubprogram`, `DILocation`, `Debug Info Version`, `!dbg` on the define line
  and on instructions, and the absence of debug info on synthetic `main`.
  This is unusually good coverage for the frozen rev-5/rev-6 rules.
- **Gaps that map to the findings above.** No fixture indexes a slice with an
  `i8`/`u16`/`u32` index (P1-2); no fixture emits an atomic through a by-ref
  parameter or a heap place, so the `memory(...)` hole (P2-1) is untested; and
  the four `Shared` differentials (P1-1) are the only coverage of the
  critical-section path, all of which depend on clang being available
  (`codegen.rs:24-30`). No fixture prints a `char` (P2-4), and no fixture uses
  a non-`i32` entry return (P2-2).

---

## 7. Risks and technical debt

1. **Textual post-passes over the body buffer.** Two of the crate's invariants
   (attribute insertion and `!dbg` attachment) are implemented by re-scanning
   `Generator::body` as text. `apply_function_attrs` finds the parameter-list
   close with `self.body[define_at..].find(')')` (`body.rs:5359`) — sound today
   only because no emitted parameter type contains `)`; a function-pointer
   parameter type spelled inline would silently shift the insertion point.
   `scan_body_facts` (`body.rs:5157-5280`) re-parses instruction text to decide
   attributes, so any change to the emitter's spelling silently changes the
   §5.11 fixpoint, and unrecognized forms (P2-1) fail *open*. This is the
   crate's largest structural debt: the fixpoint should consume structured
   `BodyFacts` recorded while lowering instead of a second parse.
2. **`body.rs` concentration.** 5,365 of 8,316 lines in one file, holding at
   least seven distinct responsibilities. Every IR-correctness finding in §4 is
   in it. Splitting along the rvalue/statement/terminator seam (or extracting
   the string/interpolation and drop/trace recursion) would make the emitter
   reviewable at all.
3. **Enum/GC descriptors emitted by hand.** `emit_trace_value`
   (`types.rs:488-672`) and `emit_drop_value` (`body.rs:4683-4901`) are two
   separate structural walks over the same type lattice (plus
   `emit_move_helper_body`, `items.rs:386-608`, a third). They agree today, but
   the "one canonical owner per semantic fact" rule (`docs/ENGINEERING.md`,
   ENG-2.1) is violated three ways for enum/aggregate component traversal, and
   any divergence shows up as a GC correctness bug, not a compile error.
4. **Untested-by-differential surfaces.** `--target-cpu`/`--target-feature`
   attributes are emitted with LLVM string escaping (`runtime.rs:80-98`,
   `232-242`) but `native` is filtered out (`runtime.rs:82`) because LLVM
   cannot resolve the driver alias inside IR — a documented Phase-33 remainder
   (P3-20) that leaves `--target-cpu=native` silently a no-op for the IR while
   the clang driver applies it.
5. **`memory(none)` claims rest on alloca provenance that the emitter does not
   track.** Even with P2-1 fixed, the heuristic "a `gep` from an alloca is
   alloca storage" holds only because every class/interface/heap access in the
   current emitter routes through an explicit `load ptr` first
   (`body.rs:1112-1120`, `body.rs:4400-4401`, `body.rs:374-377`). That is an
   unwritten invariant of the emitter, not a checked one.
6. **11 recorded §9.4 IR-verification fixtures** (3 type-invalid + 8
   non-emittable) are open, owned by this crate; they are the practical
   symptom list for the class of defect P1-2 belongs to.

---

## 8. Recommendations (top 5, prioritized)

1. **Declare the six lock/unlock runtime symbols** (P1-1). One stanza in
   `emit_runtime_decls` (`items.rs:6-84`) restores the whole critical-section
   feature to the LLVM backend; add a `Shared<T, Mutex>` and a `Shared<T,
   RwLock>` differential if the existing four are being skipped, and re-run
   `cargo test -p driver --test codegen.rs` to confirm the recorded 189/189 is
   real.
2. **Fix the two hardcoded `sext i32` sites** (P1-2) and add a
   narrow-integer-index fixture. This is a two-line change that closes the only
   *reachable* invalid-IR path found, and it restores the invariant the phase
   spec states as DoD 4 ("verification passes for every test").
3. **Make the §5.11 attribute fixpoint structural.** Record read/write
   provenance and every memory-touching opcode (atomics included) in
   `BodyFacts` while lowering, and derive `memory(...)`/`willreturn`/
   `norecurse` from that instead of re-scanning text. This closes P2-1 and the
   two "fail-open/parse-fragile" risks in §7.1 and §7.5 at once, and it is the
   prerequisite for the Phase-23 `memory(argmem: ...)`/`FnEffects` increment.
4. **Rewrite PROJECT_STRUCTURE.md's Backends row and rule 1** (P2-3, §1). Add
   the `debug.rs` module, correct "same five modules", and reword rule 1 to
   forbid frontend *analysis* APIs rather than value types — otherwise the
   documented layering contract is one that both backends necessarily break, and
   reviews will keep spending effort on the false positive.
5. **Close the three small spec gaps with fixtures rather than code:**
   `print(char)` (P2-4 — both backends, same rule, one differential), the entry
   point's return type (P2-2 — pick `i32`-or-unit and enforce it on both
   backends, or emit the conversion), and the descriptor `size` field (P3-1 —
   make both backends compute it the same way or drop it). Each is cheap, each
   is currently an inconsistency between the two backends rather than a bug,
   and each is exactly the kind of divergence the differential harness exists
   to catch.
