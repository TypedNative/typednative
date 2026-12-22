# Phase 43 — Modules, Files, Imports & Module Visibility

> **Revision:** 18 · **Spec:** frozen
> **Revision 18:** reconcile P43.13.2 with provider/source identity invariants and Phase44 namespace aliases; canonical loader ownership prevents cross-package/product identity collapse.
> **Implementation status:** Done (with recorded deferrals) — detalhes e histórico: [`docs/status/phase-43.md`](../status/phase-43.md)

<!-- revision-notes -->
> **Revision:** 17 (frozen) - rev 17 (LSP F0a, 2026-11-21): an import declares the exact spans
> tooling needs. `ImportDecl` and `CImportDecl` carry `segment_spans` (one per path segment) and
> `alias_span`; `ImportBinding` carries `local_name_span` (the alias, or the last path segment),
> `path_spans` and `alias_span`. The whole import span is unchanged, imports still create no
> definitions, and no visibility or resolution rule changes. Implemented 2026-11-21; import tests
> pin the exact spans. CHANGELOG 2026-11-21.
>
> **Revision:** 16 (frozen) - rev 16 (S20, 2026-11-16) records that Phase 48 rev 15 made one class of extension pack active through a module import: a pack declared by the module that declares its **receiver type** is active in any module that reaches that module by import. Every other pack keeps this phase's rule - an import of a module other than the pack's activates nothing - and import visibility stays non-transitive: names are not re-exported through a transitive import, and a consumer of a re-exporting module must import the re-exported **name** (invariant 4) or the pack's module. A group import is one import per name, so each item participates in activation exactly as the single-import form does, and an alias changes the local name only. No other rule moved. CHANGELOG 2026-11-16.
>
> **Revision:** 15 (frozen) - rev 15 (S22, 2026-11-15): **a one-name re-export**. `export import a.b.Name;` publishes the imported declaration under its own name, so a consumer imports it from this module without reaching its defining one and a library's module layout can move without breaking every importer. The published entry names the **defining module's** `DefId`, so identity is unchanged (invariant 2 of §6 still holds: an import creates no definition) and every name in scope stays traceable to one line. Only an `export`ed declaration can be re-exported, and the refusals are **E4306**: an alias (`export import a.b.Name as P;`), a group (`export import a.b.{X, Y};`), a module (`export import a.b;` - a module binding is private to its importer) and a generated C namespace. Re-exporting an `internal` declaration is **E4416**: it is package-visible, and the export map is consulted before the package check, so publishing it would hand it to another package. Re-exports apply to a fixpoint before import targets are bound, so a chain (`a` re-exports from `b`, `b` from `c`) resolves in one pass. Tests `tests/modules/re_export/` (type, function and named extension through one intermediary module), `re_export_alias_e4306.tn`, `re_export_module_e4306/`, `re_export_internal_e4416/` and the parser unit test `export_import_is_a_one_name_re_export`; CHANGELOG 2026-11-15.
>
<details><summary>Notas de revisão (histórico; podem conter regras normativas — texto original preservado, ver também o status file §8)</summary>

> **Revision:** 14 (frozen) — rev 14 (Phase 55 rev 15): **E4311 is retired.** Its only emitter was the
> Phase 42 generator expansion (`resolve::loader::expand_generators`), and a `build generator`
> declaration is now rejected at parsing with **E5508** (Phase 55 §2.4). Generating an
> `import`/`export` has no remaining path: an item-level block forbids an `import` with **E5507**,
> and the module graph is frozen for every other form. The number is not reused.
> **Revision:** 13 (frozen) — rev 13 (owner request 2026-11-10, surface review item A6: `import a.b.{X, Y as Z};` is one import per listed name; a group needs at least one name and does not nest). Earlier: rev 12 (A43-04; text only, no behaviour change): §3 states the model as built. `SourceRootId` is not part of the model: a root is identified by its package and namespace-root name (rev 7), and the type in `modules.rs` is unused; `DefData` carries **no** `module` field: a definition's module is derived from the source of its span (`ModuleGraph` maps a `SourceId` to its module). The cross-module mangling of §5 is implemented (private homonyms in different modules build and run on both backends); only a *public* ABI for it is out of scope. The corrupted token in the resolve hand-off line is fixed.
>
> **Revision:** 11 (frozen) — rev 11 (A43-03): step 5 (exported API visibility, **E4307**) also covers an exported `extension`: its receiver type, block generics and bounds, `where` clause and method signatures may not name a same-module declaration that is not exported (`export extension Ext for Priv` is E4307). Fixture `tests/modules/export_leak_extension.tn`.
>
> **Revision:** 10 (frozen — rev 10 documents the reserved **warning** range and adds **W4302** for an import binding that shadows a built-in type name (A43-05); rev 9 extends the reserved-root set of **E4313** to `core`/`alloc`/`std` for the Phase 50 standard-library layers; rev 8 is the Phase 48 extension-activation migration; rev 7 from the design)

</details>
> **Dependencies:** Phase 2, Phase 22, Phase 40, Phase 42
> **Inputs:** multi-file source tree, one logical project source root, `std` logical root
> **Outputs:** `ModuleId`/`ModuleGraph`/`ExportMap` in `resolve`, module-aware parser/AST, codegen mangling, multi-file `tn build`
> **Estimated effort:** 3–5 weeks

---

## 1. Objective

Introduce the first real multi-file compilation model. Every `.tn` file defines exactly one namespace; `import` creates only a lexical binding to a module or declaration that already exists with a unique identity. Imports reveal dependencies instead of hiding them: visibility is non-transitive, there is no re-export, no wildcard, no relative filesystem imports, and no runtime module semantics. Package management (manifests, fetching, workspaces) is explicitly deferred to Phase 44.

---

## 2. Scope

**In scope**
- `ModuleId`, `ModulePath`, file→namespace mapping (a root is a package plus a namespace-root name, rev 7), `ModuleGraph` discovery and freeze.
- `import path;` / `import path as alias;` / `import path.Item;`, top-level `export` visibility.
- A **one-name re-export**, `export import path.Item;` (rev 15).
- Cross-module name resolution (module namespace alongside type/value), qualified dot paths.
- Import-cycle rejection, path collisions, alias collisions, export API visibility validation.
<a id="P43.4.u2"></a>
- Module-aware symbol identity, module-aware codegen mangling, intrinsic mapping by `DefId`.
- Extension (`extension`) **activation** is explicit: locally declared extensions and explicitly imported named exported extensions participate in method lookup, and so does a pack declared by the module that declares its **receiver type** once that module is reached by an import (Phase 48 §5.6 rev 15). Importing a module other than the pack's does not activate it; importing only a module that re-exports the type does not either — import the re-exported name or the pack's module (Phase 48 §5.6–§5.8).
- Pretty-printer/fmt support; `SourceMap` ↔ `ModuleId` integration.

**Out of scope** (belong to Phase 44 or later)
- Package manifest, registry, semver, lockfile, workspaces, path aliases, multiple user-defined roots.
- Wildcard imports, a **grouped** or **aliased** re-export, re-export of a module or of an `internal` declaration, relative `../../` imports, `public`/member visibility redesign, package-private.
- Module initialization, top-level execution, runtime module objects, incremental compilation.
- Per-module object files or a stable public ABI.

---

## 3. Data model

Language-neutral shapes of the artifacts this phase consumes/produces:

<a id="P43.3.u1"></a>
<a id="P43.3.u2"></a>
<a id="P43.3.u3"></a>
<a id="P43.3.u4"></a>
```text
ModuleId(u32)
ModulePath     = [Symbol]
ModuleData  { id, path, source: SourceId, imports: [ImportDecl], exports: ExportMap }
ModuleGraph { modules: IndexVec<ModuleId, ModuleData>, by_path: Map<ModulePath, ModuleId> }
ImportBinding { local_name: Symbol, local_name_span: Span,
                path: [Symbol], path_spans: [Span],
                alias: Option<Symbol>, alias_span: Option<Span>, span: Span }
ImportTarget  = sum { Module(ModuleId) | Def(DefId) }
ExportMap    { items: Map<Symbol, DefId> }          // owned declarations + one-name re-exports
                                                    // (rev 15: the entry is the defining DefId)
DefData      has no `module`: a definition's module is the module of its span's source (rev 12)
Res          = sum { Module(ModuleId) | Def(DefId) | Err }
SourceMap    gains SourceId ↔ ModuleId mapping
```

One `.tn` file defines exactly one namespace; there is no `ModuleDecl` AST node. Declaration identity is unique and independent of imports — aliases never create a second `DefId`, `TypeId`, or reflection identity. Module identity is `LogicalRoot + RelativeModulePath`, never an absolute filesystem path (Phase 44 compatibility).

---

## 4. Interfaces

- **To Phase 2/resolve:** the two-pass resolver (collect items, then resolve bodies) extends to the whole graph; a definition's module is derived from the source of its span; imports bind via `ImportBinding`, never creating defs.
- **To ty:** unchanged — aliases produce identical `TypeId`; monomorphization keys on `DefId + substitutions`.
<a id="P43.4.u1"></a>
- **To codegen:** mangling includes root/package + module + `DefId` + instance; not a public ABI. Module boundaries are semantic, not backend translation-unit boundaries (whole-program lowering allowed).
- **To Phase 42:** build generators may generate declarations inside already-known modules only; they may not add modules, imports, graph edges, or roots. Order: discover imports → freeze `ModuleGraph` → run generation.
- **To Phase 44:** `ModuleId = LogicalRoot + RelativeModulePath` so named roots/aliases can be added without changing import semantics.
<a id="P43.4.u3"></a>
- **To Phase 48:** an explicit import whose target is a named exported extension adds its `ExtensionDefId` to the importing module's active set (rev 8); this is independent of ordinary module/item visibility.

---

## 5. Algorithm

<a id="P43.5.1"></a>
<a id="P43.5.12"></a>
1. Root source → load → parse → discover imports recursively (`SourceRoot + ModulePath → SourceFile`) → construct `ModuleGraph` → detect path collisions → detect import cycles → **freeze graph**.
<a id="P43.5.3"></a>
2. Collect top-level definitions in all modules; build `ExportMap` per module (owned declarations only).
   2b. (rev 15) Apply the one-name re-exports to the parent module's export map, to a fixpoint,
   before any import target is bound - so a re-export chain resolves in one pass.
3. Resolve import targets; insert `ImportBinding`s into the module's lexical environment; reject collisions.
<a id="P43.5.4"></a>
4. Resolve bodies (module namespace consults bindings + fully qualified root-known paths); enforce non-transitivity — only direct imports are visible. Extension activation is separate (rev 8): an explicit import of a named exported extension activates it; a containing-module import does not (Phase 48 §5.6).
<a id="P43.5.5"></a>
5. Validate exported API visibility: an exported signature may not expose a lower-visibility declaration. An exported `extension` exposes its receiver, generics, `where` clause and method signatures (rev 11).
6. Type checking → HIR → MIR → analyses → codegen as in Phases 3–8; four semantic axes unchanged across boundaries.

<a id="P43.5.6"></a>
<a id="P43.5.7"></a>
<a id="P43.5.8"></a>
<a id="P43.5.9"></a>
<a id="P43.5.10"></a>
<a id="P43.5.11"></a>
Edge cases: duplicate exact imports (warn + dedupe); same local name binding two targets (error); `Math.tn` vs `math.tn` case collision (diagnosed even on case-sensitive hosts); invalid filename segments (`my-file`) diagnosed, never normalized; `std` root reserved and unshadowable.

---

## 6. Invariants

1. One file ↔ one stable `ModuleId`; identity derivable from root + relative path.
<a id="P43.6.2"></a>
2. An import never creates a new `DefId`/`TypeId`; alias and original resolve identically.
3. Import visibility is non-transitive. Extension activation is explicit and declaration-granular, with the rev-16 same-module case: a pack declared by its receiver type's own module is active in every module that reaches that module by import (rev 8/16; Phase 48 §5.6).
4. `ExportMap` holds owned declarations and one-name re-exports; a re-exported entry is the **defining** module's `DefId`, so identity and non-transitivity are those of the declaration, and only an `export`ed declaration can be re-exported.
<a id="P43.6.5"></a>
5. No import has runtime semantics; no top-level executable statements.
<a id="P43.6.6"></a>
6. Imports do not alter Access/Storage/ABI semantics of declarations.
<a id="P43.6.7"></a>
7. Phase-42 generators cannot mutate the frozen module graph.

---

## 7. Diagnostics

Reserve `E43xx`:

| Code | Meaning |
|---|---|
| E4301 | module not found (with searched root + expected path) |
| E4302 | invalid module path |
| E4303 | import cycle (with cycle chain) |
| E4304 | duplicate/conflicting import binding |
| E4305 | item is not exported (with definition location); extension activation is reported separately by Phase 48 E4806 |
| E4306 | this re-export form is unsupported: an alias, a group, a module target or a generated C namespace (rev 15; `export import a.b.Name;` is the supported form) |
| E4416 | re-export of an `internal` declaration (package-visible, not exportable; rev 15) |
| E4307 | exported API leaks private declaration |
| E4308 | module path collision |
| E4309 | import alias collision |
| E4310 | ambiguous qualified path |
| E4311 | (retired, Phase 55 rev 15) generated import/module declaration not allowed - the `build generator` form is gone; the number is not reused |
| E4312 | invalid source filename/module segment |
| E4313 | reserved standard-library layer root (`core`/`alloc`/`std`) collision (Phase 50 I1 extends the reserved set beyond `std`) |
| E4314 | top-level executable statement is not allowed |
| E4315 | wildcard import is not supported |
| E4316 | relative filesystem import is not supported |

Reserve the same range for **warnings** (`W43xx`), which never fail a build:

| Code | Meaning |
|---|---|
| W4301 | duplicate import (the second is ignored) |
| W4302 | an import binding shadows a built-in type name |

`W4302` covers both spellings — `import m as i32` and an import whose last segment
is a built-in name (`import alloc.string`) — because the binding wins in
*expression* position (`i32.typeid()` resolves `i32` to the module, so the
built-in member is unreachable) while the type name keeps working in *type*
position. The declaration is legal and the import is still bound; the warning
asks for a non-shadowing alias. **E4304** stays the error for two import bindings
of one name.

---

## 8. Test plan

- run-pass: local/nested module imports, module + item aliases, direct item usages, non-transitive visibility correct when all imports present; same `DefId`/`TypeId`/`TypeInfo` through multiple aliases; cross-module generics identity; C + LLVM differential multi-module program.
- compile-fail: E4301–E4316 matrix, each from the §56-style examples; duplicate import (WARN dedupe); the re-export refusals (alias, group, module, `internal`, C namespace) → E4306/E4416; wildcard; `../../`; top-level `init();`.
- run-pass: a re-exported type, function and named extension arriving through one intermediary module (`tests/modules/re_export/`), and a two-hop chain (`tests/modules/re_export_chain/`), which pins the fixpoint order.
- unit: `ExportMap` ownership; path→namespace determinism; case-collision detection; graph cycle detector.
- Phase-42 interplay: retired - `build generator` is rejected at parsing (Phase 55 §2.4), so
  no generated `import` exists; an `import` inside an item-level block is **E5507** (Phase 55
  §2.2 item 5).

## 9. Acceptance (DoD)

1. Multiple `.tn` files compile end-to-end on both backends (differential).
2. All 22 DoD items of the design §64 hold: one `ModuleId` per file; roots+path identity; module/item imports + aliases; `export` visibility; re-export/wildcard/relative rejection; non-transitivity; explicit extension activation (rev 8; Phase 48 §5.6); cycle diagnostics; reserved `std`; intrinsic mapping by `DefId`; generator immutability of graph; generics/`TypeId` identity; imports free of runtime semantics.

## 10. Risks & mitigations

| Risk | Mitigation |
|---|---|
| Whole-graph two-pass resolution destabilizes existing resolver invariants | keep existing single-module path as `ModuleId(main)` degenerate case; snapshot tests per stage |
| Mangling churn breaks differential tests | mangle deterministically from ModulePath + DefId; snapshot goldens |
| Case-insensitive/case-sensitive filesystem drift | diagnose case collisions always, host-independent |
| Cyclic hidden expectations from std design | std modules partitioned acyclically by construction (math does not import algo, etc.) |

## 11. Frozen decisions

1. One file = one namespace; no `module` declaration, no partial modules.
2. `import` is a lexical binding only — no wildcard, no relative paths, no string paths; segments are identifiers; module paths use `.` only. A **one-name re-export** (`export import a.b.Name;`, rev 15) publishes the same definition under its own name; it creates nothing.
3. Visibility non-transitive; extensions are active only when locally declared or explicitly imported (rev 8; Phase 48 §5.6).
4. Top-level `export` for module boundary; member visibility untouched (`public` reserved for the future).
5. Import cycles rejected in this phase.
6. `std` reserved root; prelude limited to language core (bool, ints, floats, char, string, void, Optional, Result).
7. Imports have zero runtime semantics; no top-level execution.
<a id="P43.5.2"></a>
8. Module identity = `LogicalRoot + RelativeModulePath` (never absolute path).
9. Build generators may not add modules/imports/edges/roots.

## 12. Open decisions

<a id="P43.12.u1"></a>
- Import-cycle support later (requires coherent answers for generation, statics, initialization before relaxation).
- Exact root-discovery CLI policy (semantic model frozen; discovery mechanics may evolve).
- Style lint preferences (namespace vs item imports) — non-semantic, deferred to tooling.

## 13. Namespace-root consumption (rev 7)

Phase 43 discovery accepts an optional set of **visible logical-root aliases**
supplied by the Phase 44 build layer: the visible `(name, source-directory)`
bindings of the finalized `NamespaceRootTable` (phase-44 §18). `name` is the
first import segment and `source-directory` is an absolute directory.

<a id="P43.13.1"></a>
- An `import a.b.c;` whose first segment `a` names a visible root is loaded as
  `source-directory(a)/b/c.tn` (the leading segment is stripped). This is how a
  `namespace_path`/`dep.namespace()` alias, a dependency source tree, and a
  valid generated root become importable.
- An `import` whose first segment is **not** a declared root keeps the
  unchanged root-file-relative search, so no-manifest, single-file, and existing
  multi-file programs are unchanged.
- The reserved `std` root is never supplied as a directory alias; `std` and the
  synthetic `std.build` module keep their Phase 43/44 treatment. A custom root
  named `std` is rejected by the Phase 44 finalization (**E4420**) before it can
  reach discovery.
<a id="P43.13.2"></a>
- A visible root name is a consumer binding, not source identity (rev18). Paths through aliases
  of the same provider and normalized source locator resolve to one ModuleId/DefId/TypeId. The
  module records its first discovered logical spelling; alternate logical paths remain bindings
  to that module. A local subtree and its owning package source tree agree on the identity of
  their same source file. Distinct PackageInstanceIds and distinct generated/Product providers
  remain distinct even when backing filenames coincide. Filesystem proximity, basename, equal
  contents or an absolute filename alone never proves equivalence across providers.
- Canonical discovery obtains provider identity from the finalized package/product root table.
  A low-level loader without such a guarantee conservatively retains logical-path separation;
  it must not manufacture a common owner. Source interning/parse caches must preserve distinct
  provider boundaries and distinct AST/definition identities even for equal source names.
  Alternate bindings retain import-cycle checking; fully qualified references are not import
  edges and cannot create a false import cycle.
- `std` and alias handling precede the ordinary search; cyclic, missing, and
  case-collision diagnostics are unchanged and still reported against the
  logical path.

Consumption is orchestration: `resolve` owns the loader mechanism
(`FsModuleLoader` root aliases) and the Phase 44 build layer owns the table and
provider semantics; the driver bridges the two. Wiring is behavior-preserving
when no aliases are supplied (the Phase 43 synthetic path and any package with
no `build.tn`/default target).
