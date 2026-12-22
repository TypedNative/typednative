# Source-level debugger (DAP) - design draft

> **Status:** Draft, **not normative**. **Decided 2026-11-24: option A (native engine)** - Windows
> first, scalar variables first, `-O0` only, one thread first. Implemented as Phase 06 rev 7,
> Phase 08 rev 10 and Phase 56 rev 72; Section 8 records what is measured and what remains.
> **Related:** Phase 56 rev 59 (the launch-only `typednative` configuration), Phase 08 section 5.8
> (LLVM line tables), Phase 44 (build/link), the LSP design ([lsp-tooling.md](lsp-tooling.md)).

## 1. Scope

A source-level debugger for VS Code over the Debug Adapter Protocol (DAP), for a program built by
`tn build`:

- source breakpoints that stop a running program;
- continue, next, step in and step out;
- a call stack with function names and source locations;
- locals/arguments with names, types and values;
- one or more threads (the language has `parallel`/`spawn`; the first slice may expose one thread);
- `evaluate` is not required for the first slice.

The Debug Adapter may live in the extension or in a new `tools/dap` crate. It reuses the compiler's
source map and, when present, the check/MIR data for names and types.

## 2. Current state (measured 2026-11-23)

- Phase 56 rev 59 contributes a **launch-only** adapter (`editors/vscode/src/debug.ts`): it builds
  and runs the executable, answers `setBreakpoints` with `verified: false`, and returns empty
  `threads`, `stackTrace`, `scopes` and `variables`. It never stops a program.
- The LLVM backend emits **line tables only**:
  `crates/codegen-llvm/src/debug.rs` sets `emissionKind: LineTablesOnly`; there is no
  `DILocalVariable`, `DIGlobalVariable`, `DICompositeType` or location list.
- `crates/link/src/lib.rs::build_llvm_kind` invokes `clang` on the emitted `.ll` and runtime object
  **without `-g`/`-gcodeview`**, so the linked executable's debug information is not part of the
  contract even for the emitted line tables.
- There is no interpreter, breakpoint hook, debug socket or stack/variable introspection in
  `crates/`; the runtime (`runtime-c`) has no debug entry point.
- The host has `clang` but no `lldb`, `lldb-dap`, `gdb` or `cdb`; a native debugger engine is not
  available for a test on this machine.
- `docs/design/README.md` and `lsp-tooling.md` (D1) defer DAP to a separate design; this is that
  design draft, not an implementation.

## 3. Requirements

1. A breakpoint request is mapped to a real executable location (or rejected with a reason); the
   program stops there and reports a `stopped` event with a source line.
2. Stepping moves the stopped location by source line/function and reports the new location.
3. `stackTrace` reports frames from the stopped thread, including function/source/line.
4. `scopes`/`variables` report locals and arguments with the TypedNative type name and a printable
   value; an unsupported value is described, never silently wrong.
5. The adapter never fabricates a stop: if no engine can stop the program, the request fails.
6. The launch/build rules of rev 59 (program, executable, cwd, env, noBuild, release) remain.

## 4. Options

### A. Native debugger engine (recommended)

Emit full debug information and use an existing DAP engine:

- extend `crates/codegen-llvm/src/debug.rs` from `LineTablesOnly` to variables/types and emit
  `-g`/`-gcodeview` at link;
- use `lldb-dap` (POSIX and Windows LLVM installs) or the Windows Debug API as the engine;
- the adapter builds the executable and launches/forwards DAP with the source paths and the
  program's working directory.

**Pros:** real stops, stepping, stack and variable inspection; no new TypedNative runtime semantics;
the engine owns OS/thread details. **Cons:** `lldb-dap`/`cdb` becomes a prerequisite (not installed
here); full debug info is work in codegen; Windows CodeView and POSIX DWARF have separate paths;
optimized builds can have optimized-out variables.

### B. Instrumented runtime and a DAP server

Add a debug build mode (`-g` equivalent) where codegen emits a call at every statement/function
boundary into a runtime hook; the hook blocks on a control channel, the DAP server owns the channel,
and a debug frame materializes locals/arguments for inspection.

**Pros:** no external debugger; source locations are exact; works with the existing GC/runtime.
**Cons:** intrusive codegen/runtime work; debug-only behavior; variable materialization and drop/GC
interaction are subtle; a stopped process must keep the collector/thread state safe.

### C. MIR interpreter

`tools/dap` interprets the typed HIR/MIR and answers DAP from its own frames.

**Pros:** complete control of stops/values; no native debug info or OS engine.
**Cons:** reimplements program semantics (ownership, drops, GC, FFI, floating point, threads); a
different execution model from the shipped backend, so a debugger result is not the built program's
behavior. This is a separate VM project, not a bounded debugger slice.

## 5. Decision needed

The owner must choose:

1. **Engine:** A (native, requires `lldb-dap`/`cdb` and full debug info), B (instrumented runtime), or
   C (interpreter).
2. **Targets:** Windows only first, or Windows + POSIX.
3. **Debug-info depth:** line tables only (breakpoints/stack lines, no variables), or full
   variables/types.
4. **Optimized builds:** debug information only at `-O0`, or best-effort at `-O2`.
5. **Threads:** one thread first (`parallel`/`spawn` mapped to one thread) or a full thread list.

Recommendation: **A**, with `lldb-dap` as the first engine and `-O0` only, because it preserves the
shipped program's execution semantics and adds no interpreter. If a self-contained debugger is a
requirement, choose **B** and budget the runtime/codegen work in a separate phase.

## 6. Proposed DAP contract (for the chosen engine)

- `initialize` advertises `supportsConfigurationDoneRequest`, `supportsTerminateRequest`,
  `supportsSetVariable: false`, `supportsConditionalBreakpoints: false` (first slice).
- `setBreakpoints` maps each source/line to an executable location through the compiler source map
  and the engine; the response is `verified: true` only for a location the engine accepted.
- `stopped` carries `reason: "breakpoint" | "step" | "entry"`, one thread and the source location.
- `stackTrace` returns frames from the engine with `source`, `line` and `column`.
- `scopes` returns `Locals` and `Arguments`; `variables` maps the engine's values to TypedNative type
  text and a printable value; an opaque value shows its address/summary.
- `continue`, `next`, `stepIn`, `stepOut` forward to the engine and end at the next `stopped` event.
- Unsupported requests return a DAP error, never a fabricated success.

## 7. Tests and gates (once the decision is made)

- Unit tests for breakpoint/source mapping and value formatting.
- A DAP protocol test over a duplex/stdio transport with a fake engine for framing and request
  handling; a real-engine test is marked skipped when the engine is absent.
- End-to-end: build a fixture with `tn build`, set a breakpoint, stop, inspect locals, step and
  continue; compare the observed lines/values against the source.
- Extension smoke (Extension Host is manual), package verification, and the Phase 56 status/docs
  update after the implementation lands.

No code or protocol is changed by this draft.

## 8. As built (2026-11-24)

- **Debug information.** `Stmt::Loc` markers give each statement its source line; a subprogram is
  named by the source name (the codegen name is the linkage name); named scalar locals are
  `DILocalVariable`s with `llvm.dbg.declare`; an `-O0` build links with `-g` and publishes the PDB.
- **Engine.** No debugger was installed. The official LLVM 22.1.0 Windows archive ships neither
  `lldb` nor `lldb-dap` (4741 files listed, none). The CodeLLDB extension (`vadimcn.vscode-lldb`
  1.12.3) bundles an LLDB with the DIA library for PDBs, and the `typednative` debug type delegates to
  `lldb-dap` when one is found, else to CodeLLDB, else keeps the rev 59 launcher.
- **Measured with a real engine** (`crates/driver/tests/debug_symbols.rs`, skipped without an LLDB):
  a breakpoint set by `file:line` binds, the program stops at that line, `bt` shows the stack,
  `frame variable` reads `x` and `y`, `next` moves to the next source line and the new value of `y`
  is read, `continue` ends the program with its output.
- **Not measured:** the VS Code session itself (the Extension Host is manual), and the DAP traffic
  of `lldb-dap`.
- **Remaining:** aggregate, `string` and handle variables (they need `DICompositeType`), lexical
  scopes (a shadowed name shows both bindings), optimized builds, POSIX/DWARF (the IR carries the
  CodeView module flag unconditionally), the thread list, and showing the user's `main` apart from
  the synthetic C `main` in a stack.
