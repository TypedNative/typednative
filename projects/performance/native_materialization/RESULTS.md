# Native materialization → aggregate destinations: measured results

2026-11-28, Windows x86_64, LLVM O2, strict FP; SLP disabled by the normal
compiler. Same TN source and C oracle for each pair. Eight balanced ABBA/BAAB
blocks; old/new ratios use median time, favorable blocks have ratio >1.
These are descriptive microbenchmarks, not whole-program guarantees.

Pins: baseline `fff5b420`, stage5 `5c20131d`, rejected first `ed8d9c4c`, final
`70a37916`. Full hashes are in the delivery. Native compares baseline → final;
owners compare stage5 → final. I4 stays opt-in.

Counted preparation verifies named returns n×rounds allocations → 0 in GC/noGC.
Owners retain 2×n×rounds. noGC frees match TN allocations; GC explicit frees are
zero by policy. System setup buffers are separate. Timings use stock binaries.

Native timing uses n4097 ×32, checking all 69,683 input/output/tail fields after
the clock. Owner timing uses n257 ×16, allocation/drop and opaque consume inside
the clock, seven sampled values per visit. Separate owner functional runs check
all 504/2040 pad elements plus five payload/header values. Each cohort prepares
96 binaries, 384 functional executions and 96 balanced corruption rejections.

Named-return gains are 8.59–80.16×; owners 2.04–2.52×, all eight blocks favorable
for each of these eight comparisons. All four native_direct rows are A/A controls:
old/new linked .text is identical in eight O2 stock/counting pairs per cohort.
Their varying timings are not attributed to the optimizer.

Final debug compiler emission medians retain costs: named-return +5.37%,
owner_on +5.59%, integer +1.60%. Block directions are mixed; no stable release
compiler throughput result is established. Integer and owner_off LLVM modules
are identical after explicit CRLF normalization. Absolute CLI times changed
substantially between cohorts, including old arms: compare within each balanced
cohort, never infer a refinement gain from cross-cohort wall times.

The first candidate passed functional gates but owner4k regressed 4.51× GC /
6.29× noGC, blocking delivery. Actual optimized IR exposed caller-transfer
scalarization. The final compiler uses canonical-size memmove only for the
already proven completed I4 Move family. Both initial tables below are retained.

Each cohort has 384 native observations, 224 CLI observations and 14 warmups.
Raw manifests and records are in target/first, target/cli, target/delivery and
target/delivery_cli. Pins, source snapshots, exit logs and independent offline
audits are under reports/native-aggregate-54. report.py recomputes the tables.

[Method and replay](README.md) ·
[Compiler implementation and verification](../../../docs/status/native-materialization-aggregate-delivery.md).
No C/Rust ranking, ECS throughput, arbitrary native-layout or general owner
construction claim. PERF-OWNER-COPY-INDEX remains open.


## Final native timings

| Case | Old ms | New ms | Old/new | Favorable blocks | Block ratio range |
|---|---:|---:|---:|---:|---:|
| native_named / f32 / gc | 20.807 | 0.423 | 49.201 | 8/8 | 42.261–54.924 |
| native_named / f32 / no_gc | 3.733 | 0.434 | 8.594 | 8/8 | 7.720–11.345 |
| native_named / f64 / gc | 30.057 | 0.375 | 80.161 | 8/8 | 53.902–81.907 |
| native_named / f64 / no_gc | 4.119 | 0.377 | 10.925 | 8/8 | 8.747–15.167 |
| native_direct / f32 / gc | 0.436 | 0.429 | 1.016 | 6/8 | 0.948–1.130 |
| native_direct / f32 / no_gc | 0.431 | 0.427 | 1.008 | 6/8 | 0.842–1.175 |
| native_direct / f64 / gc | 0.541 | 0.535 | 1.011 | 4/8 | 0.764–1.573 |
| native_direct / f64 / no_gc | 0.571 | 0.522 | 1.094 | 6/8 | 0.830–2.091 |
| owner4k / u64 / gc | 2.248 | 1.100 | 2.044 | 8/8 | 1.385–3.471 |
| owner4k / u64 / no_gc | 2.154 | 0.918 | 2.345 | 8/8 | 1.965–3.734 |
| owner16k / u64 / gc | 10.410 | 5.025 | 2.072 | 8/8 | 1.716–2.948 |
| owner16k / u64 / no_gc | 8.298 | 3.287 | 2.525 | 8/8 | 1.923–3.164 |


## Final debug CLI emission

| Case | Old ms | New ms | Old/new | Favorable blocks | Block ratio range |
|---|---:|---:|---:|---:|---:|
| integer | 22.035 | 22.387 | 0.984 | 4/8 | 0.756–1.092 |
| native_named | 32.558 | 34.307 | 0.949 | 3/8 | 0.860–1.103 |
| native_direct | 36.668 | 36.770 | 0.997 | 4/8 | 0.823–1.755 |
| splat64 | 26.281 | 24.578 | 1.069 | 3/8 | 0.851–1.169 |
| chain64 | 142.236 | 137.325 | 1.036 | 4/8 | 0.872–1.808 |
| owner_off | 336.842 | 342.122 | 0.985 | 3/8 | 0.753–1.192 |
| owner_on | 342.223 | 361.339 | 0.947 | 4/8 | 0.840–1.369 |


## Initial native cohort: rejected

| Case | Old ms | New ms | Old/new | Favorable blocks | Block ratio range |
|---|---:|---:|---:|---:|---:|
| native_named / f32 / gc | 30.483 | 0.516 | 59.018 | 8/8 | 42.805–68.785 |
| native_named / f32 / no_gc | 6.536 | 0.556 | 11.754 | 8/8 | 10.320–12.930 |
| native_named / f64 / gc | 39.863 | 0.513 | 77.675 | 8/8 | 71.734–101.891 |
| native_named / f64 / no_gc | 6.177 | 0.493 | 12.517 | 8/8 | 9.450–14.246 |
| native_direct / f32 / gc | 0.520 | 0.576 | 0.903 | 1/8 | 0.482–1.244 |
| native_direct / f32 / no_gc | 0.511 | 0.518 | 0.987 | 3/8 | 0.906–1.205 |
| native_direct / f64 / gc | 0.434 | 0.503 | 0.862 | 3/8 | 0.752–1.042 |
| native_direct / f64 / no_gc | 0.507 | 0.490 | 1.035 | 4/8 | 0.877–1.273 |
| owner4k / u64 / gc | 2.379 | 10.728 | 0.222 | 0/8 | 0.177–0.250 |
| owner4k / u64 / no_gc | 1.597 | 10.043 | 0.159 | 0/8 | 0.137–0.202 |
| owner16k / u64 / gc | 12.008 | 11.350 | 1.058 | 6/8 | 0.974–1.190 |
| owner16k / u64 / no_gc | 11.247 | 10.153 | 1.108 | 8/8 | 1.001–1.198 |


## Initial debug CLI emission: retained costs

| Case | Old ms | New ms | Old/new | Favorable blocks | Block ratio range |
|---|---:|---:|---:|---:|---:|
| integer | 122.190 | 125.673 | 0.972 | 5/8 | 0.360–1.525 |
| native_named | 122.639 | 148.384 | 0.826 | 2/8 | 0.493–1.654 |
| native_direct | 150.578 | 180.250 | 0.835 | 3/8 | 0.573–1.167 |
| splat64 | 161.892 | 162.805 | 0.994 | 3/8 | 0.550–2.102 |
| chain64 | 229.957 | 273.817 | 0.840 | 2/8 | 0.711–1.401 |
| owner_off | 360.708 | 297.010 | 1.214 | 5/8 | 0.885–1.631 |
| owner_on | 532.029 | 533.931 | 0.996 | 4/8 | 0.795–1.232 |


## Independent verification

The separate artifact audit passes:382 frozen source inputs,96 binaries,
384 functional runs (34,020,704 field checks),96 corruption rejections,
384 timed samples/12 summaries and224 CLI samples/14 warmups/7 summaries.
All medians, balanced orders, counter domains, eight .text A/A pairs and CLI
controls are reconciled.24 raw and24 post-measurement optimized CFGs retain
opaque n/rounds loops and timed work. This is offline review of artifacts and
producer logs, not independent compiler/binary/timing execution. Full evidence:
reports/native-aggregate-54/independent_delivery_report.json. The initial report
is preserved separately. The reviewer found no material issue in code review.
