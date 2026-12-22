# Phase 38 — Runtime `TypeInfo` + Opt-in Reflection

> **Revision:** 10 · **Spec:** frozen
> **Implementation status:** Done (with recorded deferrals) — detalhes e histórico: [`docs/status/phase-38.md`](../status/phase-38.md)

<!-- revision-notes -->
<details><summary>Notas de revisão (histórico; podem conter regras normativas — texto original preservado, ver também o status file §8)</summary>

> **Revision:** 10 (frozen) — rev 10 (A38-03): the typed `TypeInfo` accessor exists. `core.metadata.TypeInfo` wraps the `Ptr<i64>` that `T.typeinfo()` yields, and `TypeInfoMethods` reads the descriptor words once, in one place: `id()`, `size()`, `alignment()`, `flags()` and the predicates `is_movable()`, `is_trivially_relocatable()`, `needs_drop()`, `is_fixed_after_pin()`, `is_fixed_address()` and `is_copyable()` (the `TYPEINFO_*` bits). A view is built with the `trusted` `TypeInfo.from_raw(T.typeinfo())`; the struct is `@trusted_access`, so ordinary code cannot fabricate one. A program no longer spells `p.raw_offset(1).raw_read()`. Still deferred: the typed `reflection()` value (the compile-time `T.reflection_*` queries remain the typed surface for `ReflectionData`) and a typed read of `move_fn`/`drop_fn`. Test `tests/layers/core_metadata_typeinfo.tn`. No change to what the compiler emits.
>
> **Revision:** 9 (frozen) — rev 9 aligns §4 with the code (A38-05). The `reflection::<T>()` and `typeinfo::<T>()` forms were removed with `::<…>` (**E3510**); the surface is the type-as-receiver `T.typeinfo()` and `T.reflection()`, both yielding a `Ptr<i64>`. `TypeInfo` is no longer a tuple (increment 1 of the original banner is superseded by the descriptor of rev 3). `gc_desc(ty)` is not a surface: the GC trace descriptors are emitted by the backends on a path independent of `TypeInfo` (P38.2.17). The typed field accessor stays a recorded deferral (A38-03). No behaviour change.
>
> **Revision:** 8 (frozen) — rev 8 settles the retained attribute list of `ReflectionData`
> (P38.2.15, §3; CHANGELOG 2026-10-26): which attributes are retained (every attribute on the
> `@reflect` declaration in source order, except `@reflect` itself), and their encoding
> (`tn_attribute` / `tn_attr_arg`, bool/int/string values only). This is a normative change.
>
> **Revision:** 7 (frozen) — rev 7 settles the diagnostics of the type-receiver queries
> (P38.2.12, §7; CHANGELOG 2026-10-25): **E3801** is an `@opaque` (`CompleteLayout = false`)
> receiver, checked at the site and, for a generic parameter, deferred to each instantiation;
> `T.reflection()` on a type without a concrete field layout (an enum, an interface) is the
> new **E3804** rather than E3801. This is a normative change.
>
> **Revision:** 6 (frozen) — rev 6 inherits Phase 37 rev 7's enum payload
> relocation derivation: `TypeInfo` flags and the on-demand `move_fn` for an
> enum now match the equivalent struct (a `@fixed_address` payload ⇒ no
> `Movable`/`TriviallyRelocatable` and a null `move_fn`; a `@fixed_after_pin`
> payload ⇒ `Movable` without `TriviallyRelocatable` and a `tn_move_<T>`
> `move_fn`); no diagnostic or status change. rev 5 records an owner/dependency/trigger for each
> recorded deferral (G09 disposition; no implementation change). rev 4 adds an
> on-demand runtime `ReflectionData<T>`
> descriptor for `@reflect` types via the type-receiver accessor `T.reflection()`
> (a `Ptr<i64>` to `tn_reflection_<T>`: field count, field-name `tn_string`
> array, field-`tn_typeinfo*` array, empty attribute list). Rev 3 made
> `T.typeinfo()` pointer-based: it yields a `Ptr<i64>` to a compact,
> deduplicated, on-demand `{ id, size, alignment, flags, move_fn, drop_fn }`
> descriptor emitted in both backends (revision 2 aligned `TypeInfo` flags with
> the 2026-09-17 property vocabulary and the type-as-receiver operation
> `T.typeinfo()`; `docs/design/address-pinning-relocation.md` §55,
> `docs/design/design-alignment.md` §28–§32).

</details>
> **Dependencies:** Phase 37 (generated ops), Phase 36 (attributes/properties),
> Phase 35 (structural properties), Phase 18 (GC metadata)
> **Inputs:** `TypeMeta`, `layout_of`, generated move/drop/relocation glue
> **Outputs:** compact `TypeInfo<T>`, on-demand descriptor emission,
> `ReflectionData<T>` + `@reflect`.
> **Estimate:** 6–9 weeks

---

## 1. Objective

Expose **compact runtime type-erasure metadata** without forcing rich reflection
into every binary. Keep `TypeMeta` (compile-time), `TypeInfo` (runtime erasure),
the GC descriptor, and `ReflectionData` (rich runtime reflection) as **separate
layers** solving different problems.

---

## 2. Scope

**In scope**
<a id="P38.2.1"></a>
<a id="P38.2.2"></a>
<a id="P38.2.20"></a>

- `TypeInfo<T>`: `{ id, size, alignment, flags, move_fn?, drop_fn? }` with flags
  `Copyable | Movable | TriviallyRelocatable | NeedsDrop | FixedAfterPin |
  FixedAddress`.
<a id="P38.2.3"></a>

- **On-demand** descriptor emission: emit only when runtime type erasure requires
  it, deduplicated per type.
<a id="P38.2.10"></a>
<a id="P38.2.11"></a>

- `ReflectionData<T>` behind `@reflect` (field names/types, retained attributes (P38.2.15),
  runtime field traversal).
- Emit order per design §37: layout → properties → generated ops → `TypeMeta` →
  optional `TypeInfo` → optional `ReflectionData`.

**Out of scope**
- Merging the four metadata layers (design §32, §66.23).
- Always-on reflection.
- Rich reflection without `@reflect`.

---

## 3. Data model

<a id="P38.2.5"></a>
<a id="P38.2.6"></a>
<a id="P38.2.14"></a>
<a id="P38.2.15"></a>
<a id="P38.2.16"></a>

```text
TypeInfo = {
    id: TypeId,
    size: usize,
    alignment: usize,
    flags: TypeFlags,
    move_fn: Option<fn>,
    drop_fn: Option<fn>,
}
TypeFlags = bitflags { Copyable, Movable, TriviallyRelocatable, NeedsDrop,
                       FixedAfterPin, FixedAddress }

ReflectionData = {
    field_names: List<string>,
    field_types: List<TypeInfo>,
    attributes: List<Attribute>,        // retained: P38.2.15 (rev 8)
    // runtime field traversal hooks
}

// Kept separate:
GcTypeDesc = { size, alignment, trace_fn }   // GC-specific
TypeMeta   = compile-time only
```

<a id="P38.2.15-rule"></a>

**Retained attributes (P38.2.15, rev 8).** The `attributes` list of a `@reflect` type is
the set of retained attributes, selected as follows.

- **Selection.** Every attribute written on the type's declaration, in source order, is
  retained, **except `@reflect` itself**: it is the opt-in trigger for the descriptor, not a
  retained fact. Compiler-known attributes (for example `@fixed_address`, `@type_guid(...)`)
  are retained like any other. Attributes on fields or methods are not retained.
- **Encoding (ABI).** The descriptor `tn_reflection` keeps its layout
  (`int64_t field_count; const tn_string* field_names; const tn_typeinfo** field_types;
  int64_t attr_count; const tn_attribute* attrs;`). Each retained attribute is one record:

  ```c
  typedef struct { tn_string path; int64_t arg_count; const tn_attr_arg* args; } tn_attribute;
  typedef struct { tn_string name; int64_t kind; union { int64_t i; tn_string s; } v; } tn_attr_arg;
  ```

  `path` is the attribute name as written, without `@`. `kind` is `0` for a `bool` (`v.i` is
  `0` or `1`), `1` for an `int` (`v.i`) and `2` for a `string` (`v.s`). `name` is empty for a
  positional argument. The LLVM backend mirrors the records as `%tn_attribute` and
  `%tn_attr_arg` with the same size, alignment and field order. Zero retained attributes gives
  `attr_count` `0` and a null `attrs`; an attribute with no encodable argument gives
  `arg_count` `0` and a null `args`.
- **Value forms.** Only literal `bool`, `int` and `string` arguments are encoded. A `float`,
  `symbol` or `type` argument is not encoded: it is omitted from `args` and from `arg_count`,
  and its attribute is still retained by path. Encoding the other value forms is deferred to a
  later revision of this phase; until then a symbol argument such as `storage = sparse` is
  not visible in the descriptor.
- **Program-visible surface.** The descriptor is the ABI for raw reads through
  `T.reflection()`; it is not a typed value. The typed queries `T.reflection_attr_count()`,
  `reflection_attr_name(i)`, `reflection_attr_arg_count(i)`, `reflection_attr_arg_name(i, j)`
  and `reflection_attr_arg_value(i, j)` (`@reflect`-gated, compile-time) are the typed program
  surface. They list every declaration attribute, including `@reflect` and symbol arguments,
  and so can differ from the descriptor. A typed `attributes` value is deferred with the typed
  `reflection()` accessor (P38.2.9). (Rev 10: the typed `TypeInfo` accessor of `core.metadata` exists, A38-03.)

---

## 4. Interfaces

<a id="P38.2.7"></a>
<a id="P38.2.8"></a>
<a id="P38.2.9"></a>

```text
T.typeinfo() -> Ptr<TypeInfo>                // emits/reuses a descriptor
T.reflection() -> Ptr<i64>                // @reflect only; emits/reuses ReflectionData
emit_typeinfo(ty) -> ()                   // on demand
emit_reflection(ty) -> ()                 // only under @reflect
// GC trace descriptors are not a surface (rev 9): the backends emit them on a path
// independent of TypeInfo.
```

**Postconditions**
- No rich metadata is retained unless requested.
<a id="P38.2.18"></a>

- `TypeInfo` is emitted only after final move/drop/relocation behavior is known.
<a id="P38.2.17"></a>

- The GC descriptor is independent of `TypeInfo`.
- `typeinfo`/`reflection` are idempotent per type.

---

## 5. Algorithm

1. Finalize `TypeMeta<T>` (Phase 35/36/37).
2. When a program uses `T.typeinfo()` (or type erasure), emit a compact
   `TypeInfo` for `T`: id/size/alignment/flags + optional `move_fn`/`drop_fn`
   from Phase 37.
3. Deduplicate descriptors per type; reuse across erasure sites.
4. Under `@reflect`, additionally emit `ReflectionData` (names, types, retained
   attributes per P38.2.15, traversal).
5. Keep the GC descriptor generation path unchanged; it may reuse `layout_of`
   but never becomes `TypeInfo`.

---

## 6. Invariants

1. Three/four metadata layers stay separate (design §32, §66.23).
2. Rich metadata is erased unless runtime retention is requested (design §66.8).
3. Runtime reflection is opt-in (design §66.24).
4. `TypeInfo` is generated only after move/drop/relocation are final
   (design §66.22).
5. GC trace metadata remains separate from `TypeInfo`.
<a id="P38.2.4"></a>

6. Program A (TypeMeta only) retains no rich runtime metadata (design §69).

---

## 7. Diagnostics

<a id="P38.2.12"></a>
<a id="P38.2.13"></a>

| Code | Meaning |
|---|---|
| E3801 | `typeinfo`/`reflection` used on an incomplete type (an `@opaque` record, `CompleteLayout = false`; rev 7). For an unresolved generic parameter the check runs at each instantiation, not at the definition |
| E3802 | `ReflectionData` requested without `@reflect` |
| E3803 | incompatible `TypeInfo` flags vs. `TypeMeta` (ICE) |
| E3804 | `reflection` on a type without a concrete field layout: any receiver other than `struct`, `class` or `distinct` (rev 7; an enum or an interface) |

**Receivers (rev 7).** `T.typeinfo()` is defined for every sized type with a layout,
including enums (rev 6). `T.reflection()` is defined only for `struct`, `class` and `distinct`
receivers, whose `ReflectionData` carries field names and types (§5 step 4). An enum has
no such field list, so `E.reflection()` is **E3804**; no enum `ReflectionData` is specified.

---

## 8. Test plan

| Category | Cases |
|---|---|
| run-pass | erasure via `TypeInfo<T>`; dispatch through `move_fn`/`drop_fn` |
| binary-inspection | Program A (TypeMeta only) has no rich metadata; B emits `TypeInfo`; C emits `ReflectionData` |
| unit | descriptor dedup; flags round-trip; GC descriptor separation |

---

## 9. Acceptance (DoD)

1. `TypeInfo<T>` emits compact descriptors on demand and is reusable.
2. `@reflect` gates `ReflectionData`.
3. GC descriptors remain separate.
4. Binary-inspection tests confirm the metadata-cost separation (design §69).

---

## 10. Risks & mitigations

| Risk | Mitigation |
|---|---|
| Accidental always-on metadata | On-demand emission; binary-inspection tests. |
| `TypeInfo` emitted too early | Enforce the §37 pipeline order. |
| GC metadata coupling | Keep the GC path distinct; only share `layout_of`. |

---

## 11. Frozen decisions

1. `TypeMeta`, `TypeInfo`, GC descriptor, and `ReflectionData` are distinct.
2. Runtime reflection is opt-in via `@reflect`.
3. `TypeInfo` is compact (id/size/align/flags + optional move/drop fn).
4. Descriptors are emitted on demand, never by default.

---

## 12. Open decisions

- Exact `TypeFlags` bit layout.
- Whether `TypeInfo` includes the type name by default.
- Whether `ReflectionData` field traversal is a callback table or offsets.
- Descriptor deduplication key (build-local `TypeId`).
