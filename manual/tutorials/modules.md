# Lab — Call one function through two imports

After [08 — Modules and packages](../tutorial/08-modules.md) · [Learning path](../tutorial/README.md)

Predict which two calls share an implementation. Then find the import that makes `r.perimeter()` available.

Keep both files in the same directory.

## [geometry.tn](../examples/modules/geometry.tn)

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

## [main.tn](../examples/modules/main.tn)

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

## Run and check

Save both files side by side, then run this command in their directory.

```sh
tn run main.tn
```

The compiler finds `geometry.tn` beside the entry file. Keep both files in place
even when the output executable is written to another directory.
Expected standard output:

```text
12 12 14
```

The area is `3 * 4 = 12` through either spelling. The perimeter is
`2 * (3 + 4) = 14`.

## Check your prediction

The first two calls reach `geometry.area`. One uses the module name,
the other the local alias `rect_area`. The last call needs `RectMethods` in
scope. Remove only that import in a copy and check which line stops compiling.
Restore it before continuing.

## Try it yourself

Copy both files to your own example directory. Change the rectangle to
`Rect(5, 2)` and predict `10 10 14` before running it. Then rename the import
alias to `rectangle_area` and update just its call. The output should stay the
same: an alias changes the local spelling, not the calculation.

## Continue

Next lesson · [09 — Errors and diagnostics](../tutorial/09-errors.md)

See [Modules and packages](../07-modules-packages.md) and
[Declarations](../03-declarations.md).

Sources include [Modules and imports specification](../../docs/plans/phase-43-modules-imports.md)
and [Name resolution](../../docs/plans/phase-02-name-resolution.md).
