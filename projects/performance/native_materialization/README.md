# Native materialization and bounded aggregate destinations

Same-source compiler comparisons for native named/direct returns (`mat4` f32/f64)
and owners containing two-level scalar arrays (about 4/16 KiB). LLVM only.

The native comparison is baseline → delivery; owner comparison is stage5 →
delivery, isolating the two changes. Original candidate and all unfavorable
observations remain under `target/first` and `target/cli`. The refined compiler
uses separate `target/delivery` and `target/delivery_cli` directories.

Preparation builds stock/counting profiles, O0/O2 and GC/noGC. An independent C
oracle checks every field, with balanced corruption controls. Stock native timing
checks every matrix field after the clock. Timed owners use sampled checks;
their separate functional runs check every array element. Counted binaries are
never used for timing. TN allocation/free counters exclude system setup buffers;
GC explicit-free zero does not mean a leak.

Commands below require the immutable pins recorded under
`reports/native-aggregate-54/`. Use fresh output directories: runners refuse to
overwrite prior observations. Run measurement serially without builds/tests.

```powershell
python projects/performance/native_materialization/delivery.py prepare projects/performance/native_materialization/target/delivery
python projects/performance/native_materialization/delivery.py prepare projects/performance/native_materialization/target/delivery_cli --cli
python projects/performance/native_materialization/delivery.py measure projects/performance/native_materialization/target/delivery
python projects/performance/native_materialization/delivery.py measure projects/performance/native_materialization/target/delivery_cli --cli
python projects/performance/native_materialization/report.py
```

Each cohort has 96 builds, 384 functional executions, 96 mutation rejections,
384 native timings and 224 CLI emission observations plus 14 warmups. Each
comparison uses eight ABBA/BAAB blocks. CLI pins are debug builds: costs are
reported without a release compiler throughput claim. Independent C is an oracle,
not a C/Rust competitive benchmark. No ECS application changes or speedup claim.

[Measured results](RESULTS.md) ·
[Compiler delivery and safety constraints](../../../docs/status/native-materialization-aggregate-delivery.md).
