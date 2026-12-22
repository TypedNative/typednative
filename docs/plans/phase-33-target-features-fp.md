# Phase 33 — Target Features & Floating-Point Modes

> **Revision:** 3 · **Spec:** frozen
> **Implementation status:** Done (with recorded deferrals) — detalhes e histórico: [`docs/status/phase-33.md`](../status/phase-33.md)

<!-- revision-notes -->
<details><summary>Notas de revisão (histórico; podem conter regras normativas — texto original preservado, ver também o status file §8)</summary>

> **Revision:** 3 (frozen) - rev 3 (2026-11-14, spec change; **specified, not implemented**): §13 defines
> the **target facts** `target.os`, `target.arch`, `target.abi`, `target.pointer_bits` and
> `target.endian` as compile-time constants read from the configured target triple (the host triple when
> none is configured), and the warning **W4436** for a comparison with an unrecognized value. No existing
> rule changes. Design: `docs/design/c-interop-build-design.md` §6.1.
>
> **Revision:** 2 (frozen) — rev 2 records two divergences (A33-02, A33-07). **W3301** (requested optimization not applied) has no emitter and is *reserved*: no backend reports a dropped request. The C backend, which is frozen, ignores `@fast_math` and emits strict arithmetic; the LLVM backend is the only one that honours it, so a program's result may differ between the backends when `@fast_math` changes a float result (the differential is by design, and no warning is issued). Verified: the attribute reaches every instance of a generic function and does not leak into closures (A33-06, A33-09). CHANGELOG 2026-11-06.
>

</details>
> **Dependencies:** Phase 30 (vector lowering), Phase 32 (attributes/ABI)
> **Inputs:** driver CLI, codegen target metadata, attributes
> **Outputs:** `--target-cpu`, `--target-feature`, `opt_level` wired to clang,
> strict-FP default, explicit `@fast_math`.
> **Estimate:** 3–5 weeks

---

## 1. Objective

Make target selection and floating-point semantics explicit and controllable, so
portable vector code can be compiled for a specific CPU/ISA without source
changes, and so aggressive FP transformations require an explicit opt-in. SIMD
itself does **not** imply fast math (design §44).

---

## 2. Scope

**In scope**
<a id="P33.2.1"></a>
<a id="P33.2.2"></a>

- CLI: `--target-cpu=<name>` (including `native`) and repeated
  `--target-feature=+feat` / `--target-feature=-feat`.
<a id="P33.2.3"></a>

- Wire the existing `Options.opt_level` (`-O0/-O1/-O2`) through to clang for both
  the C and LLVM build paths.
<a id="P33.2.7"></a>

- Target metadata on the codegen module: replace the hardcoded
  `target triple = "x86_64-pc-windows-msvc"` with the configured triple/CPU.
<a id="P33.2.9"></a>

- Strict IEEE-compatible floating point is the default: no reassociation, no FMA
  contraction, no reciprocal approximation unless enabled.
<a id="P33.2.10"></a>
<a id="P33.2.11"></a>
<a id="P33.2.12"></a>
<a id="P33.2.13"></a>
<a id="P33.2.14"></a>

- `@fast_math` attribute (on functions/blocks) opting into documented
  transformations: reassociation, FMA contraction, reciprocal approximation,
  relaxed NaN/signed-zero.
- Vector/matrix arithmetic respects the selected FP mode.

**Out of scope**
- Target-specific intrinsics (design §52) — future platform modules.
- Auto-vectorization (Phase 34).
- Cross-compilation toolchain management beyond passing the target to clang.

---

## 3. Data model

```text
TargetConfig {
    triple: Option<String>,
    cpu: Option<String>,          // "native" allowed
    features: List<(Symbol, bool)>,
    opt_level: u8,                // 0..=2
}

FpMode = sum { Strict, Fast }     // per function, from attributes
```

---

## 4. Interfaces

<a id="P33.4.1"></a>
<a id="P33.4.2"></a>

```text
clang_args(target: TargetConfig, fp: FpMode) -> List<String>
    // C:    [-O{n}, -march/-mcpu/-target, -m<feat>, -ffp-contract=...]
    // LLVM: [-O{n}, -march=<triple>, -mcpu=<cpu>, -m<feat>]
apply_fp_mode(mode: FpMode, module)
```

**Postconditions**
<a id="P33.2.4"></a>

- `-O{n}` is forwarded; default remains `-O0` when unspecified.
- Strict mode emits no flags that permit reassociation/FMA/approximation.
- Fast mode only applies where `@fast_math` is present.
- The LLVM module's target triple matches the configured triple.

---

## 5. Algorithm

1. Extend `Options` with `target_cpu`, `target_feature`, and use the existing
   `opt_level`; extend `USAGE`.
<a id="P33.2.5"></a>
<a id="P33.2.6"></a>
<a id="P33.2.8"></a>

2. Build the clang command with:
   - `-O{opt_level}` (C and LLVM paths),
   - target/CPU selection (`--target`/`-march=<cpu>` on clang; `-mcpu` as
     appropriate),
   - `-m<feature>` for each `+feat`, `-mno-<feature>` for each `-feat`,
   - FP flags derived from `FpMode`.
<a id="P33.4.3"></a>

3. Thread `FpMode` from `@fast_math` into HIR/MIR so FMA formation/reassociation
   is permitted only there; the default is strict.
4. Emit the configured target triple into the LLVM module.

---

## 6. Invariants

1. Strict FP is the default; `(a+b)+c` is not reassociated, and `a*b+c` is not
   contracted to FMA unless fast math is enabled.
2. Fast math is explicit and scoped.
<a id="P33.2.15"></a>

3. `--target-cpu`/`--target-feature` never change program output for valid
   programs (they change performance, not semantics).
4. The emitted triple matches the configured target.

---

## 7. Diagnostics

<a id="P33.7.1"></a>
<a id="P33.7.2"></a>
<a id="P33.7.3"></a>
<a id="P33.7.4"></a>

| Code | Meaning |
|---|---|
| E3301 | unknown target CPU |
| E3302 | unknown/unsupported target feature |
| E3303 | `@fast_math` on an unsupported item/position |
| W3301 (reserved, no emitter) | requested optimization level not applied (e.g. C backend) |

---

## 8. Test plan

<a id="P33.8.1"></a>
<a id="P33.8.2"></a>
<a id="P33.8.3"></a>

| Category | Cases |
|---|---|
| run-pass | same program compiled with default vs `--target-cpu=native` produces identical output |
| unit | `clang_args` mapping for `-O0/-O2`, `+avx2`, `+fma`, `native` |
| compile-fail | E3301/E3302 for bogus CPU/features; E3303 for bad `@fast_math` |
| codegen-check | strict vs fast math on an FMA-sensitive expression; document whether results differ |

---

## 9. Acceptance (DoD)

1. `--target-cpu`/`--target-feature`/`-O{n}` reach clang on both backends.
2. Strict FP is the default; fast math requires `@fast_math`.
3. The LLVM triple reflects the configuration.
<a id="P33.9.4"></a>

4. Differential suite green under both strict and fast modes.

---

## 10. Risks & mitigations

| Risk | Mitigation |
|---|---|
| Clang flag portability across targets | Map through a small, tested `clang_args` unit. |
| Fast-math changing observable results | Keep strict default; gate behind `@fast_math`; document allowances. |
| Target triple churn on Windows | Keep the current default triple; make it configurable. |

---

## 11. Frozen decisions

1. Strict IEEE-compatible floating point is the default (design §61.17).
2. Fast math is explicit opt-in (design §61.18).
3. SIMD does not imply fast math (design §44).
4. Target feature selection is a compiler/CLI concern; source stays portable
   unless it requires a feature.
5. Target-specific intrinsics remain separate from portable `simd<T,N>` (design
   §61.27) and are out of scope here.

---

## 12. Open decisions

- Exact `@fast_math` syntax (`@fast_math function f` vs a `fast_math { }` block).
- Whether features may be required by source via a `@target_feature` guard.
- Whether `-O3`/`-Os` are accepted beyond `-O0..-O2`.

---

## 13. Target facts (rev 3)

**Status: implemented (2026-11-21).** `target.os`, `target.arch`, `target.abi`, `target.endian` (`string`) and `target.pointer_bits` (`usize`) are compile-time constants of the configured `--target-triple` in program source as well as in `build.tn`. One derivation (`crates/target-facts`, shared by `build.tn` and the checker), no definition: the resolver leaves an unbound `target` alone (a user binding of that name wins), `check/target_fact.rs` types the member (an unknown one is E0304), and `eval_const_expr`, the static `if` and the HIR lowering fold it, so it works in `const` initializers, the static `if` (Phase 03 §5.12), `when` predicates (Phase 42 §14) and as a plain value. `os` has no trailing version number and `darwin`/`macosx` give `"macos"` (item 1). **W4436** is reported for a comparison with a value the compiler does not recognize, in an expression and in a predicate (item 5). Not implemented: type predicates that mix a target fact with a type property in one comparison, `host.*` (reserved) and `target.has_feature`. Tests: `tests/target/target_facts_*.tn`, `tests/target/target_name_shadowing.tn`, `crates/driver/tests/target_facts.rs` (five triples).

<a id="P33.13.1"></a>
1. **The facts.** Five compile-time constants describe the platform the program is compiled **for** -
   never the machine that runs the compiler:

| Fact | Type | Value |
|---|---|---|
| `target.os` | `string` | the operating-system component of the target triple, lower case, without a trailing version number: `x86_64-pc-windows-msvc` gives `"windows"`, `aarch64-apple-darwin23` gives `"macos"` (the spellings `darwin` and `macosx` both give `"macos"`); `""` when the triple names none |
| `target.arch` | `string` | the first component of the triple, lower case, verbatim (`"x86_64"`, `"aarch64"`, `"i686"`) |
| `target.abi` | `string` | the environment component (`"msvc"`, `"gnu"`, `"musl"`); `""` when absent |
| `target.pointer_bits` | `usize` | the target pointer width, 32 or 64 (the width `usize` has, Phase 54) |
| `target.endian` | `string` | `"little"` or `"big"` |

<a id="P33.13.2"></a>
2. **Strings, not an enum.** The values are read from the triple text. A triple the compiler has not
   seen before is therefore still described, so a target with an operating system of its own (a console,
   an embedded kernel) works without a specification change, and one comparison can name a family
   (`target.os == "linux" || target.os == "freebsd"`).

<a id="P33.13.3"></a>
3. **Source of the triple.** The configured `--target-triple`; when none is given, the host triple, as
   for the LLVM module (P33.2.7).

<a id="P33.13.4"></a>
4. **Constancy and identity.** The facts do not change during a compilation. They are part of the
   compilation's identity: they are in the `MetaCacheEntry` target and in every `ActionKey`'s target
   configuration (Phase 44 §17), so two targets never share a cached result.

<a id="P33.13.5"></a>
5. **W4436.** Comparing a fact with a string literal that the compiler's triple parser does not recognize
   as a value of *that* fact is the **warning W4436** (defined in Phase 44 §7). The program still
   compiles - so a name such as `"ps5"` keeps working - and a misspelling such as `"windwos"` is
   reported. Comparing `target.pointer_bits` with an integer has no such warning.

<a id="P33.13.6"></a>
6. **Where they are usable.** Wherever a compile-time constant is: type predicates, `const` initializers
   and Layer B computations (Phase 42 §14), the static `if` (Phase 03 §5.12) and the `build.tn` evaluator
   (Phase 44 §20.6). They may initialize ordinary values, because the constant folds.

<a id="P33.13.7"></a>
7. **Reserved.** `host.*` (the machine that runs the compiler) is reserved with the same names and is not
   defined. `target.has_feature(...)` is not defined: with `--target-cpu=native` the answer would vary by
   machine.

<a id="P33.13.8"></a>
8. **Conformance scenarios (to be written with the implementation).** `tests/target/target_facts_*.tn`
   under `//@ compile-flags: --target-triple=...` for a Windows, a Linux and a 32-bit triple; `target.os`
   of a triple the compiler does not know; the W4436 warning on `"windwos"`; the static `if` and an
   item-level `when` selecting by `target.os`.

