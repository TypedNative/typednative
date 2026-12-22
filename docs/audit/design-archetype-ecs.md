# Auditoria de design — docs/projects/archetype-ecs.md

Fonte: `docs/projects/archetype-ecs.md` (163 linhas; "Status: Not started"). Projeto de validação (biblioteca), não fase.

## 1. Mapa de seções
| § | Conteúdo | Destino | Observação |
|---|---|---|---|
| 1 | Objetivo/regra núcleo (sem ramos ECS no compilador) | adotada→inv. 1/30 do design ECS | sem ramos ECS verificados por busca negativa (UNVERIFIED) |
| 2 | Escopo (registry, SoA, migração, Query, SystemAccess, Commands, reflexão) | aberta | nenhum `.tn`/lib de archetype no repo (`rg -il archetype --glob '*.tn'` vazio) |
| 3 | API alvo (design §50/§67) | aberta | depende de P39.3.1: `Query<read P, write V, with Player>` + `for (position, velocity) of query`; tupla qualificada não construível (G39-1); `with Player` não testado |
| 4 | Storage e migração | aberta | `RawColumn` (P41: capacity==len, push O(n), sem `get_mut`) inadequado para colunas reais; elementos com drop nunca dropados (G41-1); relocação (G37-1/G37-3) |
| 5 | Scheduling library-level | aberta | `TypeSet` compile-time; runtime só `contains(TypeId)` |
| 6 | Invariantes | aberta | inv. 4 "sistema sem unsafe": range helpers/raw exigem `trusted` (E4001) — migração em biblioteca ordinária não compilaria fora de `trusted` |
| 7 | Aceite §67–§69 | aberta | §69 verificável hoje (`codegen.rs:5792/5859`); §67/§68 dependem de G39-1, G40-1, G41-1 |
| 8–9 | Riscos / entregáveis | aberta | |

## 2. Bloqueadores (pré-requisitos para iniciar)
| Bloqueador | Origem | Sev |
|---|---|---|
| Tupla com qualificadores read/write construível e iterável | G39-1 | média |
| Posse/drop de `RawColumn`; crescimento in-place (`write self`) | G41-1, P41 §11.11 | média |
| `pin`/`raw_write`/`raw_copy` com ownership e rejeição de FixedAddress | G40-1, G40-10 | alta |
| `TypeId` tipado (hoje i64) | G35-6, G41-3 | baixa |
| Atributos em `ReflectionData` | G38-1 | média |
