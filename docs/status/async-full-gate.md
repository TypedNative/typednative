# Async/await complete Windows gate after the Kaspersky folder update

Date: 2026-12-03. **Complete Windows gate:2865/2865 passed**,one existing ignored benchmark,1031.093s. Parent delivery: `0dbd88a3`. The user reported adding the TypedNative directory to Kaspersky and warned that temporary files outside that directory could still be blocked. This run configures the known build/test/tool temporary paths inside the repository, without changing security settings.

## Process-local directories

| Variable | Directory under TypedNative |
| --- | --- |
| TEMP, TMP, TMPDIR | target/async-await/post-kaspersky/temp |
| TN_TEST_SCRATCH | target/async-await/scratch |
| TN_RUNTIME_CACHE_DIR | target/async-await/native-cache |
| CARGO_TARGET_DIR | target/async-await/impl-build |
| TN_TLS_PROVIDER_DIR | target/async-await/implementation-source/third_party/tls |

The process environment is recorded in `target/async-await/post-kaspersky/environment.log`; the session helper is `environment.ps1` in that directory. Native Windows paths are retained for the scratch/temp variables because the Windows junction controls invoke cmd. Code that uses Rust temp_dir now inherits the relocated process temporary directory. Build-action hermetic environment forwarding includes TEMP/TMP/TMPDIR. Installed Rust/LLVM/Perl/JOM tools remain the existing installations; this is not a guarantee about every operating-system or third-party cache.

## Debugger fixture correction

The debugger executable runs again. The first focused execution passed10/11 and exposed a real E4721 in the previously unavailable range/interface fixture. Its Speak.say slot lacked the explicit effect ceiling required by Phase47 revision83 section15.1 (introduced at revision82). A diagnostic-only replay records that error in `debug-red.log/.exit`.

The fixture now declares the pure slot inline as `@effect_ceiling("none") function say(...)`, preserving every source line used by the LLDB breakpoint. The Cat implementation only reads its scalar field. All debugger variable/type/source-line assertions remain intact; the build assertion now includes stderr on failure. `debug-green.log/.exit`:11/11 passed, including real LLDB execution,1.54s. Formatter check passes. This is a fixture migration under the adopted contract, not a compiler/runtime/library/specification change.

## Frozen gate input

Frozen compiler `target/async-await/post-kaspersky/tn.exe` SHA256 `20087b101dc4ebd0739837b014b32a02baff8bd53d5e096975cd4833fc77df7d`;7071-input manifest `inputs.json` SHA256 `63542e6739307252a16183144438c268a35ac8455687c7fe8b10045c09824ff4`. Compared with the previous post-cleanup snapshot f9c1d6ce, only crates/driver/tests/debug_symbols.rs changes. Compiler/runtime/library and probe inputs are unchanged. Existing Linux O0/O2 GC/no-GC and ECS evidence remains historical evidence for the same product source; no fresh Linux Rust-workspace or benchmark run is claimed here.

Full command, without a filter: `cargo nextest run --workspace --no-fail-fast`, using the isolated source and prepared Perl/JOM TLS provider. `nextest-full.log/.exit`:2865/2865 passed,one existing ignored benchmark,1031.093s,exit0. Public TLS21/21 and debugger11/11 pass in the same complete execution; native async/TLS/provider/metrics and every corpus sweep pass. Ledger OPEN6/DRIFT0/REGRESSION0/ok245,exit0; audit0. Workspace build (including frozen C), all-target check, clippy all-features with warnings denied, formatter and doctests pass after that run. Earlier failures, filtered passes, baseline region-string corruption and the independent-review tool failure remain in the parent delivery records.


Phase47 revision83 and Phase50 revision118 remain Partial; the full-gate blocker is closed, while previously documented known defects and the unavailable independent review are not relabeled as fixed. The follow-up commit is explicitly part of the requested async delivery; its resulting hash is reported in chat, without push.
