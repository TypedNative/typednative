# Effects, bounds and helper-loop measurements

2026-11-28; baseline33a61363 versus candidatefff5b420. Same TN sources;
O2 emitted executables, independent C full-field oracle. Eight balanced
ABBA/BAAB blocks,16 observations per arm per case. Ratio = old time/new time;
greater than1 is favorable. Warmups/setup/reference/audit are not timed.

Preparation:64 builds,272 functional cases,64 mutation rejections.
Native:1024 checked observations. CLI:192 observations plus12 warmups.

**Interpretation:** rw/views have byte-identical linked `.text` in all eight
O2 old/new pairs. Their measured differences are A/A variation; no runtime
gain or regression is attributed to the eliminated raw checks. Static and
large dynamic helper cases gain; short and overlap fallback cases retain
losses. Bounds and dynamic experiments stay opt-in. No ECS or C/Rust ranking.

| Type | Family | Memory | n | Overlap | Old/new | Favorable blocks | Block range |
|---|---|---|---:|---:|---:|---:|---:|
| f32 | rw | gc | 4097 | 0 | 1.0031 | 5/8 | 0.9488–1.4364 |
| f32 | views | gc | 4097 | 0 | 0.9981 | 4/8 | 0.8766–1.0661 |
| f32 | static | gc | 4097 | 0 | 3.6477 | 8/8 | 2.7273–4.3036 |
| f32 | dynamic | gc | 0 | 0 | 0.9907 | 5/8 | 0.8966–1.2520 |
| f32 | dynamic | gc | 1 | 0 | 0.9862 | 4/8 | 0.7668–1.3095 |
| f32 | dynamic | gc | 17 | 0 | 0.7274 | 0/8 | 0.5607–0.7688 |
| f32 | dynamic | gc | 4097 | 0 | 4.0284 | 8/8 | 3.3569–4.5843 |
| f32 | dynamic | gc | 65 | 1 | 0.8610 | 1/8 | 0.7757–1.1655 |
| f32 | rw | no_gc | 4097 | 0 | 1.0096 | 4/8 | 0.9355–1.4797 |
| f32 | views | no_gc | 4097 | 0 | 0.9579 | 2/8 | 0.6610–1.1231 |
| f32 | static | no_gc | 4097 | 0 | 2.4144 | 8/8 | 2.1209–4.5512 |
| f32 | dynamic | no_gc | 0 | 0 | 1.0214 | 6/8 | 0.8828–1.1380 |
| f32 | dynamic | no_gc | 1 | 0 | 1.0003 | 3/8 | 0.8601–1.1967 |
| f32 | dynamic | no_gc | 17 | 0 | 0.7315 | 0/8 | 0.5880–0.7660 |
| f32 | dynamic | no_gc | 4097 | 0 | 4.0175 | 8/8 | 2.5113–4.3136 |
| f32 | dynamic | no_gc | 65 | 1 | 0.8499 | 0/8 | 0.7904–0.8944 |
| f64 | rw | gc | 4097 | 0 | 1.0867 | 6/8 | 0.6097–2.1910 |
| f64 | views | gc | 4097 | 0 | 0.9732 | 2/8 | 0.6323–1.1265 |
| f64 | static | gc | 4097 | 0 | 1.5627 | 8/8 | 1.1970–1.9190 |
| f64 | dynamic | gc | 0 | 0 | 1.0158 | 6/8 | 0.9816–1.0908 |
| f64 | dynamic | gc | 1 | 0 | 1.0042 | 6/8 | 0.8090–1.2218 |
| f64 | dynamic | gc | 17 | 0 | 0.7068 | 1/8 | 0.6684–1.0645 |
| f64 | dynamic | gc | 4097 | 0 | 2.0650 | 8/8 | 1.8908–2.9472 |
| f64 | dynamic | gc | 65 | 1 | 0.8268 | 0/8 | 0.7309–0.8985 |
| f64 | rw | no_gc | 4097 | 0 | 0.9974 | 4/8 | 0.6421–1.3065 |
| f64 | views | no_gc | 4097 | 0 | 0.9983 | 4/8 | 0.6620–1.1418 |
| f64 | static | no_gc | 4097 | 0 | 1.7108 | 8/8 | 1.5278–1.8847 |
| f64 | dynamic | no_gc | 0 | 0 | 1.1900 | 7/8 | 0.9633–1.3115 |
| f64 | dynamic | no_gc | 1 | 0 | 0.9177 | 2/8 | 0.6261–1.2433 |
| f64 | dynamic | no_gc | 17 | 0 | 0.7017 | 0/8 | 0.5032–0.8700 |
| f64 | dynamic | no_gc | 4097 | 0 | 1.7749 | 8/8 | 1.3321–2.4609 |
| f64 | dynamic | no_gc | 65 | 1 | 0.8358 | 0/8 | 0.7490–0.8390 |

## Separate compiler emission cost

Both compiler pins are debug builds; these are not release-compiler
throughput numbers. CLI check emits MIR/LLVM without linking or running
the application. Costs are retained, including unchanged-module controls.
Default-off experiments are not promoted. The bounded static permission
trades measured compile cost for native gains on its admitted family.

| Case | Old ms | New ms | New time delta | Faster blocks |
|---|---:|---:|---:|---:|
| control | 18.823 | 19.154 | +1.75% | 5/8 |
| views | 26.835 | 27.476 | +2.39% | 4/8 |
| static | 47.686 | 49.918 | +4.68% | 2/8 |
| dynamic_off | 24.109 | 23.767 | -1.42% | 4/8 |
| dynamic_on | 23.810 | 23.996 | +0.78% | 5/8 |
| chain64 | 42.400 | 44.257 | +4.38% | 1/8 |

Control, dynamic_off and chain64 have exactly identical emitted LLVM
modules across every old/new observation after explicit CRLF normalization.
Static optimized CFG inspection retains vector work inside the timed
round loop; some scalar tail work is legally hoisted. Field oracles alone
do not establish repetition counts. Whole-PE packed opcode counts are
excluded because support/runtime code also contains packed arithmetic.

Raw manifests/logs/samples: `target/first` and `target/cli`.
Independent artifact verification: `reports/effects-bounds-loops/independent_report.json`
at the repository root; this verifies recorded artifacts, not a separate
execution. Compiler/source/oracle hashes and all original failures remain.

See [delivery](../../../docs/status/effects-bounds-loops-delivery.md).
