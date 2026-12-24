# TypedNative — Implementation Plan

> **Base:** `docs/design/design-adjust.md` (v0.2.1) + `docs/design/*` (the
> original `design_v0.2.md`, and the former top-level `design/` folder, are no
> longer in the repo).
> **Bootstrap language:** Rust (stable)
> **Backends:** **LLVM** (textual LLVM IR compiled by `clang 22`) is the only
> development and gate backend; the C reference backend (Phase 7) is **frozen**
> (`docs/design/backend-strategy.md`; baseline `6232ae16`, opt-in differential).
> **Host target:** `x86_64-pc-windows-msvc`
> **Scope:** Numbered roadmap through Phase57 (including sub-phase30.5), the
> parallel **Self-Hosting track S1–S6**, and the non-phase validation projects.
> Specification state (`draft`/`frozen`) and implementation state are distinct;
> consult each phase banner. **Phase57** is registered as rev1 draft for the
> dedicated optimization workstream; it inherits bounded implementations without
> superseding their owning frozen contracts. New feature adoption still follows
> `docs/design/AUTHORING.md`; registration does not freeze prospective work.
> **Status:** Executable plan, partially implemented — see §2.1 for the current
> status of each phase.
>
> **Per-phase state and audit:** one status file per phase in `docs/status/`; design-to-code audit in
> `docs/audit/`; consolidated gaps in `docs/ledger/` (audit of 2026-10-11: 1775 rules, 40% fully verified;
> 471 gaps, 107 high-severity, grouped into 19 root causes). Status classes below remain the banner classes.
>
> **Detailed specifications:** this file is the overview. The frozen, implementation-grade
> specification for each phase lives in `docs/plans/` (see `docs/plans/README.md`).
> Those documents are normative on conflict; record any change in `docs/plans/CHANGELOG.md`.
> **Feature Plans:** For new features, the feature-specific Design-to-Plan
> workflow and Specification readiness criteria live in `docs/design/AUTHORING.md`.
> A feature Plan inventories semantic rules and open decisions before a
> Specification is written; this repository-wide roadmap is not that artifact.
> **Gap closure:** `docs/GAP_CLOSURE_PLAN.md` is the current cross-phase work
> queue, dependency order, and closure criteria. This roadmap retains phase
> history and detailed status; the gap plan does not override frozen specs.

---

## 1. Locked Context

| Decision | Choice |
|---|---|
| Bootstrap language | Rust |
| First functional backend | C (reference/bootstrap/differential) |
| Principal backend | **LLVM via textual IR + `clang` (host has LLVM/clang 22)**; `inkwell`/LLVM 18 planned but not used |
| Host target | Windows x86-64 (`x86_64-pc-windows-msvc`); LLVM triple configurable via `--target-triple` |
| Linker | `clang` (drives `link.exe`/`lld`) |
| Four semantic axes | Type · Access · Storage · ABI/Representation |
| Move granularity | whole-local by default; partial field and pattern payload moves behind `--partial-moves` (Phase 28 I1–I5, I7) |
| Partial / consuming moves | Phase 28 **Partial (increments I1-I5, I7)**; rev 11 makes a non-`Copy` field consumed in value position a partial move (`E0012` off / `Rvalue::MoveField` on, §5.2); rev 10 lands per-field drop flags (§5.6) and makes moving a field out of a type that declares a destructor E2509; pattern-level `move` landed for a direct payload of an owned local enum/`Result`/`Optional`; rev 6 freezes the implicit payload-binding boundary (§5.7); `for move` deferred (I6) |
| Error handling | `Result<T, E>`, no unwind; `panic → abort` |
| GC | tracing mark-and-sweep, non-moving, stop-the-world (still conservative stack scanning) |
| GC roots | conservative stack/register; precise heap metadata delivered in Phase 18; precise stack maps deferred |
| Generics | monomorphization |
| `managed` | reserved storage keyword from Phase 1 |
| Methods | free functions / UFCS + method-call sugar; interfaces, `extension`, overloads (Phase 24) |
| Interfaces / classes | nominal `implements` (24); `class` reference semantics (25); inheritance/vtables (26); interface dispatch (27) |
| Vectors / matrices / SIMD | `vec<T,N>`/`mat<T,R,C>` (30), `simd<T,N>`/`mask<N>` (31), attributes/alignment (32), target features/FP (33), autovec/advanced SIMD (34) |
| Attributes | `@` token (30.5); structured attribute AST + `@align`, `@repr`, `@fast_math` (32 rev 2); `@fixed_address`, `@fixed_after_pin` (36/40); `@reflect` (36/38) |
| Generic type infrastructure | type packs, `TypeId`, structural type properties, `where`/`when`/`for type` (35); type properties + `FixedAddress`/`FixedAfterPin` (36); relocation + generated ops + construction lifecycle (37); runtime `TypeInfo` + opt-in reflection (38); tuple packs/`distinct`/ZST (39); trusted low-level ops + pinning (40); generic storage utilities (41); `meta function` + `build generator` (42) |
| Surface syntax | `if (…)`/`while (…)`/`match (…)` require parentheses; `match` is an expression (guards, `=>`, comma arms, `else`, `\|`); `for` takes full patterns; `.` is the only path/member separator (no `::`); type-as-receiver (`T.typeid()`); property-like structural facts (`T.Movable`, `T.Size`, `T.Fields`); `??`; contextual `.Variant`; struct field shorthand |
| Low-level boundary | **no `unsafe {}`**; `trusted function` declarations + explicit `raw_*`/`*_unchecked` operations + invariant-carrying types (`NonNull<T>`, `Layout`, `Pinned<T>`) |
| Compile-time model | three layers — **A** structural (compiler-owned `where`/`when`/`for type`/`type predicate`), **B** `meta function` (bounded, deterministic, no ambient authority, values not declarations), **C** `build generator`/`build input` (declarations, declared capabilities, transactional); type checking never executes arbitrary user code |
| Self-hosting | explicit parallel track S1–S6 (modules/packages → dynamic collections → full pattern matching → FFI/OS → compiler runtime utilities → bootstrap pipeline) |
| ECS boundary | ECS is a **library/validation project**, not a compiler feature; `layout_of(T)` is the single authoritative layout API (design §5) |

### 1.1 Toolchain prerequisites (Windows)
1. VS 2022 Build Tools (MSVC + Windows SDK) — provides `link.exe`.
2. **LLVM/clang 22** (the host has this, e.g. `C:\llvm`). The compiler emits
   textual LLVM IR and compiles it with `clang`; `inkwell`/`LLVM_SYS_180_PREFIX`
   are not required.
3. Rust via `rustup` (`stable-x86_64-pc-windows-msvc`).
4. Verify: `clang --version`.
5. (Optional) the LLVM docs corpus at `.llvm-docs/` (gitignored; see `AGENTS.md`).

### 1.2 Cross-cutting architecture decisions
- **A. IR strategy.** Structured HIR → CFG → MIR. CFG and MIR share the same `BasicBlock`/`Terminator` core; MIR adds the statement taxonomy, places/rvalues, and storage/access markers.
- **B. ID & arena discipline.** No `Rc`/`Box` object graphs. Every entity is an index newtype (`DefId`, `HirId`, `LocalId`, `BlockId`, `TyId`, `AccessId`, `RegionId`, `InstanceId`) stored in `Arena`/`IndexVec`. Passes receive `&mut Ctx`.
- **C. Pipeline + incremental compilation.** The driver runs a staged sequential
  pipeline (lex → parse → resolve → ty → HIR → MIR → analyses → verifier →
  codegen) with `--emit-*` snapshot hooks. Incremental compilation v1 is
  implemented (not deferred): `Session` source fingerprints, `BodyKey`-stable
  `AnalysisDb` demand queries, and a per-body codegen cache under
  `target/tn_incr/` — see `docs/PROJECT_STRUCTURE.md`. A general
  query/worklist engine remains a Phase 42 deferred item.
- **D. Error strategy.** One `diag::Diagnostic` type; never `panic!` on user errors. Internal invariants use `debug_assert!` + `bug!()` (ICE banner). `Handler` renders human or JSON.
- **E. Drop strategy.** MIR-based drop elaboration with per-local drop flags. `panic = abort` ⇒ no unwind cleanups.
- **F. GC roots strategy.** Phase 18 ships conservative stack/register scanning (sound because GC is non-moving); precise stack maps are a documented post-MVP task. Heap tracing is precise via metadata.

### 1.3 Workspace layout
```text
TypedNative/
├── Cargo.toml                 # [workspace] (20 crates; see docs/PROJECT_STRUCTURE.md)
├── scripts/phase64/toolchain.json   # release tool versions
├── crates/
│   ├── span/                  # SourceId, Span, SourceMap, line index, SHA-256 (hash)
│   ├── symbol/                # reference-counted identifier strings (interning deferred)
│   ├── diag/                  # Diagnostic, Level, renderer (human/JSON)
│   ├── lexer/                 # cursor + diagnostic emission
│   ├── ast/                   # nodes + visitors
│   ├── parser/                # expr / stmt / item / patterns+types
│   ├── pretty/                # AST printer (seeds formatter)
│   ├── resolve/               # table / scope / lowering + modules + loader (Phase 43 discovery)
│   ├── ty/                    # kind / cx (interning) / tables / check / const / layout / meta
│   ├── hir/                   # data / lowering / closure escape / reports
│   ├── mir/                   # data / lowering / verifier / dump / canonical walkers
│   ├── analyses/              # ownership, liveness, access, escape, storage, alias,
│   │                          # loops, drops, init/contracts/lifecycle, regions report,
│   │                          # shared cfg utils + demand-driven db + call-graph queries
│   ├── codegen-c/             # MIR -> C (types / items / body / globals / runtime)
│   ├── codegen-llvm/          # MIR -> textual LLVM IR (same five modules)
│   ├── runtime-c/             # shared C runtime: alloc/gc/regions/strings/checks
│   ├── pkg/                   # Phase 44: version / manifest / graph / lockfile
│   ├── build/                 # Phase 44: buildtn / buildgraph / actions / roots / state
│   ├── link/                  # clang/link/run/format helpers + incremental cache
│   ├── test-support/          # shared `.tn` directive parsing
│   └── driver/                # tn binary: CLI, orchestration-only pipeline,
│                              # Session, check-only test runner (--emit-*)
├── tests/                     # directive-driven .tn suite + driver integration tests
└── docs/
```

### 1.4 Reserved diagnostic code ranges
| Range | Area |
|---|---|
| E00xx | lexer / parser / syntax |
| E02xx | name resolution |
| E03xx | type system |
| E05xx | CFG |
| E08xx | move / ownership |
| E10xx–E13xx | access |
| E15xx | storage |
| E17xx | closures |
| E20xx | managed / strict |
| E21xx | regions |
| E22xx | generics |
| E24xx | iterator / iteration protocols |
| E25xx | interfaces / implementations / conformance |
| E26xx | classes / inheritance |
| E27xx | overload resolution |
| E28xx | method resolution |
| E30xx–E31xx | vectors / matrices / SIMD |
| E32xx | alignment / representation attributes |
| E33xx | target features / floating-point modes |
| E34xx | auto-vectorization / advanced SIMD |
| E35xx | type packs / `TypeId` / structural properties / `where`/`when`/`for type` |
| E36xx | structured attributes / type properties / `@fixed_address` / `@fixed_after_pin` |
| E37xx | relocation / generated type operations / construction lifecycle |
| E38xx | runtime `TypeInfo` / reflection |
| E39xx | tuple packs / distinct types / ZST |
| E40xx | trusted low-level operations / pinning |
| E41xx | generic storage utilities |
| E42xx | structural metaprogramming / Meta evaluation / Build generation |
| E43xx | modules / files / imports / visibility (E4301–E4316); package/build system (E4401–E4432) |
| E44xx | packages / build graph / namespace roots / package visibility (E4401–E4432, phase-44) |
| E45xx-initials | globals / constants / statics / program-storage lifecycle (phase-45; see spec for final numbering) |
| E46xx | user-defined enums / full match / conditional extraction (phase-46) |
| E47xx-initials | async / concurrency / parallelism / cancellation / placement (phase-47; see spec for final numbering) |
| E48xx | generic methods / generic extensions / extension activation (phase-48; E4801–E4810) |
| E49xx | FFI / native ABI / linkage / C interop (phase-49; E4901–E4924) |
| E50xx | core standard library / layers / prelude / owning storage (phase-50; E5001–E5006) |
| E51xx | OS / filesystem / process library (phase-51; E5101, blocked-slice codes not allocated) |
| E52xx | (unallocated; phase-52 reuses the owning phases' codes, e.g. E2405) |
| E53xx | public ABI declaration surface (phase-53; E5301–E5308; E2405 for the empty-interface rule) |
| E54xx | fixed-size arrays / const generics (phase-54; E5401–E5409) |
| E90xx | internal compiler error (ICE) |

---

## 2. Roadmap Overview

| Phase | Name | Depends on | Est. | Status |
|---|---|---|---|---|
| 0 | Foundations | - | 1-2w | Done (rev 5: `tn explain <CODE>`/`--list` and the diagnostic-code table; rev 3: JSON `children`; code ranges are in IMPLEMENTATION_PLAN §1.4) (spec rev 5: the code reference; rev 4: CI postponed until the language is stable, A00-06) |
| 1 | Lexer / Parser / AST | 0 | 3-4w | Done (rev 25 (LSP F3a, 2026-11-21, implemented: exact member spans for rename/actions; additive), rev 24 (LSP F2, 2026-11-21: `TypeAliasDecl.name_span`; additive), rev 23 (LSP F0a, 2026-11-21: `ExprKind::Field.name_span` and `TypeSegment.span`; additive), rev 22 (BLK-3 slice 3, spec): `self` takes a field path after its access; rev 21 (S21): the `struct` body parses fields + `function` members; rev 20: `loop` removed - `while (true)` is the infinite loop and the word is an ordinary identifier; rev 19: `for field` and `.( )`; rev 18: `f(write x)`; rev 16: E0004 meaning, AST sketch; rev 15 (CR-lexer-04, 2026-10-31): the complete reserved-word set is recorded in §3.1 (41 keywords; the four contextual names `of`/`build`/`read`/`write` separated from the hard-reserved ones); rev 14 (CR-parser-02, 2026-10-26): nesting limit 1024, E0015 "limit 1024"; rev 13: nesting limit 256, superseded; rev 12 (S01, 2026-10-24): `Ok`/`Err` are prelude names, not keywords; rev 11: conditional binding parenthesized, unparenthesized `if let`/`while let` is E0014, CHANGELOG 2026-10-24; rev 10: `read`/`write` contextual in declaration position (S04); rev 9: `??` coalescing - adjacent-token lexing, `BinOp::Coalesce`, right-associative below `||` and above `..` (`(a || b) ?? c`, `(x ?? y)..z`), pretty; rev 5: qualified generic type receivers `module.Type<Args>(…)`/`.member`; rev 3: required extraction `try … else` replaces postfix `?`; `T?` retained; `try` reserved; rev 4: test-plan bare-`try` diagnostic corrected to E0315; rev 6: `of` contextual name; rev 7: `read`/`write` contextual member names) |
| 2 | Name Resolution | 1 | 2w | Done (rev 9 (LSP F3a, 2026-11-21, implemented: `UseSite.via_alias` and exact member uses; additive), rev 8 (LSP F0a, 2026-11-21): `Def.name_span`; field accesses are a type-checker result; rev 7: prelude shadowing, §3 sketch; rev 7: prelude shadowing, §3 sketch; rev 6 (CR-resolve-13): a variant name is not an item-collection key - two enums may share one, first binding wins, no E0203 while a repeat inside one enum stays E0204; rev 5 (S01, 2026-10-24): `Ok`/`Err` are prelude names; a module-level redefinition is E0203 and E0207 is retired; rev 4: a parameter list, a pattern, and a generic-parameter list are each one scope) |
| 3 | Type System | 2 | 4-6w | Partial (rev 38 (2026-11-20, implemented: §5.9a `[T] -> Slice<T>` named-owner/literal loan with 54-B1 and the §5.11 annotated `string -> String` conversion on 2026-11-25; §5.10 UTF-8 text by construction is a standing rule); rev 37 (2026-11-21, spec change, implemented: the integer operators in the condition of a static `if`, §5.12 item 1); rev 36 (2026-11-20, implemented: §5.13, `core.testing.assert`/`assert_eq` and the runtime `tn_assert_fail`; recorded limits: no `<file>:<line>`, the message goes to stdout, `assert_eq` prints no operands, `string` is not `Equatable`); rev 35: `void` is the one unit type, `()` in a type position is E0301; rev 34, specified, not implemented: the static `if`, §5.12; rev 33: `loop` removed from the statement forms - `while (true)` is the infinite loop; rev 32: `string` is `Copyable` and has no drop obligation; rev 28: E0309 emitted, E0308 unused, E0311 emitted; rev 27: assigning to a `read` binding is E0305 (A09-11); rev 26: E0302/E0307 documented as the families the checker uses (A52-04); rev 25: the expected type decides `lhs ?? none` with a nested optional `lhs`; rev 24: warning W0301 for `lhs ?? none` with a nested optional `lhs`; rev 23: `value is Enum.Variant` is the tag test and `is` rejects a nested optional scrutinee, E0301; rev 22: the builtin `string` has `len` (byte length) and `is_empty`, `==`/`!=` on `string` compare bytes, ordering on `string` is E0301; §5.11, slicing and conversions stay undefined; rev 21: `??` on a non-`Copy` field follows the `--partial-moves` gate of phase 28 §5.2 rev 11 — a local `lhs` is a whole-local move with no gate, a non-`Copy` field is E0012 off / `Rvalue::MoveField` on, a `Copy` field stays a copy, nested/non-local projections stay E2509, so the design §14 example requires the flag or `clone`; rev 20: `??` consumes its left operand and lowers as a by-value `match` (`some(v) => v` / `none => rhs`), not an `if let`; the `some` payload is moved out, a field projection is a partial move, a `Copy` payload stays a copy, and the rev-19 `Copy`-only/E2510 residual is removed; laziness, right-associativity, precedence and the two E0301 errors are unchanged; rev 19: `??` - `T? ?? T -> T`, `T? ?? T? -> T?`, no truthiness, lazy, not a §5.9 widening site, E0301 for a non-optional left operand or mismatched right operand; rev 18: E0305 covers a non-place assignment target; rev 17: runtime scalar integer arithmetic traps - D3/RC-10; rev 14: postfix `?` replaced by required extraction `try … else`; `T?` retained; E0307 reworded, E0315–E0317 added; rev 13; G17 integer-literal/folded-storage range audit closed — contextual unsigned arithmetic, folded-storage signedness, numeric generic substitutions; remaining cross-phase E0311/interface items; the G18 wide-integer `print` deferral is closed by phase-07 rev 5 / phase-08 rev 6) (spec rev 29: lossless numeric widening, P52-02) |
| 4 | HIR | 3 | 3–4w | Done (rev 4: `?` removed, `Format`, E0401/E0402) |
| 5 | CFG | 4 | 2w | Done (rev 6: the CFG is the MIR; rev 5: the E0502 missing-return rule is stated and emitted) |
| 6 | MIR | 5 | 4–5w | Done (rev 7 2026-11-24: `Stmt::Loc` source markers; rev 5: no SwitchInt, verifier scope, unemitted markers) (spec rev 6: produced statement vocabulary, CR-mir-09) |
| 7 | C Backend (bootstrap) | 6 | 3–4w | Partial (rev 7: runtime names, E9002 twin, E0701; rev 6: runtime scalar integer arithmetic traps - D3/RC-10; rev 5 print helper selection by integer kind/width, G18; §9 acceptance audit remains) (spec rev 8: runtime source defined once, A07-07) |
| 8 | LLVM Backend (basic) | 6, 7 | 4–5w | Partial (rev 20 debugger representation/evidence in progress; rev 10 2026-11-24: per-statement debug lines, scalar variables, `-g` at `-O0`; rev 7: runtime scalar integer arithmetic traps - D3/RC-10; rev 6 print helper selection by integer kind/width + `@tn_print_u64`, G18; see banner) |
| 9 | Whole-local Move | 8 | 2–3w | Done (rev 4: two Copy predicates) (spec rev 5: obligation_at_exit is conceptual, A09-08) |
| 10 | Liveness / Last-use | 9 | 1–2w | Done (spec rev 2: A10-04: no StorageLive/Dead producer) |
| 11 | `read` / `write` | 10 | 2–3w | Done (spec rev 7 (BLK-3 slice 3, spec): the confined receiver access; rev 6: BLK-3 slice 1 - `let write v = <call -> write T>` binds a place, P11.5.7a; rev 3: A11-05/A11-06: no EndAccess producer; E1001 vs E1101) |
| 12 | Access Analysis | 11 | 2–3w | Done (spec rev 3: A12-04..07: diagnostics, field-only places, conflict matrix) |
| 13 | Loop access semantics | 12, 4 | 2w | Done (with recorded deferrals) — rev 9 (BLK-3 slice 2): a `for write` over a custom iterator writes in place (no store-back); the store-back stays for the builtin collections; rev 7: the diagnostic table names the codes actually emitted (struct `for...in` = E2401; a `for write` conflict = E1101/E1102, so E1303/E1302 are retired) (spec rev 8: A13-03/04/06: retired codes, conceptual loop model) |
| 14 | Escape Analysis | 9 | 2–3w | Partial (spec rev 4: A14-07: EscapeKind names) |
| 15 | Storage Analysis | 10,12,13,14 | 3w | Done (with recorded deferrals) (E1501 boundary landed; `Heap + Region` selection deferred) — rev 3: §7 names the codes actually emitted (N1500 retired, the promotion note is P1900) (spec rev 7: bounded native vec/mat/simd/mask Copy returns implemented and verified; rev 6: bounded fixed-array owned-value returns implemented and verified; rev 5: §5.1a plain `Copy` aggregates stay on the stack; rev 4: A15-05/07: decision order, Static) ; rev9 bounded experimental private destinations implemented/verified/measured, default off; general stage2 deferred; rev10: explicit caller-scoped owner slots implemented; rev11: bounded native leaf-call placement implemented/verified/measured; rev12: two-level scalar-array destinations implemented/verified/measured, I4 opt-in; canonical completed-result bulk transfer |
| 16 | Owned Heap | 15, 8 | 3–4w | Done (with recorded deferrals) (spec rev 15 (2026-11-20, implemented with 54-B1: §5.1 compound-construct temporary scope, §5.4 owned `[T]`/view/empty/ZST drop glue, §11/§12 the real free scoped to `TN_NO_GC`); spec rev 12: A16-05/06: glue order, deferred reclamation tests) |
| 17 | Closures | 16 | 3w | Partial (spec rev 5: A17-05: E1702 reserved) |
| 18 | GC (non-moving) | 16 | 5–6w | Partial (rev 11 (2026-11-20, implemented: the counter readers `core.mem.alloc_count`/`free_count` are public; the selection rule as built); rev 10 (2026-11-20, implemented: §14, the allocation counters and the `TN_ALLOC_COUNTERS` variant, selected only when the program names a reader); with recorded deferrals) |
| 19 | Automatic GC Fallback | 15, 18 | 2w | Done (with recorded deferrals) (spec rev 3: A19-04/05: promotion is a label, E1901 reserved) |
| 20 | `managed` + Strict Memory | 19 | 2w | Partial (rev 11 (2026-11-20, implemented: level 2 is ownership by type - owned `[T]`/`String`/library owners legal in bindings, fields, collections, by-value arguments and returns; views keep level 1; the `[T]` literal is not an E2005 candidate; literal elements and named-owner view arguments stay E2005); rev 10 (2026-11-20, partly implemented: `core.testing.assert_no_leak` is a run-time check that aborts in a collecting build; E2006 is not emitted because a library cannot read the mode); rev 7 (2026-11-20, specified, not implemented): the no-GC mode of section 13 around a global allocator; rev 6: the no-GC mode of section 13, `semantics.no_gc` / `--no-gc`, E2004/E2005; rev 5 (S25): the strict-memory mode is declared per package; rev 3: in v1 **no type is non-manageable** — `managed` constrains storage, not the type; P20.4.p1 has no "type cannot be managed" error branch, and **N2003** marks every explicit `managed` with `Heap + Traced`) (spec rev 4: A20-05: N2002 reserved) (rev 12: safe no-GC view calls use conservative retention summaries; returned loans stay active; unknown/retaining targets remain E2005) |
| 21 | Regions / Arenas | 16 | 4w | Partial (scoped arenas + E2101 landed; `Heap + Region` storage selection, inference, E2102/E2103 remain) |
| 22 | Generics Monomorphized | 4,16,18 | 4w | Partial (rev 14: a generic `main` is **E2206** at the declaration (A22-07, 2026-11-02); rev 13: generic type application arity, E3506 for types (S08 increment 2, 2026-10-24); rev 12: class monomorphization rules and increments C1-C5d stated; C5d retired E2205 and `@preview_generic` (gap A08-07 corrigido); rev 11: a generic class declaration is **E2205** at the declaration until class monomorphization lands (gap A08-07); rev 10: a hard instantiation-depth ceiling — a generic instantiation nested deeper than 64 is **E2204** at the instantiation point, not a silent drop; the layout depth caps are unified to the one ceiling and no longer back off silently; A22-03; rev 9: generic identity carries const substitutions (`GenericArgs { types, consts }`; Phase 54 §2.3 item 5), so `Fixed<i32, 3>`/`Fixed<i32, 4>` and `f<i32, 3>`/`f<i32, 4>` are distinct; rev 8: an interface value type is a concrete instance substitution; spec rev 7: function-instance iteration — the fully-substituted-only rule and the discovery of the instantiations a lowered generic body implies) (spec rev 15: A22-04/06: instance symbol, bounds exist) (spec rev 16: `Array<T, N>` alias is not an arity error, A54-02) (spec rev 17: literal at a type-parameter position is E0301, A22-10) |
| 23 | Advanced Alias Analysis | 12,15,17 | 5w | Partial (spec rev 6: A23-05: alias model names) (spec rev 7: storage refinement deferred, A23-03) (rev 8: aggregate return aliases, stores and indirect-target loan unions; non-return retention summaries) |
| 24 | Interfaces / Extensions / Method calls / Overloads | 22,23 | 6–8w | Partial (rev 28 (BLK-3 slice 3, spec): a slot cannot name a receiver path (E4110); rev 27 (BLK-3 slice 2): `for write` has a mutable iteration protocol (`has_next` + a place-returning `next`, or `iter_mut`), lowered with no store-back; E2402 is now the error for an operand without it, and a destructuring pattern stays refused; rev 26 (S21): a struct body's methods are inherent methods (an extension of the type), associated functions included; rev 25 (S19): `for x of coll` iterates a collection through `iter()`; rev 20: E2404/E2503/E2504/E2802 retired (A24-03); rev 19: the unused E2506 "invalid default-method override" row is retired; E2506 is Phase 27's object-safety code (A24-05); rev 18 (S02, 2026-10-24): the block keyword is `extension`, `extend` is E3514; rev 17: a not-satisfied generic bound is **E2406**, not **E2201** — Phase 22 §7 keeps E2201 for the infinite-size type; rev 16: §5.6.3 declares the mutable element protocol **absent from v1** — only `IterProtocol = { next }` returning `Optional<E>` by value exists — so `for write` over a custom `next` iterator is **E2402**, never a silent mutation discard; E1301 (Phase 13) stays the collection-side code (A24-02); rev 13: an interface value type satisfies its own bound and a bound call through it dispatches dynamically; spec rev 11: records the aggregate-equality gap — bare `==`/`!=` on an enum/struct is checker-accepted but has no codegen lowering; spec rev 10 cross-references the Phase 48 std-library `Result.map_error` generic extension; extension lookup unchanged; rev 15: generic-bound receiver access checked (E2803, G08 carry closed)) (spec rev 21: receiver-less interface methods, Phase 52 rev 2) (spec rev 22: E2407, A24-08) (spec rev 23: UFCS tier 3, A24-04) |
| 25 | Classes: reference semantics | 24 | 4–6w | Partial (rev 6: E2607 retired: no emitter and two meanings (A26-02); rev 5: class handles are compared by identity with `address_of`; `==` stays undefined on classes) |
| 26 | Class inheritance & virtual dispatch | 25,16,18 | 6–8w | Partial (rev 5: `is`/`try_cast` landed with Phase 52; rev 4: E2607 retired: no emitter and two meanings (A26-02)) |
| 27 | Interface dynamic dispatch & generic constraints | 26,24,18 | 4–6w | Partial (rev 11: a class-backed interface value is a collector-managed handle, Phase 53 I3 note; rev 10: implemented object-safety rules; rev 9: E2508 retired here; it is Phase 28's partially-moved-aggregate code (A27-02/A28-02); spec rev 7: conformance follows interface `extends`, so a sub-interface implementer coerces to its super-interfaces and an itable is emitted for each; required by the Phase 50 `DefaultAllocator` surface) |
| 28 | Partial / consuming moves | 24 | 6-10w | Partial (increments I1-I5, I7): rev 14 (S25): the `--partial-moves` gate is declared per package; rev 12 (conceptual §3/§4, `MoveIndex`, flag on/off suite automated); rev 11 makes a non-`Copy` field consumed in value position a partial move (`E0012` off / `Rvalue::MoveField` on, §5.2); rev 10 lands per-field drop flags (§5.6) — a moved sub-place gets its own flag, carried by `Stmt::DropIfFlag` and consulted by both backends' aggregate glue — and makes moving a field out of a type that declares a destructor E2509; rev 4 lands the move-path model, partial field moves (E2507/E2508/E2509), exactly-once drop by sub-place neutralization, and reinitialization; rev 5 lands the payload-level slice — pattern-level `move` of a direct payload of an owned local enum/`Result`/`Optional` (source neutralization; nested/non-local → E2509) — all behind `--partial-moves`; rev 6 freezes the implicit payload-binding boundary (§5.7) and clears the aggregate drop flag on a payload move; I6 (`for move`) remains — see phase-28 §13 |
| 29 | Tooling / Optimization / MLIR | broad | 8-14w | Deferred (spec rev 9: §5.2 fully superseded by Phase 56; no LSP responsibility remains here; rev 7: the v1 LSP moved to Phase 56; rev 6: A29-04/05 text alignment) ; rev9 bounded single-use LLVM helper internalization implemented/verified/measured (code-size benefit, no consistent throughput gain); broader work deferred |
| 30 | Native vectors & matrices | 3,4,6,22 | 8–12w | Done (rev 13: constructor parity and qualified math, rev 12: mixed min/max, rev 11: vector clamp; rev 10: composition and matrix access; rev 9: LLVM stores, compound assignments and stable norms; rev 8: integer vector policy, A30-11; rev 7: text alignment; rev 6: the `vec`/`mat` lane ceiling — `vec<T,N>` `N` in `1..=64` and `mat<T,R,C>` `R·C ≤ 64`, total ≤ 512 B, E3003; A30-08, D2/RC-11) |
| 30.5 | Lexer: `@` attribute token | 30 | <1w | Done (rev 2: the transitional parser state ended) |
| 31 | Explicit SIMD & masks | 30 | 6–8w | Done (rev 3: text alignment) |
| 32 | Alignment & representation attributes | 30 | 6–9w | Partial (rev15 retained test source-origin implemented/verified 2026-11-29; rev 13 implemented 2026-11-24: native test parameters (`std.context.ProcessContext`/`std.testing.TestEnv`); rev 12 implemented 2026-11-23: `@deprecated`, W3202 and E3210; rev 11 (2026-11-20, implemented: `@test` and `expect_abort`, §5.6-§5.7, E3208, E3209, checked by the driver; the unit is the file, or each module under `tn test <package>`); rev 9 (S24): a near-miss attribute name warns with W3201; rev 8: conceptual §3/§4 names; rev 5 extends the `@align` placement rule to a local `static let` — program storage with lexical scope, so **E3206** like a global, a bare local keeping its stack-slot alignment; rev 3 bounds `@align(N)`: power of two, ≤ 4096, E3205 above — D2/RC-11; E3203 landed: a `vec`/`mat`/`simd`/`mask` field in `@repr(C)` is rejected; fixtures under `tests/vectors/`); rev14: grouped attributes and per-definition experimental selection implemented |
| 33 | Target features & floating-point modes | 30,32 | 3–5w | Done (with recorded deferrals; rev 3, specified, not implemented: target facts `target.*`, §13, W4436; rev 2: W3301 reserved, C backend ignores `@fast_math`; E3301/E3302/E3303 validation landed: `link::validate_target_options` + the `ty` position check; fixtures under `tests/target/`) |
| 34 | Auto-vectorization & advanced SIMD | 30-33 | 8-12w | Partial (rev9 bounded guarded dynamic slices implemented/verified/measured, default off; short/fallback regressions; rev 8: typed MIR gate for proven fixed/builtin-owning arrays and direct views, f32/f64, integer copies and nonzero/guarded bounds; inline SIMD guards; unproven reductions scalar; masked memory ops absent, verdict carries no reason; rev 7: W3401/E3401 recorded as deferred - neither has an emitter; rev 6: scalar integer arithmetic traps at O0/O2 - D3/RC-10; rev 5 bounds `simd<T,N>`: power of two, 1..=64, ≤ 512 bytes, E3003 — D2/RC-11); rev10: explicit function-scoped dynamic-loop requests implemented; rev11: caller-proven0/1 scalar routing implemented/verified/measured; rev12: bounded readonly effects/read-to-store proofs and float helpers implemented/verified/measured; bounds/dynamic opt-in |
| 35 | Type Packs + `TypeId` + structural properties + `where`/`when`/`for type` | 22,24,32 | 8–12w | Done (rev 12: implemented: `E.index`, the element index of a `for type` variable; rev 10: §7 code table aligned, A35-05) |
| 36 | Structured Attributes + Type Properties | 32,35 | 6–9w | Partial (rev 8 (A36-04/A36-05): `@type_guid` is an opaque string; rev 7 (spec 2026-10-28, A37-08): P36.2.18 — pre-pin `Movable` follows the inline representation; a post-pin relocation needs a custom move; rev 6 (spec 2026-10-28, G-1): P36.2.18 — `@fixed_after_pin` does not imply `fixed_address`; movability follows P37.5.5; rev 4 reconciled with the landed `T.*` property / `attr_*` query / E3605 surface; rich derivation rules and the snake_case alias retirement remain — see banner) |
| 37 | Relocation + Generated Type Operations | 36 | 8–12w | Done (with recorded deferrals; spec rev 10: `TypeOps` conceptual, E3702/E3703 reserved, E3704 is E4101; spec rev 9: pre-pin `Movable` of `@fixed_after_pin` follows the inline representation, a post-pin relocation needs a custom move; spec rev 8: `@fixed_after_pin` does not cross slices) (spec rev 11: E3702 retired, A37-04) |
| 38 | Runtime `TypeInfo` + Opt-in Reflection | 37 | 6–9w | Done (with recorded deferrals; rev 9: `::<T>` forms and `gc_desc` leave §4, A38-05) (spec rev 10: typed `TypeInfo` accessor, A38-03) |
| 39 | Tuple Packs + Distinct Types + ZST | 38 | 6–9w | Done (rev 6: E3901 covers `match`/`for` patterns, A39-07; rev 5: E3902 documented as the distinct conversion family (A52-04); spec rev 4: arithmetic on a `distinct` value is E0301, comparison only between the same `distinct` type; rev 3: a qualified tuple element is constructed only from an rvalue) |
| 40 | Trusted Low-Level Operations + Pinning | 38 | 8–12w | Done (with recorded deferrals; rev17 all-slot/default trust conformance and associated calls implemented/verified; earlier rev11–14 slices retained) |
| 41 | Generic Storage Utilities | 39,40 | 8–12w | Done (with recorded deferrals) (spec rev 17 (2026-11-20, specified: P41.3.7 named-owner loan and literal-temporary rule for `[T] -> Slice<T>`, `move` is E5410); spec rev 15 (BLK-3 slice 3, spec): the receiver's access may name a field path (`write self.velocity`); rev 14 (A50-owning-storage-16): a place-returning function takes `write` access to its first parameter (E4110 otherwise); rev 13: BLK-3 slice 1 - a plain `-> write T` return is a place (P41.3.8): `place(p)` only in `trusted`, `let write v = ...` binds the pointee, E4110 is "not bound by `let write`", the borrow lives to the last use (E1101/E1102), the C backend reports E9003; rev 12: a view (`-> read T` result, at any composition depth) copied into an owning destination - a place, an owned `return`, an owning `move` parameter - is E2510; rev 9: a store through a `-> write T` return is E4110, provisional until BLK-3 real aliasing lands; spec rev 7: the trusted `T.drop_range(addr, n)` helper is implemented — it runs the drop glue of `T` for `n` elements at the address; a library type can be `NeedsDrop` since Phase 50 rev 23/P50-07-R4) (spec rev 11: A41-04/05 text alignment) (rev 18: aggregate-return loans implemented (A41-14); move-only views and G12-G14 unchanged) |
| 42 | Structural Metaprogramming: Meta Evaluation + Build Generation | 35,36 | 10–16w | Done (blocked gaps recorded) (spec rev 27 (2026-11-19, implemented: `E.index` as a predicate operand, the duplicate-pack check); rev 26 (2026-11-19, implemented: type identity `A == B` in a type predicate, closes A42-11); rev 25 (2026-11-19: `compile_error("message")` in a selected `when` arm or a structural-loop body, E4215/E4216; implemented); rev 24, specified, not implemented: target facts as compiler-known values and predicate operands, §14) (spec rev 23, Phase 55 rev 15, A2: `build generator` retired; Layer C is `build input` only, E4208/E4211/E4311 retired) (rev 20: semantic cache and transactional commit have owners and triggers, A42-07; rev 19: array values fold in the evaluator, A42-09) (spec rev 21: generator output is not a Product, A44-08) (spec rev 22: A42-05/10 text alignment) |
| 43 | Modules, Files, Imports & Module Visibility | 2,22,40,42 | 4–6w | Done (deferrals recorded; spec rev18 provider/source alias identity reconciliation;  spec rev 17 (LSP F0a: import local/alias/path-segment spans); spec rev 16 (S20): a same-module pack activates with its module's import, foreign packs unchanged; spec rev 15 (S22): a one-name re-export, applied to a fixpoint so a chain works, with E4306/E4416 refusals; spec rev 14: E4311 retired with the generator expansion; spec rev 11: an exported extension is checked for E4307, A43-03; rev 9 (Phase 50 I1): E4313 covers `core`/`alloc`/`std`; (spec rev 12: A43-04 text alignment) |
| 44 | Build Graph, Packages & Namespace Roots | 43,42,40 | 8-12w | Partial (rev38 single-file native test artifacts/line coverage implemented/verified 2026-11-29; rev 37 (2026-11-25, implemented: §27, `install_dir`); rev 36 (2026-11-25, implemented: §26 item 6, the executable's directory as the fallback resource base); rev 35 (2026-11-25, implemented: §26, `scope_path`); rev 34 (2026-11-24, implemented: native test parameters); rev 33 (2026-11-21, implemented: `tests.root_dir` keeps the module root); rev 32 (2026-11-21, implemented: the `tests` block of `package.tn.json` and the per-test clock that starts at the start marker; the 60 s default is settled); rev 31 (2026-11-20, implemented: §25, native tests for a file and for a package, the runner flags and the combined report; the timeout default is 60 s (OPEN-44-T2 not ratified); OPEN-44-T3 (zero tests) and OPEN-44-T4 (C link inputs) remain open); executor-level deferrals unchanged; spec rev 27 (2026-11-19, implemented: `target.abi_baseline("path")`, section 23); rev 26 (2026-11-19: `tn init`, §22, creates a minimal package and never overwrites; A44-14); rev 25: a declared input another action produces contributes that action’s `ActionKey`, not the file hash, §17/P44.5.12) (spec rev 24: a `b.c.executable` declares its own `link_c_*` C link inputs, after its TypedNative import library, §20.1/§20.5) (spec rev 23: a `b.c.executable` without `link_typednative_library` is E4432, §20.1) (spec rev 22, specified, not implemented: `b.test`/`b.test_suite`, §21) (spec rev 21, specified, not implemented: the `b.c` group, link inputs, E4435-E4438, W4435/W4436, §20) (spec rev 20: P44.3.u5's v1 producer is the build action, the generator it named is retired) (rev 18: text alignment, E4415/E4425/E4426/E4430 reserved; rev 17: an action-cache hit also requires verified output digests and an unchanged host state, A44-09/A44-03) (rev 16: §17's “`tn check` never executes or writes” is scoped to actions and to paths outside the generator's `.tn-generated/` output, which the 49C pre-discovery stage writes on every command (CR-build-05); rev 15: the declared actions execute in **topological dependency order** (P44.5.23, §17 — ties keep declaration order; a cycle is E4424), the order the CR-build-01 fix implements; rev 14: the content-digest selection rule skips only the root `target/` (a nested `target/` is hashed) and the generator's `.tn-generated/` - A44-02/CR-pkg-01; rev 12: the optional manifest `layer` key declares a package's Phase 50 §2.1 layer (E4401 for an unknown value) and takes precedence over the name-derived assignment; rev 10: generated-root `action(...).namespace()` spelling + `GeneratedSource` product, system-tool action execution, local `ActionKey` cache + `GenerationState` population, E4433; remaining G11 deferrals per banner) (spec rev 19: P44.3.u5 scope, A44-08) |
| 45 | Globals, Constants, Statics & Module Initialization | 43,44,35,42 | 6–10w | Done (with recorded deferrals) (spec rev 23 (2026-11-20, spec change, specified: `[T]` is not `ConstEligible` - local `const` E4503, `static let`/global E4510 `HeapView`); spec rev 20: stable global symbols, A45-07; rev 22: `address_of(local)` initializes an `undefined` local; increments 1–11: `const`, globals/statics, definite initialization, contracts, lifecycle move-state, entry `requires` validation, first-body selection, aggregate/`string` storage contents (rev 17: an aggregate `const` is immutable storage, A42-09), `address_of(storage)` + physical identity + frozen §24.3 representation, E4506 access/effect conflicts, E4508 program-exit obligation; deferrals G06/G11/G13) (spec rev 18: A45-08 contracts on methods pinned as E0002) (spec rev 19: block-scope `const`, A45-04) (spec rev 20: stable global symbols, A45-07) |
| 46 | User-Defined Enums, Full Match & Conditional Extraction | 4,28 | 8–12w | Partial (rev 28 (S26): a bare negative integer literal is a pattern - the degenerate inclusive range; rev 24: a bare identifier in a pattern binds, recorded deviation; rev 23: header fix, E4609/E4610 reserved; rev 22: `Result<T,E>`/`Optional<T>` are compiler-known types with built-in extraction - no migration into an annotated `std` enum - and invariant 8's metadata rule is scoped to enums declared in a package; rev 21: structured variants `V { f: T }` land with `Enum.V { … }` construction and `.V { f: p, let g }` patterns, CHANGELOG 2026-10-25; rev 20: `if (let …)` / `while (let …)` required, unparenthesized `if let`/`while let` is E0014; rev 18 lands the `.Variant` construction shorthand - a leading `.name` in expression position resolved by the type its position expects, closing Phase 51 7.1/P51-09's grammar blocker; G07 core: construction, tag+payload layout, payloads; rev 3 delegates payload layout to the Phase 22 instance engine, sizing nested generic struct instances from concrete fields (G19); rev 4 lands `match` exhaustiveness over user-defined enums (E0311); rev 5 lands unreachable-arm detection (E4602) and resolves the E0311/E4602 split; rev 6 lands `match`-arm or-patterns (`PatKind::Or`, union coverage, per-alternative lowering, binding-consistency E4611); rev 7 lands `match`-arm guards (`pat if cond => …`: guard checked as `bool`, guarded arms excluded from exhaustiveness coverage, false guard falls through to the remaining arms, still subject to E4602 after an irrefutable arm); rev 8 lands `else` fallback arms (`else => block` as an arm-level marker, `_` stays a sub-pattern wildcard; an unguarded `else` covers the whole domain, a trailing `else` is permitted, an arm after `else` reports E4602, and a guarded `else` reports E4612); rev 9 lands the target parenthesized conditional-extraction grammar `if (let …)` / `while (let …)`, lowering to the same `StmtKind::IfLet`/`StmtKind::WhileLet` as the legacy unparenthesized `if let`/`while let` (retained as a migration shim), so every conditional pattern form the legacy surface parses (bare binding incl. `Optional`, `Ok`/`Err`, `none`, user-enum `Variant(sub…)`) transfers unchanged and both surfaces are accepted; rev 10 lands canonical leading-`.` variant patterns (`.Variant` fieldless and `.Variant(sub, …)` payload) at all pattern positions, lowering to the same `PatKind::Enum` as the legacy bare `Variant(...)` form (retained as a migration shim), and canonicalizes the pretty printer to leading-`.` output, with the `E4609` constant/value-pattern rule recorded as unreachable (a bare identifier is always a binding); rev 11 lands per-enum drop glue (`needs_drop_of` descends per-variant payloads, `Rvalue::EnumCtor` is an obligation, both backends tag-dispatch the active payload) and records the already-precise per-enum GC trace, now locked with nested forced-GC fixtures, with the pre-existing LLVM opaque-pointer enum class/interface-payload ctor/read bug (`bitcast ptr … to ptr*`) fixed; rev 12 lands or-patterns at nested pattern positions and at the conditional (`if (let …)`/`while (let …)` and legacy) positions, applying E4611 recursively and lowering a nested-product/nested-`Or` pattern through a recursive HIR decision tree (flat patterns keep the existing lowering); rev 13 lands the compiler-known variant annotations (`@extraction_target`/`@must_handle`), canonical conditional extraction (a bare conditional binding extracts the target's single payload post-substitution), declaration validation E4604/E4605/E4606, and the outer-domain rejection obligation E4603/E4607; rev 14 adopts the enum-introspection surface and lands the bounded compile-time variant count/index queries (`E.variant_count()` / `E.variant_index_of("Name")`, lexical declaration order, distinct from the runtime representation tag, unknown name -1, non-enum receiver E0302), leaving the `for type V of E.Variants` domain deferred; rev 15 lands literal patterns as explicit constant-equality tests (`PatKind::Literal` integer/`bool`/`char` type-unified with the scrutinee (E0301), integer literal range-checked (E0314), lowering `value == literal` in the flat matcher, the decision tree for or-pattern alternatives and nested payloads, and the conditional positions; nested literal admitted by E0401 while remaining refutable-at-depth; `string` literal rejected with the new E4613) and lands E4601 (a root bare binding in a `match` arm or conditional whose name exactly matches a scrutinee-enum variant is an error with the note to write `.X`; the binding still binds), with E4609 still recorded unreachable; the `for type V of E.Variants` domain, the `.Variant` shorthand (construction), nested struct patterns (structured variant declarations are themselves unparsed) and range patterns, conditional-position guards, the full guard-aware coverage algebra, and pattern-level `move` (landed rev 16 for a direct payload of an owned local enum/`Result`/`Optional` behind `--partial-moves`; nested/non-local payload moves remain E2509 — owner Phase 28 I7 follow-up) remain; rev 17 distinguishes conditional extraction (`if (let …)`/`match`) from required extraction (`try … else`, targeting `Result<T,E>`/`T?` only and not extracting arbitrary user enums)) |
| 47 | Async, Concurrency & CPU Parallelism | 12,23,9,28,35,39,40,41,45 | 16-24w | Partial (rev84 external-event suspension implemented; Windows/Linux O0/O2 GC/no-GC verified; complete prepared-provider Windows gate passed; evidence docs/status/net-async-events.md; rev 83, implemented: cold tasks/real suspension/effects; Windows/Linux O0/O2 GC/no-GC verified; complete prepared-provider Windows gate passed; evidence in docs/status/async-full-gate.md; rev 80, implemented: a field of program storage as a place; rev 79, implemented: a closure's by-reference environment as places; rev 78, implemented: dynamic-call targets localized, callee effects propagated; rev 77, implemented: a dynamic call makes its caller's effects opaque; rev 76, implemented: closure calls with a known target localized; rev 75, implemented: storage effects as DAG places; rev 74, implemented: write-after-read completeness; rev 73, implemented: write-after-write completeness; rev 72, implemented: `flatten_failures`; rev 71, implemented: the edge-completeness cross-check; rev 70, implemented: nested region ids by path; rev 69, implemented: edge reasons and the E4717 note; rev 68, implemented: increment H4 (verifiers E4716 and E4712); rev 67, implemented: increment H3a (cancellation checkpoint in a pooled body); rev 66, implemented: increment H2a (region form, fail-fast); rev 65, implemented: increment H1, `parallel for` as a value and failure of an iteration; rev 64, specified: increment H1; rev 63: E4719, `return`/`break` in a `parallel for` body, `continue` ends the iteration; rev 62: `Channel.close`/`is_closed`/`receive_or_closed`; rev 61: the surface renames by owner decision - the lexical phase boundary `sync;` is `join;` and the structured async scope `task_scope` is `concurrent`, same semantics and codes E4705/E4708; rev 60: `ParallelAccessSummary` conceptual; E4710/E4711/E4712/E4716 reserved; rev 59: the `@thread_follows` declaration attribute makes `UniquePtr<T>`'s thread properties follow `T` — transferable iff `T`, shareable iff `T`; A50-owning-storage-02/RC-09, Phase 50 §5.2/P50.5.2.4; rev 58: multi-thread dispatch is **opt-in** — without `TN_PARALLEL_WORKERS` the runtime does not install the hosted thread backend, so every construct runs the design §46 sequential schedule until A18-01, A18-03, A45-03, A47-02 and A50-owning-storage-02 close — A47-01/RC-07; rev 57: the region node plan's materialization is decided - outline each node as a private function taking the region's captures, reusing the `tn_parallel_for` closure-pair machinery, with the dispatch emitted from the backends and the region DAG computed in the driver and threaded to `BackendInputs`; rev 56: a `parallel for` region is one DAG node whichever schedule it runs, so `--explain-parallel` shows the source's node shape; rev 55: the pooled range form binds the iteration index and chunks any bound width by `Len`, and a by-reference capture's address is bound as a place, so the sync primitives work from pooled work; rev 54: the per-slot `local`/`reduce` views land - a pooled reducer accumulates into one cell per participating slot and the join folds them in slot order, so the value is the serial one at any capacity; rev 53: the pool slot and the participating count land as two compiler-known IR nodes; rev 52: the runtime half of the per-slot views lands (tn_parallel_workers); rev 51: the per-slot `local`/`reduce` views' entry condition is recorded; rev 50 (the hosted runtime installs the platform's threads — capacity is the processor count capped at eight, installed lazily, with a no-thread target keeping one — so regions grant `min(request, capacity)` and pooled `parallel for` bodies run concurrently; pinned by `the_hosted_runtime_installs_the_platform_backend` and the suite staying green); rev 49 (the worker pool reaches source — an `i64`-ranged `parallel for` with no `local`/`reduce` is outlined and dispatched through `tn_parallel_for`, with the LLVM dropped-node defect and the runtime's stale signature found and fixed by running it; pinned by `parallel_for_pooled` `7799956` on both backends, with the remaining widths/forms recorded); rev 48 (the pooled loop's plumbing is decided — a dedicated IR node because neither call form can name an undeclared runtime symbol, the closure pair passed by address with a recorded layout, and the ~10-site match-arm cost recorded from the phase's own risk table); rev 47 (the pool survives nesting — a chunk's cleanup cleared the outer worker's slot, so entry and exit now save and restore it, with a grain larger than the range and an empty range pinned by `crates/runtime-c/tests/parallel_for.rs`, and the outlining wiring's entry condition recorded); rev 46 (the region grant follows the request — both backends emit the resolved `workers` and the runtime grants `min(request, capacity)`, one by default so the fallback and every compiled program are unchanged, pinned by `crates/runtime-c/tests/parallel_region.rs`); rev 45 (the worker pool's dispatch primitive lands — `tn_parallel_for` chunks a range across granted slots with the platform owning threads, each helper entered into the GC and the caller waiting through a safepoint rather than a blocking join, capacity one by default so the fallback is the caller's own thread; pinned by `crates/runtime-c/tests/parallel_for.rs`); rev 44 (the dynamic rendezvous primitive lands — `tn_barrier_wait` is design §56's runtime half, over caller storage with sense reversal and the collector-safepoint spin, pinned by `crates/runtime-c/tests/barrier.rs`; the library `Barrier` wrapper and its schedule placement await the pool); rev 43 (`@thread_safe` lands — the positive thread-property assertion: the library, not the structural raw-pointer derivation, declares `Arc<T>`/`ArcWeak<T>` transferable-and-shareable exactly when `T` is both, closing Phase 50's P50-07-R3 — `arc_thread_properties_differential`); rev 41 (`--parallel=deterministic` lands — the mode asks for the canonical deterministic schedule this build already runs (one slot, source-order topological execution, one accumulation view per reducer), so it is honored by construction and both modes observe the same result, pinned by `parallel_deterministic_differential`; a mode the build does not name is a command-line error); rev 40 (`--explain-parallel` lands — each `parallel` region's static DAG is reported from the landed analysis: node and edge counts, the maximum static width, the places a node owns, and its `depends:` list, pinned verbatim by `crates/driver/tests/explain_parallel.rs`); rev 39 (the `RwLock` policy lands — `Shared<T, RwLock>` takes a shared slot for `read` and the exclusive one for `write`, selected by the policy argument the checker validates (**E4718** for an unrecognized one) — with `shared_rwlock_differential` `4041` and the reader/writer runtime evidence, both policies over one lock word); rev 22 (the critical section lands — `Shared<T, Policy>.read`/`.write` are compiler-owned primitives (lock / run the closure against the protected place / unlock) recognized by owning module path, so E4701’s “Shared” remedy is real (`shared_stats.tn`, both backends `4040`) and `RwLock`/`Channel`/`compare_exchange` remain, with **E4715** landed at rev 23 (the closure’s protected reference is refused when its address is taken — `shared_place_use_differential` `17`, the rejection locked by `shared_escape.tn`), and **E4707** landed at rev 24 (a region's slot-local or reduction view may not have its address taken inside the region — `region_address_outside.tn`, both backends `6`), and **the modular combines** landed at rev 25 (`wrapping_add`/`wrapping_mul`, so §21's own `with wrapping_add` reduction compiles — `wrapping_reduce.tn`, both backends `624192192-128144`), and **a projected `Atomic`/`Shared` receiver** is **E0302** since rev 26 — it used to update a copy silently, and **a projected `Atomic`/`Shared` receiver works since rev 28** — the MIR lowering binds a binding-or-field-path receiver by reference, `atomic_projected_differential` `356`, with a temporary still **E0302**), and **`sync;`, the `parallel` region’s phase boundary, landed at rev 27** (`parallel_sync_differential` `123`, with **E4708** for a region-less or conditional placement), and **the `spawn`/`task_scope` surface** landed at rev 29 — one keyword resolved by the nearest enclosing structured scope, with **E4704** and **E4705** (`spawn_scopes_differential` `21345`), and **`Atomic<T>.compare_exchange`** landed at rev 30 (`bool`, with the failure ordering derived from the operation's own — `atomic_compare_exchange_differential` `true7false7true11false133`), and **the `ParallelAccessSummary`** landed at rev 31 — the node now carries its §39 region sets and joined effect set, and the edge table consumes the queryable `ConflictResult`), and **the `parallel` region option list** landed at rev 32 — `workers`/`require`/`grainsize` as a checked static capacity (**E4713** for what this build cannot honor), carried on the region marker (`parallel_options_differential` `121`), and **the `async`/`await` surface** landed at rev 33 — the contextual declaration modifier and suspension point, lowered inline for v1, with **E4706** for an `await` directly inside a CPU region (`async_await_differential` `427`), and **a class declaration's attributes are recorded as of rev 34** — `@thread_bound class …` used to be dropped at parse time and left the class deriving as transferable, which `thread_bound_on_nominal_kinds_differential` now pins across all four nominal declarations, and **`cancellation.check()`** landed at rev 35 (the explicit checkpoint of `core.cancellation`, lowering to the MIR `CancelCheck` marker that produces the `CancellationObservable` effect — `cancellation_check_differential` `71`), whose two evidence gaps closed at rev 36 — `mir_markers.rs` asserts the marker and `alias::tests` asserts the effect flag, and **an indexed place is bound by reference as of rev 37** — a `write` argument at `items[0]` and an indexed atomic receiver both work now (`write_arg_places_differential` `2102127979`, `atomic_indexed_differential` `3030`, which also cover an element's own field as of rev 38); phase-01 rev 7 admits `read`/`write` as member names); rev 21 (the critical-section half: `std.sync` declares `Mutex`, `Shared<T, Policy>`, the runtime lock bindings and the named `SharedMethods` extension with its constructor, pinned by `sync_shared_type.tn`, while the `read`/`write` operations are blocked as library code — E1102 rejects the call the design requires (`f(self.value)` under `write self`), reproducibly and without a `trusted` bypass — so the critical section must be compiler-owned like the F.1 atomic operations, which is where F.2 resumes, with E4715 as its escape rule); rev 20 (the closure-parameter seeding gap closes — `check_arg_coerced`, which infers an unannotated closure parameter from an expected function type, is now the argument path at nine ordinary call sites (direct, method, interface and extension) instead of one, so the design spelling `Shared::write((write value) => …)` works unannotated; the fixture covers both spellings and both backends agree on `222`; remaining: `Shared`/`Mutex` with E4715, `Channel`, `compare_exchange`); rev 19 (the F.2 function-type half landsthe F.2 function-type half lands — a function *type* carries its parameter access (`FnSig.param_access`; an unqualified parameter is `read`, so a declared signature and a written `function(read T) -> R` agree while `write` stays distinct), the parser accepts `function(write T) -> R`, a closure literal types its parameter accesses, and a call through a function *value* passes a by-reference argument as a place; the rev-18 crash is fixed by deriving the pass mode from the function type in `call_function_value` on both backends, which used to type every indirect-call argument as a value, so the callee dereferenced a truncated value; `write_param_through_a_function_value_differential` `222`, with the ordinary-call closure-parameter seeding, `Shared`/`Mutex` (E4715), `Channel` and `compare_exchange` remaining); rev 18 (the F.2 function-type half was implementedthe F.2 function-type half was implemented and verified as a type change — a function type carries its parameters access, with `read` as the default for an unqualified parameter so the FFI function-item coercions still agree, the parser accepting `function(write T) -> R`, a closure literal typing its parameter accesses, and the MIR lowering a value-call argument from the callee type access; the suite stayed green at 816 and an annotated by-reference closure fixture ran on the default backend — and was then reverted, because the dispatch half crashes: a call through a function value with a by-reference parameter is an access violation on LLVM (0xC0000005), the closure ABI and the caller argument lowering disagreeing about a place versus a value; F.2 resumes at the dispatch half, and the unannotated-closure-parameter seeding gap, where `check_arg_coerced` has a single call site, is recorded too); rev 17 (records increment F.2's verified entry condition — `Shared<T, Policy>::write`'s closure parameter is access-qualified (design §19: `(write value) => …`) but `function(write T) -> R` does not parse and neither `TypeRefKind::Func.params` nor `FnSig.params` carries a parameter's access, so a by-reference parameter cannot be dispatched through a function *value*; a call to the critical section is rejected by the E4701 call boundary the way the atomic operations were until F.1 made them primitives; and the user-facing lock primitive was missing until this revision added `tn_mutex_lock`/`tn_mutex_unlock`/`tn_mutex_try_lock` over caller storage (the spin reaching the collector safepoint), stress-tested by `crates/runtime-c/tests/mutex.rs` (`std.sync`'s declarations are Phase 51 placeholders) — so F.2 starts with the function-type half); rev 16 (increment F.1 lands — `Atomic<T>` in `core.atomic`: its `load`/`store`/`fetch_add`/`fetch_sub` are compiler-known primitives rather than calls, so a `parallel for` iteration may update one (`counter.fetch_add(1)` is E4701's “Atomic” remedy made real, where a library call would be an opaque effect), identified by owning module path like the `core.ops.Drop` protocol; each operation carries its `AtomicOrdering` variant as an immediate (default `SeqCst`) that the C backend spells `__atomic_*`/`__ATOMIC_*` and LLVM spells `load atomic`/`store atomic`/`atomicrmw` with `monotonic`/`acquire`/`release`/`acq_rel`/`seq_cst`; **E4714** rejects a non-integer element and a non-variant ordering (the target half stays with the existing runtime-binding rule, E4909), locked by `atomic_counter_differential` `329`; remaining: `Shared`/`Mutex`/`RwLock` (E4715), `Channel`, `compare_exchange`, a projected receiver, and the Phase 49 `Opaque*` refinement); rev 15 (increment E.1 lands — `let local` and `let reduce acc = init with <combine>` parse as contextual `let` modifiers: a slot-local is that execution slot's own storage, and a reducer's in-region update lowers through its declared combine (`total += x` becomes `saturating_add(total, x)`, so it saturates instead of trapping), with `saturating_add`/`saturating_sub`/`min`/`max`/`&`/`|`/`^` legal and **E4709** for a trapping, unknown or floating-point combine, or a write that is not a combine update; the cross-iteration check exempts reducer and slot-local writes, so `parallel for { total += item }` and a nested `let local scratch` are accepted (both-backend differentials `6214748364710`/`246`); integral `min`/`max` codegen is fixed too (valid IR, no float rounding); remaining: E4707's escape analysis, `wrapping_*`, the relaxed FP reducer, and the per-slot views of increment I); rev 14 ( — the runtime owns a `parallel` region's worker slot: both backends emit `tn_parallel_region_enter(1)`/`tn_parallel_region_exit()`, granted as one worker per design §46's single-thread fallback, with the region's exit frame as its implicit join and the granted slot observable (`tn_parallel_active_slot`); the representation decision is recorded — the nodes stay inline and the node plan (nodes plus their DAG edges) is materialized by the pool of increment I, since v1 has no concurrent dispatch; pinned by `crates/runtime-c/tests/parallel_region.rs`); rev 13 (records increment B's real entry condition — the lowering inlines a region's nodes into the enclosing body, so nothing is dispatchable; the design fixes the schedule semantics and leaves the representation open, as it does for the async lowering, so B begins with a materialization decision: outline each node as a private function with the region's captures, or keep the statements inline and dispatch a per-region state machine); rev 12 (the static DAG resolves its block-order caveat — a region's blocks come from the same CFG walk the E4701 check uses, so a `parallel for` body effect marks its node opaque and orders it against its siblings, locked by a unit test; node-scoped access attribution remains with the per-iteration-node work); rev 11 (D.3's index-dependence rule lands — an element store is the disjoint path only when its index belongs to the iteration, so a constant or outer index reports E4701 (`parallel_for_conflict_index.tn`) while `items[i] = i + 1` stays accepted; per-iteration nodes with chunking, `grainsize` and adaptive fallback remain); rev 10 (the carried-outer-place arm of E4701 is verified — a `write` view of an outer aggregate written wholesale, or a field of an outer aggregate, reports E4701 (`parallel_for_conflict_outer.tn`); rev 9's ledger claim that the arm was still out of the check is corrected, since the false positive that kept it out was the entry-block scan boundary, and the disjoint element store stays accepted `12378`); rev 9 (increment D.2's rejection lands — `parallel for` carries a structural tag from HIR to MIR, so an iteration that writes program storage, a local `static`, or through an effectful/indirect call is **E4701** with the frozen remedies while the disjoint element store and read-only bodies stay accepted; the region's blocks come from a CFG walk because the lowering emits `ParallelExit` before the loop body's blocks, and the DAG's block-order caveat is recorded; the index-dependence refinement, chunking/`grainsize`, adaptive fallback and the consuming decomposition remain D.3); rev 8 (`parallel for` lands as increment D.1 — the ordinary `for` header after `parallel` lowers to the canonical serial schedule (the region's one node is the loop, iterations in logical order, the iterable evaluated once), both backends `123123012`; the cross-iteration conflict rejection, chunking/`grainsize`, adaptive fallback and the consuming decomposition remain D.2, and v1 accepts writing bodies that D.2 will reject because the serial schedule is legal); rev 7 (the increment-A sub-deferral closes for enums and `distinct` types — `type_attrs` records structural attributes for every nominal declaration, so `@thread_bound` now derives from a bound enum or `distinct` (and `@reflect`/`@type_guid`/`@fixed_address` there register instead of being silently ignored), both backends `falsefalsefalsefalsetruetrue`; `class` stays open because a class declaration carries no AST attributes at all); rev 6 (the static DAG of a `parallel` region lands — `analyses::mir_parallel` derives each region's canonical nodes and the frozen edge table from the body's access declarations and the queryable `FnEffects`: read/read never orders, any other overlapping pair does, proven-disjoint stays independent, an unlocalized-effect callee orders against every sibling; unit-tested per rule); rev 5 (canonical node identity for a `parallel` region — each region statement is one `ParallelNode(N<k>)` DAG node, region-local and dense in source order, visible in `--emit-mir`; the markers stay inert so both backends are unchanged `12412434512434566`; the access-summary DAG edges and conflict diagnostics are the next slice); rev 4 (increment C.1 lands — the `parallel { … }` region surface: the keyword, the AST/HIR region node, and MIR `ParallelEnter`/`ParallelExit` markers, lowered to the legal sequential schedule (source order, the closing brace as the implicit join), so both backends agree on the canonical serial interpretation (`12412434512434566`, with nested-region and in-loop cases); C.2 (options, canonical node ids, the DAG/conflict analysis, `spawn` resolution) and B/D–J remain); rev 3, T-G13-INC/G13: §1 runtime stage gate met via phase-18 rev 5 — thread-safe GC/regions, per-thread stack roots, STW park; increment A landed — derived `ThreadTransferable`/`ThreadShareable` + `@thread_bound`, opaque/cancellation effect summaries — with sub-deferrals recorded in phase-47 §13; increments B–J not started, each with owner/trigger in phase-47 §13; Phase 23 queryable-conflict prerequisite met; no language surface exposed) |
| 48 | Generic Methods & Generic Extensions | 24,27,42,43,44,54 | 6–10w | Partial (spec rev 15 (S20): same-module activation under three conditions, foreign packs keep E4806; rev 14: I3 landed; E4804 for class methods; E4808 removed; spec rev 13: E2802 no longer listed as reused (A24-03); spec rev 12 (S02, 2026-10-24): the block keyword is `extension`, `extend` is E3514; spec rev 11: corrects the rev-10 attribution of the module-qualified generic receiver failure (inner parametric call; Phase 22 rev 7); spec rev 10: an associated function of a generic extension binds the block generic from the receiver type at the call site; the module-qualified generic-type form is Phase 50 P50-I4-R3; spec rev 9: associated functions — a receiver-less `extension` method called on the type as `Type.name(args)`; spec rev 8: I1-C landed — interface/class generic methods, the E2506 object-safety rejection at dynamic value formation, and the new E4809 generic-virtual guard plus the E4810 bound-call generic-method guard (§5.10, §7, §14); rev 7, G14: records the `Result.map_error` standard-library prelude exemption from the module-scoped active set (§5.6/§5.12, §12 item 16) — active in every module, no user-visible lookup rule; rev 6: I4 landed — the required standard-library `Result.map_error` generic extension is implemented (§5.12) via a synthetic prelude extension, `Result` receiver dispatch, and lambda-mapper contextual inference, with the contextual enum-constructor mapper form deferred; rev 5: I1-B landed — generic `extension<...>` block generics, receiver-first block-generic inference, repeated-generic receiver patterns, extension-level predicates, generic-member overload ranking (lifts E4808), distinct method-`where` E4804; rev 3 implementation staged: I1-A generic methods on `extension`/`implements` landed, I1-B landed, I1-C landed, I4 landed, I2 named/exported activation migration landed (Phase 43 rev 8 removes containing-module activation; explicit named-extension import activation, qualified calls, E4806/E4807), I3 const-generic blocked on Phase 54 — see banner §14) |
| 49 | FFI, Native ABI, Linkage & C Interop | 7,37,40,42,43,44,45,47,54 | 10-16w | Partial (rev 23 Linux musl FFI, rev 22 Windows GNU FFI, rev 21 header resolution through linked C libraries, §7.9; L12 corrected; rev 20: aggregate global is E4906; L11/L12; spec rev 19 (A49-17, 2026-11-02; addendum E4925: a bodyful definition whose symbol is `main` or `tn_*` is rejected): a bodyful `extern(ABI)` definition is emitted under its linker symbol; E4903 counts definitions; a selected bodyful `extern(C)` definition is declared in the header; spec rev 18 (A49-16, 2026-11-02): a bodyful `extern(ABI)` definition is `ExternalExport` by default, and the reserved export control has no v1 linkage effect; spec rev 17: the standalone `translate-c`/`gen-c-header` surfaces render diagnostics through the phase-00 §5.2 renderers and accept `--json`, and a 49D unrepresentable type reports E4905 (CR-driver-05); spec rev 16: a read of a foreign global is checked inbound (A49-15/G-3); spec rev 15: P49.3.4.9 applies `native_direct`/E4912 to ordinary `extern(native)` fn-ptr types, ratifies the both-direction `extern(C)` rule (A49-14), and records G-3 open; spec rev 14: P49.3.7.2 per-instance layout queries and direct `@opaque` fields (A49-05); spec rev 13: P49.3.4.9 ordinary-position `extern(C)` fn-ptr types checked in both directions (A49-12); spec rev 12: P49.2.1.2 E4909 for every written `extern(ABI)` function-pointer type (A49-03); spec rev 11: §3.7 E4908 positions for `@opaque`; spec rev 10: §12.3 records the known v1 limitations/deferrals with owners/triggers (P49-10a export spelling; cross-artifact `NativeAbiKey` provider; 49B Clang bridge / `-D`/`-U` / prelude collision; 49D 49A-table recheck / unrepresentable types; 49C E4210/E4424; P49-14 freeze gate). rev 9: 49A function-pointer *values* materialized (§2.6 — a bodyful `extern(C)`/`extern(native)` function item becomes a fn-ptr value, indirect calls/callbacks on both backends, E4924 narrowed) and the standalone `translate-c` (§6.1) / `gen-c-header` (§8.2) CLI surfaces added (ffi-gen lowers fn-ptr and `@repr(iN/uN)` enum types through the 49A validator). rev 8: 49B (I2, `crates/ffi-c` C translation — bounded parser → `ForeignDecl IR` → 49A validator → `extern(C)` source, E4916–E4922, consumed by 49C) and 49D (I3, `crates/ffi-gen` header generation — selected declarations → 49A validator → `.h`, reuses E4905–E4908) recorded **Partial** (libraries + test suites landed; standalone CLI surfaces and the 49D 49A-table recheck remain), correcting the rev 6 not-started note. rev 7: 49A explicit-integer `@repr(iN/uN)` enums landed (§3.2 — sign-aware capacity E4608, `CLayoutEligible` by the backing integer, direct C-value emission on both backends, non-total inbound E4911, `extern(native)` E4912, committed C/LLVM repr differentials, enum attribute validation, and pretty-printer emission); the function-pointer signature direction is now spec-conformant. rev 6: 49C (I4) driven to Partial — restricted pre-discovery `import c` (multi-module, deduplicated, transactional) with `GeneratedSource(ProductId)` discovery wiring, E4209 declared capabilities, an on-disk Layer C cache with observed-include/target/define/flag/tool invalidation, deterministic E4429 collisions, and a both-backend C-link run-pass differential; the E4210/E4424 cycle surface is deferred (unreachable from the bounded 49B frontend) and 49B (I2)/49D (I3) remain. rev 5: 49A function-pointer ABI identity (§2.6 — distinct 8-byte `extern(C)`/`extern(native)` pointer, recursive signature validation, both-backend named-declarator emission), the bind-time `move` half of E4915, and E4924 (function item used as a value) landed; rev 4: 49A foreign globals (`extern(ABI) let`, foreign-owned storage + external declarations on both backends, E4903/E4915) and link-time E4904 landed; rev 3: key type + validation landed — `NativeAbiKey`/`NativeAbiEpoch` artifact metadata (`pkg::native` + `build::buildgraph::Artifact`) and E4909 unsupported-target validation; the E4913/E4914 pre-execution compatibility check is wired but not yet exercisable until a separately compiled `extern(native)` provider exists (unit-tested, scoped to referenced provider artifacts). rev 2: `extern(C)`/`extern(native)` imports/definitions, `@symbol`/`@repr(C)`/`@opaque`, E4901–E4903/E4905–E4908/E4910–E4912, bodyless-import/bodyful-definition lowering on both backends; remaining function-pointer *values*, explicit-integer `@repr(iN/uN)` enums, and the open P49-10a export-control spelling. rev 1: four surfaces 49A–D — ABI syntax/identity, layout/call predicates + two-profile target table, boundary semantics, `NativeAbiKey`; 49B `translate-c`; 49C `import c` via Layer C; 49D header generation; E4901–E4923; P49-14 freeze gate open, owner language/spec maintainers, trigger Phase 54 freeze; 49C implementation blocked on G11 — see phase-49 §12) |
| 50 | Core Standard Library | 03,22,24,37,40,45,46,47,48,54 | 12–20w | Partial (rev 136: conversion error locations, rev 135: incremental output and document visits, rev 134: nested field presence and ordered traversal, rev 133: typed CSV field presence, rev 132: incremental regional segmentation, rev 131: typed floats and async channel failures, rev 130: serialization and library extensions, rev 129: durations and CSV decoder, rev 128: local metrics, rev 127: explicit tracing, rev 126: parallel log producers, rev 125: operational logging, rev 124: lazy scalar fields, rev 123: reusable log buffers, rev 122: structured logging, rev 121: array comparators, Deque and typed CSV, rev 120: dynamic array operations, rev 119: one-shot codec finalization; rev 118: allocator effects implemented, Windows/Linux O0/O2 GC/no-GC verified; complete prepared-provider Windows gate passed; evidence in docs/status/async-full-gate.md; rev 117: `std.env.var_as` and `std.cli`, implemented and verified; rev 116: `core.parse`, implemented and verified; rev115: Drop receiver scope clarified; rev 114: explicit destructor calls require trusted; implemented/verified; rev 113: `Deque<T>` (ring buffer) in `alloc.collections`; rev 112: local scratch allocators/native remap implemented and verified; rev 111 (2026-11-20, implemented 2026-11-25: `String.with_capacity`, the internal `push_bytes_unchecked` and the annotated `string -> String` conversion; the allocator symmetry stays OPEN-54-B1-1); rev 110 (2026-11-20, implemented: `core.mem.alloc_count`/`free_count`, section 4.1.2); rev 109 (2026-11-20, implemented: §3.6 `core.testing` and §4.1.1 `core.mem.black_box`); spec rev 106 (`Map`/`Set`/`String` unscanned blocks); rev 105 (`T.PointerFree`, `Allocator.allocate_atomic`); rev 104 (BLK-3 slice 2): `Array<T>.iter_mut` carries the mutable iteration protocol; rev 103 (S20): the iterator adapters move to `core.iter_adapters`, E5004 narrows to foreign packs; rev 91: range maximum, float compare NaN order; rev 90: divergence notes; rev 89: text alignment, E3702/E5003 have no emitter; rev 88: the extension tie is E4805 (A24-03); rev 87: the E2508 itable reading is removed; a missing flattened `equals` is E2501 (A27-02); with recorded deferrals) (rev 86: S08, §5.5 `[T; N]`; rev 85 records the `@thread_follows` attribute on `UniquePtr<T>` (its thread properties follow `T`: transferable iff `T`, shareable iff `T`; A50-owning-storage-02/RC-09, §5.2/P50.5.2.4); rev 84 records the `@trusted_access` attribute on the owning aggregates (`Layout`/`Array`/`String`/`StringSlice`/`Rc`/`IoWriteRegion`): outside the defining module and outside `trusted`, ordinary code cannot construct one or write its fields (E4009), reading stays free (§5.1, §8.1#15; A50-owning-storage-03, RC-14, D8); rev 83 corrects the `Copyable` statement in P50-07-R4 — a `string` and a closure are not `Copyable` in v1 (Phase 09 §5.3 `Func -> false` for the closure), a `Slice` view is by element; rev 82: the operator-absence rule (§3.2/§9.5#9) covers the whole operator set — `+ - * / %`, the bitwise/shift operators and unary `~` on a struct/class/interface/enum are type errors too, with or without a protocol implementation (A24-01); rev 78: the 8.4 MVP completion audit shows every increment landed with covering evidence or deferred to a named owner, so the phase is reclassified; rev 77: the §8.4 MVP completion audit separates landed work from deferred-owner items, leaving Partial on the core.range bootstrap representation; rev 76: the codec inventory's naming surface is landed via Phase 51 revs 10-12, so P50-09-R3 closes for the one-shot spelling; spec rev 74 (the decoder's owned text surface lands — `Decoder.read_line(limit) -> Result<String?, DecodeTextError<E>>` and `read_all(limit) -> Result<String, DecodeTextError<E>>` decode *one output byte at a time*, so a line needs no pushback buffer (the codec cannot produce more than the caller consumes) and the whole surface is bounded by a `ByteLimit` (an over-cap line is `LimitExceeded`, never a truncation); the decoded bytes are validated as UTF-8 and owned (`InvalidUtf8`, `Alloc`), the transport/codec domain stays `Source(e)`, and a codec that cannot produce into one byte reports `OutputTooSmall`; two compiler gaps this slice needed are fixed — `Ok(v)` on a `Result<T?, E>` bound `T` instead of `T?` (the binding path's optional peel is the *conditional-extraction* rule and now applies only there, with the `Result` arm recording its payload the way the `some` arm does; nested optionals now run on both backends), and an enum instance registered *before* its declaration was processed kept the declaration's parameters in `enum_payloads`, so the C backend emitted the generic aggregate (**E0701** `cannot generate C for type T`) — `push_struct_instance` now fills the payloads in on the later registration instead of early-returning; both backends agree on `39710399100210410524`); rev 73 (the built-in codec pair lands — `alloc.encoding` ships `Utf8Decoder`, which turns the `Bytes` domain into `Utf8Text` by validating each 1–4 byte sequence incrementally across window refills (a multi-byte character split over reads is accepted, a malformed sequence is `InvalidInput`, an unterminated final one is `IncompleteInput`), and `Utf8Encoder` as its byte-identical counterpart, so the marker records which side owns validation; the decoder's `final` flag now means the *stream's* end rather than an empty window, so a codec can drain the buffered tail and still report an unterminated final sequence in its own domain, and a lookahead codec that needs more input in view than it consumes proves the window *shift* (`alloc_encoding_utf8.tn`, both backends `661951233378913039`); remaining 51C: the fluent `.decode(.codec)`/`.encode(.codec)` spelling that names this inventory, `read_line`/`read_all`, the lending-buffer reuse, and further codecs (base64, locale)); rev 72 (the decoder's window is compacted, not merely drained — `Decoder<R, C>` refilled only when the window was empty, so a codec whose single step spans more bytes than the remaining tail (a multi-byte character at a chunk boundary, say) reported `NeedInput` with no progress and could never advance; `refill` now shifts the unread bytes to the window start before reading and `decode` asks for that refill when the codec is short of input, so a two-byte step over a three-byte window refilled one byte at a time completes (`alloc_encoding_window.tn`, both backends `42371`); a compiler gap found on the way is recorded rather than fixed here — `==` on a fieldless enum is accepted by the checker and mis-lowered to `icmp eq` on the enum's aggregate, handing codegen invalid IR (owner Phase 24/46, since derived enum `Equatable` is the P50-08-R9 deferral), so the adapter matches the status instead); rev 71 (the `alloc.encoding` owning adapters land — `Decoder<R, C>` and `Encoder<W, C>` own the codec state machine the Phase 51 Design §17.4 keeps out of application code: the decoder refills an owned, zero-filled window from an inner `io.Reader<E>` and drives one `core.encoding` codec into the caller's output region (reporting the engine's `DecodeStep`), and the encoder flushes each produced chunk through an inner `io.Writer<E>` and finalizes with `finish()` (§8.5); the transport error and the codec error share the one domain `E`, so the adapters add no error enum, the method packs are *named* extensions (`DecoderMethods`/`EncoderMethods`) because a stdlib `extension` is not cross-module activatable (§2.5/**E5004**), and both backends agree on `551151133039`; a defect found while landing it is fixed — the decoder handed the codec its whole zero-filled capacity window instead of the valid `filled` prefix, so the terminating `input.len() == 0` was never reached and the loop read past the stream; remaining 51C: the built-in codec inventory with the fluent `.decode(.codec)`/`.encode(.codec)` spelling, `read_line`/`read_all`, and the lending-buffer reuse); rev 70 (a status-correction sweep of the §8.4 ledger — six rows whose recorded trigger has since been met are marked landed: P50-06-R5's library spelling, P50-07-R1's owning-type use, P50-07-R4's Map/Set destructors, P50-08-R4's runtime abort entry point (`allocator.abort_fatal` over `tn_default_abort`), P50-08-R8's I1-skeleton reconciliation, and P50-09-R4's concrete buffers with their trusted `commit`; only each row's surviving remainder stays, and no code or normative rule changed); rev 69 (`alloc.encoding`'s module placement lands — the owning codec-adapter module of the `core` → `alloc` → `std` graph resolves, so the §6.3.1 home is real; the adapter surface itself (`Decoder<R, C>`/`Encoder<W, C>`, the built-in codecs, the fluent extensions) stays Phase 51 51C work (P50-09-R2), and the module carries no exports yet; the codec protocols and their allocation-free step engines are what the adapters will drive, both backends `33210433`); spec rev 68 (the rest of I5 lands — `core.io.copy_into` (the allocation-free transfer primitive, with its `CopyIntoError` two-arm shape), `alloc.io`'s read-side pack `read_buf`/`read_at_buf`/`write_at_buf` (trusted region handoffs that commit exactly the reported count), `read_all` (`ReadAllError<E>` adds the invalid-UTF-8 arm), and `copy_to` (the limit-bounded buffered transfer); a compiler defect is fixed too — the aggregate-instantiation registry was not closed over the types MIR monomorphization mints, so a generic body's nested `ReadToEndError<E>` reached the C backend unregistered (**E0701**), and `ty::register_new_instances` now closes it at the end of each lowering round; both backends `52542`/`0227830022433`/`343121`); spec rev 67 (the owned read-side completion helper `read_to_end` lands in `alloc.io` with `ReadToEndError<E>` and the §6.3.3 shape realized — a `Limited` cap is refused as `LimitExceeded`, never a silent truncation, a provider failure keeps its own domain, and v1 appends each accepted byte with `try_push` (the chunk append is P51-11-R3); both backends `3175`; recorded, not fixed: `ty::is_copy` calls `Slice<T>` not-copy while the structural `Copyable` derivation calls it copyable, so a view local cannot be passed by value twice — owner Phase 01/54); rev 66 (`RangeFull` is nameable and zero-sized, completing the range family's nameability (`43`); the `core.range` declarations remain the §2.5 divergence); rev 65 (a package declares its layer — the optional `package.tn.json` `layer` key (Phase 44 rev 12) wins over the name-derived convention and an unknown value is `E4401`); rev 64 (the §3.3 range endpoint members — `r.start`/`r.end` resolve per form, a form missing the endpoint is `E0302`, and the C backend names the aggregate's fields `.start`/`.end`); rev 63 (the six range forms are exact, nameable types and a stored `start..` materializes the element domain maximum; a pre-existing LLVM range-length `trunc` defect is fixed); rev 62 (an interface bound's arguments are compared — `Counter implements Iterator<u8>` no longer satisfies `I: Iterator<i32>`, and `E2201` names the bound's arguments); rev 61 (the `E5002` capability closure covers `extern(C)` globals as well as functions; `E5003` still has no import-time-work trigger); rev 60 (the range bound descriptors are distinct types (`E2401`), a range bound on a slice is the allocation-free sub-view, and the index operand must be an integer); rev 59 (**P50-I3-R1**'s field-path receiver — `self.ptr.cast<U>()` — so **I3** is **Done**; the `Array<T,N>`/`Slice<T>` implementer half is recorded as a roadblock (§3.5: **E0202**/**E0002**) rather than invented); rev 58 (the §3.4 adapter pack `core.iter.IteratorMethods` is declared — `map`/`filter`/`fold`/`enumerate`/`take`/`skip`, with `fold`/`filter` routed through direct helpers); rev 57 (an interface value type carries its arguments — the argument half of **P50-I4-R2** closes); rev 56: the itable half of **P50-I4-R2** lands — an implementer whose `implements` block is at its own declaration parameters gets one interface table and its trampolines per concrete instantiation (named with the receiver's substitution, looked up the same way at the construction site, with the trampolines' types taken from the instance body and an instance body seeded for every interface method at that instantiation, whose substituted signature types the checker registers), so an extension over `Iterator<T>` runs over `alloc.array.ArrayIter<i32>` on both backends (`iter_extension_pack_generic_differential`, `3`); recorded, not fixed: the other half of P50-I4-R2 (an interface value type cannot name its arguments) still blocks the pack's lazy adapters; spec rev 55: `Slice<T>.tail(start)` lands — the safe, bounds-checked, allocation-free sub-view (a language-surface addition like `len()` at rev 49; the full `slice(start, end)` spelling stays with the `Slice<T>` work of Phase 01/54), which the `core.encoding` step engines `decode_into`/`encode_into` use to drive one codec's step loop over caller-supplied regions, stopping at `Finished` or when no progress is possible and reporting the accumulated `DecodeStep`/`EncodeStep` with the final status, exercised on both backends (`slice_tail_differential`, `23704`; `core_encoding_engine_differential`, `33113121`); recorded, not fixed: the §3.4 adapter pack over a *generic* implementer still needs a per-instantiation itable (the itable half of **P50-I4-R2**, **E0803**) — both backends skip every `impl_receiver_params` implementer when emitting itables; spec rev 54: the §3.4 adapter pack's body blocker is fixed — an extension on a parameterized interface receiver pattern whose body calls the receiver's own contract method used to keep the *interface's* parameter (a different `DefId` from the block's `T`, so the instance substitution missed it and codegen failed with **E0801** `cannot generate LLVM for type T`); while checking an extension method whose receiver pattern is an interface, the checker now takes the pattern's arguments as the receiver's own and the interface-value call path reads the contract's parameter/result types and `Self` through them, so `extension<T> ... for Iterator<T>` with a body driving `next()` lowers on both backends (`iter_extension_pack_differential`, `3`); recorded, not fixed: the same extension over a *generic* implementer (`ArrayIter<i32>`) still fails with **E0803** (no per-instantiation itable — **P50-I4-R2**), so a pack over the library's generic cursors waits on that residual; spec rev 53: the §6.3.1 buffered adapters land — `BufReader<R: io.Reader<E>, E>` (refills an owned, zero-filled buffer from a partial inner reader, serves short reads, loops `read_vectored`) and `BufWriter<W: io.Writer<E>, E>` (coalesces small writes, bypasses the buffer for a payload at least as large as it, flushes with `write_all`), each with `new(inner, capacity)`, exercised on both backends (`alloc_io_buffered_differential`, `2102340044`); recorded v1 assumptions: the reader zero-fills its storage (a `Reader<E>` accepts only an initialized `write Slice<u8>`), the writer's domain carries `WriteAllError<E>`, and neither flushes on drop (Phase 51 owns that policy); remaining for I5: `read_buf`/`read_at_buf` (the Phase 51 51C provider hook), `read_to_end`/`read_all`, `copy_to`, and `alloc.encoding`'s adapters; spec rev 52: a by-reference projected place is bound by reference — a `write` argument that is a field path (`x.a`, `x.a.b`) was lowered as a value so the callee's by-reference parameter received the address of a copy (`w.data.push(1)` left the field unchanged, `f(w.data)` could not mutate the field), while a bare local and a write *binding* of the projected place already worked; MIR's `lower_arg` now mints a write-access temp holding the projection's address through `Rvalue::AccessRef` and registers it as an access region (which the backends consult for indirectness), across all three call arms, exercised on both backends (`projected_place_by_ref_differential`, `4613`), and `alloc.io`'s `IoByteBuffer::with_capacity` drops the workaround; spec rev 51: `alloc.io` lands — `IoBuffer`/`IoBufferMut`, the opaque `IoWriteRegion` with its trusted `as_raw_parts`/`commit` (advancing the backing `Array<u8>`'s initialized-length field through the projected `address_of` of Phase 40 rev 7), the `ReadBuffer`/`WriteBuffer` progress and error structs, the concrete `Array<u8>`-backed `IoByteBuffer`, and the `write_buf` owned-buffer completion, exercised on both backends (`803733`); recorded, not fixed: a `write self` method called on a field place mutates a copy; remaining for I5: `read_buf`/`read_at_buf` (the Phase 51 51C provider handoff), `BufReader`/`BufWriter`, `read_to_end`/`read_all`, `copy_to`, and `alloc.encoding`'s adapters; spec rev 50: the §6.3.3 completion algorithms land — `read_exact`, `write_all`, `read_at_exact` and `write_at_all` are declared in `core.io` and exercised on both backends (`core_io_completion_differential`, `42423342231316`), driving a partially-completing provider to completion through a bounded sub-view built from the projected `address_of` of the caller's buffer (**Phase 40 rev 7**); the operator form `x[i] = v` now lowers to the shared bounds-checked `IndexSet` store for a `Slice<T>`/`RawColumn<T>` base; three compiler defects fixed — a bound could not reference a sibling parameter declared later (`<R: Reader<E>, E>` was **E0202**), the operator index store was dropped by MIR, and the generic-instance registry did not look through a `Result`/tuple payload (an enum behind a `Result` return type reached the C backend unregistered, **E0701**); `copy_into`'s shape stays residual P50-09-R2; spec rev 49:`Slice<T>.len()` lands — a slice view reports its element count as `usize` (the length half of the `{ ptr, len }` view; the checker records the member and the lowering extracts the field, with the C back end naming it `len`), recorded as a language-surface addition since the corpus declares no `Slice<T>` members, which the §6.3.3 completion algorithms need for a caller-supplied borrowed buffer; still missing for the algorithms is advancing into a buffer (a sub-slice or offset spelling); spec rev 48: bound-carried interface type arguments substitute — a parameter bound arguments (`R: ReadAt<E>`) are recorded and the bound-call path reads the contract signatures through them, so a generic over such a bound instantiates with the explicit spelling (`probe<Store, IoError>(s, 0)`, both backends); remaining for §6.3.3: inferred instantiation of a bound-carried parameter and a `Slice<T>` length accessor (`copy_into` error shape stays P50-09-R2), and the §3.4 adapter pack receiver-pattern instance path is unaffected; spec rev 47: records that §6.3.3's completion algorithms are blocked by monomorphization rather than by their surface — `read_at_exact<R: ReadAt<E>, E>` parses and type-checks with `E` inferred from the receiver's implemented interface arguments, but the inferred call references an instance with no emitted body and the explicit call fails codegen with **E0801** `cannot generate LLVM for type `T``; the same missing mechanism (applying a bound's or receiver pattern's interface type arguments through the instance body) blocks the §3.4 adapter pack, so one fix covers both; `copy_into`'s error shape remains residual P50-09-R2; spec rev 46: the unit value `()` lands — the empty tuple literal is the unit type, so `Ok(())` spells a unit-payload success and §6.3's `Flush<IoError>` returns it on both backends (`51224682`); the rev-43 revert is superseded by fixing the backend divergences it exposed (the C unit tuple constructor rendered as a `void` compound literal, the LLVM unit-typed operand's `void` load, and unit stringability), which unblocks §6.3.3's completion algorithms and the codec engines; spec rev 45: `Reader<E>`/`Writer<E>` land, so `core.io` carries the full §6.3.2 borrowed-byte protocol surface — the required methods are spelled `read_bytes`/`write_bytes` because the spec's `read`/`write` are the reserved receiver-access qualifiers (a raw-identifier lexer escape or a Phase 51 spelling decision would let the spec's names be used), the `*_vectored` names are kept and the interface defaults remain required members; exercised on both backends (`core_io_reader_writer_differential`, `271511`); spec rev 44: `core.encoding` lands — the domain markers, the codec interfaces, the step/status types, and the canonical `DecodeError`/`EncodeError` (with the spec's `final` parameter spelling), exercised by a concrete `DecodeCodec<DecodeError, Bytes>` on both backends (`core_encoding_codec_differential`, `3281`); `core.io`'s `IoError` is corrected to the spec's three fieldless variants and `ReadExactError`/`WriteAllError`/`ReadAtExactError`/`WriteAtAllError` are declared; the resolver now lets two enums in one module share a variant name (first binding stands, qualified access unambiguous), which §6.3's error pair needs; the codec engines and completion algorithms remain blocked on the `alloc.encoding` wrappers, `Reader`/`Writer`, and the unit-payload success spelling; spec rev 43: a unit-payload `Ok` still has no source spelling — typing the empty tuple `()` as the unit value was attempted and reverted in the same turn because it regressed the both-backend differential suite from 323 passing to 57 failures (`backends disagree`), so the fix belongs to a language-level unit-value decision; the rev-41/42 `Result<void, E>` representation work (aggregate member, C local, constructor, trace) is unchanged and green; spec rev 42: `Result<void, E>` works on both backends — the C backend declares a unit-typed local as an unused placeholder byte instead of skipping it, so a `match` binding of a unit payload no longer names an undeclared identifier (`result_void_payload_differential`, both backends; the full 323-test differential suite passes), leaving only the absent source spelling for a unit-payload success; spec rev 41: `Result<void, E>` is representable — a unit payload is materialised as an unused byte in the LLVM aggregate, the C declaration and constructor, and the trace walkers, which makes the §6.3 `Flush<E>` signature legal and exercised (`51224781` on LLVM); the C backend cannot yet bind a unit payload in a `match`, and a unit-payload `Ok` has no source spelling; spec rev 40: the `core.io` protocol declarations land — `ByteLimit`, the canonical `IoError`, and `ReadAt<E>`/`WriteAt<E>`/`Flush<E>`, registered as an embedded module and driven on a concrete receiver, with the remaining hosted-boundary work recorded: `Reader<E>`/`Writer<E>` need a spelling escape for their reserved `read`/`write` method names, the `*_vectored` defaults are required members pending the generic-interface default-body codegen path, `Result<void, E>` needs a unit-payload representation, and dynamic parameterized-interface values are the recorded P50-I4-R2 residual; spec rev 39: a parameterized interface receiver pattern matches — `ExtensionBlock` retains the pattern's type arguments and `match_extension_receiver` binds the block generics from the receiver's recorded implemented-interface arguments (so `extension<T> IteratorMethods for Iterator<T>` applies to `ArrayIter<i32>`); the monomorphized extension body still carries the block generic (**E0801**), which is what keeps the §3.4 pack undeclared; spec rev 38: interface receiver-pattern extensions land — an `extension` on an interface pattern applies to a concrete implementer (candidate discovery through the receiver's implemented interfaces, the matcher's interface case, and the interface-value receiver coercion), so the §3.4 adapter pack's activation mechanism works for non-parameterized patterns; the parameterized `Iterator<T>` pattern still needs its arguments retained and unified; spec rev 37: the scalar `Comparable` half lands, completing the I2 row's primitive `Equatable`/`Hashable`/`Comparable` set — `bool` orders `false < true`, `char`/integers order by the built-in `<`/`>`, and floats do the same (a `NaN` operand compares `Equal`), with the `Array<T,N>`/`Slice<T>` implementer targets remaining; spec rev 36: the standard-library declaration-import path is fixed — `import <stdlib module>.<Decl>` now resolves like an ordinary declaration import (previously **E4301**), so `core.iter.IteratorMethods` and any standard-library declaration are reachable by name, with the pack members remaining blocked on interface receiver patterns; spec rev 35: the string half of the §3.5 implementer set lands — `String` and `StringSlice` conform to `Equatable`/`Hashable` byte-wise (`view_bytes_equal` + `Hasher::write_bytes`), so an owning string and its view agree on `equals` and `hash` and `String` is a `Map` key, with the `Array<T,N>`/`Slice<T>` half and the instantiation-time predicate diagnostic recorded as remaining; spec rev 34: `Set<T>` lands, so §5.8's v1 collection set is complete — both `Map<K, V>` and `Set<T>` over the scalar `Hashable` set with contiguous slots through the stored capability, growth with the Phase 37 move glue, explicit drops for a replaced/removed entry, the borrowed cursors, and the §5.1 constructor split; the linear-scan index is the recorded v1 simplification; spec rev 33: `Map<K, V>` lands the `alloc.collections` v1 surface over the scalar `Hashable` set — contiguous `MapEntry<K, V>` storage through the stored capability, growth with the Phase 37 move glue, explicit drops for a replaced/removed entry, and the borrowed `iter`/`keys`/`values` cursors, with `Set<T>` remaining the declaration skeleton and the linear-scan index recorded; spec rev 32: the v1 scalar implementer set is declared (`core.cmp` `Equatable` + `core.hash` `Hashable` for the primitive scalars, `char` `Equatable`-only), so a `Map<i32, V>`/`Set<i32>` key type conforms per §5.8, and the bound-call argument coercion is fixed; spec rev 31: the primitive implementer receiver path is fixed: a concrete value receiver on a scalar — including an unannotated numeric literal, defaulted to `i32`/`f64` before lookup — and a `T: I` static bound both resolve, and both itable trampolines carry the receiver as the scalar rather than a nominal struct; recorded in the CHANGELOG with its evidence; no normative rule change; spec rev 30: `Array<T>` `try_resize`/`resize` with `T.Copyable` and transactional growth; spec rev 29: `Array` lifecycle verified; spec rev 28: **I4-J** lands the §5.5 dynamic owning `Array<T>` core (typed element storage, relocation-safe growth through the stored capability, `slice`/`pop`/`clear`/`reserve`, destructor), with the container destructor defect closed by the 2026-09-28 compiler follow-up; the `Optional` struct payload in `some(v)` is typed by the Phase 03/46 compiler follow-up; spec rev 27: **I4-I** lands the §5.6 `StringSlice -> String` conversion (`to_string`/`try_to_string`), and the C-backend itable trampoline passes a `write`-access interface parameter by reference; 2026-09-28 compiler follow-up closes projected access binding and dynamic default-method itable defects (Phase 06/11 local write-through handles also landed); spec rev 26: **I4-H** lands the owning §5.6 `String` — a byte buffer with its stored erased capability, the four constructors, byte-preserving growth through the same capability, `as_slice`, and drop through the originating capability; two compiler defects were recorded at rev 26 and closed by the compiler follow-up (a projection-dropping `read`/`write` binding; a null itable slot for a dynamic interface default-method call); spec rev 25: **P50-07-R2** lands — the runtime-backed `DefaultAllocator`, the `reallocate` default method, the abort entry point, the infallible `Layout.of<T>()`, and the `UniquePtr` constructor family; spec rev 24: the explicit-capability constructor `UniquePtr<T>.try_with_allocator` landed (P50-I4-R3 closed; the module-qualified receiver instantiates transitively, Phase 22 rev 7); spec rev 23: the I4-E owning-value lifecycle landed — `core.ops.Drop` (implement it ⇒ `NeedsDrop`, not `Copyable`) and the `UniquePtr<T>` destructor (pointee drop glue once, then `deallocate` through the stored capability), with the real `T.drop_range` (Phase 41 rev 7), MIR destructor-glue instances, and two compiler defect fixes (the aggregate drop-obligation rule; the silently dropped void dynamic call); spec rev 22: the I4-D `UniquePtr<T>` slice landed — `alloc.unique` declares the owning type with the P50-07-R1 untraced `AllocatorHandle` and the §4.3 `Deref`/`DerefWrite`/`AsPtr` protocols, on the new `Type<T> implements I<T>` per-instantiation monomorphization (no grammar/diagnostic change); dynamic use and structural-protocol loops are residual P50-I4-R1/R2; spec rev 21: P50-07-R1 allocator handle extraction landed; spec rev 20: P50-07-R1's erased-capability mechanism decided — the opaque untraced `data`+`itable` handle (§5.1), leaving the interface-value decomposition and the owning-type declarations; spec rev 19: P50-I3-R2 landed — `core.mem` `swap`/`replace` with frozen signatures and the `where T.Movable` bound (E4201 on a `@fixed_address` instantiation), with both-backend differentials; spec rev 18: P50-I3-R1 landed — the ordinary `Ptr<T>.cast<U>()` (address-preserving, no new authority; binding receivers, both-backend tests); spec rev 17: I4-C landed — the allocation-free §5.6 `StringSlice` surface in `alloc.string` (`from_utf8` validation with `Utf8Error`; `len`/`is_empty`/`as_bytes` via `StringSliceAccess`), leaving the owning `String` half and the smart pointers on P50-07-R1/R2; spec rev 16: P50-I3-R1/R2 own ordinary pointer cast and `swap`/`replace`; return-access landed at Phase 41 rev 8 (`Rc`/`Arc` `get_mut`/`deref`/`allocator` landed with it); spec rev 15: the §5.1 `Layout` construction surface is complete (`Layout.new`/`of<T>`/`array<T>`, the latter two via member-form explicit type arguments — Phase 22 rev 6) and `size_of`/`align_of` are `usize`; spec rev 14: the free-function explicit-type-argument form (`size_of<T>()`) works (Phase 22 rev 5), so `Layout.of`/`array` are blocked only by the member form; spec rev 13: I4-B now uses the spec spelling `Layout.new` (an associated function, Phase 48 rev 9); spec rev 12: I4-B landed — the `alloc.allocator` free function `layout_new(size, align) -> Result<Layout, AllocError>` (§5.1: `InvalidLayout` for a zero or non-power-of-two `align`, zero `size` valid), with a both-backend differential; the `Layout.new`/`of`/`array` spellings await associated functions (Phase 24) and explicit-type-argument generic calls. spec rev 11: I4-A owning-storage declaration slice landed — the `alloc.allocator` capability surface (§5.1: `Layout` in the Phase 40 §3 `usize` shape, the `AllocError` enum, the object-safe `Allocator`/`ThreadSafeAllocator` interfaces, `DefaultAllocator`) plus the P50-08-R8 skeleton reconciliation (`ArcWeak<T>`; v1 `Map`/`Set` replacing the deferred `Deque<T>`), with capability/v1-name/deferred-collection fixtures; remaining `Layout.of`/`new`/`array`, the `reallocate` default body, `DefaultAllocator`'s runtime conformance (P50-07-R2), and the smart-pointer/collection mechanisms. spec rev 10: I3 memory foundations landed — the `core.ops` `Deref`/`DerefWrite`/`AsPtr` declarations (§4.3) with target-uniqueness enforcement (**E2403**), the `Ptr<T>`/`NonNull<T>` `is_null`/address/comparison surface, the statically-null `NonNull<T>` rejection (**E4004**), and the 50-R3 no-subtype rule (**E5006**), with pointer/deref fixtures and both-backend `is_null` and `write self` differentials; remaining `Ptr<T>.cast<U>` and the `core.mem` `swap`/`replace` helpers. spec rev 9: I2 remainder landed — the `core.hash` `Hashable`/`Hasher`/`DefaultHasher` protocol (§3.5, `Slice<T>` now nameable) and the §3.3 range bound-descriptor rule (a start-less range is E2401), with build-and-run differentials for the hash law and range endpoints; remaining the `Range` kind migration/library declarations and the v1 primitive `Hashable` set. spec rev 8: resolves the **P50-09** OPEN decision — `core.io`/`core.encoding` own the allocation-free borrowed protocols (`Reader<E>`/`Writer<E>`/`ReadAt<E>`/`WriteAt<E>`/`Flush<E>`, `ByteLimit`, completion algorithms) and codec protocols (`DecodeCodec<E,D>`/`EncodeCodec<E,D>`); `alloc.io`/`alloc.encoding` own the owning wrappers (`IoBuffer`/`IoBufferMut`/`IoWriteRegion`, owned-buffer completion, `BufReader`/`BufWriter`, `read_to_end`, `copy_to`, `Decoder`/`Encoder`); `std` providers consume, never fork, the surface; associated errors use the interface-type-parameter spelling with canonical `IoError`/`DecodeError`/`EncodeError` composed only via `Result.map_error`; residual **P50-09-R1…R6**; **no OPEN decision remains**; no frozen-phase edit, no new diagnostic code. spec rev 7: I2 values/protocols increment landed (partial) — `core.cmp` `Equatable`/`Comparable` (§3.2) with E2501/E2505, prelude activation of `Ordering`/`Iterator`, `Self`-typed-parameter conformance + object-safety (E2506), and the `Iterator<T>` reconciliation (P50-06-R5); remaining `Range` (§3.3) and `core.hash` (§3.5). spec rev 6: resolves the **P50-07** OPEN decision — exact `Allocator`/`ThreadSafeAllocator`/`DefaultAllocator` + `Layout`/`AllocError` surface (`Layout`'s shape is Phase 40 §3; its aggregate is the frozen Phase-41 deferral not implemented in Phase 40, supplied by `alloc.allocator`), a runtime-carried non-owning allocator capability stored in the owning value with a provenance truth table, a `try_*` fallible vs infallible-abort OOM boundary with partial-construction cleanup, owning handles not `Copyable` with explicit `clone` and uniqueness-gated `get_mut`, and `Rc`/`Arc` thread conditions (`Arc` requires `ThreadSafeAllocator`); residual **P50-07-R1…R6**; P50-09 is the only remaining OPEN decision; no frozen-phase edit, no new diagnostic code. spec rev 5: I1 remainder landed — E5004 prelude activation (fixed prelude + the single `Result.map_error` exemption + the prelude-member check), E5005 target availability (freestanding `std.*` rejection; Phase 47 E4714 reuse), E5002 capability closure for `extern(C)`/`import c`, and package-level layer assignment in the transitive E5001 scan; remaining `Ordering`/`Iterator` prelude activation (I2/P50-06-R5), a per-package `layer` field, named-extension import from reserved `std`, and the full E5002 model. spec rev 4: resolves the **P50-08** OPEN decision — `StringSlice` is the single canonical validated-UTF-8 view name (`StringView` undefined), `Weak<T>`/`ArcWeak<T>` weak companions, v1 collections `Map`/`Set` (`Deque` and other collections explicitly deferred), exact `Hashable`/`Hasher`/`DefaultHasher` declarations in `core.hash` (**closing P50-06-R3**), interior mutability a v1 non-goal, formatting = the frozen interpolation/`print` surface, and `panic` aborts without unwinding; residual P50-08-R1…R9; no frozen-phase edit, no new diagnostic code. spec rev 3: I1 landed — `core`/`alloc`/`std` layer model, E5001 enforcement (direct/transitive, before codegen), layer-clean skeleton (Design §32), E4313 reserved-root extension (Phase 43 rev 9); E5002/E5004/E5005 + package-level layer assignment remain. rev 2: P50-06 resolved — fixed prelude `Result`/`Ordering`/`Iterator` + the single `Result.map_error` exemption; exact `Equatable`/`Comparable` and no operator overloading in v1; `Deref<T>`/`DerefWrite<T>`/`AsPtr<T>` generic-parameter spelling with target-uniqueness; full `Range` family + Phase 01 sugar + no-silent-wraparound; residual P50-06-R1…R5; P50-07/09 remain OPEN) (spec rev 92: A50-layers-prelude-01: extern(native) is not E5002) (spec rev 93: `core.default`) |
| 51 | OS, Filesystem, I/O & Process Library | 50,47,49,48,24,37,40,42,43,44,45,46 | — | Partial (rev 91 CLI, watch and client TLS, rev 90 child lifetimes and EOF, rev 89 permissions and typed inputs, rev 88 async processes and signals, rev 87 structured subprocesses, rev 86: transport input probe; TLS companion rev 8 adds OCSP stapling; rev 7 adds required local CRLs; rev 6 adds SNI routing and atomic configuration publication; rev 5 adds opt-in platform trust anchors; rev 4 adds an explicit per-handshake wall clock; rev 3 adds IP certificate references; rev 85: DNS over HTTPS; rev 84: authenticated DNS over TLS; rev 83: Windows TCP Fast Open; rev 82: internationalized DNS names; rev 81: TCP Fast Open; rev 80: advanced TCP settings; rev 79: UDP packet information; rev 78: opt-in port sharing; rev 77: source-specific multicast; rev 76: multicast option queries; rev 75: connected UDP; rev 74: TCP option getters; rev 73: explicit DNS options; rev 72: §2.26 item 8, raw IP sockets; rev 71: §2.25, passing connected sockets; rev 70: §2.25, Unix-domain streams; rev 69: §2.28, asynchronous Happy Eyeballs; rev 68: §2.28, TCP candidate racing; rev 67: §2.26 items 6 and 7, unicast IP and TCP keepalive; rev 66: §2.26 item 5, UDP multicast; rev 65: §2.26 item 4, socket buffers and UDP broadcast; rev 64 (2026-12-04, implemented by Phase 58 rev 2: §2.9 item 5, the wall clock is an ambient read); rev 63 (2026-12-04, implemented: §2.48, `std.os.unix` and `DirUnix.open_with_permissions`); rev62 (2026-12-04, implemented/Windows+Linux verified: §2.47 explicit cancellable DNS via c-ares; existing resolve* preserved; complete gate/evidence in docs/status/net-dns-cancellation.md); rev 61 (2026-12-04, implemented/Windows verified: §2.46, `Dir.hard_link`); rev 60 (2026-12-04, implemented/Windows verified: §2.45, `File.lock`/`try_lock`/`unlock` whole-file locks); rev 59 (2026-12-04, implemented/Windows verified: §2.44, `Dir.set_times` and `Metadata.accessed_ns`); rev 58 (2026-12-04, implemented/Windows verified: §2.43, `replace`, `Dir.sync`, `create_temp`, `write_file_atomic`); rev 57 (2026-12-04, implemented/Windows verified: §2.42, `create_dir_all`, `remove_all`, `copy_file`); rev 56 (2026-12-04, implemented/Windows verified: §2.41, `File.flush` no longer syncs; `File.sync_all`/`sync_data`); rev55 std.net async/events implemented and Windows/Linux O0/O2 GC/no-GC verified; complete prepared-provider Windows gate passed; evidence docs/status/net-async-events.md; rev 54 (2026-12-03, implemented/Windows verified: §2.39, close errors of `write_file` and `Watcher.close`); rev 53 (2026-12-02, implemented and Windows/Linux verified: §2.38, `AsPath` for the `std.fs` path parameters); rev 52 (2026-12-02, implemented and Windows/Linux verified: §2.37, `Mode` and the consolidated directory surface); rev 51 (2026-12-01, implemented and Windows/Linux verified: §2.36, directory watching); rev 50 (2026-12-01, implemented and Windows/Linux verified: §2.35, signals); rev 49 (2026-11-30, implemented and Windows/Linux verified: §2.34, unnamed pipes); rev 48 (2026-11-30, implemented and Windows/Linux verified: §2.33, directory walk); rev 47: TLS client/server implemented and Windows/Linux validated; application verification time retained; rev 46 (2026-11-29, implemented and Windows/Linux verified: §2.31, entry kinds, permissions and symbolic links; link creation success verified on Linux only); rev 45 (Transport/authority implemented/Windows+Linux verified; full-run limits in delivery); rev 44 (2026-11-29, listener deadline/token contract reconciled; no implementation change); rev 43 (2026-11-29, implemented/Windows+Linux validated: N3 UDP/options, N4 carrier split/graceful close and N5 bounded DNS; full gates pass); rev 39 (2026-11-29, implemented: §2.25, `std.net` TCP); rev 38 (2026-11-29, §2.24, the runtime fragment of a standard-library module); rev 37 (2026-11-29, implemented: §2.23, `core.cancellation.CancelToken`, `Deadline.never`, `wait_cancellable` and `output_cancellable`); rev 36 (2026-11-29, implemented: §2.22, `Deadline`, `ChildProcess.wait_until` and `Command.output_until`); rev 35 (2026-11-25, implemented: §2.21 item 2, the executable's directory as the fallback base); rev 34 (2026-11-25, implemented: §2.21, `open_project_root`); rev 33 (2026-11-25, implemented: §2.20, cooperative termination - `request_stop`); rev 32 (2026-11-25, implemented: §2.19, a file-backed `Stdio` - `Command.stdin_file`/`stdout_file`/`stderr_file`); rev 31 (2026-11-25, implemented: §2.18, the exact environment - `args_os`, `var_os`, `vars_os`, `current_dir_os` as `Path`, raw bytes on POSIX and WTF-8 on Windows); rev 30 (2026-11-24, implemented: §2.17 item 9, `ProcessLifetimePolicy.ManagedGroup` - a Windows Job Object or a POSIX process group torn down by `force_stop`, `stop`, the `output()` limit and, after the direct child is reaped, by `wait`/`run`/`output()`; not a sandbox); rev 29 (2026-11-24, implemented: §2.17 item 8, `Command.run` - the structured form, the child is reaped when the body returns - plus `Stdio.Close` and `Command.env_remove`); rev 28 (2026-11-24, implemented: §2.17, the process core - `Command`, `Stdio`, `ChildProcess` with `wait`/`force_stop`/`detach` and a run-time finish obligation, `ExitStatus`, and `output()` as bounded concurrent settlement of stdout and stderr; Windows and Linux); rev 27 (2026-11-24, implemented: §2.14 item 6, `open_root` enabled on Linux after the I5 conformance suite passed there (WSL2, glibc, ext4) and failed without `O_NOFOLLOW`; three runtime defects fixed; macOS and other targets stay `Unsupported`); rev 26 (2026-11-24, implemented: §2.16, the directory operations and one-shot helpers - `create_dir`/`remove_file`/`remove_dir`/`rename`/`metadata`/`read_dir`, `read_file`/`read_to_string` with a `ByteLimit` whose failures stay distinct (P51-11-R1), `write_file`/`write_string`; Windows only); rev 25 (2026-11-24, implemented: §2.15, native-test parameters and `std.testing.TestEnv`); rev 24 (2026-11-22, implemented: §2.14, the file resources - `open_root`, `Dir`, `File` with the five I/O protocols over `OsError`, a per-component walk where `..` cannot leave the root, links never followed; Windows only); rev 23 (2026-11-22, implemented: §2.13, paths - `std.path.Path`/`PathSlice` as bytes (raw on POSIX, WTF-8 on Windows), `to_text`/`to_text_lossy`, `join`, and explicit conversions through the `core.encoding` codecs); rev 22 (2026-11-22, implemented: §2.12, the error domain - `FsError` is renamed `OsError` and its arms closed: `InvalidOptions`, `InvalidMode`, `InvalidPath`, `NotFound`, `PermissionDenied`, `AlreadyExists`, `NotADirectory`, `IsADirectory`, `DirectoryNotEmpty`, `NoSpace`, `EscapesRoot`, `Unsupported`, `Other(i32)`); rev 21 (2026-11-21, implemented: §2.11, the standard streams - `ProcessContext.stdio`, `Stdin`/`Stdout`/`Stderr` over `FsError.Other(i32)`, and a blocking read that does not stall the collector); rev 20 (2026-11-21, implemented: §2.10, `EnvironmentView` with `args`, `var`, `vars` and `current_dir` over a process-start capture; the first slice of the OS provider); rev 19 (2026-11-20, implemented: §2.9, the monotonic clock of `std.time`, `Instant`/`Duration` and `bench`; OPEN-51-T1 (the `bench` signature) is recorded as built); rev 15 closes §2.5/§5's "application code cannot bless memory": `IoWriteRegion.commit`/`as_raw_parts` and `IoBufferMut.spare_capacity` carry `@trusted_access` on the interface declaration and the implementation, so invoking `commit` outside a `trusted` provider boundary is E4009 (A51-01, RC-14, D8); rev 14: P51-19 closes — 51C-R6 (§2.8) writes the dispatch boundary (non-generic `Reader`/`Writer`/`ReadAt`/`WriteAt` methods dispatch dynamically through an interface value, while the generic owned-buffer surface stays static-only), with the neighbouring §7.3 materialization gap recorded and **E2506** refusing an interface that declares a generic method; rev 13: the ready-set audit records the specified set as landed, every remaining increment carrying no normative rule; rev 12: the inventory's write side lands (encode_all) with the extension-receiver gaps recorded; rev 11: the inventory's fluent one-shot decode_all entry lands; rev 10: the codec inventory's default constructors land, the selector's two blockers recorded; rev 9: Phase 46 rev 18 closes P51-09's grammar blocker - the contextual `.codec` value resolves - leaving the inventory's fluent extensions; Spec rev 8 (the integer width conversions are complete — see `docs/plans/CHANGELOG.md`); rev 7 (the UTF-16LE inventory entry lands — see `docs/plans/CHANGELOG.md`); rev 6 (the hex inventory entry lands — `alloc.encoding` ships `HexDecoder`/`HexEncoder`, lowercase and byte-clean (no value ever leaves `u8`): two characters per byte, strict decoding (an odd count at the end is `IncompleteInput`, a character outside the alphabet is `InvalidInput`), and a stateless encoder that fills whatever room the output region has (`alloc_encoding_hex_differential` `1254545061021142111202201`); and the inventory’s next entry, `utf16_le`, is **blocked and recorded** (§7.2): assembling a 16-bit unit from two bytes needs an integer width conversion, and the language has none — `try_cast` is same-width only (**E3003** “between different widths is not implemented”) and the `as` cast form does not parse, so a codec over 16-bit units cannot be written until Phase 52’s construction-cast slice provides width conversions); rev 5 (the built-in base64 codec pair lands — `alloc.encoding` ships `Base64Decoder`/`Base64Encoder`, the first entries of the codec inventory Design §8.2 names: the decoder is incremental (it holds the quantum in flight, so a chunk boundary inside one is fine) and strict (a byte outside the standard alphabet, a padded quantum that is not the stream’s end, a stream ending mid-quantum, and a non-zero trailing bit are all `InvalidInput`, with `IncompleteInput` for the truncated tail), and the encoder emits the padded tail from `final`, which is the §8.5 finalization obligation `Encoder.finish` carries; recorded policies: the standard alphabet only (no URL-safe variant), whitespace is not skipped, and decoding is canonical; `alloc_encoding_base64_differential` (`890121490103616141095661610211411022111201201202201610297`) covers both padding shapes, all four rejections, and the adapter driving the decoder one byte at a time; the fluent `.decode(.base64)` spelling and a `Codec.new()` constructor remain P51-09’s); rev 4 (the ready set's conformance trace lands — every rule this document specifies is now traced to the evidence that covers it (the entry rule and the authority carrier to `process_context.tn`/`entry_signature_is_validated`, the byte-I/O rules to `alloc_io_read_to_end.tn`/`alloc_io_read_buf.tn`/`core_io_protocols.tn`/`core_io_completion.tn`, owned settlement to `alloc_io_read_buf.tn`/`alloc_io_buffer.tn`, the portable options to `fs_open_options.tn`), the three rules with no surface to violate yet (provider lifetime, effect summaries, import side effects) are recorded as binding the provider increment instead of being claimed as tested, and the increment's limitations are explicit — a handle is a field-less library struct, so ordinary code can *fabricate* one and the context is zero-initialized with no capability behind it (**L1**/**L2**/**L3** in §6), which the provider increment must close); rev 3 (the 51B portable-option half lands — `std.fs` declares `FsError` (with the two arms the portable rules need: `InvalidOptions` and `InvalidMode`; the provider arms arrive with the provider increment) and `OpenOptions` with the validating `OpenOptionsMethods` extension, so the combinations Design §4.4 / freeze item 7 fixes — `truncate` and `append` require `write`, `create_new` conflicts with `truncate`, and a request with no access at all is invalid — are rejected *before* any platform open as `InvalidOptions` rather than a target errno (`fs_open_options.tn`, both backends `0011110`); the confined `FsRoot`/`Dir` operations, path encoding and the one-shot helpers remain blocked on P51-10/P51-16/P51-11-R1); rev 2 (the 51A bootstrap slice lands — `std.context.ProcessContext` plus the three authority handles (`FileSystemAuthority`/`ProcessAuthority`/`EnvironmentView`) exist as field-less library handles, a *built* program's `main` may take exactly one `ProcessContext` and the runtime hands it a zero-initialized one (the MVP grants no capability, so nothing is reachable through the handles yet), the entry signature is validated as **E5101** (a check-only run keeps accepting a parameterized `main`, which two existing directive fixtures rely on), and an older-phase C-backend gap was filled on the way: a field-less struct zero-initialized as `{0}` is invalid C, so an empty aggregate now carries a placeholder member — the closure-environment rule — and zero-initializes with `{}`; `process_context_differential` `7` and `entry_signature_is_validated` lock it); rev 1: the ready set is normative — explicit authority with no ambient provider lookup, resource-bound providers, static I/O effects, byte-only short I/O with `0` as EOF, an explicit `ByteLimit`, owned completion buffers, no import-time side effect; 51A signatures P51-08, 51B confinement P51-10/16, 51D lifetime P51-13/20, cancellation P51-12/15/17 and P51-11-R1 stay blocked with no normative rule; the fluent `.decode(.codec)` spelling needs a contextual-value surface the language lacks, so the generic constructor path is the v1 spelling) (spec rev 17: A51-06/07: decode_all loops, lint absent) (spec rev 18: `tn lint context`, A51-07) |
| 52 | Construction, Conversions & Runtime Type Operations | 3,24,25,26,28,37,38,40,46,54 | — | Partial (spec rev 4 (2026-11-15): `unknown` is implemented on LLVM - the box, the implicit boxing with E5409 and `is`/`try_cast` back; the frozen C backend keeps E0704; spec rev 1, A52-02: the adopted 52B conversions and 52C are specified; 52A, implicit numeric coercion and 52D are open) (spec rev 2: 52A/52B/52D decisions, A52-08) (spec rev 3: implicit lossless numeric conversion, P52-02) |
| 53 | Public ABI and Dynamic Libraries | 49,24,37,40,44,45,46,51,52 | — | Partial (spec rev 37 (2026-11-19, implemented: the build enforces the major bump against a baseline manifest, `--abi-baseline` / `abi_baseline`, E5314/E5315/W5314, section 2.29); rev 36: the per-target panic policy of section 2.9 is documented and tested; rev 35: file-level `@abi`; spec rev 34: I4b-2d declaration-only import; rev 33: I4b-2c automatic typed load `load<Api>`; rev 32: I2 interface parameters in public function pointers; rev 31: I2 composite signatures in public function pointers; spec rev 30: I4b-2b typed member lookup and function value from an address; spec rev 29: I3f release policies and library shutdown; spec rev 28: I3e `move`d interfaces with explicit release and leak net; spec rev 27: I4b-2a library runtime initialization; spec rev 26: I4b-1 shared libraries and the dynamic-library provider; spec rev 25: I4a descriptor, fingerprint and `tn abi`; spec rev 24: I2 public function pointers; spec rev 23: I3d host-implemented interfaces, borrowed; spec rev 22: I3c cells in interface methods, interfaces in cells; spec rev 21: I3b interface parameters; spec rev 20: I3a returned class-backed interfaces; spec rev 19: I3 specified, owned interfaces by pinning; spec rev 18: I2 `write Slice<scalar>` output buffers; spec rev 17: I2 one cell passed by pointer; spec rev 16: I2 enums inside `T?` and `Result`; spec rev 15: I2 `@repr(public, iN)` enums; spec rev 14: I2 `bool` and nested record fields; spec rev 13: I2 `@repr(public)` structs of scalars; spec rev 12: I2 flat `Result` results; spec rev 11: I2 scalar `T?`; spec rev 10: I2 `read Slice<scalar>` parameters; spec rev 9: I2 boundary thunk and `bool`; spec rev 8: I2 first slice, `extern(public) function` with `@abi`, scalar signatures, E5301-E5308; spec rev 4: 53-R4 loader descriptor, fingerprint and errors, P53-09; spec rev 3: 53-R1 identity and 53-R2 boundary values specified, P53-07/08; spec rev 1: the 53-R5 lifecycle/evolution rules — process-lifetime residency, no `unload`, explicit initialization, no hidden module init, no boundary unwind under a documented panic policy, mutable-global rejection, major-only breaking evolution — are specified; 53-R1/R2/R3/R4 stay blocked on P53-07/08/09/10 and Phase 51's loader) (spec rev 2: A53-04/07: abort is the only panic policy) (spec rev 5: ABI tooling, P53-10) (spec rev 6: public interfaces and ownership, P53-03) (spec rev 7: public function pointers and callbacks, P53-13) |
| 54 | Fixed Arrays + Const Generics | 1,3,22,30,31,35,37,40,42,43,44,45,48,49,50 | — | Partial (spec rev 17 (2026-11-20, implemented: 54-B1 - distinct owned `[T]` and `Slice<T>` view with `{ptr,len}`, the owned drop, the named/literal conversion loan and E5410, the `[T]` ABI E5308, and the no-GC level 2; G11/A54-11 closed 2026-11-20 (`accepts` -> `rejects:E0801`), corpus 2239 and `tests/no_gc` green; 54-B2 remains P54-11); spec rev 16 (2026-11-14): the repetition `[value; N]` requires `Copyable` (E5411; a bare parameter needs `where T.Copyable`) - A54-17/A54-18; spec rev 15 (2026-11-14): **P54.2.6.2 implemented** - partial aggregate construction destroys the built prefix in reverse order (A54-16, A50-owning-storage-08); spec rev 12 (A54-16, 2026-11-02): the reverse-order cleanup of a failed partial construction (P54.2.6.2) is scoped out of v1 until the language has unwinding; CHANGELOG 2026-11-02; spec rev 11, S08 (2026-10-24): `[T; N]` is canonical, `[T]` owned dynamic, `Slice<T>` view; `Array<T, N>` alias planned with 54-B2 (P54-11); spec rev 5: **E5408** is assigned to the rejected runtime-indexed element move, with the interim constant-index restriction; spec rev 4 (superseded by rev 11): `[T; N]` was **sugar for `Array<T, N>`** — the same `FixedArray(T, N)` identity with no surface storage split; the rev-3 stack/heap distinction is withdrawn; spec rev 3: stack/heap forms — withdrawn; spec rev 2: the E5401/E3506/E5406 count boundary is resolved as reserved-not-emitted plus the one-diagnostic coherence rule, and the sixteen-increment ledger records 54.1–54.5 landed; new range **E54xx (E5401–E5408, E5401 reserved)**. **Implementation (2026-10-06):** the const core (const parameters, canonical values, const-aware identity), fixed-array values (construction/literals, indexing/slicing/`len()`, ownership/drop/relocation, GC metadata), both-backend lowering with differentials, `AlignedPtr<T, N>` (§2.11, closing the Phase 40 deferral), the **symbolic-const model** (a `ConstTerm`-carrying array length; resolver/checker acceptance of `[T; N]`/`Buf<N>`; substitution through the call signature, the instance registry, field access, and the HIR/MIR per-node instance keys, so a generic body over `N` lowers end-to-end), const-parameter predicates `where N > 0` (§2.4), `when (N == …)` control (§2.10), and the **Phase 48 I3 consumer** (const-generic `extension<const N: usize>` blocks and receiver patterns) are landed. The 54-B1 `Slice<T>`-representation and 54-B2 owning-`Array` migration slices stay **blocked** on the Phase 50/S2 library contract; the runtime-indexed element-move rejection is landed (**E5408**), and the `meta function`/`T.Size` const producers need a symbolic const-expression term) (spec rev 13: A54-08: constant-index move withdrawn) (spec rev 14: alias `Array<T, N>`, A54-02) (rev 18: named-owner view calls permitted under no-GC when non-retaining; wrapped return loans preserved) |
| 55 | Structural Reflection | 1,28,35,42,43,44 | - | Done (with recorded deferrals; spec rev 18: P55-05 closes in the specification, target facts as predicate operands, not implemented; spec rev 17: **L9 closed** - an item-level `for type` accepts a type-derived domain (`.Fields`, `.Interfaces`, `.GenericArguments`, `.Elements`) after the probe resolution, each element projected back to a source spelling (E3501 when it has none), C32-C35; rev 16: **P55-04 closed** - an item set is local to its module (`export`/`internal build input` and the import of a set are E5509, C29-C31); rev 15: **I4 complete** - `build generator` is E5508 at parsing, the expansion and E4208/E4211/E4311 retired; `build input` unchanged; rev 14: **I3 complete** - `for item` over an item set's members (one body per member, `c.name`/`c.IsFunction`/`c.IsType`/`c.Type`, a callable function member, per-member `when`), E5505 lands, L12; rev 13: the item-set member list with §2.3 item 2 membership and item 4 order, so `NAME.count` obeys the rule (L10 closed); `for item` not implemented; rev 12: **I3 partial** - the `build input` item set and `NAME.count` as a `usize` const (expression, const initializer, array length, const argument; E5506 otherwise), L10/L11, `for item` not implemented; rev 11: **I2 complete** - the item-level `for type` over a bracketed list (one copy per element, every node a fresh id, the loop name replaced in type and constructor positions; E0203 collision, E5507, type-derived domains stay L9/E4314); rev 10: **I2 partial** - the item-level `when` is implemented (selected arm contributes ordinary declarations, E4202/E4210/E5507, two-phase resolve); the item-level `for type` is L9; rev 9: **P55-11 closed** - a `for field` loop over a type parameter is checked and instantiated per instantiation (`e.(f)` and `f.Type` work, budget per instance, L6, L8 retracted); rev 8: each unrolled expansion of a structural loop body is its own scope (E9000 crash and per-iteration drops fixed, `HirStmt::Block`), L8; rev 7: I1 implemented - `for field`, `e.(f)` and the handle members over a concrete domain, and the field-independent members over a type parameter; `e.(f)`/`f.Type` over a parameter wait for P55-11; I2-I4 not started; emendas A3/A4 em Phase 35 rev 11 e Phase 01 rev 19) |
| 56 | Editor Tooling (LSP v1) | 1,2,43,44,49 | - | Partial (rev 81 requested editor parity implemented/verified 2026-11-29; documented limits remain; rev 80 grouped tests/project cancellation and real Extension Host validation implemented/verified 2026-11-29; rev 79 editor parity corrections implemented/verified 2026-11-28: project-scoped hierarchy keys; rev 72 implemented 2026-11-24: source-level debugging on a native engine - W87; rev 71 implemented 2026-11-24: build/run `--trusted-report` on the analysis path - W86; rev 70 implemented 2026-11-24: per-module type-result reuse - W85; rev 69 implemented 2026-11-23: trusted report and `tn lint context` on the analysis path - W84; rev 68 implemented 2026-11-23: ABI manifest/baseline on the analysis path - W83; rev 67 implemented 2026-11-23: non-local document URIs and remote editing - W82; rev 66 implemented 2026-11-23: `Symbol` as `Arc<str>` and thread-safe shared caches - W81; rev 65 implemented 2026-11-23: `tn build`/`tn run` consume the analysis result with a shared `GenerationState` and the native-test filter - W80; rev 64 implemented 2026-11-23: the W3202 `DiagnosticTag.Deprecated` mapping - W79; rev 63 implemented 2026-11-23: persistent compilation type cache - W78; rev 62 implemented 2026-11-23: live rename options - W77; rev 61 implemented 2026-11-23: `workspaceSymbol/resolve` on `tower-lsp-server` 0.22 - W76; rev 60 implemented 2026-11-23: persistent per-source parse cache - W75; rev 59 implemented 2026-11-23: the launch-only `typednative` debug configuration - W74; rev 58 implemented 2026-11-23: one call-hierarchy index per generation - W73; rev 57 implemented 2026-11-23: per-source watched-file invalidation - W72; rev 56 implemented 2026-11-23: range-limited diagnostics - W71; rev 55 implemented 2026-11-23: coordinated pull diagnostics - W70; rev 54 implemented 2026-11-23: simultaneous multi-root analysis - W69; rev 53 implemented 2026-11-23: untitled `untitled:` buffers - W68; rev 52 implemented 2026-11-23: cooperative analysis cancellation - W67; rev 51 implemented 2026-11-23: overload-group calls in member rename/references - W66; rev 50 implemented 2026-11-23: the full workspace diagnostic scan - W65; rev 49 implemented 2026-11-23: diagnostic `codeDescription` and the `typednative-doc` explanation document - W64; rev 48 implemented 2026-11-23: the VS Code Test Explorer - W63; rev 47 implemented 2026-11-23: the E4305 cross-file visibility quick fix - W62; rev 46 implemented 2026-11-23: numeric-widening and promoted-operator inlay hints - W61; rev 45 implemented 2026-11-23: module-move import rewriting - W60; rev 44 implemented 2026-11-23: analysis progress and cancellation evidence - W59; rev 43 implemented 2026-11-23: generic angle-bracket delimiter tokens - W57; rev 42 implemented 2026-11-23: per-generation semantic-token cache - W56; rev 41 implemented 2026-11-23: deferred `codeAction/resolve` - W55; rev 40 implemented 2026-11-23: filtered watched-file events - W54; rev 39 implemented 2026-11-23: linear range-format fallback on a very large file - W53; rev 38 implemented 2026-11-23: W0302 diagnostic tag - W52; rev 37 implemented 2026-11-23: live analysis settings, command-line switches and incremental sync - W51; rev 36 implemented 2026-11-23: module-alias rename and the stdlib virtual reference - W50; rev 35 implemented 2026-11-23: semantic-token modifiers, range/delta and the missing token sources - W49; rev 34 implemented 2026-11-23: inlay access/handle/closure labels, the manifest schema, snippets, status bar, tasks, problem matchers and `executeCommand` - W48; rev 33 implemented 2026-11-22: navigation, virtual stdlib documents, hover and signature help - W46-W47; rev 32 implemented 2026-11-22: the remaining completion contexts - W44-W45; rev 31 implemented 2026-11-22: named-import export completion - W43; rev 30 implemented 2026-11-22: diagnostic note text and the whole-corpus parity sweep - W41-W42; rev 29 implemented 2026-11-22: import completion/hover and the active-file input - W40; rev 28 implemented 2026-11-22: typed-expression coverage, faithful type text, builtins and token precedence - W39; rev 27 implemented 2026-11-22: code lenses and VS Code tasks - W38; rev 26 implemented 2026-11-22: folding ranges and go to type definition - W37; rev 25 implemented 2026-11-22: native members, type receivers and attributes - W36; rev 24 implemented 2026-11-22: the packaged `.vsix` carries its runtime dependencies and is verified - W35; rev 23 implemented 2026-11-22: multi-root workspaces - W34; rev 22 implemented 2026-11-22: packaged `.vsix` with a bundled server - W33; rev 21 implemented 2026-11-22: call hierarchy - W32; rev 20 implemented 2026-11-22: pull diagnostics - W31; rev 19 implemented 2026-11-22: range formatting and `FormattingOptions` - W30; rev 18 implemented 2026-11-22: outside-root rename opt-in and shared-implementer split - W29; rev 17 implemented 2026-11-22: fuzzy/camel-case workspace-symbol ranking - W28; rev 16 implemented 2026-11-22: parameter/call-site and `for`/`match` inlay hints - W27; rev 15 implemented 2026-11-22: coarse references and access-mode highlights - W26; rev 14 implemented 2026-11-22: hover documentation, shared type text and overload candidates - W25; rev 13 implemented 2026-11-22: module-member completion - W24; rev 12 implemented 2026-11-22: rename across an interface/virtual slot - W23; rev 11 implemented 2026-11-22: method, type-alias and overload rename; slot-connected methods refused - W22; rev 10 implemented 2026-11-22: workspace symbols - W21; rev 9 implemented 2026-11-22: formatting - W20; rev 8 implemented 2026-11-22: signature help - W19; rev 7 implemented 2026-11-22: references and document highlights - W18; rev 6 implemented 2026-11-22: method completion after `.` - W17; rev 5 implemented 2026-11-22: `prepareRename` - W16; rev 4 implemented 2026-11-21: broad rename and six quick fixes - F3, W12-W15, with test-plan corrections; rev 3 specified 2026-11-21: the F3 contract; rev 2 implemented: document symbols, semantic tokens, inlay hints, completion, W8-W11; rev 1 implemented: LSP over stdio, staged analysis, overlay, diagnostics, hover, goto-definition, rename of locals/params, UTF-16 positions; `tools/lsp` + `editors/vscode`; supersedes Phase 29 §5.2; F3 landed with rev 3/rev 4; rev 5 adds `prepareRename`; rev 6 adds method completion; rev 7 adds references and document highlights; rev 8 adds signature help; rev 9 adds formatting; rev 10 adds workspace symbols; rev 11 adds method/type-alias/overload rename; rev 12 follows interface/virtual slots; rev 13 adds module-member completion; rev 14 adds hover documentation, shared type text and overload candidates; rev 15 adds coarse references and access-mode highlights; rev 16 adds parameter/call-site and `for`/`match` inlay hints; rev 17 ranks workspace symbols with a fuzzy/camel-case match; rev 18 adds the outside-root rename opt-in and the shared-implementer split; rev 19 adds range formatting and `FormattingOptions`; rev 20 adds pull diagnostics; rev 21 adds the call hierarchy; rev 22 adds the packaged `.vsix`; rev 23 adds multi-root workspaces; rev 29 adds import completion/hover and the active-file input; rev 30 preserves diagnostic note text and adds the whole-corpus parity sweep; rev 31 completes exported names after a named-import module path; rev 32 adds group/alias imports, auto-import, struct-literal fields, variants, type/attribute positions, snippets and the remaining keywords; rev 33 adds declaration/implementation, type hierarchy, selection ranges, document links, virtual standard-library documents and hover/signature-help completion; rev 34 adds inlay access/handle/closure labels and the client schema/snippets/status bar/tasks/problem matchers/`executeCommand`; rev 35 adds semantic-token modifiers, range/delta and the missing token sources; rev 36 adds module-alias rename and the standard-library virtual reference; rev 37 adds live analysis settings, the server command line and incremental sync; rev 38 tags a discarded `Result` diagnostic as unnecessary; rev 39 answers a very large partial range format with one coarse hunk; rev 40 filters watched-file events; rev 41 defers the quick-fix edit through `codeAction/resolve`; rev 42 caches semantic tokens per generation/path; rev 43 splits generic `>>` delimiters into separate tokens; rev 44 reports analysis progress and exercises request cancellation; rev 45 rewrites imports when a module file is moved; rev 46 shows an implicit numeric widening and a promoted operator result in inlay hints; rev 47 adds the E4305 cross-file visibility quick fix; rev 48 adds the VS Code Test Explorer for `@test` functions; rev 49 links a written diagnostic-code explanation through `codeDescription` and `typednative/explain`; rev 50 scans every workspace `.tn` file for `workspace/diagnostic`; rev 51 records the member selected by an overload-group call and uses it in rename/references; rev 52 cancels the running analysis cooperatively on `window/workDoneProgress/cancel`; rev 53 analyzes `untitled:` buffers as virtual projects; rev 54 analyzes every workspace folder simultaneously with one session per folder; rev 55 coordinates the related files of a project in a pull report; rev 56 adds the `typednative/diagnosticsInRange` filter) |
| 57 | Compiler Optimizations | 8,15,18,20,23,29–34,37,41,49,50,53,54 | Incremental | Partial (rev1 draft: six-family bounded implementation/evidence inventory, experimental and rejected approaches, proposed next-work gates; existing frozen contracts retained) |
| 58 | Dates and Time Zones (`std.date`) | 03,18,24,46,50,51 | — | Done (rev 4: typed JSON/TOML dates and fixed offsets, rev 3: Timestamp range one day inside Date, POSIX `/etc/timezone`, implemented; rev 2: D1-D5 implemented, Windows/Linux verified; rev 1: date-fns-style `std.date`; embedded IANA zones; ambient `now()`/`local_zone()`) |
| 59 | Unicode Text Foundations (`std.text`) | 03,45,50,58 | — | Done (rev 2: implemented, nothing promised in `meta`; rev 1: scalar conversion, iteration by scalar, one-scalar UTF-8, UCD 18.0.0 properties linked on use) |
| 60 | Text Encodings | 50, 51, 59 | — | Done (rev 1 implemented) |
| 61 | Unicode Normalization and Graphemes | 50, 59 | — | Done (rev 1 implemented) |
| 62 | Regular Expressions | 50, 59 | — | Done (rev 14 match iteration, rev 13 subroutines and recursion) |
| 63 | Archives and Cryptography | 37, 49, 50, 51, 60 | — | Done with recorded deferrals ([rev 1 draft](plans/phase-63-archive-crypto.md), [increments and release checks](status/phase-63.md)) |
| 64 | Release Readiness | 63 | — | Partial ([rev 1 draft](plans/phase-64-release-readiness.md), [distribution and I1–I10 gate](status/phase-64.md)) |
| 65 | Public Launch | 64 | — | Partial ([rev 1 draft](plans/phase-65-public-launch.md), [evidence](status/phase-65.md)) |
| 66 | Developer Experience | 65 | — | Done (P2 deferred pending feedback) [I1–I13](plans/phase-66-developer-experience.md) |
| 67 | Self-contained native toolchain | 66 | — | Done (with recorded deferrals) ([I1 prototypes, I2 native driver selection and I3 Windows GNU ABI, I4 Windows GNU package validated on Server Core, I5 Linux glibc and musl, I6 precompiled native companions, I7 SDK integration, I8 native component deduplication, I9 native SDK manager, I10 clean SDK gates](plans/phase-67-native-toolchain.md), [measurements](status/phase-67.md)) |
| 68 | Standalone SDK and first run | 65,66,67 | — | Done (local gates only) [Distribution, signed installation and first run](plans/phase-68-distribution.md) |
| 69 | First use | 68 | — | Done (local gates only) [Windows setup, offline verification and optional VS Code integration](plans/phase-69-first-use.md) |
| 70 | v0.0.2 release qualification | 68,69 | — | Partial (I1–I2 complete, I3 local tests passed, requalification and I4–I6 pending) [I1–I6](plans/phase-70-release-qualification.md) |
| — | *Project:* Archetype ECS reference library (library-only) | 41 | — | Not started |
| — | *Project:* Self-Hosted Compiler Prototype (validation) | S1–S6, 42 | — | Not started |

### 2.1a Dedicated compiler optimization workstream

[Phase57](plans/phase-57-compiler-optimizations.md) centralizes general compiler
optimization follow-up: O1 bounds, O2 effects, O3 vectorization, O4 aggregate
construction/copies, O5 native values and O6 small calls. The
[implementation/evidence map and proposed next steps](status/phase-57.md)
preserve experiment modes and negative results. Existing owning-phase contracts
and the library-only ECS boundary remain. This is a cross-cutting workstream,
not a pipeline pass, and the six initial increments do not exhaust all six areas.

Parallel **Self-Hosting track** (not phase-numbered; may progress alongside 35–42):

| Track | Name | Depends on | Status |
|---|---|---|---|
| S1 | Modules / Packages | 2 | Done (module + package halves; rev 12 adds the optional manifest `layer` key (a package declares its Phase 50 §2.1 layer; E4401 for an unknown value); rev 11 consumes the finalized namespace-root table in Phase 43 discovery and writes `tn.lock`; remaining executor-level deferrals per Phase 44 banner) |
| S2 | Dynamic Collections (`Vec`/`Map`/`Set`/`StringBuilder`/`ByteBuffer`) | 22, 41, 50 (v1 collections/codec surfaces landed; spec rev 78) | Partial — S2.1 (allocator) and `Array`/`String`/`Map`/`Set` delivered; S2.2 (`RawColumn`) and the Phase 54 54-B2 migration pending |
| S3 | Full Pattern Matching (`match` expr, guards, exhaustiveness, `for` patterns) | 3, 4, 42 | Partial — deepening via Phase 46 |
| S4 | FFI / OS Interop (`extern "C"`, filesystem, process, env, linkage) | 40 | Partial - tracking Phase 49 (49A core slice + native key + foreign globals + link-time E4904 + @repr(iN/uN) enums + fn-ptr values + 49B/49D libraries + translate-c/gen-c-header CLI + 49C integrated C import) |
| S5 | Compiler Runtime Utilities (arenas, index vectors, diagnostics buffers, source maps) | S2 | Not started — carried inside Phase 44 increments |
| S6 | Bootstrap Pipeline (stage0/1/2 + equivalence checks) | S1–S5, 42 | Not started |

The S2–S6 execution DAG is `docs/plans/self-hosting-s2-s6-subplan.md` (G15
planning record, 2026-09-25): per-stage nodes with dependencies, acceptance
evidence, and owners/triggers. S2's public surface was blocked on the Phase 50
OPEN decisions — P50-06 (rev 2), P50-07 (rev 6), P50-08 (rev 4) and P50-09
(rev 8) — all since resolved, the phase itself now **Done (with recorded
deferrals)** at spec rev 78; the remaining S2 blocker is the unresolved
`Vec`/`Array` name and representation plus the P50-07 implementation residuals
(**P50-07-R1/R2/R4/R6**) and the **P50-09-R1…R6** I/O residuals; S4 on the Phase 49A freeze (P49-14) and Phase 51
P51-08–P51-13; S5 is not delivered by Phase 44's build/package foundations; S6
has no stage-equivalence evidence. S2 moves from **Not started** to **Partial**:
S2.1 (allocator) and the `Array`/`String`/`Map`/`Set` surfaces are delivered;
S2.2 (`RawColumn`) and the Phase 54 54-B2 migration remain pending.

Phase statuses follow `docs/plans/README.md` (Done / Partial / Not started /
Deferred) and the per-document `Implementation status` banners.

**Status vocabulary (normalized).** `Done` · `Done (with recorded deferrals:
…)` · `Partial (increment N)` · `Not started` · `Deferred`.

**Done-on-Partial policy.** "Done" means the phase's *own* deliverables are met
(possibly with explicit recorded deferrals); it does **not** require every
dependency to be Done. Documented cases: Phase 30 (Done) depends on Phase 22
(Partial) because its const-int type arguments are a builtin special case, not
general const generics; Phases 39/40/41 (Done/with-deferrals) depend on Phase 38
(Partial). Any future const-generics work must regression-test Phase 30 and
revisit the Phase 31 `simd_load` surface and the Phase 42 staging surface — the
const-generics backlog is tracked as the link **22 → 31 → 42** and is adopted
as **Phase 54** (frozen rev 4; core implementation landed — see §4 and the
roadmap row).

```text
Critical path:
0→1→2→3→4→5→6→7→8 → 9→10→11→12→13→14→15→16→17→18→19→20 → 21/22/23
  → 24→25→26→27 → 28
  → 30→30.5→31 → 32→33 → 34
  → 35→36→37→38 → 39 → 40 → 41 → 42 → ECS validation project
  (40/41/42 done with recorded deferrals; see §2.1 for the blocked items)
  (29 tooling is deferred; see the CHANGELOG entry "Phase 29 deferred".)
  (28 partial moves may evolve independently of the 35–41 family.)
  (Self-Hosting S1–S6 is a parallel track, not on the critical path to ECS.)
```

---

## 2.1 Current status (as implemented)

Summaries below reflect the working tree; the authoritative detail is in
`docs/plans/*` and `docs/plans/CHANGELOG.md`.

**Done (implemented and tested end-to-end on both backends where applicable)**
- Full front-to-back pipeline: lexer → parser/AST → resolve → ty → HIR → MIR →
  analyses → verifier → codegen (C and LLVM).
- Ownership/liveness/access/storage/regions, `managed`/strict memory, GC +
  regions, generics (monomorphized), closures.
- Interfaces/`implements`/`extension`/overloads (24), classes with reference
  semantics (25), inheritance + virtual dispatch (26), interface values +
  object safety (27) — with their documented deferrals.
- `match` statement; `for...of`/`for...in` custom protocols.
- **Vectors/matrices (30)**: `vec<T,N>`/`mat<T,R,C>`, aliases, ctors/swizzles,
  component-wise ops + broadcasting, `dot/cross/length/length_squared/normalize`,
  matrices (`transpose`, `mat*vec`, `mat*mat`, matrix-scalar), component-wise
  math built-ins.
- **Lexer `@` (30.5)**.
- **SIMD (31)**: `simd<T,N>`/`mask<N>`, lane ops, comparisons, `select`,
  `any`/`all`/`none`, `shuffle`, bounds-checked `simd_load`/`simd_store`.
- **Attributes/alignment (32, rev 2)**: generic structured attributes (path +
  positional/named args + `ConstValue`), library-defined attributes preserved by
  default (`--deny-unknown-attrs` for strict E3204); `@align`,
  `@repr(packed|column_major|row_major)`; `address_of`/`size_of`/`align_of`;
  alignment honored on stack and heap; `ty::check_size_align` authoritative.
- **Target features/FP (33)**: `--target-cpu`, `--target-feature`,
  `--target-triple`, `-O{0,1,2}` forwarded to clang, strict FP default,
  `@fast_math`.
- **Loop Analysis (34)**: natural-loop recovery + conservative vectorization
  verdict; `--emit-loops`; reductions (`reduce_add`/`min`/`max`/`and`/`or`),
  element `widen`/`narrow`, saturating `saturating_add`/`saturating_sub`,
  bounds-checked `gather`/`scatter`.
- **Type/metadata infra (35–39)**: type packs + access-qualified elements + pack
  expansion + type iteration; `TypeId`/type-name/`TypeMeta` field/interface/
  attribute queries; attribute lookup; compiler-known attributes + derived
  properties; relocation derivation + `relocate`; runtime `TypeInfo` + opt-in
  reflection; `distinct` strong types, zero-sized types, and tuple destructuring
  (39 **Done**). Several surfaces use the pre-alignment spellings — see the
  migration backlog below.
- **Trusted low-level + pinning (40)** — **Done (with recorded deferrals)**:
  `trusted` declarations (free fns + methods); `T.raw_read`/`raw_write`/
  `raw_offset`/`raw_copy`/`raw_move`/`raw_slice_from_parts`; `slice.get_unchecked`;
  `Ptr<T>`/`NonNull<T>` (`from_address`/`address`/`raw_*`/`from_ptr`/
  `from_ptr_unchecked`/`assume_aligned`); `Pinned<T>`/`pin`/`unpin`
  (`get`/`set`/`address`, E4011); `from_raw_parts`; proof obligations
  E4003–E4011; tooling `--trusted-report`/`--deny-trusted` (E4013)/
  `--trusted-budget` (E4014)/`tn lint trusted` (E4015). Deferred: `Layout`/
  `ValidHandle`/`Initialized`/`MappedMemory`, `E4009`, `E4012`, debug contract
  validation (`AlignedPtr<T,N>` landed under Phase 54 §2.11).
- **Generic storage utilities (41)** — **Done (with recorded deferrals)**:
  `TypeSet<T...>` (E4104), `RawColumn<T>` (`allocate`/`len`/`capacity`/`get`/
  `set`/`get_unchecked`/functional `push`; E4102/E4103), trusted
  `move_range`/`relocate_range` (E4101)/`drop_range`; realized as compiler
  builtins (the original S1 absence is historical; S1 has since landed).
  Deferred: `get_mut`/`write T`, in-place
  capacity growth, per-element move/drop glue (Phase 28).
- **Structural metaprogramming (42) — Layer A done; B/C substantial; gaps
  recorded:**
  - Layer A: `type predicate Name<T> = <formula>;` (restricted grammar,
    acyclic — E4204), `where` (E4201), exhaustive `when` (E4202, decided at
    monomorphization), const comparisons (`T.Size`/`T.Align`), `for type F of
    T.Fields` (E3501), interface satisfaction `T.Implements(I)` (E4203).
  - Layer B: `const NAME = …;` (E4213), `meta function` evaluated at compile
    time (locals/branches/loops/mutation, budget E4207, excluded from codegen),
    staging into array lengths (E4214) and `vec`/`mat` type arguments.
  - Layer C: `build input` capabilities (`items_with_attribute`, E4209;
    network → E4212), `build generator` declaration generation (single-pass
    driver pre-pass; E4208 budget, E4211 v1 restriction).
  - Diagnostics: E4210 for direct meta self-recursion; E4204 for predicate
    cycles.

**Partial (documented per-phase)**
- 7/8: legacy `Closure` rvalue removed; C uses scalar fallback for SIMD;
  conservative GC. **rev 4 (G01)**: composite interpolation (structs,
  tuples, fixed arrays, slices; frozen surface Phase 7 §4.8 / Phase 8
  §5.10) is implemented on both backends with byte-identical output;
  **E0313** now covers only non-stringable components and unconstrained
  generic interpolation. Scalar `f32` interpolation compiles through the
  LLVM runtime's `double` ABI, and `u64` interpolation uses unsigned
  decimal formatting in both backends. Remaining: Phase 7's §9
  acceptance audit (warning-clean + corpus-wide execution) and Phase 8's
  G02 attribute/DWARF/verification items plus its separate §9 audit. The
  §9.1 sweep records 3 type-invalid + 8 non-emittable run-pass fixtures and
  its deferrals (`FnEffects` memory/alias metadata → Phase 23, native IR
  `target-cpu` → Phase 33, masked gather/scatter → Phase 34/G09, perf
  remainder → Phase 29); the G02 attribute/DWARF/alignment/audit items
  landed in phase-08 rev 5, and corpus-wide run-pass execution evidence
  remains open. Direct `u64` literals, including `const` and global
  initializers, now retain values above `i64::MAX`; remaining nested
  constant/meta and generic range checks are tracked in G17.
- 14/17/22/23: escape/closures/generics/alias per their banners.
  **17 rev 2**: non-escaping by-reference `read`/`write` captures implemented
  (E1701 still pending). **14 rev 2**: closure-capture + heap-store escapes
  (field-sensitive escape still Phase 23).
- 24: method-overload groups in `extension` **done** (rev 3); access-tie ambiguity
  remains.
- 25: move-of-handle ownership **done** (rev 3); alias-aware handle analysis
  remains.
- 26: CHA devirtualization **done/documented** (rev 2); flow-based
  devirtualization is Phase 29; storage-policy integration is Phase 27.
- 27: itable sharing/dedup **done** (rev 2); heterogeneous interface-value
  collections **done** (rev 3); single-value `let`/assign/`return` coercion
  **done** (rev 4); class/interface handle storage integration remains.
- 34: native SIMD width **done** (rev 3); half/bfloat16 remain.
- 35/36/37/38: per their banners.

**Remaining partial work, dependency-ordered (continuation plan).** Items already
completed this cycle: **24** (method-overload groups), **25** (move-of-handle),
**26** (CHA devirtualization), **27** (itable dedup), plus Phases 3/7/8
(composite-interpolation diagnostic). Remaining, in order:
1. **Phase 17** — non-escaping by-reference `read`/`write` captures: **done**
   (rev 2; rev 4 by-reference for a `Copy` variable assigned anywhere in the
   enclosing function, A47-07); remaining is **E1701** for escaping captures of
   frame storage (unblocks 14).
2. **Phase 14** — heap/closure/global escape kinds: **done** for
   closure-capture and heap-store escapes (rev 2); `EscapeGlobal` reserved
   (no MIR form for globals yet). Field-sensitive escape/alias sets remain
   Phase 23.
3. **Phase 16** — drop elaboration + exactly-once verifier: **Done** (rev 7) for
   whole-local owned buffers/closures, MIR ownership transfer, recursive
   struct/tuple/array/Optional/Result/slice glue, and drop flags with sound
   before-`return` placement. Recorded deferrals: enum glue (blocked on P0-2
   layout) and deterministic reclamation (owned allocations still use the GC
   heap; `tn_dealloc` is a nop; Phase 28 for partial-field drops). Rev 10
   sequences the real free after Phase 54 **54-B1** (§11.6): the unified
   `Slice`/owned `[T]` representation is unspecified until then, so what may be
   freed, and when, is too; the no-op `tn_dealloc` is sound. Unblocks 36/37/38.
4. **Phase 18** — precise heap `TypeDesc`: **Done** (rev 4) — precise
   descriptors for every codegen allocation site (closure environments, string
   buffers, class objects, slice/column buffers). Recorded deferrals: precise
   stack maps + register spilling (post-MVP, out of scope per §2) and
   size-class free lists.
5. **Phase 22** — generic enum layout and generic-enum-in-generic-struct landed
   (G07 core + rev 2), as did canonical substitutions / instance dedup (rev 2):
   one concrete instantiation is one identity, layout, name, and trace/drop
   glue on both backends. Rev 3 admits only fully-substituted instances (G20)
   and lays out a generic instance's concrete fields, fixing heap slices of a
   generic struct containing a generic enum on LLVM (G19). Rev 4 probes and
   locks module-crossing instantiation and per-instance GC/drop metadata as
   already correct, and closes the parametric-slice-element leak (`[T]` in a
   generic body or generic struct field reached codegen metadata as
   `E0801`/`E0701`); metadata seeds are now concrete-only via
   `ty::layout::is_concrete` and monomorphized MIR. Phase 22 generic identity
   carries const substitutions (rev 9). The const-generic parameters this item
   once recorded as blocked are now **Phase 54** (frozen rev 4; core
   implementation landed — see the roadmap row). Remaining: the extended
   nested-generic surface. Phase 18's precise heap descriptors have landed.
6. **Phase 34** — native SIMD width: **done** (rev 3: `simd<T, native>` /
   `vec<T, native>` resolved per target). Remaining: half/bfloat16.
7. **Phase 35** — **Done** (rev 9). `T.Attributes` is available through
   `TypeMeta` attribute queries; it is not a `for type` list domain because
   attributes are not types. `T.Variants` is no longer blocked on layout
   (Phase 46 landed it); the bounded count/index queries were adopted under
   phase-46 rev 14 (`E.variant_count()` / `E.variant_index_of("Name")`), and only
   the `for type V of E.Variants` domain remains blocked on a frozen
   loop-variable denotation (owner Phase 46 follow-up with 35/42).
8. **Phase 36** — `needs_drop` refinement (needs 16): **done** (increment 3; the
   Phase 16 ownership predicate is shared from `ty`). **Phase 37/38** — shared
   `move_fn`/`drop_fn` hooks (needs 16), pointer-based `T.typeinfo()` +
   binary-inspection tests.
9. **Phase 42** — **done** (explicit `vec<T,N>(…)` ctors added in increment 15;
   rev 18 records the G10 disposition). Method `where` is no longer blocked: it
   is implemented by **Phase 48 I1-A/I1-B** (generic methods on
   `extension`/`implements`; a method-`where` failure reports **E4804** since
   I1-B). Const generics — once an open G10 item — are now **Phase 54** (frozen
   rev 4; core implementation landed). Remaining G10
   items are `T.Variants` `for type` domain (the
   bounded count/index queries landed under phase-46 rev 14; the loop-variable
   denotation remains; owner Phase 46 follow-up with 35/42), and a
   general unified query/worklist (single-pass generation suffices for v1; the
   concrete cross-generator trigger is phase-42 §13.3).

**Not started / Deferred**
- 29 tooling/optimization/MLIR (deferred; `tn fmt` + `tn test` already ship).
- **42 remainder**: general unified query/worklist (single-pass generation;
  phase-42 §13.3 gives the cross-generator/invalidation trigger) and
  `T.Variants` `for type` domain (bounded count/index queries landed under
  phase-46 rev 14; owner Phase 46 follow-up with 35/42). Method `where` is
  implemented (Phase 48 I1-A/I1-B).
- **Self-Hosting track S1–S6** (parallel).
- **Projects:** Archetype ECS reference library (`docs/projects/archetype-ecs.md`)
  and the Self-Hosted Compiler Prototype. Their documented prerequisites and
  acceptance gates remain open; see `docs/GAP_CLOSURE_PLAN.md` G15.

**Post-42 frontier (43–54).** 43/44/45 are **Done (with recorded deferrals)**, 46/47/48/49/51 are **Partial**, 50 is **Done (with recorded deferrals)**, and 53 is **Partial** (the I2 declaration surface for scalar public functions); 52 (construction casts / runtime type operations) is a Plan awaiting its Specification, and 54 (fixed arrays + const generics) is a frozen Specification (rev 4) with its core implementation landed and its library-migration half blocked on Phase 50/S2. Per-phase status and revision prose are in the roadmap table above and `docs/plans/CHANGELOG.md`.

**2026-09-17 alignment backlog (surface migration).** The frozen direction
changed the surface spellings; progress:

- **T0.3 done (2026-09-17):** `::` turbofish removed (E3510) in favour of
  type-as-receiver (`T.typeid()`, `T.type_name()`, `T.typeinfo()`, `T.has_attr(…)`);
  property-style structural facts (`T.Size`, `T.Align`, `T.Copyable`, `T.Movable`,
  `T.TriviallyRelocatable`, `T.FixedAddress`, `T.FixedAfterPin`, `T.NeedsDrop`);
  `D.distinct(x)` / `x.underlying()`; `Query<…>()` explicit-arg construction;
  value-based `typeid_of`/`type_name_of` and `@address_sensitive`/`@non_movable`
  removed (E3605).
- **T0.1 done (2026-09-17):** `if`/`while`/`match` require parentheses (E0014).
- **T0.2 done (2026-09-17):** `for type T of <domain>` replaces `comptime for`
  (E3511 for the old spelling).
- **Remaining (G16 disposition):** `??` and struct field shorthand are frozen
  surface (`design-alignment.md` A9–A10) but are not yet in the parser;
  `match`-as-expression landed in Phase 46 revs 4–13 (guards, `else`, or-patterns,
  exhaustiveness/unreachable-arm diagnostics), and leading-`.` `.Variant`
  patterns are canonical (rev 10) while contextual `.Variant`
  constructor-expression inference still awaits a surface decision. The
  structural surface — `where`/`when`/`type predicate` (E4201–E4204) and
  `T.Fields`-style domains — is now implemented (Phase 42 Layer A; see the
  Phase 42 section and its "Gaps" list).

**Absent features tracked in design open items:** `Slice` covariance is an
explicit **v1 non-goal** (G16; Phase 50/S2 + Phase 54 C4). Fixed-size `Array`
*values* are no longer absent: Phase 54 (frozen rev 4) has landed the const
core (canonical values, const-aware identity), fixed-array
construction/literals, indexing/slicing/`len()`, ownership/drop/relocation, GC
metadata, both-backend lowering, `AlignedPtr<T,N>` (§2.11, closing the Phase 40
deferral), the **symbolic-const model** (a `ConstTerm`-carrying array length,
with substitution through the call signature, the instance registry, field
access, and the HIR/MIR per-node instance keys), const-parameter predicates
(`where N > 0`, §2.4), `when (N == …)` control (§2.10), and the **Phase 48 I3
consumer** (const-generic `extension<const N: usize>` blocks and receiver
patterns). Dedicated `[T; N]` sizes and C typedefs were fixed in Phase 42, and
array-literal construction now builds fixed arrays rather than slices. The
remaining halves are the Phase 50/S2 library migration (54-B1/B2), the
`meta function`/`T.Size` const producers (needing a symbolic const-expression
term), and the runtime-indexed element-move rejection (needing a new §4 code).
`Slice` covariance stays a v1 non-goal. Precise heap `TypeDesc` landed in
Phase 18; precise stack maps remain an explicit v1 non-goal (G16; revisit if
Phase 47's runtime gate requires them).

---

## 2.2 Review mitigation tracker (2026-09-18)

Findings from the read-only review (`compiler_review.md`, `plan_review.md`,
`llvm22opt.md`; removed after triage) are recorded here. **P0 → P1 → P3**
have delivered and open slices; **P4** landed in the 2026-09-22 compiler split.
Current closure order and evidence are in `docs/GAP_CLOSURE_PLAN.md`.
Status: `TODO` / `DOING` / `DONE` / `PARTIAL` / `DEFERRED`.

| # | Item | Area | Status |
|---|---|---|---|
| P0-1 | LLVM unsigned integer semantics (`udiv/urem`, `lshr`, `ult/ugt/…`) + differentials | codegen-llvm | DONE |
| P0-2 | Enum codegen (layout, construction, `is`/`match` payloads, both backends) or explicit diagnostic | ty/hir/mir/codegen | DEFERRED (big gap) |
| P1-3 | Replace silent type fallbacks (`_ => i32`, `Distinct None`, `TyId(0)`, `substitute_type`) with diagnostics | codegen/ty | DONE |
| P1-4 | `unreachable!()` → `E0701/E0801` diagnostics in both backends | codegen-c/-llvm | DONE |
| P1-5 | Lexer numeric edges (`0x` empty, out-of-base digits) + `_` separators in const folding | lexer/ast/ty | DONE |
| P1-6 | `mir::verify` negative tests (malformed MIR must fail) | mir | DONE |
| P1-7 | `phase-08 → rev 2`: rewrite body to textual IR + clang 22 (retire `inkwell`/`LLVMVerifyModule`/`create_target_machine`/`LLVM_SYS_180_PREFIX`) | docs | DONE |
| P1-8 | `phase-00 → rev 2`: LLVM 18 CI → clang 22 | docs | DONE |
| P1-9 | `phase-07 → rev 2`: banner/rev sync (Range codegen, `write`-by-ref) | docs | DONE |
| P1-10 | `phase-09 → rev 2`: stale "Phase 25" → "Phase 28" (§1, §10) | docs | DONE |
| P1-11 | `phase-08 §12` / `phase-30 §12`: frozen-vs-open + record `matN(...)` convention | docs | DONE |
| P1-12 | Status vocabulary + Done-on-Partial policy + const-generics backlog link (track here, not per-file banners) | docs | DONE |
| P2-13 | Document `tn test` compile-only split (runtime execution lives in `driver/tests/codegen.rs`) | docs/driver | DONE |
| P2-14 | Remove dead `_effects` computation (or wire it) | driver | DONE |
| P2-15 | `pretty` round-trip: `ConstExpr.name` + `ForType is_fields`; corpus round-trip test | pretty | DONE |
| P2-16 | Minor: `E4208` span, generator duplicate-def test, `--emit-*` semantics, dedupe `codes()` | driver/resolve | DONE |
| P3-17 | LLVM 22 D1: `target datalayout` + `!llvm.module.flags` + `nounwind`/`memory`/`dso_local` | codegen-llvm | DONE (2026-09-24) |
| P3-18 | LLVM 22 D2: `llvm.lifetime.*`, GEP `inbounds`, LD/ST `align`, TBAA | codegen-llvm | PARTIAL |
| P3-19 | LLVM 22 D3: intrinsics (`sqrt/fabs/minnum/memcpy/memset`) + `llvm.vector.reduce.*` | codegen-llvm | DONE (2026-09-24) |
| P3-20 | LLVM 22 D4: `target-cpu`/`target-features` IR attrs + `target_args` (`-mcpu=`,`-mattr=`,`--target=`) | codegen-llvm/driver | PARTIAL |
| P3-21 | LLVM 22 D5: `!llvm.loop` metadata gated by `mir_loops` verdict (Phase-34 DoD) | codegen-llvm/mir | DONE |
| P3-22 | LLVM 22 D6: DWARF `LineTablesOnly` (Phase-8 DoD) | codegen-llvm | DONE (2026-09-24) |
| P3-23 | LLVM 22 D7: fast-math decompose, masked gather/scatter fast path, proven-align | codegen-llvm | DONE (2026-09-24; masked gather/scatter recorded → Phase 34/G09) |
| P4 | Monolith/module splits plus `pkg`/`build`/`link`/`test-support` extraction and incremental core | all | DONE (2026-09-22) |
| — | Per-file `Implementation status` banners for the 15 Done phases | docs | DEFERRED |

**P0-2 (big gap, deferred):** user-defined `enum`s are parsed and their payload
types recorded (`TyKind::Enum`, `tables.variant_tys`), but there is **no
construction surface** (`ExprKind` has no enum-variant constructor; `DefKind::Variant`
is used only for metadata enumeration), **no layout** (`size_align`/`llvm_type`/
`c_type` have no `Enum` arm), and **no `hir`/`mir`/codegen** handling. Functional
enums therefore need: a construction/pattern grammar decision, tag+payload
layout, construction + discriminant/payload extraction in HIR/MIR, and both
backends — a dedicated phase-scale increment. Until then, the silent `i32`
fallback is replaced by **E0801/E0701** (P1-3), so enum misuse fails loudly
instead of miscompiling. Recorded as a blocker for any program that needs
payload enums (e.g. ECS component enums).

**P2-16 notes:** `--emit-*` flags print their snapshot and *continue* the
pipeline (only `--emit-tokens` runs before `parse`); this is documented here
rather than changed. The duplicated `codes()` helper between `driver` and
`test_runner` is gone (CR-driver-16: neither module has one; the helper the note
referred to was removed with the P2-14 cleanup). The dead `_effects` computation
was removed (P2-14); wiring interprocedural effects into access/storage remains
Phase-23 work.

**P3 status notes.** Delivered: **P3-17 (partial)** clang-22-canonical
`target datalayout` + `!llvm.module.flags` (`wchar_size`), `nounwind` on the
`tn_*` runtime declares, `dso_local` on internal function definitions;
**P3-18 (partial)** `llvm.lifetime.start/end` from MIR storage markers and
proven `align` on the generic assignment/operand paths for direct locals
whose entry-block `alloca` has an explicit alignment, plus `inbounds` GEPs
for constant field access from direct local struct allocas;
**P3-19 (partial)** `llvm.memcpy/memset/memmove` +
`llvm.sqrt/fabs/sin/cos/floor/ceil/round` intrinsics, integer
`llvm.vector.reduce.add/smin/smax/umin/umax/and/or` intrinsics, scalar
`llvm.minnum/maxnum` and floating-point `llvm.vector.reduce.fmin/fmax`.
The float min/max paths now match the C backend for NaN and signed-zero cases
in both `f32` and `f64`; LLVM zero-sign correction accounts for the host
lowering behavior;
**P3-20 (partial)**
`--target=<triple>` forwarded to the `clang` driver and explicit
`--target-cpu`/`--target-feature` overrides emitted as LLVM function attributes
(with LLVM string escaping); `--target-cpu=native` remains a driver-only flag;
**P3-21 (done)**
`!llvm.loop` gating from the `mir_loops` verdict (phase-34 rev 2).
**G02 (2026-09-24, phase-08 rev 5):** `memory(none|read)`/`willreturn`/
`norecurse` computed by an emitted-module fixpoint with `nounwind`/`nosync`
on every MIR-lowered definition (synthetic glue unattributed; P3-17 done); DWARF `LineTablesOnly`
`DICompileUnit`/`DISubprogram`/`DILocation` with always-on activation
(P3-22 done); proven `align 1` on `@repr(packed)` field accesses, explicit
module-global/static alignment, float `reduce_add` `fast` flags (P3-23
done); reduction/min-max audit complete (P3-19 done); masked
gather/scatter recorded as a Phase-34/G09 deferral (no source surface).
Remaining P3: `FnEffects`-derived `memory(argmem...)` and
`alias.scope`/`noalias`/TBAA (P3-18 remainder → Phase 23/G04); packed-struct
glue leaf alignment (owner `codegen-llvm` glue emission); concrete
CPU resolution for `native` (P3-20 remainder → Phase 33); corpus-wide
verification/execution evidence and the O0-vs-O2 differential (Phase 29).
Note: the review's
`target_args` suggestion to switch `-march=`→`-mcpu=` and add `-mattr=` is
inaccurate for the `clang` driver (both `-march=`/`-mcpu=` are accepted;
`-mattr=` is not a driver flag) — `-march=`/`-m<feature>` are kept and
`--target=` was added.

---



## Phase 0 — Foundations, Toolchain, Test Harness

**Goal:** a compiling workspace that can lex/parse nothing but renders a span-accurate error end-to-end.

**Depends on:** —

**Deliverables**
- Cargo workspace with `span`, `diag`, `driver` implemented and the rest stubbed.
- `span`: `SourceId(u32)`, `BytePos(u32)`, `Span{lo,hi,src}`, `SourceMap{files, line_starts}`, `lookup_char_pos`, `span_to_string`.
- `diag`: `Level{Error,Warning,Note,PerfNote}`, `Diagnostic{level,code,message,spans: Vec<Label>}`, `Handler`, codespan renderer, JSON renderer.
- `driver`: hand-rolled CLI `tn check|build|run|fmt|test`, flags include
  `--emit-tokens|--emit-ast|--emit-hir|--emit-mir|--emit-loops|--emit-c|--emit-llvm`,
  `--explain-memory`, `--strict-memory`, `-O[0-2]`, `--backend c|llvm`,
  `--target-cpu`, `--target-feature`, `--target-triple`, `--json`.
- Test harness: directive-driven runner over `tests/**/*.tn` with `//~ ERROR E0xxx`, `//~ WARN`, `//~ NOTE`, `//@ run-pass`, `//@ compile-fail`, `//@ compile-flags:`, `//@ expect-stdout:`; runnable via `tn test`. A `//@ run-pass` fixture with a sibling `<file>.expected` sidecar is additionally **built and run on both backends** (`crates/driver/tests/codegen.rs::run_pass_expected_sidecars`) and its stdout asserted (a backend divergence also fails); a fixture without a sidecar stays check-only; `//@ run-env: KEY=VALUE` and `//@ compile-flags:` are honoured, and a fixture documented `//@ check-only: <reason>` (or without a sidecar) stays check-only. Rule going forward: a behavior fixture requires an expected output; the migration counter is printed by `scripts/check_status.py` (`run-pass output assertions: N asserted, M check-only, P pending`).

**Data/API**
```rust
#[derive(Clone, Copy)]
pub struct Span { pub lo: u32, pub hi: u32, pub src: SourceId }

pub enum Level { Error, Warning, Note, PerfNote }

pub trait DiagSink { fn emit(&self, d: Diagnostic); }
```

**Algorithm:** driver reads file → `SourceMap.add` → stub lexer emits one error → renderer prints a caret at the span.

**Invariants:** every node in every IR carries a `Span`; diagnostics always have ≥ 1 span; no `panic!` on user input.

**Diagnostics:** establish all numeric code ranges (see §1.4).

**Tests:** harness self-test (a deliberate failing `.tn`); span-rendering golden test.

**Risks:** LLVM install fragility in CI — keep LLVM codegen out of CI until Phase 7.

**Estimate:** 1–2w.

---

## Phase 1 — Lexer / Parser / AST

**Goal:** trusted source spans, a stable AST covering the full adjusted surface syntax, and good diagnostics. No semantic decisions.

**Depends on:** 0.

**Deliverables:** `lexer`, `ast`, `parser`, `pretty`, `--emit-tokens`, `--emit-ast`; parse test suite.

### Lexer
- **Hard keywords:** `let read write move managed struct enum function if else while loop for of in break continue is return true false Ok Err`.
- **Punctuation/operators:** `( ) { } [ ] , : ; . -> => ? = == != < <= > >= + - * / % & && | || ^ ~ ! << >> _`.
- **Range tokens:** reserve `..` and `..=`, longest-match order `..=` > `..` > `.`.
- **`?` overload:** single token; parser disambiguates postfix-try (`expr?`) vs optional-type (`Type?`) by grammar position.
- **Template strings:** mode stack (`Normal`/`Template`) emitting `TemplateStart`, `TemplateText`, `TemplateExprStart`, …, `TemplateEnd`; brace-depth tracked.
- **Literals:** int raw+base (`0x/0o/0b`, `_`), float, char, string escapes; value parsing deferred.
- **Trivia:** comments/whitespace preserved in a side table for the future formatter.

### AST
```rust
enum Access { Read, Write, Move, Owned }
enum StorageIntent { Managed }

// items
struct FnDecl { id: NodeId, name: Symbol, generics: Vec<GenericParam>,
                params: Vec<Param>, ret: Option<TypeRef>, body: Block }
struct Param { id: NodeId, storage: Option<StorageIntent>, access: Option<Access>,
               name: Symbol, ty: TypeRef, span: Span }

// types (postfix nullable)
enum TypeRefKind { Path { seg: Symbol, args: Vec<TypeRef> }, Tuple(Vec<TypeRef>),
                   Array(Box<TypeRef>, ConstExpr), Slice(Box<TypeRef>),
                   Fn { params: Vec<TypeRef>, ret: Box<TypeRef> },
                   Optional(Box<TypeRef>), Error }

// statements
enum StmtKind {
  Let { storage: Option<StorageIntent>, access: Option<Access>, name: Symbol,
        ty: Option<TypeRef>, init: Option<Expr> },
  If { cond: Expr, then: Block, els: Option<Block> },
  IfLet { pat: Pat, scrutinee: Expr, then: Block, els: Option<Block> },
  While { cond: Expr, body: Block },
  WhileLet { pat: Pat, scrutinee: Expr, body: Block },
  Loop { body: Block },
  For { access: Option<Access>, binding: Symbol, kind: ForKind, iter: Expr, body: Block },
  Break, Continue, Return(Option<Expr>),
  Expr(Expr), Item(Item),
}
enum ForKind { Of, In }

// expressions
enum ExprKind {
  Lit, Path, Binary, Unary, Call, Field, Index, StructLit, Template,
  Is { scrut: Expr, ty: TypeRef }, Try(Box<Expr>), Closure, Tuple, Array, Block, If,
  ResultCtor { ok: bool, value: Box<Expr> },                 // Ok(x) / Err(e)
  Range { start: Option<Box<Expr>>, end: Option<Box<Expr>>, inclusive: bool },
}

// patterns (if let / while let; match later)
enum PatKind {
  Wild,
  Binding { access: Option<Access>, name: Symbol },
  Result { ok: bool, sub: Box<Pat> },                        // Ok(x) / Err(e)
  Tuple(Vec<Pat>),
  Struct { path: Symbol, fields: Vec<(Symbol, Option<Pat>)> },
  Enum { path: Symbol, args: Vec<Pat> },
  Lit(Lit),
}
```

### Grammar (excerpt)
```text
let      := 'let' storage? access? IDENT (':' type)? ('=' expr)? ';'
param    := storage? access? IDENT ':' type
storage  := 'managed'
access   := 'read' | 'write' | 'move'
type     := unary-type ('?')*                      // Optional postfix
for      := 'for' access? IDENT ('of' | 'in') expr block
if       := 'if' expr block ('else' (if | block))?
iflet    := 'if' 'let' pattern '=' expr block ('else' block)?
while    := 'while' expr block
whilelet := 'while' 'let' pattern '=' expr block
pattern  := '_' | binding | result-pat | tuple-pat | struct-pat | enum-pat | lit-pat
binding  := access? IDENT                          // default access resolved in HIR
result-pat := ('Ok' | 'Err') '(' pattern ')'
primary  := ... | 'Ok' '(' expr ')' | 'Err' '(' expr ')'
range    := range-bound? '..' range-bound? | range-bound? '..=' range-bound
```

### Locked surface decisions
1. `Ok` / `Err` are **hard keywords**.
2. Optional patterns use **binding shorthand only** (no `Some`/`None` surface).
3. Full range expressions (`0..10`, `0..=10`, `..10`, `0..`, `..`); lowest precedence, **non-associative**, open forms; `a[0..n]` parsed.
4. `if`/block are expressions; loops are statements; **no `break`/`continue` labels**.

### Deferred-syntax diagnostics (parse cleanly, reject with a clear message)
- E0010 `for move x of xs` — deferred to Phase 28 I6.
- E0011 consuming pattern (`if (let move x = opt)`, `match`-arm/`while (let …)` payload `move`) — landed behind `--partial-moves` (Phase 28 I5/I7); rejected without the flag.
- E0012 projected `move` RHS (`let move x = a.field`) — partial field move, landed behind `--partial-moves` (Phase 28 I2).
- E0013 C-style `for(;;)` — out of MVP.
- E0006 chained/non-associative range.

**Invariants:** parser never panics; every node has a span with children contained in the parent; default access for `if let`/`for of`/`while let` stored as `None` (resolved in HIR), not hard-coded.

**Tests:** lexer table tests (range longest-match, `T?`, template nesting); `insta` AST snapshots for `if let`, `while let`, `for of`/`for write of`/`for in`, `loop`+`break`/`continue`, `managed let`, `User?`, `Ok`/`Err`, ranges; pretty round-trip; syntax-fail suite; `--emit-ast` end-to-end.

**Risks:** `?` ambiguity; template-mode nesting; range/`.` longest-match; `managed` ordering churn (`:484`) — keep `storage`/`access` independent optional prefixes.

**Estimate:** 3–4w.

---

## Phase 2 — Name Resolution

**Goal:** stable `DefId`s, scopes, namespaces, loop/conditional bindings.

**Depends on:** 1.

**Deliverables:** `resolve` crate; `Resolutions{ node_def, field }`; synthetic prelude (builtin types `bool,i8..u64,f32,f64,char,string,void`, `Range`, `Result`; builtin fns `print`; internal `Some`/`None` variants for Optional).

**Data/API**
```rust
enum DefKind { Struct, Enum, Variant, Fn, Param, Local, Field, GenericParam,
               BuiltinType, BuiltinVariant }
struct DefMap { defs: IndexVec<DefId, DefData> }
struct DefData { kind: DefKind, name: Symbol, span: Span,
                 parent: Option<DefId>, ty: Option<TyId> }
enum Res { Def(DefId), Err }
```

**Algorithm**
- Pass A (items): hoist all top-level items; detect duplicates; create `DefId`s; order-independent items.
- Pass B (bodies): scope stack; `let` binds value namespace; `struct`/`enum` bind type namespace; generic params scoped to item; loop bindings (`for`, `while let`, `if let`) introduce scoped value bindings.
- `Ok`/`Err` (prelude names since rev 5, S01) resolve to builtin `Result` variants. A module-level redefinition is E0203; a local binding shadows them.
- Field resolution stores `FieldId` (index within struct).

**Invariants:** every resolved node maps to exactly one `DefId`; shadowing allowed for normal names; no resolution leaks across function boundaries.

**Diagnostics:** E0201 undefined value, E0202 undefined type, E0203 duplicate definition, E0204 duplicate field, E0205 expected type found value (and inverse), E0206 no field on type, E0207 retired (rev 5), E0208 unresolved variant.

**Tests:** resolution snapshots; shadowing run-pass and `Ok`/`Err` shadow-fail; conditional/loop binding scope tests.

**Risks:** namespace confusion; builtins-as-defs must stay uniform for later phases.

**Estimate:** 2w.

---

## Phase 3 — Type System

**Goal:** strong static types, `bool`-only conditions, `Optional`/`Result`, ranges, local inference, narrowing + pattern checking.

**Depends on:** 2.

**Deliverables:** `ty` (`TyCtx`, interning, unification) + `typeck`; flow-sensitive narrowing.

**Data/API**
```rust
enum TyKind {
  Bool, Int(IntTy), Uint(UintTy), Float(FloatTy), Char, Str, Unit, Never,
  Struct(DefId, Substs), Enum(DefId, Substs), Tuple(Vec<TyId>), Array(TyId, u64),
  Slice(TyId), Fn(FnSig), Optional(TyId), Result(TyId, TyId),
  Range(TyId, bool), Unknown, Param(DefId), Infer(InferVar), Error,
}
pub struct TyCtx { table: FxHashMap<TyKind, TyId>, vars: IndexVec<InferVar, TyVarState> }
enum TyVarState { Unknown, Known(TyId) }
```

**Algorithm**
- Interning: `intern(kind)` recursively interns children; structural hash for fast equality.
- Unification: union-find over `InferVar` with path compression; occurs check; mismatch → E0301.
- Literal defaulting: int → `i32`, float → `f64`. No implicit numeric widening.
- **No truthiness:** `if` requires `bool` (E0309).
- `Ok`/`Err` construct/check `Result`; `?` requires `Result`/`Optional`.
- Ranges: operands unify; produce `Range`/`RangeInclusive` value.
- **Narrowing:** structured flow graph + forward `TypeEnv`; `value is User` and `if let` patterns refine types; **never touches ownership/access/storage**; refinements reset on mutation.

**Invariants:** no unresolved `Infer` var escapes a body; narrowing changes only the type environment.

**Diagnostics:** E0301–E0308 (mismatch, arity, callable, immutable assign, etc.), E0309 non-bool condition, E0310 bad range bounds, E0311 non-exhaustive pattern type.

**Tests:** §53 cases (bool-only `if`, `if let` Optional/write, `while let`); range typing; narrowing-ownership structural check; unification unit tests incl. occurs-check.

**Risks:** interning recursive types; refinement invalidation on mutation.

**Estimate:** 4–6w.

---

## Phase 4 — HIR

**Goal:** resolved/desugared semantic IR; iteration + pattern strategies fixed.

**Depends on:** 3.

**Deliverables:** `hir` crate + lowering; `--emit-hir`.

**Algorithm (desugarings)**
- `for...of` → index/len loop with `ReadElement` (or mutable element for `for write`).
- `for...in` → index/key loop.
- `while let` → re-evaluated scrutinee each iteration with matching block (`:775`).
- `if let` / Optional shorthand → discriminant + refined `read` binding + temporary lifetime rules (`:1044`, `:1597`).
- `?` → `Result` match; `Ok`/`Err` → `Result::Ok`/`Result::Err` construction.
- Template → `string.concat` chain over `to_string`.
- Explicit access intents on bindings/params.

**Invariants**
- Default `read` for `if let` / `for of` / `while let` materialized here.
- `for move` / `if let move` never reach HIR.
- Temporaries: `if let` scrutinee lives to the end of the success branch; `while let` scrutinee per iteration.
- HIR is fully typed; only `Is`/`Closure` retain semantics (not sugar).

**Diagnostics:** E0401 unsupported consuming pattern (defensive).

**Tests:** `--emit-hir` snapshots; lowering equivalence vs hand-written loops; temporary-lifetime structural checks.

**Risks:** unifying pattern/loop lowering with later storage analysis; keep HIR structurally close to MIR.

**Estimate:** 3–4w.

---

## Phase 5 — CFG

**Goal:** normalized basic blocks; foundation for loops/`break`/`continue`/`if let`.

**Depends on:** 4.

**Deliverables:** `cfg` crate (`BasicBlockData`, `Terminator`, builder, dominators, RPO; dot export not implemented — CFG is exercised through `--emit-mir`).

**Data/API**
```rust
enum Terminator {
  Goto(BlockId),
  SwitchInt { discr: LocalId, targets: Vec<(u128, BlockId)>, otherwise: BlockId },
  Return, Unreachable,
  Call { callee: DefId, args: Vec<LocalId>, dest: LocalId, target: BlockId },
}
struct BasicBlockData { statements: Vec<CfgStmt>, terminator: Terminator, is_cleanup: bool }
```

**Algorithm:** lower structured HIR — `if`/`if let` → `SwitchInt`; `&&`/`||` → branches; loops → header/body/latch with backedges; `break`/`continue` → exit/latch edges; `return`; unreachable pruning. `Dominators` via Cooper–Harvey–Kennedy.

**Invariants:** every block has exactly one terminator; all targets valid; entry block persists.

**Diagnostics:** E0501 unreachable code (WARN), E0502 missing return on some path.

**Tests:** CFG snapshots for loops, `break`/`continue`, `if let`, `while let`; dominator unit tests.

**Risks:** nested loop target resolution; scope-extension edges for drops added in Phase 16.

**Estimate:** 2w.

---

## Phase 6 — MIR

**Goal:** primary analysis IR: places, rvalues, access/storage markers, source locations.

**Depends on:** 5.

**Deliverables:** `mir` crate (builder + printer + verifier skeleton) + `--emit-mir`.

**Data/API**
```rust
struct MirBody { owner: DefId, arg_count: usize, locals: IndexVec<LocalId, LocalDecl>,
  blocks: IndexVec<BlockId, BasicBlockData>,
  access: IndexVec<AccessId, AccessDecl>, storage: IndexVec<..> }
struct LocalDecl { ty: TyId, name: Option<Symbol>, is_user: bool, copy: bool }
struct Place { local: LocalId, proj: Vec<ProjElem> }
enum ProjElem { Field(FieldId), Index(LocalId), Deref, Downcast(VariantIdx) }
enum Rvalue { Use(Operand), Binary(BinOp, Operand, Operand), Unary(..),
  Ref(Place, Mutability), Aggregate(AggKind, Vec<Operand>),
  Discriminant(Place), Cast(Operand, TyId), Len(Operand), ReadElement(Place, Operand) }
enum Operand { Copy(Place), Move(Place), Const(Const) }
enum StmtKind { Assign(Place, Rvalue), SetDiscriminant(Place, VariantIdx),
  StorageLive(LocalId), StorageDead(LocalId),
  ReadAccess(Place, AccessId), WriteAccess(Place, AccessId), EndAccess(AccessId),
  Drop(Place), Alloc { place: Place, storage: StorageCandidate },
  ResolveStorage(Place, StorageKind), Nop }
```

**Algorithm:** expression lowering with temporary locals; loop CFG per design §45/§46 (`ReadElement`, `Discriminant`, `ReadPayload`); `Alloc … storage=Unresolved`; naive whole-body storage markers (refined in Phase 10).

**Invariants:** every `AccessId` has exactly one `EndAccess` (or is rejected by the verifier); place/type consistency; `Move` only from non-`Copy` locals.

**Tests:** `--emit-mir` snapshots incl. design §45 `for...of` and §46 `while let`.

**Risks:** place/type consistency across projections; temporary lifetime discipline (caught in Phases 9–11).

**Estimate:** 4–5w.

---

## Phase 7 — C Backend (bootstrap/reference)

**Goal:** first functional codegen; differential reference.

**Depends on:** 6 + runtime stub.

**Deliverables:** `codegen-c` lowering **MIR → C**; compile via `clang`; `--emit-c`.

**Algorithm:** verbatim MIR-to-C; canonical representations only; pointer/by-value decisions are representation, not access; `Drop` initially no-op; runtime as C library (`tn_print_str`, `tn_string_concat`). Never `AST → C` (`:1206`).

**Invariants:** lowering never alters Access semantics; C and LLVM start from the same MIR.

**Tests:** run-pass subset (design §2 `User`/`greet`, arithmetic, branches, loops); C-vs-interpreter differential.

**Risks:** C UB masking real issues — keep lowering honest and simple.

**Estimate:** 3–4w.

---

## Phase 8 — LLVM Backend (basic)

**Goal:** first principal-backend native executable.

**Depends on:** 6, 7.

**Deliverables:** `codegen-llvm` (textual LLVM IR + `clang`; `inkwell` not used), runtime, Windows link.

**Algorithm**
- Canonical reps per the ABI axis: small trivial `read` by value/register; large aggregate/`write` by address; `string = { ptr, len }`; structs → LLVM structs; `Optional<T>` → `{ i1, T }`.
- Entry-block `alloca` per MIR local; `gep` for places; branch/switch/ret; C-ABI runtime declarations.
- Minimal debug info (`DICompileUnit`, `DISubprogram`, `DILocation`) from spans (design §28).
- Write object via `write_to_file`; link with `clang`/`link.exe`. Provide `--emit-llvm` text.

**Invariants:** invalid MIR never reaches LLVM; external functions from a whitelist only.

**Tests:** run-pass matrix (structs, loops, strings, range iteration); `--emit-llvm` snapshots.

**Risks:** MSVC staticlib naming/linking; struct ABI by value.

**Estimate:** 4–5w.

---

## Phase 9 — Whole-local Move

**Goal:** transfer semantics, use-after-move, drop-obligation transfer.

**Depends on:** 8.

**Deliverables:** `analyses/ownership`; MIR verifier ownership checks.

**Data/API**
```rust
enum OwnState { Uninit, Init, Moved, MaybeMoved }
struct MovePath { local: LocalId, proj: Vec<ProjElem> } // whole-local for MVP
struct OwnResult { out: IndexVec<BlockId, Vec<OwnState>>, errors: Vec<OwnError> }
```

**Algorithm:** forward dataflow; join → `MaybeMoved`; `Copy` classification (primitives and all-`Copy` aggregates are `Copy`); a `Move` transfers the drop obligation; projected moves rejected at the surface (E0012; no MIR-level E0902 exists).

**Invariants:** no use/move of `Moved`; exactly one owner responsible for each drop.

**Diagnostics:** E0801 use-after-move (+note), E0802 move during access (placeholder until Phase 12), E0803 maybe-uninitialized use, E0804 assignment to immutable.

**Tests:** design §53 partial-move compile-fail; use-after-move; re-init; move through params; conditional move/use.

**Risks:** `MaybeMoved` precision; drop-flag interaction deferred to Phase 16.

**Estimate:** 2–3w.

---

## Phase 10 — Liveness / Last-use

**Goal:** precise live ranges + last-use (NLL base).

**Depends on:** 9.

**Deliverables:** `analyses/liveness`; refined `StorageLive/Dead` placement.

**Data/API**
```rust
struct Liveness { live_in: IndexVec<BlockId, FixedBitSet>,
  live_out: IndexVec<BlockId, FixedBitSet>,
  defs: IndexVec<BlockId, Vec<LocalId>>, uses: IndexVec<BlockId, Vec<LocalId>>,
  last_use: FxHashMap<LocalId, (BlockId, usize)> }
```

**Algorithm:** extract uses/defs from places; backward fixpoint `live_in = uses ∪ (live_out \ defs)`, `live_out = ∪ live_in[succ]`; `last_use` forward scan; recompute storage markers.

**Invariants:** storage markers bracket live ranges; a local is not live outside its storage region.

**Tests:** unit tests on hand-built MIR; `mir-check` assertions on markers.

**Risks:** loops (fixed point); accesses need liveness over `AccessId` tokens too (Phase 11).

**Estimate:** 1–2w.

---

## Phase 11 — `read` / `write`

**Goal:** non-lexical access regions with enforced contracts.

**Depends on:** 10.

**Deliverables:** access-region solver; `EndAccess` insertion; read-immutability verifier.

**Data/API**
```rust
struct AccessDecl { kind: Access, place: Place, region: AccessRegion }
enum AccessRegion { Empty, Points(FixedBitSet) } // per (block, stmt)
```

**Algorithm:** each `read`/`write` binding is a local produced by `ReadAccess`/`WriteAccess`; its region = the live range of that token local (genuinely non-lexical — design §11). Insert `EndAccess` at last use. Contracts: `read` immutable inside region; `write` exclusive; moving the underlying value while a region is live is rejected. ABI (pointer vs by-value) deferred to codegen.

**Invariants:** one `EndAccess` per `AccessId`; a `read` never mutates; `read ≠ &T` semantically.

**Diagnostics:** E1001 mutate through read, E1103 move while access live.

**Tests:** design §12 read/read; read→write non-overlap valid; overlap invalid; move + access invalid.

**Risks:** region precision in loops/branches; nested accesses.

**Estimate:** 2–3w.

---

## Phase 12 — Access Analysis

**Goal:** conflict detection; GC never masks conflicts.

**Depends on:** 11.

**Deliverables:** `analyses/access`; conflict diagnostics.

**Algorithm:** sweep program points; identity+projection alias (Level 1); compatibility matrix: read/read OK, read/write overlap → E1101, write/write overlap → E1102, move while access active → E1103. Conservative rejection for unprovable cases rather than unsafe behavior. Never resolve access conflicts via GC.

**Invariants:** no `write` coexisting with an incompatible access to the same state.

**Diagnostics:** E1101/E1102/E1103 — two spans plus a note showing the overlap point.

**Tests:** the complete design §12 access matrix (valid and invalid).

**Risks:** identity-only alias false positives (improved in Phase 23).

**Estimate:** 2–3w.

---

## Phase 13 — Loop access semantics

**Goal:** wire `for read` / `for write` / `for...in` into access analysis.

**Depends on:** 12, 4.

**Deliverables:** loop-aware access regions; `for write` validation; `for write ... of` element store-back.

**Algorithm**
- Element accesses inside loop bodies create per-iteration access regions.
- `for write value of values` requires a valid mutable collection with no conflicting aliases.
- `for write ... of` over a `Slice` with a plain binding stores the (mutated) element back into the collection on **every** exit of the body — normal end, `continue`, `break`, `return` and the `try … else`/`?` residual returns (rev 4, A13-02; rev 3, G22); the element the body is on is written back and unvisited elements stay untouched; no new access region.
- `for...of` default `read` never consumes the collection.
- `for move` absent (Phase 28).

**Invariants:** `for...of` never implicitly moves; `for write` requires real write access; `for...in` never implies reflection.

**Diagnostics:** E1301 `for write` without mutable access, E1302 conflicting alias in a loop body. (In-loop conflicts are currently surfaced as E1101 by the shared Phase 12 machinery.)

**Tests:** design §53 `for...of` non-consuming, `for write...of` store-back (C/LLVM differential), `for...in` indices; struct `for...in` compile-fail.

**Estimate:** 2w.

---

## Phase 14 — Escape Analysis

**Goal:** classify escaping storage; interprocedural summaries.

**Depends on:** 9.

**Deliverables:** `analyses/escape`; `EscapeInfo`; `FnEscapeSummary`; reasons for `--explain-memory`.

**Data/API**
```rust
enum EscapeKind { NoEscape, Return, CaptureClosure(DefId), HeapStore, Global }
struct FnEscapeSummary { param_escapes: FixedBitSet, returns_param: Option<usize>,
  allocates_heap: bool, escaped_via: Vec<Reason> }
```

**Algorithm:** intraprocedural marks (return, closure capture, heap/global store); SCC fixpoint over the call graph; handle loop/closure escapes and `if let`/`while let` temporaries.

**Invariants:** conservative (may over-approximate, never under).

**Tests:** `makeCounter` capture; returned locals; stored-but-not-returned; recursive summary fixpoint.

**Risks:** recursion termination (monotone lattice + iteration cap); context-insensitive over-promotion.

**Estimate:** 2–3w.

---

## Phase 15 — Storage Analysis

**Goal:** classify `Stack+Local` (and prepare `Heap+Owned`/`Region`/`Traced`); explain.

**Depends on:** 10, 12, 13, 14.

**Deliverables:** `analyses/storage`; `ResolveStorage`; `--explain-memory`. Rev 8 bounded Array/POD owner-value returns are implemented, verified and measured with controlled small-factory gains; existing ABI, payload allocation and Drop remain. The original unfavorable trial is retained with clock/layout and preparation confounds isolated. True caller destination construction and broader owner families remain separate.

**Algorithm (decision order)**
1. Static size + `NoEscape` + fits frame → `Stack+Local` (fully implemented here).
2. Owned single-owner, deterministic drop → classify `Heap+Owned` (codegen wired in Phase 16).
3. Escapes but region-bounded → `Heap+Region` (Phase 21).
4. Otherwise → `Heap+Traced` when fallback allowed (Phase 19).

Managed → local boundary: initially **reject** E1501; promotion/copy added in Phase 19. Emit per-binding report (`type/access/storage/reason`).

**Invariants:** every allocation resolved; no managed object retains a shorter-lived local reference.

**Diagnostics:** E1501 managed references a shorter local; PERF NOTE for the chosen strategy.

**Tests:** classification suite; `--explain-memory` goldens.

**Risks:** conservative escape causing over-promotion; decisions must remain explainable.

**Estimate:** 3w.

---

## Phase 16 — Owned Heap

**Goal:** allocation + deterministic free + drop.

**Depends on:** 15 (codegen), 8.

**Deliverables:** runtime allocator, drop-glue codegen, drop flags, verifier drop checks.

**Runtime**
```rust
#[no_mangle] pub extern "C" fn tn_alloc(size: usize, align: usize) -> *mut u8;
#[no_mangle] pub unsafe extern "C" fn tn_dealloc(p: *mut u8, size: usize, align: usize);
```

**Algorithm — drop elaboration**
- Typed drop glue passes concrete layout to `tn_dealloc` (no per-object header).
- Drop scopes: the end of the innermost scope (`Stmt::ScopeEnd`), reverse declaration order; a guarded net before every `return` and a guarded drop on overwrite.
- The real deterministic free (`tn_dealloc` != nop) is sequenced after Phase 54 **54-B1** (Phase 16 §11.6): until the view/owned `[T]` split defines what an owned `Slice` is, a free could reclaim a copied owner; the no-op `tn_dealloc` of v1 is sound.
- Conditional moves → per-local `i1` drop flags guarding `Drop`; a move or a drop clears the flag.
- Struct glue recursively drops fields; `panic = abort` ⇒ no unwind edges.
- Recursive types require indirection.

**Verifier:** double drop, missing drop obligation, drop of moved/uninit value.

**Tests:** owned-heap run-pass; debug-allocator leak registry = 0; drop-order tests; conditional-move drop tests.

**Risks:** drop flags across many paths; drop-glue recursion.

**Estimate:** 3–4w.

---

## Phase 17 — Closures

**Goal:** closures + escaping captures — the integrated lifetime/storage test.

**Depends on:** 16.

**Deliverables:** closure lowering, capture analysis, env types, monomorphized thunks.

**Data/API**
```rust
struct ClosureTy { fn_def: DefId, env_ty: TyId }
enum CaptureKind { ByCopy, ByMove, ByRead, ByWrite }
```

**Algorithm:** free-variable analysis; `Copy` → `ByCopy`, owned → `ByMove`, `read`/`write` captures only if non-escaping; escaping closures force owned/managed capture; env anonymous struct + `{fn_ptr, env}`; `makeCounter`'s `count` promoted per Phase 15.

**Invariants:** no capture of frame storage by an escaping closure.

**Diagnostics:** E1701 escaping closure captures frame storage; E1702 conflicting captures.

**Tests:** design §37 `makeCounter` run-pass; nested closures; `read` vs `write` captures.

**Risks:** mutable-capture aliasing; env layout.

**Estimate:** 3w.

---

## Phase 18 — GC (non-moving)

**Goal:** tracing mark-and-sweep, non-moving, stop-the-world; conservative stack/register roots; precise heap metadata.

**Depends on:** 16.

**Deliverables:** `runtime/gc`; type descriptors + trace functions; allocation triggers; STW safe points.

**Design**
- Object header `{ mark: u8, desc: *const TypeDesc }`.
- `TypeMetadata { size, align, trace: extern "C" fn(*const u8, &mut Marker) }` with traced-field offsets; precise heap tracing.
- Allocator: size-class free lists over `GlobalAlloc`; `tn_gc_alloc(size, align, desc)`; threshold-triggered collection.
- Mark: worklist DFS from roots; Sweep: free unmarked, clear marks.
- Roots: global root registry + conservative stack/register scan from a registered stack bottom (`tn_gc_init`). Non-moving makes conservative scanning sound; over-retention accepted and documented.
- STW trivial while single-threaded.

**Invariants:** no premature collection; heap metadata matches concrete layout exactly; roots conservative, heap precise.

**Tests:** reachability; cycles; force-collect stress; allocation-heavy loops; metadata per type kind.

**Risks:** conservative false retention; trace-metadata bugs; interior pointers. Precise stack maps deferred (documented).

**Estimate:** 5–6w.

---

## Phase 19 — Automatic GC Fallback

**Goal:** safe, explained promotion to `Heap+Traced` (default mode).

**Depends on:** 15, 18.

**Deliverables:** promotion/copy logic + `PERFORMANCE NOTE` generation.

**Algorithm:** when no deterministic strategy is provable, select `Traced` and emit a note (e.g., "`state` escapes through returned closure; selected storage: Heap + Traced"). Managed → local rule: (1) promote if escape allows; (2) copy if `Copy`/value type; (3) otherwise reject.

**Invariants:** fallback never masks an access conflict; every fallback is explained.

**Diagnostics:** PERFORMANCE NOTE per promotion; E1901 if no safe option.

**Tests:** strict case compiles + explains in normal mode; promotion/copy cases.

**Risks:** over-promotion causing GC pressure.

**Estimate:** 2w.

---

## Phase 20 — `managed` + Strict Memory

**Goal:** explicit managed constraint; `--strict-memory`; remediation; the no-GC mode (`semantics.no_gc`/`--no-gc`, E2004/E2005, the `TN_NO_GC` runtime, level 1).

**Depends on:** 19.

**Deliverables:** `managed` semantic handling; strict flag plumbed to Storage Analysis; diagnostics; the no-GC mode selection, diagnostics, runtime variant, emitted-code assertion and the level-1 release (stage 0 and level 1).

**Algorithm:** `let managed state = …` requests managed/traced storage (a storage constraint, not a type); in v1 no type is non-manageable, so every explicit `managed` is legal and N2003 records the `Heap + Traced` selection. The selection is recorded in the storage decision (visible in `--explain-memory`); for a value without a heap representation — a scalar — v1 does not change the physical storage, because the difference is not observable and a GC box per `managed` scalar would cost codegen with no language effect. Final ordering of `managed read` is still open, so parse both and resolve precedence here. In strict mode, implicit promotion/copy is disabled → E2001 with remediation. In the no-GC mode (rev 9) the root package/flag selects the collector-free runtime for the whole build; a `Heap + Traced` decision and the `unknown` box are E2004. Level 1 releases a compiler temporary (template/concatenation, `string.clone`, slice literal) only when its whole value stays in the statement that creates it and every use is a non-retaining read (`print`/`println`, `len`, indexing, comparison); the buffer is released after the last use. A binding, field/aggregate, argument, `return`, global or loop operand remains E2005. `Heap + Owned` (including the frame-bound promotion) is legal because the local owns the value and its drop releases the block. There is no `memory_level` switch; level 2 (bound local, collections, returns) waits for 54-B1.

**Invariants:** strict mode never silently uses GC; the same program compiles in normal mode and errors in strict mode.

**Diagnostics:** E2001 `… requires managed storage; implicit GC fallback is disabled` + remediation; E2004 (collector-managed construct), E2005 (a level-1 temporary that escapes its statement, or an allocation that resolves to the collector), E9003 for the emitted-code assertion and the frozen C backend.

**Tests:** paired normal/strict `.tn`; explicit `managed` accepted; policy matrix documentation; `tests/no_gc/` (E2004/E2005 compile-fail, the level-1 consumed-temporary and frame-bound compile-pass, the escape fixtures), the runtime variant test and the IR pairing assertion (`crates/driver/tests/no_gc.rs`).

**Estimate:** 2w.

---

## Phase 21 — Regions / Arenas

**Goal:** bulk lifetime via `RegionId`.

**Depends on:** 16.

**Deliverables:** runtime bump/arena allocator; `Heap+Region`; inference (annotation-first); escape validation.

**Algorithm:** group objects with a common escape target; region drop frees all objects; no per-object drop; boundary rules between region / GC / owned.

**Invariants:** region graph acyclic; region freed only when unreferenced; no region object escapes its region.

**Diagnostics:** E2101 object outlives region; E2102 region used after free.

**Tests:** region alloc, bulk free, nested regions, region/GC boundary cases.

**Risks:** lifetime correctness without a borrow checker.

**Estimate:** 4w.

---

## Phase 22 — Generics Monomorphized

**Goal:** generic HIR, substitutions, specialization cache, concrete layout.

**Depends on:** 4, 16, 18.

**Deliverables:** instance collection fixpoint; layout engine; MIR substitution; per-instance codegen + metadata.

**Progress (2026-09-25, rev 4 / G05 remainder):** the G05 remainders —
module-crossing instantiation and per-instance GC metadata — are probed and
shown already correct on both backends (a generic function/struct/enum
instantiated from another module, including a nested instantiation reached only
across the boundary, and per-instance descriptors/traces under
`TN_GC_THRESHOLD=1` each emit once per concrete instance and keep live managed
payloads alive). Rev 4 closes the one defect the probe found: a generic type
parameter used as a slice element (`[T]` in a generic body or a generic struct
field) leaked the parametric `Slice(Param)` into the backends' metadata
collectors (`E0801`/`E0701`); per-instance metadata now seeds only from the
canonical concreteness predicate `ty::layout::is_concrete` and monomorphized
MIR. Rev 9 admits const substitutions into generic identity (Phase 54 §2.3 item
5): `GenericArgs { types, consts }` replaces the bare type list, and the registry
and function-call tables key on both. Remaining: the extended nested-generic
surface; the retired turbofish surface.

**Progress (2026-09-24, rev 3 / G05+G19+G20):** canonical substitutions landed
— a concrete instantiation reached through explicit types and through inference
is one identity, one layout, one mangled name, and one trace/drop glue on both
backends, including a generic enum as a generic struct field. Rev 3 closes the
two nested-generic defects found in G05: instance collection admits only
fully-substituted instances (G20; no `Param` reachable inside a nested field
type), and `layout_of` lays out a generic instance's concrete fields, so a heap
slice of a generic struct containing a generic enum has the correct element
stride on LLVM (G19). Remaining: module-crossing instantiations; per-instance
GC metadata beyond the generic-enum-in-generic-struct layout; the retired
turbofish surface.

**Data/API**
```rust
struct Instance { def: DefId, substs: Substs }
struct Layout { size: usize, align: usize }
```

**Algorithm:** register `Instance{def, substs}` while lowering; iterate to fixpoint; `layout_of` with cycle detection (indirection required); re-run ownership/storage per instance; name-mangled symbols (`identity_i32`); generic bodies checked once against opaque params.

**Invariants:** every instantiated symbol has a concrete layout; no unresolved `Param` reaches codegen.

**Diagnostics:** E2201 infinite-size recursive type; E2202 instance-explosion warning.

**Tests:** `identity<T>` across types; generic structs/enums; nested generics; recursive-with-indirection.

**Risks:** code bloat / instance explosion; substitution correctness; enum layout/padding.

**Estimate:** 4w.

---

## Phase 23 — Advanced Alias Analysis

**Goal:** field-sensitive + interprocedural effects (design §13 levels 2–3).

**Depends on:** 12, 15, 17.

**Deliverables:** `analyses/alias`; abstract locations; function effect summaries.

**Data/API**
```rust
struct AbstractLoc { base: LocalId, path: Vec<ProjSlice> }
struct AliasSet { locs: FxHashSet<AbstractLoc> }
struct FnEffects { modifies: AliasSet, escapes: AliasSet, reads: AliasSet }
```

**Algorithm:** canonicalize places to `AbstractLoc`; points-to sets for handles/references; interprocedural effects via SCC fixpoint (shared with Phase 14). Feed Access Analysis (fewer false conflicts) and Storage Analysis (better owned/region classification). Three incremental levels as in design §13.

**Invariants:** sound (may include extra aliases; never omit a real one).

**Tests:** precision regression corpus; false-positive cases that must now pass (incl. a read-only virtual/interface dispatch under a live `for` collection region, rev 3 via phase 23); mutating dynamic dispatch still rejected.

**Risks:** scalability; summary fixpoint under recursion; soundness vs precision.

**Estimate:** 5w.

---

## Phase 24 — Interfaces / Extensions / Method calls / Overloads

**Goal:** behavior and contracts for user types, with compile-time polymorphism and static dispatch.

**Depends on:** 22, 23.

**Deliverables:** `interface` declarations (required + default methods), nominal `Type implements I { ... }`, `interface extends` composition, `extension` blocks, UFCS method calls, receiver access in contracts, explicit `overload` groups, `<T: I>` generic constraints, iterator protocol as a built-in interface.

**Algorithm:** nominal conformance with receiver-access variance; method/UFCS resolution order (inherent → impl → UFCS free fn), ties are errors; overload resolution by arity/types/access/generics/conversions with specificity `exact > constrained-generic > widening > unconstrained`; monomorphize defaults and generic constraints. No vtables.

**Invariants:** `implements` explicit; `extension` creates no subtyping; all calls statically dispatched; `for...in` never implies reflection.

**Tests:** `tests/methods`, `tests/interfaces`, `tests/overload`, iterator cases; compile-fail E2401–E2404, E2501–E2506, E2701–E2703, E2801–E2803.

**Risks:** method/overload ambiguity; scope creep toward classes.

**Estimate:** 6–8w.

**Status:** Partial — per-element interface-slice literal overload ranking and
the access-permissiveness tie policy as explicit E2702 (rev 6); constrained-
generic specificity ranking in the free-group resolver and the default `for`-
element `read` access (E2803 through a loop element) landed (rev 7);
`extension` method-overload generic-member ranking was a grammar **boundary** —
methods carried no type parameters (`function m<T>` was E0002; `extension Box<T>`
was E0202). The boundary is lifted by the frozen **Phase 48** rev 3 specification
(generic methods / generic `extension`); increment I1-A supplies method generics
(method-`where` failures reused E4201), and increment I1-B supplies block
generics, receiver-first inference, receiver patterns, and generic-member
overload ranking (lifting **E4808**, with the distinct method-`where` **E4804**).
Generic-bound receiver access remains (owner G08).

---

## Phase 25 — Classes: reference semantics

**Goal:** introduce `class` as an identity/reference type with frozen semantics.

**Depends on:** 24.

**Deliverables:** `class` parse/resolve/type-check; handle assignment semantics; nominal class subtyping/upcast rules (no slicing); reference-aware alias analysis; `move` over handles; class runtime (introduced with the Phase 26 work, which ungated class codegen).

**Algorithm:** a class-typed binding holds a handle; assignment/params copy the handle; alias analysis treats overlapping class handles as aliasing; upcasts are type-level and identity-preserving; class instances are GC-allocated handles (`tn_cnew_*`).

**Invariants:** `class` never becomes a value type; assigning a class value does not clone; upcast preserves identity; `class` does not imply GC.

**Tests:** parse/pretty; aliasing; upcast; compile-fail E2601/E2603/E2606/E2607; class runtime differential.

**Risks:** temptation of a value-semantics shortcut (forbidden).

**Estimate:** 4–6w.

**Status:** Partial — reference semantics + runtime done; alias-aware handle analysis and `move`-of-handle ownership deferred.

---

## Phase 26 — Class inheritance & virtual dispatch

**Goal:** running object model: single-inheritance layout and explicit virtual dispatch.

**Depends on:** 25, 16, 18.

**Deliverables:** `extends` layout (base fields first), base initialization order, `virtual`/`override` with deterministic slots, per-class vtables, `VirtualCall` in MIR, indirect calls in both backends, un-gate class codegen.

**Algorithm:** walk the base chain root-first to assign slots (override replaces, new virtual appends); emit vtables as function-pointer arrays; calls on an unknown dynamic class type lower to `VirtualCall{slot}`; provably concrete receivers may devirtualize.

**Invariants:** one base class; static dispatch by default; base-field prefix preserved under upcast; slot indices stable; Access semantics unchanged.

**Tests:** Animal/Dog/Cat dispatch; layout after upcast; compile-fail E2604/E2605/E2609 (rev 3: a derived method redefining a base `virtual` without `override`); codegen differential.

**Risks:** ABI churn; devirtualization soundness; init-order bugs.

**Estimate:** 6–8w.

---

## Phase 27 — Interface dynamic dispatch & generic constraints

**Goal:** complete runtime polymorphism and storage integration for handles.

**Depends on:** 26, 24, 18.

**Deliverables:** interface-as-value (fat pointer `{data, itable}`), object-safety checks, `InterfaceCall`, per-(type, interface) itables, heterogeneous collections, `<T: I>` static-after-monomorphization, storage integration (`Owned`/`Region`/`Traced`) for class/interface handles.

**Algorithm:** `coerce_to_interface(v, I)` builds the itable for `(typeof v, I)`; `value.m()` lowers to `InterfaceCall{slot}`; object-unsafe interfaces remain constraint-only; managed handles trace `data`.

**Invariants:** interface values dispatch only via itables; generic constraints dispatch statically; `implements` required before coercion; storage independent from dispatch.

**Tests:** heterogeneous `Drawable[]` (rev 3: run-pass + C/LLVM differential incl. `TN_GC_THRESHOLD=1` survival); single-value `let`/assign/`return` coercion (rev 4: run-pass + C/LLVM differential, plus an E2511 struct-`data` frame-escape compile-fail); the rev 8 escape extension over aggregates, interface-typed parameters, closures and interface-typed call results (`tests/interfaces/interface_value_struct_escape.tn`, compile-fail E2511); handle storage integration (rev 5: `--explain-memory` `lifetime: traced` run-pass and `--strict-memory` E2001 compile-fails); direct dynamic dispatch inside a `for` body over the collection (rev 6: run-pass + C/LLVM differential); static generic check; compile-fail E2506/E0301/E2511; codegen differential.

**Risks:** object-safety rules; GC tracing of fat pointers; ABI churn.

**Estimate:** 4–6w.

---

## Phase 28 — Partial / consuming moves

**Goal:** revisit the deferred consuming semantics together.

**Depends on:** 24.

**Status:** Partial (increments I1–I5, I7). Rev 3 recorded the staged increment
plan, feature-gate decision, and owner/dependency/trigger per increment; rev 4
landed the minimum coherent slice I1–I4 behind `--partial-moves` — move-path
model, partial field moves (`let move f = obj.f` with E2507/E2508/E2509),
exactly-once drop by sub-place neutralization, and reinitialization; rev 5 lands
the payload-level slice I5+I7 — pattern-level `move` of a direct payload of an
owned local enum/`Result`/`Optional` (`.Variant(move x)`, `Ok(move x)`/
`Err(move x)`, `if (let move x = e)`, `while (let move x = e)`) with the source
payload field neutralized in both backends (nested/non-local payload moves →
E2509). With the flag off, E0012/E0011 still reject the forms; `for move`
(E0010, I6) remains — see
[`phase-28-partial-consuming-moves.md`](plans/phase-28-partial-consuming-moves.md) §13.

**Deliverables:** partial field moves (landed, gated); pattern-level `move` / conditional payload move (landed, gated, bounded); `for move ... of`; consuming iterators; container partial-state semantics.

**Algorithm:** move paths with partially-initialized aggregates (landed; `Projection::Field` + `Projection::Payload`); per-sub-place drop handled by source neutralization (revs 4–5; per-field flags remain a future elision option); reinitialization rules (landed for a single field); pattern partial ownership (landed, bounded); larger CFG merge states (landed).

**Tests:** `tests/move/partial_field_*.tn` and `tests/move/pattern_move_*.tn` (run-pass, compile-fail E2507/E2508/E2509/E0011); C/LLVM differentials; `analyses` path-lattice, payload sub-place, E2507, and exactly-once unit tests; reinit after partial move (landed); `for move` (open).

**Risks:** largest semantic expansion; gate behind a feature flag.

**Estimate:** 6–10w.

---

## Phase 29 — Tooling / Optimization / MLIR

**Goal:** productivity + performance + final backend decision.

**Depends on:** broad.

**Deliverables**
- Formatter (AST + comment trivia; idempotence tests).
- LSP (`tower-lsp`): diagnostics, hover, goto-def, completion, inlay hints; incremental compilation introduced here.
- Test runner (`tn test`).
- Debug/profiler integration (DWARF from spans; documented `cdb`/`lldb` workflows).
- MIR opts (DCE, inlining, stack promotion, const-prop) + LLVM `default<O2>`; devirtualization where semantics are preserved.
- MLIR evaluation: time-boxed spike + ADR.

**Invariants:** optimizations preserve `read/write/move`; verify-after-opt gate at every step; formatter preserves AST meaning; C/LLVM lowering never alters Access semantics.

**Tests:** formatter goldens; LSP smoke tests; O0-vs-O2 differential on the run-pass corpus; package resolution.

**Risks:** incremental architecture; LSP latency; MLIR Windows build weight.

**Estimate:** 8–14w.

> **Deferred (2026-09-15).** Phase 29 is postponed in favor of the native
> vector/matrix/SIMD subsystem (Phases 30–34). `tn fmt` and `tn test` already
> ship; the LSP, debug/profiler, MIR/LLVM optimizations, and MLIR spike are
> backlog. See `docs/plans/CHANGELOG.md`.

---

## Phase 30 — Native vectors & matrices

**Goal:** mathematical `vec<T,N>`/`mat<T,R,C>` value types with static dimensions, lowered to SIMD.

**Depends on:** 3, 4, 6, 22.

**Status:** Done.

**Rev 5:** the `vec`/`mat` layout is fixed (D2/RC-11): `total = sizeof(T)·lanes`, `align = min(next_pow2(total), 16)`, `size = round_up(total, align)`, interior flat/contiguous with end padding — `vec3` 16/16, `mat3` 48/16, `mat4` 64/16, and both backends must agree (a size overflow is E0314).

**Rev 4:** the operator, element and math-built-in rules are fixed (only `+ - * /` and unary `-` for a `vec`/`mat`; `vec == vec`/`!=` → `bool`; a numeric element; a float-only vs int-or-float built-in split) — the audit found the previous text under-specified against the backends (A30-02/A30-04).

**Deliverables:** `TyKind::Vector/Matrix` with compile-time lane/dimension const-int type args; `vec2/3/4`, `mat2/3/4` aliases; constructors/splat/composition; indexing; `.x/.y/.z/.w` and swizzles; component-wise operators + scalar broadcasting; `dot/cross/length/normalize` + component-wise math built-ins; `mat*vec`, `mat*mat`, transpose; high-level HIR/MIR ops; LLVM `<N x T>` lowering and C scalar fallback.

**Invariants:** dimensions are static (design §46); `*` is component-wise, `dot` explicit; swizzle lanes in range; vectors/matrices are `copy`; padding lanes unobservable; verifier + analyses cover new rvalues.

**Tests:** run-pass math; compile-fail E3001/E3002/E3003/E3004; differential codegen (LLVM vs C).

**Risks:** const-int args touching generics; `vec3` codegen quality; C layout.

**Estimate:** 8–12w.

---

## Phase 30.5 — Lexer: `@` attribute token

**Goal:** reserve `@` as a single-character punctuation token (first slice of the
attribute subsystem).

**Depends on:** 30.

**Status:** Done. `Punct::At`; no parser/AST grammar (Phase 32).

**Estimate:** <1w.

---

## Phase 31 — Explicit SIMD & masks

**Goal:** portable `simd<T,N>`/`mask<N>` data-parallel types.

**Depends on:** 30.

**Status:** Done (surface deviations: no turbofish, so `simd(...)` infers its
element and `simd_load` takes an explicit lane-count constant).

**Deliverables:** lane arithmetic; comparisons → `mask<N>`; `select`/`any`/`all`/`none`; bounds-safe `simd_load`/`simd_store`; compile-time shuffle; `reduce_add/min/max`.

**Invariants:** `simd` ≠ `vec`; fixed static lanes; loads/stores bounds-safe; strict FP respected; verifier + analyses cover new rvalues.

**Tests:** run-pass SIMD; compile-fail E3003/E3001/E3004; runtime-fail bounds; differential codegen including multi-register fallback.

**Risks:** mask ABI; multi-register legalization.

**Estimate:** 6–8w.

---

## Phase 32 — Alignment & representation attributes

**Goal:** explicit `@align(N)`/`@repr(...)` with compiler-chosen alignment as default.

**Depends on:** 30.

**Status:** Done. Rev 4 (D6/A32-03) rejects `@align` on a field, a class declaration, or a global with **E3206** (those placements were accepted and silently discarded; real support is deferred). Rev 6 (A32-09) closes the alignment half of **E3202**: the 4096 cap (E3205) is the supported-target boundary and a weaker request is clamped (A32-06), so E3202 keeps only its `@repr` meaning. Rev 7 (A32-08) rejects `@repr(packed)` + `@align(N)` and `@repr(row_major)` + `@repr(column_major)` with **E3202**, and specifies `@repr(C)` + `@repr(packed)` as the C field set without padding.

**Deliverables:** lexer `@`; AST attribute lists; attribute parser; `@align`, `@repr(C|packed|column_major|row_major)`; validation (E3201/E3202/E3203/E3205/E3206; E3202 also covers contradictory layout combinations); alignment threaded through stack/owned/region/GC/static allocators and layout computations.

**Invariants:** alignment is a minimum; effective ≥ requested; every storage strategy honors it; annotations do not change type identity; packed+align specified or rejected.

**Tests:** run-pass alignment divisibility per storage; compile-fail E3201/E3202 (contradictory layout combinations)/E3203/E3205/E3206; unit layout tests.

**Risks:** allocator churn; C `_Alignas` portability.

**Estimate:** 6–9w.

---

## Phase 33 — Target features & floating-point modes

**Goal:** target selection + explicit FP modes.

**Depends on:** 30, 32.

**Status:** Done (caveat: the C backend stays strict under `@fast_math`).

**Deliverables:** `--target-cpu`, `--target-feature`, wire `opt_level` to clang on both backends; configurable LLVM triple; strict-FP default; `@fast_math` opt-in.

**Invariants:** strict FP default; fast math explicit and scoped; target flags do not change semantics; triple matches configuration.

**Tests:** unit `clang_args`; run-pass identity across targets; compile-fail E3301/E3302/E3303.

**Risks:** clang flag portability; fast-math observability.

**Estimate:** 3–5w.

---

## Phase 34 — Auto-vectorization & advanced SIMD

**Goal:** vectorize ordinary loops when proven legal; add advanced SIMD.

**Depends on:** 30–33.

**Status:** Partial — Loop Analysis + conservative `vectorize_legal` + `--emit-loops`;
reductions (`add`/`min`/`max`/`and`/`or`), element `widen`/`narrow`, saturating
`saturating_add`/`saturating_sub`, bounds-checked `gather`/`scatter`, LLVM
loop/SLP vectorizer gating (`!llvm.loop`), and native SIMD width are done.
The typed gate now proves origins, unit-stride indices and bounded ranges
for fresh local fixed/builtin-owning arrays and direct slices; f32/f64 pointwise,
integer copies, nonzero starts and guarded runtime bounds are covered. SIMD
load/store checks are overflow-safe inline LLVM guards. Recognized reductions and
unproven carried dependencies stay scalar; no blanket alias metadata is added.
Rev9 adds opt-in guarded dynamic Slice copies, rev10 explicit function-scoped
requests. Rev11 adds caller-proven0/1 private scalar routing (implemented/verified/measured), preserving original symbols/guards and unknown/larger/indirect calls.
The feature remains experimental/default off; no universal performance threshold.
Pending: half/bfloat16, deferred with owner **Phase 34** (with Phase 33 for the
target-feature interaction) and trigger: a software-emulation strategy or the
§12 feature-guard decision.

**Deliverables:** Loop Analysis (new); vectorization-legality queries from access/alias/escape/storage; LLVM loop/SLP vectorizer integration; gather/scatter, masked ops, native width, saturating, widen/narrow, half/bfloat16.

**Invariants:** no vectorization without proof; aligned accesses only when proven; `read/write`/alias respected; strict FP preserved; O0≡O2; AoS→SoA never silent.

**Tests:** loop-analysis units; O0-vs-O2 differential over the run-pass corpus; aliasing must-not-vectorize cases.

**Risks:** legality soundness; LLVM pass flags; `native` width type identity.

**Estimate:** 8–12w.

---

## Phase 35 — Type Packs + `TypeId` + `TypeMeta` + Type-`comptime`

**Goal:** variadic type abstraction + compile-time type introspection.

**Depends on:** 22, 24, 32 (rev 2).

**Status:** Partial — increments 1–4: build-local `TypeId` (`typeid_of(value)`
and `typeid::<T>()`), type-name metadata (`type_name_of(value)` /
`type_name::<T>()`, `ty::type_name` naming authority), explicit type arguments
(`size_of::<T>()`, `align_of::<T>()`) with E3506 for misuse, restricted
compile-time type iteration `comptime for T in [A, B] { … }` (E3504 body jumps,
E3505 bound), and variadic **type packs** (`struct Query<...Ts> {}`, pack
arguments at constructors, pack inference into generic functions, `comptime for
T in Ts`). Pack substitutions are encoded as a single `Tuple` `TyId` so
`Substitution` stays `Vec<TyId>`; a pack must be last (E3501). Access-qualified
pack elements (`Query<read Position, write Velocity>`) are part of type identity
through `TyKind::PackElement(inner, code)`, with `pack_access()` exposed inside
`comptime for` (E3502 for a qualifier on a non-pack slot). `TypeMeta<T>`
field/interface introspection is available (`field_count`/`field_name`/
`field_type_name`/`generic_arg_count`/`interface_count`/`interface_name`;
constant index, E3504 otherwise), plus attribute introspection
(`attr_count`/`attr_name`/`attr_arg_count`/`attr_arg_name`/`attr_arg_value`) over
Phase 32 structured attributes, including rendered argument values.
Non-constructor pack expansion is supported: `Ts...` splices a pack in a tuple
type (`(i32, Ts...)`) and in a type-argument list (`Query<Ts...>`), with E3502
for invalid expansion positions. Increment 12 completes the `TypeMeta`
layout/property fields: `T.Size`/`T.Align` resolve as `MetaField::Size`/`Align`
through the same structural-property path as `T.Copyable`/`T.Movable`/
`T.TriviallyRelocatable`/`T.NeedsDrop`/`T.FixedAddress`/`T.FixedAfterPin`
(compile-time only; enums keep the P0-2 layout fallback). Pending: the
`T.Attributes` list domain.

**Deliverables:** type packs (`...Name`), pack expansion, access-qualified pack
elements, restricted type-`comptime` over types/packs/`TypeId`/`TypeMeta`/
attributes/compile-time primitives, `TypeId<T>`, compile-time `TypeMeta<T>`;
substitutions gain `TypePack(Vec<PackElement>)`; monomorphization stays concrete.
Increment 1 delivers `typeid_of` and `type_name_of`.

**Invariants:** packs are compile-time only; no unresolved pack reaches codegen;
`TypeId` is build-local; `TypeMeta` is erased unless retained.

**Tests:** pack construct/expand/monomorphize; `typeid::<T>()` equality;
`comptime` evaluation; no pack/`Param` in MIR. Increments 1–4:
`tests/typepack/typeid.tn`, `tests/typepack/type_name.tn`,
`tests/typepack/turbofish.tn`, `tests/typepack/turbofish_bad.tn` (E3506),
`tests/typepack/comptime_for.tn`, `tests/typepack/comptime_for_break.tn`
(E3504), `tests/typepack/pack.tn`, `tests/typepack/pack_not_last.tn` (E3501),
`tests/typepack/comptime_for_not_pack.tn` (E3501), codegen differential
`typeid_of` / `type_name_of` / `explicit_type_args` / `comptime_for` /
`type_packs` / `pack_access_qualifiers` / `type_meta_fields` /
`type_meta_attrs` / `type_meta_attr_args` / `type_meta_layout` /
`pack_expansion`. Increment 12: `tests/typepack/type_meta_layout.tn` and the
`ty` unit test `layout_and_property_meta_fields`.

**Risks:** pack/const-generic interaction; instance explosion; `comptime`
termination/sandboxing.

**Estimate:** 8–12w.

---

## Phase 36 — Structured Attributes + Type Properties

**Goal:** semantic type metadata derived from structured attributes.

**Depends on:** 32 (rev 2), 35.

**Status:** Partial — increment 1: compiler-known `@fixed_address`,
`@fixed_after_pin`, `@type_guid("<uuid>")`, `@reflect` are validated and recorded
(E3601 malformed guid, E3602 duplicate guid, E3603 bad arguments, E3604 repeated
attribute; the removed `@address_sensitive`/`@non_movable` spellings report
**E3605**). The public surface is property-style (`T.Copyable`/`T.Movable`/
`T.TriviallyRelocatable`/`T.FixedAddress`/`T.FixedAfterPin`/`T.NeedsDrop`/
`T.Size`/`T.Align`) plus persistent identity (`T.type_guid()`); attributes use
the `attr_*` queries and name lookup (`T.has_attr("…")`,
`T.attr_index_of("…")`). `NeedsDrop` is derived from the Phase 16 ownership
predicate and shared from `ty` (increment 3). rev 4 reconciled the non-banner
sections with this landed surface. Pending: richer derivation rules; the
`@reflect` per-type/per-field and `@type_guid` value-form open decisions; and
retiring the internal snake_case `T.is_movable()`/`T.is_trivially_relocatable()`
aliases (owner Phase 35/36; dependency A3).

**Deliverables:** library-readable structured attributes; compiler-known
`@fixed_address`, `@fixed_after_pin`, `@type_guid`, `@reflect`; derived
`Movable`, `NeedsDrop`, `FixedAddress`, `FixedAfterPin` (`TriviallyRelocatable`
finalized in 37).

**Invariants:** `NeedsDrop` independent from relocation; `@fixed_after_pin`
disables automatic trivial relocation after the pin but not necessarily
movability; `@fixed_address` ⇒ not movable; properties derived after attributes
+ layout.

**Tests:** library attribute round-trip; property derivation tables;
`TypeGuid` uniqueness. Increment 1: `tests/typepack/type_properties.tn`,
`properties_guid_bad.tn` (E3601), `properties_guid_dup.tn` (E3602),
`properties_args_bad.tn` (E3603), `properties_repeat.tn` (E3604),
`tests/typepack/attr_lookup.tn`, `attr_lookup_bad.tn` (E3504), codegen
differential `type_properties` / `attr_lookup`. Increment 3: `ty` unit tests for
`needs_drop`; `type_properties` differential extended with a `string`-bearing
struct.

**Risks:** derivation divergence; persistence semantics.

**Estimate:** 6–9w.

---

## Phase 37 — Relocation + Generated Type Operations

**Goal:** physical relocation separate from semantic ownership moves.

**Depends on:** 36.

**Status:** Partial — increment 3: element-aware range relocation and complete
move-glue representation coverage. `T.move_range`/`T.relocate_range` carry the
static element type and select bulk `memmove` for `TriviallyRelocatable` elements
or a per-element `tn_move_range_<T>` loop calling the generated `tn_move_<T>`
helper; a `NonMovable` element is rejected (`move_range` **E3701**,
`relocate_range` **E4101**). The generated `tn_move_<T>` glue covers the inline
kinds with a concrete layout, including an access-qualified pack element
(`TyKind::PackElement`), which recurses into the type it wraps. Increment 2:
generated `tn_move_<T>` move glue in both backends, routed through the
`relocate(x)` intrinsic (`Rvalue::Relocate`): trivially-relocatable types lower
to `memmove`, movable but non-trivially-relocatable aggregates move field-wise
(bytewise components + recursive helper calls), and non-movable types are
**E3701**. Increment 1: `derive_relocation` (design §29) over attributes and the
physical inline representation, and the `T.TriviallyRelocatable` property.
rev 7: enum relocation properties combine the per-variant payload types
(`enum_payload_tys`), so an enum with a `@fixed_address`/`@fixed_after_pin`
payload matches the equivalent struct, and both backends emit tag-dispatching
enum move glue (G21).
Recorded deferrals (owners): custom `move` bodies (Phase 28/37; dependency:
custom move/relocate surface syntax) and pointer-level `relocate`/the E3702
source-drop check (Phase 40).

**Deliverables:** `TriviallyRelocatable`, `derive_relocation`, move glue,
drop-glue integration, `relocate`/`relocate_range`, generated
`drop<T>`/`move<T>`/`relocate<T>`/`copy<T>`.

**Invariants:** `TriviallyRelocatable` ⇒ `Movable`; `NeedsDrop` independent;
representation-aware derivation; partial moves separate; no double-drop.

**Tests:** heap-backed vs inline container relocation; non-movable rejection;
relocation stress. Increment 1: `tests/typepack/relocation.tn`,
`relocation_non_movable.tn` (E3701), codegen differential `relocation`.
Increment 2: `tests/typepack/relocation_move.tn`, codegen differentials
`relocation_move` / `relocation_move_helpers`. Increment 3:
`tests/typepack/move_range_non_movable.tn` (E3701), codegen differentials
`range_helpers_element_aware` and `range_move_helper_selection`, plus
`relocation_move_value_kinds` and `relocation_move_helpers_transitive_and_deduped`.
rev 7: `tests/typepack/enum_relocation.tn`, codegen differential
`enum_relocation`, and the `ty` unit test `relocation_through_enum_payload`
(G21).

**Risks:** over-permissive trivial relocation; glue duplication.

**Estimate:** 8–12w.

---

## Phase 38 — Runtime `TypeInfo` + Opt-in Reflection

**Goal:** compact runtime erasure metadata without forcing rich reflection.

**Depends on:** 37.

**Status:** Done (with recorded deferrals) — increment 1: `typeinfo::<T>() -> (id, size, alignment,
flags)` compact runtime descriptor (on demand), `typeinfo_flags::<T>()`, and
`@reflect`-gated `reflection_field_count`/`reflection_field_name`/
`reflection_field_type_name` (E3802 without `@reflect`). Increment 2:
pointer-based `T.typeinfo()`/`typeinfo::<T>() -> Ptr<i64>` to a deduplicated,
on-demand `{ id, size, alignment, flags, move_fn, drop_fn }` descriptor emitted
in both backends, with `move_fn`/`drop_fn` wired to Phase 37 move glue and
generated `tn_drop_<T>` glue; binary-inspection tests confirm no descriptor is
emitted unless requested. Increment 3: on-demand, deduplicated
`T.reflection() -> Ptr<i64>` to `tn_reflection_<T>`
`{ field_count, field_names, field_types, attr_count, attrs }` for `@reflect`
structs/classes/distincts, reusing the field `tn_typeinfo*` descriptors;
**E3802** without `@reflect`, **E3801** for no concrete layout. Increment 3
(rev 8, A38-01): the `attrs` list carries the retained attributes of the type (every
declaration attribute except `@reflect`, in source order) as `tn_attribute` records
with bool/int/string arguments. Pending (owners in the phase banner): typed
`TypeInfo` field accessor, `reflection::<T>()` explicit form, runtime field traversal,
and the symbol/float/type argument values of the retained attributes.

**Deliverables:** `TypeInfo<T>` (id/size/align/flags/move_fn/drop_fn), on-demand
descriptor emission, `ReflectionData<T>` behind `@reflect`; keep `TypeMeta`,
`TypeInfo`, GC descriptor, and `ReflectionData` separate.

**Invariants:** four layers distinct; rich metadata erased unless retained;
reflection opt-in; `TypeInfo` emitted only after move/drop/relocation are final.
rev 6: enum `TypeInfo` flags/`move_fn` follow Phase 37 rev 7's per-variant
payload derivation (G21).

**Tests:** erasure via `TypeInfo`; binary/symbol inspection (metadata cost).
Increment 1: `tests/typepack/typeinfo.tn`, `reflection_gate.tn` (E3802), codegen
differential `typeinfo`. Increment 2: pointer-based `tests/typepack/typeinfo.tn`,
codegen differentials `typeinfo`, `typeinfo_descriptor_on_demand`,
`typeinfo_no_reflection_without_reflect`. Increment 3:
`tests/typepack/reflection.tn`, `reflection_accessor_gate.tn` (E3802), codegen
differentials `reflection_descriptor`,
`typeinfo_no_reflection_without_reflect`. rev 6: enum `TypeInfo` flags/move_fn
checked by the `enum_relocation` differential (G21).

**Risks:** accidental always-on metadata; early emission.

**Estimate:** 6–9w.

---

## Phase 39 — Tuple Packs + Distinct Types + ZST

**Goal:** library ergonomics on top of the metadata infrastructure.

**Depends on:** 38.

**Status:** Done — the following are all implemented: `distinct Name = Base` strong types
(ABI-equal, type-distinct, explicit `distinct::<D>`/`underlying::<D>`, E3902 on
implicit mixing), zero-sized types (size 0 / align 1 with full identity,
attributes, `@type_guid`, reflection; E3903 for `address_of` on a ZST), pack-expanded
tuple item types (`items: (Ts...)`), `let (a, b) = t;` destructuring (including
nesting and `_`), and `for (p, v) of query` destructuring (E3901 on tuple arity
mismatch / non-tuple).

**Deliverables:** variadic tuples, tuple-pack expansion, destructuring,
`distinct Name = T`, zero-sized types.

**Invariants:** `distinct` ABI-equal/type-distinct; ZSTs retain identity with zero
storage; tuple packs preserve order/qualifiers.

**Tests:** `Query<...>` tuple item; `distinct Entity = u64`; ZST tag components.
Increment 1: `tests/typepack/distinct.tn`, `distinct_implicit.tn` (E3902),
codegen differential `distinct_types`. Increment 2: `tests/typepack/zst.tn`,
`zst_address.tn` (E3903), codegen differential `zero_sized_types`. Increment 3:
`tests/typepack/destructure.tn`, codegen differential `tuple_destructuring`.
Increment 4: `tests/typepack/for_destructure.tn`, `tuple_arity_bad.tn` (E3901),
codegen differential `for_destructuring`.

**Risks:** expansion growth; `distinct` conversion ergonomics.

**Estimate:** 6–9w.

---

## Phase 40 — Trusted Low-Level Operations + Pinning

**Goal:** a minimal auditable low-level memory boundary + pinning.

**Depends on:** 38.

**Status:** Done (with recorded deferrals) — increments 1–7: `trusted` declarations
(free fns + methods), `T.raw_read`/`T.raw_write`, `T.raw_offset`,
`slice.get_unchecked`, `Ptr<T>`/`NonNull<T>` (`from_address`/`address`/
`raw_read`/`raw_write`/`raw_offset`/`from_ptr`/`from_ptr_unchecked`/
`assume_aligned`), `Pinned<T>`/`pin`/`unpin` (`get`/`set`/`address`),
`T.raw_copy`/`T.raw_move` (`memcpy`/`memmove`), `T.raw_slice_from_parts`/
`from_raw_parts`, proof obligations E4003–E4008/E4010–E4011, and the tooling
`--trusted-report`/`--deny-trusted` (E4013)/`--trusted-budget` (E4014)/
`tn lint trusted` (E4015). Rev 6 reconciles the old `raw_ptr_cast` spelling to the implemented trusted `Ptr<U>.from_ptr(p)`. Deferred (frozen; owners in the phase banner):
`Layout` (Phase 41),
`ValidHandle`/`Initialized<T>`/`MappedMemory<T>` (Phase 40; selective
capabilities, `trusted-design-alignment.md` §10/§30), E4009 (Phase 40;
`trusted call` syntax), E4012 (cannot arise), debug-mode validation (Phase 40).
`AlignedPtr<T,N>` (G14) is no longer deferred: it landed under Phase 54 §2.11.

**Deliverables:** `NonNull<T>`, `Layout`, `alloc`/`dealloc`, `raw_read`/
`raw_write`, `copy_bytes`/`move_bytes`, `pointer_offset`,
`slice_from_raw_parts`, alignment checks; `Pin<T>`/`Pinned<T>`/`pin(move v)`
integrated with Storage Analysis.

**Invariants:** unsafe preserves type checking; narrow and not ECS-specific;
pinned values cannot be relocated; access rules still apply.

**Tests:** a `Vec`-like structure on the primitives; pin/address stability;
compile-fail E4001–E4004.

**Risks:** unsafe scope creep; pinning/relocation interaction.

**Estimate:** 8–12w.

---

## Phase 41 — Generic Storage Utilities

**Goal:** reusable library storage abstractions.

**Depends on:** 39, 40.

**Status:** Done (with recorded deferrals) — increment 1: `TypeSet<T...>` (`len`, `contains`,
`union`, `intersection`, `difference`, `is_subset_of`, `intersects`; E4104).
Increment 2: `RawColumn<T>` (`len`, `capacity`, `get`, `set`,
`get_unchecked`), typed allocation `T.allocate(count)`, and the trusted range
helpers `T.move_range`/`T.relocate_range` (E4101)/`T.drop_range`
(E4102/E4103). Increment 3: `RawColumn<T>::push` (functional update; fresh
`len + 1` buffer per call). Realized as compiler-provided generic builtins
(`TyKind::TypeSet`/`TyKind::RawColumn`) because the design's library-first route
needs a module system (S1) and `read T`/`write T` reference returns, which do
not exist yet (phase-41 rev 6, §11). Deferred (frozen; owners in the phase
banner): `get_mut`/`write T` accessors (reference return types; **E0302**/
**E0304** today), in-place capacity growth (mutable receiver), per-element move/drop glue
(Phase 28), library-source realization (module system S1; G11/G15). Stable
storage is delivered by Phases 37/40.

**Deliverables:** `TypeSet<T...>`, `RawColumn<T>`, typed allocators, typed
storage, `move_range`/`drop_range`/`relocate_range`, stable storage (library
facilities, not compiler primitives).

**Invariants:** library-level; relocation helpers honor Phase 37 properties; no
double-drop/use-after-move; no ECS-specific compiler hooks.

**Tests:** `TypeSet` set ops; `RawColumn` get/get_mut; `relocate_range`
trivial/movable/non-movable; stable storage.

**Risks:** premature compiler primitive promotion; trusted-code bugs.

**Estimate:** 8–12w.

---

## Phase 42 — Structural Metaprogramming: Meta Evaluation + Build Generation

**Goal:** compile-time power without making the type checker an interpreter
(`docs/design/structural-meta-build.md`).

**Depends on:** 35 (Layer A structural), 36.

**Status:** Done (blocked gaps recorded) — increment 1 (Layer A): `type predicate` declarations and
`where` structural input constraints evaluated at generic call sites
(E4201/E4203/E4204). Increment 2: `when` exhaustive structural selection, decided
during monomorphization (E4202). Increment 3: const comparisons over
compiler-known values (`T.Size`/`T.Align`) in predicates and `when`. Increment 4
(Layer B, part 1): `const NAME: T = <expr>;` compile-time constants folded by a
bounded constant-expression evaluator (E4213). Increment 5 (Layer B, part 2):
`meta function` declarations evaluated at compile time inside `const`
initializers, with a step/recursion budget (E4207) and a runtime-call rejection
(E4206). Increment 6: meta bodies with `let`/`if`/`else`, and meta functions are
not emitted by the backends. Increment 7: `const` staging into fixed-size array
lengths (`[T; N]`, E4214), plus fixes to `size_align` (`Array`/`Slice`) and C
fixed-size array typedefs. Increment 8 (Layer A): `for type F of T.Fields`
structural field iteration (concrete at HIR; a type parameter at
monomorphization; E3501 for a non-struct base). Increment 9 (Layer C): `build
input` capabilities — `items_with_attribute(@attr)` bound as a deterministic
value; `file(…)`/unknown → E4209, network → E4212. Increment 10 (Layer C):
`build generator NAME(inputs) { <items> }` declaration generation via a
driver pre-pass (E4208 budget; E4209 undeclared input; E4211 forbidden
declaration). Increment 11: direct `meta function` self-recursion reported at
resolution as a compile-time dependency cycle (E4210). Increment 12: `meta
function` bodies support loops/mutation (`while`/`loop`/`break`/`continue`,
assignment), budget-counted. Increment 13 (staging): `const` values parameterize
SIMD lane counts / matrix dimensions in type position (`vec<f32, LANES>`,
`mat<f32, R, C>`; resolves the earlier grammar deferral). Increment 14 (Layer A):
interface-satisfaction predicate operands `T.Implements(I)` (E4203 for a
non-interface). See **Gaps / deferred** below for the remaining blocked items
(const generics, method `where`, general query/worklist, `vec<…>(…)` ctors).

**Deliverables**
- **Layer A (structural, compiler-owned; completes Phase 35):** property-like
  facts (`T.Copyable`, `T.Movable`, `T.TriviallyRelocatable`, `T.FixedAddress`,
  `T.FixedAfterPin`, `T.NeedsDrop`, `T.Size`, `T.Align`, `T.Fields`,
  `T.Attributes`, `T.Interfaces`, `T.GenericArguments`); `where` constraints;
  exhaustive `when` selection (must end with `else`); `for type` finite
  heterogeneous unrolling over `T.Fields`/`Tuple.Elements`/`Enum.Variants`/
  `TypePack`/`GenericArguments`; `type predicate Name<T> = …` (restricted
  grammar, acyclic dependency DAG, `compile_error(…)`).
- **Layer B:** `meta function` value evaluation — deterministic, no ambient
  authority (no fs/network/clock/random/env/OS/FFI), resource-bounded
  (`MetaStepLimit`/`MetaRecursionLimit`/`MetaMemoryLimit`/`MetaEvaluationCountLimit`),
  produces values (never declarations), feeds topologically-later const-parametric
  declarations.
- **Layer C:** `build generator` / `build input` declaration generation with
  explicitly declared capabilities, transactional commit, declared-vs-observed
  dependency tracking, dynamic-dependency revalidation, and the v1 restriction
  that generated output cannot declare new `meta function`/`build generator`/
  `build input` declarations.
- **Architecture:** one unified compile-time query/dependency graph with an
  iterative worklist; uniform compile-time dependency-cycle diagnostics;
  convergence budgets; query-architecture behavior (memoizable,
  dependency-tracked, cycle-detectable, incrementally invalidated).

**Invariants:** the type checker never executes arbitrary user code; Layer A is
fully structural; `where`/`when`/type predicates are not user-implemented
interfaces; no ambient authority in B/C; cycles reported uniformly.

**Diagnostics:** E42xx (structural-predicate grammar, `when` exhaustiveness,
Meta/Build budgets, cross-layer violations, dependency cycles).

**Gaps / deferred (recorded):**
- **Const generics (implemented — Phase 54):** const generic parameters
  (`struct Foo<T, const N>` / `function f<const N>`) are now **Phase 54**
  (frozen rev 4; the const core, fixed-array values, the symbolic-const model,
  const predicates, `when`, and the Phase 48 I3 consumer are landed). Phase 42's
  const staging (`[T; N]`, `vec<T, N>`, `mat<T, R, C>`, `meta function`
  results) now shares the Phase 54 const-parameter model.
- **Method `where` clauses (implemented — Phase 48 I1-A/I1-B):** generic methods
  on `extension`/`implements` landed in Phase 48 increment I1-A, so a method `where`
  clause now constrains the method's own type parameters (a failure reports the
  distinct **E4804** since I1-B; I1-A reused E4201). Phase 48 I1-B additionally
  landed block generics, receiver-first inference, receiver patterns, and
  generic-member overload ranking (lifting **E4808**). The remaining Phase 48
  surface (interface/class generic methods) is increment I1-C, not Phase 42.
- **Unified query/worklist (partial):** the compiler realizes the required
  *behavior* with a staged pipeline (parse → driver generator pre-pass →
  resolve → ty → HIR → MIR) plus cycle detection for type predicates (**E4204**)
  and direct meta self-recursion (**E4210**), and deterministic budget errors.
  Generation is a **single pass** (generated declarations are not themselves
  scanned for further generators), which is consistent with the v1 restriction
  that generators may not declare build/meta definitions (**E4211**). An
  explicit memoized/incrementally-invalidated query graph and full
  declared-vs-observed dependency revalidation are deferred (design §52–§53
  leave the query engine as an implementation choice).
- **Explicit type-argument constructors** — `vec<T, N>(…)`, `simd<T, N>(…)`,
  and `mat<T, R, C>(…)` — are supported (phase-42 increment 15); `mat`
  arguments are column-major `R*C` scalars.

**Tests:** structural serialization over `T.Fields`; `DenseCompatible<T>`
predicate; Meta const feeding an array length; Build generator emitting
declarations; cycle/budget diagnostics.

**Risks:** layer-boundary erosion; unbounded expansion; cache/invalidation bugs.

**Estimate:** 10–16w.

---

## Self-Hosting Track (parallel; not phase-numbered)

Self-hosting is an explicit roadmap concern (`docs/design/design-alignment.md`
§23–§26), run alongside 35–42 rather than hidden in feature phases.

| Track | Deliverable |
|---|---|
| **S1 Modules / Packages** | module declarations, `import`, qualified dot paths, visibility, aliases, re-export, package boundaries, dependency resolution, cycle diagnostics |
| **S2 Dynamic Collections** | `Vec<T>`, `Map<K,V>`, `Set<T>`, `StringBuilder`, `ByteBuffer` as first-class stdlib facilities |
| **S3 Full Pattern Matching** | `match` expressions, guards, exhaustiveness/reachability, full `for` patterns, or-patterns |
| **S4 FFI / OS Interop** | `extern "C"`, filesystem, process invocation, environment, dynamic/static linkage (dedicated FFI design, not an ad-hoc whitelist) |
| **S5 Compiler Runtime Utilities** | arenas, index vectors, diagnostics buffers, path handling, source maps |
| **S6 Bootstrap Pipeline** | stage0 → stage1 → stage2 with stage1/stage2 equivalence checks |

Self-hosted code concentrates `trusted` code in small auditable modules
(allocators, FFI, process handling, mmap, LLVM C API wrappers, platform layers)
and should be auditable with a trusted-code report (Phase 40 tooling).

---

## Project — Archetype ECS Reference Library (validation)

**Kind:** validation project (library), not a compiler phase. See
`docs/projects/archetype-ecs.md`.

**Depends on:** 41 (+ 36–38 for metadata/relocation).

**Deliverables:** component registry, archetype storage + migration,
`Query<...>`/`With`/`Without`, `SystemAccess` + scheduler, commands; acceptance
tests design §67–§69.

**Invariant:** the compiler must not gain ECS-specific branches.

---

## Project — Self-Hosted Compiler Prototype (validation)

**Kind:** validation project (program), not a compiler phase.

**Depends on:** S1–S6, 42.

**Deliverables:** a TypedNative compiler front-end (lexer → parser → resolver →
type checker → HIR/MIR → codegen) written in TypedNative, bootstrapped through
S6 and checked for stage1/stage2 equivalence; trusted-code report over the
bootstrapped source.

**Invariant:** the prototype must not require compiler features beyond the
frozen specification; any gap is a spec/library gap, not a compiler special
case.

---

## 3. Invariant → Phase Map

| Invariant | Enforced by |
|---|---|
| No use-after-move | 9 |
| No double-free / double-drop | 16 |
| No dangling access | 11, 12, 13 |
| No read/write or write/write conflict | 12 (+23 precision) |
| No move during active access | 11, 12 |
| No managed object holding a shorter local | 15, 19, 21 |
| GC never masks an access conflict | 12, 13, 19 |
| Invalid MIR never reaches codegen | 6, 16, 22, 29 |
| `for...of` / `if let` / `while let` never implicitly move | 4, 13 |
| `for write` / `if let write` require real write access | 11, 13 |
| `for...in` never implies reflection | 24 |
| Patterns never hide partial moves (pre-28) | 4, 9 |
| `if let` temporary lives to end of branch; `while let` per iteration | 4 |
| Narrowing never changes ownership | 3, 4 |
| `implements` is nominal; structural shape never conforms | 24 |
| `extension` creates no subtyping or conformance | 24 |
| Receiver access cannot be strengthened by an impl | 24 |
| Method/overload resolution never picks arbitrarily (ties error) | 24 |
| `class` never becomes a value type; assignment copies the handle | 25 |
| Upcast preserves dynamic object identity (no slicing) | 25, 26 |
| `class` does not imply GC; storage stays independent | 25, 27 |
| `override` targets a compatible virtual/default method | 26 |
| Interface values dispatch only through itables | 27 |
| Generic `<T: I>` dispatch is static after monomorphization | 24, 27 |
| Optimizations preserve `read/write/move` | 29 |
| C/LLVM lowering never alters Access semantics | 7, 8, 29 |
| Vector/matrix dimensions are static; padding lanes unobservable | 30 |
| Vector arithmetic is component-wise; `dot` is explicit | 30 |
| `simd<T,N>`/`mask<N>` lane counts are static and safe | 31 |
| Explicit alignment is a minimum honored by every storage strategy | 32 |
| Strict FP by default; fast math is explicit | 33 |
| No vectorization without a legality proof; O0 ≡ O2 | 34 |
| Type packs are compile-time only; no unresolved pack reaches codegen | 35 |
| `TypeId` is build-local; `TypeMeta` is erased unless retained | 35 |
| `NeedsDrop` is independent from trivial relocation; `@fixed_after_pin` disables automatic trivial relocation after the pin | 36, 37 |
| `TriviallyRelocatable` ⇒ `Movable`; relocation is representation-aware | 37 |
| `TypeInfo` is emitted only after move/drop/relocation are final; metadata layers stay separate; reflection is opt-in | 38 |
| `distinct` is ABI-equal but type-distinct; ZSTs retain identity with zero storage | 39 |
| Unsafe is narrow and preserves type checking; pinned values cannot be relocated | 40 |
| Storage utilities are library-level; no ECS-specific compiler hooks | 41, ECS project |

---

## 4. Open Items (not frozen)

The active cross-phase queue and its acceptance criteria are maintained in
`docs/GAP_CLOSURE_PLAN.md` G01–G22. This section lists **unfrozen design
decisions**, rather than duplicating phase implementation gaps or historical
questions that have already been resolved. The 2026-09-25 **G16** disposition
pass assigned every item below a class (**Adopted** / **v1 non-goal** /
**Deferred**) with an owner, and deferred items a concrete trigger. The detailed
row-by-row registry (including resolved conformance items) is
`docs/design/README.md` → *Design debt disposition (G16)*; the two tables must
stay in sync. A draft owner does not freeze the draft.

| Decision group | Class | Owner | Trigger / boundary |
|---|---|---|---|
| Public ABI, linker symbols, C interop, vector/matrix by-value calls | **Adopted** | Draft Phase 49 (49A/49B resolved) | 49C's **G11** generated-root wiring is realized as of rev 5 (49C Partial); the frozen cross-phase revision text stays with P49-14. |
| C++ FFI, GPU interoperability | **v1 non-goal** | Future platform/GPU specification (Phase 49 follow-up; G14/G16) | A concrete C++/GPU consumer plus a target ABI/layout design. |
| Target-specific intrinsics | **Deferred** | Future platform-module specification (Phase 49 family) | A platform-module requirement with explicit target-feature guards. |
| Const generics, fixed-size array values, `AlignedPtr<T,N>` | **Adopted** | Phase 54 (frozen spec rev 4); Phase 40 `AlignedPtr` deferral reassigned here and landed (§2.11) | Phase 54 spec frozen at rev 4 (rev 2 resolved the E5401/E3506/E5406 boundary; revs 3–4 settled the `[T; N]`/`Array<T, N>` identity); the const core, fixed-array values, `AlignedPtr`, the symbolic-const model, const predicates, `when`, and the Phase 48 I3 consumer are implemented (see the roadmap row); 54-B1/B2 stay blocked on Phase 50/S2; dependent frozen rules (1/3/22/30/31/42/45/49/50) revise through their own spec changes when implementation lands (G09/G10/G14). |
| Generic methods, method `where`, extension activation | **Adopted** | Phase 48 spec rev 1 → 8 (depends on Phase 54) | P48-12b **closed** (Phase 24 rev 9 / Phase 43 rev 8); implementation staged (I1-A landed — rev 3 adds E4808 for generic overload members and reuses E4201 for method `where`; rev 4 freezes the required std-library `Result.map_error` generic extension; rev 6 lands I4; rev 7 records the `Result.map_error` prelude exemption from the module-scoped active set; rev 8 lands I1-C — interface/class generic methods, E2506 object-safety rejection, E4809 generic-virtual guard, E4810 bound-call generic-method guard; I2 named/exported activation migration landed (Phase 43 rev 8 removes containing-module activation; explicit named-extension import activation, qualified calls, E4806/E4807); I3 remaining); method `where` feeds G10. |
| Class constructors/base initialization | **Deferred** | Phase 25/26 open decisions | A class-constructor surface design. |
| Abstract classes/methods | **Deferred** | Phase 26 open decisions | An abstract-surface/vtable design. |
| `final`/`sealed`; class/interface variance | **v1 non-goal** | Phase 26 open decision (interfaces §22) | A closed-world or variance design; v1 subtyping is nominal. |
| Downcasting/RTTI | **Deferred** | Phase 26 out of scope / Phase 38 metadata | A runtime type-test/downcast design layered on Phase 38. |
| Stable class/interface ABI | **Adopted** | Draft Phase 49 / Phase 53 | 49A `CLayoutEligible`/`CReprEligible`; the Phase 53 wire contract is a draft. |
| Generalized effects | **Deferred** | Phase 23 (`FnEffects`/`ConflictResult`, G04) + future effects Specification | Library-level `SystemAccess` metadata proving insufficient in real programs (ECS §57). |
| Value-level pack expansion | **v1 non-goal** | Phase 35/42 (type-level expansion only) | A concrete variadic value/argument use case. |
| Collection APIs, library-vs-builtin storage surface | **Adopted** | Phase 50 (spec rev 78, **Done (with recorded deferrals)**) / S2 | Phase 50 landed (v1 collections/codec/I-O surfaces exist; `core.range` stays a seeded compiler-known representation per P50-10, and every residual carries an owner); S2 dynamic collections. P50-08 fixes v1 `Map`/`Set` (Deque + others deferred); P50-07 now fixes the allocator/capability/OOM/`Rc`/`Arc` rules (§5.1–§5.9); S2 remains gated on the `Vec`/`Array` name+representation and the P50-07 implementation residuals R1/R2/R4/R6. |
| Optimizer transformations (vec §56 optimizer responsibilities), flow-sensitive devirtualization | **Deferred** | Phase 29 (Deferred) | Performance work resumes with a named target; every optimization preserves `read`/`write`/`move`. |
| Moving GC, precise LLVM stack maps | **v1 non-goal** | Phase 18 (non-moving, conservative roots) / Phase 47 gate | A Phase 47 runtime requirement proving the non-moving/conservative model insufficient (G13). |
| `??`, struct shorthand, remaining control-flow surface | **Adopted** | `design-alignment.md` A9–A10; Phase 1 surface / Phase 46 patterns | Implementation tracked in §2.1's alignment backlog; full match/patterns are Phase 46 (G07). |
| Open-ended ranges, `managed` ordering | **Adopted (resolved)** | Phase 1 locked surface (`storage? access?`; all open range forms in the parser) | — |
| C-style `for` | **v1 non-goal** | Phase 1 (`E0013` diagnostic) | A grammar decision plus a concrete need; `while`/`loop`/`for…of` cover v1. |
| Iterator protocol details | **Adopted** | Phase 24 (built-in interface); consuming iteration Phase 28 I6 / Phase 47 | Phase 47 stage gate for consuming parallel iteration (G13). |
| `Slice` covariance | **v1 non-goal** | Phase 50/S2 + Phase 54 (C4) | A subtyping/lifetime design; no covariance rule in v1. |
| Aligned SIMD load/store opcodes | **Deferred** | Phase 34 | A source surface needing explicit aligned load/store beyond the inferred `@align` path. |
| Explicit alignment assertions | **Adopted** | Phase 40 (`Ptr<T>.assume_aligned`) | — |
| `T.Variants` / snake_case type-receiver aliases | **Deferred** | `T.Variants`: Phase 46 follow-up with 35/42; aliases: Phase 35/36 | An adopted enum-introspection surface; alias retirement with the `T.*` property migration. |
| `distance`/`reflect`/`lerp` (phase-30 §2) | **Deferred** | Phase 30 open decision / Phase 50 library | A vector-builtin or library-function decision; no source surface today. |

`docs/design/README.md` is the conformance registry for individual Design
sections. Retired questions such as native SIMD width, `extension` overloads,
handle move, turbofish, and pointer-based `TypeInfo` must not be re-opened by
older prose in this roadmap.

---

## 5. Per-Phase Definition of Done

Each phase is complete only when:
1. Implementation compiles on Windows (`x86_64-pc-windows-msvc`).
2. Tests live in the matching `tests/<area>/` directory and pass.
3. Any new `--emit-*` output is implemented and snapshot-tested.
4. New diagnostics carry spans and stable codes.
5. CI is green.
