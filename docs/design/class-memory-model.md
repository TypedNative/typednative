# Class Memory Model Decision and Recommended Direction

## Status

**Recommended decision:** Freeze the full `class` semantics in the language design first, but defer the complete runtime implementation.

The language should define `class` as an **identity/reference-oriented type** from the start. It should **not** temporarily treat classes as inline value types and later change them into references.

At the implementation level, class runtime support may remain feature-gated or incomplete until the compiler reaches the appropriate storage, heap, GC, and dynamic-dispatch milestones.

---

# 1. The Decision

The recommended model is:

```text
struct
    -> value-oriented type
    -> copied/moved as a value
    -> no class inheritance
    -> may implement interfaces
    -> may receive extensions

class
    -> identity/reference-oriented type
    -> supports inheritance
    -> may implement interfaces
    -> may receive extensions
    -> assignment copies the reference/handle, not the full object
```

This means:

```ts
struct Vec3 {
    x: f32;
    y: f32;
    z: f32;
}

class User {
    name: string;
}
```

are intentionally different kinds of types.

---

# 2. Why "Value-First, Reference Later" Is Not Recommended

A temporary design where `class` behaves like an inline value type may appear easier to implement, but it creates a semantic migration problem.

Consider:

```ts
class User {
    name: string;
}

let a = User();
let b = a;
```

If `class` is a value type:

```text
a -> User { "Daniel" }

b -> User { "Daniel" }
     independent copy
```

Then:

```ts
b.name = "John";
print(a.name);
```

prints:

```text
Daniel
```

If `class` has reference/identity semantics:

```text
a --+
    |
    +--> User { "Daniel" }
    |
b --+
```

then both bindings refer to the same object identity.

Changing from the first model to the second later is not merely a backend optimization.

It changes observable language behavior:

- assignment semantics;
- aliasing;
- equality;
- object identity;
- parameter passing;
- inheritance;
- mutation;
- lifetime analysis;
- dispatch;
- ABI expectations.

For that reason:

> `class` should not mean one thing in the early language and another thing later.

---

# 3. Recommended Strategy: Freeze Semantics, Defer Runtime Work

The best approach is to separate:

```text
LANGUAGE SEMANTICS
from
IMPLEMENTATION MILESTONE
```

The specification can already say:

```text
class has identity/reference semantics
```

while the compiler temporarily supports only part of the feature.

For example:

```text
Early compiler
├── struct
├── interface
├── implements
├── extension
├── generics
├── static dispatch
└── value semantics

Later object-runtime milestone
├── class allocation
├── reference semantics
├── extends
├── virtual
├── override
├── class dynamic dispatch
├── interface dynamic dispatch
├── class upcasting
└── heap/storage integration
```

A `class` declaration may initially be:

```text
parsed
type-checked
represented in the frontend
but codegen/runtime support may remain gated
```

This keeps the language definition stable without forcing all heap/GC/vtable work into the current milestones.

---

# 4. `class` Must Not Mean `GC`

This is one of the most important design decisions.

The language should **not** define:

```text
class == garbage collected object
```

Instead:

```text
class
    -> type semantics / identity

Storage
    -> how the object is physically stored and kept alive
```

This preserves the language's existing separation between:

```text
Type
Access
Storage
ABI / Representation
```

For example, a class instance may conceptually have:

```text
Type:
    User

Access:
    read / write / move

Storage:
    Heap + Owned
```

or:

```text
Type:
    User

Access:
    read / write

Storage:
    Heap + Region
```

or:

```text
Type:
    User

Access:
    read / write

Storage:
    Heap + Traced
```

The fact that a value has object identity does not by itself determine whether its lifetime is:

- deterministically owned;
- region-bound;
- tracing-GC managed.

This distinction is highly compatible with the core philosophy:

> The programmer expresses semantic intent; the compiler chooses a safe storage strategy where possible.

---

# 5. Assignment Semantics

For a `struct`:

```ts
let a = Vec3(1, 2, 3);
let b = a;
```

`b` receives value semantics according to the type's copy/move rules.

Conceptually:

```text
a -> Vec3 { 1, 2, 3 }
b -> Vec3 { 1, 2, 3 }
```

For a `class`:

```ts
let a = User();
let b = a;
```

both bindings refer to the same identity:

```text
a --+
    +--> User object
b --+
```

This does **not** mean the runtime representation must always be a raw pointer.

The semantic rule is identity/reference behavior.

The ABI/backend may choose an appropriate representation such as:

```text
pointer
handle
tagged reference
managed handle
other backend-specific representation
```

---

# 6. Why This Matters for Inheritance

Consider:

```ts
class Animal {
    age: i32;
}

class Dog extends Animal {
    breed: string;
}
```

and:

```ts
function inspect(read animal: Animal) {
    ...
}

let dog = Dog();
inspect(dog);
```

If classes are ordinary inline values, converting `Dog` to `Animal` introduces the question of **object slicing**:

```text
Dog
┌──────────┐
│ age      │
│ breed    │
└──────────┘

        ↓

Animal
┌──────────┐
│ age      │
└──────────┘
```

With reference semantics:

```text
read Animal
     |
     v

┌───────────────────┐
│ actual type: Dog  │
│ age               │
│ breed             │
└───────────────────┘
```

the object remains a `Dog`; only the static view is `Animal`.

This model fits naturally with:

```ts
virtual function
override function
```

and dynamic dispatch.

---

# 7. Recommended Inheritance Rules

The recommended class model is:

```text
0 or 1 base class
0 or N implemented interfaces
```

Allowed:

```ts
class Dog extends Animal implements Printable, Serializable {
    ...
}
```

Not recommended:

```ts
class Chimera extends Animal, Machine {
    ...
}
```

Avoiding multiple class inheritance prevents unnecessary complexity involving:

- object layout;
- diamond inheritance;
- initialization order;
- destruction order;
- vtable composition;
- ABI;
- method resolution;
- duplicated base state.

Multiple interfaces remain allowed.

---

# 8. `extends`, `implements`, and `extension`

These concepts should remain distinct.

## `extends`

```ts
class Dog extends Animal {
    ...
}
```

means:

```text
Dog is a subtype of Animal
Dog inherits Animal state/behavior according to class rules
```

## `implements`

```ts
User implements Printable {
    ...
}
```

means:

```text
User explicitly promises to satisfy Printable's contract
```

No class state is inherited from the interface.

## `extension`

```ts
extension User {
    function rename(write self, name: string) {
        self.name = name;
    }
}
```

means:

```text
associate additional behavior with User
```

It does not introduce inheritance, subtyping, or interface conformance.

---

# 9. Interfaces Should Remain Explicitly Implemented

The preferred model is nominal/explicit conformance.

```ts
interface Printable {
    function print(read self): void;
}
```

This type:

```ts
struct User {
    name: string;
}

extension User {
    function print(read self): void {
        ...
    }
}
```

does **not** automatically become `Printable`.

It must explicitly declare:

```ts
User implements Printable {
    function print(read self): void {
        ...
    }
}
```

This avoids accidental structural conformance and makes intent visible to the compiler and tooling.

---

# 10. Default Interface Methods

Interfaces may provide default behavior.

```ts
interface Display {
    function display(read self): string;

    function print(read self): void {
        print(self.display());
    }
}
```

Then:

```ts
User implements Display {
    function display(read self): string {
        return self.name;
    }
}
```

inherits the default `print()` behavior.

Recommended rules:

```text
interface method without body
    -> required method

interface method with body
    -> default implementation

override
    -> explicitly replaces a default implementation
```

Default interface methods do not add object fields or hidden interface state.

---

# 11. Static and Dynamic Dispatch

The class model should distinguish static and dynamic dispatch.

## Static dispatch

When the concrete target is known:

```ts
dog.bark();
```

the compiler can lower directly to:

```text
CALL Dog.bark
```

## Dynamic dispatch

When the actual runtime type determines the implementation:

```ts
class Animal {
    virtual function speak(read self): void {
        ...
    }
}

class Dog extends Animal {
    override function speak(read self): void {
        ...
    }
}
```

then:

```ts
function speakTo(read animal: Animal) {
    animal.speak();
}
```

may need runtime selection.

A backend may implement this with a vtable:

```text
Dog vtable
┌───────────────────┐
│ speak -> Dog.speak│
└───────────────────┘
```

The exact representation belongs to ABI/backend lowering.

---

# 12. Virtuality Should Be Explicit

The recommended rule is:

```text
ordinary function/method
    -> static dispatch by default

virtual function
    -> may participate in runtime dynamic dispatch

override function
    -> explicitly replaces an inherited virtual implementation
```

This avoids making every method virtual automatically.

---

# 13. Interface Dynamic Dispatch

An interface value may also require runtime dispatch.

```ts
interface Drawable {
    function draw(read self): void;
}
```

```ts
function render(read value: Drawable) {
    value.draw();
}
```

A conceptual runtime representation is:

```text
Drawable value
┌─────────────────┐
│ data -----------+----> concrete object/value
│ methods --------+----> interface implementation table
└─────────────────┘
```

The precise representation should remain an ABI/backend decision.

---

# 14. Generic Constraints Should Prefer Static Dispatch

Compare:

```ts
function render(read value: Drawable) {
    value.draw();
}
```

with:

```ts
function render<T: Drawable>(read value: T) {
    value.draw();
}
```

If generics are monomorphized:

```text
interface value
    -> potentially dynamic dispatch

generic constraint
    -> static dispatch when monomorphized
```

This gives the language both runtime polymorphism and low-cost static abstraction.

---

# 15. Explicit Overload Groups

Overload groups should remain explicit.

Preferred syntax:

```ts
function print = overload {
    print_user,
    print_vec3,
    print_string
};
```

Example:

```ts
function print_user(read value: User): void {
    ...
}

function print_vec3(read value: Vec3): void {
    ...
}

function print_string(read value: string): void {
    ...
}

function print = overload {
    print_user,
    print_vec3,
    print_string
};
```

The overload group is a compile-time construct and should disappear during lowering:

```text
Source:
    print(user)

Overload resolution:
    print_user(User)

HIR:
    Call Symbol(print_user)

MIR:
    DirectCall @print_user
```

Recommended overload resolution inputs:

```text
arity
concrete parameter types
generic constraints
Access requirements: read/write/move
allowed conversions
specificity
```

Ambiguous overloads must be compile errors.

---

# 16. Interaction with `read`, `write`, and `move`

Class/reference semantics must not replace Access semantics.

```ts
function inspect(read user: User) {
    ...
}

function modify(write user: User) {
    ...
}

function consume(move user: User) {
    ...
}
```

The language still distinguishes:

```text
read
    -> observe through this access

write
    -> mutate with required exclusivity

move
    -> transfer ownership/lifetime responsibility
```

A class being reference-oriented does not automatically mean unrestricted aliasing or mutation.

---

# 17. Important `move` Design Question for Classes

Because classes have identity/reference semantics, the specification must distinguish moving the reference/handle from moving the underlying object identity.

Recommended model:

```ts
let move b = a;
```

transfers the ownership/lifetime responsibility represented by `a`.

After the move:

```text
a -> invalid binding
b -> owns the transferred handle/object responsibility
```

The object's identity remains the same runtime object.

---

# 18. Storage Is Independent from Dispatch

These are separate dimensions.

Valid combinations include:

```text
User class
+
Heap + Owned
+
static method call
```

```text
User class
+
Heap + Traced
+
virtual method call
```

```text
User class
+
Heap + Region
+
interface dynamic dispatch
```

The compiler must avoid conflating:

```text
reference type
dynamic dispatch
GC
heap allocation
```

---

# 19. Recommended Compiler Architecture

```text
Source
  |
  v
Parser / AST
  |
  +-- class
  +-- struct
  +-- interface
  +-- extends
  +-- implements
  +-- extension
  +-- virtual
  +-- override
  |
  v
Name Resolution / Type Checking
  |
  +-- validate hierarchy
  +-- validate interface conformance
  +-- validate receiver Access
  +-- validate overrides
  |
  v
HIR
  |
  +-- resolved type identities
  +-- resolved method targets
  +-- class hierarchy
  +-- interface implementation records
  +-- static vs dynamic call classification
  |
  v
MIR
  |
  +-- DirectCall
  +-- VirtualCall
  +-- InterfaceCall
  +-- ReadAccess
  +-- WriteAccess
  +-- Move
  |
  v
Storage / ABI Lowering
  |
  +-- heap/stack/region/traced decision
  +-- object layout
  +-- class vtables
  +-- interface tables
  +-- physical handles/pointers
  |
  v
C / LLVM Backend
```

The backend should not rediscover semantic relations such as `extends` or `implements`.

---

# 20. Recommended Milestone Strategy

## Stage A — Freeze the specification

Before class code generation, formally decide:

1. `class` has identity/reference semantics.
2. `struct` has value-oriented semantics.
3. `class A extends B` creates nominal subtyping.
4. only one base class is allowed.
5. multiple interfaces are allowed.
6. assigning a class value copies the reference/handle, not the whole object.
7. `read`, `write`, and `move` remain orthogonal to class/reference semantics.
8. methods use static dispatch by default.
9. `virtual`/`override` opt into class dynamic dispatch.
10. interface values may require dynamic dispatch.
11. generic interface constraints should prefer monomorphized static dispatch.
12. Storage remains independent from Type semantics.
13. `class` does not imply GC.
14. ABI representation remains backend-controlled.

## Stage B — Keep current implementation scope small

Continue implementing:

```text
struct
interface
implements
default interface methods
extension
generics
static dispatch
explicit overload groups
```

without requiring the full class runtime yet.

## Stage C — Add reference/object representation

Introduce:

```text
class handles
identity
heap/object representation
upcasting
reference-aware alias analysis
```

## Stage D — Add inheritance/runtime dispatch

Then implement:

```text
extends
virtual
override
class vtables
interface tables
VirtualCall
InterfaceCall
```

## Stage E — Integrate storage strategies

Allow class instances to participate in:

```text
Heap + Owned
Heap + Region
Heap + Traced
```

according to Storage Analysis and explicit constraints.

---

# 21. Why This Fits the Existing Roadmap

The existing roadmap already keeps advanced runtime mechanisms separate from earlier semantic/compiler phases.

Phase 24 is centered around explicit protocol implementations, monomorphization, and static dispatch; dynamic dispatch and vtables are intentionally deferred.

Phase 23 improves alias precision conservatively and explicitly leaves future reference types for later work.

Phase 26 focuses on tooling and optimization while keeping semantic changes, moving GC, and precise stack-map work out of scope.

Therefore the recommended class plan is:

```text
define class semantics now
implement class runtime later
```

rather than pulling GC, heap identity, vtables, alias changes, and dynamic dispatch into the current milestone set.

---

# 22. Recommended Invariants

1. `class` has stable identity/reference semantics across language versions.
2. `struct` does not silently become a reference type because of inheritance/runtime needs.
3. assigning a class value does not implicitly clone the full object.
4. class upcasting preserves the dynamic object identity.
5. class inheritance does not cause object slicing.
6. `class` does not semantically imply tracing GC.
7. Storage strategy is independent from class identity.
8. Access semantics remain valid for reference-oriented values.
9. `implements` is explicit.
10. `extension` does not create subtyping.
11. ordinary methods use static dispatch unless dynamic behavior is requested.
12. `override` must target a compatible virtual/default method.
13. vtable/interface-table representation is an ABI concern.
14. generic constraints may statically specialize interface behavior.
15. optimization/devirtualization may remove runtime dispatch only when semantics are preserved.

---

# 23. Final Recommendation

The preferred choice is:

> **Freeze full class semantics in the design first.**

But this does **not** mean implementing the entire class runtime immediately.

The recommended split is:

```text
Specification:
    class = identity/reference-oriented type

Current implementation:
    may defer class codegen/runtime

Future implementation:
    heap/object representation
    storage integration
    inheritance
    virtual dispatch
    interface dispatch
```

The key architectural rule is:

```text
class != GC
class != dynamic dispatch
class != heap policy

class = type semantics + identity
```

> **Wording (per `docs/design/generic-type-infrastructure-ecs.md` §59–§60).**
> Avoid wording equivalent to "class objects are GC objects". Preferred: *the
> initial runtime implementation may allocate class instances using
> `Heap + Traced`, but tracing GC is not part of `class` semantics.* Storage
> Analysis may eventually choose `Heap + Owned` / `Heap + Region` /
> `Heap + Traced` where valid. Class metadata (`ClassVTable`, `InterfaceTable`,
> `GcTypeDesc`, `TypeInfo`, `ReflectionData`) remains composed of **distinct**
> runtime structures, not merged.

while:

```text
Storage Analysis
    decides lifetime/storage strategy

Dispatch Analysis / HIR resolution
    decides static vs dynamic call form

ABI lowering
    decides physical representation
```

This preserves the language's core architecture and prevents a temporary implementation shortcut from becoming a future semantic compatibility problem.
