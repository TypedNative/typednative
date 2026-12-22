# Auditoria — Phase 14 Escape Analysis

## 0. Cabeçalho
- spec: `docs/plans/phase-14-escape-analysis.md`, Revision 3 (frozen). Banner: "Partial — returns, return-propagation through parameters, closure captures, heap stores, and global/static stores are implemented; field-sensitive escape and alias sets are deferred to Phase 23."
- designs: `docs/design/design-adjust.md` (ver `design-design-adjust.md`).
- código verificado: `crates/analyses/src/mir_escape.rs` (365 linhas: `EscapeKind` l.14, `EscapeInfo` l.29, `analyze` l.37, `collect_rvalue_escapes` l.179, testes l.215+), `crates/analyses/src/db.rs:escape` l.94, consumidores `mir_storage.rs:analyze`, `alias.rs:compute_effect_map` l.279, `mir_parallel.rs:787`, `driver/pipeline.rs:1012`.
- testes: 8 `#[test]` em `mir_escape.rs` (l.250-363); indiretos `mir_storage.rs` (9) e `tests/storage/*.tn`, `tests/regions/*`.

## 1. Inventário de regras

| ID | Regra | Fonte | Veredicto | Evidência | Nota |
|---|---|---|---|---|---|
| P14.3.1 | `EscapeKind = NoEscape | Return | Closure(def) | HeapStore | Global` | §3 | DEVIATES | enum `Return, ParamEscape, Closure, HeapStore, Global` sem payload, sem `NoEscape` (ausência da chave) (l.14-26) | `ParamEscape` não está na spec |
| P14.3.2 | `EscapeInfo = Map<LocalId,Set<EscapeKind>>` | §3 | OK | `escapes: HashMap<usize, HashMap<LocalId,HashSet<EscapeKind>>>` (l.31), chave de corpo = posição | |
| P14.3.3 | `FnEscapeSummary{param_escapes,returns_param,allocates_heap,new_captures,reasons}` | §3 | PARTIAL | só `param_escapes` (l.33) | sem `returns_param`, `allocates_heap`, `new_captures`, `reasons` |
| P14.4.1 | `analyze_escape(body, call_graph)` / `summarize` / `interprocedural_escape` | §4 | DEVIATES | `analyze(&Mir) -> EscapeInfo` único (l.37); sem `call_graph` | |
| P14.5.1a | `Return(l)` ⇒ EscapeReturn | §5.1 | OK | l.111-119; `returned_local_escapes` l.250 (asserta não-vazio, não o kind) | |
| P14.5.1b | Param retornado ⇒ resumo | §5.1, §5.2 | OK | l.113-114; `returned_param_escapes` l.260 | |
| P14.5.1c | Store em campo de agregado que escapa → HeapStore | §5.1 | OK | `Stmt::StoreField`/`StoreTupleField`: base local em `local_escapes`; base parâmetro `read`/`write` (by-reference) sempre escapa, e `move`/owned segue o `summary` (A14-03, 2026-10-29) | unit `store_into_write_param_field_escapes`, `store_into_owned_param_field_stays_local` |
| P14.5.1d | Store em global/static ⇒ Global | §5.1 | OK | l.98-107; `local_stored_to_global_escapes` l.327, `param_stored_to_global_escapes` l.339, `local_stored_to_static_escapes` l.354 | |
| P14.5.1e | Closure captura ⇒ new_captures; escapa ⇒ EscapeClosure | §5.1, §5.3 | OK | l.74-81, 125-138; `captured_local_of_escaping_closure_escapes` l.300; negativo l.313 | captura via `AddressOf` resolvida (l.69-72) |
| P14.5.1f | Chamada: arg i em `param_escapes[g]` ⇒ propaga | §5.1, §5.2 | PARTIAL | `collect_rvalue_escapes` l.188 só `Rvalue::Call` com callee em `def_to_index`; **callee sem corpo (extern/FFI) ⇒ `escaping=None` ⇒ NÃO escapa**; `CallClosure/VirtualCall/InterfaceCall` ignorados | viola "conservative" (§4, §6.1); `def_to_index` por `owner` (l.40-45): instâncias genéricas do mesmo `owner` colidem (último vence) |
| P14.5.1g | Valor embutido em agregado/view retornado (`StructCtor`, `ArrayCtor`, `TupleCtor`, `EnumCtor`, `MaybeCtor`, `ResultCtor`, `InterfaceCtor`, `SliceRange/SliceTail`, `AccessRef`) | §5.1 (implícito), §6.1/§6.3 | MISSING | só `ClosureCtor`, `AddressOf`, `Call`, `StoreField` examinados; demais rvalues com operandos não propagam | `return Wrapper(a)` não marca `a` (UNVERIFIED por execução); mitigado por semântica de valor e E0301/E1501 em outros estágios |
| P14.5.1h | `Copy`/`Move` para outro local que escapa (`b = a; return b`) | §5.1 | MISSING | `Assign(_, Use(..))` cai em `collect_rvalue_escapes` sem efeito | `a` não escapa (valor copiado: aceitável por semântica de valor; para handles de classe, irrelevante pois GC) |
| P14.5.2 | Interprocedural: grafo de chamadas, SCC, ordem topológica reversa | §5.2 | DEVIATES | ponto fixo global sobre todos os corpos (l.51-163); `alias.rs:275` comenta o mesmo para efeitos | termina por monotonicidade; sem SCC/call_graph |
| P14.5.3 | Capturas de closure escapando ⇒ todas escapam | §5.3 | OK | l.122-138; `mir_storage_boundary.rs` cabeçalho consome | só captura de locals, não de `EnvLoad` aninhado (UNVERIFIED) |
| P14.5.4 | `if let`/`while let` temporários não escapam; laços unem iterações | §5.4 | UNTESTED | nenhuma lógica específica; flow-insensitive por construção (união sobre todos os blocos) | |
| P14.5.5 | Razões por local escapando → `--explain-memory` | §5.5, §6.4 | OK | `EscapeKind::reason`/`escape_reason` derivam a razão do conjunto de kinds em ordem fixa; `mir_storage` usa em vez do texto fixo. O span usado é o do `StorageEntry` (o MIR não retém o span da aresta de escape) (A14-04, 2026-10-29) | UI `explain_memory.tn`, `explain_memory_aggregate_escape.tn`, `fallback_explained.tn` |
| P14.6.1 | Conservador: nenhum escapante classificado NoEscape | §6.1 | PARTIAL | falha em P14.5.1c/f/g | |
| P14.6.2 | Resumos atingem ponto fixo (monótono) | §6.2 | OK | `changed` l.51,154-161; teste de recursão `recursive_call_parameter_escapes` (A14-06, 2026-10-29) | unit |
| P14.6.5 | Determinismo | §6.5 | OK | `EscapeInfo`/storage reprodutíveis; `alias` usa `BTreeSet` nos resumos; testes `escape_analysis_is_deterministic` e `storage_and_reasons_are_deterministic` (A14-06, 2026-10-29) | unit |
| P14.8.1 | Unit: retornado, captura, heap store→returned, global, local, recursão | §8 | OK | retornado/captura/global/local + heap-store (A14-03) + recursão e determinismo (A14-06, 2026-10-29) | unit `mir_escape` |
| P14.8.2 | Integração: `makeCounter` `count` com razão | §8, §9.2 | OK | l.300; `fallback_explained.tn` asserta `reason: captured by an escaping closure` (A14-04) | — |

## 2. Diagnósticos

| Código | Spec (§) | Emitido em | Teste | Veredicto |
|---|---|---|---|---|
| E9xxx (ICE) | §7 | nunca | — | MISSING (sem sentido) |
| (nenhum de usuário) | §7 | `mir_escape.rs` não emite | — | OK |

## 3. Verificação do banner
| Afirmação | Veredicto | Evidência |
|---|---|---|
| "returns ... implemented" | verdadeira | l.111-119 |
| "return-propagation through parameters" | verdadeira | l.113-114, 196-203 |
| "closure captures" | verdadeira | l.122-138 |
| "heap stores" | parcialmente verdadeira | só base ∈ locals (P14.5.1c); sem teste |
| "global/static stores" | verdadeira | l.98-107; 3 testes |
| rev 2 "`EscapeInfo.escapes` records a *set* of kinds per local" | verdadeira | `HashSet<EscapeKind>` |
| rev 2 "`EscapeHeapStore`/`EscapeClosure` names" | falsa (nomes) | `EscapeKind::HeapStore/Closure` sem prefixo; sem payload `def` |
| "makeCounter's `count` ... classified Heap + Owned by Phase 15" | **falsa/stale**: um closure escapante é `Heap + Traced` fallback (`mir_storage.rs:109-115`); `count` capturado é `Heap + Owned` só se `escaping` e não é closure | `escaping_closure_is_traced_fallback` l.203 |

## 4. Design ↔ spec
- Spec inclui "reasons" para `--explain-memory` (design §39) mas a implementação gera razões estáticas em Fase 15.
- "NoEscape means provably frame-bounded" (§4): a ausência de chave em `escapes` significa "não visto escapando", não "provado", dado P14.5.1f/g.
- Nós inexistentes: **a análise não depende** de `StorageLive/Dead`/`ReadAccess`; opera sobre `Assign`, `StoreField`, `GlobalStore`, `StaticStore`, `Return`.

## 5. Qualidade da spec
| Item | Nota | Falta |
|---|---|---|
| modelo de dados | 1 | `FnEscapeSummary` e `EscapeKind(def)` divergem |
| algoritmo por pass | 1 | §5.2 SCC não implementado; callee desconhecido não especificado |
| exemplo trabalhado | 1 | só `makeCounter` em prosa |
| tabela de erros | 2 | sem erros (declarado) |
| interfaces | 1 | 3 funções inexistentes |
| critérios de aceite | 1 | DoD 2 exige razão (não produzida) |

## 6. Gaps candidatos
| Gap | Classe | Regra | Sev. | Dono |
|---|---|---|---|---|
| Argumentos passados a callee sem corpo (extern/FFI), `CallClosure`, `VirtualCall`, `InterfaceCall` não são marcados como escapando: análise não-conservadora | impl-defect | P14.5.1f | **alta** | analyses/mir_escape |
| Valor embutido em agregados/views construídos (`StructCtor`, `SliceRange`, `AccessRef`, ...) não propaga escape | impl-defect | P14.5.1g | média | analyses/mir_escape |
| (**fechado**, A14-03) `StoreField` em base parâmetro não propaga HeapStore | impl-defect | P14.5.1c | média | analyses/mir_escape |
| (**fechado**, A14-04) Razões ausentes; `--explain-memory` com texto fixo | impl-defect | P14.5.5 | média | analyses (report) |
| (**fechado**, A14-05) `def_to_index` por `owner`: instâncias genéricas colidem. Agora `CalleeIndex` resolve pelo nome mangled da instância (`MirBody::name` = `Rvalue::Call::name`) e usa o grupo do `owner` só como fallback conservador; teste `each_generic_instance_has_its_own_call_site_summary` | impl-defect | P14.5.1f | baixa | analyses |
| (**fechado**, A14-06) Faltam testes: HeapStore, recursão, determinismo | test-missing | P14.8.1 | média | analyses |
| Banner/rev 2 com nomes e classificação stale | spec-defect | §3 | baixa | docs |
| Cópia **nomeada** de uma view (`let v = a[0..2]; keep(H(v))`) não propaga o escape ao source: o MIR baixa a view para um temporário e depois `%v = %tmp` por cópia simples, então `a` recebe `Stack + Local` (P14.5.1h) | impl-defect | P14.5.1h | média | analyses/mir_escape |

## 7. Dados de conversão v2
- Mover para `docs/status/phase-14.md`: banner l.3-13 (revs 2/3, "Implementation status").
- Mapa de código: marks `mir_escape.rs:analyze`; resumo `param_escapes`; consumo `mir_storage.rs:analyze`, `alias.rs:compute_effect_map`, `mir_parallel.rs`.
- Falta criar: `EscapeKind::Unknown/Opaque` para callee sem corpo e chamadas indiretas; propagação por construtores/views; razões (`Vec<{local,kind,span}>`); teste de recursão.
- Exemplo sugerido: `makeCounter` (já em unit l.300).
- Incógnitas: impacto real das omissões (probe: `return Wrapper(a)` + `--explain-memory`; chamada a `extern "C"` passando struct local).
