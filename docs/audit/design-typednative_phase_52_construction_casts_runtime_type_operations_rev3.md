# Auditoria de design — Phase 52 (rev 3)

Design: `docs/design/typednative_phase_52_construction_casts_runtime_type_operations_rev3.md` (§§1–89). Não há spec da fase; "regra" = linha de `docs/audit/phase-52.md` §1 (ID `P52.<§>.uK`). Destinos: `adotada→` | `superada` | `não adotada` | `aberta`.

| Seção | Decisão | Destino | Observação |
|---|---|---|---|
| §1–2 Objetivo, princípios | exatidão, barreiras nominais | adotada (princípio) | |
| §3 Sem `as` | não há cast geral | adotada→P52.3.u1 | `as` → E0002 (sem teste) |
| §4–5 Construção direta | construir no destino | aberta | P52-01 CLOSED no Plan; sem teste/código 52A |
| §6 Construção em containers | emplace | aberta | `UniquePtr` sem `make` |
| §7 Falha parcial | drop exato uma vez | aberta | UNVERIFIED |
| §8–9 Factories/Default | sintaxe + protocolo | aberta | P52-09; sem `Default` na stdlib |
| §10–11 Famílias, coerção lossless | implícita exata | não adotada (código segue Phase 03) | E0301; P52-02 OPEN |
| §12–17 Tipo comum, promoção local, família aritmética | `i16+i32→i32` | não adotada/aberta | MISSING; diagnóstico E0301 |
| §18–19 `try_cast` exato | `T?` exato | adotada→P52.18-19.u1, P52.19.u2–u3 | |
| §20–22 Refinamento / prova | `contains`, min/max | aberta | E3506 enganoso em `i16.contains(v)` |
| §23–25 Lossy / `wrapping_cast` / sem `truncating` | | adotada→P52.24.u1, P52.25.u1 | |
| §26–28 `trunc` e float→int | composição | adotada→P52.26.u1 | |
| §29–31 `saturating_cast`, NaN | clamp, NaN | adotada→P52.29-31.u1 | NaN=0 é escolha registrada (D §31 aberto) |
| §32–33 `round_cast` | modos; só alvo float | adotada parcial→P52.32.u1/P52.33.u1 | outros modos abertos |
| §34–36 Aritmética float | `f32+f64→f64` | não adotada | `f32+f64` → E0301 |
| §37 int→float | exato por round-trip (explícito) | adotada→P52.37.u1; parte implícita `não adotada` | |
| §38–39 Operando vs final; overflow | | aberta | P52-09 |
| §40–41 Ponteiros; repr≠semântica | não forjar `NonNull` | adotada→P52.40.u1 | funciona (E0302), sem teste |
| §42–43 Upcast/coerção a interface | | adotada (Fases 24/27) | UNVERIFIED aqui |
| §44–45 Interface vazia / marker | E2405 | adotada→P52.44.u1–u2, P52.45.u1 | |
| §46 `is` | predicado; refinamento | adotada→P52.46.u1; refinamento parcial→u2 | |
| §47–49 Downcast | `try_cast<T>`, modo preservado, interface | adotada→P52.47.u1, P52.49.u1; interface-alvo `DEFERRED`→P52.47.u2 | |
| §50 Exemplo `@repr(u32) enum {Ok = 0,...}` | discriminantes explícitos | não adotada (parser E0002) | gap Fase 46 |
| §51–53 enum↔repr | `underlying()`, `try_cast<Enum>` | adotada→P52.51.u1, P52.52.u1, P52.53.u1 | `repr()` descartado |
| §54–57 TypeId/TypeInfo | não é ABI | aberta | P52-07 CLOSED no Plan; sem barreira verificada |
| §58–60 Heterogeneidade fechada/gerada | closed enum | não adotada | sem código |
| §61–62 Representação de interface | | aberta | P52-10 |
| §63–73 `ConcreteTypeSet`, closed-set, FixedAddress | | não adotada (INTERNAL/OPEN P52-11/12) | `rg` = 0 |
| §74–80 Diagnóstico de otimização, erasure | | aberta | |
| §81 Sem `Any` | | adotada→P52.81.u1 | |
| §82–84 Fundação de erasure, descritor, matriz | | aberta | |
| §85 Freeze candidates (37) | 1–37 | parcial | itens 2–6, 9–10, 16–19 (implícito), 28–36 não implementados |
| §86 Open decisions | 16 itens | aberta; NaN, `underlying`, round mode assumidos pelo código | ver phase-52.md §4 |
| §87 Testes obrigatórios | | parcial | "Lossless coercion", "Mixed arithmetic", "Range refinement", "Construction", "Closed polymorphism" sem fixture |
| §88–89 Alinhamento / posição final | | n/a | |

**Conflitos:** Design §85.2–6 (coerção implícita) vs. Phase 03 §5.3 (frozen); Plan §8 marca 52B "LANDED" apesar disso. Design §50 exemplo não compila.
