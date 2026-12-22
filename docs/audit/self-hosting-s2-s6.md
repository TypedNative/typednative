# Auditoria — Sub-plano Self-Hosting S2–S6 × Phase 50

Fonte: `docs/plans/self-hosting-s2-s6-subplan.md` (275 linhas, criado 2026-09-25, "Draft Design Revision 1" como fonte). Código: `crates/resolve/src/stdlib.rs`, `crates/runtime-c/src/lib.rs`. Estado do sub-plano: artefato de planejamento, não normativo. Rev da fase 50 hoje: 79.

## 1. Mapa de dependências S2–S6 → fase 50 → estado real

| Nó | Depende de (Phase 50) | Estado real no código (evidência) | Veredicto |
|---|---|---|---|
| S2.1 Allocator/identidade/OOM | §5.1, P50-07 | landed: `ALLOC_ALLOCATOR` (`Allocator`, `ThreadSafeAllocator`, `DefaultAllocator`, `Layout`, `AllocError`, `AllocatorHandle`); **mas** aceitação "custom-arena and freestanding allocator tests" sem teste de arena real (só `Bump` que falha em `alloc_unique_ptr.tn`); allocator default quebra dentro de `region{}` (fase-50-owning-storage G-D1) | PARTIAL |
| S2.2 `RawColumn<T>` como fonte de biblioteca (BLK-3) | Phase 41 rev 8 (return-access), `write self` | `Array<T>` **não** usa `RawColumn`; usa `NonNull<T>` + `T.move_range/drop_range` (`ALLOC_ARRAY`). BLK-3 está **STALE**: `read T`/`write T` returns e `write self` receivers já existem (Phase 41 rev 8, `CORE_OPS`) | STALE / bypassado |
| S2.3 `Array<T>` dinâmico | §5.5, Phase 54 C3/P54-11 | landed (`ArrayAccess<T>`: len/capacity/push/pop/reserve/resize/clear/get/slice/iter + try_*); faltam `with_capacity`/`try_with_capacity` (área D G-D4); literal de array continua produzindo `Slice<T>` (sonda: `let s: Slice<i32> = [1,2,3]`), migração C3 não feita | PARTIAL |
| S2.4 `String` + `StringSlice` | §5.6, P50-08 | landed (`ALLOC_STRING`); criar `String` a partir de literal exige bytes + `from_utf8` (`push_str("...")` → E0301); `StringSlice(bad,2)` aceito (área D G-D3) | PARTIAL |
| S2.5 `Map`/`Set` | §5.8, §3.5 | landed (`ALLOC_COLLECTIONS`), busca linear O(n); `Hashable` para `Array<T,N>`/`Slice<T>` ausente | OK (v1) |
| S2.6 `StringBuilder`/`ByteBuffer` | §8.3 (adiados) | **ausentes**; Phase 50 os adia (§5.8/§8.3) enquanto o sub-plano os trata como entregável de S2; "name reconciliation" nunca aconteceu | MISSING / DEFERRED na 50 |
| S2.7 pacote de iteradores | §3.4, P50-06 | landed (`core.iter.IteratorMethods`: map/filter/fold/enumerate/take/skip); nome do sub-plano ("optional extension packs") consistente | OK |
| S2.8 conformance close ("`core`-only freestanding build") | §9.4 | `core_alloc_freestanding.tn` é `check-only`; `core.atomic` indisponível em alvos fora dos 2 perfis (E4909) | PARTIAL |
| S4.5/S4.9 `ProcessContext`, wiring `std` | §6.3.4, §6.4 | `STD_CONTEXT`, `STD_FS`, `STD_ENV`, `STD_PROCESS` são structs opacos (Phase 51A); `std.io.IoError` é um tipo concorrente (área E G-E2) | PARTIAL (Phase 51) |
| S4.7 `Reader`/`Writer`/codecs (51C) | §6.3 | `core.io`/`alloc.io`/`alloc.encoding` extensos (Base64, Hex, Utf16Le, Utf8) landed; provedor OS inexistente | PARTIAL |
| S5.1 arenas | §5.1 (capabilities), Phase 21 | **nenhuma** `Arena`/`Bump` allocator na stdlib (`rg -i arena crates/resolve/src/stdlib.rs` só acha comentários); a arena de `region` do runtime *vaza* para o allocator default (G-D1) | MISSING |
| S5.2 index vectors / S5.3 diagnostics buffers / S5.4 path / S5.5 source maps | S2.3/S2.4 | **nenhum** módulo; `std.time`, `std.thread`, `std.net` são placeholders | MISSING |
| S6 bootstrap | S2–S5 | sem evidência (corretamente declarado) | n/a |

## 2. Achados no próprio sub-plano

| Id | Achado | Classe | Sev. |
|---|---|---|---|
| SH-1 | §2 "Baseline" ainda diz "Phase 50 … Design is a **draft** with OPEN decisions P50-06/07/08/09", enquanto §4 S2 e BLK-1 já dizem resolvido (rev 6/8) — inconsistência interna e fonte "Draft Design Revision 1" (hoje Rev 5) | plan-defect | baixa |
| SH-2 | BLK-3 (RawColumn sem `read T`/`write T`/`write self`) obsoleto desde Phase 41 rev 8 / `CORE_OPS`; S2.2 depende de algo que a stdlib contornou; 2026-10-29: o escopo antigo de RawColumn foi substituido pela proposta BLK-3 de retornos/iteradores que emprestam (docs/design/blk-3-borrowing-returns.md), ainda futura | plan-defect | média |
| SH-3 | BLK-4 ("`RawColumn<T>` is `Copyable` … Copyable-override mechanism is P50-07-R4") — R4 landed rev 23/33/34; bloqueio fechado | plan-defect | baixa |
| SH-4 | S2.6 (StringBuilder/ByteBuffer) é critério de saída de S2.8 mas Phase 50 §8.3 os adia sem dono/gatilho de implementação; S5.* não aparecem em nenhuma fase 50 (apenas "Phase 50/S5") — nó sem regra normativa | plan-defect / spec-gap | média |
| SH-5 | S2.1 exige "custom-arena allocator tests" e S5.1 "arena alloc/reset/scope"; nenhuma arena existe e a única pista (regiões do runtime) viola P50.5.1.7 | impl-defect | alta (ver G-D1) |
| SH-6 | S2.3 depende de "Phase 54 C3/P54-11 migration" mas `Array<T>` já existe fora dela (nome qualificado `alloc.array.Array`) — a migração do literal não é pré-requisito do que já landed | plan-defect | baixa |
| SH-7 | S2.4 aceitação "view lifetime differential" e "trusted validated construction": o invariante é contornável por literal de struct (área D) | impl-defect | alta (ver G-D3) |
| SH-8 | Nome `Vec<T>` (design-alignment §24) vs `Array<T>`: BLK-2 aberto, mas `Vec` é nome desconhecido (E0202 sonda a3-like) — resolvido de fato por P50-08, plano não atualizado | plan-defect | baixa |

## 3. Pré-requisitos de fase 50 que bloqueiam S5/S6 hoje (ordem sugerida)
1. Corrigir G-D1 (alocação × região) — S5.1 depende.
2. Encapsulamento de campos (G-D3) — S2.4/S5.* assumem invariantes.
3. `Array.with_capacity`/`try_with_capacity` (G-D4) e `Hashable` para `Slice`/`Array<T,N>` (G-B5) — `Map<Slice<u8>,V>` chaves de path/símbolo (S5.4).
4. Aplicar E4702/E4703 (G-D2) — V1 (ECS paralelo) assume `Rc`/`Arc` seguros.
5. Decidir StringBuilder/ByteBuffer (SH-4) antes de S2.8.

## 4. Sem auditar
S3 (Phase 46), S4.1–S4.4 (Phase 49), S6 (sem implementação), V1/V2.
