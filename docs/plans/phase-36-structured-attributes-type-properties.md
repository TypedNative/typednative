# Phase 36 — Structured Attributes + Type Properties

> **Revision:** 8 · **Spec:** frozen
> **Implementation status:** Partial — detalhes e histórico: [`docs/status/phase-36.md`](../status/phase-36.md)

<!-- revision-notes -->
<details><summary>Notas de revisão (histórico; podem conter regras normativas — texto original preservado, ver também o status file §8)</summary>

> **Revision:** 8 (frozen) — rev 8 settles two text gaps. A36-04: the `@type_guid` value is an opaque, non-empty string literal, compared for equality only (**E3602** on a duplicate); the compiler does not validate a UUID shape, and the integer form is not provided (this closes the first open decision of §12). A36-05: the §4 function names are conceptual; the implementation is `ty::meta` (`type_properties[_of]`, `type_attr_args[_of]`, `attr_index_of`, `property_of`, `meta_field_of`, `type_copyable_of`) plus the attribute table filled by `validate_attrs_for`. No behaviour change.
>
> **Revision:** 7 (frozen) — rev 7 rewords P36.2.18: `@fixed_after_pin` does not
> imply `fixed_address` or non-movable; pre-pin `Movable` follows the inline
> representation, and a post-pin relocation requires a valid custom move (A37-08).
> No code change.
>
> **Revision:** 6 (frozen) — rev 6 resolves G-1: `@fixed_after_pin` does not imply
> `fixed_address`, and movability follows P37.5.5 (`Movable` requires a valid custom
> move for a post-pin move; the move into `pin` is not a post-pin relocation).
> P36.2.18 reworded; no other rule changed.
>
> **Revision:** 5 (frozen) — rev 5 fixes the placement of the four compiler-known
> attributes (P36.2.13, §7 **E3606**, CHANGELOG 2026-10-25): valid only on `struct`,
> `class`, `enum` and `distinct` declarations. This is a normative change.
>
> **Revision:** 4 (frozen) — rev 4 reconciles the non-banner sections (Scope,
> Data model, Interfaces, Algorithm, Invariants, Diagnostics, Test plan, DoD,
> Frozen/Open decisions) with the rev-2/rev-3 landed surface and records the
> remaining gaps with owners (G09 disposition; no implementation change).
> rev 2 adopts the 2026-09-17 property vocabulary
> (`Copyable`/`Movable`/`TriviallyRelocatable`/`FixedAddress`/`FixedAfterPin`/
> `NeedsDrop`), adds `@fixed_address` and `@fixed_after_pin`, and moves the
> surface to property-like structural facts (`T.Copyable`, `T.Movable`, …) with
> type-as-receiver operations (`T.type_guid()`, `T.has_attr(…)`). **Landed
> (2026-09-17, T0.3):** the property surface and `@fixed_address`/
> `@fixed_after_pin` are implemented; the pre-alignment `@address_sensitive`/
> `@non_movable` names were **removed** (E3605 points to the replacements) and the
> value-based `is_movable::<T>()`/`::<>` forms are gone.

</details>
> Design: `docs/design/address-pinning-relocation.md` §13–§15, §37–§54,
> `docs/design/structural-meta-build.md` §4–§8,
> `docs/design/generic-type-infrastructure-ecs.md` §16–§21, §63, §66.
> **Dependencies:** Phase 32 rev 2 (structured attributes/layout), Phase 35
> (structural properties), Phase 3 (type system)
> **Inputs:** attribute AST, `TypeMeta`, layout, type tables
> **Outputs:** library-readable structured attributes; `@fixed_address`,
> `@fixed_after_pin`, `@type_guid`, `@reflect`; derived `Copyable`, `Movable`,
> `TriviallyRelocatable`, `FixedAddress`, `FixedAfterPin`, `NeedsDrop`.
> **Estimate:** 6–9 weeks

---

## 1. Objective

Turn the generic attribute representation from Phase 32 into **semantic type
metadata**, and derive the structural properties that safe storage, relocation,
and type erasure depend on. `TriviallyRelocatable` is finalized in Phase 37 once
the relocation rules exist.

---

## 2. Scope

**In scope**
<a id="P36.2.1"></a>

- Library-readable structured attributes (positional/named args; `ConstValue`s)
  surfaced through `TypeMeta<T>` (Phase 35).
<a id="P36.2.11"></a>
<a id="P36.2.12"></a>
<a id="P36.2.13"></a>

- Compiler-known attributes: `@fixed_address`, `@fixed_after_pin`,
  `@type_guid("<uuid>")`, `@reflect` (plus the existing `@align`/`@repr`/
  `@fast_math`). The pre-alignment spellings `@address_sensitive`/`@non_movable`
  are **removed** and rejected with **E3605** pointing at
  `@fixed_after_pin`/`@fixed_address` (T0.3, §7); they are not accepted
  migration aliases.
- Placement (rev 5): `@fixed_address`, `@fixed_after_pin`, `@reflect` and `@type_guid(...)`
  are valid only on a `struct`, `class`, `enum` or `distinct` declaration. On any other
  declaration (a function or method, a field, a `let`, a global or a `const`) each is
  **E3606**. The rule governs placement only; the meaning on a valid declaration is unchanged.
<a id="P36.2.16"></a>
<a id="P36.2.17"></a>

- Derived structural properties: `Copyable`, `Movable`, `TriviallyRelocatable`,
  `FixedAddress`, `FixedAfterPin`, `NeedsDrop`.
<a id="P36.2.5"></a>

- `@type_guid` gives **persistent** identity distinct from build-local `TypeId`
  (serialization, plugins, hot reload, save games, replication, editors).

**Out of scope**
- `TriviallyRelocatable` (finalized in Phase 37 with relocation rules).
- Runtime descriptors / rich reflection emission (Phase 38).
- Compiler-understood generalized effects (design §57).

---

## 3. Data model

<a id="P36.2.2"></a>
<a id="P36.2.24"></a>

```text
TypeProperties = {
    movable: bool,
    needs_drop: bool,
    fixed_after_pin: bool,   // named `address_sensitive` before T0.3
    fixed_address: bool,     // named `non_movable` before T0.3
    // trivially_relocatable: finalized in Phase 37
}

TypeGuid = stable 128-bit identity (from @type_guid)

// Attribute access for libraries (never raw strings). `Attribute` is the
// Phase 32 structured representation; the public surface is the compiler-owned
// `attr_*` `TypeMeta` queries plus name lookup (`T.Attributes` is not a
// `for type` list domain — attributes are not types; Phase 35 rev 5):
meta.attr_count -> int
meta.attr_name(i) -> string
attribute_args(attr) -> List<AttributeArg>  // Positional/Named
T.has_attr("component") -> bool
T.attr_index_of("component") -> int          // index or -1
```

---

## 4. Interfaces

<a id="P36.2.21"></a>
<a id="P36.2.23"></a>

> **Conceptual names (rev 8, A36-05):** the signatures below describe the data flow, not exported functions. The code is `ty::meta::{type_properties, type_attr_args, attr_index_of, property_of, meta_field_of, type_copyable_of}` (each with an `_of` variant that takes the tables) and `Checker::validate_attrs_for`, which records `@type_guid` in `tables.type_guid`.

```text
attr_of(node) -> List<Attribute>
meta_attr(meta, name) -> Option<Attribute>
derive_properties(ty, attrs, layout) -> TypeProperties
guid_of(ty) -> Option<TypeGuid>
movable(ty) -> bool
needs_drop(ty) -> bool
fixed_after_pin(ty) -> bool
fixed_address(ty) -> bool

// Public surface (property-style, Phase 35): T.Copyable, T.Movable,
// T.TriviallyRelocatable, T.NeedsDrop, T.FixedAddress, T.FixedAfterPin,
// T.Size, T.Align; T.has_attr(name), T.attr_index_of(name), T.type_guid().
```

**Postconditions**
- Attributes are exposed structurally, never as raw strings.
<a id="P36.2.3"></a>

- `@fixed_address` ⇒ `fixed_address = true`, `movable = false`.
<a id="P36.2.4"></a>

- `@fixed_after_pin` does **not** imply `fixed_address`. Pre-pin `Movable` follows
  the inline representation (P37.5.5); a post-pin relocation requires a valid custom
  move, and the move into `pin` is not a post-pin relocation.
<a id="P36.2.18"></a>

- Properties are derived only after attributes and layout are resolved.

---

## 5. Algorithm

1. Attach the preserved attributes to their declarations (Phase 32 table).
2. Resolve compiler-known attribute semantics:
   - `@fixed_after_pin` → `fixed_after_pin = true` (disables automatic trivial
     relocation after the pin; it does not imply non-movable).
   - `@fixed_address` → `fixed_address = true`, `movable = false`.
   - `@type_guid(s)` → record a persistent identity; validate uniqueness.
   - `@reflect` → mark for Phase 38 reflection emission.
<a id="P36.2.14"></a>

3. Derive `Movable` / `NeedsDrop`:
   - `NeedsDrop` from whether the type (or any inline field) has drop behavior.
   - `Movable` from `@fixed_address` and the derive rules (Phase 37 completes
     the representation-aware part).
4. Expose everything through `TypeMeta<T>`; library attributes are simply
   available to library code.

---

## 6. Invariants

<a id="P36.2.15"></a>

1. `NeedsDrop` is independent from trivial relocation (design §66.13).
2. `@fixed_after_pin` disables automatic trivial relocation after the pin
   (design §66.15) and does not necessarily imply `FixedAddress`/non-movable
   (design §66.16).
3. `@fixed_address` implies not movable (design §66.17).
4. Type properties are derived after attributes and layout (design §66.12).
<a id="P36.2.19"></a>

5. Library-defined attributes are not interpreted by the compiler.

---

## 7. Diagnostics

<a id="P36.2.7"></a>
<a id="P36.2.8"></a>
<a id="P36.2.9"></a>
<a id="P36.2.10"></a>

| Code | Meaning |
|---|---|
| E3601 | malformed `@type_guid` (not a single string literal) |
| E3602 | duplicate `@type_guid` value (already used by another type) |
| E3603 | a compiler-known attribute that takes no arguments was given some |
| E3604 | a compiler-known attribute is repeated for one type (including a repeated `@type_guid`) |
| E3605 | removed pre-alignment attribute `@address_sensitive`/`@non_movable`; use `@fixed_after_pin`/`@fixed_address` (T0.3) |
| E3606 | `@fixed_address`/`@fixed_after_pin`/`@reflect`/`@type_guid` on a declaration that is not a `struct`, `class`, `enum` or `distinct` (rev 5) |

---

## 8. Test plan

| Category | Cases |
|---|---|
| run-pass | library reads `@component(storage = sparse)` structurally through `attr_*`/`has_attr`/`attr_index_of` round-trip |
| compile-fail | E3601/E3602/E3603/E3604/E3605/E3606 |
| unit | property derivation tables (`Movable`/`NeedsDrop`/`FixedAddress`/`FixedAfterPin`) |

---

## 9. Acceptance (DoD)

1. Structured attributes are readable from library code via `TypeMeta`.
2. `@fixed_address`/`@fixed_after_pin`/`@type_guid`/`@reflect` validate, and
   the removed `@address_sensitive`/`@non_movable` spellings report **E3605**.
3. Derived properties match the design's derivation rules.
<a id="P36.2.6"></a>

4. `TypeGuid` is distinct from `TypeId` and stable across builds.

---

## 10. Risks & mitigations

<a id="P36.2.22"></a>

| Risk | Mitigation |
|---|---|
| Property derivation diverging from storage/codegen | Single derivation entry point used by all consumers. |
| `TypeGuid` collisions / persistence semantics | Validate uniqueness; document stability domain. |
| Attribute scope creep | Only the listed attributes have semantics here. |

---

## 11. Frozen decisions

1. Structured attributes, not raw strings (design §4, §66.9).
2. Compiler-known and library-defined attributes share one representation
   (design §66.10).
3. `NeedsDrop` ≠ non-relocatable; a custom destructor alone does not disable
   trivial relocation (Phase 37).
4. `@fixed_after_pin` disables automatic trivial relocation after the pin but
   not necessarily movability.
5. `TypeGuid` is opt-in persistent identity, separate from `TypeId`.

---

## 12. Open decisions

- ~~Exact `@type_guid` value form~~ — settled in rev 8 (A36-04): an opaque string literal, no UUID validation, no integer form.
- Whether `@reflect` is per-type or per-field.
- Whether some properties are user-overridable vs. compiler-derived only.
- Interaction of `@fixed_address` with storage strategies (Phase 40/41).
<a id="P36.2.20"></a>

- Whether the internal snake_case type-receiver aliases `T.is_movable()`/
  `T.is_trivially_relocatable()` are retired in favor of the property-style
  `T.Movable`/`T.TriviallyRelocatable` (A3; owner Phase 35/36; trigger: next
  property-surface revision).
