# 01 — Hello, world

**Goal:** compile and run a program, and learn the four things every later lesson
uses: a file is a module, `main` is the entry point, `let`/`const` declare values,
and `print`/`println` write them.

## The program

[`examples/hello.tn`](examples/hello.tn):

```tn
// Lesson 1 — a first program.
// A `.tn` file is a module. `main` in the root file is the entry point.

const VERSION: i32 = 1;

function main(): void {
    let name = "TypedNative";
    let year = 2026;
    print("hello from ");
    println(name);
    println(`v${VERSION} in ${year}`);
}
```

Output:

```text
hello from TypedNative
v1 in 2026
```

## Run it

From the folder containing `hello.tn`, run the following command.

```sh
tn run hello.tn
```

The three commands you will use most:

```powershell
tn check hello.tn     # parse, resolve and type-check; produces no executable
tn run   hello.tn     # build and run
tn fmt   hello.tn     # print the canonical formatting (add --write to rewrite)
```

## How it works

1. **The file is the module.** `hello.tn` declares the module `hello`. The file name
   must be a valid module name — letters, digits and `_`, not starting with a digit.
   `01-hello.tn` is rejected with `E4312`; this is why the lesson files are named
   `hello.tn`, `values.tn`, and so on.
2. **`main` is the entry point.** It lives in the root file (the one you pass to
   `tn run`) and returns `void`. Later, lesson 12 shows `main(ctx)` for a program
   that needs the operating system.
3. **`const VERSION: i32 = 1;`** is a compile-time value. It is written once and can
   be used in expressions; it cannot be assigned.
4. **`let name = "TypedNative";`** declares an owned local. The type is inferred from
   the initializer; nothing needs to be annotated when the value already says it.
5. **`print` writes no newline; `println` adds one.** A template string
   `` `v${VERSION} in ${year}` `` interpolates any printable value and is the normal
   way to build a line without manual concatenation.
6. **Comments** start with `//` and run to the end of the line. A block comment is
   `/* … */`.

## Common mistakes

| Mistake | Diagnostic |
|---|---|
| `01-hello.tn`, `my-app.tn` | `E4312 invalid source file name` |
| `if x > 0 { … }` (no parentheses) | `E0014` |
| `print("a", "b");` (two arguments) | `print`/`println` take one value |
| A UTF-8 BOM before the first byte | `E0001 unexpected character` |
| A top-level statement instead of an item | items (`function`, `let`, `struct`, …) only |

## Try it

1. Change `year` to 2027 and print the sentence again.
2. Add `const GREETING: string = "hi";` and use it in a template.
3. Print `VERSION + year` as a number.
4. Run `tn fmt hello.tn` and compare the output with the file.
5. Break rule 1 on purpose (`copy hello.tn 01-hello.tn`) and read `E4312`.

## What to remember

- One file = one module; the stem is the module name.
- `main(): void` in the root file is the entry point.
- `let` is an owned, mutable binding; `const` is a compile-time value.
- `println(x)` = `print(x)` + a line break.
- Templates (`` `…${expr}…` ``) are the idiomatic way to format output.

[Learning path](README.md)

**Next:** [02 — Values and types](02-values.md).
**Reference:** [01 — Syntax](../01-syntax.md), [03 — Declarations](../03-declarations.md).
