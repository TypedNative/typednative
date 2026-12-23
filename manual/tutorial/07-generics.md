# 07 — Generics and compile time

**Goal:** write code once for many types, constrain it, and use the compile-time
surface: const generics, type packs, `when`, `meta` functions and reflection over a
type's fields.

## The program

[`examples/generics.tn`](examples/generics.tn):

```tn
// Lesson 7 — generics and compile-time programming.
interface Additive { @effect_ceiling("may_suspend,opaque_io", "may_suspend,opaque_io")
    function plus(read self, read other: Self): Self;
}

struct Vec2 { x: i32, y: i32 }
Vec2 implements Additive {
    function plus(read self, read other: Vec2): Vec2 {
        return Vec2(self.x + other.x, self.y + other.y);
    }
}

function twice<T: Additive>(read value: T): T {
    return value.plus(value);
}

struct Buffer<const N: usize> { data: [i32; N] }

function width<const N: usize>(): usize {
    when (N <= 4) { return 32; } else { return 64; }
}

struct Query<...Ts> {}
function arity<...Ts>(read q: Query<Ts>): usize {
    let n: usize = 0;
    for type T of Ts { n = n + 1; }
    return n;
}

// An item set: the declarations that carry the `@part` attribute.
build input parts = items_with_attribute(@part);

@part
function answer(): i32 { return 42; }

@part
struct Choice { pick: i32 }

function show_parts(): void {
    for item c of parts {
        when (c.IsFunction) {
            print(c.name);
            print("=");
            println(c());
        } else {
            print(c.name);
            print(":");
            println(c.Type.Size);
        }
    }
}

meta function double(x: i64): i64 { return x * 2; }
const ANSWER: i64 = double(21);

function dump<T>(read value: T): void {
    for field f of T.Fields {
        print(f.name);
        print("=");
        println(value.(f));
    }
}

function main(): void {
    let v = twice(Vec2(1, 2));              // T = Vec2, bound Additive
    println(v.x);                           // 2

    let b = Buffer<3>([1, 2, 3]);           // a const generic parameter
    println(b.data.len());                  // 3

    println(width<3>());                    // 32
    println(width<8>());                    // 64

    println(arity(Query<i32, f64, bool>())); // 3: one per pack element

    println(ANSWER);                        // 42: folded by the meta function

    dump(Vec2(3, 4));                       // x=3, then y=4
    println(Vec2.Size);                     // 8
    println(Vec2.field_count());            // 2

    show_parts();                           // answer=42, then Choice:4
}
```

Output:

```text
2
3
32
64
3
42
x=3
y=4
8
2
answer=42
Choice:4
```

## How it works

### Type parameters and bounds

```tn
function twice<T: Additive>(read value: T): T { … }
```

`T` is a type parameter. `: Additive` is a bound: every instantiation must implement
the interface. Inside the body, only the bound's methods are available on a `T`
(`value.plus(value)`). A `where` clause is the longer form:

```tn
function twice<T>(read value: T): T where (T: Additive) { … }
```

The compiler monomorphizes: one body per concrete instantiation, so a generic call
is as direct as a hand-written one.

### Const generics

```tn
struct Buffer<const N: usize> { data: [i32; N] }
```

`N` is a compile-time `usize`, usable as an array length or in `when`. It can be
explicit (`Buffer<3>(...)`) or inferred from an array argument in many cases.

### Type packs

```tn
struct Query<...Ts> {}
function arity<...Ts>(read q: Query<Ts>): usize {
    let n = 0;
    for type T of Ts { n = n + 1; }
    return n;
}
```

`...Ts` is a type pack. `for type T of Ts` expands the body once per element; the
function above is the runtime-free way to count them. A structural loop can also
produce items, not just count them (the reference's `for type` and item-set chapters).

### `when` — compile-time selection

```tn
when (N <= 4) { return 32; } else { return 64; }
```

`when` folds its condition at compile time; the unselected arm is not lowered. This
is how a generic adapts to a size, a target fact (`when (target.os == "windows")`),
or a type property.

### `meta` and `const`

```tn
meta function double(x: i64): i64 { return x * 2; }
const ANSWER: i64 = double(21);
```

A `meta` function runs at compile time. It can only use compile-time operations; the
result can initialize a `const`. This is the boundary between the language and the
compiler's constant evaluator.

### Reflection: `TypeMeta` and `for field`

- `Vec2.Size` is the layout size; `Vec2.field_count()` is the field count. The full
  query surface (`Align`, `Copyable`, `NeedsDrop`, `Fields`, `Elements`, …) is in the
  reference.
- `for field f of T.Fields` iterates a type's fields. The handle exposes `f.name`,
  `f.index`, `f.Type`, and `f.has_attr("…")`; `value.(f)` projects the field at
  runtime-free cost. `dump<T>` prints any struct's `name=value` pairs.

### Item sets and `for item`

```tn
build input parts = items_with_attribute(@part);
@part function answer(): i32 { return 42; }
@part struct Choice { pick: i32 }

for item c of parts {
    when (c.IsFunction) { println(c()); }
    else { println(c.Type.Size); }
}
```

`build input` collects every declaration carrying `@part` into an **item set** — a
compile-time list, not a runtime value. `for item c of parts` visits the members;
the handle exposes `c.name`, `c.IsFunction`, `c.IsType` and `c.Type` (the member's
type, usable in type position). `when (c.IsFunction)` selects an arm per member, so
the function member is called and the type member is queried. Item sets are local to
their module and are not importable.

## Try it

1. Add a `Sub` bound and a `subtract` method, then call a generic `difference`.
2. Make `width` return `128` for `N > 16`.
3. Add a `Pair<A, B>` struct and a `swap` function; a type pack is not needed.
4. Use `f.index` in `dump` to print the index as well.
5. Try `twice(3)` without an `Additive` implementation on `i32`; read the bound error.

## What to remember

- A bound is a contract: only the interface's methods are available inside.
- Const generics are values, not types; `when` folds them.
- A pack expands with `for type`; a field list expands with `for field`.
- `meta` runs at compile time; `const` stores the result.
- Generic code is monomorphized, not boxed.

[Learning path](README.md) · [Previous lesson](06-ownership.md)

**Practice** · [Change an array length at compile time](../tutorials/generics.md)

**Next:** [08 — Modules and packages](08-modules.md).
**Reference:** [06 — Generics and compile time](../06-generics-meta.md).
