# Auditoria — Phase 42 Metaprogramação estrutural (Meta + Build)

## 0. Cabeçalho

- spec: `docs/plans/phase-42-structural-metaprogramming.md`, Revision 18 (frozen), 511 linhas; banner nas linhas 3–~110 (história de incrementos 1–15 + G10).
- banner (1ª frase): "Done — with recorded, blocked deferrals. All three layers land: Layer A ..., Layer B ..., Layer C ...".
- designs: `docs/design/structural-meta-build.md` (ver `design-structural-meta-build.md`), `address-pinning-relocation.md` §42–47/§59 (não auditado), `design-alignment.md` §24–27 (não auditado).
- código verificado: `crates/parser/src/item.rs` (`parse_build_capability`, `parse_const_item`), `crates/parser/src/stmt.rs` (`when`/`for type`, E4202/E3501), `crates/parser/src/pat_ty.rs` (E4203), `crates/resolve/src/lower.rs` (`Item::BuildGenerator`/`Item::BuildInput`, E4204, E4210, E4214, `resolve_fn`), `crates/resolve/src/loader.rs:expand_generators`, `crates/driver/src/pipeline.rs:658,709`, `crates/ty/src/check.rs` (`check_where_clause`, `eval_predicate`, `eval_const_expr`, `eval_meta_call`, `exec_meta_stmts`, `Item::BuildInput` ~1784), `crates/ty/src/const_.rs` (`ConstVal`).
- testes: `tests/meta` (≈ 84 `.tn`; 14 run-pass com `.expected`), `tests/methods/generic_method_*_where_*` (E4804); testes Rust: `crates/driver/tests/codegen.rs:6911,6927` (build input), `crates/driver/tests/modules.rs:368`, `check.rs:16314,16535` (unit).

## 1. Inventário de regras

Spec não numera regras; IDs por seção (§6 invariantes = `P42.6.n`, §11 decisões = `P42.11.n`, §9 DoD = `P42.9.n`).

| ID | Regra | Fonte | Veredicto | Evidência | Nota |
|---|---|---|---|---|---|
| P42.3.u1 | `TypePredicate` = fórmula bool (propriedade, literal, `!`,`&&`,`||`, parênteses, predicados, `Implements`, comparações const) | §3 | OK | `parser/src/pat_ty.rs`; `check.rs:eval_predicate`; `tests/meta/predicates.tn`, `predicate_implements.tn`, `predicate_const_compare.tn` | comparação só `T.Size/T.Align` vs literal inteiro (E4203 caso contrário, `pat_ty.rs:122`) |
| P42.3.u7 | `E.index` (variável de `for type`) como operando const de predicado; com a identidade, detecta duplicata em pack | §3 | OK | `ConstOperand::LoopIndex`/`Literal`, `loop_index` no MIR | `tests/meta/dup_pack_index.tn` |
| P42.3.u6 | Identidade de tipo em predicado: `A == B` / `A != B` entre dois tipos; tipo vs const e ordenação entre tipos são E4203 | §3 | OK | `ty::classify_predicate_operand`, `HirPredicate::TypeIdentity`, MIR `eval_hir_predicate` | A42-11 fechado; `A < B` entre nomes é E0002 (genéricos) |
| P42.3.u2 | `MetaFn = {type_params, const_params, params, ret}` | §3 | PARTIAL | `check.rs:MetaInfo{params,param_tys,ret,body}`; `resolve_fn` chama `bind_generics` para meta fn | Parâmetros genéricos aceitos na sintaxe mas o avaliador não os usa: callee `TypeApply` → `eval_const_expr` retorna `None` → E4213 enganoso (ver G42-6) |
| P42.3.u3 | `MetaCacheEntry` (cache por instância: fn, type/const/value args, target, features, semver) | §3, §5.4, §6.11 | MISSING | `rg MetaCache\|meta_cache` = 0 resultados; `eval_meta_call` reavalia a cada chamada | Sem cache => sem chave a vulnerar; determinismo vem de avaliador puro. Spec exige; não implementado (§13.3 só cita worklist, não o cache) |
| P42.3.u4 | `BuildCacheEntry` / `CompileTimeQuery` | §3 | MISSING | idem; §13.3 reconhece | DEFERRED por §13.3 (com gatilho) |
| P42.3.u5 | Orçamentos (12 nomes) | §3 | PARTIAL | só `META_STEP_LIMIT=100_000`, `META_DEPTH_LIMIT=64` (`check.rs:376-378`), `MAX_GENERATED=1024` (`loader.rs:1424`) | Faltam `MetaMemoryLimit`, `MaxGeneratedBytes`, `MaxMetaEvaluations`, nós/worklist (sem worklist). `StructuralExpansion*`/`GenericInstantiationBudget` fora do escopo deste grupo (UNVERIFIED) |
| P42.4.u1 | `meta function make_crc_table() -> [u32;256]` + `const CRC_TABLE = ...` | §4 | DEVIATES | `const_.rs:ConstVal::Aggregate` doc: "a `const` declaration rejects it with E4213 (aggregate const deferred, G10)" | Exemplo canônico da spec é rejeitado (E4213) |
| P42.4.u2 | `meta function buffer_size(target: Target, features: Features)` | §4 | MISSING | `rg "Target\|Features"` em `tests/meta` = 0; sem tipo `Target` em meta | Forma-fonte: `target` resolve como nome livre → E0201 (diagnosticada, não silenciosa) |
| P42.4.u3 | `build input x = file("…")` + `schema.read_text()` | §4, §11.5 | DEFERRED | `lower.rs` `BuildCapability::File` → E4209; `tests/meta/build_input_file.tn` | Spec §12 deixa capacidades abertas; v1 diagnostica |
| P42.4.u4 | `compile_error("…")` permitido em `when`/`for type` | §4 | OK | `rg compile_error crates` só em codegen/hir report (não é builtin de fonte) | Chamada resolve como nome desconhecido → E0201; nunca aceito silenciosamente. Rev 25 (2026-11-19): especificado e implementado (E4215/E4216); fixtures `tests/meta/compile_error_*`, `tests/typecheck/compile_error_*` |
| P42.4.post1 | Layer A nunca executa código do usuário | §4, §6.1–2 | OK | avaliador de predicado é fechado (`eval_predicate`) | — |
| P42.4.post2 | Layer B sem autoridade ambiente (fs/rede/relógio/…/FFI) | §4, §6.6 | PARTIAL | `eval_const_expr` só dobra literais/const/global/aritmética/construtor struct/meta call; chamada a função não-meta → `None` | Mas lê `DefKind::Global` via `global_values` (`check.rs:9310`): meta fn/const lê valor **inicial** de `let` global mutável (ver G42-4) |
| P42.4.post3 | Layer B produz valores, nunca declarações | §4, §6.6 | OK | `ConstVal` sem declarações; meta fn não emitida (`Item::Fn is_meta` ignorada por backends, banner inc. 6) | Teste indireto: `meta_functions.tn` |
| P42.4.post4 | Assinatura de meta fn não depende de Meta não resolvido | §4 | UNVERIFIED | — | Sem teste/código dedicado localizado |
| P42.4.post5 | Saída gerada só é checada após incorporação | §4 | OK | `pipeline.rs:658,709` `expand_generators` antes de resolver; `tests/meta/build_generator.tn` | |
| P42.4.post6 | Todo estouro de orçamento é erro determinístico | §4 | PARTIAL | E4207 (`report_meta_budget`), E4208 (`loader.rs:1431`) | Só 2 dos 12 orçamentos existem |
| P42.5.1 | Shells + grafo inicial de queries | §5.1 | MISSING | sem tipo de query | DEFERRED §13.3 |
| P42.5.2 | Worklist iterativa até estabilizar | §5.2 | DEFERRED | §13.3 | gatilho explícito |
| P42.5.3 | Validação uniforme de ciclo/orçamento | §5.3, §6.9 | DEVIATES | só autoreferência direta E4210 (`lower.rs:1946`); mútua → E4207 (`tests/meta/meta_budget.tn`) | Spec pede detecção uniforme; §13.3 reconhece |
| P42.5.4 | Avaliação Meta sandbox + cache + observed deps | §5.4 | PARTIAL | `eval_meta_call` (sandbox sim; cache/deps não) | cf. P42.3.u3 |
| P42.5.5 | Staging: const resolvida parametriza comprimento/lanes/dims/alinhamento | §5.5 | PARTIAL | `resolve_const_expr` (`lower.rs:1060`); `tests/meta/const_staging.tn` | Alinhamento e "const generics" via const param: Phase 54 (`const_params`) — alinhamento UNVERIFIED |
| P42.5.6 | Geracao transacional; falha preserva estado anterior | §5.6, §6.10 | OK | `expand_generators` acumula em `accepted` e so faz `generated.extend` se nenhuma declaracao do gerador for recusada; uma recusa (E4311) descarta o output inteiro e nao consome o orcamento (A42-08) | testes `a_rejected_generator_commits_nothing` e `an_accepted_generator_commits_everything`; driver `modules.rs` E4311 |
| P42.5.7 | Revalidação de dependências observadas entre builds | §5.7 | MISSING | — | DEFERRED §13.3 item 3 |
| P42.6.3 | Toda cadeia `when` termina em `else` (E4202) | §6.3, §7 | OK | `stmt.rs:606-635`; `tests/meta/when_not_exhaustive.tn` | |
| P42.6.4 | `for type` finito/heterogêneo/limitado | §6.4 | PARTIAL | `for type … of T.Fields/Elements/Interfaces/GenericArguments` (`stmt.rs:795-799`); `tests/meta/for_*.tn`, `when_in_for_type.tn` | Limite de expansão não localizado (`StructuralExpansionBudget` sem símbolo) — UNVERIFIED |
| P42.6.5 | Predicados formam DAG, checado na resolução | §6.5 | OK | `lower.rs:1180-1246`; `tests/meta/predicate_cycle.tn` | |
| P42.6.7 | Layer C: só capacidades declaradas; não gera Meta/Build | §6.7, §11.7 | DEVIATES | `lower.rs:1014-1025` rejeita `BuildInput`,`BuildGenerator`,`TypePredicate`; **não** rejeita `meta function` (`Item::Fn{is_meta}`) nem `const` no corpo | Forma aceita sem diagnóstico (G42-1) |
| P42.6.7b | Gerador "recebe" apenas capacidades declaradas | §6.7 | PARTIAL | `lower.rs:996-1011` valida nomes (E4209) mas `expand_generators` ignora `decl.inputs` totalmente | Entradas não têm efeito semântico |
| P42.6.8 | A/B/C compartilham um grafo único | §6.8 | MISSING | — | DEFERRED §13.3 |
| P42.6.11 | Chaves de cache por identidade semântica | §6.11 | UNVERIFIED | sem cache | N/A |
| P42.6.12 | Sem rede em Build v1 | §6.12 | OK | `lower.rs:1049` E4212; `tests/meta/build_input_network.tn` | só nomes `download|http|https|fetch|network|socket`; outros nomes → E4209 |
| P42.6.13 | Propriedades estruturais não extensíveis por usuário | §6.13 | OK | `T.Property` fixo (E4203 desconhecida, `tests/meta/predicate_unknown_property.tn`) | |
| P42.9.2 | meta fn computa valores determinísticos, feeding staging | §9.2 | PARTIAL | `tests/meta/meta_functions.tn`, `meta_loops.tn`, `const_staging.tn` | Só escalares; tabela (array) rejeitada (P42.4.u1) |
| P42.9.3 | build generator com deps rastreadas, transacional | §9.3 | DEVIATES | ver P42.5.6/5.7 | Banner "Done" vs DoD §9.3 |
| P42.9.4 | Ciclos e orçamentos deterministicamente reportados | §9.4 | PARTIAL | E4210 direto, E4207 | indireto = E4207 |
| P42.11.13 | `vec/simd/mat` último(s) arg numérico(s) = const nome ou literal | §11.13 | OK | `parser/src/pat_ty.rs` (`TypeRefKind::Const`); `tests/meta/const_staging.tn` | UNVERIFIED o arquivo exato do parse do índice 1 vs 1–2 |
| P42.items_with_attr | `items_with_attribute(@a)` = nº de itens com o atributo | banner inc. 9 | PARTIAL | `check.rs:1789-1801` conta só `Struct/Fn/Distinct/Const/Global` no nível da lista | Ignora `Class`, `Enum`, `Interface`, `Extend`, e itens embrulhados em `Item::Export`/`Item::Internal` (`_ => false`) — subcontagem silenciosa (G42-3) |

## 2. Diagnósticos

| Código | Declarado (§) | Emitido em | Teste | Veredicto |
|---|---|---|---|---|
| E4201 | §7 | `ty/src/check.rs:check_where_clause` (8642) | `tests/meta/where_violation.tn`, `const_compare_violation.tn`, `predicate_implements_bad.tn` | OK (mas ver G42-2: caller genérico) |
| E4202 | §7 | `parser/src/stmt.rs:635` | `when_not_exhaustive.tn` | OK |
| E4203 | §7 | `parser/pat_ty.rs:122,154`; `resolve/lower.rs:1117,1137,1154`; `check.rs:2736` | `predicate_missing.tn`, `predicate_unknown_property.tn` | OK |
| E4204 | §7 | `resolve/lower.rs:1246` | `predicate_cycle.tn` | OK |
| E4205 | §7 | **nunca emitido** | — | MISSING (declarado e nunca emitido; sem caminho de fonte: predicado não aceita chamadas) |
| E4206 | §7 | `check.rs:12759` (só "meta fn chamada em runtime") | `meta_runtime_call.tn` | PARTIAL — "B chama C / A chama B/C" não emitido |
| E4207 | §7 | `check.rs:report_meta_budget` 9826 | `meta_budget.tn` | OK |
| E4208 | §7 | `resolve/loader.rs:1431` | **nenhum** (`rg E4208 tests` = 0) | UNTESTED |
| E4209 | §7 | `parser/item.rs:810,856,884`; `lower.rs:1005,1037`; `build/cimport.rs:59` | `build_generator_e4209.tn`, `build_input_file.tn` | OK; semântica difere da spec ("gerador observou dependência não declarada" — aqui = nome de input não declarado/capability desconhecida) → DEVIATES leve |
| E4210 | §7 | `lower.rs:1946-1953` | `meta_cycle.tn` | PARTIAL (só direto) |
| E4211 | §7 | `lower.rs:1020` | `build_generator_e4211.tn` | PARTIAL (não cobre `meta function`/`const` no corpo) |
| E4212 | §7 | `lower.rs:1049` | `build_input_network.tn` | OK |
| E4213 | §7 | `check.rs:1874` | `const_not_constant.tn`, `tests/phase45/const_aggregate_init.tn` | OK |
| E4214 | §7 | `check.rs:2774`; `lower.rs:1095,1103` | `const_staging_bad.tn` | OK |
| E4311 | (Phase 43) | `loader.rs:1442` | `tests/modules/generated_import.tn` | OK (fora de §7; órfão em relação à spec 42) |
| E4804 | (Phase 48) | `check.rs:15620` | `tests/methods/generic_method_where_violation.tn` | OK |

## 3. Verificação do banner

| Afirmação | Veredicto | Evidência |
|---|---|---|
| "Done — All three layers land" | Parcialmente falsa | Camada C só pré-passe sintático (sem deps/transação); DoD §9.3 não cumprido. Os "recorded deferrals" cobrem worklist, não o cache/transação (não citados) |
| inc.1: where/predicates; E4201/E4203/E4204; where genérico "deferred" | Verdadeira, com falha | deferral sem recheck em instanciação (G42-2) |
| inc.2: `when` com HIR inline e seleção na monomorfização | Verdadeira | testes `when.tn`, `when_in_for_type.tn` |
| inc.4/5/6/12: const, meta fn single-return, let/if, loops | Verdadeira | `exec_meta_stmts`; `meta_body.tn`, `meta_loops.tn`; E4207 por iteração (`check.rs:9742,9762`) |
| inc.7: array length const; E4214; "fixed size_align Array/Slice arms" | Verdadeira (1ª parte); 2ª não verificável | `const_staging.tn`; `ty/src/layout.rs` não lido |
| inc.9: items_with_attribute determinístico; file = E4209; network = E4212 | Verdadeira, mas "number of items carrying the attribute" é imprecisa | G42-3 |
| inc.10: "Every declaration in the body is generated"; E4208; E4209; E4211 | Verdadeira p/ declarações; E4211 incompleto | G42-1 |
| inc.11: direct self call → E4210 at resolution | Verdadeira | `lower.rs:1946` |
| inc.13/14/15 | Verdadeira (13,14 testadas); 15 UNVERIFIED | `predicate_implements.tn`; construtores `vec<T,N>(…)` não rastreados nesta sessão |
| "method where landed via Phase 48 I1-B, E4804" | Verdadeira | `check.rs:15620`, testes methods |
| "const generics: language has no const generic parameters; owner G14" | **FALSA/STALE** | `crates/ty/src/const_generic.rs` (`ConstTerm`), `check.rs:8455` `const_map`, `resolve/lower.rs:1079` `res.const_params`, `tests/arrays/const_generic_*.tn` (Phase 54/47) |
| §13.2 refs `tables.rs:27`, `layout.rs:245`, `meta.rs:29`; §13.3 `loader.rs:1133` | STALE (números) | reais: `tables.rs:44`, `layout.rs:331`, `meta.rs:29` ok, `loader.rs:1423` |
| §13.2 "`MetaResult` is Int\|Str\|Bool" | não verificado | — |
| "Outputs: unified query graph with iterative worklist" (cabeçalho) | FALSA como "Done" | §13.3 admite ausência |

## 4. Design ↔ spec

- Ver `design-structural-meta-build.md`. A spec não cobre: `T.Variants`/`meta.enum_*` (declarado em §13), enum introspection; `compile_error` só mencionado em §4 sem regra/diagnóstico.
- Contradições internas: §2/§13.1 "const generics bloqueadas" vs. implementação de `const_params` (Phase 54); §6.7 (gerador não declara Meta/Build) vs. checagem que ignora `meta function`.
- OPEN em §12: "grammar exata", "requires em Phase 40 vs 42" — **fechada de fato**: `requires`/`ensures` implementados em Phase 45 (`tests/phase45/contract_*`); "type predicate antes de 42" — implementado aqui.

## 5. Qualidade da spec

| Item | Nota | Falta |
|---|---|---|
| modelo de dados | 1 | tipos de §3 não correspondem ao código (ConstVal/MetaInfo); `Target`/`Features` indefinidos |
| algoritmo por pass | 1 | §5 descreve worklist inexistente; avaliador real (ConstVal) não descrito |
| exemplo trabalhado | 0 | nenhum exemplo fonte→estágios; o único (§4 CRC) não é implementável hoje |
| tabela de erros | 1 | E4205 inatingível; E4206/E4209 semântica mais larga do que emitido |
| interfaces entre estágios | 1 | pré-passe `expand_generators` não aparece em §4/§5 |
| critérios de aceite | 1 | DoD §9 não mensurável (sem teste por item) |

## 6. Gaps candidatos

| Gap | Classe | Regra(s) | Sev. | Dono |
|---|---|---|---|---|
| G42-1 `meta function`/`const` (e `@attr`-itens) dentro de `build generator` são expandidos sem E4211 (`lower.rs:1014-1025` lista só BuildInput/BuildGenerator/TypePredicate; `expand_generators` clona tudo) | impl-defect | P42.6.7, §11.7 | alta (aceita silenciosamente) | resolve |
| G42-2 `where` livre com operando ainda genérico → `eval_predicate`=None → aceito (`check.rs:8455`/`8653`); sem recheck na instanciação (`where_clauses` não é lido fora de `check.rs`); métodos (E4804, `15592`) têm regra mais forte (`caller_guarantees_property`) | impl-defect | P42.1 banner inc.1, Layer A | alta | ty |
| G42-3 `items_with_attribute` ignora itens `export`/`internal` e `Class/Enum/Interface/Extend` (`check.rs:1789-1801`); retorna valor errado sem erro | impl-defect | banner inc.9 | alta | ty |
| G42-4 `const`/meta fn lê `let` global mutável (`check.rs:9310` `DefKind::Global` → `global_values`) sem diagnóstico; valor compile-time diverge do runtime | impl-defect/spec-defect | P42.4.post2 | média-alta | ty / Phase 45 |
| G42-5 E4208 sem teste; E4205 nunca emitido | test-missing / spec-defect | §7 | baixa | tests / spec |
| G42-6 meta fn genérica (`<T>`) aceita na sintaxe, avaliação falha como E4213 enganoso | spec-defect | P42.3.u2 | média | ty |
| G42-7 Banner "Done"; cache/transação/dependências observadas ausentes sem gatilho próprio (só worklist em §13.3) | spec-defect | P42.3.u3/u4, P42.5.6/7 | média | docs |
| G42-8 `expand_generators` continua após falha parcial (não transacional); `inputs` ignorados | impl-defect | P42.5.6 | média | resolve |
| G42-9 const aggregate (§4 CRC table) não suportado (E4213) | design-open (G10) | P42.4.u1 | média | ty |
| G42-10 Banner afirma "no const generic parameters" — stale | spec-defect | banner | baixa | docs |
| G42-11 `when (A == B)` entre dois nomes de tipo é aceito e é sempre falso (mesmo para o mesmo tipo): o braço nunca é tomado, sem diagnóstico. Probe `probes/A42-11.tn` | impl-defect | P42.3.u1 | média | ty |

## 7. Dados de conversão para v2

- Para `docs/status/phase-42.md`: banner inteiro linhas 3–~110 (incrementos 1–15, "Pending/blocked"), §13 inteira (disposição G10) — mover como status; manter em spec só §13.4 como decisões OPEN.
- Mapa de código: Layer A — `parser/pat_ty.rs` (predicado) → `resolve/lower.rs:resolve_predicate/1180` (DAG) → `ty/check.rs:eval_predicate` → `hir` inline + seleção em monomorfização (`hir/lower.rs`, não lido). Layer B — `parser/item.rs:parse_const_item`/`pending_meta` → `resolve_fn`/`current_meta_fn` → `ty/check.rs:eval_meta_call/exec_meta_stmts` + `ConstVal`. Layer C — `parser:parse_build_capability` → `resolve/loader.rs:expand_generators` (sintático) → `lower.rs` validação → `check.rs:1784` (valor de input).
- Falta criar: `MetaCacheEntry` (chave: `DefId`+`GenericArgs`+valores), campo de orçamento de memória, caminho para `ConstVal::Aggregate` em `const`, recheck de `where` em `hir::monomorphize`.
- Exemplo sugerido: `tests/meta/build_generator.tn` + `meta_functions.tn` (verificáveis hoje).
- Incógnitas: semântica de `Target/Features` em meta fn; se `items_with_attribute` deve atravessar módulos (o loader mescla crates? não verificado).
