# Experimental LLVM owner destinations

Same-compiler comparison of `TN_EXPERIMENTAL_OWNER_SLOTS=0` and `=1`.
The opt-in is default off and limited to x86_64 LLVM executable builds without
`-g`; unsupported families retain the original value ABI. Phase15rev9 defines
its fences. This measures return construction/copying; no allocator or I3 change.

```powershell
python projects/performance/owner_slots/run.py build --out projects/performance/owner_slots/target/new-run --compiler reports/owner-i4/tn-final.exe
python projects/performance/owner_slots/run.py measure --out projects/performance/owner_slots/target/new-run
```

Build requires clang and the native toolchain. Measurement requires the four
recorded correctness gates in reports/owner-i4. Use a fresh output directory.
Both modes use `--emit-mir` to take the same frontend path. Timed binaries have no
allocation-reader calls; counted runs are separate. Eight alternating ABBA/BAAB
blocks per group retain all outcomes. Policy0 calls the owner factory; policy1
constructs in source at the caller as a control. Size48 has no POD field and no
eligible specialization: its native .text is identical between modes.

The reused owner_copies/owner_isolation source, field oracle and support files
are pinned in each manifest. Functional cases force GC at threshold1, audit every
field and reject a checksum-preserving mutation. Timing disables the full field
audit but verifies the complete expected aggregate checksum. See [results](RESULTS.md).
