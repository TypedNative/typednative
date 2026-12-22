# Phase 58 — Dates and Time Zones — estado de implementação
> Spec: [`phase-58-dates-time-zones.md`](../plans/phase-58-dates-time-zones.md) · Revisão vigente: banner da spec (frozen) · Design: [`docs/design/date-time-design.md`](../design/date-time-design.md) · Plano: [`docs/superpowers/plans/2026-12-04-std-date.md`](../superpowers/plans/2026-12-04-std-date.md)

## 1. Estado

Classe (do banner): **Done**.

- **Rev 1 (2026-12-04):** especificação adotada do design aprovado pelo dono.
- **Rev 2 (2026-12-05, implementada):** D1-D5 implementados em `crates/resolve/src/std_date.tn`, `crates/runtime-c/src/tz.c` (+ `tz_stubs.c`) e `tzdata_generated.c` (gerado por `scripts/gen_tzdata.py` a partir de `third_party/tzdb` 2026f; 344 zonas, 597 nomes, 320 389 bytes de dados). Os comparadores chamam-se `earliest`/`latest`/`clamp_between`. Evidência: `tests/date/*.tn` (10 fixtures), `crates/runtime-c/tests/tz.rs`, `crates/driver/tests/date_{now,link,local_zone}.rs`; `gen_tzdata.py --self-test` e `--cross-check-wsl` (zic/zdump, 0 divergências 1850-2060); Linux (WSL2) date_now/date_local_zone/date_link 3/3.
- **Rev 3 (2026-12-05, implementada):** o intervalo de `Timestamp` fica um dia dentro do de `Date` (`to_zoned` total, `from_utc` devolve `Result`; a aritmética de `DateTime` mantém o intervalo inteiro), com `tests/date/range_edges.tn`; o fuso local em POSIX lê `/etc/timezone` quando `/etc/localtime` não é link ou não nomeia uma zona (`crates/runtime-c/tests/tz.rs`, Linux).
- **Rev 4 (2026-12-14)** integra `Date`, `DateTime`, `OffsetDateTime` e `Timestamp` ao JSON e TOML. As [conversões explícitas](../../crates/driver/tests/date_serde_explicit.tn) e o [derive](../../crates/driver/tests/date_serde_derived.tn) usam o mesmo contrato e preservam nanossegundos. O offset numérico acompanha `OffsetDateTime`. O instante em `Timestamp` é escrito em UTC.
- **Limites registrados:** o backend C congelado não tem o fragmento de zonas (um programa com zonas liga os stubs que abortam); o fragmento é escolhido pela alcançabilidade no MIR rebaixado, não por inspeção do executável.
