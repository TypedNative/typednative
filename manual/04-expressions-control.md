# Expressions and control flow

[Manual](index.md) · [Previous: Declarations](03-declarations.md) · [Next: Ownership and memory](05-ownership-memory.md)

Use expressions to compute values and statements to control execution. This
chapter covers runtime branches and loops, pattern matching, optional/result
extraction, closures, and the boundary between runtime and structural control.
For operator grouping, see [Syntax](01-syntax.md#16-operators-and-precedence).

Choose `if` for a runtime condition, `match` for cases, `??` for an optional
fallback, and `try ... else` for extraction with an explicit failure path. Choose
`when` only when a compiler-known predicate selects code at compile time.

**Source authorities:** [Expression typing](../docs/plans/phase-03-type-system.md) · [Patterns and enums](../docs/plans/phase-46-patterns-enums.md) · [Compile-time selection](../docs/plans/phase-42-structural-metaprogramming.md) · [Structural field and item loops](../docs/plans/phase-55-structural-reflection.md) · [Concurrency](../docs/plans/phase-47-async-parallel.md). The [phase index](../docs/plans/README.md)
records implementation status and precedence; frozen phase rules take priority
over this explanatory reference.

**Examples:** fenced snippets illustrate the surrounding rule and may omit
imports, declarations or an enclosing function. They are not all standalone
programs or execution claims. The complete [control example](examples/control.tn)
is validated separately from these fragments.

**On this page:** [4.1 Expressions vs statements](#41-expressions-versus-statements) ·
[4.2 if](#42-if) · [4.3 if let](#43-if-let-and-while-let) · [4.5 for](#45-for) ·
[4.6 match](#46-match) · [4.7 Patterns](#47-patterns) · [4.9 ??](#49---optional-coalescing) ·
[4.10 try … else](#410-try--else) · [4.11 is](#411-is--type-test-and-narrowing) ·
[4.13 Closures](#413-closures-and-function-values) · [4.17 Limits and troubleshooting](#417-defects-in-this-area)

The following program shows optional propagation, borrowed extraction,
matching and a closure with an expected function type:

```tn
function fetch(ok: bool): i32? {
    if (ok) { return 7; }
    return none;
}

function plus_one(ok: bool): i32? {
    let v = try fetch(ok) else return;        // propagate none
    return v + 1;
}

function main(): void {
    print(plus_one(true) ?? -1);              // 8
    print(plus_one(false) ?? -1);             // -1

    let o: i32? = 5;
    if (let v = o) { print(v); }              // unwrap by pattern
    match (o) {
        some(w) => { print(w); },             // every arm ends with a comma
        none => { print(" none"); },
    }

    let double: function(i32) -> i32 = (v) => v * 2;   // `v: i32` comes from the annotation
    print(double(21));                        // 42
}
```

---

## 4.1 Expressions versus statements

A value-producing form can initialize a binding, supply an argument or be
returned. A statement controls execution without supplying such a value. Check
the table before placing a loop or a structural selection inside an expression.

| Form | Expression? | Value | Status |
|---|---|---|---|
| `if (c) { a } else { b }` | yes | unified branch type | Live |
| `match (x) { … }` | yes | unified arm type | Live |
| block `{ … }` | yes, typed | its trailing expression | Live |
| closure `(x) => e` | yes | function value | Live |
| `??` | yes | unwrapped `T` or fallback | Live |
| `try e else …` | yes | payload `T` | Live |
| `e is T` | yes | `bool` — works for class, interface, enum, enum variant and optional; a struct is decided statically; narrowing an optional works | Live |
| `if let` / `while let` | **no** | — | Live |
| `while` / `for` | **no** | — | Live |
| `when` | **no** | — | Live |
| `parallel` / `concurrent` / `spawn` / `join` / `region` | **no** | — | Live (CPU executor / cooperative tasks) |
| assignment `a = b` | **no** | — | Live |

`match` and `if` are true expressions:
`let s = match (n) { 0 => { "zero" }, else => { "nonzero" }, };` works, and so does
`return match (x) { … };`.

---

## 4.2 `if`

```
if (cond) block [else (if (cond) block | block)]
```

| Rule | Detail |
|---|---|
| Parentheses | **Required.** `if x > 0 { }` is `E0014`. |
| Condition type | `bool` only; there is no truthiness |
| `else if` | nesting, not a distinct form |
| As expression | both branches must unify to one type |
| Branch blocks | may be `{ expr }` — a block whose last statement is an expression supplies the branch value |

For example: `let x = if (c > 2) { 10 } else { 20 };` with `c = 3` gives `10`.
For example: `if (n == 1) { … } else if (n == 2) { … } else { … }` selects `two` for
`n = 2`.

A block's trailing expression supplies its value, including when the block
stands alone (§4.12). Add an `else` producing a compatible value when an `if`
is used as an expression. A statement-level `if` can omit `else`.

---

## 4.3 `if let` and `while let`

One spelling, with the parentheses required:

```tn
if (let v = o) { … }          // canonical (Phase 46 rev 9): the payload is bound to `v`
if let v = o { … }            // E0014 - the legacy shim is gone
```

One extraction spelling per position: `if (let v = o)` / `while (let v = o)` bind the
payload in the conditional form, and `some(v)` / `none` test it in a `match`. The name
after `let` is yours. Naming it `some` (`if (let some = o)`) is **E4601**: `some` is the
payload constructor, so the line reads as a test it is not, and `some` would be a
binding named after its own constructor. A `match` arm binder must not be `some`
either.

| Rule | Detail |
|---|---|
| Direction | the pattern binds against the scrutinee; it is a **borrow**, the scrutinee is not consumed |
| `while let` | `while (let v = o) { … }` |
| `else` | `if let` may have an `else`; `while let` may not |
| Guards | **not** parsed in `if let` / `while let` (only `match` arms take a guard) |
| `move` patterns | `if let move p = e` is `E0011` unless `--partial-moves` |

```tn
let o: i32? = 5;
if (let v = o) { print(v); }   // prints 5
```

`some` and `none` are the compiler-known optional patterns of a `match`: `none`
matches the absent case, `some(p)` the present one. Because matching borrows, `o`
stays usable after the `if let`.

---

## 4.4 `while`, `break`, `continue`

```tn
while (cond) { … }
while (true) { … }   // the infinite loop; exit with `break;`
```

| Rule | Detail |
|---|---|
| Condition | `bool`, parenthesized |
| Infinite loop | `while (true)`; there is no dedicated `loop` form |
| `break` / `continue` | bare only — `break ';'` and `continue ';'`. **No labels, no value form.** |
| Nested loops | `break` targets the innermost loop |

For example: `while (i < 3) { i += 1; }` leaves `i == 3`; `while (true) { k += 1; if (k == 2) { break; } }`
leaves `k == 2`.

---

## 4.5 `for`

```
for [read|write|move] [pattern|name] (of|in) expr block
```

| Part | Detail |
|---|---|
| `of` / `in` | both accepted, same meaning |
| Binding | a name, or a tuple pattern in parentheses: `for (a, b) of pairs` |
| Access | `read` / `write`; omitted means by-value |
| `for move` | **`E0010`** — not supported in v1 |
| Iterable | `Range`, `RangeInclusive`, `Slice<T>`, owned array `[T]`, and any user type with `next(write self): T?` , a fixed array `[T; N]` — **not** a library `Array<T>` (`for v of xs` is `E2401`; write `xs.iter()` or `xs.slice()`) |
| Body | a block; the loop is a statement |

```tn
for i of 0..3 { print(i); }    // 012
for j of 0..=2 { print(j); }   // 012
let s = [10, 20, 30];          // an owned array `[i32]` (16 bytes), not `[i32; 3]`
for v of s { print(v); }       // 102030
```

Tuple destructuring in the head works over a slice or an owned array:

```tn
let pairs: [(i32, i32)] = [(1, 2), (3, 4)];
for (a, b) of pairs { print(a + b); }     // 37
```

`for write v of slice { … }` writes through the view. `for read v of slice { … }`
borrows each element.

A fixed array iterates like any other collection:

```tn
let a: [i32; 3] = [1, 2, 3];
for v of a { print(v); }                  // 123
for write e of a { e = e * 10; }          // a is now [10, 20, 30]
```

`for write` borrows each element of the array it iterates (a local, a field or
an element), so assignment in the body updates that element in place.
`for v of a[..]` still works and iterates the slice view. An unannotated
`let s = [1, 2, 3];` is an owned array `[T]` and iterates the same way.

### C-style `for`

`for (let i = 0; i < n; i += 1)` is **`E0013`**: "C-style `for` is not supported;
use `while`/`for...of`".

### `for type` — compile-time iteration

```
for type T of [A, B, C] { … }
for type T of Pack { … }
for type T of S.Fields { … }        // also .Interfaces, .GenericArguments, .Elements
```

The body is instantiated once per type. `comptime for` is the old spelling and is
**`E3511`**, which names `for type`. Details in
[`06-generics-meta.md`](06-generics-meta.md).

<a id="for-field----field-iteration"></a>

### `for field` - field iteration

```
for field f of T.Fields { . }
```

The loop is a **structural loop**: the body is checked and instantiated once for every field
of `T`, in declaration order (for a `class`, the base classes' fields come first, outermost
base first), and it does not exist at run time. `T` is a struct, a class or an instantiation
of a generic one (a bare type parameter is a valid domain too - see below); an enum or a
tuple is **`E3501`**.

`f` is a **handle**, not a value: the only things it offers are

| Member | Is | Value |
|---|---|---|
| `f.name` | `string` | the declared name of the field |
| `f.index` | `usize` | its position in the loop's order, from 0 |
| `f.Type` | a type | the field's type, usable anywhere a type is |
| `f.has_attr("name")` | `bool` | whether the declaration carries that attribute |

and the projection `e.(f)`, which denotes exactly the place `e.`*name* denotes:

```
struct Row { id: i32, @skip cache: i32, name: string }

function main(): void {
    let r = Row(1, 2, "hi");
    for field f of Row.Fields {
        if (!f.has_attr("skip")) {
            print(f.name); print("="); println(r.(f));
        }
    }
}
```

Because the projection *is* the named access, every rule of it applies unchanged: by-value
use copies or moves, a partial move of a non-`Copy` field is refused (**`E0012`**), a store
through a `read` parameter is **`E1001`**, and definite initialization and drop work as they
do for `r.id`. A handle used as a value (`let g = f;`) is **`E5501`**; a base whose type is
not the loop's domain is **`E5503`**; an unknown member is **`E5504`**; a domain with more
than 256 fields is **`E3505`**. `break` and `continue` are **`E3504`**, as in `for type` (the
loop is unrolled, so a jump would have to skip the remaining fields) - use `if` or `when` to
skip one.

The whole surface is exercised by [`examples/structural.tn`](examples/structural.tn).

A **type parameter** is a valid domain. The body is checked and instantiated once per
instantiation of the function, so everything a concrete domain allows works there - the
members, the projection and `f.Type`:

```
function names<T>(read v: T): void {
    for field f of T.Fields { print(f.name); print(" "); }
    println("");
}

function show<T>(read v: T): void {
    for field f of T.Fields {
        if (!f.has_attr("skip")) { print(f.name); print("="); println(v.(f)); }
    }
}
```

A generic that is never instantiated has no iteration to check, so a mistake in its loop body
is not reported.

`field` is only a loop word in this position: `for field of xs` and `for field in 0..n` stay
ordinary loops over a variable named `field`.

<a id="for-item----item-set-iteration"></a>

### `for item` - item-set iteration

```
for item c of name { . }
```

An **item set** is a `build input` declaration ([`06`](06-generics-meta.md#69-build-input-and-build-generator)):

```
build input parts = items_with_attribute(@part);

@part
function answer(): i32 { return 42; }

@part
struct Choice { pick: i32 }
```

The loop is structural: the body is checked and instantiated once for each member, in the set's
order (`06`), and it does not exist at run time. An empty set is zero iterations, and the domain
must name an item set - anything else is **`E3501`**.

`c` is a **handle**, not a value (`let x = c;` is **`E5501`** unless the member is a function):

| Member | Is | Value |
|---|---|---|
| `c.name` | `string` | the declared name of the member |
| `c.IsFunction` | `bool` | whether the member is a function |
| `c.IsType` | `bool` | whether it is a struct, class, enum or `distinct` type |
| `c.Type` | a type | the member's type, usable anywhere a type is |

When the member is a function, `c` denotes it and may be called - a generic member infers its
arguments. A call of a member that is not a function, and `c.Type` of a member that is not a type,
are **`E5505`**, naming the member; an unknown member is **`E5504`**.

A member's kind is a compile-time fact, so `when` selects per member and the arm it does not select
is not checked for that member:

```
for item c of parts {
    when (c.IsFunction) {
        print(c.name); print("="); println(c());
    } else {
        print(c.name); print(":"); println(c.Type.Size);
    }
}
```

A function member used as a *value* (`let f = c;`) follows the function-item rule: **`E4924`**
unless the function is `extern(C)`/`extern(native)`; calling it is unaffected. `break` and
`continue` are **`E3504`**, and more than 256 members is **`E3505`**, exactly as for `for field`.

`item` is only a loop word in this position: `for item of xs` is an ordinary loop over a variable
named `item`.

---

## 4.6 `match`

```
match (scrutinee) {
    pattern [if guard] => block,
    …
    else => block,
}
```

| Rule | Detail |
|---|---|
| Parentheses | required around the scrutinee |
| Arrow | `=>` |
| Body | a block, or a plain expression: `0 => "zero",` |
| Arm separator | `,` ends every arm whose body is an **expression**; after a **block** body it is optional. Without it on an expression arm: `E0002 expected ',' after the match arm` |
| Guards | `pattern if expr =>`, on the whole pattern (so it applies to an or-pattern) |
| `else` | fallback arm; must be last; cannot carry a guard (`E4612`) |
| Exhaustiveness | every variant covered, or an `else` arm; otherwise `E0311` |
| Scrutinee | read temporary — matching **borrows**; write `move` in the pattern to consume |
| As expression | yes |

```tn
enum Slot { Filled(i32), Empty, }

function label(read s: Slot): string {
    return match (s) {
        .Filled(0) => { "zero" },
        .Filled(n) if n > 10 => { "big" },
        .Filled(n) => { "small" },
        .Empty => { "empty" },
    };
}
```

Output `zero|big|small|empty`.

Range and or-pattern examples:

```tn
return match (n) {
    0 | 1 if n == 0 => { "zero" },
    0 | 1 => { "low" },
    2..=4 => { "mid" },
    else => { "other" },
};
```

Non-exhaustive: `match (e) { .A => { 1 } }` over `enum E { A, B }` is
`E0311 non-exhaustive \`match\`: variant \`B\` is not covered`.

### `@must_handle`

A variant marked `@must_handle` requires an explicit arm even when an `else`
exists. `@extraction_target` marks the variant that conditional extraction
(`try … else`) targets.

---

## 4.7 Patterns

The complete grammar (`crates/parser/src/pat_ty.rs`).

| Pattern | Spelling | Matches | Notes |
|---|---|---|---|
| Wildcard | `_` | anything | never binds |
| Binding | `name` | anything | binds by value/borrow per context |
| Access binding | `read name`, `write name`, `move name` | anything | access qualifier on the binding |
| Literal integer | `0`, `0xFF` | that value | |
| Literal bool | `true`, `false` | that value | |
| Literal char | `'a'` | that value | |
| Literal string | `"x"` | — | **`E4613`** — not a pattern |
| Range | `0..5`, `0..=5`, `-5..0` | integers in range | both bounds integer literals; open forms are `E0002` |
| Variant | `.Name`, `.Name(p, …)` | that variant | canonical form |
| Variant without the dot | `Name(p, …)` | — | **`E4601`** — write `.Name(p, …)` |
| Bare variant name | `Name` | — | parsed as a **binding**; if it names a scrutinee variant, `E4601` |
| Struct | `Name { field: pat, … }` | fields | `Name { field }` shorthand binds the field |
| Tuple | `(p, q)`, `(p,)` | tuple | |
| `Ok` / `Err` | `Ok(p)`, `Err(p)` | `Result` case | |
| Optional | `some(p)`, `none` | present / absent | `p` matches or binds the payload; conditional extraction uses `if (let name = value)` |
| Or | `p \| q` | either | binds the same names on every alternative |

Ambiguity rule: `enum Slot { Filled(i32), Empty }` — an arm `Empty => …` is a
**binding**, not the variant, and is `E4601`. Write `.Empty`. The same applies to
`if (let Empty = s)`. `Filled(v)` without the dot is `E4601` too; `Filled` alone
is a binding.

A negative integer is a pattern **only** as a range bound: `-5..0` parses; `-5`
alone is `E0002`.

There is no constant/value pattern form (`mod.CONST`, `Enum.Variant` in pattern
position): a qualified path is not parsed, and a bare identifier is always a
binding. This is a recorded grammar limit, not an oversight.

---

## 4.8 `when`

Compile-time selection over a structural predicate — the replacement for
`comptime if`:

```tn
function label<const N: usize>(): i32 {
    when (N == 3) { return 30; }
    else when (N == 4) { return 40; }
    else { return 0; }
}
```

For example: `label<3>()` → `30`, `label<4>()` → `40`, `label<9>()` → `0`.

At **item position** the same shell selects *declarations*: the selected arm's items are
contributed to the module and are then ordinary declarations - resolved, checked, exported and
imported like written ones.

```tn
when (usize.Size == 8) {
    function word_bits(): i32 { return 64; }
} else {
    function word_bits(): i32 { return 32; }
}
```

The predicate is decided from the declarations written **outside** the item-level blocks
(`E4210` otherwise), an arm that is not selected is only parsed, and a block may not contain
another block, an `import`, a `build input` or a `meta function` (`E5507`).

The other item-level form repeats declarations once per type of a bracketed list:

```tn
interface Labeled { @effect_ceiling("may_suspend,opaque_io", "may_suspend,opaque_io")
    function label(read self): i32;
}

struct Meter { n: i32 }
struct Gram { n: i32 }

for type T of [Meter, Gram] {
    T implements Labeled {
        function label(read self): i32 { return self.n; }
    }
}
```

The loop's name is replaced by the element wherever it names a type - an annotation, a field, a
parameter, a return type, a constructor call (`T(0)`) or a struct literal (`T { .. }`) - and a
declaration inside the block that binds the same name (a generic parameter, a nested `for type`)
shadows it. Two elements that contribute one name are a duplicate definition (`E0203`), so the
elements must be told apart by *something* the loop name reaches. The domain must be a bracketed
list: a type-derived domain (`.Fields`, `.Interfaces`, `.GenericArguments`, `.Elements`) is not
available at item position yet, and keeps `E4314`.

| Rule | Detail |
|---|---|
| Predicate | the restricted structural predicate grammar (§3.11 of [`03`](03-declarations.md)) |
| Chains | `else when (…)` |
| Final `else` | **required** — `E4202` |
| Position | a statement, or an **item-level block** that selects declarations (below); it is not an expression |
| Selection | the first arm whose predicate holds is the only one instantiated |

---

<a id="49---optional-coalescing"></a>

## 4.9 `??` — optional coalescing

```
lhs ?? rhs
```

| Property | Value |
|---|---|
| Precedence | weaker than `\|\|`, stronger than ranges; see the operator table in §1.6 |
| Associativity | **right**: `a ?? b ?? c` is `a ?? (b ?? c)` |
| Left operand | `T?` |
| Result | `T` when `rhs: T`, `T?` when `rhs: T?` |
| Evaluation | `rhs` is evaluated **only** when `lhs` is `none` |
| Widening | neither operand widens (`P03` §5.9) |
| Semantics | a **by-value `match`** over the left operand |

Because `??` is a by-value `match`, the left operand is **consumed**:

- a local of non-`Copy` type is moved;
- a non-`Copy` field projection is a partial move (`E0012` with `--partial-moves`
  off, `MoveField` on);
- a nested or non-local projection is `E2509`;
- a `Copy` payload is copied and stays usable.

For example: `let o: i32? = none; let p: i32? = 2; print(o ?? p ?? 9);` → `2`.

Grouping examples: `a ?? b + 1` groups as `a ?? (b + 1)`; `true || false && false`
is `true`.

---

<a id="410-try--else"></a>

## 4.10 `try … else`

Explicit residual propagation. There is no postfix `?` operator.

```tn
let v = try expr else return;          // propagate the residual unchanged
let v = try expr else { fallback };    // fallback value
let v = try expr else (let e) { … };   // bind the Err payload (Result only)
```

| Residual form | Meaning | Requires |
|---|---|---|
| `else return;` | return the residual (`none` / `Err(e)`) from the enclosing function | the function returns an optional or `Result` |
| `else (let name) block` | bind the `Err` payload and run the block | `Result<T, E>` only |
| `else expr` / `else block` | produce a fallback `T` | the expression's type must be `T` |

```tn
function run_it(ok: bool): i32? {
    let v = try fetch_opt(ok) else return;
    return v + 1;
}
```

`run_it(true)` → `8`; `run_it(false)` → `none`.

`else return;` in a function that does **not** return an optional is
`E0301`: "`else return` propagates `none`, but the enclosing function does not
return an optional". A `try` with no `else` is `E0315`.

For example: `let a = try fetch_opt(false) else { 100 };` → `100`;
`let r = try fetch_res(false) else (let e) { e * 2 };` → `18`.

---

<a id="411-is--type-test-and-narrowing"></a>

## 4.11 `is` — type test and narrowing

```
expr is Type
expr is Enum.Variant
```

| Scrutinee | Allowed | Result |
|---|---|---|
| `class`, `interface` | yes | dynamic type test (vtable / itable identity) |
| enum | yes | `e is E` is `true`; `e is E.A` is the **tag test** (Phase 3 rev 23, `A03-20`) |
| optional `T?` | yes | `o is T` is the present/absent test |
| struct | yes | static: own type `true`, anything else `false` |
| `unknown` | yes on LLVM | compares the runtime box descriptor against the tested type; see [the box](02-types.md#214-unknown) |
| `T??`, `Result` | **`E0301`** | not testable |
| integers, floats, `bool`, `char`, `string`, tuples, arrays | **`E0301`** | "`is` requires an unknown, enum, optional, class, interface, or struct scrutinee" |

Use an enum type test for type membership and a variant test for its active tag:

```tn
enum Shape { Circle, Square, }

let s = Shape.Circle;
print(s is Shape);          // true
print(s is Shape.Circle);   // true
print(s is .Circle);        // true: the leading dot names a variant of the scrutinee's own enum
print(s is Shape.Square);   // false
let o: i32? = 1;
print(o is i32);            // true
let none_i: i32? = none;
print(none_i is i32);       // false
```

A struct scrutinee has a statically known concrete type:
`let p = P(1); print(p is P);` yields `true`. It is not dynamic structural matching.
Class tests follow the object's dynamic identity instead:

```tn
class Animal { name: string, }
class Dog extends Animal { breed: string, }
let a: Animal = Dog("d", "lab");
print(a is Dog);      // true
print(a is Animal);   // true
```

### Narrowing

`if (x is T)` refines an optional `x` to its payload `T` inside the true branch:

```tn
function narrow_it(read x: i32?): i32 {
    if (x is i32) { return x; }     // x is the payload here
    return -1;
}
```

Works for scalar, `string`, struct and class payloads. `if let` and `match` remain
the other unwrap paths:

```tn
if (let v = o) { print(v); }
match (o) { some(w) => { … } none => { … } }
```

---

## 4.12 Blocks as expressions

A block has the type and value of its trailing expression. It can appear as an
initializer, argument, branch value or closure body. A block ending in a statement
or a `void` expression supplies no non-void value. `when` may contain ordinary
value-producing expressions, but the `when` form itself is a statement.

```tn
let y = { 5 };                                    // 5
let z: i32 = { let a = 2; let b = 3; a * b };     // 6
let s = { "text" };                               // text
let sq: function(i32) -> i32 = (v: i32) => { let t = v * v; t };   // sq(6) is 36
```

A closure parameter needs no type when the site knows the function type: an argument, an
annotated `let` or a `return`. With no expected type (`let h = (v) => v;`) it is
`E0301`.

Three closure shapes all work:

```tn
let show: function(i32) -> void = (v: i32) => { print(v); };       // block, no value
let inc: function(i32) -> i32 = (v: i32) => { return v + 1; };     // block with `return`
let dbl: function(i32) -> i32 = (v: i32) => v * 2;                 // expression body
```

([tests/hir/block_expression_value.tn](../tests/hir/block_expression_value.tn).)

---

## 4.13 Closures and function values

```tn
let f: function(i32) -> i32 = (v: i32) => v * 2;
let g: function() -> void = () => print(9);
let h: function(i32) -> i32 = (v: i32) => { let y = v + 1; y }; // block value
```

| Rule | Detail |
|---|---|
| Parameter types | written in the closure (`(v: i32)`) or inferred from an expected function type |
| Return type | declared on the binding's type, or on the closure (`(v: i32): i32 => …`) |
| Body | one expression, or a block |
| Capture | owned captures follow copy/move rules; a closure value itself is not `Copyable` |
| Escape | an escaping closure is placed in managed storage (`Heap + Traced`) |
| Call | `f(x)` |
| Named function as a value | coerces to the internal form with an empty environment |

For example: `(v: i32) => v * 2` applied to `21` gives `42`; `() => print(9)` prints
`9`.

`extern(C) function(A) -> R` is a different type — a plain 8-byte code pointer,
`Copyable`, with no environment. See [`02-types.md`](02-types.md) §2.8.

---

## 4.14 `parallel`, `spawn`, `join`, `concurrent`, `await`, `region`

`parallel`, `concurrent`, `spawn`, `join` and `region` are statements. `await` is an expression; `async` modifies a function declaration. Full semantics and safety rules are in
[docs/plans/phase-47-async-parallel.md](../docs/plans/phase-47-async-parallel.md); this is the surface.

```tn
parallel { … }                                   // structured CPU region, implicit join
parallel (workers: 4, require: true) { … }       // options: workers, require, grainsize, on
parallel for i in lo..hi { … }                   // data-parallel loop
spawn { … };   spawn f(args);                    // work item, resolved by the nearest scope
join;                                            // lexical phase boundary
concurrent { spawn …; }                          // structured async lifetime, joins at `}`
async function f(): T { … await g() … }
region { … }                                     // region allocation scope
```

| Rule | Detail |
|---|---|
| Default CPU schedule | one worker; dependencies and lexical joins still apply |
| Async schedule | cold tasks, enqueued children and cooperative suspension on one thread |
| CPU threads | opt-in through `TN_PARALLEL_WORKERS`; this does not move async tasks between threads |
| `spawn` outside a scope | `E4704` |
| `concurrent` inside `parallel` | `E4705` |
| `await` inside `parallel` | `E4706` |
| conflicting cross-iteration write | `E4701` |
| unknown / duplicate option | `E4713` |
| Required capacity unavailable | reported according to the executor rules; do not infer available capacity from the syntax alone |

An `async function f(): T` call creates an owned, move-only `core.task.Task<T>` without executing its body. `await` consumes and drives the task, yielding T once. In an async body, a pending child suspends the parent frame; an ordinary function drives synchronously. Await of an immediate value is identity. `core.task.yield_now()` creates a cold Task<void>; awaiting it gives ready siblings a turn.

Inside `concurrent`, a Task-producing call contributes that task and an ordinary expression/block is outlined as a child task. Children are enqueued; every normal or early scope exit joins them before dropping captures. Async execution remains on one thread and permits thread-bound captures. CPU spawn retains its thread-transfer rules.

Read/write argument loans survive task moves, wrappers and generic forwarding. `Task<write T>` preserves the existing external writable-place result; `Task<read T>` preserves borrowed ownership. The ordinary explicit place-return proof still applies. Results cannot borrow a destroyed frame. Dropping an unstarted task releases captures without running the body.

Suspension and application opaque I/O are inferred transitively per concrete generic instance, including helpers, closures, dynamic calls and cleanup. They are forbidden in CPU work (E4720). Dynamic slots require `@effect_ceiling` (E4721); malformed/exceeded ceilings are E4722. Allocator protocol calls have an empty ceiling; file/socket/stdio I/O retains its declared effects. This executor supplies cooperative yield, not an async socket/DNS reactor.

### `let local` and `let reduce`

```tn
parallel for i in lo..hi {
    let local scratch: Slice<i32> = […];       // per-slot private instance
    let reduce total: i32 = 0 with saturating_add;
    total += items[i];
}
```

| Form | Meaning |
|---|---|
| `let local x: T = e;` | a private instance per worker slot |
| `let reduce x: T = e with op;` | an accumulator combined with an associative operator |
| `op` | `saturating_add`, `wrapping_*`, `min`, `max`, a bitwise operator, or a user combine |

A trapping `+` is rejected as a reducer. For example: [tests/parallel/parallel_reduce.tn](../tests/parallel/parallel_reduce.tn)
runs with the sequential schedule and prints the deterministic reductions.

---

## 4.15 Removed and deferred syntax

| Spelling | Result | Replacement |
|---|---|---|
| `for move x of e` | `E0010` | `for read` / `for write` |
| `if let move p = e` | `E0011` | plain `if let`; `--partial-moves` for consuming patterns |
| C-style `for (init; cond; step)` | `E0013` | `while` / `for … of` |
| `comptime for` | `E3511` | `for type` |
| `extend T { … }` | `E3514` | `extension T { … }` |
| `f::<T>(…)` | `E3510` | `f<T>(…)` |
| `x as T` | `E0002` | the cast family: `try_cast<T>`, `wrapping_cast<T>`, `saturating_cast<T>`, `round_cast<F>` ([`02`](02-types.md) §2.2) |
| `break value;` | `E0002` | `break;` only |
| `a .. b .. c` | `E0006` | ranges are non-associative |
| `expr?` (postfix) | `E0002` | `try … else` |

---

## 4.16 Diagnostic map

| Situation | Code |
|---|---|
| `if` / `while` / `match` condition without parentheses | `E0014` |
| C-style `for` | `E0013` |
| `for move` | `E0010` |
| consuming pattern without `--partial-moves` | `E0011` |
| non-exhaustive `match` | `E0311` |
| ambiguous bare variant in a pattern | `E4601` |
| string literal as a pattern | `E4613` |
| guard on an `else` arm | `E4612` |
| `when` without a final `else` | `E4202` |
| `try` without `else` | `E0315` |
| `else return` in a non-optional function | `E0301` |
| `is` on an untestable type | `E0301` |
| range chain `a..b..c` | `E0006` |
| non-stringable value in `print` or a template | `E0313` |
| `comptime for` | `E3511` |
| `extend` | `E3514` |
| `::<>` | `E3510` |
| conflicting `parallel for` write | `E4701` |
| `spawn` capture not `ThreadTransferable` | `E4702` |
| by-reference capture not `ThreadShareable` | `E4703` |
| unscoped `spawn` | `E4704` |
| `concurrent` inside `parallel` | `E4705` |
| `await` inside `parallel` | `E4706` |
| bad `join` placement | `E4708` |
| bad reducer | `E4709` |
| invalid executor option | `E4713` |
| native tool rejected generated IR | `E0702` |

---

## 4.17 Defects in this area

Use the current rules in this chapter when choosing a form; historical compiler
failures are not language restrictions. In particular, standalone blocks produce
their trailing value, optional narrowing reads the payload, and `for write` over
a fixed array updates its elements.

Useful boundaries to check when an expression fails:

- A missing expected type can leave a closure parameter uninferred. Annotate the
  function binding or the parameter (§4.13).
- A borrowed match payload does not become an owner by assigning it to a local.
  Use the supported consuming form when ownership must transfer (§4.7 and §5.5).
- Runtime `if` and structural `when` have different checking and selection rules.
  Use `when` for structural specialization (§4.8).
- A parser-accepted concurrency form does not promise a particular worker schedule
  or permit suspension inside a CPU `parallel` region (§4.14).

Examples of these behaviors are retained in
[block values](../tests/hir/block_expression_value.tn),
[optional narrowing](../tests/hir/is_narrows_optional_payload.tn), and
[fixed-array iteration](../tests/arrays/for_fixed_array.tn).

Current implementation limits are collected in [Status](10-status.md).
