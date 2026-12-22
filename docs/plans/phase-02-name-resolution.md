# Phase 2 — Name Resolution

> **Revision:** 9 · **Spec:** frozen
> Rev 6 (CR-resolve-13, 2026-11-01): a variant name is not an item-collection key — two enums in one module may share a variant name, the first binding stands in the value namespace, and the duplicate is not E0203 (a repeat inside one enum stays E0204). Rev 5 (S01, 2026-10-24): `Ok`/`Err` are prelude names, not keywords. A module-level redefinition of a prelude name is E0203, a local binding shadows it, and E0207 is retired (CHANGELOG 2026-10-24, phase-01 rev 12 and phase-02 rev 5).
> **Implementation status:** Done — detalhes e histórico: [`docs/status/phase-02.md`](../status/phase-02.md)

<!-- revision-notes -->
> **Revision:** 9 (frozen) - rev 9 (LSP F3a, 2026-11-21): `UseSite` gains `via_alias`, true when the
> occurrence is bound through an explicit import alias (`import a.b.Name as N;`). A rename of the
> imported declaration edits the declaration, the unaliased uses and the import path segments, but
> leaves an explicit alias and the uses bound through it untouched; an alias rename edits the alias
> span and the uses bound through that alias. Struct-literal type/field names, the
> variant-struct-literal variant, the enum-pattern variant name and the checker-resolved contextual
> variant are recorded as exact uses (`UseKind::Field`/`Type`/`Variant`);
> the checker's member-use list is the source for the type-dependent ones. An occurrence in a type
> position - annotation, field/parameter/return type, type argument, `type` alias target, predicate
> operand or `when` operand - is a `UseKind::Type`; a `const` or program-storage name in an array
> length or a predicate is `Const`/`Storage`. The postcondition now
> names `Resolution::uses`; field accesses remain in the checker result and `Resolution::field_def`
> stays unused. The additions are additive and change no name-resolution rule. F3a (W12)
> implements them; resolver/checker tests pin the exact spans and the alias flag. CHANGELOG
> 2026-11-21.
>
> **Revision:** 8 (frozen) - rev 8 (LSP F0a, 2026-11-21): `Def` carries `name_span`, the span of
> the declared identifier, distinct from `Def::span` (the whole declaration). A synthesized
> definition with no identifier occurrence (a prelude builtin) sets `name_span = span`. Field
> accesses depend on types, so they are recorded by the type checker (`CheckResult`) and not by
> resolution; the sketch's unused `Resolution::field_def` is removed. The spans are additive and no
> name-resolution rule changes. Implemented 2026-11-21; resolver tests pin the exact spans.
> CHANGELOG 2026-11-21.
>
<details><summary>Notas de revisão (histórico; podem conter regras normativas — texto original preservado, ver também o status file §8)</summary>

> **Revision:** 7 (frozen) — rev 7 aligns the text with the implementation; (A02-04, A02-07) §6.5 wins over §11.2: a local binding may shadow a prelude name (`let print = 1;`, `let string = 2;` and even `let Ok = 3;` are accepted); redefining `Ok` or `Err` at **module** level is **E0203** (A02-05). §3 is a first-phase sketch: `DefKind` has about twelve more kinds than listed (class, distinct, method, extension, interface, overload group, static, predicate, const, global, build input, build generator), `Def` has no `type_of` (types live in the type-check result), `Scope` has no `kind`, and `Resolution` carries many more tables; only the observable contract matters. CHANGELOG 2026-11-06.
>

</details>
> **Dependencies:** Phase 1
> **Inputs:** AST + `SourceMap`
> **Outputs:** definition table, resolution maps, name diagnostics
> **Estimate:** 2 weeks

---

## 1. Objective

Bind every identifier occurrence to a stable **definition identity** (`DefId`). After this phase, no later phase reasons about names — only about `DefId`s (or, for locals, `LocalId`s allocated later in HIR/MIR). This removes ambiguity and makes shadowing, forward references, and scopes explicit.

---

## 2. Scope

**In scope**
- Item hoisting and forward references.
- Lexical scopes, value namespace vs type namespace.
- Generic parameter scoping.
- Field identities per struct.
- Bindings introduced by `let`, `if let`, `while let`, `for`, patterns, parameters.
- Builtin prelude definitions.

**Out of scope**
- Type checking / type inference.
- Visibility/access control (future).
- Modules/packages (future; single crate now).

---

## 3. Data model

<a id="P02.3.1"></a>
<a id="P02.3.2"></a>
<a id="P02.3.3"></a>
<a id="P02.3.4"></a>
```text
DefId  = opaque integer
DefKind =
  | Struct | Enum | Variant | Fn | Param | Local | Field | GenericParam
  | BuiltinType | BuiltinFn | BuiltinVariant

Def = { id: DefId, kind: DefKind, name: Symbol,
        span: Span,                  // the whole declaration
        name_span: Span,             // the declared identifier (rev 8)
        parent: Option<DefId>,       // lexical owner, if any
        index: Option<integer>,      // field index / variant index
        type_of: Option<TyId> }      // filled by Phase 3

DefTable = Map<DefId, Def>

Resolution = {
  node_def:  Map<NodeId, DefId>,     // identifier/pattern/type occurrences
  variant_def: Map<NodeId, DefId>,   // Ok/Err and user variant constructors
  imports:   List<ImportBinding>,    // recorded imports (no definition is created)
  uses:      List<UseSite>,          // every resolved occurrence (rev 8, extended rev 9)
}

UseSite = {
  def: DefId, node: NodeId, span: Span, exact: bool,
  kind: Value | Type | Field | Method | Variant | Const | Storage,
  via_alias: bool                  // rev 9: bound through an explicit import alias
}

Scope = { kind: sum { Module | Fn | Block | Loop | Arm },
          values: Map<Symbol, DefId>,     // local bindings
          types:  Map<Symbol, DefId> }    // types + type params
```

---

## 4. Interfaces

<a id="P02.4.1"></a>
```text
resolve(crate: Crate, source_map) -> { defs: DefTable, res: Resolution, errors: List<Diagnostic> }
Ctx.def(DefId) -> Def
Ctx.resolution(NodeId) -> Option<DefId>
```

**Preconditions**
- AST comes from a successful parse (error nodes tolerated).
**Postconditions**
<a id="P02.4.2"></a>
- For every identifier occurrence that is a value, type, field, or variant, either `node_def`/`variant_def`/`Resolution::uses` contains an entry or an error was emitted. Field accesses (which depend on the receiver type) are recorded by the type checker and reach the same index; `Resolution::field_def` is unused.
- Every `DefId` has exactly one `Def`; field/variant indices are unique within their parent.
<a id="P02.4.3"></a>
- Locals are not given `DefId`s here if the implementation allocates `LocalId`s in HIR; if they are, it must be documented and stable. **Frozen choice:** locals receive `DefId`s (kind `Local`) so all phases share one identity system.

---

## 5. Algorithm

### 5.1 Pass A — item collection (hoisting)
<a id="P02.5.1"></a>
```text
for item in crate.items:                       // order-independent
    key = (namespace(item), item.name)
    if module already has key: emit E0203 (duplicate) ; continue
    insert Def(id, kind, name, span, parent=module)
```
<a id="P02.5.2"></a>
<a id="P02.5.2b"></a>
- Enums create a `Variant` def for each variant, parented to the enum, with a unique `index`.
- Structs create a `Field` def per field, parented to the struct, with a unique `index`.
<a id="P02.5.2c"></a>
- **rev 6 (CR-resolve-13) — a variant name is not an item-collection key.** The
  pseudo-code above keys an item by `(namespace(item), name)`; a variant is not an
  item, and two enums in one module may share a variant name. The standard library
  does: `DecodeError { InvalidInput, OutputTooSmall, Unsupported }` and
  `EncodeError { InvalidInput, OutputTooSmall, Unsupported }`. So:
  - a variant name enters the **value** namespace, and if a variant of a
    **different** enum already holds it, the **first** binding stands and the
    duplicate is **not** E0203 (this is what makes the two library enums
    declarable);
  - a repeated variant name inside the **same** enum is still an error (E0204);
  - the qualified `Enum.Variant` form and `.Variant` patterns are unambiguous; a
    bare use of a shared name names the **first** enum's variant, so a typed use
    against the other enum is a type mismatch rather than a silent miscompile.
  
  An **ambiguity error for the bare use** of a shared variant name — keeping the
  declaration legal — is a separate proposal, not part of this rule. Phase 46
  already reports **E4601** for the *pattern* form (a root binding whose name
  matches a variant of the scrutinee enum); the proposal would extend the same
  reasoning to the *expression* form (`Shared(x)` as a constructor), and it needs
  a code decision per position plus a check that no standard-library or test
  module relies on the bare form. Until that is decided, the first-binding rule
  above is the contract.

### 5.2 Pass B — body resolution
Maintain a scope stack beginning with the module scope (prelude + items). Walk each function body:

<a id="P02.5.3"></a>
```text
push Scope(Fn) containing generic params (types)
for param in fn.params: bind param.name in values -> Def(Param)
walk body:
    Let: resolve optional type annotation; bind name AFTER evaluating init
         (so `let x = x;` refers to the outer x). Emit Def(Local).
    IfLet/WhileLet: resolve scrutinee; push Scope(Arm); bind pattern names
    For: resolve iterable; push Scope(Loop); bind loop variable
    Block: push Scope(Block); resolve stmts; pop
    Expr/Path: resolve as type or value depending on context
    Field access: resolve base type later; record field name occurrence for Phase 3
```

<a id="P02.5.6"></a>
**Type references** resolve in the type namespace; **expressions/paths** in the value namespace. Generic parameters are only in scope inside their item.

<a id="P02.5.4"></a>
**Pattern binding**: `if let`, `while let`, and pattern positions bind names in the innermost scope for the guarded block only. `Binding` access is recorded but not interpreted here.

### 5.3 Native constructors
<a id="P02.5.7"></a>
`Ok`/`Err` are prelude names (rev 5). Resolution maps:
```text
Ok  -> Def(BuiltinVariant, of=Result, index=0)
Err -> Def(BuiltinVariant, of=Result, index=1)
```
They live in the builtin prelude. A module-level item named `Ok` or `Err` (a `let`, function, type or variant) yields E0203, as `none` does; a parameter or local expression binding named `Ok` shadows the prelude name (§6.5). The constructor forms `Ok(e)`, `Err(e)` and the patterns `Ok(p)`, `Err(p)` always denote the Result constructors; a bare `Ok` used as a value, or as a pattern (`Ok =>`), is E0201.

### 5.4 Prelude
<a id="P02.5.8"></a>
Seed before user items:
```text
types: bool i8 i16 i32 i64 u8 u16 u32 u64 f32 f64 char string void
       Range RangeInclusive Result Optional(implicit) unknown
fns:   print
variants: Ok Err (parent Result)
```
<a id="P02.5.9"></a>
The prelude occupies the module namespace but user items with the same name are rejected (E0203) to avoid ambiguity.

### 5.5 Field/variant occurrences
<a id="P02.5.11"></a>
Field access `base.name` and struct-literal field names are resolved in Phase 3 once `base`'s type is known. Phase 2 records the *occurrence* node and the candidate `Field` defs on the base type name if statically obvious; otherwise Phase 3 fills `field_def`.

---

## 6. Invariants

<a id="P02.6.1"></a>
1. Every `DefId` is unique and has one `Def`.
2. Field and variant `index` values are contiguous from 0 within their parent.
3. No user definition may share a name with a prelude definition in the same namespace.
4. `Ok`/`Err` are always the builtin variants.
<a id="P02.6.5"></a>
5. Shadowing is permitted for ordinary names and resolved to the innermost binding.
<a id="P02.6.6"></a>
6. Resolution is deterministic: identical input yields identical `DefId` assignment (ids assigned in a fixed traversal order).
<a id="P02.6.7"></a>
7. A **parameter list, a pattern, and a generic-parameter list are each one scope**: a name repeated inside one of them is a duplicate definition (**E0203**, with a note on the previous definition), not a shadow. Shadowing between scopes, and a repeated `let` in a block, remain permitted (rev 4).

---

## 7. Diagnostics

| Code | Meaning |
|---|---|
| E0201 | undefined value |
| E0202 | undefined type |
| E0203 | duplicate definition |
| E0204 | duplicate field/variant |
| E0205 | expected a type, found a value (or inverse) |
| E0206 | no field on type (emitted in Phase 3) |
| E0207 | retired in rev 5: no rule emits it; a prelude name redefined at module level is E0203 |
| E0208 | unresolved pattern variant |

<a id="P02.5.1b"></a>
Each diagnostic points at the offending identifier and, for duplicates/shadowing, adds a NOTE with the previous definition's span.

---

## 8. Test plan

<a id="P02.9.u"></a>

| Category | Cases |
|---|---|
| run-pass | forward reference to a function/type; mutual recursion; shadowing |
| run-pass | loop variable shadowing; method scopes are absent (free functions) |
| compile-fail | E0201–E0208 each once, with span checks |
| unit | field/variant indices contiguous; generic params scoped only to their item |
| unit | deterministic `DefId` assignment across two runs |
| snapshot | resolution map dump for a representative file |

---

## 9. Acceptance (DoD)

1. All resolution tests pass.
2. Every value/type/field/variant occurrence in the test corpus resolves or errors.
3. Deterministic id assignment is verified by running resolution twice and diffing.
<a id="P02.9.4"></a>
4. A `--emit-resolution` debug dump was specified as an optional flag but is not implemented (no such flag in `crates/driver/src/cli.rs`, no resolution dump in `crates/resolve/src`); resolution maps are covered by the snapshot/unit tests above.

---

## 10. Risks & mitigations

| Risk | Mitigation |
|---|---|
| Locals identity churn | Frozen: locals are `DefId`s too. |
| Prelude/user name collisions | Reject at resolve time (E0203), never silently prefer one. |
| Field resolution deferred | Explicitly assigned to Phase 3; Phase 2 records occurrences. |

---

## 11. Frozen decisions

1. Locals get `DefId`s (`DefKind::Local`).
<a id="P02.5.10"></a>
2. Prelude names are not redefinable at module level (E0203); a local binding shadows them (rev 5, §6.5).
3. Items are hoisted (order-independent).
4. Two namespaces: value and type.
5. Field/variant indices are contiguous from 0.

## 12. Open decisions

- Visibility/modules: deferred.
- `use`/import syntax: deferred.
