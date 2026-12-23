# Example projects

Choose a starter, run it, then change one input and check the result.
The three example projects use local data and need no network service or
third-party package. Each has an entry point, a `logic` module and a test.

## Create a project

Use the [local standalone candidate](../tutorials/installation.md#standalone-candidate)
or [build from source](../tutorials/installation.md#build-from-source) for
`tn init --list-templates`. The original v0.0.1 SDK only supports the default
application and `--lib`. The language server bundled with the VSIX is separate
from the compiler.

```sh
tn init --list-templates
tn init --template json settings
cd settings
tn run
tn test
```

Expect `Port: 8080` and one passing test. Each example keeps `main_test.tn`
beside `logic.tn` in `src/` so you can also run `tn test src/main_test.tn`
or use VS Code Test Explorer.

The compiler carries the sources, so you can create projects offline.
You can also copy a project directly from the checkout. With the original
v0.0.1 SDK, open that copy and use explicit paths instead of the shortcuts.

```sh
tn run src/main.tn
tn test src/main_test.tn
```

## Choose a starter

| ID | Create from a writable parent directory | Expected result |
| --- | --- | --- |
| `app` | `tn init hello` | `Hello, TypedNative` |
| `lib` | `tn init --lib arithmetic` | Use `tn check` and `tn test` for the exported `add` function |
| `cli` | `tn init --template cli counter` | `Arguments: 0` without user arguments |
| `json` | `tn init --template json settings` | `Port: 8080` |
| `vectors` | `tn init --template vectors motion` | `position=5,2,1` |

Use a fresh destination. `--minimal` omits tests, README and Git ignore rules,
but keeps every source file needed to build. An existing source file stops
initialization before any project files are written.

## Explore the examples

### Command line

The [entry point](cli/src/main.tn) reads arguments from the process context.
The [counter](cli/src/logic.tn) excludes the executable name. Build the
program from the project directory and pass two arguments.

```sh
tn build src/main.tn -o counter.exe
./counter.exe one two
```

Expect `Arguments: 2`. Add a case for a total length of zero to the
[test](cli/src/main_test.tn). See the [manifest](cli/package.tn.json).

### JSON configuration

Replace the object in [main.tn](json/src/main.tn) with `"{}"`. The
[decoder](json/src/logic.tn) uses `@derive(Json)` to read a required integer
field. Missing or invalid data selects port 3000. Run the
[test](json/src/main_test.tn) to check both paths. See the
[manifest](json/package.tn.json).

### Vector motion

The [program](vectors/src/main.tn) advances a point for two seconds.
Pass `1.0` instead and predict `position=3,2,2`. Compare the
[integration function](vectors/src/logic.tn) and its [test](vectors/src/main_test.tn)
with the [vector lab](../tutorials/native-values.md). See the
[manifest](vectors/package.tn.json).

## Create from VS Code

Follow the [VS Code setup guide](../tutorials/installation.md#optional-vs-code-setup).
In a trusted window run **TypedNative: New Project...** from the Command
Palette. Choose a template, enter a lowercase name, select a local parent
folder and choose **Open in New Window**. Run the same commands from the
integrated terminal. **TypedNative: Check SDK and Toolchain** identifies
the compiler that supplies the list.
