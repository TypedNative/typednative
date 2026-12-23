# 05 — Declarations and objects

**Goal:** declare your own types and choose between the three shapes the language
offers: a value `struct`, a reference `class`, and an `interface` contract. Then add
methods from outside with `extension`, and distinguish a `distinct` type from an
alias.

## The program

[`examples/objects.tn`](examples/objects.tn):

```tn
// Lesson 5 — declarations and object-oriented types.
struct Vec2 { x: i32, y: i32 }

extension Vec2 {
    function plus(read self, read other: Vec2): Vec2 {
        return Vec2(self.x + other.x, self.y + other.y);
    }
    function length_squared(read self): i32 {
        return self.x * self.x + self.y * self.y;
    }
}

interface Shape { @effect_ceiling("may_suspend,opaque_io", "may_suspend,opaque_io")
    function name(read self): string; @effect_ceiling("may_suspend,opaque_io", "may_suspend,opaque_io")
    function area(read self): i32; @effect_ceiling("may_suspend,opaque_io", "may_suspend,opaque_io")
    // A default method, shared by every implementer.
    function describe(read self): void {
        println(`${self.name()}: ${self.area()}`);
    }
}

class Circle implements Shape {
    radius: i32,
    function name(read self): string { return "circle"; }
    function area(read self): i32 { return 3 * self.radius * self.radius; }
}

class Rect implements Shape {
    w: i32,
    h: i32,
    function name(read self): string { return "rect"; }
    function area(read self): i32 { return self.w * self.h; }
}

enum Direction { North, South, }

distinct UserId = i32;
type Count = i32;                        // a module-local alias, not a new type

function main(): void {
    let a = Vec2(1, 2);
    let b = Vec2(10, 20);
    let c = a.plus(b);                   // extension method
    println(c.x);                        // 11
    println(c.length_squared());         // 605

    let s: Shape = Circle(2);            // a class-backed interface value
    s.describe();                        // circle: 12
    let r: Shape = Rect(3, 4);
    r.describe();                        // rect: 12

    println(Direction.North is Direction.North); // true

    let id = UserId.distinct(7);         // a distinct value has its own type
    println(id.underlying());            // 7
    let count: Count = 3;                // the alias is i32
    println(count + 2);                  // 5
}
```

Output:

```text
11
605
circle: 12
rect: 12
true
7
5
```

## How it works

### `struct` is a value

`Vec2(1, 2)` is a value: assigning it copies it, and each copy is independent. A
struct can have fields and methods in its body; here the methods come from an
`extension` instead.

```tn
struct Point { x: i32, y: i32, }       // trailing comma is allowed
let p = Point { y: 2, x: 1 };          // named literal, any order
let q = Point(3, 4);                   // positional literal
```

### `class` is a reference

A class instance lives on the managed heap; the value you hold is a handle. Two
copies of a handle name the same object, and methods dispatch dynamically.

```tn
class Dog extends Animal { … }         // inheritance: `extends`
let a: Animal = Dog("rex", "lab");     // a base handle to a derived object
a.speak();                             // virtual dispatch
```

`virtual` marks a method that a subclass may override; `override` marks the
replacement. A `class` field list and a method list share one body.

### `interface` and `implements`

An interface declares a contract; a method with a body is a **default method** that
implementers inherit. `class Circle implements Shape` promises `name` and `area`;
`describe` is provided by the interface. An interface value can hold a class-backed
object and dispatches dynamically. A `struct` can implement an interface too.

An interface or `implements` method **without a receiver** is an associated function:
`Type.make(args)` (for example `Point.zero()` in the declarations chapter).

### `extension`

An extension adds methods to an existing type without touching its declaration:

```tn
extension Vec2 {
    function plus(read self, read other: Vec2): Vec2 { … }
}
a.plus(b)                              // method call
plus(a, b)                             // the same call, UFCS form
```

An extension declared by the **same module** as the receiver type is active
wherever the type is. An extension for a type from another module must be imported
by name (lesson 8).

### `enum`, `distinct` and `type`

- `enum Direction { North, South }` is a closed set of variants; lesson 4 shows
  payloads.
- `distinct UserId = i32;` is a **new nominal type** with the representation of
  `i32`. `UserId.distinct(7)` constructs it, `underlying()` reads the base value, and
  there is no implicit conversion in either direction. It is how you stop mixing up
  two integers.
- `type Count = i32;` is only another spelling of `i32`; it is module-local and adds
  no type safety.

## Try it

1. Add a `Square` class that implements `Shape` with one side.
2. Give `Shape` a second default method `describe_twice` that calls `describe`.
3. Add `extension Vec2 { function scaled(read self, k: i32): Vec2 { … } }`.
4. Replace `distinct UserId = i32` with an alias and observe that `id + 1` compiles
   (the distinct version rejects it).
5. Move `plus` into the `struct Vec2` body and verify the call still works.

## What to remember

- `struct` copies; `class` handles share one object; `interface` is the contract.
- Default interface methods are inherited; implementers fill the required ones.
- `extension` adds methods from outside; a type's own pack is active with the type.
- `distinct` is a new nominal type; `type` is only a spelling.
- `virtual`/`override` and `extends` are the class dispatch surface.

[Learning path](README.md) · [Previous lesson](04-patterns.md)

**Next:** [06 — Ownership and memory](06-ownership.md).
**Reference:** [03 — Declarations](../03-declarations.md).
