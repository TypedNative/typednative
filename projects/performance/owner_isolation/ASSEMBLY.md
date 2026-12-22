# Original owner-return assembly inspection

The saved candidate has a smaller, different factory, but the fill control has
identical machine bytes. This inspection **does not attribute the previous no-GC
slowdown**. It establishes concrete code and address changes for the parent's
isolation experiment. No benchmark executable was executed and no timings were
collected.

## Reproduction and artifact correspondence

Run from the repository root, choosing a **new** output directory:

```powershell
python projects/performance/owner_isolation/inspect.py --out reports/owner-isolation/assembly/replay
```

The completed evidence is in
[`reports/owner-isolation/assembly/original-final/`](../../../reports/owner-isolation/assembly/original-final/).
`commands.json` records all 29 commands, their exits, logs and working directory;
`inputs.json` and `outputs.json` record SHA-256 hashes. The script checks the
selected inputs against each original manifest, then rechecks their hashes at
the end. It refuses to reuse an output directory. It uses Python's standard
library and `C:/llvm/bin/{clang,llvm-objdump,llvm-readobj}.exe` only.

Inputs are the original `owner_returns/target/{baseline_v2,candidate_v2}` stock
LLVM, fixtures, runtime objects, support objects and executables. No compiler
builds, compiler source edits, variant generation or harness work are included.
The compiler provenance recorded in the manifests is:

| Snapshot | Compiler SHA-256 |
| --- | --- |
| baseline | `3a7f6206914f999cc9c730c05c7fcdbe1d2c109bf389797fab8882939e79dce0` |
| candidate | `6b5acb60602563014cf0257d18f2170488fa2e3727335e002db8af908b66a85d` |

The installed clang exactly matches the saved version: LLVM 22.1.0,
`4434dabb69916856b824f68a64b029c67175e532`, Windows MSVC target. The relevant
source rule is `crates/link/src/lib.rs::build_llvm_kind`: LLVM input first,
runtime object second, `-Wno-override-module -O2 -ffp-contract=off
-fno-slp-vectorize`, support object, output. There is no native CPU flag, fast
math or disabled loop vectorizer. Phase 15 revision 8 is the bounded owner
placement experiment; Phase 16 owns the drop rules. This report changes neither.

For each of four inputs (baseline/candidate × GC/no-GC), the script separately:

1. Compiles original LLVM with the exact flags to optimized LLVM (`-S
   -emit-llvm`) and to a COFF machine object (`-c`). The object is compiled from
   the original LLVM, **not** by optimizing the emitted optimized LLVM again.
2. Saves object disassembly with relocations, symbols, CodeView and unwind data.
3. Relinks that object with the saved runtime and support in the original order,
   adding only a linker map request. Saves disassembly of the original executable.
4. Compares original/relinked `.text` raw SHA-256, RVA, virtual size, raw size and
   file offset; compares complete images after zeroing **only** the four-byte PE
   COFF timestamp. All four `.text` comparisons and all four normalized complete
   image comparisons are equal. Thus the reconstructed maps describe the saved
   executable layout, not merely a plausible new layout.

| Saved executable | `.text` virtual bytes | `.text` SHA-256 (raw section including padding) |
| --- | ---: | --- |
| baseline GC | 167182 | `fe49d523b52bb4698a576c416540a4a05fe8d79bb1cd2f2ebf49f3ab46413366` |
| candidate GC | 167134 | `140398a65b682b987fdddb98699c638ec33fac2379deb91ee299258b79dee148` |
| baseline no-GC | 156270 | `c4ede47c3ac99c41a242e5e5008197226753d1ce601b62f7dafc815675a5d06c` |
| candidate no-GC | 156222 | `a0bcc558fff919a5ebcdf13a6bed6253e4ce87daac4e6689a5da8161174f734f` |

GC `.text` raw size is 167424 bytes; no-GC raw size is 156672. Both start at
RVA `0x1000`, file offset `0x400`. The different raw hashes above are real
baseline/candidate code/layout differences; timestamp normalization does not
erase them.

Saved runtime and support **raw object hashes differ** between snapshots, but
each pair is byte-identical after zeroing only its four-byte COFF object timestamp
at offset 4. `comparisons.json` records the normalized hashes. Thus a runtime or
helper code change is excluded for these saved input pairs.

## Function results after optimization

Debug metadata maps source names to `tn_f142` (factory), `tn_f143` (fill),
`tn_f145` (independent), `tn_f146` (language main). The C entry `main` is separate.
All four source functions remain out of line. Factory is called by independent
and main; fill by main; independent by main; language main by the C entry.
`with_capacity`, much of `push`, and `audit` have inlined bodies; the push fallback
`tn_f403_15` remains a call. There is no new factory inlining into the timed main.

Code lengths come from CodeView `GlobalProcIdSym.CodeSize`, excluding subsequent
alignment padding, with an assertion that disassembled byte counts agree.
These `nounwind` functions have no unwind entries. Stack reservations and saved
register bytes come from CodeView `FrameProcSym`, cross-checked against the
machine prologues; they are **not** inferred from absent unwind records.

The values below are identical between GC and no-GC for each snapshot:

| Source function | Code bytes baseline → candidate | `sub rsp` bytes | Pushed GPR bytes | Total stack delta excluding return address |
| --- | ---: | ---: | ---: | ---: |
| factory | 542 → 488 | 80 → 96 | 56 → 56 | 136 → 152 |
| fill | 315 → 315 | 40 → 40 | 48 → 48 | 88 → 88 |
| independent | 395 → 395 | 200 → 200 | 64 → 64 | 264 → 264 |
| main | 1389 → 1389 | 280 → 280 | 64 → 64 | 344 → 344 |

Factory's original LLVM has a pointer slot for its Array header in baseline and
an inline Array alloca in candidate. The optimized baseline retains
`tn_alloc(40,8)` and a corresponding `tn_dealloc` call for the temporary header.
Candidate removes both. Both still allocate row storage through the saved
allocator interface; this is not caller destination construction or an ABI
change. The hidden return pointer is still passed in RCX in machine code.

Concrete no-GC object offsets (add `0x140001000` for saved executable VAs):

- Baseline factory allocates the 40-byte header at call offset `0x1f2`, saves
  XMM6/XMM7, and releases the header at call offset `0x3a2` before copying its
  fields to the return destination. Candidate has no corresponding calls or
  XMM6/XMM7 save/restore. Its header occupies stack offsets `rsp+0x38` through
  `rsp+0x58`.
- Baseline's inline push path loads length from `[rdi+8]` at `0x30a`, compares
  capacity, writes the row, reloads length at `0x333`, increments, tests overflow
  and stores it. Candidate loads length from `[rsp+0x40]` at `0x321`, compares
  `[rsp+0x48]`, branches to its write path at `0x2b0`, then increments the existing
  RCX at `0x2d8` and stores it at `0x2db`. Its write path uses R11 as the scaled
  index. Both loops remain scalar with checked row-field arithmetic. These are
  real dependency, register and branch changes, not evidence of their cycle cost.
- Factory shrinks by 54 bytes, but alignment padding makes the next function
  start only 48 bytes earlier. Its entry stays fixed at RVA `0x11c0`.

`fill`, `independent`, and `main` have identical unrelocated object code hashes
**and identical relocation offsets/targets** between baseline and candidate.
Independent's optimized LLVM is also identical after removing debug records.
Fill/main canonical diffs contain only renumbered `!llvm.loop` references; full
optimized modules retain their metadata definitions for review. No claim here
depends on treating arbitrary metadata changes as semantically irrelevant.

## Actual executable layout and limits of attribution

The following mapped VAs are proven to correspond to the saved no-GC executables
by the relink comparison:

| Symbol | Baseline VA | Candidate VA |
| --- | --- | --- |
| factory | `0x1400011c0` | `0x1400011c0` |
| fill | `0x1400013e0` | `0x1400013b0` |
| independent | `0x140001560` | `0x140001530` |
| language main | `0x1400016f0` | `0x1400016c0` |
| push fallback | `0x140002290` | `0x140002260` |
| C entry main | `0x140002790` | `0x140002760` |
| tn_alloc | `0x14000ab90` | `0x14000ab60` |
| tn_dealloc | `0x14000acb0` | `0x14000ac80` |
| or_now | `0x14000b470` | `0x14000b440` |

Fill's 315 actual executable bytes match despite its changed address. Independent
and main's actual bytes differ after linking even though their object bytes and
relocations match: relocation displacements change. Do not call those executable
ranges byte-identical, or infer an identical layout from their identical object
assembly. All four inspected functions have matching GC/no-GC **object** bytes
within each compiler snapshot; the linked runtime and executable are different
between those memory modes.

The factory changes are relevant to the factory policy. They cannot directly
explain the control's fill loop slowing down through changed fill instructions.
The observed 48-byte address shifts and changed displacements are concrete
layout differences that the parent's isolated experiment can control. There is
no measurement here of instruction-cache misses, branch behavior, frequency,
allocator latency or cycle cost. A layout effect, environmental effect or any
other cause remains **unattributed**; this report makes no noise diagnosis or
throughput/integration recommendation.

Validation was limited to the 29 tool commands, manifest/hash checks, per-function
byte-length assertions, four relinks and independent evidence checks. No full
gates, gap sweep, commit or native benchmark run was requested or performed.
Earlier new output directories are retained: `original-v1` was the initial
correspondence inspection; `original-v2` stopped at a byte-parser assertion on a
10-byte `movabs` with no padding before its tab. The parser now handles it and
asserts all 16 function lengths. `original-v3` added CodeView measurements;
`original-final` is the authoritative complete evidence set.

## Parent's four-variant stock matrix

The follow-up reads the supplied `target/batch2/manifest.json` and verifies only
its eight `kind=stock` bins. Reproduce with a fresh output directory:

```powershell
python projects/performance/owner_isolation/inspect.py --manifest projects/performance/owner_isolation/target/batch2/manifest.json --out reports/owner-isolation/assembly/batch2-replay
```

Evidence is in [`assembly/batch2-stock/`](../../../reports/owner-isolation/assembly/batch2-stock/):
32 successful compile/inspection commands, input/output hashes, full optimized
LLVM and object disassembly, and extracted factory/main/fill/audit bodies.
`pairs.json` confirms all three comparisons below for each pair in both modes:

| Pair | Saved `.text` bytes and layout | Complete images after COFF timestamp normalization | Four optimized object functions, lengths, frames and relocations |
| --- | --- | --- | --- |
| none / drop | identical | identical | identical |
| owner / both | identical | identical | identical |

Thus the drop fix has no machine-code effect on these stock binaries, including
their controls. This is limited to the supplied fixture: it does not establish
equivalence for arbitrary return/drop programs. Historical endpoint parity is
the parent's separate work and is not asserted from these matrix results.

The exact earlier script versions are retained as report artifacts:
`assembly/inspect-original-final.py` matches the script hash in the original
inspection's `inputs.json`; `assembly/inspect-batch2-stock.py` matches the matrix
inspection's script hash. Later CLI additions change the working script's hash,
not the previously inspected inputs. Previous output/hash manifests remain
unchanged.

## Diagnostic 48-byte layout replay

**Compile/link work is complete. No benchmark execution was performed.** The
approved diagnostic artifact is
[`layout48/candidate-no_gc-pad48.exe`](../../../reports/owner-isolation/assembly/layout48/candidate-no_gc-pad48.exe),
with [`manifest.json`](../../../reports/owner-isolation/assembly/layout48/manifest.json),
`outputs.json`, seven successful command logs, object disassembly and linker maps
beside it. Reproduce into a new output directory:

```powershell
python projects/performance/owner_isolation/inspect.py --layout48 --out reports/owner-isolation/assembly/layout48-replay
```

The input is the **original** candidate no-GC LLVM and its saved runtime/helper,
not the parent's new matrix source. The script emits `.s` using the original
exact flags. A naive textual assembly roundtrip failed: standalone assembly used
different NOP encodings and emitted an extra REX prefix for two extended-register
`rex64 jmpq` instructions. That rejected experiment is retained separately in
`assembly/layout48-rejected-v1/` and is not the approved diagnostic binary.

The passing roundtrip uses clang's installed `-cc1as` with `+fast-15bytenop` to
match the direct backend's NOP policy, and spells the two original three-byte
jumps explicitly as `.byte 0x49,0xff,0xe2` (R10) and `.byte 0x49,0xff,0xe1` (R9).
Both roundtrip and padded assembly receive these same serialization adjustments.
The untouched emitted assembly is also saved. These adjustments are accepted
because the unpadded rebuilt executable matches the saved original's **complete
image after zeroing only the COFF timestamp**, including exact `.text` bytes and
layout. Thus they introduce no change in the executed original instructions.

The padded `.s` adds exactly `.space 48,0x90` immediately before fill's existing
`.p2align 4`, at object `.text` offset `0x3a8`. The proof asserts:

- All 48 inserted bytes are `0x90`. Removing them recovers the unpadded object's
  entire `.text` byte for byte, including every function and existing padding.
- Every `.text` relocation has the same target and kind, with only its record
  address shifted by 48 where appropriate. This proves all object function
  bytes and relocation targets are preserved; linked displacements may change.
- Fill is restored to `0x1400013e0`, independent to `0x140001560`, language main
  to `0x1400016f0`, and `or_now` to `0x14000b470`, exactly the original baseline
  VAs. Comparison of **all shared linker map symbols** has zero address mismatches
  with the baseline. Factory retains its candidate code and VA `0x1400011c0`.

The padded executable's `.text` virtual size is 156270 bytes (the baseline
size); its raw size is 156672 and raw SHA-256 is
`c6aa7d4fbbf8d7ff4d057fcb7b92c3c2aa6c917c568eab5234d56ec2e1d55ae9`.
This does **not** make its factory code baseline code, or claim equality of
baseline/padded executable bytes. Linker-derived addresses in data and unwind
sections also change as required; only-padding refers to machine code modulo
the explicitly checked relocation/address shifts, not to every byte of the PE.
This artifact is a bounded diagnostic for the parent's paired measurement,
not a production padding fix or a compiler policy recommendation.
