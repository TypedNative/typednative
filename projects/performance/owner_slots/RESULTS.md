# Owner destination LLVM results

2026-11-27; parent aa682e11; uncommitted experimental implementation.
Compiler SHA256: `25004d886e8b242728213ee9b6a99fa7568212a5c5a76695ebd44e2842ddd51c`. Same immutable compiler for both modes;
these results do not compare different source checkouts.

**Recommendation: retain opt-in; no default promotion.** The 4/16KiB factory
families improve consistently, while small owners and controls remain mixed.
There is no new heap allocation saving: counted variants allocate3 times per3
frames, including n0; noGC frees3, GC explicit frees0 in both modes. I3 remains
conditional on alias proof. These are owner-copy microbenchmarks, not new ECS,
C, Rust or Zig performance measurements.

40 binaries, 240 functional executions and40 mutation rejections precede
1280 serial stock timing samples. Five nominal owner sizes48/128/512/4096/16384,
GC/noGC, payload n1/17, factory/inline policies, eight balanced blocks each.
12000 frames per timing invocation; no allocator-counter reads inside stock.
Both modes use the legacy frontend (`--emit-mir`); this isolates native output
rather than frontend selection. The specialization changes calling convention,
POD destination construction and optimizer opportunities together; this study
is not an isolated attribution to one instruction or to ABI alone.

Factory ratio baseline/experimental ranges by size across n/memory:
48:0.933–1.012 (ineligible);128:0.966–1.060;512:1.087–1.228;
4096:1.156–1.212;16384:1.180–1.232. All4/16KiB factory groups favor the
experiment in8/8blocks. Inline controls range0.880–1.105 overall; the unchanged
48byte native control ranges0.933–1.105. These variations limit small-case
conclusions; retain the negative observations. Do not subtract controls as if
they establish an exact correction. Reduced callee POD/returned allocas are
asserted in raw IR tests; optimized stack traffic may differ with inlining.

All40 rows follow. Ratio>1 favors experimental; block range uses per-block
medians. Times are milliseconds per12000-frame batch. P0=factory, P1=inline.

| bytes | memory | n | policy | baseline ms | experiment ms | ratio | block min–max | favorable /8 |
|---:|---|---:|---:|---:|---:|---:|---|---:|
| 48 | gc | 1 | 0 | 0.5521 | 0.5454 | 1.0122 | 0.9112–1.3880 | 5 |
| 48 | gc | 1 | 1 | 0.5122 | 0.5298 | 0.9669 | 0.8536–1.0164 | 2 |
| 48 | gc | 17 | 0 | 2.0271 | 2.0819 | 0.9737 | 0.8997–1.3079 | 4 |
| 48 | gc | 17 | 1 | 2.0745 | 2.0465 | 1.0137 | 0.8168–1.1337 | 5 |
| 48 | no_gc | 1 | 0 | 0.3605 | 0.3567 | 1.0108 | 0.9216–1.2075 | 4 |
| 48 | no_gc | 1 | 1 | 0.3433 | 0.3493 | 0.9828 | 0.7930–1.1768 | 3 |
| 48 | no_gc | 17 | 0 | 0.6812 | 0.7304 | 0.9326 | 0.6423–1.2761 | 2 |
| 48 | no_gc | 17 | 1 | 0.7328 | 0.6633 | 1.1047 | 0.7856–1.5935 | 5 |
| 128 | gc | 1 | 0 | 0.6087 | 0.5747 | 1.0591 | 0.7681–2.0705 | 6 |
| 128 | gc | 1 | 1 | 0.5433 | 0.5325 | 1.0203 | 0.9908–1.2538 | 6 |
| 128 | gc | 17 | 0 | 2.0913 | 2.0592 | 1.0156 | 0.9485–1.0503 | 5 |
| 128 | gc | 17 | 1 | 1.9880 | 1.9813 | 1.0034 | 0.9397–1.3773 | 7 |
| 128 | no_gc | 1 | 0 | 0.4620 | 0.4360 | 1.0598 | 0.7045–1.5751 | 7 |
| 128 | no_gc | 1 | 1 | 0.3764 | 0.3775 | 0.9971 | 0.8735–1.2157 | 4 |
| 128 | no_gc | 17 | 0 | 0.8071 | 0.8352 | 0.9664 | 0.8047–1.3004 | 5 |
| 128 | no_gc | 17 | 1 | 0.7637 | 0.8674 | 0.8804 | 0.7214–1.2321 | 1 |
| 512 | gc | 1 | 0 | 1.3520 | 1.2438 | 1.0870 | 0.8575–1.2679 | 5 |
| 512 | gc | 1 | 1 | 0.9748 | 1.0035 | 0.9714 | 0.9197–1.0945 | 3 |
| 512 | gc | 17 | 0 | 2.8643 | 2.5765 | 1.1117 | 0.9768–1.1730 | 6 |
| 512 | gc | 17 | 1 | 2.7480 | 2.7058 | 1.0156 | 0.8860–1.1991 | 4 |
| 512 | no_gc | 1 | 0 | 1.0242 | 0.8339 | 1.2281 | 1.1264–1.5172 | 8 |
| 512 | no_gc | 1 | 1 | 0.7405 | 0.7673 | 0.9650 | 0.9128–1.1879 | 3 |
| 512 | no_gc | 17 | 0 | 1.2686 | 1.1426 | 1.1102 | 0.9936–1.3893 | 7 |
| 512 | no_gc | 17 | 1 | 1.1305 | 1.0577 | 1.0688 | 0.9626–1.3499 | 6 |
| 4096 | gc | 1 | 0 | 9.7352 | 8.1898 | 1.1887 | 1.0756–1.3665 | 8 |
| 4096 | gc | 1 | 1 | 7.8517 | 8.0697 | 0.9730 | 0.9277–1.0223 | 2 |
| 4096 | gc | 17 | 0 | 11.2021 | 9.6895 | 1.1561 | 1.1099–1.2683 | 8 |
| 4096 | gc | 17 | 1 | 9.4039 | 9.5876 | 0.9808 | 0.9571–1.0454 | 3 |
| 4096 | no_gc | 1 | 0 | 9.2948 | 7.6669 | 1.2123 | 1.1420–1.2729 | 8 |
| 4096 | no_gc | 1 | 1 | 8.1540 | 8.0843 | 1.0086 | 0.9261–1.0744 | 4 |
| 4096 | no_gc | 17 | 0 | 10.5237 | 8.7341 | 1.2049 | 1.0065–1.2916 | 8 |
| 4096 | no_gc | 17 | 1 | 8.0607 | 7.9680 | 1.0116 | 0.9698–1.1044 | 5 |
| 16384 | gc | 1 | 0 | 46.3431 | 38.7311 | 1.1965 | 1.1314–1.2203 | 8 |
| 16384 | gc | 1 | 1 | 40.1942 | 40.0617 | 1.0033 | 0.9625–1.0917 | 4 |
| 16384 | gc | 17 | 0 | 49.7725 | 41.7331 | 1.1926 | 1.0840–1.2804 | 8 |
| 16384 | gc | 17 | 1 | 42.5008 | 43.4605 | 0.9779 | 0.8843–1.0149 | 4 |
| 16384 | no_gc | 1 | 0 | 47.0583 | 38.1882 | 1.2323 | 1.1760–1.3121 | 8 |
| 16384 | no_gc | 1 | 1 | 39.7831 | 40.0502 | 0.9933 | 0.8883–1.0173 | 3 |
| 16384 | no_gc | 17 | 0 | 47.4893 | 40.2347 | 1.1803 | 1.0930–1.2602 | 8 |
| 16384 | no_gc | 17 | 1 | 39.9153 | 39.8314 | 1.0021 | 0.8852–1.0436 | 5 |

Raw manifest, samples, all functional/timing/mutation logs and summary:
`target/final2/`. Parent independently reloaded109 hashes, raw stdout/exit
markers, all checksums, block orders/counts and all40 summary rows; no mismatch
(`reports/owner-i4/independent-data-verification.log`). Input hashes cover the
compiler, generators, C support, emitted IR and native executables. No-POD48
native .text equality is required for GC/noGC stock/counted builds.

Correctness gates before timing: workspace nextest2345/2345, experimental corpus
2302/2302, both-mode ledger OPEN3/DRIFT0/REGRESSION0/ok208. Full details are in
`docs/status/owner-i4-llvm.md`; logs under `reports/owner-i4/`.

Failure history is retained: target/final1 stopped before timing because the
new harness incorrectly expected0 allocations at n0. The existing reference
harness already requires3. Correcting that assertion to3 changed no compiler
or benchmark source semantics; final2 was rebuilt afresh. No failed sample was
removed from the completed final2 study.


Follow-up on the real ECS: zero eligible specialized calls and identical native
code/data; no I4 gain is established. See [ECS study](../ecs_churn/OWNER_SLOTS.md).
The POD microbenchmark gains above must not be presented as ECS speedups.
