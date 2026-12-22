# Auditoria — Phase 48 Métodos genéricos e extensões genéricas

## 0. Cabeçalho

- spec: `docs/plans/phase-48-generic-methods-extensions.md`, Revision 11 ("frozen"); 440 linhas. Feature Plan: `docs/plans/phase-48-generic-methods-extensions-plan.md` (148 linhas, "Status: PARTIALLY READY … not a frozen phase").
- banner (1ª frase): "Partial — the specification is frozen; implementation is staged (rev 9 adds the associated-function surface, landed): I1-A … landed, I1-B … landed (rev 5), I1-C … landed (rev 8), I4 … landed (rev 6), I2 … landed (rev 8), while I3 const-generic (blocked on Phase 54) remains."
- designs: `docs/design/typednative_phase_48_generic_methods_generic_extensions.md` (Draft Rev 2; §§ citados pelo plano: 1–12, 13–24, 25–29, 30–32, 45–47, 50–54), `docs/design/typednative_phase_48b_generic_methods_generic_extensions.md` (draft separado, ver design-*.md).
- código: `crates/resolve/src/lower.rs` (E4801/E4802/E4807, ~455/1414/1469/1553), `crates/ty/src/check.rs` (`check_extension_call`~14663, `check_qualified_extension_call`~14490, `extension_is_active`~14574, `report_inactive_extension`~14591, `extension_candidates`~1300, E4803~14770, E4804~15620, E4805~14824, E4809~3550, E4810~12864, E2506~2171), `crates/driver/src/pipeline.rs:~843` (`check_extension_visibility`), `crates/parser` (export/`extend Name for`), `crates/resolve/src/stdlib.rs` (prelude `map_error`).
- testes: `tests/methods` (63 arquivos, 40 `.tn`), `tests/modules/{extend_*,named_ext_*,for_*_inactive}` (≈15), `tests/generics` (15), `tests/arrays/const_generic_{extend,predicate,when}.tn`, `tests/classes/generic_virtual.tn`, `tests/interfaces/not_object_safe_generic.tn`; unit tests em `check.rs`.

## 1. Inventário de regras

| ID | Regra | Fonte | Veredicto | Evidência | Nota |
|---|---|---|---|---|---|
| P48.5.1.1 | `extend` é o único construto; `extends`/`implements` inalterados | §5.1.1 | OK | parser; `tests/methods/extend_basic.tn` | |
| P48.5.1.2 | genérico de bloco inferível pelo receptor, senão E4801 | §5.1.2 | OK | `resolve/lower.rs:1414`; `generic_extension_uninferable.tn` | |
| P48.5.1.3 | genérico de método não sombreia o de bloco (E4802) | §5.1.3 | OK | `resolve/lower.rs:1469,1553`; `generic_extension_shadow.tn` | |
| P48.5.1.4 | métodos genéricos em extend/implements/class/interface | §5.1.4 | OK | `generic_method.tn`, `generic_method_class.tn`, `generic_method_interface_{default,impl}.tn` | |
| P48.5.1.5 | `export extend` sem nome → E4807 | §5.1.5 | OK | `resolve/lower.rs:455`; `export_anonymous_extension.tn` | |
| P48.5.1.6 | métodos homônimos não formam overload | §5.1.6 | UNTESTED | `check.rs:1300` (`entry().or_insert` mantém o 1º) — sem diagnóstico de duplicata verificado | a duplicata fica silenciosamente ignorada: ver G3 |
| P48.5.1.7 | `extend` não implica `implements`, layout ou slot virtual | §5.1.7, §6.6 | UNTESTED | por construção (tabelas separadas); nenhum teste afirma | |
| P48.5.1.8 | função associada (1º param ≠ `self`), `Type.name(args)`, sem gating de ativação | §5.1.8, §5.6 rev 9 | OK | `check.rs:~1296 static_methods`; `associated_function.tn`, `associated_function_arity.tn` (E0303) | |
| P48.5.3.a | seleção receptor-primeiro (10 passos) | §5.3 | PARTIAL | `check.rs:check_extension_call` implementa 3–8; passo 9–10 ok | ordem exata dos passos não verificada p/ inferência de método antes de predicado de extensão (UNVERIFIED) |
| P48.5.3.b | predicado de extensão falho → E4803 com predicado e const inferido | §5.3, §7 | DEVIATES | `check.rs:14770`: mensagem fixa, nota aponta só a declaração; **não nomeia o predicado falho nem os valores const** | spec §7: "candidate shown with the failed predicate and inferred const values". `generic_extension_predicate_violation.tn`, `…_where_*` testam o código, não o conteúdo |
| P48.5.3.c | `where` de método falho → E4804 | §5.3/§5.4 | OK | `check.rs:15620`; `generic_method_where_violation.tn` | `generic_method_class_where_violation.tn` ainda usa E4201 (classe): ver nota §3 |
| P48.5.3.d | dois candidatos no mesmo tier → E4805; nenhuma prioridade | §5.3, §5.5 | OK | `check.rs:14824`; `generic_extension_ambiguity.tn`, `layers/comparison_extension_ambiguity.tn` | |
| P48.5.3.e | métodos inerentes não superam extensões ativas (empate → E4805) | §5.3 último bullet | DEVIATES | `check.rs:13060–13090`: `find_method(def,name)` retorna o 1º registrado; se não for extensão, segue o caminho inerente sem considerar candidatos de extensão | sem teste de colisão inerente × extensão; ver G2 |
| P48.5.4.a | predicado de extensão gate de aplicabilidade, não de validade | §5.4 | OK | `generic_extension_predicate.tn`, `…_violation.tn` | |
| P48.5.4.b | `<T: I>` ≡ `where T.Implements(I)` (E4203) | §5.4 | OK | `generic_extension_primitive_bound.tn`, `…_where_primitive.tn` | E4203 emitido em parser/resolve, não em `ty` |
| P48.5.4.c | predicados const (Phase 54 §23), sem executar código de usuário | §5.4 | PARTIAL | `tests/arrays/const_generic_predicate.tn` (run-pass); sem compile-fail E4803 com const | ver G4 |
| P48.5.4.d | membros genéricos de grupo `overload` ranqueados (E4808 levantado) | §5.3 I1-B | OK | `generic_method_overload_rank.tn`; E4808 sem emissor (correto, "lifted") | E4808 permanece na tabela §7 da spec como declarado-nunca-emitido |
| P48.5.5.a | genéricos repetidos = igualdade estrutural | §5.5 | OK | `generic_extension_repeated.tn`, `generic_extension_repeated_mismatch.tn` (E2801) | |
| P48.5.5.b | acesso do receptor faz parte da aplicabilidade (E2803) | §5.5 | OK | `extension_access_blocked.tn`, `extension_access_filter.tn`, `receiver_access_*.tn` | |
| P48.5.6.a | conjunto ativo = local ∪ imports explícitos de extensão nomeada exportada ∪ packs do módulo do próprio tipo (rev 15) | §5.6 | OK | `check.rs:extension_is_active`; `resolve/src/lower.rs::finalize_extensions`; `named_ext_explicit_import.tn`, `same_module_pack_module_import.tn` (as três fontes); `extend_not_imported.tn` (caminho qualificado sem import, E4806) | - |
| P48.5.6.e | ativação **same-module** (rev 15): pack do módulo do tipo ativa com import do módulo ou de um nome dele (alias e item de grupo contam); pack estrangeira continua E4806/E5004; importar só o módulo re-exportador não ativa | §5.6 | OK | `resolve/src/lower.rs` (`finalize_extensions`, `reached_sources`, `implicit_packs`); `extension_receiver` em `lower.rs:Item::Extend` | `same_module_pack_module_import`, `same_module_pack_name_import`, `ext_pack_module_alias`, `ext_pack_group_import`, `same_module_pack_explicit_import` (forma antiga segue legal), `for_index_same_module`, `for_protocol_same_module` (os hooks de laço leem o mesmo conjunto); estrangeira: `named_ext_containing_module_inactive`, `for_index_inactive`, `for_protocol_inactive`, `library_foreign_pack_e5004`, `adapter_pack_still_opt_in_e5004`; re-export: `re_export_pack_name`, `re_export_module_only_e4806` | premissas medidas antes da spec: `import std.fs as f;` + `f.OpenOptions(...)`/`o.validate()` = exit 0 (alias qualifica tipo, construtor e receptor); a pack so declara `validate` - nao existe `OpenOptions.new()`, entao a fixture de alias usa `validate`; `LM.load(...)` e **E2801** (metodo associado qualifica-se pelo tipo receptor, nao pela pack) e `std.dynlib.Library.load` compila so com `import std.dynlib;` (associado nao precisa de ativacao; nenhum site chama `.symbol`, entao os 9 imports de `std.dynlib` - 5 `LibraryMethods` + 4 `LibraryOpen` - eram inertes); `tests/surface/import_group.tn` e **vazia** e vai ser re-baseada em `LM.symbol` (metodo de receptor, exit 0); colisoes local vs pack implicita no corpus: **0** |
| P48.5.6.f | **sem precedência** (rev 15): pack implícita e pack local são o mesmo tier, então duas candidatas aplicáveis são **E4805**; qualificar uma delas é a saída (§5.8) | §5.6, §5.4 | OK | `check.rs` (tie existente, `E4805`) | `same_module_pack_ambiguous_e4805`; colisões local vs pack implícita no corpus: **0** (medido) | |
| P48.5.6.b | alias preserva identidade; um candidato | §5.6, §6.1 | OK | `named_ext_alias_dedup.tn` | |
| P48.5.6.c | não transitivo; reexport/wildcard rejeitados (Fase 43) | §5.6 | OK | `extend_nontransitive.tn`, `re_export.tn` | |
| P48.5.6.d | isenção de prelúdio: só `Result.map_error` | §5.6 rev 7, §5.12 | PARTIAL | `res.global_extensions`; `result_map_error*.tn` | `global_extensions` é um conjunto geral: a restrição "única isenção" não é afirmada por teste/assert; `E5004` (Fase 50) aparece como segundo caminho (`check.rs:report_inactive_extension`) |
| P48.5.7 | anônima só local; nomeada local qualificada; exportada importável | §5.7 | OK | `named_ext_not_exported.tn`, `named_ext_hidden_owner.tn`, `named_extension_qualified.tn` | |
| P48.5.8.a | chamada qualificada `Name.m(x)` / `module.Name.m(x)` sem ativar dot-lookup | §5.8 | OK | `check_qualified_extension_call`; `named_ext_qualified_without_activation.tn` | |
| P48.5.8.b | chamada qualificada valida receptor, acesso, predicados, args | §5.8 | UNTESTED | código em `check_qualified_extension_call` → `check_extension_call(…,false)`; sem fixture negativa qualificada (predicado/acesso) | |
| P48.5.9 | resolução no ambiente de definição; imports do chamador não adicionam candidatos | §5.9, §6.2, §12.12 | UNTESTED | `check_extension_call` usa `span.src` do site da chamada no corpo genérico (`extension_is_active(ext, span.src)`), logo definition-site por construção; **nenhum teste** com dois chamadores de imports distintos (§9 linha 6) | `rg "definition-site" tests` = 0 |
| P48.5.9.v | visibilidade ≠ aplicabilidade | §6.3 | UNTESTED | idem | |
| P48.5.10.a | despacho estático/monomorfizado | §5.10 | OK | `generic_method*.tn` run-pass em ambos backends (diferenciais em `driver/tests/codegen.rs`) | |
| P48.5.10.b | interface com método genérico não forma valor dinâmico (E2506) | §5.10 | OK | `check.rs:2171`; `interfaces/not_object_safe_generic.tn` | |
| P48.5.10.c | método de classe genérico não `virtual`/`override` (E4809) | §5.10 | OK | `check.rs:3550`; `classes/generic_virtual.tn` | |
| P48.5.10.d | genérico de interface via `T: I` → E4810 | §5.10 | DEFERRED | `check.rs:12864`; `generic_method_bound_call_deferred.tn` | restrição v1 com diagnóstico; dono "I1-C follow-up" sem gatilho verificável |
| P48.5.12 | `Result.map_error<E2>` prelúdio: só resíduo, zero overhead, `move` do erro | §5.12, §12.16 | OK | `check.rs:454,13303`; `result_map_error.tn`, `result_map_error_noncopy.tn`, `result_map_error_non_result.tn` | "injetada como item sintético" verificada indiretamente (`stdlib.rs` menciona map_error só em comentários; declaração real não localizada em `stdlib.rs` → UNVERIFIED o local da injeção) |
| P48.I3 | extend const-genérico + predicados const | §14 I3 | OK (código) / STALE (spec) | `tests/arrays/const_generic_{extend,predicate,when}.tn` (run-pass) citam "Phase 48 I3" | banner e §14 afirmam "blocked on Phase 54" — falso |
| P48.6.7 | todo despacho estático; sem registry | §6.7 | OK | — | |
| P48.8 | migração Fases 24/43 (big-bang) | §8 | OK | testes `modules/named_ext_*`; `check_extension_visibility` | CHANGELOG/README não verificados aqui |

## 2. Diagnósticos

| Código | Declarado (§) | Emitido em | Teste | Veredicto |
|---|---|---|---|---|
| E4801 | §7 | `resolve/src/lower.rs:1414` | `generic_extension_uninferable.tn` | OK |
| E4802 | §7 | `resolve/src/lower.rs:1469,1553` | `generic_extension_shadow.tn` | OK |
| E4803 | §7 | `ty/src/check.rs:14770` | 4 fixtures em `tests/methods` | PARTIAL (conteúdo, ver P48.5.3.b) |
| E4804 | §7 | `check.rs:15620` | `generic_method_where_violation.tn`; `layers/core_array_resize_*` | OK |
| E4805 | §7 | `check.rs:14824` | `generic_extension_ambiguity.tn` | OK |
| E4806 | §7 | `check.rs:14506,14554,14637` | `tests/modules/{extend_not_imported,named_ext_not_exported,named_ext_containing_module_inactive,for_*_inactive}.tn` | OK |
| E4807 | §7 | `resolve/lower.rs:455` | `export_anonymous_extension.tn` | OK |
| E4808 | §7 | nenhum (levantado I1-B) | nenhum | declarado, nunca emitido (intencional; remover/anotar na spec) |
| E4809 | §7 | `check.rs:3550` | `classes/generic_virtual.tn` | OK |
| E4810 | §7 | `check.rs:12864` | `generic_method_bound_call_deferred.tn` | OK |
| E2506 | reutilizado | `check.rs:2171` | `interfaces/not_object_safe_generic.tn` | OK |
| E4201 | reutilizado (I1-A) | `check.rs:8656` | `generic_method_class_where_violation.tn` | DEVIATES: spec diz que I1-B emite E4804; classe ainda usa E4201 |
| E5004 | (Fase 50) | `check.rs:report_inactive_extension` | `tests/layers` | órfão desta fase: substitui E4806 p/ extensões de biblioteca; spec 48 §7 não cita |
| E0303 | §5.1.8 (rev 9) | `check.rs:8425,8523` | `associated_function_arity.tn` | OK |

## 3. Verificação do banner

| Afirmação | Veredicto | Evidência |
|---|---|---|
| "specification is frozen at Revision 8" (§14, 1ª frase) | FALSA/STALE | cabeçalho diz Revision 11; §14 não foi atualizado |
| "I3 const-generic (blocked on Phase 54) remains" | FALSA (STALE) | `tests/arrays/const_generic_extend.tn` e `const_generic_predicate.tn` (rodam, citam "Phase 48 I3") |
| "I1-A … landed" | verdadeira | `generic_method*.tn` |
| "I1-B … E4804 landed" | PARCIAL | E4804 vale p/ struct/extend; `generic_method_class_where_violation.tn` ainda espera E4201 |
| "I1-C … E2506/E4809/E4810 landed" | verdadeira | ver §2 |
| "I2 … landed (rev 8)" | verdadeira | `tests/modules/named_ext_*` |
| "I4 `Result.map_error` landed" | verdadeira | `result_map_error*.tn` |
| "I5 associated functions landed (rev 9)" | verdadeira | `associated_function*.tn` |
| rev 10: receptor genérico qualificado por tipo "Wrap<i32>.make(7)" monomorfiza p/ i32 | verdadeira (indireta) | `generics/explicit_type_args_qualified.tn` — não confirmado como cobrindo este exato caso → UNVERIFIED |
| rev 11 / P50-I4-R3 reatribuída a defeito da Phase 22 | não verificável aqui | texto de outra fase |
| Plan: "PARTIALLY READY", P48-12b "OPEN (bounded)" | STALE | spec §8 diz "P48-12b closed"; Plan nunca atualizado |

## 4. Design ↔ spec

- Lacunas da spec (design cobre, spec resumiu): design §§6–8 (const predicates e normalização) apenas remetem à Fase 54; design §§45–47 (`ExtensionDecl`, `ModuleResolutionEnv`, HIR) deliberadamente internos; design §54 (diagnóstico "qualificar a extensão") só como contextual help.
- Contradição interna: spec §7 rótulo E4808 "(I1-A v1 restriction; lifted in I1-B)" ainda listado como código ativo; spec §14 "frozen at Revision 8" × header rev 11.
- Spec × código: E4803 "mostra predicado e const inferido" não é cumprido (P48.5.3.b); "inerente não supera extensão" não é cumprido (P48.5.3.e).
- Decisões OPEN: §13 orphan/coherence cross-package: aberto, sem código assumindo resposta (nenhuma checagem de coerência verificada). P48-12b: **fechada** (§8) mas Plan diz OPEN.
- Decisão assumida por código sem registro: `E5004` para extensões de biblioteca em lugar de E4806 (Phase 50).

## 5. Qualidade da spec

| Item | Nota | Falta |
|---|---|---|
| modelo de dados concreto | 2 | §3 claro (`ExtensionDecl`, `MethodInstanceId`), neutro |
| algoritmo por pass não trivial | 1 | §5.3 lista passos, mas sem unificação de padrão de receptor (algoritmo estrutural, repetidos), nem estratégia A/B de §5.9 concretizada |
| exemplo trabalhado atravessando estágios | 1 | §9 tem cenários, mas nenhum fonte→HIR→MIR |
| tabela de erros completa | 1 | E4808 obsoleto; E4201/E5004/E0303 reutilizados mas dispersos; sem estágio por código |
| interfaces entre estágios/crates | 1 | §4 por fase, não por crate; quem emite E4801/E4802 (resolve) vs E4803+ (ty) não dito |
| critérios de aceite | 1 | DoD §10 é "especificado", não testes; sem mapa regra→teste |

## 6. Gaps candidatos

| Gap | Classe | Regra(s) | Sev. | Dono |
|---|---|---|---|---|
| G1 E4803 sem predicado falho/valores const (diagnóstico incompleto) | impl-defect | P48.5.3.b | baixa | `ty/check.rs:14770` |
| G2 método inerente (classe/impl) vs extensão homônima: o 1º registrado vence silenciosamente (`or_insert`), sem E4805; contradiz §5.3 | impl-defect | P48.5.3.e, P48.5.1.6 | **alta** (aceita silenciosamente, escolhe alvo diferente do especificado) | `ty/check.rs:~1300,13060` |
| G3 duplicata de método homônimo em dois `extend` do mesmo tier aplica `or_insert`; só `extension_candidates` guarda ambos — se um for não-extensão ganha ocultando o outro | impl-defect | P48.5.1.6 | média | `ty/check.rs` |
| G4 sem compile-fail para predicado const em E4803; sem teste de chamada qualificada negativa | test-missing | P48.5.4.c, P48.5.8.b | média | `tests/methods`, `tests/arrays` |
| G5 sem teste de resolução definition-site com imports diferentes (invariante 2 / decisão 12) | test-missing | P48.5.9, §6.2 | média | `tests/modules` |
| G6 spec/banner/§14 e Plan STALE (Revision 8, I3 bloqueada, P48-12b OPEN, E4808) | spec-defect | — | média | docs |
| G7 `generic_method_class_where_violation.tn` espera E4201 (E4804 não unificado p/ classe) | impl-defect | P48.5.3.c | baixa | `ty` |
| G8 E4810 deferido sem gatilho verificável | spec-defect | P48.5.10.d | baixa | Fase 48 |
| G9 `global_extensions` não restrito a `map_error` (invariante "única isenção" sem teste/assert) | test-missing | P48.5.6.d | baixa | `resolve` |

## 7. Dados de conversão para o formato v2

- Mover para `docs/status/phase-48.md`: linha 3 (rev-history revs 1–11, ≈4 KB) e linha 4 (Implementation status); §14 inteiro (tabela de incrementos e a frase "frozen at Revision 8"); trechos "I1-A (rev 3)…/I1-B (rev 5)…/I1-C (rev 8)" de §5.3, §5.4, §5.10 e a linha de E4804/E4808 em §7 (manter só a regra final: E4804 emitido, E4808 removido).
- Mapa de código p/ não-OK:
  - P48.5.3.e/G2: `ty/src/check.rs` — registro em `tables.methods` (`entry().or_insert`) e lookup `find_method` → mudar para coletar `{inherent ∪ extension_candidates}` num único tier antes de `check_extension_call`. Tipos: `extension_candidates: HashMap<(DefId,Symbol),Vec<DefId>>`, `method_extension`.
  - P48.5.3.b: `check_extension_call` guarda `predicate_blocked: Option<Span>`; faltam o `Predicate` falho e o `const_map` (já existe `const_map` na tupla de aplicáveis).
  - P48.5.9: nenhum código novo; falta teste de duas unidades com imports diferentes.
- Exemplo trabalhado sugerido: `extend<T> Box<T> { function map<U>(self, f: function(T): U): Box<U> }` com `Box<User>.map(to_name)` → candidatos `extension_candidates` → unificação `Box<T>` → `call_substs` → `instances` → monomorfização em C/LLVM (verificável em `tests/methods/generic_extension.tn`).
- Incógnitas: (a) estratégia A/B de §5.9 efetivamente usada (por construção A via `span.src`); spike só para confirmar com generics aninhados entre módulos; (b) coerência cross-package (§13) não spec'ada.

## Resumo (contagens)

OK 29 · UNTESTED 5 · PARTIAL 4 · MISSING 0 · DEVIATES 2 (+1 diagnóstico E4201) · STALE 1 (I3; mais 3 itens STALE no banner) · DEFERRED 1 · UNVERIFIED 2 (total 44 linhas).
