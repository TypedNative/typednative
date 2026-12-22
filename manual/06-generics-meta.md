# Generics and compile time

[Manual](index.md) · [Previous: Ownership and memory](05-ownership-memory.md) · [Next: modules and packages](07-modules-packages.md)

Use generics to express one algorithm over several concrete types or fixed
shapes. Use structural predicates to state its requirements, `when` to select
an implementation, and `for type` to repeat a body over a finite type domain.
Use `meta function` when a bounded calculation must produce a compile-time value.

These mechanisms have separate jobs. A type pack is not runtime varargs, a
`TypeMeta` query does not inspect a live object's state, and an item set is not a
runtime collection. The lookup tables below keep these boundaries explicit.

**Source authorities:** [Generic instantiation](../docs/plans/phase-22-generics-monomorphized.md) · [Packs and structural properties](../docs/plans/phase-35-type-packs-typeid-structural-properties.md) · [Compile-time evaluation](../docs/plans/phase-42-structural-metaprogramming.md) · [Generic methods](../docs/plans/phase-48-generic-methods-extensions.md) · [Const generics](../docs/plans/phase-54-fixed-arrays-const-generics.md) · [Structural reflection and item sets](../docs/plans/phase-55-structural-reflection.md). The [phase index](../docs/plans/README.md)
records implementation status and precedence; frozen phase rules take priority
over this explanatory reference.

**Examples:** fenced snippets illustrate the surrounding rule and may omit
imports, declarations or an enclosing function. They are not all standalone
programs or execution claims. The complete [generics example](examples/generics.tn)
is validated separately from these fragments.

**On this page:** [6.1 Where generics appear](#61-where-generics-can-appear) ·
[6.2 Bounds](#62-bounds-and-where) · [6.3 Const generics](#63-const-generics) ·
[6.4 Type packs](#64-type-packs) · [6.5 for type](#65-for-type) · [6.6 when](#66-when) ·
[6.7 TypeMeta](#67-typemeta--the-query-surface) · [6.8 meta function](#68-meta-function-and-const)

The following program combines a nominal bound, a const-generic shape, a type
pack and a compile-time value calculation:

```tn
interface Tagged { @effect_ceiling("may_suspend,opaque_io", "may_suspend,opaque_io")  function tag(read self): i32; }
struct Sprite { id: i32, }
Sprite implements Tagged { function tag(read self): i32 { return self.id; } }

function identity<T>(x: T): T { return x; }
function tag_of<T: Tagged>(read x: T): i32 { return x.tag(); }   // bound

struct Buf<const N: usize> { data: [i32; N], }                    // const generic

function label<const N: usize>(): i32 {
    when (N == 3) { return 30; }                                  // compile-time selection
    else when (N == 4) { return 40; }
    else { return 0; }
}

struct Query<...Ts> {}                                            // type pack
function count<...Ts>(q: Query<Ts>): i32 {
    let n = 0;
    for type T of Ts { n = n + 1; }                               // unrolled per type
    return n;
}

meta function double(x: i64): i64 { return x * 2; }               // runs at compile time
const TWICE: i64 = double(21);

function main(): void {
    print(identity<i32>(7));                  // 7
    print(tag_of(Sprite(9)));                 // 9
    print(Buf<3>([1, 2, 3]).data.len());      // 3
    print(label<3>()); print(label<4>()); print(label<9>());
    print(count(Query<i32, f64, bool>()));    // 3
    print(TWICE);                             // 42
    print(Sprite.field_count());              // 1
    print(Sprite.Size);                       // 4
}
```

---

## 6.1 Where generics can appear

```tn
function identity<T>(x: T): T { return x; }
struct   Wrap<T>       { v: T, }
class    Box<T>        { v: T, }
interface Show<T>      { @effect_ceiling("may_suspend,opaque_io", "may_suspend,opaque_io")  function show(read self, v: T): void; }
enum     Maybe<T>      { Some(T), None, }
extension<T> Wrap<T> where T.Copyable { … }
```

| Form | Generic parameters | Notes |
|---|---|---|
| `function` | `<T, U: Bound, const N: usize, ...Ts>` | explicit call: `f<i32>(x)` |
| `struct` | same | arguments inferred from a literal, or written `Wrap<i32>(9)` |
| `class` | same | monomorphized |
| `interface` | same | generic methods allowed inside |
| `enum` | same | payloads use the parameters |
| `extension` | `extension<G> …` | block generics |
| `distinct` | **no** | a distinct type has no parameters |
| `type predicate` | yes | `type predicate P<T> = …` |

Explicit type arguments are spelled `f<T>(…)`. The `::<>` form was removed
(`E3510`). Arity mismatches are diagnosed at the use site.

Instantiation is **monomorphizing** and depth-limited to **64**: a nested
`Box<Box<…>>` past the ceiling is `E2204` at the instantiation point.

---

## 6.2 Bounds and `where`

Two mechanisms, both checked at instantiation.

```tn
function tag_of<T: Tagged>(read x: T): i32 { return x.tag(); }   // inline bound
function tag_of<T>(read x: T): i32 where T.Implements(Tagged) { … }  // structural

function needs_copy<T>(x: T) where T.Copyable { … }
function needs_both<T>(x: T) where T.Copyable && T.Size > 0 { … }
```

| Bound form | Meaning |
|---|---|
| `T: Interface` | nominal conformance |
| `T: A + B` | conjunction of interfaces |
| `where T.Implements(I)` | the same, in the structural predicate grammar |
| `where T.Copyable` | a derived structural property |
| `where T.Size > 8` | a const comparison |
| `where P<T>` | a named `type predicate` |
| `where a && b`, `where a \|\| b`, `where !a` | boolean structure |
| `where true` / `where false` | constant |

An unsatisfied nominal interface bound is **`E2406`**; an unsatisfied structural
`where` constraint is **`E4201`**. A predicate cycle is `E4204`, which prints the chain. `where` is also allowed on methods of
interfaces, extensions and `implements` blocks.

A generic caller must establish the requirements of a call whose arguments are
still generic. It cannot defer an unproved constraint and assume that every
future instantiation will satisfy it. For example, a `relay<T>` that calls
`store<T>` requiring `T.Copyable` must carry the corresponding guarantee.
[Deferred-constraint rejection](../tests/meta/where_generic_deferred.tn) records
this boundary. The requirement belongs to the generic API, even if one current
caller happens to pass `i32`.

---

## 6.3 Const generics

```tn
struct Buf<const N: usize> { data: [i32; N], }
function label<const N: usize>(): i32 {
    when (N == 3) { return 30; }
    else { return 0; }
}
```

For example: `Buf<3>([1,2,3]).data.len()` → `3`; `label<3>()` → `30`;
`label<8>()` → `0`.

| Rule | Detail |
|---|---|
| Declared type | must be `usize`; another integer type is `E5402` |
| Usable in | array lengths `[T; N]`, and `when` predicates |
| **Not** usable as a value | `let x = N;` is **`E0205`**: "`N` is a type, not a value" |
| Inference | from an array argument: `f(a)` with `f<const N>([i32; N])` and `a: [i32; 3]` infers `N = 3`. A parameter no argument names (`make<const N>()`) is `E5406` |
| Repetition | A const length can be used in a repeated initializer such as `[7; N]` for `[u64; N]`. |
| Const argument | a compiler-known value accepted by the bounded const evaluator, including supported `const`/meta results and layout queries |

Const parameters are compile-time only. A query such as `T.Size` (§6.7) can
supply a value expression; an array's `.len()` can supply its length. The compiler
matches symbolic const terms conservatively: simple identity normalization is
supported, but `N + 1 = 5` is not an inference solver. Provide an explicit argument
when the parameter cannot be recovered from type structure.

A const parameter can supply both the array length and the repetition count.
See the [checked example](../docs/ledger/probes/A54-19.tn).

---

## 6.4 Type packs

```tn
struct Query<...Ts> {}

function names<...Ts>(q: Query<Ts>): void {
    for type T of Ts { print(T.type_name()); }
}

function forward<...Ts>(x: Query<Ts>): void {
    let y = Query<Ts...>();          // expansion into a type-argument list
    let z: Query<Ts...> = y;
}
```

| Form | Spelling | Meaning |
|---|---|---|
| Pack parameter | `...Ts` | zero or more types, trailing only |
| Expansion | `Ts...` | splice into a tuple type or a type-argument list |
| Empty pack | `Query<>()` | legal |
| Iteration | `for type T of Ts` | one instantiation per element |
| Inference | from a `Query<A, B>` argument | |

For example: `Query<i32, f64, bool>` iterated by `for type T of Ts` counts `3`
elements.

A pack must be the **last** parameter (`pack_not_last.tn`). A pack in a
non-pack position is `pack_expected_type.tn`.

---

## 6.5 `for type`

Compile-time iteration; the body is unrolled once per type.

```tn
for type T of [Position, Velocity, i32] { … }   // explicit list
for type T of Ts { … }                          // a type pack
for type T of Position.Fields { … }             // structural domains
for type I of T.Interfaces { … }
for type A of T.GenericArguments { … }
for type E of T.Elements { … }
```

| Domain | Yields |
|---|---|
| `[A, B, …]` | the listed types |
| `Pack` | each element of the pack |
| `T.Fields` | each field's type |
| `T.Interfaces` | each implemented interface |
| `T.GenericArguments` | each type argument |
| `T.Elements` | the ordered tuple element types; use the domain only where supported by the structural-loop rules |

`break` and `continue` are rejected in structural loops (`E3504`); there is no
runtime loop to exit. Each body is instantiated for its type and can contain
runtime work, such as the `print` above. Expansion itself does not execute that
work during compilation. The per-loop limit is 256 elements (`E3505`); nested
loops have separate budgets.

The loop variable's `T.index` is a compile-time `usize` position starting at zero.
It is a member of the loop variable, not of every type. Type predicates may use
`A == B`/`A != B` for type identity and compare their indices to distinguish two
occurrences of the same type. Ordering two types is not supported.

`comptime for` is the removed spelling (`E3511`). For field names, attributes and
value projection use `for field`; for members of a build input use `for item`
([structural loops](04-expressions-control.md#45-for)).

Use `for type F of Position.Fields` when only field types are needed; use
`for field f of Position.Fields` when a field name or `value.(f)` projection is
also needed. The [field iteration example](../tests/meta/for_fields.tn) shows the
type-only form.

---

## 6.6 `when`

Compile-time selection over a structural predicate, decided at monomorphization.

```tn
function describe<T>(value: T) where T.Movable {
    let keep = value;
    when (T.TriviallyRelocatable) { print(1); }
    else when (T.FixedAfterPin)   { print(2); }
    else                          { print(3); }
}
```

| Rule | Detail |
|---|---|
| Predicate | the structural predicate grammar (§3.11 of [`03`](03-declarations.md)) |
| Chains | `else when (…)` |
| Final `else` | **required** — `E4202` (`when_not_exhaustive.tn`) |
| Arms | only the selected arm is instantiated |
| Position | statement, or the bounded item-level declaration form in Phase 55; not a value expression |
| `when` over a const parameter | `when (N == 3)` |
| Inside `for type` | allowed (`when_in_for_type.tn`) |

For example: `label<3>()` → `30`, `label<4>()` → `40`, `label<9>()` → `0` with an
`else when` chain.

---

<a id="67-typemeta--the-query-surface"></a>

## 6.7 `TypeMeta` — the query surface

A type used as a receiver exposes structural facts. Two spellings:

- **property style** — `T.Copyable`, `T.Size` (a constant);
- **method style** — `T.field_count()`, `T.field_name(0)`.

These queries are useful inside a `for type` body. Predicate syntax remains
restricted: property facts and supported const/type comparisons can drive
`where`/`when`; an ordinary method call is not admitted merely because it would
return a compile-time value.

### Property catalogue

`crates/ty/src/meta.rs` (`property_field_of`).

| Property | Type | Meaning |
|---|---|---|
| `T.Copyable` | `bool` | duplication leaves both values usable without duplicating a drop obligation; handles may share state |
| `T.Movable` | `bool` | the value may be relocated |
| `T.TriviallyRelocatable` | `bool` | relocation is a byte copy |
| `T.FixedAddress` | `bool` | the address is stable for the whole lifetime |
| `T.FixedAfterPin` | `bool` | the address is stable after `pin` |
| `T.NeedsDrop` | `bool` | the value has drop glue |
| `T.ThreadTransferable` | `bool` | ownership may cross a worker boundary |
| `T.ThreadShareable` | `bool` | a `read` view may cross a worker boundary |
| `T.Size` | `usize` | byte size |
| `T.Align` | `usize` | byte alignment |

### Method catalogue

`crates/ty/src/meta.rs` (`meta_field_of`).

| Method | Argument | Returns |
|---|---|---|
| `T.field_count()` | — | number of fields |
| `T.field_name(i)` | const index | field name |
| `T.field_type_name(i)` | const index | field type name |
| `T.generic_arg_count()` | — | generic argument count |
| `T.interface_count()` | — | implemented interface count |
| `T.interface_name(i)` | const index | interface name |
| `T.attr_count()` | — | attribute count |
| `T.attr_name(i)` | const index | attribute name |
| `T.attr_arg_count(i)` | const index | argument count of attribute `i` |
| `T.attr_arg_name(i, j)` | two indices | argument name |
| `T.attr_arg_value(i, j)` | two indices | argument value |
| `T.has_attr("name")` | name | `bool` |
| `T.attr_index_of("name")` | name | index or sentinel |
| `T.is_movable()` | — | `bool` |
| `T.needs_drop()` | — | `bool` |
| `T.is_trivially_relocatable()` | — | `bool` |
| `T.variant_count()` | — | enum variant count |
| `T.variant_index_of("V")` | name | index |
| `T.type_guid()` | — | the `@type_guid` value |
| `T.typeinfo_flags()` | — | Phase 38 flags word |

### Identity and names

| Query | Result | Use |
|---|---|---|
| `T.type_name()` | the type's source name | printing, diagnostics |
| `T.typeid()` | a build-local type identity | `TypeSet` membership, `==`, `>` |
| `T.typeinfo()` | a `Ptr` to a runtime descriptor | trusted reflection, `@reflect` |
| `T.typeinfo_flags()` | flags word | reflection gating |

The [storage-utility contract](../docs/plans/phase-41-generic-storage-utilities.md)
records that the source-level result of `T.typeid()` is `i64` in v1, not a distinct opaque
`TypeId` type. It can be compared and passed to `TypeSet.contains`; an arbitrary
integer not in the set is simply absent. Identities are build-local and must not
be serialized as a stable type key. See
[identity representation](../tests/storage/type_set_typeid_is_i64.tn) and
[set operations](../tests/storage/type_set.tn).

`T.type_name()` is descriptive text. `T.typeinfo()` concerns runtime descriptors
and the Phase 38 reflection boundary; it does not make private fields or arbitrary
live object contents available to compile-time code.

Use property queries for a requirement (`where T.Copyable`) and method queries
for metadata such as field names. Neither spelling is an instance method:
`Widget.field_count()` queries the type; `widget.field_count()` is ordinary
method lookup and does not become reflection automatically.

### Observed limits

| Situation | Result |
|---|---|
| `field_count` on a **value** (`q.field_count()`) | `E2801 no method` — it is a type-receiver query |
| `generic_arg_count` on a pack instantiation | reports `1` for any number of pack elements (`Pair<i32,f64>` correctly reports `2`) |
| `size_of<[i32; 4]>()` | `E0205` + `E0301` — an array type cannot be an explicit type argument; bind it and use `size_of(v)` |
| `Size`/`Align` as a plain type argument | a trailing path segment literally named `Size`/`Align` is reserved for the query |

---

## 6.8 `meta function` and `const`

```tn
meta function double(x: i64): i64 { return x * 2; }
meta function sum3(a: i64, b: i64, c: i64): i64 { return a + b + c; }

const TWICE: i64 = double(21);
const TOTAL: i64 = sum3(TWICE, 1, 2);
```

| Rule | Detail |
|---|---|
| Evaluation | at compile time, feeding `const` initializers |
| Allowed body | straight-line code, `let`, arithmetic, calls to other `meta` functions, bounded loops |
| Forbidden | runtime calls (`meta_runtime_call.tn`), unbounded recursion |
| Budget | a step budget; exceeding it is diagnosed (`meta_budget.tn`) |
| Cycles | `meta_cycle.tn` |
| `const` | folded; an out-of-range folded initializer is `E0314` |

For example: `TWICE` is `42`, `TOTAL` is `45` (the fixture prints `42` then `45`).

A `meta function` is not callable from runtime code; a `const` is immutable (assignment is `E0305`), although its folded value can be
used by runtime expressions.

---

<a id="69-build-input-and-build-generator"></a>

## 6.9 `build input`

```tn
build input commands = items_with_attribute(@command);

@command
function hello(): void { }
```

| Form | Meaning |
|---|---|
| `build input NAME = capability;` | a named **item set** over the declaration graph; `NAME.count` is its `usize` size |
| `@command` and friends | the attributes a capability selects on |

The set is not a value: `println(commands)` is `E5506`. Read its size - a `usize` compile-time
constant, valid wherever a `const` is - and use it as an array length:

```tn
const COMMAND_COUNT: usize = commands.count;
let table: [i32; commands.count] = [0; commands.count];
```

`build generator` is **retired** (**`E5508`**): write the declarations at the top level, or
select and repeat them with an item-level `when`/`for type`. The members are also iterated by a
structural loop, checked once per member:
`for item c of commands { … }`. The handle reports `c.name`, `c.IsFunction`, `c.IsType` and
`c.Type`, and a function member may be called; `when (c.IsFunction)`/`when (c.IsType)` select per
member. It is documented with the other structural loops in
[`04`](04-expressions-control.md#for-item----item-set-iteration).

**Status: Partial.** `build input` and its items are implemented: the set, `.count`, the member
list and `for item`. Arbitrary host-side build graphs, product wiring, and install/run actions are
spec-only; see [`07-modules-packages.md`](07-modules-packages.md) §7.6.

---

## 6.10 `type predicate`

```tn
type predicate CopyableAndSized<T> = T.Copyable && T.Size > 0;
// Given an interface Tagged:
type predicate HasTag<T> = T.Implements(Tagged);
```

A named structural predicate, usable in `where` and `when`. The formula grammar
is restricted (§3.11 of [`03`](03-declarations.md)): `||`, `&&`, `!`,
parentheses, `true`/`false`, `T.Property`, `T.Implements(I)`, const comparisons
with `<` `<=` `>` `>=` `==` `!=`, and predicate application.

A cycle among predicates is `E4204`. An unknown property is diagnosed
(`predicate_unknown_property.tn`); a missing predicate is
(`predicate_missing.tn`).

---

## 6.11 Limits and diagnostics

| Situation | Code |
|---|---|
| generic instantiation deeper than 64 | `E2204` |
| unsatisfied interface bound | `E2406` |
| `where` / predicate not satisfied | `E4201`; `E4204` for a cycle |
| non-`usize` const argument | `E5402` |
| const parameter not inferable | `E5406` |
| const parameter used as a value | `E0205` |
| Repetition count unavailable at compile time | `E5407` |
| `when` without a final `else` | `E4202` |
| `break` / `continue` in a structural loop | `E3504` |
| structural loop exceeds its per-loop expansion budget | `E3505` |
| `comptime for` | `E3511` |
| `::<>` type application | `E3510` |
| type-receiver query used as a value method | `E2801` |
| unknown `TypeMeta` query | `E4209`-family (see `type_meta_bad.tn`) |
| `meta` budget exceeded | `E4211` (see `build_generator_e4211.tn`) |
| `meta` cycle | `E4204` |

---

## 6.12 What does not exist

| Absent | Nearest available |
|---|---|
| higher-kinded types | none |
| associated types on interfaces | plain type parameters |
| specialization / overlapping impls | `when` selection |
| const generics of a non-`usize` type | `usize` only |
| const parameters as runtime values | `TypeMeta` queries, or a `const` item |
| arbitrary user execution during structural type checking | bounded `meta function` evaluation produces values; `where` uses compiler-known predicates |
| variadic runtime functions | type packs are compile-time only |
| unrestricted private-field reflection across modules | use the supported metadata/visibility boundary; `trusted` is not a blanket visibility override |
