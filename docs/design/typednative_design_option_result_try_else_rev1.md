# TypedNative Design — Option, Result & `try ... else`

**Status:** Draft Design — Revision 1  
**Scope:** optional values, fallible values, conditional extraction, required extraction, explicit failure handling, and propagation syntax.  
**Alignment:** Refines the Phase 46 direction for optional/result extraction without changing the broader enum/match model.

---

# 1. Objective

This design replaces punctuation-heavy optional/propagation syntax with a clearer model:

```text
Option<T>
    absence without an error payload

Result<T,E>
    success or failure with a reason

if (let ...)
    conditional extraction

try expression else ...
    required extraction with an explicit residual path
```

The goal is to make intent visible in ordinary source code without introducing exception semantics or unnecessary wrapper constructors.

---

# 2. Core semantic split

TypedNative distinguishes two fundamentally different questions.

## 2.1 Optional value

```text
Option<T>
```

means:

```text
a value of T exists
or
no value exists
```

It answers:

> Is there a value?

It does not encode why the value is absent.

## 2.2 Fallible value

```text
Result<T,E>
```

means:

```text
success with T
or
failure with E
```

It answers:

> Did the operation succeed, and if not, why?

---

# 3. `Option<T>`

Canonical spelling:

```tn
function find_user(id: UserId)
    -> Option<User>
{
    if (user_exists(id)) {
        return load_user(id)
    }

    return none
}
```

The design rejects:

```text
T?
maybe T
```

as the preferred surface.

---

# 4. No mandatory `Some(...)`

TypedNative does not require:

```tn
Some(user)
```

or:

```tn
.Option(user)
```

for a present value.

There is a safe implicit lift:

```text
T → Option<T>
```

Therefore:

```tn
return user
```

is valid when the function returns:

```tn
Option<User>
```

Absence is written:

```tn
none
```

---

# 5. When absence needs a reason

`Option<T>` does not carry an error reason.

If callers need to know why a value is unavailable, the function should return:

```tn
Result<T,E>
```

Example:

```tn
enum FindUserError {
    NotFound,
    PermissionDenied,
    Database(DatabaseError),
}

function find_user(id: UserId)
    -> Result<User, FindUserError>
```

The distinction is:

```text
Option<T>
    is there a value?

Result<T,E>
    did the operation succeed, and if not, why?
```

---

# 6. `Result<T,E>`

Conceptually:

```tn
enum Result<T, E> {
    Ok(T),
    Err(E),
}
```

The exact implementation may remain library-defined, but the language recognizes the extraction behavior described by this design.

---

# 7. Conditional extraction with `if let`

For `Option<T>`:

```tn
if (let user = find_user(id)) {
    show(user)
}
```

Semantics:

```text
present T
    → bind user: T

none
    → branch not taken
```

Explicit Result matching remains available:

```tn
if (let .Ok(config) = parse_config(text)) {
    use(config)
} else {
    ...
}
```

and:

```tn
match (parse_config(text)) {
    .Ok(let config) => use(config),
    .Err(let error) => handle(error),
}
```

---

# 8. Required extraction: `try expression else ...`

Canonical syntax:

```tn
try expression else ...
```

`try` does not mean exceptions.

It means:

> Extract the preferred/success value. If extraction fails, execute the mandatory `else` path.

This is intentionally invalid:

```tn
let value = try operation()
```

because `try` must always make the residual path visible.

---

# 9. `try` on `Option<T>`

Example:

```tn
let user =
    try find_user(id)
    else {
        return none
    }
```

Semantics:

```text
Option<T>

T
    → expression evaluates to T

none
    → execute else
```

The residual branch has no payload.

---

# 10. `try` on `Result<T,E>`

Example:

```tn
let config =
    try parse_config(text)
    else (let error) {
        log(error)
        return .Err(error)
    }
```

Semantics:

```text
Result<T,E>

.Ok(value)
    → expression evaluates to value: T

.Err(error)
    → bind error: E
    → execute else
```

The `else` binding receives `E` directly.

It does not receive the whole `Result<T,E>` and does not require:

```tn
.Err(let error)
```

because `try` has already selected the residual branch.

---

# 11. Residual binding

For `Result<T,E>`:

```tn
else (let error) {
    ...
}
```

binds:

```text
error: E
```

Example:

```tn
let row =
    try database.query(...)
    else (let db_error) {
        return .Err(
            LoadError.Database(db_error)
        )
    }
```

For `Option<T>`, there is no residual payload to bind.

This should be rejected:

```tn
try find_user(id)
else (let error) {
    ...
}
```

because `none` carries no error value.

---

# 12. Propagation shorthand: `else return`

For the common case where the residual can be returned unchanged:

```tn
let value =
    try operation()
    else return
```

This is explicit propagation.

The failure path remains visible in source.

---

# 13. `else return` for `Option<T>`

Inside:

```tn
function parent(node: Node)
    -> Option<Node>
```

this:

```tn
let owner =
    try node.owner()
    else return
```

is equivalent in meaning to:

```tn
let owner =
    try node.owner()
    else {
        return none
    }
```

---

# 14. `else return` for `Result<T,E>`

Inside:

```tn
function load(path: Path)
    -> Result<Config, LoadError>
```

this:

```tn
let text =
    try read_text(path)
    else return
```

means:

```text
Ok(text)
    → continue

Err(error)
    → return Err(error)
```

provided the residual error type is compatible with the enclosing function return type.

---

# 15. Error transformation remains explicit

If error types differ:

```tn
function load(path: Path)
    -> Result<Config, LoadError>
```

and:

```tn
fs.read_to_string(path)
    -> Result<String, IoError>
```

then explicit mapping is preferred:

```tn
let text =
    try fs.read_to_string(path)
    else (let error) {
        return .Err(
            LoadError.Io(error)
        )
    }
```

The design should avoid hiding arbitrary error conversions behind `else return`.

---

# 16. `try ... else` as an expression

The construct may produce a fallback value:

```tn
let user =
    try cache.find(id)
    else {
        guest_user()
    }
```

For:

```text
cache.find(id): Option<User>
```

the complete expression has type:

```text
User
```

because both success and fallback produce `User`.

An `else` branch that diverges via `return`, `break`, or `continue` does not need to produce the success type.

---

# 17. `if let` versus `try ... else`

Use:

```tn
if (let value = expression) {
    ...
} else {
    ...
}
```

when both outcomes are normal branching.

Use:

```tn
let value =
    try expression
    else ...
```

when the preferred value is required to continue.

Conceptually:

```text
if let
    conditional extraction

try ... else
    required extraction with explicit residual handling
```

---

# 18. Example: optional lookup

```tn
function find_user(
    id: UserId,
) -> Option<User> {
    if (database.contains(id)) {
        return database.load(id)
    }

    return none
}
```

Consumer:

```tn
if (let user = find_user(id)) {
    show(user)
}
```

---

# 19. Example: required optional value

```tn
function manager_of(
    id: UserId,
) -> Option<User> {
    let user =
        try find_user(id)
        else return

    return user.manager
}
```

---

# 20. Example: Result error inspection

```tn
function load_config(
    path: Path,
) -> Result<Config, LoadError> {
    let text =
        try fs.read_to_string(path)
        else (let error) {
            logger.error(error)

            return .Err(
                LoadError.Io(error)
            )
        }

    return Config.parse(text)
}
```

---

# 21. Example: direct propagation

```tn
function load_config(
    path: Path,
) -> Result<Config, LoadError> {
    let text =
        try read_config_text(path)
        else return

    let config =
        try parse_config(text)
        else return

    return config
}
```

This remains concise while making every residual path visible.

---

# 22. No postfix `?`

This design removes:

```tn
operation()?
```

Reason:

```text
a major control-flow decision should not be encoded only as punctuation
```

Preferred:

```tn
try operation()
else return
```

---

# 23. No `T?`

This design replaces:

```tn
User?
```

with:

```tn
Option<User>
```

`Option<T>` scales more clearly in nested types:

```tn
Array<Option<User>>

Result<Option<User>, DatabaseError>

Option<Result<Config, ParseError>>
```

---

# 24. No `maybe` keyword

The design does not introduce:

```tn
maybe User
```

because it reads conversationally rather than as a stable type-system construct and becomes awkward in nested type expressions.

---

# 25. No exception semantics

`try` does not:

```text
throw
catch
unwind
install exception handlers
```

It is structured extraction over a known success/residual model.

There is no hidden exception runtime.

---

# 26. Initial supported `try` targets

Revision 1 limits built-in `try ... else` semantics to:

```text
Option<T>
Result<T,E>
```

This avoids turning `try` into implicit magic for arbitrary enums.

A future explicit extraction protocol may generalize the mechanism if needed.

---

# 27. No implicit arbitrary enum extraction

An enum such as:

```tn
enum State {
    Ready(Value),
    Waiting,
    Failed(Error),
}
```

does not automatically support:

```tn
try state else ...
```

The language should not guess which variant is the preferred value and which variants form the residual state.

---

# 28. Ownership behavior

`try` extraction follows ordinary TypedNative ownership rules.

Successful extraction must not silently copy a non-Copyable or `NeedsDrop` payload.

Borrowed sources remain borrowed.

Moved payloads transfer ownership exactly once.

Conceptually:

```text
read Option<T>
    ↓
read T
```

and:

```text
move Result<T,E>
    ↓
move T or move E
```

according to the selected branch.

---

# 29. Drop correctness

If `.Ok(T)` is moved out:

```text
T becomes owned by the destination
the original Result no longer drops T
```

If `.Err(E)` is moved into the `else` handler:

```text
E becomes owned by the handler
the original Result no longer drops E
```

No double-drop or leaked-drop behavior is permitted.

---

# 30. Interaction with `await`

Potential form:

```tn
let response =
    try await client.request(...)
    else return
```

Conceptual order:

```text
await operation
    ↓
obtain Result<T,E>
    ↓
perform try extraction
```

Both control-flow effects remain visible:

```text
await
try
else return
```

Exact precedence should be frozen with the broader expression grammar.

---

# 31. Diagnostic requirements

Missing `else`:

```tn
let value = try operation()
```

should produce:

```text
error: `try` requires an explicit `else` residual path

examples:
    try operation() else return

    try operation() else (let error) {
        ...
    }
```

Wrong Option residual binding:

```text
error: Option<User> has no residual payload to bind

`none` carries no error value

use Result<User,E> if absence requires a reason
```

Incompatible propagation should identify both error types and suggest explicit mapping.

---

# 32. Strong freeze candidates

1. Optional type spelling is `Option<T>`.
2. `T?` is removed/rejected as the preferred optional syntax.
3. `maybe T` is not introduced.
4. `none` represents absence.
5. `T → Option<T>` is a safe implicit lift.
6. `Some(...)` is not required for present values.
7. `Option<T>` carries no error reason.
8. `Result<T,E>` is used when failure reason matters.
9. Postfix `?` propagation is removed/rejected.
10. Required extraction uses `try expression else ...`.
11. `else` is mandatory after `try`.
12. `try Option<T>` yields `T` on presence and executes `else` on `none`.
13. `try Result<T,E>` yields `T` on `.Ok`.
14. `else (let error)` binds `E` directly for Result.
15. `Option<T>` has no residual payload binding.
16. `else return` explicitly propagates the residual state.
17. `else return` for Option propagates `none`.
18. `else return` for Result propagates `.Err(error)` when compatible.
19. Error transformation remains explicit when residual types differ.
20. `if let` remains conditional extraction.
21. `try ... else` is required extraction.
22. `try ... else` may produce a fallback value.
23. `try` has no exception/unwind semantics.
24. Built-in MVP `try` targets are Option and Result only.
25. Ownership, borrow, move, and drop semantics remain ordinary TypedNative rules during extraction.

---

# 33. Open decisions

```text
whether Option<T> is compiler-native or a privileged core-library type

exact Result<T,E> library/compiler relationship

exact precedence of try/await

whether else return may use explicitly declared residual-conversion protocols

borrowed extraction syntax for Option/Result payloads

whether generalized user-defined extraction exists later

whether lints should recommend Result when Option absence is repeatedly reconstructed into errors
```

---

# 34. Required tests

## Option

```text
T implicitly lifts to Option<T>

none accepted as Option<T>

if let extracts present value

try Option<T> extracts T

try Option<T> else runs on none

else residual binding rejected for Option
```

## Result

```text
try Result<T,E> extracts T from Ok

Err executes else

else (let error) binds E directly

explicit match remains available
```

## Propagation

```text
Option<T> → Option<U> with else return propagates none

Result<T,E> → Result<U,E> with else return propagates E

incompatible Result error types reject else return

explicit error mapping resolves incompatible types
```

## Ownership

```text
move extraction consumes payload once

borrowed extraction does not copy NeedsDrop payload

residual payload moved into handler is not dropped twice

success payload moved out is not dropped by original wrapper
```

## Expression behavior

```text
fallback else value unifies with success payload type

diverging else requires no value unification

try without else is a compile error
```

---

# 35. Final design position

Preferred model:

```text
Option<T>
    value or absence

Result<T,E>
    value or failure reason

if (let ...)
    conditional extraction

try expression else ...
    required extraction

else (let error)
    inspect Result residual payload

else return
    explicitly propagate the residual
```

Typical optional code:

```tn
function manager(id: UserId)
    -> Option<User>
{
    let user =
        try find_user(id)
        else return

    return user.manager
}
```

Typical fallible code:

```tn
function load(path: Path)
    -> Result<Config, LoadError>
{
    let text =
        try read_text(path)
        else return

    let config =
        try parse_config(text)
        else return

    return config
}
```

Explicit failure handling remains straightforward:

```tn
let config =
    try parse_config(text)
    else (let error) {
        log(error)
        return .Err(error)
    }
```

The central principle is:

> Absence and failure are types; success extraction is structured control flow. TypedNative should not hide either behind punctuation.
