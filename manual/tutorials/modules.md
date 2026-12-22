# 4. Split a program into modules

You will run a two-file program and follow how its imports connect a rectangle
type, a free function, and an extension method. This tutorial reuses the existing
[modules example directory](../examples/modules/main.tn) unchanged. Read
[Ownership](ownership.md) first for the meaning of `read` parameters.

## Put the files together

A module is a `.tn` file. For this example, keep these two files beside one
another:

```text
manual/examples/modules/
    geometry.tn
    main.tn
```

The filenames become module names. Use identifier names such as `geometry.tn`
when creating your own modules. The program starts in `main.tn`; `geometry.tn`
supplies definitions it imports.

## The geometry module

[geometry.tn](../examples/modules/geometry.tn) defines the shared type and operations:

<!-- example: examples/modules/geometry.tn -->
```tn
// A module is a file. `export` is public, `internal` is visible to this package only,
// and an item with no modifier is private to this file.
export struct Rect { w: i32, h: i32, }

export function area(read r: Rect): i32 {
    return scale(r.w * r.h);
}

function secret(): i32 { return 1; }        // no modifier: this file only

internal function scale(x: i32): i32 {      // package-private
    return x;
}

export extension RectMethods for Rect {     // an extension is active only where it is imported
    function perimeter(read self): i32 { return 2 * (self.w + self.h); }
}
```

`export` allows another module to import a declaration. Here that includes
`Rect`, `area`, and the named extension `RectMethods`. `Rect(3, 4)` constructs
a rectangle with `w = 3` and `h = 4`.

An item without a visibility modifier is private to its file: `secret` is not
part of the imported interface. `internal` grants package visibility, so
`scale` is intended for use within the package. Code outside the module can call
exported `area` without gaining access to every implementation detail it uses.
This example needs no explicit package manifest.

`area` multiplies width by height and passes that result to `scale`, which
returns it unchanged. `RectMethods` groups an extension method for `Rect`.
Its `perimeter` method observes its receiver with `read self` and calculates
twice the sum of the dimensions. Neither operation changes the rectangle.

## The entry module

[main.tn](../examples/modules/main.tn) uses four import forms:

<!-- example: examples/modules/main.tn -->
```tn
import geometry;                             // qualified use: geometry.area(...)
import geometry.Rect;                        // bring one name into scope
import geometry.RectMethods;                 // activate the extension's methods
import geometry.area as rect_area;           // an alias

function main(): void {
    let r = Rect(3, 4);
    print(geometry.area(r)); print(" ");
    print(rect_area(r)); print(" ");
    print(r.perimeter());
    print("\n");
}
```

Read the imports alongside the calls:

- `import geometry;` permits the qualified name `geometry.area(r)`.
- `import geometry.Rect;` brings `Rect` into the local scope so the constructor
  can be written without the module prefix.
- `import geometry.RectMethods;` makes the named extension's methods available
  for the call `r.perimeter()`.
- `import geometry.area as rect_area;` gives the imported function a local alias.
  `rect_area(r)` and `geometry.area(r)` call the same function.

This extension is declared in the same module as `Rect`, so importing `geometry`
also activates it under the current same-module rule. The explicit
`RectMethods` import makes its name visible in this example. Extensions declared
in other modules need their own activation import. Imports select definitions;
they are not calls that run arbitrary module initialization code.

## Run and check

Run these PowerShell commands from the repository root, with the compiler built
as described in the [manual introduction](../index.md). Native builds need the
repository's supported Clang toolchain. The output goes under `target/`.

```powershell
New-Item -ItemType Directory -Force target/manual-author-modules | Out-Null
./target/debug/tn.exe run manual/examples/modules/main.tn -o target/manual-author-modules/tutorial_modules.exe
```

The compiler finds `geometry.tn` beside the entry file. Keep both files in place
even when the output executable is written to another directory.
Expected standard output:

```text
12 12 14
```

The area is `3 * 4 = 12` through either spelling. The perimeter is
`2 * (3 + 4) = 14`.

## Try it yourself

Copy both files to your own example directory. Change the rectangle to
`Rect(5, 2)` and predict `10 10 14` before running it. Then rename the import
alias to `rectangle_area` and update just its call. The output should stay the
same: an alias changes the local spelling, not the calculation.

## Continue

Next: [Generics](generics.md).
Reference: [Modules and packages](../07-modules-packages.md) and
[Declarations](../03-declarations.md).
Sources: [Modules and imports specification](../../docs/plans/phase-43-modules-imports.md)
and [Name resolution](../../docs/plans/phase-02-name-resolution.md).
