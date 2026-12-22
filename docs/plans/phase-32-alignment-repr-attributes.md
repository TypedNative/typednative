# Phase 32 — Alignment & Representation Attributes

> **Revision:** 15 · **Spec:** frozen
> **Implementation status:** Partial (rev15 retained test source-origin contract implemented/verified 2026-11-29; rev14 grouped/experimental attributes implemented; rev 13: `@test` may take `ProcessContext`/`TestEnv` parameters; rev 12: `@deprecated`, W3202 and E3210 are implemented; rev 11: `@test` and `expect_abort` are implemented; E3208, E3209 are checked by the driver) - detalhes e histórico: [`docs/status/phase-32.md`](../status/phase-32.md)

<!-- revision-notes -->
> **Revision:** 13 (frozen) - rev 13 (2026-11-24, spec change; **implemented**): §5.6 item 2 now lets an `@test` function declare parameters of the recognized test types `std.context.ProcessContext` and `std.testing.TestEnv` (each at most once, any order, read access). Any other type, an optional/array/generic form, a `write`/`move` parameter or a repeated type stays **E3208**. The generated dispatcher constructs the values and passes them in declaration order (Phase 44 §25, Phase 51 §2.15, Design OS-D16). A test with no parameters is unchanged. Tests: `crates/driver/tests/native_tests.rs::{test_parameters_receive_the_process_context_and_a_test_env, package_test_parameters_receive_the_context_and_test_env, an_unrecognized_or_repeated_test_parameter_is_e3208}`.
>
> **Revision:** 12 (frozen) - rev 12 (2026-11-23, spec change; **implemented**): §5.8 adds the attribute **`@deprecated`**, valid on a free function or method, a `struct`/`class`/`enum`/`distinct` type, an enum variant, a struct/class field, a `const` or a top-level `let` global, with an optional string message. Every recorded use warns **W3202** (with the message as a note); a malformed marker, a repeated marker or a local binding is **E3210**. The compiler emits the warning in `ty::check`; Phase 56 rev 64 publishes it with `DiagnosticTag.Deprecated`. Tests `tests/attributes/deprecated_use_warns.tn` and `deprecated_local_e3210.tn`.
>
> **Revision:** 11 (frozen) - rev 11 (2026-11-20, spec change; **specified, not implemented**): `@test` and `expect_abort` (§5.6, §5.7). `@test(name = "...")` is a compiler-known attribute on a free function: no
> parameters, no generics, `void`, a body; the display name defaults to `module::function`; E3208 for every misuse,
> including a duplicate display name. `expect_abort("message")` is a `core.testing` marker valid only as the first
> top-level statement of an `@test` body (the expectation `Abort`; without it the expectation is `Pass`); anywhere else it
> is the new **E3209**. The run model is Phase 44 §25; the assertion functions are Phase 50 §3.6. Nothing is
> implemented; the class moves **Done -> Partial**.
>
> **Revision:** 10 (frozen) - rev 10 (2026-11-20, spec change; **implemented**): §5.5 adds the attribute **`@global_allocator`**, valid on a top-level `let` only (a new error **E3207** on anything else); its meaning and the program-level rules are Phase 44 §24. It is a compiler-known name, so it never gets the W3201 near-miss warning. Implementation: `validate_global_attrs` (`ty::check::attrs`) and the Phase 44 §24 validation; `tests/no_gc/global_allocator_*` fixtures.
>
> **Revision:** 9 (frozen) - rev 9 (S24, 2026-11-15): an unknown attribute whose name is **one edit away** from a compiler-known one is the warning **W3201**, which names the candidate (`@repp` → "did you mean `@repr`?"). The attribute stays preserved and the program still compiles; the warning is default-on and the opt-in strict policy (`--deny-unknown-attrs`) supersedes it with **E3204** (never both). "One edit" is one insertion, deletion or substitution of a character; the known names are pairwise more than one edit apart, so the suggestion is unambiguous, and a name further away stays silent (measured: of the 30 attribute names used by the whole `.tn` corpus, none unknown is within one edit, so the warning has no corpus cost). Tests `tests/attributes/attribute_typo_warns.tn` (`//~ WARN W3201`) and `attribute_far_no_warn.tn`; CHANGELOG 2026-11-15.
>
<details><summary>Notas de revisão (histórico; podem conter regras normativas — texto original preservado, ver também o status file §8)</summary>

> **Revision:** 8 (frozen) - rev 8 records that the §3/§4 names are conceptual (A32-11). The authoritative layout is `ty::layout::size_align` (with `enum_field_size_align` for enum payloads), reached through `size_of<T>()`/`align_of<T>()`; there is no function called `layout_of`, and the attribute types of §3 are realized by the parser's attribute nodes rather than a `Layout`/`Attribute` record of those names. Measured on both backends: `size_of<vec3<f32>>()` is 16 with alignment 16, `size_of<mat3<f32>>()` is 48 with alignment 16. CHANGELOG 2026-11-06.
>
> **Revision:** 7 (frozen) - rev 7 rejects the two contradictory layout
> combinations instead of applying an undocumented winner (frozen decision 7).
> `@repr(packed)` + `@align(N)` is **E3202**: a packed struct's alignment is 1
> in LLVM, so a minimum alignment cannot be honored by the current
> representation (the C backend accepted the pair and the two backends then
> disagreed on array stride and nested offsets - A32-08).
> `@repr(row_major)` + `@repr(column_major)` is **E3202** too. `@repr(C)` +
> `@repr(packed)` is specified instead of rejected: the fields keep the C ABI
> types and `packed` removes the padding (the GCC/Clang `@repr(packed)`
> meaning). A32-08. Recorded in `docs/plans/CHANGELOG.md`.
> **Revision:** 6 (frozen) - rev 6 closes the alignment half of **E3202**:
> the 4096 cap (rev 3, **E3205**) *is* the supported-target boundary - both v1
> targets (x86-64) accept any power of two up to 4096 - and a request below the
> type's mandatory minimum is raised to it (A32-06), never weakened. No
> alignment request is therefore unsatisfiable, E3202 keeps only its `@repr`
> meaning, and §8.1 tests E3205 instead of an "E3202 (impossible/unsupported)"
> case. A32-09. Recorded in `docs/plans/CHANGELOG.md`.
> **Revision:** 5 (frozen) - rev 5 extends the rev-4 placement rule to a local
> **`static let`**: it is program storage with lexical scope (Phase 45), i.e. a
> global with lexical scope, so `@align(N)` on it is **E3206** like a global; a
> bare local keeps its stack-slot alignment. D6/A32-03. Recorded in
> `docs/plans/CHANGELOG.md`.
> **Revision:** 4 (frozen) - rev 4 rejects `@align(N)` on a **field**, a
> **class** declaration, or a **global** with the new **E3206** ("`@align` is
> not supported on this item"); those placements were accepted and silently
> discarded. Struct/function/local placement is unchanged. D6/A32-03. Recorded
> in `docs/plans/CHANGELOG.md`.
> **Revision:** 3 (frozen) — rev 3 bounds `@align(N)`: `N` a power of two and
> **at most 4096**; a larger `N` is the new **E3205** (the `as u32` truncation
> that turned `@align(2^32)` into alignment 0 is gone). D2/RC-11. Recorded in
> `docs/plans/CHANGELOG.md`.
> **Revision:** 2 (frozen) — reframed as a **generic structured-attribute
> foundation** (design `docs/design/generic-type-infrastructure-ecs.md` §3–§5);
> the generic AST/parser/semantics change is scheduled separately.

</details>
> **Dependencies:** Phase 30 (vectors/matrices), Phase 3, Phase 4, Phase 6,
> Phase 16 (owned heap), Phase 18 (GC), Phase 21 (regions)
> **Inputs:** AST, type tables, layout computations, both backends, runtime
> allocators
> **Outputs:** generic structured attribute AST + parsing; compiler-known
> `@align`/`@repr`/`@fast_math` semantics; attribute preservation for
> library-defined attributes; validated alignment; alignment honored by
> stack/owned/region/GC/static storage; the authoritative `layout_of(T)` API.
> **Estimate:** 6–9 weeks

---

## 1. Objective

Give the programmer explicit control over **alignment** and **representation**,
which native math and FFI code require, while keeping compiler-chosen alignment
as the default. Alignment is a *minimum* storage/ABI guarantee that every storage
strategy must honor, and it never changes mathematical type identity (design
§25–§26). This phase also introduces the general attribute grammar so later
attributes (e.g. `@fast_math`) have a home.

---

## 2. Scope

**In scope**
<a id="P32.2.1"></a>

- Lexer: an `@` (`At`) punctuation token. *(Delivered by Phase 30.5.)*
- **Generic structured attributes (rev 2).** A path-based `Attribute` with
  positional and named arguments and structured `ConstValue`s; the parser
  preserves **all** valid attributes; compiler-known attributes are validated
  and library-defined attributes are retained for later consumers (Phase 36).
<a id="P32.2.4"></a>

- AST: an attributes list on items (struct/class/function), fields, parameters,
  and `let` bindings.
<a id="P32.2.3"></a>

- Parser: `@name` and `@name(args...)` attribute grammar, including named
  arguments (`@component(storage = sparse, replicate = true)`).
<a id="P32.2.5"></a>
<a id="P32.2.8"></a>
<a id="P32.2.9"></a>
<a id="P32.2.10"></a>
<a id="P32.2.27"></a>
<a id="P32.2.28"></a>

- `@align(N)` on types/items/locals; `N` a positive power-of-two compile-time
  integer (configurable non-power-of-two policy frozen in §11). Only a **struct**
  declaration, a function item, and a local binding honor it; on a **field**, a
  **class** declaration, or a **global** it is **E3206** (rev 4) — those
  placements are not supported yet, and are rejected rather than silently
  discarded.
<a id="P32.2.12"></a>
<a id="P32.2.13"></a>

- `@repr(C)`, `@repr(packed)`, `@repr(column_major)`, `@repr(row_major)`
  (matrix default is column-major). `@repr(C)` + `@repr(packed)` keeps the C
  ABI field types and removes the padding (the GCC/Clang `packed` meaning);
  `@repr(packed)` + `@align(N)` and `@repr(row_major)` +
  `@repr(column_major)` are contradictory and **E3202** (rev 7).
<a id="P32.2.6"></a>
<a id="P32.2.7"></a>

- Alignment validation: positive and a power of two (**E3201**), **at most
  4096** (one page; a larger `N` is **E3205**). The cap is the supported-target
  boundary (rev 6): both v1 targets accept any power of two up to 4096, and a
  request below a type's mandatory minimum is raised to that minimum (P32.2.7),
  never weakened. **E3202 is therefore never the result of validating the
  alignment value** (rev 6); it keeps its `@repr` meaning and also covers
  contradictory layout combinations (rev 7).
<a id="P32.2.11"></a>

- Honor explicit alignment in **every** storage strategy: stack, owned heap,
  region heap, traced/GC heap, and static storage.
- Runtime allocator signatures carry alignment: `alloc(size, align)`,
  `tn_gc_alloc(size, align)`, region `alloc(size, align)`.
<a id="P32.2.21"></a>

- Layout computations (`size_align`, `aggregate_size_align`, struct/class layout)
  account for explicit alignment and `@repr` layout.
<a id="P32.2.20"></a>

- **One authoritative `layout_of(T)`.** `ty::check_size_align` is the single
  layout API consumed by codegen, the GC, allocators, and the type-metadata
  phases (design §5).
<a id="P32.2.22"></a>

- FFI-shaped `@repr(C)` layout for vectors/matrices; `E3203` when SIMD has no
  stable requested ABI.

**Out of scope**
- `@fast_math` semantics (Phase 33) — only the grammar home is created here.
- Library-defined attribute *semantics* (Phase 36) — Phase 32 only preserves and
  exposes them structurally.
- GPU/std140-style layout attributes (future work).
- `assume_aligned` / unsafe escape hatches (not required; design §33).
- Auto-vectorization (Phase 34).

---

## 3. Data model

<a id="P32.2.2"></a>

```text
Attribute = { path: Symbol, args: List<AttributeArg>, span: Span }
AttributeArg = sum {
    Positional(ConstValue),
    Named { name: Symbol, value: ConstValue },
}
ConstValue = sum {
    Bool(bool), Int(i64), Float(f64), Str(string), Symbol(Symbol), Type(TypeRef),
    // extensible: Tuple(List<ConstValue>), Array(List<ConstValue>)
}

StructDecl / ClassDecl / FnDecl / FieldDecl / Param / StmtKind::Let
    gain  attributes: List<Attribute>

// All attributes are preserved; compiler-known ones are additionally validated.
AttributeTable = Map<NodeId, List<Attribute>>

AlignRequest { target_ty_or_item: NodeId, bytes: u64, span: Span }
LayoutRequirement { repr: Repr, align: Option<u64> }

AllocRequest { kind: Storage, size: u64, align: u64 }
```

Distinguish **compiler-known** attributes (validated here): `@align`, `@repr`,
`@fast_math`, and (Phases 36) `@address_sensitive`, `@non_movable`,
`@type_guid`, `@reflect`; from **library-defined** attributes (preserved, not
interpreted): e.g. `@component`, `@serialize`, `@networked`, `@editor`, `@gpu`.

---

## 4. Interfaces

```text
parse_attributes() -> List<Attribute>              // positional + named args
attribute_args(attr) -> List<AttributeArg>         // structured, never raw strings
lookup_attr(attrs, path) -> Option<Attribute>      // by name
validate_attr(attr) -> () | error(E3201/E3202/E3205) // compiler-known only
deny_unknown_attrs            // opt-in diagnostic policy for E3204
validate_align(request: AlignRequest, target_arch) -> u64
    // error(E3201/E3205); the cap is the target boundary, E3202 is not an
    // alignment result (rev 6)
effective_align(ty, declared_align) -> u64
    // max(required_align(ty), declared_align)
alloc(size, align) -> Handle            // every allocator
layout_of(ty) -> Layout { size, align, fields, abi }   // authoritative
```

**Postconditions**
- Every parsed attribute is preserved structurally (no raw-string exposure), so
  libraries can read them.
<a id="P32.2.23"></a>

- Unknown attributes are **preserved by default**; E3204 is emitted only when
  the module/CLI opts into strict checking (`--deny-unknown-attrs`).
- `address(object) % effective_align == 0` for every normally created object.
- `effective_align >= requested_align` (never weakened).
<a id="P32.2.18"></a>

- A storage strategy that cannot satisfy a request fails explicitly (E3202), it
  does not silently weaken it. For alignment no such request exists on the v1
  targets (rev 6): `N > 4096` is E3205 and `N` below the type's minimum is
  raised to it (P32.2.7).
<a id="P32.2.26"></a>

- Attributes never change `TyKind` identity.

---

## 5. Algorithm

### 5.1 Lexing/parsing
1. Add `Punct::At`; lex a single `@`.
2. `parse_attributes()` reads zero or more `@name` / `@name(arg, ...)` before an
   item, field, parameter, or `let`.
3. Each argument is `value` (positional) or `name = value` (named), where
   `value` is parsed as a `ConstValue`: `bool`, integer, float, string, symbol
   (`ident`), or type. (Tuples/arrays are reserved for a later revision.)
4. Validation is two-tier:
   - **Compiler-known** attributes (`@align`, `@repr`, `@fast_math`, and the
     Phase 36 set) are validated structurally and semantically.
   - **Unknown / library-defined** attributes are **preserved** in the AST and
     attribute table. E3204 is emitted only under the opt-in strict policy
     (`--deny-unknown-attrs`).

### 5.2 Validation
- Compiler-known attributes are validated; **unknown attributes are preserved**
  (not rejected) unless `--deny-unknown-attrs` is set (then E3204, rev 9).
  An unknown name **one edit away** from a compiler-known one is the default-on
  warning **W3201**, which names the candidate (`@repp` -> "did you mean
  `@repr`?"); the strict policy reports E3204 in its place, never both
  (rev 9, S24).
- `@align(N)`: `N > 0` and a power of two (**E3201**), and **at most 4096**
  (rev 3; a larger `N` is **E3205**). The cap is the supported-target boundary
  (rev 6), so a within-cap request is always satisfiable. A request below
  `required_align(ty)` is not an error: the effective alignment is
  `max(required_align(ty), N)` (P32.2.7). **E3202 is never about the alignment
  value itself** (rev 6: the cap is E3205 and a weaker request is clamped); it
  also covers contradictory layout combinations (rev 7). Suggestions follow
  design §24, §58.
<a id="P32.2.14"></a>

- **Placement (rev 5).** `@align(N)` is honored only on a struct declaration, a
  function item, and a **bare** local binding. On a field, a class declaration, a
  global, or a local **`static let`** (program storage with lexical scope,
  Phase 45 — a global with lexical scope) it is **E3206** ("`@align` is not
  supported on this item") - the attribute is rejected, not silently discarded.
  `@repr`/`@fast_math` and the unknown-attribute policy are unaffected.
- `@repr(packed)` + `@align(N)`: **E3202** (rev 7). A packed struct's
  alignment is 1 (LLVM LangRef: "the alignment of the struct is one byte"), so
  the minimum cannot be honored without a different representation; the pair is
  rejected, not applied with an undocumented winner (frozen decision 7).
  `@repr(C)` + `@repr(packed)` is the C field set without padding: the field
  types are unchanged and only the inter-field padding is removed.
<a id="P32.2.15"></a>

- `@repr(row_major)`/`@repr(column_major)` affect matrix storage only; they do
  not change the mathematical type. Writing both is contradictory (**E3202**,
  rev 7).

### 5.3 Layout and allocation
<a id="P32.5.1"></a>

1. `size_align`/`aggregate_size_align` return `effective_align`; struct/class
   layout uses it for offsets; `@repr(C)` forces natural C layout.
2. Thread alignment through codegen:
   - LLVM: `alloca` with explicit alignment; `@align` attributes on globals;
     struct types with the required alignment.
   - C: `_Alignas(N)` on struct fields/objects (or a documented fallback).
3. Thread alignment through the runtime allocators; return an address aligned to
   at least `align`. Region and GC allocators honor alignment; if impossible,
   abort with a clear internal error (never silently weaken).

### 5.4 FFI/ABI
- `@repr(C)` structs use the target C layout; SIMD fields must have a documented
  target ABI or be rejected (E3203) in portable-C mode (design §49).

---

### 5.5 `@global_allocator` (rev 10)

<a id="P32.5.5"></a>
`@global_allocator` marks the program's **global allocator** (Phase 44 §24, Phase 50 §5.11). It takes no arguments and is valid on a **top-level `let`** (program storage, Phase 45) only; on a function, a type, a field, a local, a `static let` or a `const` it is **E3207**, and a repeated attribute on one item is E3207 too. The attribute only marks the item: whether the declaration is acceptable (one per program, in the root package, the type, the initializer) is Phase 44 §24.

### 5.6 `@test` (rev 11, rev 13)

<a id="P32.5.6"></a>
**Status: implemented for the file `tn test` names (2026-11-20).** `crates/driver/src/native_tests.rs` lexes and parses the file, validates every `@test` (E3208, items 1-5) and every `expect_abort` (E3209), blanks the `@test` functions out of a normal `tn check`/`build`/`run` (items 6, bodies are never checked or emitted there) and keeps them in test mode. `test` is in the known-attribute list (W3201 for a one-edit typo on a type). Recorded limits: the unit is the **file** (a package's other modules are not scanned), and the checks are made by the driver, not by `ty`, so `tn test`/`check`/`build` on a **file** report them while the in-process corpus runner does not. Tests: `crates/driver/tests/native_tests.rs`.

`@test` marks a **native test**: a function the `tn test` runner of Phase 44 §25 discovers and runs. It is a
compiler-known attribute and is in the known-attribute list, so a one-edit typo (`@tset`) is **W3201** naming
`@test`, while a misuse of `@test` itself is **E3208** (never W3201 or E3204).

1. **Where.** A free function declared at module scope. On anything else (a type, a field, a local, a `let`, a method of
   a `class`, `struct`, `extension`, `implements` or `interface`, a closure) it is E3208, and a second `@test` on one
   function is E3208.
2. **Shape.** The function has no generic parameters and no `where` clause, returns `void` and has a
   body. It may declare parameters only of the recognized test types `std.context.ProcessContext` and
   `std.testing.TestEnv`, each at most once and in any order, with read access (unmarked or `read`);
   any other type, an optional, array or generic form, a `write` or `move` parameter, or a repeated
   type is **E3208**. The values are constructed by the generated dispatcher and passed in
   declaration order (Phase 44 §25, Phase 51 §2.15). A `meta`, `build`, `extern`, `export` or `async`
   function and `main` are E3208. `trusted`, `requires` and
   `ensures` may accompany `@test`; any other function attribute (for example `@fast_math`) is E3208. A test is
   private to its module and is not part of the package's public surface.
3. **Argument.** One optional named argument, `name = "<string literal>"`: a literal without interpolation or const
   expression, spaces, punctuation and Unicode allowed, opaque to the compiler. Any other argument, a non-literal
   value or an empty string is E3208. Without `name` the display name is the qualified name `module::function`.
4. **Uniqueness.** Two tests of one package with the same display name (explicit or default; an explicit name that
   equals another test's default name collides too) are E3208 at the second declaration. The check runs where the test
   list is built (test mode, Phase 44 §25), because it needs every module of the package.
5. **Item blocks.** A `@test` inside an item-level `when` or `for type` block, a structural loop or an item set is
   E3208: tests are not generated by structural expansion in v1.
6. **When it is checked.** The declaration rules (items 1-3 and 5) are checked on every compilation, because they are
   properties of the declaration. The **body** of a `@test` function is checked, lowered and emitted only in test mode;
   `tn build` and `tn check` skip it, so a broken test body does not block a build and `tn test --no-run` is the
   check-and-build path for tests. Outside test mode the attribute changes nothing about the function.

<a id="P32.5.6b"></a>

Rev15 preserves original test function source lines in retained test-mode artifacts, including tests
receiving ProcessContext/TestEnv. Generated imports/dispatch helpers must not move the original body
or misrepresent an imported helper's source. The compiler-authored retained manifest preserves the
canonical scan indices and pass/abort expectations (Phase44 P44.25.8). No declaration, access or
expect_abort matching rule changes; source locations are verified with an actual debugger.

### 5.7 `expect_abort` (rev 11)

<a id="P32.5.7"></a>
**Status: implemented (2026-11-20)** as a no-op library function `core.testing.expect_abort(message)` that the driver recognizes **by name** (not by owning module path) in the first statement of an `@test` body; any other use is E3209.

`expect_abort("message")` is a compiler-known **marker** of the library module `core.testing` (Phase 50 §3.6), imported
explicitly. It is not a run-time call: it records the expectation `Abort { message }` in the test manifest and has no
run-time effect.

1. It is valid only as the **first statement** of the body of an `@test` function, at the top level of that body. In an
   `if`, a loop, a nested block, a closure, a helper function, a `meta` body or a global initializer, after another
   statement, repeated, or outside an `@test` function, it is **E3209**. The argument is a non-empty string literal;
   any other argument is E3209.
2. Without the marker the expectation is `Pass`. The outcomes are `Pass | Abort`. There is no `Fail` outcome: a generic
   expected failure would let a segmentation fault, an out-of-memory abort or an accidental `assert(false)` pass. A
   later outcome is added deliberately, with its own observable rule.
3. Matching the message and the abort status is the runner's rule (Phase 44 §25 item 3).
4. A misplaced marker in a normal function is E3209 in `tn check`; inside an `@test` body it is reported in test mode
   with the body.

Tests (written with the implementation): one compile-fail fixture per E3208 case (method, `extern`, `export`, `async`,
`meta`, generic, unrecognized/repeated/`write` parameter, non-`void`, wrong `name` argument, empty name, duplicate
display name, item block) and per E3209 case (outside a test, not first, repeated, in a helper, non-literal message); a
`ProcessContext`/`TestEnv` parameter is accepted and receives a value (single-file and package); a one-edit typo is W3201
naming `@test`; `assert` in a normal helper is accepted (the control).

### 5.8 `@deprecated` (rev 12)

<a id="P32.5.8"></a>
**Status: implemented (2026-11-23).** `collect_deprecations`/`emit_deprecation_warnings` in
`crates/ty/src/check/deprecation.rs` record the marker on the resolved `DefId` and emit **W3202** at
every recorded use; `validate_let_attrs` rejects a local binding with **E3210**, and the marker shape
is validated when the declaration is recorded. Fixtures `tests/attributes/deprecated_use_warns.tn`
and `deprecated_local_e3210.tn`.

`@deprecated` marks a declaration as discouraged: the program still compiles and runs, and the
attribute changes no identity, layout, codegen or usability.

1. **Arguments.** No arguments, or one positional string message. A named argument, a non-string
   value, more than one argument, or a second `@deprecated` on one declaration is **E3210**. An
   empty string is allowed and adds no note.
2. **Placement.** A free function or method (a `struct`-body method, a class method, an `extension`
   method, an `implements` method or an interface method), a `struct`/`class`/`enum`/`distinct`
   type, an enum variant, a struct/class field, a `const`, or a top-level `let` global. A local
   binding, including a local `static let`, is **E3210**. The `interface` declaration form and the
   `type` alias, overload-group and extension-block forms have no attribute list in v1, so they
   cannot carry the marker.
3. **Uses.** A recorded use of a marked declaration - a value, type, field, method, variant,
   constant, global or overload-group-call use, including a field the checker records and an
   alias-bound use - emits **W3202** at the use. The declaration's own name is not a use. The
   optional message becomes a note; several records of one span collapse to one warning, and the
   warnings are emitted in source order. A use inside the marked declaration's own body warns like
   any other use.
4. **No effect on checking.** The marker neither makes the declaration private nor changes
   overload resolution, conformance, generic bounds or dialect checks. It is a diagnostic-only
   record; `--deny-unknown-attrs` never reports it because it is compiler-known.

### 5.9 Explicit experimental selection and grouped attributes (rev14)

Phase32rev14 defines `@group_attr` expansion and `@experimental_opt` validation.
The feature names are `dynamic_loop` (Phase34) and `owner_return_slots` (Phase15).
Only selected function definitions and their generic instances request a feature.
Owner slots apply to call-result destinations WITHIN an annotated caller; marking
a factory never opts in its unmarked callers. Environment override1 selects all,
0 selects none, otherwise annotations select definitions. Unsupported backend,
target/debug/shared profiles remain inactive. All existing bounded proof, scalar
fallback, GC/root/Drop/ABI requirements are unchanged. Cache keys distinguish
revision and disabled/selective/global modes. No annotation forces eligibility.

`@group_attr(@align(16), @repr(C))` expands in lexical order before semantic
validation. Nonempty nested groups are supported within the existing parser
nesting limit. E3212 rejects empty groups or members without an `@` attribute.
The compiler/formatter/reflection observe the expanded attributes; `group_attr`
itself is not retained. Existing duplicates/conflicts are handled as separate
attributes. Enclosing source spans remain removable as a whole by native tests.
`@experimental_opt` requires one or more distinct positional symbol arguments
from the two names above, and a function/method declaration. E3211 rejects all
other positions, argument types/names, empty lists and repeated options, including
repeats across multiple annotations. Selection does not alter API stability,
layout or public ABI. `@test` composition retains its existing allowed-attribute
restrictions. Unknown library attributes inside a group keep the same strict
checking policy as direct attributes.

Grouped file identity: a standalone `@group_attr(@abi("family", major = 1));`
may expand to exactly one file-level `@abi`; it keeps the existing single
identity rules. Other standalone groups are E3212. Malformed group diagnostics
and fatal nesting errors are preserved before native-test source removal.

## 6. Invariants

<a id="P32.2.19"></a>

1. Explicit alignment is a minimum; effective alignment is never weaker.
<a id="P32.2.16"></a>
<a id="P32.2.17"></a>

2. Every storage strategy honors explicit alignment.
3. Alignment/repr do not change mathematical type identity or value semantics.
4. `@repr(packed)` and `@align(N)` interactions are documented or rejected.
5. SIMD in `@repr(C)` either uses a documented ABI or is rejected.
6. Layout is deterministic for identical inputs.

---

## 7. Diagnostics

<a id="P32.2.25"></a>

| Code | Meaning |
|---|---|
| E3201 | invalid alignment (non-positive / non-power-of-two) |
| E3205 | alignment exceeds the 4096-byte maximum (rev 3) |
| E3207 | `@global_allocator` on anything but a top-level `let`, or repeated on one item (rev 10) |
| E3208 | `@test` misuse: wrong item, shape, parameter (not `std.context.ProcessContext`/`std.testing.TestEnv`, repeated, or not read), argument, duplicate display name, or in an item block (rev 11/rev 13, §5.6) |
| E3209 | `expect_abort` outside the first top-level statement of an `@test` body, repeated, or with a non-literal or empty message (rev 11, §5.7) |
| E3210 | `@deprecated` on a local binding, repeated on one declaration, or with a non-string or multiple argument (rev 12, §5.8) |
| E3211 | invalid experimental option/arguments/duplicates or unsupported placement (§5.9) |
| E3212 | empty/malformed attribute group or invalid standalone group (§5.9) |
| E3206 | `@align` on an item that does not support it (field / class / global / local `static`; rev 5) |
| E3202 | unknown/unsupported `@repr` spelling, or a contradictory layout combination (`packed` + `@align`, `row_major` + `column_major`; rev 7). **Not** an alignment result (rev 6: the 4096 cap is E3205 and a weaker request is clamped) |
| E3203 | SIMD representation has no stable requested ABI |
| E0002 | malformed attribute syntax (parser, existing code) |
| E3204 | unknown attribute — **opt-in only** (`--deny-unknown-attrs`); preserved by default |
| W3201 | unknown attribute **one edit** away from a compiler-known name; names the candidate, default-on, preserved (rev 9; superseded by E3204 under `--deny-unknown-attrs`) |
| W3202 | use of a `@deprecated` declaration; default-on and non-fatal, with the marker's message as a note when present (rev 12, §5.8) |
| E9xxx | internal allocator could not honor a guaranteed alignment (ICE) |

Example wording follows design §58 (show requested, required, suggestions).

---

## 8. Test plan

<a id="P32.8.1"></a>

| Category | Cases |
|---|---|
| run-pass | `@align` on struct/local/function; address divisibility checks via helpers; `@repr(C)` layout; `@repr(C)` + `@repr(packed)` layout and element stride (`tests/vectors/align_function.tn`, `packed_c_layout.tn`; the entry alignment is asserted from both backends by `function_item_carries_explicit_alignment`) |
| compile-fail | E3201 (`@align(24)`), E3205 (`@align(8192)`, `@align(2^32)`), E3202 (`packed`+`@align`, `row_major`+`column_major`; rev 7), E3203 (SIMD in `@repr(C)`), E3206 (`@align` on a field/class/global/local `static`, rev 5), E3210 (`@deprecated` on a local, malformed or repeated; rev 12) |
| codegen-check | stack/heap/region/GC/static allocations are aligned (differential) |
| unit | `effective_align`, `layout_of`, packed+align interaction |
| warning | W3201 for a one-edit typo (`@repp` -> `@repr`), silent for a name further away, and superseded by E3204 under `--deny-unknown-attrs` (`tests/attributes/attribute_typo_warns.tn`, `attribute_far_no_warn.tn`; rev 9); W3202 at every use of a `@deprecated` function/type/field/method/constant/global/variant, none at the declaration (`tests/attributes/deprecated_use_warns.tn`; rev 12) |

---

## 9. Acceptance (DoD)

1. `@align(N)` and `@repr(...)` parse and validate.
<a id="P32.9.2"></a>

2. All five storage strategies honor explicit alignment (verified by tests).
3. Alignment is a minimum; nothing silently weakens a guarantee.
4. Layout/ABI for `@repr(C)` matches the target C ABI for non-SIMD fields.
5. `fmt`/`clippy` clean; differential suite green.

---

## 10. Risks & mitigations

| Risk | Mitigation |
|---|---|
| Allocator churn across five storage paths | Change the signatures centrally; add alignment tests per strategy. |
| C `_Alignas` portability | Use C11 `_Alignas` (clang supports it); document fallback. |
| packed + align ambiguity | Freeze explicit semantics or reject; test. |
| Attribute grammar scope creep | Only `align`/`repr` are functional here; others are parsed placeholders. |

---

## 11. Frozen decisions

1. Alignment is compiler-selected by default (design §61.19).
2. `@align(N)` requests a minimum; effective alignment may be larger (design
   §61.21).
3. Every storage strategy must honor explicit alignment (design §61.22).
4. Alignment annotations do not change mathematical type identity (design
   §61.23).
5. ABI/layout concerns remain separate from vector/matrix semantics (design
   §61.24).
6. Matrices are column-major by default; `@repr` selects a documented
   alternative.
7. `@repr(packed)` + `@align(N)` is either fully specified or rejected — not
   left undefined. **Resolved (rev 7): rejected with E3202.** `@repr(C)` +
   `@repr(packed)` is specified (C ABI field types, no padding).
8. SIMD under `@repr(C)` requires a documented target ABI or is rejected.
9. Attributes are represented **generically and structurally** (path + positional
   / named args + `ConstValue`), never as raw strings (design §3–§4, §66.9).
10. Compiler-known and library-defined attributes share the same AST
    representation (design §66.10).
11. Library-defined attributes are **preserved by default**; rejecting unknown
    attributes requires an explicit opt-in policy (design §3).
12. `layout_of(T)` (via `ty::check_size_align`) is the single authoritative
    layout API across codegen, runtime, and type metadata (design §5, §66.11).

---

## 12. Open decisions

- `@test(ignore = "reason")`, a skipped-test report line and `--include-ignored` (rev 11): deferred until a slow, flaky or platform-specific test needs them; the spelling, report line and summary count are specified then.
- Exact placement syntax (`@align(N) struct`, `let @align(N) x`, or both).
- ~~Maximum explicit alignment supported by the language/runtime~~ — **resolved:** 4096 bytes (rev 3, E3205 above), which is also the supported-target boundary (rev 6).
- Whether non-power-of-two alignment is ever allowed.
- Whether classes may carry `@align(N)` directly (design §62) — **resolved (rev
  4): rejected with E3206** until real class alignment support lands.
- ~~Final packed-layout interaction rules~~ — **resolved (rev 7):** `packed` + `@align` is E3202, `packed` + `C` is the C field set without padding, `row_major` + `column_major` is E3202.
- Whether `ConstValue` grows to tuples/arrays in this phase or a later one.
- The exact set of compiler-known attributes vs. attributes deferred to
  Phase 36 (`@address_sensitive`, `@non_movable`, `@type_guid`, `@reflect`).
