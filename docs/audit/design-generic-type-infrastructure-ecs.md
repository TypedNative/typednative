# Auditoria de design — generic-type-infrastructure-ecs.md (Revision 2)

Fonte: `docs/design/generic-type-infrastructure-ecs.md` (2422 linhas). Destino por seção (`adotada→<regra>` | `superada por` | `não adotada` | `aberta`). Relatórios citados: `phase-35..41.md` desta pasta. Seções 7–37 mapeadas por título + relatórios das fases 35–38 (não relidas linha a linha nesta rodada).

## 1. Mapa de seções

| § | Tema | Destino | Observação / conflito |
|---|---|---|---|
| Status | ECS = alvo de validação; sem World/Entity/Query no compilador | adotada→inv. 1/30; projects/archetype-ecs.md | nota "Superseded terminology" correta: `for type` OK (P35), `T.Movable` OK (P36), `trusted` OK (P40) |
| 1–2 | Relação com plano / não interromper 30–34 | superada por `docs/plans/README.md` | numeração 35–41 coincide com as specs |
| 3–4 | Phase 32 attributes estruturados | adotada→P32 (phase-32.md) | |
| 5 | `layout_of` centralizado | adotada→P35/P33 (`ty/layout.rs:size_align`; Distinct delega, P39.2.1) | |
| 6 | Sem `comptime` geral | superada por `structural-meta-build.md` | |
| 7–11 | Type packs, expansão, `for type` | adotada→P35.2.* | G35-1 (struct com pack não builda), G35-2 (ForTypePack não-tupla 0×, alta) |
| 12–13 | `TypeId<T>` / identidade estável | adotada→P35.2.21 | TypeId é `i64` nu (G35-6, G41-3) |
| 14–15 | `TypeMeta` rico, runtime-free | adotada→P35/P38.2.4 | |
| 16–21 | Movable, NeedsDrop, `@address_sensitive`, `@non_movable`, pinning separado | superada por `address-pinning-relocation.md` rev 2 (`FixedAddress`/`FixedAfterPin`) | G36-1, G36-2 (Copyable(enum) sempre true, alta) |
| 22–30 | Relocação, `TriviallyRelocatable`, glue | adotada→P37 | G37-1 (relocate de place não-local pode duplicar drop, alta, UNVERIFIED) |
| 31–37 | TypeInfo/ReflectionData, GC metadata separada, ordem | adotada→P38 | §35 GC separado UNVERIFIED (P38.2.17); atributos em ReflectionData vazios (G38-1) |
| 38–39 | Tuple packs; `for (position, velocity, health) of query` | adotada→P39.5.2 | PARTIAL: tupla qualificada não construível / sem teste (G39-1) |
| 40 | `distinct` | adotada→P39.2.* | `Entity != ArchetypeId` rejeitado via E0301 (G39-3); aritmética aceita (G39-2) |
| 41 | ZST (TypeId, attrs, interfaces) | adotada→P39.3.* | interfaces de ZST sem teste |
| 42–43 | "Narrow unsafe" / primitivas (NonNull, Layout, alloc/dealloc, raw_*, copy/move_bytes) | superada por `trusted-design-alignment.md`; adotada→P40 | `Layout`/alloc/dealloc foram para Phase 50 (`tests/layers/alloc_*`) |
| 44 | `Pin<T>`/`Pinned<T>`/`pin(move v)` | adotada→P40.4.6 (só `Pinned`; **`Pin<T>` não adotada**) | `Pinned<T>` nomeável desde a rev 10 (P40.4.18); `pin` não move (G40-1) |
| 45–48 | `TypeSet`, `RawColumn`, helpers tipados | adotada→P41 **como builtin** | design diz library-first; realizado como `TyKind::TypeSet/RawColumn` (P41.2.4); `get_mut(write self)->write T` deferida |
| 49–55 | ECS validation, metadata, archetype, migração, query, SystemAccess | aberta→`docs/projects/archetype-ecs.md` ("Not started") | nenhum `.tn` de archetype no repo (rg) |
| 56–57 | Sem expandir alias analysis/efeitos | adotada (busca negativa: sem código ECS em analyses; UNVERIFIED) | |
| 58 | Partial moves independentes | adotada | Phase 28 |
| 59–60 | Semântica/metadata de `class` | superada por `class-memory-model.md` | ver design-class-memory-model.md |
| 61 | Auto-vectorização | adotada→P34 | legalidade por alias real |
| 62 | Alinhamento via TypeMeta/TypeInfo | adotada→P38.2.1 | |
| 63–64 | Roadmap estendido/dependências | superada por plans/README | 39 e 40 "paralelas" no esboço; P41 depende de ambas |
| 65 | Pipeline | parcialmente adotada | ordem P37→P38 coincide; GC TypeDesc opcional UNVERIFIED |
| 66 | 30 invariantes | ver §2 | |
| 67 | Aceite infra (movement system) | **aberta** | depende de archetype-ecs; `with Player` em `Query<...>` não testado |
| 68 | Aceite migração (sem double-drop) | **aberta/em risco** | G37-1, G37-3, G40-1 |
| 69 | Aceite custo de metadados | adotada→P38 | `codegen.rs:5792/5859` afirmam A/B/C; inspeção por símbolo só em teste Rust |
| 70 | Recomendação final | superada por plans | |

## 2. Invariantes §66 não-OK contra o código
| # | Invariante | Estado | Evidência |
|---|---|---|---|
| 3 | pack elements preservam qualificadores | PARTIAL | em `Query<read P>` sim (`pack_access.tn`); em tupla qualificada não construível (G39-1) |
| 4 | nenhum pack não resolvido chega a codegen | VIOLADA em caso conhecido | G35-1: falha tardia em clang |
| 5 | TypeId barato, não persistente | OK, mas i64 nu | G35-6 |
| 23 | GC metadata separada de TypeInfo | UNVERIFIED | P38.2.17 |
| 25 | unsafe estreito preserva type checking | VIOLADA em ownership | G40-1, G40-10 |
| 20/21 | mover container ≠ mover elementos; partial move ≠ relocação | UNVERIFIED | |
| 30 | ECS sem hooks no compilador | UNVERIFIED (projeto não iniciado) | |

## 3. Conflitos
- Design §47 `get_mut(write self, i): write T` vs P41 §11.6 (valores): deferido com diagnóstico E0302/E0304.
- Design §46 `contains<T>()` vs implementado `contains(typeid)`.
- Design §44 `Pin<T>` ausente da spec P40.
- `docs/design/README.md` linhas 175/176 ("implemented") otimista quanto a tupla qualificada.
