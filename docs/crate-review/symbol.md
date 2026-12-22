# Crate review — `symbol`

## 1. Scope and metrics

| File | Lines | Role |
|---|---:|---|
| `crates/symbol/src/lib.rs` | 27 | `Symbol` type alias, `sym` constructor, 2 unit tests |
| **src total** | **27** | |

**PROJECT_STRUCTURE.md accuracy:** the Foundation row (`docs/PROJECT_STRUCTURE.md:21`) says the crate owns "Interned identifiers (`Symbol`)". **Inaccurate.** There is no interning: `Symbol` is `Rc<str>` and `sym` allocates a fresh reference-counted string on every call (`lib.rs:10-14`). The crate's own doc comment is honest about this — "The MVP uses a reference-counted string as a `Symbol` … Later phases may swap in an integer-backed interner without changing call sites" (`lib.rs:2-5`) — so the *documentation inside the crate* is correct and only the project-structure summary overstates it. The table should either say "reference-counted identifier strings (`Symbol`; interning deferred)" or the interner should exist.

## 2. Responsibility and API surface

**Owns:** the identifier type threaded through every AST/HIR/MIR/type/table node.

**Consumers:** ~30 modules across `ast`, `lexer`, `resolve`, `ty`, `hir`, `mir`, `pkg`, `build`, `analyses`, `ffi-gen`, `driver` (verified by grep). This is one of the two most-depended-on foundation types alongside `span`.

**Public surface:** `pub type Symbol = Rc<str>;` and `pub fn sym(text: &str) -> Symbol`. That is the entire API. It is a concrete type alias rather than a newtype, so `Symbol` is interchangeable with `Rc<str>` and with `Arc<str>` at every call site — which is what makes the deferred swap cheap *and* what makes the current `!Send`/`!Sync` propagation invisible.

## 3. Architecture and design assessment

**Interning design.** None. `sym` is `Rc::from(text)`, so two `sym("user")` calls produce two distinct allocations that compare equal by content (`Rc<str>` derives `PartialEq` by value, not by pointer). This is a deliberate, documented MVP choice (`lib.rs:2-5`), and it is defensible: correctness never depends on interning here, because equality is by content and hashing is by content.

**Is it a correctness risk?** No. Every property the compiler needs from an identifier — content equality, content hashing, cheap clone (a refcount bump), printable — holds. I found no code that depends on pointer identity or on a `Symbol`'s numeric id being stable across a session.

**Is it a bottleneck?** Yes, mildly and pervasively. Every `sym()` call is a heap allocation and a copy of the string bytes; in the resolver, `DefTable`, and `TyCtx` this happens on every lookup that constructs a name. The alternative (`Arc<str>` plus a global interner, or a `u32` index) would turn those into a refcount bump or an integer copy. Cloning an existing `Symbol` is already cheap. Because the crate is a *leaf with a type alias*, the eventual change is mechanical at the ~30 use sites, which is exactly what the doc comment claims.

**The real constraint is `Rc`, not the missing interner.** `Rc<T>` is `!Send + !Sync`, so every type that owns a `Symbol` — `ast::Node`, `hir`/`mir` data, `TyKind`, `DefTable` entries, `TypeTables`, `Diagnostic`, `ActionKey` inputs — is `!Send`. The workspace currently spawns no threads in the compiler (the only `std::thread` uses are in `runtime-c` runtime tests and one `codegen.rs` test), so nothing is blocked today. But the crate's own roadmap ("later phases may swap in an integer-backed interner") is the *only* lever available for parallel analyses or a parallel resolver, and it is not recorded as a dependency anywhere in `docs/` — which means a future parallel-slice increment would discover the constraint by hitting a `!Send` compile error rather than by reading a plan. Switching to `Arc<str>` today would be a one-line change that preserves every property and removes the latent blocker.

## 4. Findings

`[P3]` **`Symbol` is `Rc<str>`, which makes every compiler data structure `!Send`/`!Sync` with no recorded dependency on the interner swap** — `crates/symbol/src/lib.rs:7-14`. The type is `pub type Symbol = Rc<str>`, so `ast::Node`, `mir::Body`, `ty::TyKind`, `resolve::DefTable`, `diag::Diagnostic` and every other `Symbol`-holding type inherit `!Send`/`!Sync` transitively. No compiler code spawns threads today, so nothing is broken; but any future parallel analysis (the workspace has an `analyses::db` revision cache that would be a natural parallelization target) or a future `Arc`-based interner requires touching ~30 modules, and the constraint appears nowhere in `docs/plans/` or `docs/PROJECT_STRUCTURE.md`, so it would be discovered as a confusing compile error rather than as a known design decision. Fix: switch the alias to `Arc<str>` (a one-line change with identical semantics for every current call site, since `Rc` and `Arc` share the method surface used here), and record the interner swap as a deferred item with an owner.

`[P3]` **PROJECT_STRUCTURE.md describes `Symbol` as "interned" when no interning exists** — `docs/PROJECT_STRUCTURE.md:21` versus `crates/symbol/src/lib.rs:10-14`. The crate's own doc comment correctly describes `Rc<str>` as an MVP placeholder, so the discrepancy is only in the summary table. Impact is documentation-only, but AGENTS.md designates that table as the starting point for crate responsibility, and an agent reading it would assume symbol identity is integer-stable (and, for example, use a `Symbol` as a cache key expecting pointer identity). Fix: reword the row to "reference-counted identifier strings (`Symbol`); interning deferred".

## 5. Spec conformance

Foundation crate with no governing phase spec. Applicable:

| Source | Verdict |
|---|---|
| `docs/PROJECT_STRUCTURE.md:21` — "Interned identifiers (`Symbol`)" | **Inaccurate** (see §4). The crate itself is self-consistent. |
| AGENTS.md "Zero external dependencies" | Conformant; no dependencies at all. |
| `docs/ENGINEERING.md` ENG-2.3 (prefer types that make contradictory states unrepresentable) | The type alias leavesthe door open to `Arc`/`Rc` interchange, which is a documented migration path rather than an invariant violation. No finding. |

## 6. Test coverage

**Unit tests in the crate:** 2 (`lib.rs:20-32`) — equality by content and cheap-clone equality. Adequate for 27 lines; there is nothing else to test in a type alias.

**What has no test:**
- Nothing meaningful. The behaviour is fully characterized by the two tests. The only untested property is the negative one (`sym("a") is not pointer-identical to sym("a")`), which is an implementation detail rather than a contract.
- No test pins `Send`/`Sync` (or their absence), so a future accidental change of the alias would not be caught — a two-line `static_assert`-style test would pin whichever direction is chosen.

## 7. Risks and technical debt

1. **Latent `!Send` propagation (P3, §4).** No owner recorded; trigger any parallel-analysis increment on `analyses::db` or a parallel resolver.
2. **Allocation-per-`sym()` cost (P3).** No owner; trigger a profiling pass on a large workspace (a 70k-line codebase is already in the ENG-6.1 rationale as the scale of concern).
3. **Documentation inaccuracy (P3, §4).** Owner: whoever maintains PROJECT_STRUCTURE.md.

## 8. Recommendations

1. Change `pub type Symbol = Rc<str>` to `Arc<str>` — one line, no semantic change for any current call site, and it removes the latent `!Send` blocker for parallel work.
2. Add a compile-time assertion (`fn assert_send<T: Send>() {}` in a test) for whatever direction is chosen, so the property is pinned rather than accidental.
3. Reword the PROJECT_STRUCTURE.md Foundation row to describe `Symbol` accurately and record the integer-interner swap as a deferred item with an owner and a trigger.
4. If the interner is ever introduced, keep it behind the same alias so the ~30 use sites stay unchanged, as the crate doc already promises.
