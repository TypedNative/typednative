# Crate review — `codegen-c`

Review of the MIR → self-contained C backend (`crates/codegen-c/`), read against
`docs/plans/phase-07-c-backend.md` (rev 5, frozen), `docs/plans/phase-37-*`,
`docs/plans/phase-30-*`, `docs/PROJECT_STRUCTURE.md` and `docs/ENGINEERING.md`
(rev 2). Read-only review; no build, test, or clippy run (another reviewer holds
the target lock), so every statement below is backed by a line that was read,
not by command output.

## 1. Scope and metrics

| File | Lines | Role |
|---|---:|---|
| `crates/codegen-c/src/lib.rs` | 200 | `BackendInputs`/`CodegenResult`, the `AggKey` ordering key, the `Generator` state struct, `ast::BinOp`/`ast::UnOp` → C operator tables, `c_string_literal` |
| `crates/codegen-c/src/runtime.rs` | 154 | `emit` entry point, the fixed emission order in `Generator::run`, `main` generation |
| `crates/codegen-c/src/types.rs` | 855 | `c_type`/`c_declarator` type mapping, struct/class/tuple/env typedefs, vtables, itables + trampolines, class constructors, precise GC `tn_trace_*` emission, scalar/aggregate helpers |
| `crates/codegen-c/src/items.rs` | 1363 | type collectors, the `AggKey` dependency DFS, every aggregate typedef, the C prelude/runtime helpers, prototypes, `tn_move_*`/`tn_move_range_*`/`tn_drop_*` glue, `tn_typeinfo_*`/`tn_reflection_*` descriptors |
| `crates/codegen-c/src/body.rs` | 2902 | bodies, statements, `rvalue_expr` (all ~60 MIR rvalues), terminators, operands/constants, drop glue, place/field stepping, `print`/template formatting |
| `crates/codegen-c/src/globals.rs` | 260 | top-level `let` and local `static let` storage, folded-constant initializers, `undefined` zero-init, slice element descriptors |
| **Total** | **5734** | |

(Measured as newline-delimited lines; ±1 per file depending on the trailing
newline. `body.rs` alone is 51 % of the crate.)

**`docs/PROJECT_STRUCTURE.md` accuracy.** The "Backends" table is accurate on
modules and ownership: the six modules exist with those names, the crate's
product is a self-contained C TU, and `BackendInputs` really is a narrow record
rather than a whole `CheckResult` (`lib.rs:27-35`, `driver/src/pipeline.rs:1288-1296`).
The claim that the C backend "receives [target] settings through the shared
`link::target_args` path" is also accurate (`driver/src/pipeline.rs:1315`).

Two inaccuracies, both in the same section:

* Rule 1 ("Backends consume `(&Mir, &BackendInputs)` only — no `ast`/`hir` value
  imports") does **not** describe this crate; see finding 3. The crate's own
  manifest declares the dependency (`crates/codegen-c/Cargo.toml:9-10`).
* The phase-07 §3 postcondition quoted in the banner — "valid C11 … `-std=c11 -Wall -Wextra`"
  — is not met by the emitted text nor enforced by the build path; see finding 4.

## 2. Responsibility and API surface

Public surface is deliberately tiny — one function and two records:

* `pub fn emit(mir: &Mir, inputs: &BackendInputs) -> CodegenResult` (`runtime.rs:6`),
  re-exported as the crate root's only public item (`lib.rs:23`).
* `pub struct BackendInputs<'a>` (`lib.rs:27-35`): `tables`, `defs`, `loop_gating`,
  `cx`, `struct_instances`, `triple`, `all_types`.
* `pub struct CodegenResult { source: String, errors: Vec<Diagnostic> }` (`lib.rs:37-40`).

Everything else — `AggKey`, `Generator`, `c_type`, `c_declarator`, `emit_*` — is
private. `Generator` (`lib.rs:69-127`) is the whole backend: four borrowed
references (`cx`, `tables`, `struct_instances`, `defs`), one append-only output
`String`, and ~20 index sets used as the collection/emission protocol
(`optionals`, `results`, `slices`, `arrays`, `ranges`, `tuples`, `vectors`,
`matrices`, `simds`, `masks`, `move_helpers`, `range_move_helpers`,
`typeinfos`, `reflections`, `drop_helpers`, `destructor_glue`, `enum_seen`).

Note the asymmetry with the sibling: `codegen-llvm` exports `emit`,
`runtime_source` and `RUNTIME_C` (`crates/codegen-llvm/src/runtime.rs:6,24,79`),
while `codegen-c` inlines its runtime text by hand in
`items.rs::emit_prelude` (`items.rs:700-780`). Those two copies differ only in
the `tn_concat_str` ABI (return-by-value vs. out-parameter), which is a real
difference, so the duplication is within ENG-2.5 ("tolerate two occurrences").
The `int32_t` silent-fallback type still exists as a *value* (`types.rs:603`,
`:638`, `:669`, `:675`) but every occurrence is now paired with
`note_unsupported` → `E0701` (`runtime.rs:52-58`), so the P1-3 mitigation
("replace silent type fallbacks with diagnostics") is genuinely discharged for
the type path — with one exception, finding 9.

## 3. Architecture and design assessment

The design is a clean two-phase collector/emitter:

1. **Collect** — `collect_vectors` / `collect_optionals` / `collect_enum_payloads`
   walk every type reachable from MIR locals, returns, struct fields, instances,
   globals and static-load sites (`items.rs:6-222`) and populate the index sets.
2. **Order + emit** — `emit_aggregates` runs a post-order DFS over `AggKey`
   (`items.rs:231-344`) so every component typedef precedes the typedef that
   mentions it, with an `on_stack` guard that cuts pointer-based cycles
   (`items.rs:333-337`). `emit_agg` (`items.rs:510-614`) holds one arm per
   aggregate; the DFS is what makes the fixed-pass ordering a non-issue.

The type mapping is centralized in `c_type`/`c_declarator`
(`types.rs:563-730`), with `field_declarator`/`field_c_type` layering row-major
matrix storage on top (`types.rs:735-752`). Nested function-pointer declarators
are handled by recursion (`types.rs:716-730`), which is the right call: C's
abstract declarator cannot express `RET (*(*name)(P))(Q)`.

**What works well.** Totality of the rvalue/statement/terminator matches is
enforced by the Rust compiler, not by discipline: `rvalue_expr` has no wildcard
arm (`body.rs:1000-2460` ends at the explicit `Rvalue::Format` arm,
`body.rs:2451-2458`), and `emit_stmt`/`emit_term` cover every `Stmt`/
`Terminator` variant. For the current MIR surface that means phase-07 §3's
"unknown MIR constructs cause an ICE, never a silent default" holds *structurally*
for rvalues. Placement of the `unreachable!`-free paths is consistent: the only
`unreachable!` in the crate (`body.rs:1538`) is behind an exhaustive float
reduction match.

**The main structural wart** is that `rvalue_expr` — nominally an expression
renderer — is `&mut self` and writes *statements* into the output while
computing its result: bounds checks plus a temp declaration
(`body.rs:1569-1584`, `1605-1622`, `2107-2148`), lane stores
(`body.rs:1586-1604`, `1623-1642`), runtime calls (`body.rs:2018-2033`),
locks/unlocks (`body.rs:1994-2004`). Six sites return GNU statement
expressions so that a multi-use operand is evaluated once
(`body.rs:2051`, `:2160`, `:2178`, `:2346`, `:2440`, `:2445`). This makes the
"expression" function order-sensitive and non-reentrant, and it is why
`body.rs` is 2902 lines with `rvalue_expr` alone spanning ~460 lines and ~60
match arms — far outside ENG-3.1 (≤10) and ENG-3.4 (~50-80). An ENG-3.0
exception is justifiable (it is a dispatch table over a data-model enum), but
it should be recorded rather than left implicit.

**Second structural note:** the protocol between `c_type` and `emit_agg` is
*stringly typed*. `c_type` synthesizes `tn_opt_{tyid}` (`types.rs:592`) and
`AggKey::Optional(inner)` emits exactly that name (`items.rs:577-583`; same
pairing for `tn_res_*`, `tn_slice_*`, `tn_range_*`, `tn_arr_*`, `tn_vec_*`,
`tn_mat_*`, `tn_simd_*`, `tn_mask_*`, `tn_enum_*`, `tn_s{def}_{index}`). There
is no single owner of the name; a rename in one place produces an
unknown-type C error at clang time, not at review time. ENG-2.1 (one canonical
owner per semantic fact) would put both spellings behind one function.

## 4. Findings

`[P1] print of a composite is silently dropped — crates/codegen-c/src/body.rs:2607`

> **COORDINATOR VERIFICATION (2026-10-11): CONFIRMED, exactly as described.** A fixture
> with `struct Point { x: i32, y: i32 }` and `function main(): void { let p = Point(1, 2);
> print(p); }` run on the **C** backend exits 0 and prints **nothing**; the same program
> on the **LLVM** backend reports `error[E0801]: cannot print this type with the LLVM
> backend`. So the divergence is real and one-directional: the reference backend
> silently swallows the value where the principal backend refuses it. Related
> non-finding (checked while verifying): composite *template interpolation* is
> correct on both backends — `${p}` inside a backtick template renders
> `{ x: 1, y: 2 }` identically on C and LLVM (pinned by
> `tests/strings/template_composite.tn`), so this P1 is strictly about the direct
> `print(<composite>)` argument path.
`print_call` maps only `Str`, integer, float, `bool` and maps every other type to
the literal no-op `"(void)0)"`, so `emit_stmt` (`body.rs:291-295`) writes
`(void)0);` and the program prints nothing. The type checker cannot catch it:
`print`'s parameter is typed `self.cx.unknown()`
(`crates/ty/src/check.rs:7561-7572`), and E0313 is only raised on the template
path (`crates/ty/src/check.rs:6569`, `:6702`), so `print(p)` on a struct reaches
MIR as `Rvalue::Print` (`crates/mir/src/lower.rs:2914-2922`). The LLVM backend
refuses loudly with E0801 (`crates/codegen-llvm/src/body.rs:4671-4675`), and
phase-07 §4.9 freezes bare `print` as the *same shared surface* as §4.8
interpolation — a surface this crate already implements for composites in
`concat_format` (`body.rs:634-729`). Fix: route `Rvalue::Print` through the same
per-type text builder and a single `tn_print_str`, or at minimum push `E0701`
instead of a silent no-op, then add a differential fixture — none exists
(`crates/driver/tests/codegen.rs:4488`, `:4514`, `:4540` all use the
`` `x=${v}` `` form only).

`[P2] Region-free allocation at two of four allocation sites — crates/codegen-c/src/body.rs:404`
Slice-literal buffers (`body.rs:404`) and class objects (`types.rs:416`) call
`tn_gc_alloc_desc` directly, bypassing the region-aware `tn_alloc_desc` that the
same crate uses for closure environments (`body.rs:803`, prelude at
`items.rs:736-739`) and `ColumnAlloc` (`body.rs:2161`), and that the LLVM
backend uses at all four sites (`crates/codegen-llvm/src/body.rs:326`, `:3360`,
`:3729`, `:3916`). Inside `region { }` the C backend therefore heap-allocates
objects the LLVM backend arena-allocates and frees at `tn_region_exit`
(`crates/runtime-c/src/lib.rs:351-363`), so the two backends disagree on
post-region ownership and the reference backend leaks the region's objects
permanently. Only one region fixture exists and it allocates a template string
(`tests/regions/region_ok.tn`), which routes through `tn_concat_str` →
`tn_alloc_checked_desc` and never touches this path, so the divergence is
unobserved. Fix: emit `tn_alloc_desc` at both sites; note the trade-off to
record — the region path deliberately drops the GC descriptor
(`crates/runtime-c/src/lib.rs:644-657`), so parity costs precise tracing inside
regions on both backends, and that cost should be an explicit decision.

`[P2] Documented backend boundary is violated and unenforceable — crates/codegen-c/src/lib.rs:101`
`PROJECT_STRUCTURE.md` rule 1 forbids `ast`/`hir` *value* imports, yet the
crate's manifest depends on both crates (`crates/codegen-c/Cargo.toml:9-10`)
and its state carries `fn_access: HashMap<DefId, Vec<hir::HirAccess>>`
(`lib.rs:101`), populated from MIR locals (`runtime.rs:43-49`) and consulted to
decide by-reference calls (`body.rs:26-40`). `ast`/`hir` enums are matched in at
least ten more places: `ast::BinOp`/`ast::UnOp` (`lib.rs:149-178`), `ast::Access`
(`body.rs:48-52`), `hir::Const` (`body.rs:964-997`), `hir::HirAccess`
(`body.rs:9`, `:28`, `:127`, `:142`, `:223`, `:1362`), `hir::AtomicOp`
(`body.rs:324`, `:1930`), `hir::AtomicOrder` (`body.rs:1910`),
`hir::ReduceOp` (`body.rs:1517-1550`), `hir::MaskTestOp` (`body.rs:1563`),
`hir::SyncPolicy` (`body.rs:1985-1993`) and `hir::MathUnaryOp`/`MathBinaryOp`
via `op.mnemonic()` (`body.rs:2329`, `:2344`, `:2357`). The root cause is in
the data model, not this crate: `crates/mir/src/data.rs:5-7` itself imports
`ast::{BinOp, UnOp}` and `hir::{Const, HirAccess}`, and `LocalDecl.access` is a
`HirAccess` (`crates/mir/src/data.rs:876`). Consequence: the boundary is not
type-checked, so any reordering or renaming in `hir`/`ast` silently changes C
codegen, and the documented rule misleads the next reader. Fix: either amend
`PROJECT_STRUCTURE.md` rule 1 to state the real rule ("backends consume only
`(&Mir, &BackendInputs)`; `Mir` currently embeds `ast`/`hir` operator, access
and constant enums"), or lift those enums into `mir` — the former is the
ENG-1.4 smallest coherent change.

`[P2] Emitted C is not C11, and the warning-clean gate is unenforced — crates/codegen-c/src/body.rs:2051`
Six sites emit GNU statement expressions — `({ … })` — as C values:
`body.rs:2051` (`Pin`), `:2160` (`ColumnAlloc`), `:2178` (`ColumnPush`), `:2346`
(integral `min`/`max`), `:2440` and `:2445` (`Relocate`). Under `-std=c11`
(strict) these are syntax errors, so phase-07 §3's postcondition ("the generated
C is valid C11") cannot be met as written. The build path never tests it:
`link::build_c` (`crates/link/src/lib.rs:276-301`) passes neither `-std=` nor
`-Wall -Wextra`, so the TU is compiled as clang's default GNU dialect, where
the extensions are accepted silently — and phase-07 §9.3 (warning-clean) stays
permanually unverifiable. Fix: either add `-Wall -Wextra` to `build_c` and
restructure the six sites into explicit `{ … }` statements plus a temp, or
record a spec change (CHANGELOG + phase rev) that the C backend targets the
GNU dialect. The second option also needs the banner's "C11" wording changed.

`[P2] Precise GC tracing is silently truncated at depth 32 — **latente, não provável** (a sonda não é expressável: a manifestação é um *use-after-free* não determinístico sob limiar de GC baixo; a truncagem na profundidade 32 é real em `types.rs:463`) — crates/codegen-c/src/types.rs:463`
`emit_trace_value` returns without emitting anything once `depth > 32`
(`types.rs:463-466`), and every class/environment/slice descriptor passes a
non-null trace (`types.rs:69-71`, `:451-454`, `globals.rs:252-256`). At runtime
`tn_gc_mark` calls the descriptor's trace and then **returns**, skipping the
conservative payload scan entirely (`crates/runtime-c/src/lib.rs:125-132`), so
the dropped slots are not scanned by any fallback. A type nested more than 32
levels therefore has its deeper managed pointers omitted from the mark phase
and the objects they reach can be collected while still live — a use-after-free
that only appears under a low GC threshold. The nesting is reachable without
exotic source: a recursive `struct Node { children: [Node] }` consumes two
levels per generation (verified: `size_align` does *not* recurse into a slice's
element, `crates/ty/src/layout.rs:63`, so the type itself is legal and
finite-sized), and a 17-deep distinct/generic wrapper chain reaches the same
cap. Fix: when the cap trips, emit the descriptor with a null trace so the
runtime falls back to the conservative scan, or report `E0701`; do not emit a
partial trace.

`[P2] Class allocation ignores the object type's alignment — crates/codegen-c/src/types.rs:416`
`tn_cnew_<def>` allocates with a hard-coded alignment of `8`, while the same
file honours a struct's declared `@align(N)` by putting `_Alignas(N)` on field 0
(`types.rs:20-27`) and `ty::size_align` raises the type's alignment accordingly
(`crates/ty/src/layout.rs:259-262`). A class whose flattened layout contains an
over-aligned field (Phase 32 makes `@align` observable) is therefore allocated
at 8-byte alignment and `tn_gc_alloc_desc` aligns the payload to 8
(`crates/runtime-c/src/lib.rs:307-322`), producing a misaligned object — UB on
aligned loads and on the `__atomic_*` builtins emitted by `Rvalue::Atomic`
(`body.rs:1930-1956`). This is shared with the LLVM backend
(`crates/codegen-llvm/src/body.rs:3729` also passes `8`), so it is not a
differential divergence, but it contradicts IMPLEMENTATION_PLAN's claim that
alignment is "honored on stack and heap". Fix: pass
`ty::size_align(tables, cx, class_ty).1` (or `_Alignof(tn_c<def>)`) in both
backends.

`[P3] String-literal escaping is incomplete — crates/codegen-c/src/lib.rs:186`
`c_string_literal` escapes only `"`, `\`, `\n`, `\t` and `\r`. A `str` value
containing U+0000 is emitted as a raw NUL byte, which terminates the C literal
while the companion length still counts the Rust byte length
(`body.rs:987-993`, `globals.rs:91-95`), so the generated C reads past the
literal's terminator; other C0 control bytes and non-ASCII bytes are passed
through raw and depend on the compiler's source character set. Trigraph
sequences are a further hazard if a build ever adds `-trigraphs`
(`?` → `\` would silently rewrite a string). Fix: escape every byte outside
`0x20..=0x7E` as `\xNN`/octal.

`[P3] Three `BackendInputs` fields are dead in this crate — crates/codegen-c/src/lib.rs:30`
`loop_gating`, `triple` and `all_types` (`lib.rs:30`, `:33`, `:34`) are never
read: the only field accesses are `cx`, `tables`, `struct_instances` and `defs`
(`runtime.rs:8-11`). The driver still computes two of them for the C path —
`analyses::mir_loops::gating(&mir.mir)` and the `all_types` sweep
(`crates/driver/src/pipeline.rs:1284-1295`) — and carries a comment saying "the
C backend ignores the fields it does not needs" (`pipeline.rs:1282-1283`).
`loop_gating` is the notable one because it is the input that drives the
LLVM backend's `!llvm.loop` metadata (P3-21). Fix: delete the unused fields, or
mark them explicitly as reserved and skip the computation when `want_c`.

`[P3] Field index falls back to 0 instead of failing — crates/codegen-c/src/body.rs:513`
Four sites compute a struct field offset as
`self.defs.get(field).index.unwrap_or(0)` (`body.rs:513` `StoreField`, `:2630`
`field_read`, `:2660` `move_field_lvalue`, `:2852` `path_addr_from`).
`DefTable::get` only panics on an out-of-range id
(`crates/resolve/src/table.rs:95-97`), so a non-field `DefId` reaching
`field_read` silently reads `.f0` instead of ICE-ing — the exact failure mode
phase-07 §3 postulates against and that P1-3 was meant to remove. Fix: map a
missing index to `note_unsupported`/`E0701`, or assert.

`[P4] Unreachable MIR blocks can emit unused C labels — crates/codegen-c/src/body.rs:201`
`emit_body` writes `bb{index}:` for every block in `body.blocks`, and terminators
use the same dense ids (`crates/mir/src/data.rs:12`, `mir/src/lower.rs:526-533`),
so labels and gotos always agree — but a block that no terminator targets is
still labelled, and clang's `-Wunused-label` (in `-Wall`) fires. The MIR
verifier validates branch targets but never reachability
(`crates/mir/src/verify.rs:104-120`), and the LLVM backend is immune because
unreferenced IR labels are legal (`crates/codegen-llvm/src/body.rs:126-131`).
Fix: emit a label only for blocks that appear as a terminator target, which
also removes dead code from the TU.

`[P4] No E9002, and one `unreachable!` instead of an ICE diagnostic — crates/codegen-c/src/body.rs:1538`
phase-07 §7 lists E0701 *and* E9002 ("C backend ICE"), but the crate only ever
emits E0701 (`runtime.rs:52-58`, `body.rs:2452-2456`) and has no E9002 path; the
single unreachable arm (`body.rs:1538`, "non-min/max float reduction") aborts
the compiler with a Rust panic rather than producing a diagnostic. Low impact
today because the arm is behind an exhaustive match, but the documented code is
missing from the implementation. Fix: either emit E9002 there or drop the code
from the phase table.

## 5. Spec conformance

**Met.** The mapping is total for the current MIR surface by construction
(no wildcard in `rvalue_expr`, `body.rs:2451-2459`; no wildcard in `emit_stmt`
or `emit_term`). Type mapping follows phase-07 §4.1: `bool`→`uint8_t`
(`types.rs:566`), `iN`/`uN`→`intN_t`/`uintN_t` (`types.rs:567-580`),
`f32`/`f64`→`float`/`double` (`types.rs:581-585`), `char`→`uint32_t`
(`types.rs:586`), `string`→`{ const char* ptr; int64_t len; }` (`items.rs:706`),
`Tuple`→anonymous struct with `f<i>` (`items.rs:549-561`), `Slice`→`{ T* ptr; int64_t len; }`
(`items.rs:601-605`), `Optional`→`{ uint8_t present; T value; }`
(`items.rs:577-584`), `Result`→`{ uint8_t is_ok; T ok; E err; }`
(`items.rs:585-593`), `Range`→`{ start; end }` (`items.rs:606-611`), fixed arrays
as a wrapping struct with `.f[N]` per Phase 54 §2.9 (`items.rs:539-548`).
`_Alignas` is emitted for `@align(N)` structs and locals (`types.rs:20-27`,
`body.rs:181-184`). §4.9 print-helper selection is implemented exactly as
frozen (`body.rs:2602-2606`) and §4.8's composite formatting matches the table
(`body.rs:652-690`, empty struct `{}`, empty tuple `()`, empty sequence `[]`).
Phase 37's move glue, tag-dispatching enum moves (G21), and the overlap-safe
`tn_move_range_*` direction choice are all present (`items.rs:1020-1197`).
Phase 30's C scalar fallback is present: `typedef struct { T f[N]; }`
(`items.rs:512-518`) with per-lane expansion for operators, swizzles, compares,
selects and reductions (`body.rs:1428-1567`).

**Divergences from the frozen document.**

* §4.5 lists `Switch` and §4.4 lists `SetDiscriminant`; MIR has neither
  (`crates/mir/src/data.rs:767-863` — four terminators, no `SetDiscriminant`).
  These rows are stale, not mis-implemented.
* §4.4's `Drop(p)` → `drop_glue_T(&p)` "no-op until Phase 16" is now real
  recursive drop glue (`body.rs:2713-2824`), which is forward progress rather
  than drift.
* `Stmt::Alloc` and `Stmt::ResolveStorage` are inert no-ops
  (`body.rs:597-598`), matching the LLVM backend
  (`crates/codegen-llvm/src/body.rs:549-550`); allocation is carried by rvalues
  instead (`ColumnAlloc`, `Pin`, `closure_ctor`).
* Phase 47's parallel markers `ParallelNode`, `ParallelPhase`, `Spawn`,
  `CancelCheck` are dropped silently (`body.rs:582-591`); the code records why
  (serial schedule, no v1 runtime work) and nothing observable is lost.
* §3's "warning-clean under `-std=c11 -Wall -Wextra`" is not met — finding 4.
* §7's E9002 is never emitted — finding 11.

`docs/plans/README.md` and the phase banner both list the §9 acceptance audit as
remaining, and `docs/IMPLEMENTATION_PLAN.md` §2.1's "Partial" paragraph for
phases 7/8 is consistent with the code that was read.

## 6. Test coverage

* **Zero in-crate tests.** There is no `#[cfg(test)]` anywhere under
  `crates/codegen-c/` (grep-verified), despite `docs/PROJECT_STRUCTURE.md`
  stating "Unit tests live beside the code". Even the pure helpers that invite
  unit tests — `c_string_literal` (`lib.rs:186`), `aggregate_zero_braces`
  (`globals.rs:211`), `substs_key` (`items.rs:846`), `range_missing_end`
  (`body.rs:94`) — have none.
* **All coverage is differential and end-to-end**, through
  `crates/driver/tests/codegen.rs`: `check_both`/`check_both_env`/
  `check_both_flags`/`check_both_tree` build and *execute* on both backends and
  assert equal stdout (`codegen.rs:214-264`), plus a corpus-wide sidecar sweep
  `run_pass_expected_sidecars` (`codegen.rs:11205-11293`). This is the single
  strongest safety net in the design and it is what makes the crate's role as
  the differential reference real.
* **Every one of those tests self-disables without clang**: the guard
  `if !clang_available() { eprintln!("skipping: clang not found on PATH");
  return; }` (`codegen.rs:4439-4442` and ~200 siblings, `:11206-11208`) turns a
  missing toolchain into a *passing* run with no evidence. For a backend whose
  entire contract is "byte-identical observable behavior", that is an
  ENG-5.1 evidence gap.
* **Coverage is uneven in exactly the places this review found gaps.**
  Composite formatting is well covered for *templates*
  (`codegen.rs:4488`, `:4514`, `:4540`, and `template_u64_preserves_unsigned_range`
  at `:4467` for the §4.9 width rules) but never for bare `print(<composite>)`;
  regions are covered only by `tests/regions/region_ok.tn` (a template string);
  no fixture allocates a class or a slice literal inside a region; no fixture
  uses a type nested >32 levels; no test asserts anything about the emitted C
  text itself — `--emit-c` (`pipeline.rs:1304-1306`) only prints to stdout and
  has no golden-file or snapshot test.

## 7. Risks and technical debt

* **Stringly-typed name protocol.** `c_type` and `emit_agg` must agree on
  `tn_opt_{tyid}`, `tn_slice_{tyid}`, `tn_s{def}_{index}`, `tn_enum_{def}_{index}`,
  etc. A mismatch surfaces as an unknown-type clang error, far from the cause.
  ENG-2.1 argues for one owner.
* **`body.rs` concentration.** 2902 lines, 51 % of the crate, with
  `rvalue_expr` at ~460 lines / ~60 arms. Any ABI or rvalue change lands here.
* **Session-local ids in emitted symbol names.** `tn_f{def.0}`
  (`body.rs:170`), `tn_opt_{tyid}`, `tn_slice_{tyid}`, `tn_typeinfo_{tyid}`
  (`items.rs:1281`) embed allocation indices. The text is deterministic for a
  fixed input, but an unrelated source edit shifts every id and invalidates the
  whole artifact; the crate acknowledges this (`items.rs:844-846`) and the
  incremental cache stores whole-TU source under per-body keys
  (`pipeline.rs:1320-1326`), so it degrades to a cache miss, not a
  miscompile — but the artifact is not reproducible across builds.
* **`tn_dealloc` is a no-op** (`items.rs:740`), so drop glue is structural only
  and class objects are reclaimed solely by the conservative GC.
* **The runtime text is duplicated** between `items.rs:700-780` and
  `crates/codegen-llvm/src/runtime.rs:24-76`; within ENG-2.5 today, but any new
  helper must be added twice.
* **Region/GC interaction** (finding 2) and the **trace depth cap** (finding 5)
  are both latent soundness/parity issues that no current fixture can see.

## 8. Recommendations (top 5, prioritized)

1. **Make `print` total for the frozen §4.9 surface** (finding 1). Route
   `Rvalue::Print` through `concat_format` + one `tn_print_str`, or emit
   `E0701`; then add `check_both` fixtures that print a struct, a tuple, a
   slice and a fixed array directly. This is the only finding where one
   backend silently produces *wrong program output*.
2. **Unify the allocation entry points** (finding 2) on `tn_alloc_desc`
   (`body.rs:404`, `types.rs:416`) and add a region differential fixture that
   allocates a class object and a slice literal inside `region { }`; record the
   descriptor-loss trade-off (`runtime-c/src/lib.rs:644-657`) as an explicit
   decision.
3. **Reconcile the layering rule with reality** (finding 3). Amend
   `PROJECT_STRUCTURE.md` rule 1 to name the `ast`/`hir` enums that `Mir`
   legitimately carries (`mir/src/data.rs:5-7`), and drop the three dead
   `BackendInputs` fields (`lib.rs:30`, `:33`, `:34`) together with the
   driver-side computation that feeds them (`pipeline.rs:1284-1295`).
4. **Make the §3/§9.3 C-dialect gate real** (finding 4): add `-Wall -Wextra`
   to `link::build_c` and either restructure the six statement expressions
   (`body.rs:2051`, `:2160`, `:2178`, `:2346`, `:2440`, `:2445`) or raise a
   spec change that the backend targets the GNU dialect.
5. **Close the two soundness gaps with one fixture each** (findings 5 and 6):
   emit a null trace (conservative fallback) when the depth cap trips in
   `emit_trace_value` (`types.rs:463`), and pass the class's real alignment in
   `tn_cnew_` (`types.rs:416`) in *both* backends.
