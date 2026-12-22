# Syntax

[Manual](index.md) · [Next: Types](02-types.md)

Use this chapter to read and write tokens, literals, operators and statements.
Start with the short program below, then use the tables when punctuation or a
reserved word is unclear. Declarations belong to [Declarations](03-declarations.md);
branching and iteration belong to [Expressions and control flow](04-expressions-control.md).

**Source authorities:** [Lexical and grammar rules](../docs/plans/phase-01-lexer-parser-ast.md) · [Expression typing and operators](../docs/plans/phase-03-type-system.md) · [File and module names](../docs/plans/phase-43-modules-imports.md). The [phase index](../docs/plans/README.md)
records implementation status and precedence; frozen phase rules take priority
over this explanatory reference.

**Examples:** fenced snippets illustrate the surrounding rule and may omit
imports, declarations or an enclosing function. They are not all standalone
programs or execution claims. The complete [syntax example](examples/syntax.tn)
is validated separately from these fragments.

**On this page:** [1.1 Source files](#11-source-files) ·
[1.2 Comments](#12-comments) · [1.3 Identifiers](#13-identifiers) ·
[1.4 Keywords](#14-keywords) · [1.5 Literals](#15-literals) ·
[1.6 Operators](#16-operators-and-precedence) · [1.7 Statement shape](#17-program-and-statement-shape) ·
[1.8 Formatting](#18-formatting)

A first look at literals, interpolation, precedence, optional fallback and ranges:

```tn
function main(): void {
    let n = 5;
    print(`n=${n} next=${n + 1}`);          // template string
    print(1 + 2 * 3);                         // precedence: 7
    print(-7 / 2);                            // truncates toward zero: -3
    let none_i: i32? = none;
    let two: i32? = 2;
    print(none_i ?? two ?? 9);                // right associative: 2
    for i of 0..3 { print(i); }               // 012
    for j of 0..=2 { print(j); }              // 012
}
```

---

## 1.1 Source files

| Property | Rule |
|---|---|
| Encoding | UTF-8 |
| Byte-order mark | **Not allowed.** A BOM is not skipped: `E0001 unexpected character` at 1:1. |
| Line endings | LF or CRLF both accepted |
| File extension | `.tn` |
| File name | the stem must be a valid module name: letters, digits and `_`, not starting with a digit. `01-intro.tn` and `my-app.tn` are `E4312` |
| Entry point | the simple form is `function main(): void` in the crate root; hosted programs may use the supported `ProcessContext` parameter |

Save source as UTF-8 without a BOM. Parser recovery may report additional errors
after the unexpected character; fix the first lexical error first.

---

## 1.2 Comments

```tn
// line comment — runs to the end of the line

/* block comment
   /* nested block comments are supported */
   still inside the outer comment */
```

Block comments nest: `/*` increments depth and `*/` decrements it
(`crates/lexer/src/cursor.rs`). An unterminated block comment is `E0003`.

Comments are trivia: they attach to the token stream but never change the parse.
`tn fmt` re-emits them.

---

## 1.3 Identifiers

```
ident := ( ASCII letter | '_' ) ( ASCII letter | digit | '_' )*
```

Identifiers are ASCII-only. A non-ASCII byte outside a string or char literal is
`E0001 unexpected character`, because the lexer only enters identifier mode for
`is_ascii_alphabetic() || b == '_'` (`crates/lexer/src/cursor.rs`).

A lone `_` is a distinct token (`Punct::Underscore`), used as a wildcard pattern.
It is not a valid binding name.

`self` is an ordinary identifier with receiver meaning inside methods.

The words `of`, `build`, `read` and `write` are reserved in some positions only and
may still name a binding, a field, a member after `.` or a type-path segment
(`Layout.of<T>()`); see "Contextual words" below.

### Contextual words

These are **not** keywords; they are recognized by position:

| Word | Recognized when |
|---|---|
| `async` | before `function` in an item (`async function f()`) |
| `await` | before a name in expression position (`await f()`) |
| `trusted` | before a declaration or method |
| `spawn` | statement position, followed by `{` or a name |
| `join` | the identifier `join` followed by `;` |
| `concurrent` | statement position, followed by `{` |
| `distinct` | item position, followed by a type name |
| `type` | item position (`type predicate`) or `for type` |
| `field` | `for field NAME of T.Fields` - after `for`, before a name that is followed by `of` |
| `item` | `for item NAME of SET` - after `for`, before a name that is followed by `of` |
| `extend` | **removed** — item position followed by a type is `E3514`, which names `extension` |

`for field` and `for item` are the structural loops of
[`04`](04-expressions-control.md#for-field----field-iteration). The projection `e.(f)` is a postfix
operator, like a field access.

Because they are not reserved, `let spawn = 1;` and `spawn(x)` remain legal.

---

## 1.4 Keywords

The lexer recognizes the words in the table below; their availability as names
also depends on grammatical position. Use the contextual and member-name rules
rather than treating this as a blanket ban on identifiers.
`Ok` and `Err` are **not** keywords: they are prelude constructor names. The words
`of`, `build`, `read` and `write` are *contextual*: they are reserved only where
the grammar expects them and may name a binding, field, member or type-path segment.

| Group | Keywords |
|---|---|
| Binding, access, storage | `let` `read` `write` `move` `managed` `region` `parallel` |
| Items | `struct` `enum` `function` `class` `interface` `extension` `extends` `implements` `virtual` `override` `overload` `const` `meta` `build` `import` `export` `predicate` `where` |
| Control flow | `if` `else` `while` `for` `of` `in` `break` `continue` `return` `try` `when` `match` `is` |
| Literals | `true` `false` |

`export` and `internal` modify an item (public and package-private); `internal` is a
contextual word, not one of the 40.

**Reserved only where they introduce a form.** Ten of the words above
introduce a form only in a fixed position, so everywhere else they are ordinary names:
`managed` `region` `parallel` `meta` `predicate` `overload` `virtual` `override` `where`
`when`. `let region = 1;`, a parameter `when` or a function `where` are legal, while
`region { … }`, `parallel { … }`, `parallel for`, `when (…) { … }`, `meta function`,
`virtual function` and `let managed x` keep their meaning (one or two tokens of
lookahead decide). The words that start a statement or an expression (`let` `if` `match`
`for` `while` `return` `break` `continue` `try` `true` `false` `is` `in` `move`)
and the item introducers stay reserved as binding and function names: `let match = 1;`
is `E0002` ("`match` is a reserved word; expected binding name").

**Any keyword is a member name.** After `.` and in a field or method declaration no
keyword can be misread, so `p.move`, a field `match: i32` and a method `function in(…)`
are legal (a C struct with a field named `move` or `in` can now be mirrored as written).
([tests/surface/keywords_as_names.tn](../tests/surface/keywords_as_names.tn).)

Note the shapes this implies:

- `and`/`or`/`not` are **not** keywords — use `&&`, `||`, `!`.
- `nil`/`null` are **not** keywords — absence is `none`.
- `as` is **not** a keyword and there is **no cast operator** (see §1.6, "Conversions").
- `self` is not reserved.

---

## 1.5 Literals

### Integers

```
0b1010_1010      binary
0o755            octal
0xFF_FF          hexadecimal
1_000_000        decimal, underscores anywhere between digits
```

- `_` is a digit separator.
- A radix prefix with no digits is `E0005`; a digit out of range for the base is
  `E0005` (`crates/lexer/src/cursor.rs`).
- Integer literals are **untyped** until inference assigns a type. Defaulting and
  the conversion rules are in [`02-types.md`](02-types.md) §2.2.

### Floats

```
1.5        0.25       1.5e3      1.5E-3
```

A float literal is a digit run containing `.` (not followed by a second `.`) or an
exponent (`crates/lexer/src/cursor.rs`). `1.` is not a float; `1..2` is a
range.

### Chars

```
'a'   '\n'   '\\'   '\''   '\u{1F600}'
```

A `char` is a Unicode scalar value stored in 4 bytes. There is **no** `char` ↔
integer conversion in the language today — neither implicit nor in the cast family
(`tests/strings/hash_char.tn`). Char comparison (`'a' < 'b'`) works.

### Strings

```
"hello"   "tab\there"   "\u{1F600}"   "quote: \""
```

`string` is a built-in 16-byte handle (pointer + length) to an allocator-owned
buffer. It is **`Copyable`** and needs no per-value drop obligation: a copy shares the same immutable
bytes and the source stays usable. See [`02-types.md`](02-types.md) §2.3.

### Template strings

A backtick string interpolates expressions written `${…}`:

```tn
let n = 5;
print(`n=${n} plus=${n + 1}`);
```

Expected behavior: `n=5 plus=6`.

Interpolated values are rendered textually. Primitive values, strings, structs
(`{ field: value }`), tuples (`(a, b)`) and arrays (`[a, b]`) are supported,
recursively ([tests/strings/template_composite.tn](../tests/strings/template_composite.tn)). A value with a
non-stringable component is `E0313`. Ranges are not stringable.

`${` opens an expression; the matching `}` closes it. A literal `$` is written
`\$`, a literal backtick `` \` ``.

### Booleans and absence

```
true   false                // bool
none                        // the absent case of T?
Ok(v)  Err(e)               // Result<T,E> constructors (prelude names, not keywords)
```

`none` is an ordinary identifier-like value, not a keyword, resolved by the
expected `T?` type. There is no `null`, `nil`, or truthiness: a condition must be
`bool` (`P03` §5.2).

### Escapes

| Escape | Meaning |
|---|---|
| `\n` `\t` `\r` `\0` | newline, tab, carriage return, NUL |
| `\\` `\'` `\"` `` \` `` `\$` | the literal character |
| `\xHH` | exactly two hex digits, byte value |
| `\u{…}` | Unicode scalar value, 1–6 hex digits |

Any other escape is `E0005`. A `\x` with fewer than two hex digits is `E0005`
([tests/lexer/invalid_hex_escape.tn](../tests/lexer/invalid_hex_escape.tn)).

---

## 1.6 Operators and precedence

From weakest to strongest. Higher binding power binds tighter
(`crates/parser/src/lib.rs`).

| Level | Operators | Associativity |
|---|---|---|
| 1 | `=` `+=` `-=` `*=` `/=` `%=` `&=` `\|=` `^=` `<<=` `>>=` | right |
| 2 | `..` `..=` | **non-associative** (`E0006` on a chain) |
| 3 | `??` | **right** |
| 4 | `\|\|` | left |
| 5 | `&&` | left |
| 6 | `==` `!=` | left |
| 7 | `<` `<=` `>` `>=` `is` | left |
| 8 | `\|` | left |
| 9 | `^` | left |
| 10 | `&` | left |
| 11 | `<<` `>>` | left |
| 12 | `+` `-` | left |
| 13 | `*` `/` `%` | left |
| 14 | unary `-` `!` `~` `move` `try` `await` | prefix |
| 15 | call `f(x)`, index `a[i]`, field `a.b`, path | postfix |

Consequences worth memorizing:

- `a ?? b + 1` is `a ?? (b + 1)`; `??` is weaker than every arithmetic and
  logical operator.
- `a || b ?? c` is `(a || b) ?? c`.
- `a ?? b ?? c` is `a ?? (b ?? c)` and evaluates left to right, entering the
  right operand only on `none` ([tests/optional/coalesce_chain.tn](../tests/optional/coalesce_chain.tn)).
- `a .. b ?? c` is `a .. (b ?? c)`; `a ?? b .. c` is `(a ?? b) .. c`.
- `1 + 2 * 3` is `7`.

Division and remainder truncate toward zero: `-7 / 2` is `-3`, `-7 % 2` is `-1`.

### Arithmetic overflow

Integer overflow traps at every optimization level; there is no unchecked
build mode. The [type-system arithmetic rules](../docs/plans/phase-03-type-system.md)
cover overflow and division failure. Constant evaluation rejects overflow with
`E0314` instead of wrapping. Bitwise operators do not trap merely because high
bits are set. For deliberate wrapping or clamping use the named `wrapping_*` /
`saturating_*` operations ([numbers](02-types.md#22-integers-floats-and-conversions)).

### Conversions

There is no cast **operator**: `as` is not a keyword, and `x as i32` fails with
`E0002 expected ';'` followed by `E0002 expected an expression`.

An *exact* numeric widening needs no spelling at all (`let wide: i64 = narrow_i32;`,
see [`02-types.md`](02-types.md) §2.2). Everything that can lose information is a
named, generic call whose name states the policy:

| Policy | Spelling | Result |
|---|---|---|
| fits or nothing | `try_cast<u8>(x)` | `u8?` — `none` when `x` does not fit |
| modulo the width | `wrapping_cast<u8>(x)` | `u8` — `300` becomes `44` |
| clamp to the range | `saturating_cast<u8>(x)` | `u8` — `300` becomes `255` |
| integer → float | `round_cast<f32>(x)` | `f32` |

```tn
let big: i64 = 300;
print(try_cast<u8>(big) ?? 0);     // 0   (does not fit)
print(wrapping_cast<u8>(big));     // 44
print(saturating_cast<u8>(big));   // 255
```

Other conversions:

| Conversion | Spelling |
|---|---|
| pointer re-typing | `p.cast<U>()` (`Ptr<T>`/`NonNull<T>`) |
| pointer ↔ integer | `Ptr<T>.from_address(a)` / `.address()` (trusted surface) |
| `string` duplication | `s.clone()` |
| integer → `string` | template interpolation or the formatting modules |

There is no `char` → integer route.

---

## 1.7 Program and statement shape

A source file is a sequence of **items**. A top-level statement is `E4314`; only
`let` is allowed at top level, and it declares a global. Item grammar:
[`03-declarations.md`](03-declarations.md).

```tn
function main(): void {
    let x: i32 = 1;
    if (x > 0) {
        print(x);
    }
}
```

| Rule | Detail |
|---|---|
| Statement terminator | `;` after `let`, assignment, expression statement, `break`, `continue`, `return` |
| Blocks | `{ … }`; a block yields its trailing expression, so `let y = { 5 };` is `5` ([`04`](04-expressions-control.md) §4.12) |
| Condition parentheses | **Required** for `if`, `while`, `match`. Missing is `E0014`. |
| `if let` / `while let` | `if (let p = e) { }` — the parentheses are required; `if let p = e { }` is `E0014` |
| `match` arms | `pattern => expression,` requires a comma; after `pattern => { ... }` the comma is optional |
| `else if` | Nesting, not a distinct form |
| Top-level `let` | A global declaration (Phase 45), not a statement |
| Local item | `struct`/`enum`/`function`/… may be declared inside a block (`StmtKind::Item`) |

For example: `if (x > 0)` runs; `if x > 0` is `E0014`.

### Naming

| Kind | Convention | Enforced? |
|---|---|---|
| Types | `PascalCase` | no |
| Functions, methods, fields, bindings | `snake_case` | no |
| Constants | `SCREAMING_CASE` | no |

No lint enforces case.

---

## 1.8 Formatting

`tn fmt FILE.tn` prints the canonical formatting; `--write` rewrites in place.
Canonical form is 4-space indentation, one statement per line, and `??` printed
at its own precedence level. Format after editing rather than depending on
whitespace to change grouping: braces, parentheses and operators determine it.

For examples of accepted names and rejected escapes, see
[keywords as names](../tests/surface/keywords_as_names.tn) and
[invalid hex escapes](../tests/lexer/invalid_hex_escape.tn).
