# Crate review — `ffi-c`

## 1. Scope and metrics

Line counts are physical non-empty lines (read in full; `cargo test`/`clippy` not run, per review constraints).

| File | Lines | Role |
|---|---:|---|
| `crates/ffi-c/src/lib.rs` | 174 | Crate root; `TranslateOptions`, `resolve_target`, `Translation`, `translate_source`/`translate_header`, `finish` (diagnostic merge + source gating) |
| `crates/ffi-c/src/lexer.rs` | 172 | Bounded C tokenizer (`Tok`, `tokenize`), comment/string handling, 3 unit tests |
| `crates/ffi-c/src/parser.rs` | 1477 | Bounded C declaration parser: directive handling, `DNode` declarator algebra, `ForeignUnit` construction, `strip_comments` |
| `crates/ffi-c/src/analyze.rs` | 433 | Selection/reachability (P49-11a), strict E4916–E4922 reporting, synthetic `Surface` + `ty::abi::direct_compatible` bridge |
| `crates/ffi-c/src/ir.rs` | 397 | `ForeignDecl IR`, `TargetProfile`, `CInt`/`Scalar`/Table 3.8 widths, 2 unit tests |
| `crates/ffi-c/src/emit.rs` | 181 | TypedNative `extern(C)` source rendering, identifier sanitization, reserved-word table |
| `crates/ffi-c/src/diagnostics.rs` | 52 | E4909/E4915/E4916–E4922 code constants + `TranslationDiagnostic` |
| `crates/ffi-c/tests/translation.rs` | 442 | 26 integration tests (accepted surface, every strict code, reachability, target widths, CRLF fixture) |
| **src total** | **2886** | |
| **src + tests** | **3328** | Matches the stated ~3.3k. |

**PROJECT_STRUCTURE.md accuracy:** the crate does **not** appear in the "Build / packaging / tooling" table (`docs/PROJECT_STRUCTURE.md:61-69`) nor anywhere else in that file. The table lists `pkg`, `build`, `link`, `test-support`, `driver` only. `ffi-c` and `ffi-gen` are consumed by `build::cimport` (Phase 49C) and `driver::translate_c`, so the "Build / packaging / tooling (extracted from `driver`)" section is missing two crates that belong to it. `docs/plans/phase-49-ffi-native-abi.md:816` correctly records `crates/ffi-c` as the 49B (I2) deliverable, so the phase spec is right and PROJECT_STRUCTURE.md is stale. Also, the `link` table row's cache description is accurate as far as it goes (see `link.md` §1).

## 2. Responsibility and API surface

**Owns:** the entire Phase 49B surface (`docs/plans/phase-49-ffi-native-abi.md` §6): C header → bounded C frontend → `ForeignDecl IR` → Phase 49A validator (`ty::abi`) → TypedNative `extern(C)` source. It owns every 49B diagnostic decision and the strict/Transactional rule that a failed translation emits **no** source (`lib.rs:162-180`).

**Consumers:**
- `crates/build/src/cimport.rs:27,464` — the restricted pre-discovery `import c` stage (49C), with `export_declarations = true`.
- `crates/driver/src/translate_c.rs:21,211` — the standalone `tn translate-c` CLI (49B §6.1).
- `crates/ffi-c/tests/translation.rs` and `crates/driver/tests/{translate_c.rs,c_import.rs}`.

**Key public surface:** `TranslateOptions` (`lib.rs:54-88`), `resolve_target` (`lib.rs:92`), `Translation { source, unit, analyzed, diagnostics, observed_includes }` (`lib.rs:107-134`), `translate_source`/`translate_header` (`lib.rs:137-146`); `parse_source`/`parse_translation_unit`/`ParseOptions`/`ParseOutput` (`parser.rs:24-81`); `analyze`/`Analyzed` (`analyze.rs:43`); the `ForeignUnit`/`ForeignType`/`ForeignRecord`/`ForeignEnum`/`ForeignFunction`/`ForeignGlobal`/`ForeignConstant` IR (`ir.rs:167-374`); `CInt::alias`/`CInt::resolve` and `Scalar::tn` (`ir.rs:115-162`); `emit::emit`/`render_type` (`emit.rs:17,83`); `TranslationDiagnostic` + the E-code constants (`diagnostics.rs:8-45`).

Layering is clean: the crate sits at the same layer as `ffi-gen`, depends only on `ty`, `span`, `resolve` (for `DefId` in the validator bridge) and `std`. No `driver`, no `build`. No dependency cycles introduced.

## 3. Architecture and design assessment

**Bounded C parser.** The supported subset (`parser.rs`, module doc and `lib.rs:1-31`): integer/float/char scalars, `<stdint.h>`/`<stddef.h>` typedefs by built-in table (`parser.rs:1440-1466`), pointers, complete and incomplete structs, `typedef`, fieldless enums, bodyless function declarations, fixed arrays, and object-like macros reducible to one literal. Structurally sound pieces:

- The declarator algebra (`DNode` + `apply_node`, `parser.rs:1083-1124,1402-1421`) correctly implements suffix-before-pointer binding, so `T *f(args)` is a function returning `T*` and `T (*f)(args)` is a pointer to function. The array-parameter decay (`parser.rs:1179-1182`) and the `void`-only parameter list (`parser.rs:1145-1149`) are handled.
- `skip_type_quals`/`skip_declarator_quals` (`parser.rs:1193-1221`) keep out-of-order specifiers from being mistaken for the declarator name; this is directly covered by `trailing_qualifiers_are_not_the_declarator_name`.
- Target-correct widths follow Table 3.8 (`ir.rs:135-162`), including the LLP64/LP64 `long` split and per-profile `enum_underlying` (`parser.rs:1056-1079`), verified for both profiles by the test suite.

**What is rejected (strict, E4916–E4922):** unions (named, anonymous, nested, `parser.rs:802-811,893-944`), bitfields (`parser.rs:948-970,982-984`), variadics (`parser.rs:515-519,1152-1155`), C++ (`parser.rs:371-382,405-415`), anonymous structs (`parser.rs:504-510`), function-pointer types (`ir.rs:182-185`, `analyze.rs:57-75,165-171,192-195`), unrepresentable macros (`parser.rs:205-222`), and any unresolvable required type (`analyze.rs:181-190`). Every code in the spec's §6.5 table is emitted and tested. The reachability rule (P49-11a) is correctly implemented: `Origin::Primary` selects, `Origin::Included` is pulled in only through the work list (`analyze.rs:77-198`), and `required_vs_unused_included_unsupported` proves both halves.

**Unsound-acceptance risks** are concentrated in what the parser *doesn't* see rather than in what it mis-parses: conditional compilation, line continuations, and C definitions (see §4).

**The `ForeignDecl` IR.** Name-based by design (`ir.rs:5-6`), which is the right call for a bounded parser: C's tag/typedef/ordinary namespaces are collapsed into one `records`/`enums`/`typedefs`/`unsupported` map and resolved later. `ForeignUnit::resolve_name` is cycle-guarded (`ir.rs:379-401`). Two weaknesses: `unsupported` is keyed by *declaration name*, so two different unions named `U` in the primary and in an include collide in one entry (the `Origin` recorded is whichever inserted first), and `typedef_origins` exists precisely because `typedefs` alone cannot express origin (`ir.rs:366-368`) — a sign the IR is carrying two parallel maps for one fact (ENG-2.1).

**The 49A validator bridge.** `analyze::validate_surface` (`analyze.rs:382-444`) builds a synthetic `TyCtx` + `TypeTables`, registers records (`struct_repr_c`/`struct_opaque`) and enums, and calls the real `ty::abi::direct_compatible` at `Position::Field` for record fields, `Position::Parameter`/`Outbound` and `Position::Return`/`Inbound` for function signatures. This is genuinely the shared validator, not a re-implementation — the strongest part of the crate. Gaps versus what `ffi-gen`'s bridge does (`ffi-gen/src/validate.rs:243-274`): ffi-c never calls `abi::validate_extern_fn`, so E4901 (generics), E4902 (attribute placement) and E4912 (`extern(native)`) are structurally unreachable from 49B. That is defensible — 49B only ever emits concrete, attribute-free `extern(C)` imports — but it means the 49B "passes the 49A validator" claim in `lib.rs:19-23` is narrower than the 49A surface, and the claim should say so.

**Diagnostics E4916–E4922.** All seven codes are declared in one place (`diagnostics.rs:8-24`), forwarded verbatim from `ty::abi` when the validator rejects, de-duplicated by `(code, message)` in first-seen order (`lib.rs:152-161`), and gated so a `Translation` never has both source and errors (`lib.rs:162-180`). The primary/required distinction is preserved in the message and in the `Origin` (`analyze.rs:240-269`). This is well-built.

## 4. Findings

`[P1]` **`static inline` C definitions are translated into external imports of symbols that do not exist** — `crates/ffi-c/src/parser.rs:441` (storage-class skips), `crates/ffi-c/src/parser.rs:512-527` (registration), `crates/ffi-c/src/parser.rs:495` (body skipped). `parse_declaration` discards `static`/`inline`/`__inline` before the base type, then registers the declarator through `apply_declaration` as a bodyless `ForeignFunction`, and `skip_to_semicolon_or_brace` throws the body away without a trace. A header containing `static inline int add(int a, int b) { return a + b; }` therefore emits `extern(C) function add(read a: i32, read b: i32): i32;`. Because `add` is `static`, no linker symbol `add` exists; if the link unit happens to contain any other `add` (a weak symbol, an unrelated library export, a later non-static declaration), the generated namespace silently binds to the wrong function. Spec §6.5 requires strict v1 to diagnose unsupported constructs rather than produce silently incorrect bindings, and §6.3's mapping is scoped to a *function declaration*. Fix: in `apply_declaration`, record a `has_body`/`is_static` flag on the declaration path (the `{` after the parameter list is already detectable) and emit a strict diagnostic (E4922 with a named reason) for a definition, or at minimum for a `static`/`inline` one.

`[P1]` **An unparsable C enum constant silently becomes the fallback value instead of failing** — `crates/ffi-c/src/parser.rs:1006-1010`. `parse_enum_const` returns `None` on an integer literal that overflows `i64` (`parse_int_literal`, `parser.rs:1423-1436`) or on an identifier that is neither a prior enumerator nor a recorded constant (`parser.rs:1036-1049`), and the caller substitutes `next_value`. `enum { BIG = 0xFFFFFFFFFFFFFFFF };` therefore emits `const BIG = 0;`, and `enum { A = UNDEFINED_MACRO, B };` emits `const A = 0; const B = 1;`. The generated source is a *wrong but valid* binding, which is exactly the failure mode strict mode exists to prevent (Design §56). Fix: make `parse_enum_const` return `Result` and push an E4921/E4922 diagnostic naming the enumerator when the constant expression is not a representable constant, instead of silently defaulting.

`[P2]` **Conditional-compilation directives are discarded, so both branches of every `#if` are translated** — `crates/ffi-c/src/parser.rs:119-127` (`process_text` drops every `#`-line into `handle_directive`) and `crates/ffi-c/src/parser.rs:131-148` (`_ => {}` swallows `#if`/`#ifdef`/`#ifndef`/`#else`/`#elif`/`#endif`/`#error`). The module doc at `parser.rs:144-146` calls this "parsed as if all branches were active", which understates it: declarations from mutually exclusive branches are merged into one `ForeignUnit`. For `#ifdef _WIN32`-guarded type spellings (the norm in portable headers) the generated module contains both spellings; the later `typedef`/record insert silently overwrites the earlier one (`parser.rs:543-562`, `parser.rs:786`), so the emitted `@repr(C)` record can have the *wrong field set* for the selected target. A `#error` branch is also silently honoured. This is the single largest real-header blocker for 49C and is broader than the recorded §12.3 L4 (`-D`/`-U` not evaluated). Fix: at minimum, track conditional depth and skip lines whose enclosing branch was not taken by a *conservative* rule (treat `#if`/`#ifdef` as "unknown" and reject the affected declarations with E4922 unless the branch is unconditionally active), or record the whole `#if…#endif` region as one unsupported construct.

`[P2]` **The include-visited guard compares uncanonicalized paths, so `./x.h` and `x.h` are parsed twice and duplicate declarations are emitted** — `crates/ffi-c/src/parser.rs:90-95` (`let canonical = path.to_path_buf();` — named `canonical`, never canonicalized) and `crates/ffi-c/src/parser.rs:167-173` (candidate search). `parse_file` pushes the path into `visited` and `observed_includes` as written, and `handle_include` builds candidates with `dir.join(inner)`, so `Path::new("d/./x.h") != Path::new("d/x.h")` and `d/../d/x.h` is a third distinct key. A header tree that mixes `#include "inc/x.h"` and `#include "./inc/x.h"` (or a symlinked/`..`-spelled include) parses `x.h` twice. Records and constants survive (BTreeMap/BTreeSet de-dup at `analyze.rs:201-224`), but functions do not: `analyze.rs:225-229` pushes every `ForeignFunction` whose name is in `emitted_functions`, so the generated module contains the same `extern(C) function` twice, which fails the downstream 49A check with **E4903** (duplicate linker symbol) and also inflates the Layer C observed-include set. Fix: canonicalize with `std::fs::canonicalize` (as `crates/build/src/cimport.rs:577-579` already does) before the `visited` test and before recording an observed include.

`[P2]` **Backslash-newline continuations are not joined, so a multi-line `#define` leaks its continuation lines into the declaration stream** — `crates/ffi-c/src/parser.rs:119-127` iterates `stripped.lines()` and `strip_comments` (`parser.rs:1474-1542`) preserves newlines verbatim. For `#define M int real_fn(void); \` followed by `int other(void);`, the first line becomes an unrepresentable macro (E4921, acceptable) but the second line is fed to `parse_body` as a real declaration and emitted as `extern(C) function other(...)`. There is no corresponding C symbol for it in any meaningful sense, and the failure is silent apart from the macro diagnostic. Fix: fold `\`-newline continuations in `process_text` before splitting lines (or record the continuation line as part of the macro body and re-run `representable_constant` on the joined text).

`[P2]` **Any primary-header C global variable fails the whole translation, and this is not recorded in §12.3** — `crates/ffi-c/src/analyze.rs:93-117`. Every global with `Origin::Primary` produces an E4915 (aggregate) or an E4922 ("the `extern(C) let` surface is not yet implemented"), and `finish` then suppresses all source (`lib.rs:162-180`). A single `extern int errno;`, `extern FILE *stdin;`, or `extern const char *version;` in a header therefore makes the entire 49B/49C translation fail, even when the binding under test is an unrelated function. The strict spec (§6.2) only exempts *unused transitive* declarations, so this is conformant behaviour, but it is a hard practical blocker for real system headers and the phase's known-limitations table (§12.3, L1–L9) records the 49B frontend limitations (Clang bridge, `-D`/`-U`, prelude collision) without naming this one. Fix: record it in §12.3 with owner 49B, or better, treat a primary global as "not selected" under §6.2 rather than as a hard error, since §6.3 defines no mapping for it.

`[P3]` **`validate_surface` silently skips 49A validation whenever a type cannot be lowered to a `TyId`** — `crates/ffi-c/src/analyze.rs:399-401`, `417-419`, `428-430`. Each `let Some(id) = … else { continue }` drops the field/parameter/return from validation. Today the reachability pass reports a diagnostic for every path that yields `None` (`FixedArray(_, 0)`, `FunctionPointer`, unresolved `Named`), and `finish` gates emission on the merged diagnostic set, so no unsound source escapes. The defence is however entirely non-local: a future change to reachability (for example reporting only for primary origins) would make `validate_surface` accept an unvalidated surface with no diagnostic. Fix: make the three `continue`s push an internal E4922 diagnostic ("could not be lowered to a validated type") so the invariant is enforced at the point of use rather than by an earlier pass.

`[P3]` **One occurrence of `class`/`namespace`/`template`/`typename` anywhere in a header rejects the entire header as C++** — `crates/ffi-c/src/parser.rs:371-382`. The scan is token-based and position-insensitive, so a legal C header using any of these as an identifier (a field named `class`, a parameter named `template`) is rejected wholesale with E4919, losing all the good declarations in that header. `class` and `namespace` are reserved in C++ but *not* in C; only `typename` is unambiguous. Fix: restrict the scan to positions where C++ actually diverges (`extern "C++"`, `class`/`struct` followed by an access specifier or `public:`/`private:`), which `parser.rs:405-415` already handles for the linkage form.

`[P3]` **`ForeignConstant::scalar` records `Scalar::U32` for string and char macros and is never consumed** — `crates/ffi-c/src/parser.rs:257-258`. `representable_constant` maps `Tok::Str` and `Tok::Char` to `Scalar::U32`, so `#define NAME "hello"` yields a constant claiming a `u32` scalar while `emit` writes `const NAME = "hello";` (`emit.rs:44-53` uses only `literal`). The metadata is wrong and dead; a `String`-typed constant in a module that is otherwise a C-ABI surface is at best misleading and is not covered by any test. Fix: either reject string/char macros as unrepresentable (E4921) or record a `ConstScalar::Text`/`Char` variant; drop `scalar` if emit never uses it.

## 5. Spec conformance

Governing spec: `docs/plans/phase-49-ffi-native-abi.md` §6 (49B) and §9 (E49xx table), rev 10 (frozen), status Partial via §12.2 I2.

| Spec | Code | Verdict |
|---|---|---|
| §6.1 CLI inputs/outputs | — | Conformant; `translate_c.rs:150-245` implements the grammar, `-o -`, default output beside the header. `--target` defaults to host (spec grammar shows it as required); the CLI documents this at `translate_c.rs:165-167`. |
| §6.2 selection/reachability (P49-11a) | E4922 | Conformant; `analyze.rs:77-198` + `required_vs_unused_included_unsupported`. See §4 for the primary-global over-rejection. |
| §6.3 supported mapping | — | Conformant for the listed rows; function *definitions* and globals are outside the table and are silently mis-handled respectively (§4 P1, §4 P2). |
| §6.4 incomplete records | E4908 | Conformant; `ensure_incomplete_record` (`parser.rs:626-640`) → `@opaque @repr(C)`, tested by `opaque_by_value_field_is_e4908`. |
| §6.5 strict diagnostics | E4916–E4922 | Conformant; every code and every construct in the table is implemented and tested. |
| §6.6 target-correct aliases, Table 3.8 | — | Conformant; `CInt::resolve` matches the table for both profiles and is unit-tested (`ir.rs:408-417`). |
| §12.3 L4 — `-D`/`-U` "accepted for CLI parity and **warned**" | — | **Divergence.** `driver/src/translate_c.rs:182-199` warns for `-U`, `--clang` and `--sysroot`, but `-D` is carried silently (`translate_c.rs:177-181` states this explicitly). The spec's "warned" is not satisfied for `-D`. |
| §12.3 L3 — bounded parser as a *recorded* limitation | — | Conformant in framing (`lib.rs:25-31`, §12.3 L3 owner 49B), but the concrete unsound-acceptance defects in §4 are not in the L1–L9 table. |

No spec change is proposed here; the items above are implementation defects against a frozen spec, not requests to revise it.

## 6. Test coverage

**Unit tests in the crate:** `ir.rs:404-432` (target widths, function-pointer detection) and `lexer.rs:157-181` (comment stripping, multi-char punctuation, string integrity) — 4 tests. There are **no** unit tests for `parser.rs` or `analyze.rs`, which together are 1910 of the 2886 source lines; every parser behaviour is tested only through `translate_source` in `tests/translation.rs`.

**`crates/ffi-c/tests/translation.rs`** (442 lines, 26 tests): the accepted surface with a parser round-trip through `parser::parse` (`assert_parses`, lines 29-38 — a genuinely strong check, not a golden-text assertion); target-correct `long`/`wchar_t` widths for both profiles; enum→underlying-integer + enumerator constants, including the Linux unsigned-enum rule; fixed-array fields and nested records; every strict code E4916/E4917/E4918/E4919/E4920/E4921/E4922 plus the reused E4905/E4906/E4908/E4909/E4915; the `#ifndef` include-guard idiom; include cycles and self-inclusion; the observed-include set and the `export` surface for 49C; and a byte-exact fixture (`fixtures/basic.h` ↔ `basic.expected.tn`). Coverage of the *rejected* surface is close to exhaustive.

**What has no test:**
- A `static`/`inline` function definition in a header (the P1 above) — nothing asserts either behaviour.
- Conditional compilation (`#ifdef` with two branches, `#else`, `#error`) — only the `#ifndef`/`#endif` guard idiom is covered (`include_guard_macro_is_skipped`).
- Backslash-newline continuations, in directives or in code.
- An unparsable/overflowing enum constant (the P1 above) and a forward-referencing enumerator.
- Duplicate includes spelled differently (`./x.h` vs `x.h`) and de-duplication of emitted functions.
- String and char object-like macros.
- `--target` defaulting, and the `-D` silent-carry path, at the CLI level.

**Consumer tests:** `crates/driver/tests/translate_c.rs` (496 lines, 20 tests) covers `tn translate-c` end-to-end including `tn check` of the generated source (the real 49A integration proof), the E4909/E4916/E4922 paths, `gen-c-header` selection/reporting/all-or-nothing, the `emit-c-header` alias, default outputs, and exit codes 1/2. `crates/driver/tests/c_import.rs` (343 lines, 11 tests) covers the 49C integration: visibility, include roots, E4923, transactional failure (E4916 → no namespace), E4209 capability escape, E4429 collision, multi-module and de-duplication, and the on-disk Layer C cache. `tests/ffi/*.tn` (64 files) covers 49A declarations, not 49B translation. Net: the *surfaces* are well tested; the *parser's blind spots* are not.

## 7. Risks and technical debt

1. **Conditional compilation is ignored (P2, §4).** No owner is named in the docs; §12.3 L3 (49B Clang-AST bridge, owner 49B, trigger "a conformance gap the bounded parser cannot express") is the closest trigger and this qualifies. Until it lands, `import c` cannot consume a real portable system header.
2. **`static inline` definitions become phantom imports (P1, §4).** Owner 49B. No trigger recorded.
3. **Enum constant fallback (P1, §4).** Owner 49B. No trigger recorded.
4. **Primary globals are a hard stop (P2, §4).** Owner 49B/49A (the `extern(C) let` surface is a 49A remaining item per the rev-4 status banner), but the *recorded limitation* is nobody's.
5. **Prelude-name collision (L5, §12.3) — owner `ffi-c` emit, trigger "a name-qualification rule in `ffi-c` emit".** `emit.rs:115-128` prefixes only reserved *keywords*; `abs` still collides with the prelude (documented and pinned by `translate_c_prelude_collision_is_reported_by_tn_check`).
6. **Parser has no unit tests** despite being the largest module (ENG-4.1: reachability of the rejected surface is tested, but only at the integration level, so a regression is hard to localize).
7. **`ForeignUnit::unsupported`/`typedef_origins` parallel maps** are a modelling smell that grows with each new unsupported construct (ENG-2.1 — two owners for "where did this declaration come from").

## 8. Recommendations

1. Emit a strict diagnostic for any C *definition* (at minimum any `static`/`inline` one) instead of registering it as a bodyless import — `parser.rs:512-527` plus a `has_body` bit on the declaration path. Smallest coherent fix for the highest-severity finding.
2. Replace `parse_enum_const(...).unwrap_or(next_value)` at `parser.rs:1007` with a diagnostic-producing error path; add tests for `0xFFFFFFFFFFFFFFFF` and an undefined-identifier enumerator.
3. Canonicalize paths before the `visited` test and before recording observed includes (`parser.rs:90-95`), matching what `crates/build/src/cimport.rs:577-579` already does.
4. Treat `#if`/`#ifdef`/`#else`/`#elif` regions conservatively: either skip inactive branches with a documented rule, or mark the affected declarations unsupported (E4922) instead of merging both branches. Add a test with two mutually exclusive branches.
5. Fold `\`-newline continuations in `process_text` (`parser.rs:119`) so multi-line macros cannot inject declarations; add a regression test.
6. Record the primary-global hard stop in §12.3 with owner and trigger, or downgrade it to "not selected" under §6.2.
7. Add a `#[cfg(test)]` module inside `parser.rs` for the declarator algebra and the directive scanner, so the 1477-line parser has direct tests rather than only integration coverage.
