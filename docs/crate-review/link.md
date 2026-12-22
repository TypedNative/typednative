# Crate review — `link`

## 1. Scope and metrics

Line counts are physical non-empty lines (read in full; no build/test run, per review constraints).

| File | Lines | Role |
|---|---:|---|
| `crates/link/src/lib.rs` | 489 | `Target`, `target_args`, `validate_target_options` (E3301/E3302), `native_simd_lanes`, `output_path`, `build_c`, `build_llvm`, `run_executable`, `format_source`, 7 unit tests |
| `crates/link/src/cache.rs` | 186 | `cache_dir`/`workspace_root`, `key_prefix`, `unit_key`, `load`, `store`, `action_dir`, `session_path`, `incr_log`, 4 unit tests |
| **src total** | **675** | Matches the stated ~0.7k. |

**PROJECT_STRUCTURE.md accuracy:** the table row (`docs/PROJECT_STRUCTURE.md:67`) says the crate owns "clang/link/run helpers (`Target`, `target_args`, `build_c`, `build_llvm`, `run_executable`, `format_source`) + per-body codegen cache (`cache::{cache_dir, unit_key, load, store}` under `target/tn_incr/`, `TN_INCR_DIR` override)". Every named symbol exists with that spelling and that behaviour. Two omissions: the row does not mention `native_simd_lanes`, `validate_target_options`, `output_path`, `action_dir`, `session_path`, or the `TN_INCR_LOG` env var documented at `cache.rs:8-9`; and it does not mention that the "per-body" cache actually stores the *whole program's* generated source under every body key (see §4). The `driver` row's "No analysis, FS writes, or subprocesses except through library crates" is consistent with the code.

## 2. Responsibility and API surface

**Owns:** every filesystem write and every subprocess spawn on the link/run/format path (stated at `lib.rs:4-6`), and the incremental codegen cache under `<workspace>/target/tn_incr/`.

**Consumers:** `crates/driver/src/pipeline.rs` — `link::validate_target_options` (line 279), `link::Target::from_options` (287), `link::output_path` (1308, 1357, 1385), `link::build_c` (1315), `link::build_llvm` (1363), `link::run_executable` (1386), `link::format_source` (301), `link::cache::{key_prefix, unit_key, load, store}` (1261-1325), `link::cache::{action_dir, session_path}` (430, 503 / `session.rs:65,76`).

**Key public surface:** `Target::{new, from_options}` (`lib.rs:35-76`), `target_args` (`lib.rs:85`), `TargetError` + `validate_target_options` (`lib.rs:116-185`), `is_valid_target_name` (private, `lib.rs:190`), `native_simd_lanes` (`lib.rs:205`), `output_path` (`lib.rs:251`), `build_c`/`build_llvm`/`run_executable`/`format_source` (`lib.rs:276-383`); `cache::{cache_dir, key_prefix, unit_key, load, store, action_dir, session_path}` (`cache.rs:25-116`).

The crate is a leaf (depends only on `mir` for `BodyKey` and `std`) — no cycles, no layering violations.

## 3. Architecture and design assessment

**clang invocation.** `target_args` (`lib.rs:85-109`) emits `--target=<triple>`, `-march=<cpu>`, and one `-m<feat>`/`-mno-<feat>` per feature, deliberately passing the triple to the driver as well as embedding it in the IR so target selection cannot fall back to the host (`lib.rs:87-91`). `build_c` (line 276) and `build_llvm` (line 318) write the generated source into `target/tn_build/<stem>.{c,ll}` plus a shared `tn_runtime.c`, then invoke `clang -O<opt>` with the target args. `clang_failure` (`lib.rs:307-315`) preserves the base message and appends the linker's stderr tail, which is what makes Phase 49 §2.9 link-time E4904 diagnosable (the driver's `emit_link_error` greps the message for the imported symbol names at `pipeline.rs:70`). Both spawn sites use `Command::output()` and never a shell, so there is no injection surface through the arguments.

`validate_target_options` (`lib.rs:137-185`) is a deliberately syntactic gate with a documented rationale: it catches an explicitly empty `--target-cpu`, names with illegal characters, and contradictory `+f`/`-f` pairs, and explicitly delegates the semantic CPU/feature database to clang (`lib.rs:130-136`). That division of responsibility is stated and tested. The pipeline calls it before `Target::from_options` (`pipeline.rs:278-291`), so E3301/E3302 precede any work.

**`target_args` / target configuration.** The `features` field is a comma-joined `+feat,-feat` string produced by `from_options` and decoded by `target_args`, a documented encoding to keep `Target` a plain record (`lib.rs:10-13`). Round-tripping is unit-tested. One consequence worth noting: the encoding is lossy with respect to *repetition* (`+avx2,+avx2`), which `validate_target_options` accepts as benign (`lib.rs:171-173`) — correct, since two identical `-m` flags are idempotent.

**MSVC / lld linking on Windows.** There is no MSVC or lld handling in this crate at all: both backends always invoke `clang` (`lib.rs:283`, `334`) and rely on the installed clang to select its own linker and C runtime for the target triple. No `-fuse-ld=lld`, no `link.exe` fallback, no `/MT` vs `/MD` selection, no `.lib` import-library handling for `extern(C)` imports. On Windows, that means `x86_64-pc-windows-msvc` FFI linking is entirely delegated to whatever clang is on PATH and however it was configured; there is no repository-level control or test. This is a real gap for the v1 target profile that the spec names first (§3.8), and it is not recorded in the phase's §12.3 limitations table.

**The incremental cache.** Design intent (`cache.rs:1-14`): keys derive only from stable inputs — the `BodyKey` source path and substitution fingerprint, the file fingerprint, and the full backend target config + opt level, prepended by callers via `key_prefix`. Nothing nondeterministic (timestamps, PIDs, diagnostic text, `DefId`s, hash-map order) enters a key. `key_prefix` sorts the feature pairs so flag order cannot perturb keys (`cache.rs:64`), and `load`/`store` map every IO error to a miss/ignore (`cache.rs:82-97`), so the cache can never fail a build. `cache_dir` anchors to the workspace root by walking ancestors for a manifest declaring `[workspace]` (`cache.rs:34-53`) with a `TN_INCR_DIR` override that wins outright, and a `CACHE_TEST_LOCK` serializes the env-mutating tests. The environment-variable tests save and restore prior values (`cache.rs:166-196`), which is the correct pattern for `std::env` mutation.

**Key-soundness assessment against the documented layering rule 4** (`docs/PROJECT_STRUCTURE.md:94-97`: "Cache/fingerprint keys derive only from source bytes + stable def paths (`BodyKey.path`) + target config. Never diagnostic text, `DefId` integers, or hash-map iteration order"):
- Diagnostic text: not present. ✔
- `DefId` integers: not present — `BodyKey.path` is a *string* built from `def_path` (`crates/mir/src/lower.rs:4495-4505`), which is exactly the rule's intent. ✔
- Hash-map iteration order: `program_fingerprint` sorts its entries (`pipeline.rs:96-107`), so the fold is order-free. ✔
- Target config: `key_prefix` covers triple, cpu, the feature set (sorted), and opt level. ✔

The rule as written is satisfied; the defects below are *outside* the rule (compiler identity, path hygiene, and key-collision from the `::`→`__` rewrite), and the compiler-identity one in particular suggests the rule itself is under-specified.

## 4. Findings

`[P2]` **`unit_key` rewrites `::` to `__`, so two distinct `BodyKey` paths can collide on one cache key** — `crates/link/src/cache.rs:73-80`. `BodyKey.path` is built by `def_path` joining the lexical containment chain with `::` (`crates/mir/src/lower.rs:4495-4504`), so `a__b::c` and `a::b__c` both map to `a__b__c`. Both bodies then share one cache file. Today the collision is nearly harmless because the cached bytes are the *entire* generated program, identical for every key (see the next finding) — a duplicate key just reads the same bytes twice. But the module's stated contract is a *per-body* cache, and the moment per-body bytes are stored (the obvious next increment), this becomes a silent stale-object reuse between two unrelated functions. Fix: use a separator that cannot appear in a Rust/TypedNative identifier (for example replace `::` with `\x1f` or hash the path) or, better, hash `(path, substs_fp, fp)` into a single digest instead of string-mangling the path.

`[P2]` **The cache stores the whole program's generated source under every body key, so it is not actually per-body and writes N copies** — `crates/link/src/cache.rs:90-97` accepts whatever bytes the caller gives, and `crates/driver/src/pipeline.rs:1320-1326` builds `bytes = tag + codegen.source` once and then loops `for key in &cache_keys { link::cache::store(key, &bytes); }` (the same shape at `pipeline.rs:1373-1379` for LLVM). A program with 400 MIR bodies writes 400 copies of the same C source into `target/tn_incr/`. The hit side is also coarse: `all_hit` is only meaningful as "every body hit", which for a whole-program artifact is equivalent to "any body hit", so the per-body keying adds write amplification and no reuse granularity. Fix: store under one program-level key (e.g. the `program_fingerprint` + prefix) and keep `unit_key` for a future per-body object cache, or store per-body bytes.

`[P2]` **The cache key contains no compiler/backend identity, so a compiler change silently reuses stale generated code** — `crates/link/src/cache.rs:59-80`. `key_prefix` pins triple, cpu, features and opt level; `unit_key` pins the body path, substitution fingerprint and the *source* fingerprint. Nothing pins the code generator that produced the bytes. Concretely: fix a bug in `crates/codegen-c`, rebuild `tn`, and re-run the same `.tn` program — source bytes, target and opt level are unchanged, so `load` returns the pre-fix C source and `all_hit` is true, and `pipeline.rs:1312` skips the `clang` invocation entirely and re-executes the stale binary. The 49C Layer C cache does not have this hole because `CImportOptions::tool_identity` folds a versioned frontend identity into the key with an explicit bump obligation (`crates/build/src/cimport.rs:38-46`); the codegen cache has no equivalent. Note the documented layering rule 4 lists only "source bytes + stable def paths + target config", so the fix needs the rule amended to include the codegen identity, not just a code change. Fix: fold a codegen-version/identifier string (with the same bump obligation as `C_IMPORT_TOOL_IDENTITY`) into `key_prefix` or into a `codegen_version` parameter, and update PROJECT_STRUCTURE.md rule 4.

`[P2]` **`key_prefix` and `unit_key` interpolate raw CLI strings into a filesystem path used by `load`/`store` with no sanitization** — `crates/link/src/cache.rs:59-71` (triple and cpu are interpolated verbatim), `crates/link/src/cache.rs:73-80` (`body.path`), consumed at `crates/link/src/cache.rs:83` (`cache_dir().join(key)`) and `cache.rs:93` (`std::fs::write(dir.join(key), bytes)`). `opts.target_triple` comes straight from the CLI (`crates/driver/src/cli.rs:358,365`) and is never validated for the build path — `validate_target_options` is called with only `target_cpu` and `target_features` (`pipeline.rs:279`), and `Target::from_options` passes the triple through unchanged (`lib.rs:55-75`). A `--target-triple` containing `/` or `..` therefore produces a cache key with path separators, and `load`/`store` read and write outside `target/tn_incr/`. This is a sandbox/robustness defect rather than memory unsafety (the write content is the generated C source, not attacker bytes), but it lets CLI text control where the cache writes. Fix: sanitize the key to a conservative character set (or hex-encode every substituted field) before joining it onto the cache directory, and/or validate the triple against the same allow-list the FFI path uses.

`[P3]` **`all_hit` is initialized `true` and only falsified inside the body loop, so a program with zero MIR bodies treats any pre-existing output as fresh** — `crates/driver/src/pipeline.rs:1273-1279`, consumed at `pipeline.rs:1312` and `pipeline.rs:1361`. With an empty `cache_keys` the loop body never runs, `all_hit` stays `true`, and `fresh = all_hit && Path::new(&out).exists()` reuses an executable left over from a previous, different program that happened to share the output path. The fix belongs to the caller, but the cache contract is what makes it easy to get wrong: `load`'s `Option` result carries no "this key was never probed" state. Fix: initialize `all_hit = !cache_keys.is_empty()`.

`[P3]` **`native_simd_lanes`' second parameter actually carries the target triple, not features** — `crates/link/src/lib.rs:199-247`. The signature is `native_simd_lanes(cpu: &str, features: &str)` and the body immediately does `let triple = features.to_ascii_lowercase()` and matches `aarch64`/`arm`/`neon` in it. The crate documents why (the pre-move code keyed ARM detection off the triple and never consulted the feature list, `lib.rs:14-17`), but the name invites the exact mistake of passing `target.features`, which would yield 4 lanes for every x86 target and silently change vectorization width. Fix: rename the parameter to `triple` and add a doc example of the correct call.

`[P3]` **`build_c`/`build_llvm` derive the scratch path solely from the output stem, so same-stem outputs collide in `target/tn_build/`** — `crates/link/src/lib.rs:280-281` and `crates/link/src/lib.rs:328-331`. Two inputs whose stems match (e.g. `a/main.tn` and `b/main.tn` built with `-o out` in each, or two runs with different `-o` values that share a stem) write to the same `target/tn_build/<stem>.c`, and `build_llvm` additionally shares one `tn_runtime.c`. In a sequential build this only loses the previous artifact, but the cache-hit path at `pipeline.rs:1312` skips clang based on the executable's existence, so a stale scratch file can survive into a run that believes it is fresh. Fix: disambiguate the scratch stem with a short hash of the output path, or write under a per-output subdirectory.

`[P2]` **A program-cache hit executes whatever `<stem>.exe` the current directory holds, so two same-named programs can run each other** — `crates/driver/src/pipeline.rs` (`let fresh = cached && Path::new(&out).exists();`) with `out = link::output_path(opts.input, opts.output)` = `<input-stem>.exe` **relative to the current directory** (`lib.rs::output_path`). The cache key is a fingerprint of the *source files*, but the artifact it skips building is a path in the CWD that any other `tn run`/`tn build` of a same-named program overwrites. Reproduction (found while writing the A48-05 modules test): `tn run a/main.tn` (prints 1, caches key A, publishes `./main.exe`), `tn run b/main.tn` (prints 2, publishes `./main.exe`), `tn run a/main.tn` again — key A hits, `./main.exe` exists, so the compiler skips the link and executes **b's** binary, printing 2 for a's source. The same shape applies to two programs whose *contents* are identical but whose outputs differ, and to a stale executable left by a crashed run. Fix: make the reuse test compare the artifact with the cache entry (store the executable's own digest in the entry, or key the entry on the output path), or place the published executable under the per-program target directory instead of the CWD; `crates/driver/tests/modules.rs::run_tree` now runs each tree from its own directory to avoid tripping it.

## 5. Spec conformance

This crate is not governed by a `docs/plans/` phase document of its own; it implements Phase 33 (target features, E3301/E3302), Phase 34 (native SIMD lanes), Phase 07/08 (clang invocation), and the incremental-compilation work recorded in `docs/PROJECT_STRUCTURE.md` §"Layering rules" items 4 and 5.

| Source | Verdict |
|---|---|
| `docs/PROJECT_STRUCTURE.md` layering rule 4 (cache keys from source bytes + stable def paths + target config; never diagnostic text, `DefId` integers, or hash-map order) | Satisfied as written (`cache.rs:59-80`, `pipeline.rs:96-107`). Under-specified: the rule omits the codegen identity, which the findings above show is load-bearing (see `crates/build/src/cimport.rs:38-46` for the pattern the codegen cache lacks). |
| `docs/PROJECT_STRUCTURE.md` rule 5 (driver orchestrates; build/link/test logic belongs in the library crate that owns the domain) | Satisfied: the driver only calls `link::*` and maps error strings to diagnostics. |
| Phase 33 §7 (E3301/E3302) | Conformant; `validate_target_options` rejects the documented malformed set and delegates the semantic database to clang, as documented at `lib.rs:121-136`. |
| Phase 34 (native SIMD lane verdict table) | Conformant; `native_simd_lanes` reproduces the pre-move table (4/8/16, ARM→4, `native`→8) and is unit-tested. |
| Phase 49 §3.8 (two v1 target profiles) | Gap: nothing in this crate validates the triple against the two v1 profiles for the *build* path (only the FFI path does, via `ffi_c::resolve_target` / `ffi_gen::resolve_target`), and no MSVC/lld-specific linking exists. The spec's target-profile restriction is enforced for FFI boundaries only. |
| Phase 49 §2.9 (link-time E4904 needs the unresolved symbol names) | Conformant in support: `clang_failure` appends the linker's stderr so the driver can match imported symbol names (`pipeline.rs:70`). |
| Phase 44 (Layer C action cache location) | Conformant; `action_dir` owns only the workspace-relative location and `build` owns the entry format (`cache.rs:99-104`). |

No spec change is proposed; the MSVC/lld gap and the codegen-identity hole should be recorded (see §7).

## 6. Test coverage

**Unit tests in the crate:** 7 in `lib.rs` (lines 390-514) — `target_args` empty/flags round-trip, `native_simd_lanes` verdicts including ARM and `native`, `validate_target_options` accept set (including the deliberately-accepted bare/sign-less feature name and the same-sign repeat), reject sets for E3301 and E3302 including the conflicting-duplicate pair in both orders, `run_executable` missing binary, and both `format_source` modes (including a real in-place rewrite). 4 in `cache.rs` (lines 121-203) — store/load round-trip, `unit_key`/`key_prefix` separation by triple, opt level, cpu and feature sign plus order-independence, `TN_INCR_DIR` override honoured with no repo writes, and workspace-root discovery from a nested CWD. These are good, behaviour-focused tests with correct env/CWD restoration.

**No integration test exercises the cache end-to-end** — nothing in `crates/driver/tests/` drives `tn build`/`tn run` twice and asserts a cache hit or a miss on source/target/opt change. `crates/driver/tests/c_import.rs:41` isolates `TN_INCR_DIR` per test but only to protect the *49C* action cache; the per-body codegen cache is never exercised by an integration test (and `TN_INCR_LOG`, documented at `cache.rs:8-9`, has no consumer in any test).

**What has no test:**
- A stale-code-generator rebuild (the compiler-identity hole) — no test can currently detect it.
- A `--target-triple` containing path separators reaching `load`/`store`.
- Same-stem output collision in `target/tn_build/`.
- The zero-bodies `all_hit` path.
- Any Windows/MSVC-specific link path (there is no code to test).
- `output_path` (no unit test) and the `--target-feature` sign-less form through `target_args`.

## 7. Risks and technical debt

1. **Stale generated code across a compiler change (P2, §4).** No owner named in the docs. Trigger: any codegen-c/codegen-llvm behaviour change. The 49C cache already carries the pattern (`C_IMPORT_TOOL_IDENTITY` with a bump obligation); the codegen cache needs the same, plus a PROJECT_STRUCTURE.md rule-4 amendment.
2. **Whole-program bytes under N keys (P2, §4).** Owner `link`/`driver`. Trigger: a program large enough that the write amplification is visible.
3. **Path-hygiene of cache keys (P2, §4).** Owner `link`. No trigger needed — fix on principle.
4. **No MSVC/lld link strategy for the first-listed v1 target profile.** Owner `link`/Phase 49. Trigger: a Windows CI run of `import c` or an `extern(C)` import that needs a Windows-specific linker flag. Not recorded in §12.3.
5. **`::`→`__` collision (P2, §4)** — latent until per-body bytes are stored; owner `link`.
6. **`native_simd_lanes` parameter naming (P3, §4)** and the coarse `build_*` scratch naming (P3, §4): both are API-shape debt with a documented workaround rather than a defect today.

## 8. Recommendations

1. Fold a codegen identity string into the cache key (`key_prefix` signature or a new parameter), with the same "bump on observable output change" obligation `crates/build/src/cimport.rs:38-46` already documents, and amend PROJECT_STRUCTURE.md layering rule 4 to name it.
2. Sanitize/hex-encode the key components in `unit_key`/`key_prefix` so no substituted field can introduce a path separator or `..` (`cache.rs:59-80`).
3. Replace `body.path.replace("::", "__")` with a separator that cannot occur in an identifier, or hash the whole key material instead of string-mangling it (`cache.rs:76`).
4. Store one program-level cache entry (program fingerprint + prefix) rather than replicating the whole generated source under every body key (`pipeline.rs:1320-1326`, `1373-1379`); keep `unit_key` for the future per-body object cache.
5. Rename `native_simd_lanes`' second parameter to `triple` and disambiguate the `build_*` scratch stem by a hash of the output path.
6. Add one integration test that runs `tn build` twice and asserts a cache hit, then edits the source and asserts a miss — this is the only way the cache contract is actually pinned.
