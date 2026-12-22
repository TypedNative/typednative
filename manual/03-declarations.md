# Declarations

[Manual](index.md) · [Previous: Types](02-types.md) · [Next: Expressions and control flow](04-expressions-control.md)

Use declarations to define data, behavior and module APIs. Start with a `struct`
for a value, choose a `class` when identity and shared object state are required,
and use an `interface` to state a behavior contract. Methods may live in a
struct or class body; extensions add methods separately, and `implements`
records nominal conformance.

The inventory is a syntax lookup. The following sections explain construction,
method lookup, visibility, attributes and the limits that affect API design.

**Source authorities:** [Methods, interfaces and overloads](../docs/plans/phase-24-interfaces-extensions-overloads.md) · [Classes and identity](../docs/plans/phase-25-classes-reference-semantics.md) · [Attributes and grouped selection](../docs/plans/phase-32-alignment-repr-attributes.md) · [Generic methods and extensions](../docs/plans/phase-48-generic-methods-extensions.md) · [Globals and initialization](../docs/plans/phase-45-globals-statics-init.md). The [phase index](../docs/plans/README.md)
records implementation status and precedence; frozen phase rules take priority
over this explanatory reference.

**Examples:** fenced snippets illustrate the surrounding rule and may omit
imports, declarations or an enclosing function. They are not all standalone
programs or execution claims. The complete [declarations example](examples/declarations.tn)
is validated separately from these fragments.

**On this page:** [3.1 Inventory](#31-item-inventory) · [3.2 struct](#32-struct) ·
[3.3 class](#33-class) · [3.4 interface](#34-interface) · [3.5 extension and UFCS](#35-extension) ·
[3.6 implements](#36-conformance-block--type-implements-i) · [3.7 enum](#37-enum) ·
[3.9 function](#39-function) · [3.10 const and globals](#310-const-globals-and-static-let) ·
[3.14 attributes](#314-attributes) · [3.15 access and storage](#315-access-and-storage-intents) ·
[3.16 type aliases](#316-type-aliases)

The following program combines value construction, nominal conformance, an
extension method and virtual dispatch:

```tn
struct Point { x: i32, y: i32, }

class Animal {
    name: string,
     @effect_ceiling("may_suspend,opaque_io", "may_suspend,opaque_io") virtual function speak(read self): string { return "animal"; }
}
class Dog extends Animal {
    breed: string,
    override function speak(read self): string { return "dog"; }
}

interface Display { @effect_ceiling("may_suspend,opaque_io", "may_suspend,opaque_io")
    function display(read self): string; @effect_ceiling("may_suspend,opaque_io", "may_suspend,opaque_io")
    function show(read self): void { print(self.display()); }   // default method
}
Point implements Display {
    function display(read self): string { return `(${self.x}, ${self.y})`; }
}

extension Point {
    function manhattan(read self): i32 { return self.x + self.y; }
}

function main(): void {
    let p = Point { y: 2, x: 1 };      // named literal, any order
    p.show();                          // (1, 2)
    print(p.manhattan());              // 3
    let a: Animal = Dog("rex", "lab");
    print(a.speak());                  // dog — virtual dispatch
}
```

---

## 3.1 Item inventory

```tn
struct      Name<…> { field: T, … }
class       Name<…> extends Base implements I, J { field: T, …  function m(read self): R { … } }
interface   Name<…> extends Super, Other { @effect_ceiling("may_suspend,opaque_io", "may_suspend,opaque_io")  function m(read self): R; @effect_ceiling("may_suspend,opaque_io", "may_suspend,opaque_io")   function d(read self): R { … } }
extension   T { … }        extension Name for T { … }        extension<G> Name<G> where … { … }
Type implements I, J { function m(read self): R { … } }
enum        Name<…> { A, B(T), C(T) = 3, }
distinct    Name = Base;
function    name<…>(params): Ret where … { … }
@abi("family", major = N) extern(public) function name(params): Ret { … }   // Public ABI, see 08
const       NAME: T = expr;
let         NAME: T = expr;          // top level: a global
type predicate Name<…> = formula;
type Name = Type;          // a module-local alias (3.16)
build input NAME = capability;
function name = overload { a, b };
import a.b.c;   import a.b.c as x;   import c "header.h" as ns;
export  <item>       internal <item>
```

`pub` is **not** a visibility keyword. Visibility is a three-step lattice
(`Module < Package < Public`): no modifier is **module-private**, `internal` is
**package-private**, `export` is **public**.

---

## 3.2 `struct`

```tn
struct Point {
    x: i32,
    y: i32,
}

struct Pair<T> {
    left: T,
    right: T,
}
```

| Rule | Detail |
|---|---|
| Fields | `name: Type`, comma-separated, trailing comma allowed |
| Field order | declaration order, with C-style padding |
| Inheritance | **none** — a struct cannot `extends` |
| Construction | `Point(1, 2)` positional, or `Point { x: 1, y: 2 }` named |
| Named literal | every field exactly once, any order, reordered to declaration order |
| Shorthand | `Point { x, y }` when bindings of those names exist |
| Spread | `..other` is **deferred** (`design-alignment` §13) |
| Methods | `function` members in the body are inherent methods; `extension` may also declare methods |
| Attributes | any (§3.14), including `@align`, `@repr(C)`, `@fixed_address` |

For example: named literal with reversed fields compiles and is ordered by
declaration ([tests/foundations/struct_literal.tn](../tests/foundations/struct_literal.tn)).

A generic struct's arguments can be inferred from a literal's field values.
An instance method has a `self` receiver; a receiver-less member is an associated
function called through the type:

```tn
struct Counter {
    n: i32,
    function zero(): Counter { return Counter(0); }
    function bump(write self): void { self.n = self.n + 1; }
}
// let c = Counter.zero(); c.bump();
```

Struct methods use static lookup. `virtual` and `override` belong to classes;
on a struct method they are `E2605`. See
[body methods](../tests/layers/struct_methods.tn) and
[the method rules](../docs/plans/phase-24-interfaces-extensions-overloads.md).

---

## 3.3 `class`

```tn
class Animal {
    name: string,

     @effect_ceiling("may_suspend,opaque_io", "may_suspend,opaque_io") virtual function speak(read self): string {
        return "animal";
    }
}

class Dog extends Animal {
    breed: string,

    override function speak(read self): string {
        return "dog";
    }
}
```

| Rule | Detail |
|---|---|
| Base class | at most one (`E2601` for a second) |
| Interfaces | `implements I, J` on the class header, or a separate `Type implements …` block |
| Fields | declared like struct fields |
| Methods | `[trusted] [virtual] [override] function name(…)` |
| `virtual` | the method may be overridden; dispatch goes through the vtable |
| `override` | redefines an inherited `virtual` |
| Missing `override` | a derived method that shadows a base `virtual` is `E2609` |
| Mismatched signature | `E2608` |
| Identity | a class value is an 8-byte handle; assignment copies the handle, not the object |
| Storage | **requires managed storage**; the compiler selects `Heap + Traced` and emits a `P1900` performance note |
| `Copyable` | yes: copies share the same object |
| Construction | `Dog("d", "lab")` — base fields first, then derived |
| Upcast | `let a: Animal = Dog(…)` — no slicing |

A class's identity survives upcasting. Copying a handle does not clone fields,
and mutating through a permitted writable handle changes the shared object.
Use a struct owner with `Drop` for deterministic resource release; class objects
are collector-managed and do not run a user destructor.

The example below shows a base-typed parameter dispatching to the derived method.

```tn
class Animal { name: string,  @effect_ceiling("may_suspend,opaque_io", "may_suspend,opaque_io") virtual function speak(read self): string { return "animal"; } }
class Dog extends Animal {
    breed: string,
    override function speak(read self): string { return "dog"; }
}
function talk(read a: Animal): string { return a.speak(); }
function main(): void {
    let a: Animal = Dog("d", "lab");
    print(talk(a));
}
```

The call returns `"dog"`, because dispatch follows the dynamic object.

### Deferred

Precise/compacting GC and storage-policy integration for class fields are
deferred (phase 26 banner). Flow devirtualization is phase 29.

---

## 3.4 `interface`

```tn
interface Display { @effect_ceiling("may_suspend,opaque_io", "may_suspend,opaque_io")
    function display(read self): string; @effect_ceiling("may_suspend,opaque_io", "may_suspend,opaque_io")

    function show(read self): void {
        print(self.display());
    }
}

struct User { name: string, }

User implements Display {
    function display(read self): string {
        return self.name.clone();
    }
}

function main(): void {
    let u = User("dan");
    u.show();          // prints "dan"
}
```

| Rule | Detail |
|---|---|
| Supertypes | `interface A extends B, C`; conformance follows `extends` (an implementer coerces to each super-interface, and an itable is emitted for each) |
| Method forms | signature only (`;`) or a **default body** (`{ … }`) |
| Default methods | instantiated per implementer: `Self` binds to the concrete type, so `self.display()` resolves to the implementation |
| Generic methods | allowed, with their own `where` |
| Associated functions | a method with **no receiver** is an associated function of the implementer: `Type.zero()`. It has no itable slot and makes the interface non-object-safe (`E2506`) |
| Value form | a fat pointer `{data, itable}`, 16 bytes |
| `Copyable` | no |
| Object safety | generic methods, associated functions without a receiver, and methods using `Self` beyond the receiver prevent the corresponding interface-value dispatch (`E2506`); use a concrete generic bound |
| Construction | no constructor; you coerce an implementer at a `P03` §5.9 site |

An interface bound preserves the concrete implementer during generic checking.
An interface value instead uses a runtime dispatch table and must meet object
safety. Declaring a generic method is allowed; invoking it through an erased
interface value is not thereby allowed.

For example: [tests/interfaces/default_method.tn](../tests/interfaces/default_method.tn) runs (prints `dan`).

An associated function has no receiver:

```tn
interface Zero { @effect_ceiling("may_suspend,opaque_io", "may_suspend,opaque_io")  function zero(): Self; }
Point implements Zero {
    function zero(): Point { return Point(0, 0); }
}
// Point.zero().x  ->  0
```

Through a bound the same call is made on the type parameter: `T.zero()` with
`T: Zero` (`tests/interfaces/associated_function_*.tn`).

### Deferred

`Heap + Owned` / non-traced interface storage is deferred (phase 27 banner).

---

## 3.5 `extension`

Four accepted shapes (S02 renamed the keyword from `extend`; the old spelling is
`E3514`):

```tn
extension User {
    function greeted(read self): string { return `hi ${self.name}`; }
}

extension<T> Buf<T> where T.Copyable {
    function first(read self): T { … }
}

extension Display for User {
    function display(read self): string { … }
}

export extension Display for User { … }
```

| Rule | Detail |
|---|---|
| Receiver | the type after `extension`, or after `Name for` |
| Generics | `extension<G> …` introduces block generics |
| `where` | a structural predicate over the receiver/generics |
| Methods | `function` declarations; `virtual`/`override` are not meaningful here |
| Resolution | static: `u.greet()` resolves to `greet(u)` |
| Coexistence | `extension T` and `extension Name for T` may both target `T`; the named form is what an `export` uses |
| Import | extensions activate **only** through `import`; importing a module never activates an extension pack (Phase 48 §5.6) |
| Keyword | `extension` is a hard keyword; `extend` is an identifier except at item/statement position followed by a type, name or `<`, where it is `E3514` |

For example: [tests/methods/extend_basic.tn](../tests/methods/extend_basic.tn) prints `hi dan` then `id:dan`.

### Method-call fallback to a free function (UFCS)

`x.f(args)` resolves in tiers: first a method of the type, then an extension method
that is in scope, and **last** a visible free function `f` whose first parameter
accepts `x`, called as `f(x, args)`. An earlier tier always wins; the rewrite is
accepted only if the resulting call type-checks, otherwise the original error
(`E2801`/`E0302`) stays. Phase 24 rev 23.

```tn
function twice(read x: i32): i32 { return x * 2; }

function main(): void {
    let n = 21;
    print(n.twice());       // 42 — the call is twice(n)
}
```

 Overload groups are not consulted for this fallback.

### The one always-active extension

`Result.map_error<E2>` is injected into every module (Phase 48 §5.12). It is the
only extension that needs no import.

---

<a id="36-conformance-block--type-implements-i"></a>

## 3.6 Conformance block — `Type implements I`

```tn
struct User { name: string, }

User implements Printable {
    function print(read self): void { print(self.name); }
}
```

The block may list several interfaces (`implements I, J`) and lives at item
position, outside the type's own declaration. A class may instead (or also) list
interfaces on its header.

Every interface method must be implemented unless the interface supplies a
default. A missing method, an extra method, or a signature mismatch is diagnosed
against the interface.

---

## 3.7 `enum`

```tn
enum Token {
    Word(string),
    Number(i32),
}

enum Color {
    Red,
    Green,
    Blue,
}

@repr(u8)
enum Code {
    Ok = 0,
    Bad = 1,
}
```

| Rule | Detail |
|---|---|
| Variants | `Name`, `Name(T)`, `Name(A, B, …)` |
| Fieldless variant value | only as `Color.Red` or the leading-dot `.Red` against an expected type; a bare `Red` is `E0201` |
| Payload construction | `Token.Word("hi")` |
| Explicit discriminant | `A = 3` on a fieldless variant |
| `@repr(iN\|uN)` | fieldless enum stored as that integer; materializing it inbound requires the enum to be total (`E49xx`) |
| Attributes | per variant, `@extraction_target` and `@must_handle` |
| Layout | tag + largest payload, unless `@repr(iN\|uN)` |
| `Copyable` | iff every payload of every variant is |
| Exhaustiveness | `match` must cover every variant or end with `else` |

For example: [tests/enums/dot_variant_match.tn](../tests/enums/dot_variant_match.tn) matches `.Word(s)` / `.Number(n)`.

### Variant doc comments and diagnostics

`@extraction_target` marks the variant that conditional extraction (`if let`
without an explicit pattern, `try … else`) targets. A multi-payload target is
rejected — the compiler will not invent a tuple. `@must_handle` requires an
explicit arm.

---

## 3.8 `distinct`

```tn
distinct Meters = f64;
```

A nominal type over a base representation. Layout and ABI equal the base; the
type identity is its own, so no implicit conversion in either direction. It is a
contextual word, not a keyword.

---

## 3.9 `function`

```tn
function add(a: i32, b: i32): i32 {
    return a + b;
}

function ident<T>(x: T): T { return x; }

function label<const N: usize>(): i32 {
    when (N == 3) { return 30; }
    else { return 0; }
}

function apply(read f: function(i32) -> i32, v: i32): i32 {
    return f(v);
}

async function fetch(): i32 { … }

trusted function poke(p: Ptr<u8>) { … }

meta function fold(x: i32): i32 { … }
```

| Part | Syntax | Notes |
|---|---|---|
| Modifiers | `async`, `trusted`, `meta` | contextual words before `function` |
| Name | identifier | |
| Generics | `<T, const N: usize, ...Ts>` | bounds `T: A + B` |
| Parameters | `[storage] [access] name: Type` | comma-separated |
| Receiver | `read self` / `write self` / `move self` | type inferred as `Self`; the `: Self` may be omitted |
| Return | `: [access] Type` | omitted means `void` |
| `where` | structural predicate | after the return type |
| Contracts | `requires NAME is STATE`, `ensures NAME is STATE` | Phase 45; states `uninitialized`/`initializing`/`live`/`moved`/`dropped` |
| Body | `{ … }` | required unless `extern(ABI)` |
| FFI | `extern(C) function f(…): R;` | foreign declaration; see [native ABI](../docs/plans/phase-49-ffi-native-abi.md) |
| Public ABI | `@abi("family", major = N) extern(public) function f(…): R { … }` | has a body; see [`08-public-abi.md`](08-public-abi.md) |

The return arrow is **`:`**, not `->`. `->` appears only inside a function type
(`function(i32) -> i32`) and a closure's declared return.

### Overload groups

```tn
function render = overload { render_int, render_str };
```

The group is a dispatch table over same-named sibling declarations. Resolution
picks by argument type. [tests/overload](../tests/overload) has 16 fixtures.

### Contracts

A contract names a **program-storage** object and its lifecycle state:

```tn
function init() requires config is uninitialized ensures config is live {
    …
}
```

An unknown state name is `E0002`; a clause that cannot be proven is `E4507`.

---

## 3.10 `const`, globals, and `static let`

```tn
const LIMIT: i32 = 10;               // compile-time constant
let counter: i32 = 0;                // program storage (a global)
let unset: i32;                      // declared, not initialized: E4505 on a read
let g: Handle = undefined;           // same, spelled explicitly

function f(): void {
    static let cache: i32 = 0;       // program storage with lexical scope
}
```

| Form | Lifetime | Mutable | Initializer |
|---|---|---|---|
| `const NAME: T = e;` | compile time | no | required, folded |
| `let NAME: T = e;` at top level | program | yes | optional |
| `static let NAME: T = e;` in a block | program | yes | optional |
| `const NAME: T = e;` in a block | the block | no | required, folded (`A45-04`) |
| `extern(ABI) let NAME: T;` | program, foreign | — | none |

- A block-scope `const` is an immutable (`read`) binding whose initializer folds with
  the same evaluator as a module `const`: no initializer or `undefined` is `E4501`,
  a non-constant initializer is `E4213`/`E4502`, and assigning to it is `E0305`.
  `const` of a `string` stays `E4503`.

  ```tn
  function scaled(read x: i32): i32 {
      const FACTOR: i32 = 10;
      return x * FACTOR;
  }
  ```

- A folded `const`/global integer initializer out of range for its declared type
  is `E0314`.
- An uninitialized global or local (`let x: T;` or `= undefined`) is tracked by
  definite-initialization analysis: a read before the first assignment is
  **`E4505`** "`x` may be undefined here". Assignment first is fine.
- A value **moved into** a global transfers its drop obligation to that storage.
  There is **no program-exit drop pass**: a global holding a `NeedsDrop` value is
  dropped only when it is moved out into a local that then drops. See
  [tests/drop/move_into_global_drop_count.tn](../tests/drop/move_into_global_drop_count.tn).
- `@align` is **not** accepted on a global or a local `static` (`E3206`).

Choose `const` for a folded value and `static let` for one program-duration
storage identity in a lexical scope. Neither implies runtime initialization on
import. Initialize runtime state explicitly and use lifecycle contracts where
required; program-exit destruction is not supplied.

---

## 3.11 `type predicate`

```tn
type predicate CopyableAndSized<T> = T.Copyable && T.Size > 0;
```

A named structural predicate usable in `where` clauses and `when`. The formula
grammar is restricted to:

```
formula := formula '||' formula
         | formula '&&' formula
         | '!' formula
         | '(' formula ')'
         | 'true' | 'false'
         | Type '.' Property
         | Type '.' 'Implements' '(' Type ')'
         | Const op Const
         | PredicateName '<' args '>'
```

`op` is one of `<` `<=` `>` `>=` `==` `!=`. Property names are the type-predicate
table in [`02`](02-types.md) §2.16.

---

## 3.12 `build input`

```tn
build input commands = items_with_attribute(@command);

@command
function hello(): void {}
```

A build input names a capability over the declaration graph and denotes an **item
set**; `commands.count` is its `usize` size (a compile-time constant), and the
name itself is not a value (`println(commands)` is `E5506`). Its members are
visited by a `for item` loop
([`04`](04-expressions-control.md#for-item----item-set-iteration)).

`build generator`, the old declaration generator, is **retired** (**`E5508`**):
declarations are written at the top level, or selected and repeated by an
item-level `when` or `for type` ([`04`](04-expressions-control.md)).

**Status: Partial.** The item set, `.count` and `for item` work. Arbitrary
host-side build graphs and product wiring are spec-only; see
[`07-modules-packages.md`](07-modules-packages.md) §7.6.

---

## 3.13 Visibility and imports

```tn
export struct Api { … }       // public: importable from any package
internal function helper(): void { … }   // package: every module of this package, no other package
struct Local { … }            // no modifier: this module only

import a.b.c;
import a.b.c as x;
import c "header.h" as ns;
```

| Rule | Detail |
|---|---|
| `export` | public: importable by any module of any package |
| `internal` | package-private: importable by every module of the declaring package, `E4416` from another package; cannot modify an `import` (`E4431`) |
| Conflict | `export internal x` and `internal export x` are `E4431` |
| No modifier | module-private: importing it from another module is `E4305 not exported by module` |
| Leak | a public API may not expose a package-internal declaration (`E4417`) |
| `import` | not re-exported: imports are non-transitive |

Module paths, layers and package manifests are in
[`07-modules-packages.md`](07-modules-packages.md).

---

## 3.14 Attributes

An attribute is `@name` or `@name(args…)` before an item, field, variant, method,
parameter or `let`. Arguments are positional (`@align(16)`) or named
(`@component(storage = sparse)`).

### Compiler-known attributes

| Attribute | Placement | Effect | Wrong placement |
|---|---|---|---|
| `@align(N)` | struct, enum, function, method | raises alignment; `N` a power of two ≤ 4096 | `E3206` on a field, class, global, local `static` |
| `@repr(C)` | struct, enum, class | C field order/padding | `E3202` if unknown |
| `@repr(packed)` | struct, enum | no padding | |
| `@repr(column_major)` / `@repr(row_major)` | matrix-carrying type | storage order | |
| `@repr(iN\|uN)` | **fieldless enum only** | integer representation | `E3202` elsewhere |
| `@repr(public)` / `@repr(public, iN)` | struct / fieldless enum | the layout is part of a Public ABI contract | `E3202` on a class; see [`08`](08-public-abi.md) |
| `@abi("family", major = N)` | `extern(public)` function, or supported standalone file identity | the family and major version of the contract | `E5302`/`E5303`/`E5306` |
| `@fast_math` | function declaration | relaxed FP | `E3303` elsewhere or with arguments |
| `@test` | supported module-scope native test function | native test discovery and validation | `E3208` |
| `@deprecated` / `@deprecated("message")` | supported declarations, fields and variants | warn at uses (`W3202`) | `E3210` on a local, duplicate or malformed marker |
| `@global_allocator` | top-level `let` | mark the program allocator; declaration rules apply separately | `E3207` on other positions or duplicates |
| `@experimental_opt(dynamic_loop, owner_return_slots)` | function or method declaration | request the named experimental optimizations in this definition | `E3211` for invalid placement, arguments or duplicate options |
| `@group_attr(@a, @b(...))` | any existing attribute-bearing position | expand a nonempty group into ordinary attributes | `E3212` for an empty group or members without `@`; each member keeps its own validation |
| `@fixed_address` | struct/type | address never changes | |
| `@fixed_after_pin` | struct/type | address stable after `pin` | |
| `@extraction_target` | enum **variant** | conditional-extraction target | `E4606` elsewhere |
| `@must_handle` | enum **variant** | requires an explicit arm | `E4606` elsewhere |
| `@trusted_access` | function/method/struct | marks the low-level surface auditable | |
| `@symbol("name")` | `extern` function/global | linker symbol | `E4902` on a non-`extern` declaration |
| `@opaque` | `extern` type | incomplete type | |
| `@reflect` | type | emit reflection metadata | |
| `@type_guid(id)` | type | stable type identifier | |
| `@thread_bound` | type | pinned to one thread | |
| `@thread_safe` | type | safe to share | |
| `@thread_follows` | type | thread affinity follows the owner | |

### Experimental optimizations

Use an annotation when you want to evaluate one experiment in a particular
function. The definition is the unit of selection; annotating a caller does not
recursively annotate the functions it calls. Keep ordinary correctness independent
of whether an eligible transformation is selected.

```tn
@experimental_opt(dynamic_loop)
function update(write dst: Slice<f32>, read src: Slice<f32>, read n: usize): void {
    let i: usize = 0;
    while (i < n) {
        dst[i] = src[i] * 2.0 + 1.0;
        i = i + 1;
    }
}
```

`@experimental_opt(...)` requests specific compiler experiments; it does not mark
an API as unstable. It requires one or more **positional, unquoted names**:

| Option | Scope and current implementation |
|---|---|
| `dynamic_loop` | Consider eligible loops in the annotated function, including its generic instances. The current family is unit-stride `usize` loops over `Slice<f32>`/`Slice<f64>`. Runtime length, overflow and alias/header guards select a vectorizable copy; failure retains the original checked scalar loop. |
| `owner_return_slots` | Consider eligible owner-returning calls **inside the annotated caller**, using proven private destination slots. Marking a factory does not enable all its unannotated callers. |

Multiple distinct options may appear in one annotation, or in separate
annotations on the same function. Unknown names, strings, named arguments,
empty lists and repeated options are `E3211`. The attribute is supported on free
functions and methods, not types, fields, enum variants, constants, globals,
local bindings or individual loops.

These requests never bypass legality, ownership, Drop, bounds or alias proofs and
do not guarantee vectorization or a speedup. The current emitters support LLVM
x86_64 executable builds; debug (`-g`), shared and other targets retain the
ordinary implementation. No annotation changes the public ABI or GC policy.
Short loops can regress, so unannotated definitions stay opted out by default. For bounded
single-loop kernels, direct calls whose `usize` count is proven to be zero or one
may use a private copy of the original checked scalar implementation. This keeps
the short call cheap without weakening any guard in the original function.
Larger, unknown and indirect calls retain the existing experimental behavior;
there is no universal element-count threshold.
Use `--emit-loops` to inspect conditional dynamic-loop candidates.

The corresponding environment overrides remain available for controlled testing:

| Variable | Feature |
|---|---|
| `TN_EXPERIMENTAL_DYNAMIC_LOOPS` | `dynamic_loop` |
| `TN_EXPERIMENTAL_OWNER_SLOTS` | `owner_return_slots` |

For each variable, `1` enables global consideration, `0` disables that feature
including explicit annotations, and an unset/other value uses only annotations.
Unsupported build profiles still win over every request. Cached code separates
disabled, explicitly selected and global modes.

### Grouped attributes

Use a group to keep a related list of attributes together in source. It changes
how attributes are written, not what positions or combinations are legal. In
particular, grouping `@test` with another attribute does not relax the native
test's own allowed-attribute restrictions.

```tn
@group_attr(@align(16), @repr(C))
struct Position {
    x: f32,
    y: f32,
}

@group_attr(@experimental_opt(dynamic_loop), @align(16))
function transform(write dst: Slice<f32>, read src: Slice<f32>, read n: usize): void {
    let i: usize = 0;
    while (i < n) {
        dst[i] = src[i] * 2.0 + 1.0;
        i = i + 1;
    }
}
```

`@group_attr` is syntactic composition, not a named preset or alias declaration.
Every member starts with `@`, and at least one member is required. Groups may
nest within the existing parser nesting limit. They expand in source order;
`tn fmt` prints the ordinary expanded attributes.

Members retain their normal placement, conflict and duplicate rules. For example,
`@group_attr(@align(16), @repr(packed))` still fails with `E3202`. A group does
not make an otherwise unsupported attribute position valid. Library attributes
remain preserved, and `--deny-unknown-attrs` still rejects unknown members.
Reflection sees the expanded attributes: a grouped `@component(...)` is visible
to `T.has_attr("component")`; the wrapper `group_attr` itself is not metadata.

Grouped file identity: a standalone `@group_attr(@abi("family", major = 1));`
may expand to exactly one file-level `@abi`; it keeps the existing single
identity rules. Other standalone groups are E3212. Malformed group diagnostics
and fatal nesting errors are preserved before native-test source removal.

For the exact selection and expansion contract, see
[Phase 32 §5.9](../docs/plans/phase-32-alignment-repr-attributes.md#59-explicit-experimental-selection-and-grouped-attributes-rev14).
Compare [a selected dynamic loop](../tests/attributes/experimental_dynamic.tn),
[caller-selected owner slots](../tests/attributes/experimental_owner_slots.tn),
and [duplicate-option rejection](../tests/attributes/experimental_duplicate_e3211.tn).
These are bounded experiments, not promises of performance.

### Removed attributes

| Attribute | Replacement | Diagnostic |
|---|---|---|
| `@address_sensitive` | `@fixed_after_pin` | `E3605` |
| `@non_movable` | `@fixed_address` | `E3605` |

### User and library attributes

Any other `@name` is preserved and queryable at compile time
(`T.has_attr("component")`, `T.attr_index_of(...)`, `T.attr_arg_value(...)`).
[tests/attributes/lib_attributes.tn](../tests/attributes/lib_attributes.tn) uses `@component(storage = sparse,
replicate = true)` and `@networked(reliable = true, channel = 2)`.

Strict checking: `--deny-unknown-attrs` turns an unrecognized attribute into
`E3204`. Without it, library attributes are preserved and accepted.
A one-edit typo of a compiler-known name can still produce `W3201` naming the
likely intended attribute.

### `@align` validation

| Value | Result |
|---|---|
| positive power of two, ≤ 4096 | accepted |
| positive, not a power of two | `E3201` |
| > 4096 | `E3205` |
| not a constant integer | `E3201` |

---

## 3.15 Access and storage intents

Access describes permitted use; storage describes where a value lives and who
reclaims it. The supported positions differ, so do not treat the two as a
freely interchangeable pair of modifiers. Declare access on parameters and
receivers, and use `managed` on a supported binding when traced storage is wanted.

### Access

| Intent | Meaning |
|---|---|
| *(omitted)* | the declaration's default: a value parameter is read-only; a receiver is read |
| `read` | borrow immutably; the value is not consumed |
| `write` | borrow mutably; the value is not consumed |
| `move` | take by value; a non-`Copyable` argument is consumed, while a copyable argument can be copied |

Rules:

- Exactly **one** access modifier is allowed. `read write x` is `E0002`.
- A parameter without a modifier is `read`; writing `read` is explicit
  documentation, and writing `move` requests ownership for a non-copyable argument.
- A `let read` or `for read` binding also cannot be lent as a `write` argument or receiver
  (`E1001`).
- A `read` binding — a parameter (explicit or by default), a `let read`, a `for`
  variable, the bindings of `if let`/`while let`/`match` — **cannot be reassigned**:
  `x = x + 1` on a `read` parameter is `E0305`, indicating that the read binding cannot be assigned.
  Copy it into a `let` first.
- `read self` / `write self` / `move self` are the receiver forms.
- A return may be qualified: `function f(): read T` marks the result a view
  (Phase 41 rev 8).
- Access intents also appear in a function **type**: `function(write T) -> R`.
- A `write` argument may be **marked at the call site**: `bump(write n)` (S16). The mark is
  a spelling that is checked, not a permission - the parameter's declaration decides what
  the call does. A mark on a parameter that does not write is `E1004`; an unmarked `write`
  argument compiles and is the lint `W1101`. An argument that only a borrowed `read`
  parameter receives takes no mark, and a receiver is never marked (`xs.push(3)`).

### Storage

| Intent | Meaning |
|---|---|
| *(omitted)* | inferred using lifetime, escape and ownership proofs; a handle and its backing storage may have different locations |
| `managed` | request managed storage explicitly |
| `static let` | program-duration storage; separate declaration syntax, not an access mode |

Canonical order is **storage before access**: `managed read x`. The reverse order
is accepted and normalized with a `N2002` note.

---

## 3.16 Type aliases

`type Name = Type;` gives a type another name. The alias is replaced by its target
wherever it is written, so it is not a new type (`distinct` is the new-type form).

```tn
type Op = function(i32, i32) -> i32;
type Ints = [i32];

function apply(f: Op, a: i32, b: i32): i32 { return f(a, b); }
```

In v1 an alias has no parameters, is local to its module (it cannot be exported) and
may not be defined in terms of itself (`E0202`). A second type of the same name is
`E0203`. ([tests/surface/type_alias.tn](../tests/surface/type_alias.tn).)

---

## 3.17 Quick diagnostic map

| Situation | Code |
|---|---|
| missing `implements` after a type in item position | `E0002` |
| `export internal` / `internal export` / `internal import` | `E4431` |
| non-exported item imported from another module | `E4305` |
| `internal` item used from another package | `E4416` |
| public API exposes an `internal` declaration | `E4417` |
| two access modifiers | `E0002` |
| `managed` after the access modifier | `N2002` (note) |
| two base classes | `E2601` |
| derived method shadows a base `virtual` without `override` | `E2609` |
| override signature mismatch | `E2608` |
| assignment to a `read` binding or a `const` | `E0305` |
| `write` mark on an argument whose parameter takes `read`/`move` | `E1004` |
| a `write` argument without the call-site mark (warning) | `W1101` |
| unknown `@repr`, `@repr(public)` on a class | `E3202` |
| `@align` on an unsupported item | `E3206` |
| invalid alignment value | `E3201`, `E3205` |
| `@fast_math` misplaced | `E3303` |
| `@extraction_target`/`@must_handle` misplaced | `E4606` |
| removed attribute | `E3605` |
| unknown attribute under `--deny-unknown-attrs` | `E3204` |
| invalid experimental optimization name, argument, placement or repeated option | `E3211` |
| empty attribute group or member without `@` | `E3212` |
| `extend` instead of `extension` | `E3514` |
| bare fieldless variant used as a value | `E0201` |
| bound not satisfied | `E2406` |
