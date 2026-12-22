# Validation Project — Archetype ECS Reference Library

> **Status:** Not started
> **Kind:** validation project (a **library**, not a compiler phase).
> **Depends on:** Phase 41 (generic storage utilities), Phase 38 (TypeInfo),
> Phase 37 (relocation), Phase 36 (attributes/properties).
> **Design:** `docs/design/generic-type-infrastructure-ecs.md` §49–§61, §63,
> §67–§70.

---

## 1. Objective

Prove the language and standard library are sufficient to build a
high-performance **archetype ECS as ordinary library code**, with **no
ECS-specific compiler support**. If the library reveals a missing capability,
first check whether that capability is broadly useful (containers, serialization,
reflection, plugins, allocators, FFI, data-oriented programming) before promoting
it into the language.

**Core rule:** the compiler must not receive ECS-specific branches (design §49).
There is **no** built-in `World`/`Entity`/`Component`/`Archetype`/`Query`/
`System`/`Scheduler` concept (design §Status).

---

## 2. Scope

**In scope (library-only)**
- Component registry over `TypeId` / `TypeMeta` / structured attributes.
- Archetype storage (SoA columns), chunked or flat.
- Archetype migration when a component set changes.
- `Query<...>` derived from type packs; `With`/`Without` filters.
- `SystemAccess` masks + a scheduler using read/write set conflicts.
- Commands/buffered structural changes.
- Optional reflection for editors/serialization (behind `@reflect`).

**Out of scope**
- Compiler-owned ECS semantics.
- Compiler-understood generalized effects / ECS-aware scheduling (design §56–§57).
- Procedural macros (must not be required; design §50).

---

## 3. Target API (design §50, §67)

```ts
@component
struct Position { value: vec3; }

@component
struct Velocity { value: vec3; }

@component(tag)
struct Player {}

@component(storage = stable)
@address_sensitive
struct PhysicsBody { /* … */ }

function movement(
    query: Query<read Position, write Velocity, with Player>,
    read time: Time
) {
    for (position, velocity) of query {
        velocity.value += position.value * time.delta;
    }
}
```

The library derives, from `TypeMeta`/`TypeInfo`/attributes:

```text
component TypeIds
required / excluded sets
read / write sets
component layouts
alignment
drop behavior
relocatability
storage compatibility
```

---

## 4. Storage & migration

- **Archetype** = `Entity[] + Position[] + Velocity[] + Health[]` (or chunks).
- Each type-erased column retains `TypeId`, `size`, `alignment`, `count`,
  `capacity`, `move_fn`, `drop_fn`, relocation flags (design §52).
- **Migration** (design §53):
  - `TriviallyRelocatable` → bulk copy/`memmove`.
  - `Movable` → generated/`move_fn` per element.
  - `NonMovable` → stable-address storage or a compile-time/library rejection.
- No ECS-specific compiler relocation logic is used.

---

## 5. Scheduling (library-level only)

For `movement(query: Query<read Position, write Velocity>)` the library computes:

```text
SystemAccess { reads: { Position }, writes: { Velocity } }
```

Conflict rules (design §55):

```text
A.write ∩ B.read  ≠ ∅ -> conflict
A.write ∩ B.write ≠ ∅ -> conflict
A.read  ∩ B.write ≠ ∅ -> conflict
read/read is compatible
```

This is computed by the **library scheduler**, not the compiler. Phase 23 is not
expanded to understand `World.Position`/`Query<...>` as compiler effects
(design §56).

---

## 6. Invariants

1. No ECS-specific compiler branches.
2. `SystemAccess` and scheduling are library-level.
3. Relocation during migration honors Phase 37 properties.
4. Ordinary system code exposes no `unsafe` (design §50).
5. Auto-vectorization (Phase 34) still relies on real alias/access proofs; ECS
   metadata is not trusted blindly (design §61).

---

## 7. Acceptance tests (design §67–§69)

| Test | Expectation |
|---|---|
| §67 infrastructure | Component registry, required/excluded sets, read/write sets, layouts, alignment, drop behavior, relocatability, storage compatibility all derived without compiler ECS behavior. |
| §68 storage migration | `A{Position,Velocity}` → `B{Position,Velocity,Health}` selects bulk/per-element/reject correctly; no double-drop/use-after-move. |
| §69 metadata cost | Program A (`TypeMeta` only) retains no rich runtime metadata; Program B (`typeinfo<T>()`) emits compact `TypeInfo`; Program C (`@reflect`) emits `ReflectionData` — verified by symbol/binary inspection. |

Plus: run the movement system end-to-end; `read`-only systems run in parallel;
conflicting systems are serialized by the scheduler; tag (ZST) components work.

---

## 8. Risks & mitigations

| Risk | Mitigation |
|---|---|
| Library hits a missing capability | Evaluate generalization (containers/serialization/FFI) before adding language features (design §49). |
| Relocation/migration bugs | Reuse Phase 37 properties; stress migration with drop-active components. |
| Performance | SoA columns + bulk relocation for trivially-relocatable components; rely on Phase 34 vectorization for hot loops. |
| Metadata bloat | Opt-in `@reflect`/`typeinfo`; binary-inspection test §69. |

---

## 9. Deliverables

- An ECS reference library (component registry, archetype storage/migration,
  query/iterators, scheduler/`SystemAccess`, commands).
- Example games/simulations exercising the API.
- A short report on any capability the library needed from the language, with a
  recommendation (library-level workaround vs. proposed language feature).
