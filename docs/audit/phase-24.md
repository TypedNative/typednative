# Auditoria — Phase 24 Interfaces / Extensions / Method Calls / Overloads

## 0. Cabeçalho
- spec: `docs/plans/phase-24-interfaces-extensions-overloads.md`, Revision 15 (frozen). Banner: "Partial — interfaces, `implements`, `extend`, method calls, explicit overload groups (free functions and `extend` methods), default methods, `<T: I>` bounds, custom `for...of` iteration via a `next` protocol, custom `for...in` via a `len` protocol, access-compatibility overload filtering, …".
- designs: `docs/design/interfaces-inheritance-dispatch.md` (ver `design-interfaces-inheritance-dispatch.md`), `docs/design/class-memory-model.md`.
- código verificado: `crates/ty/src/check.rs` (monolito ~17k linhas: `check_for` L5215-5280, `check_binary` L7587, resolução de método L13225-14850, overload L14240-14420 e L15480, bounds L15191-15240/L15540-15570, impl/coerência L4415-4560), `crates/resolve/src/lower.rs` (E2703 L950, "not an interface" L1155), `crates/mir/src/data.rs` (`Rvalue::InterfaceCall{arg_access}` L756).
- testes: `tests/interfaces` (≈45 arq.), `tests/overload` (≈22), `tests/methods` (≈60), `tests/access/for_in_struct.tn`; Rust: `crates/driver/tests/codegen.rs` (`generic_bounds_static_dispatch`, `constrained_generic_overload_ranking`, `interface_value_by_ref_differential`, `generic_interface_*`).

## 1. Inventário de regras

| ID | Regra | Fonte | Veredicto | Evidência | Nota |
|---|---|---|---|---|---|
| P24.3.u1 | Modelo `Interface/Impl/Extension/MethodTable/OverloadGroup` | §3 | DEVIATES | tabelas reais: `tables.interfaces` (`info.methods/supers`), `method_extension`, `method_overloads`, `extensions`, `interface_method_order` (`check.rs:4430,13237,14707`) | Nomes/campos da spec não existem; `InterfaceMethod.access` chama-se `recv_access` |
| P24.4.u1 | `resolve_interfaces/resolve_method_call/resolve_overload/resolve_for_lower` | §4 | STALE | nenhum símbolo com esses nomes (`rg`); lógica inline em `check.rs` | |
| P24.4.post1 | Todo `x.m()` liga-se a um DefId ou diagnóstico | §4 | OK | `check.rs:13294/14610/14798` (E2801), retorno de erro com `types.insert(node,error)`; `tests/methods/unknown_method.tn` | |
| P24.5.1.1 | Método sem corpo = obrigatório; com corpo = default | §5.1 | OK | `find_default_method` `check.rs:4600`; `tests/interfaces/default_method.tn(+.expected)` | |
| P24.5.1.2 | `interface Y extends X1,X2` achata contrato | §5.1 | OK | `check.rs:4430 info.supers`; `tests/interfaces/interface_extends.tn`, `interface_inherits_requirement.tn` | |
| P24.5.1.3 | Conformidade explícita; `extend` não implica | §5.1/§6.2-3 | OK | `check.rs:4479 E2501`; `tests/interfaces/missing_method.tn` | Teste "extend não conforma": não localizado → UNTESTED nesse aspecto |
| P24.5.1.4 | Todo método obrigatório presente (E2501), assinatura compatível (E2505) | §5.1/§7 | OK | `check.rs:4479,4491`; `tests/interfaces/missing_method.tn`, `signature_mismatch.tn` | |
| P24.5.1.5 | Acesso do receptor não pode ser reforçado (E2502) | §5.1/§6.4 | OK | `check.rs:3670,4504`; `tests/interfaces/receiver_access.tn` (E2502) | |
| P24.5.1.6 | Default method monomorfizado por tipo (Self=concreto) | §5.1 | OK | `check.rs:13235-13292 default_calls`, `instances.push`; `default_method.tn`, `methods/generic_method_interface_default.tn` | |
| P24.5.2.1 | `extend` ativo só se local/importado (Phase 48 §5.6) | §5.2/§6.9 | OK | `check.rs:14707-14760` (`match_extension_receiver`, E4805/E4806); `methods/export_anonymous_extension.tn`, `named_extension_qualified.tn` | Dono da prova é a fase 48 |
| P24.5.2.2 | `extend` desaparece no HIR (métodos viram funções associadas) | §5.2 | UNVERIFIED | não rastreado em `hir/src/lower.rs` nesta rodada | |
| P24.5.2.3 | Metodos no corpo de `struct` = `extension` anonima do tipo (S21, rev 26) | §5.2/§5.3 | OK | `ast::StructDecl::methods`; `resolve::lower::resolve_method`; `ty::check::collect::collect_inherent_method` (metodo inerente; associada sem receptor via `static_methods`/`assoc_functions`); `hir::lower` usa `lower_method_with_receiver_generics` | `tests/layers/struct_methods.tn`, `tests/classes/associated_function_in_body.tn`, `tests/layers/struct_method_virtual_e2605.tn` | |
| P24.5.3.1 | Ordem de resolução: (1) inerente/extension, (2) `implements`, (3) função livre com 1º param = receptor (UFCS) | §5.3 | PARTIAL | tiers 1-2 em `check.rs:13225-13300` (+ `check.rs:14707` extensões). Tier 3: `rg -i ufcs crates` vazio; caminho final de struct sem método/campo/default = E2801 (`check.rs:13294`) | Forma `x.f()` p/ função livre `f(x)` aparentemente MISSING, mas diagnosticada (E2801), não silenciosa; sem teste |
| P24.5.3.2 | Acesso no receptor satisfeito; fraco → E2803 (concreto, implements, default, interface value) | §5.3 | OK | `check.rs:14142,14400,14788`; `tests/interfaces/receiver_access_*.tn`, `methods/receiver_access_write_self.tn`, `receiver_access_move_self.tn` | |
| P24.5.3.3 | Elemento default de `for` = `read`; `write self` via elemento → E2803 | §5.3 | OK | `tests/interfaces/receiver_access_loop_element.tn` | |
| P24.5.3.4 | `write` param em chamada por interface value passa por referência (rev 14) | §5.3 | OK | `mir/src/data.rs:756 arg_access`; `codegen.rs:2471 interface_value_by_ref_differential` | Teste .tn próprio não localizado |
| P24.5.3.5 | Empate entre candidatos distintos = erro de ambiguidade (E2802) | §5.3/§6.6 | MISSING | `rg E2802 crates` vazio; extensões usam E4805 (`check.rs:14826`); `tests/layers/comparison_extension_ambiguity.tn` documenta a troca | Para empate inerente×implements×implements: UNVERIFIED (não há emissão) |
| P24.5.4.1 | `function f = overload {…}`; mesmo nome ≠ grupo implícito | §5.4 | OK | `resolve/src/lower.rs:950` E2703; `tests/overload/basic.tn(+.expected)`, `method_overload.tn` | |
| P24.5.4.2 | Pipeline: aridade, tipos, acesso, generics, bounds, conversões, especificidade | §5.4 | OK | `check.rs:14240-14420` (livres), `15480-15560` (extensões); `tests/overload/access_filter_*.tn`, `constrained_generic_*.tn` | |
| P24.5.4.3 | Ordem: exato > genérico restrito > conversão > genérico irrestrito | §5.4 | OK | `tests/overload/constrained_generic_rank.tn`, `codegen.rs:3325 constrained_generic_overload_ranking` | |
| P24.5.4.4 | Nenhum válido E2701; empate E2702 | §5.4 | OK | `check.rs:14247,14254`; `overload/no_match.tn`, `ambiguous.tn`, `constrained_generic_tie_stays_ambiguous.tn` | |
| P24.5.4.5 | Permissividade de acesso não desempata (E2702) | §5.4 | OK | `overload/access_filter_tie_stays_ambiguous.tn`, `free_param_access_tie_stays_ambiguous.tn` | |
| P24.5.4.6 | Literal de array de implementers é conversão permitida contra `[I]` | §5.4 | OK | `overload/interface_slice_literal_ranking.tn(+.expected)`, `…_rejects.tn` | |
| P24.5.5.1 | `<T: I>` bound; chamada via contrato; estática após instanciação | §5.5 | OK | `check.rs:15191-15240`; `interfaces/generic_bounds.tn`, `bound_not_satisfied.tn`; `codegen.rs:3416` | |
| P24.5.5.2 | Interface value satisfaz seu próprio bound; outra interface = E2201 | §5.5 | OK | `tests/layers/interface_value_bound.tn`, `generics/interface_bound_args_mismatch.tn` | |
| P24.5.5.3 | Receptor de bound checa acesso do contrato (E2803) (rev 15) | §5.5 | OK | `tests/interfaces/bound_receiver_access_denied.tn`, `bound_receiver_access_satisfied.tn(+.expected)` | |
| P24.5.6.1 | `for.of` custom via `next`; builtin inalterado; rev 25: uma colecao com `iter()` | §5.6 | OK | `ty/src/check/mod.rs` (`iter_protocol`/`next_protocol`), `hir::lower_for_protocol` | `interfaces/custom_iterator.tn(+.expected)`, `tests/layers/for_collection_iter.tn` (library `Set`, colecao do usuario e `coll.iter()`), `for_collection_iter_not_iterator_e2401.tn` | |
| P24.5.6.2 | `for…in` via `len`; struct não iterável (E2401) | §5.6/§6.7 | OK | `check.rs:5250`; `interfaces/custom_index.tn`; `tests/access/for_in_struct.tn` | |
| P24.5.6.3 | `for write` sem acesso mutavel ao elemento -> E2402 | §5.6 | OK | `ty/src/check/stmt.rs` (o protocolo custom recusa `for write`; a linha dizia MISSING e o emissor ja existia desde a rev 16) | `tests/interfaces/for_write_custom_iterator_e2402.tn` | |
| P24.5.6.4 | Coerência: ≤1 impl por (interface,tipo) → E2403 | §5.6/§6.8 | PARTIAL | `check.rs:4429,4464,4562`; testes só em `tests/layers/core_ops_*` (alvo `Deref`), nenhum duplicate-impl básico em `tests/interfaces` | |
| P24.6.1 | Sintaxe de uso inalterada | §6.1 | OK | idem | |
| P24.6.5 | Chamadas estaticamente despachadas / "no vtable emitted" | §6.5/§8 | STALE | fases 26/27 introduziram itables; spec §1/§9.5 de "sem vtables" vale só p/ chamadas estáticas | Teste "codegen: no vtable" inexistente |
| P24.11.rev11 | `==`/`!=` em enum/struct aceito sem lowering (gap declarado) | banner | DEVIATES | `check.rs:7598-7604 BinOp::Eq` só `self.expect(l,r)` → bool, sem exigir tipo comparável; `<`/`+`/`&` idem (L7605-7628) | **Alta**: aceita silenciosamente e miscompila (`icmp` em agregado) ou gera C inválido; banner só declara enum/struct |
| P24.12.u1 | Object safety (Phase 27) | §12 | STALE | implementada: `check.rs:2160-2176 E2506` | |

## 2. Diagnósticos

| Código | Spec | Emitido em | Teste | Veredicto |
|---|---|---|---|---|
| E2401 | §7 | `check.rs:5227,5250,5270` | `access/for_in_struct.tn`, `collections/range_bound_*` | OK |
| E2402 | §7 | nunca | nenhum | MISSING |
| E2403 | §7 | `check.rs:4429,4464,4562` | `layers/core_ops_*` (alvo); duplicate-impl: sem teste | PARTIAL |
| E2404 | §7 | nunca | nenhum | MISSING |
| E2405 | §7 | `check.rs:2914` | `interfaces/interface_empty_unsupported.tn` | OK |
| E2501 | §7 | `check.rs:4479` | `interfaces/missing_method.tn` | OK |
| E2502 | §7 | `check.rs:3670,4504` | `interfaces/receiver_access.tn` | OK |
| E2503 | §7 | nunca (E2403 cobre duplicata) | nenhum | MISSING/DEVIATES |
| E2504 | §7 | nunca no checker; `resolve/src/lower.rs:1155` "not an interface" usa outro código (UNVERIFIED qual) | nenhum com E2504 | MISSING |
| E2505 | §7 | `check.rs:4491` | `interfaces/signature_mismatch.tn` | OK |
| E2506 | §7 "invalid default-method override" | `check.rs:2171` com significado **object safety** | `interfaces/not_object_safe*.tn` | DEVIATES (significado trocado) |
| E2701/E2702 | §7 | `check.rs:14247-14254,14409-14416,15480-15487` | `overload/*.tn` | OK |
| E2703 | §7 | `check.rs:1369`, `resolve/lower.rs:950` | `overload/method_overload_member.tn` | OK |
| E2801 | §7 | `check.rs:13294,14610,14798` | `methods/unknown_method.tn` | OK |
| E2802 | §7 | nunca | só comentário em `layers/comparison_extension_ambiguity.tn` | MISSING |
| E2803 | §7 | `check.rs:14142,14400,14788` | `interfaces/receiver_access_*.tn` | OK |
| E2201+ | §7 "generic bound" | `check.rs:15233,15568` | `interfaces/bound_not_satisfied.tn` | OK; colide com E2201 da Phase 22 |
| E4801-E4807 | §7 (Phase 48) | `check.rs` (E4805 `14826`) | `tests/methods/*` | fora do escopo |

## 3. Verificação do banner (rev 15 → 2)

| Afirmação | Veredicto | Evidência |
|---|---|---|
| rev 15: bound receiver checa acesso por E2803 | verdadeira | `bound_receiver_access_denied.tn` |
| rev 14: `arg_access` em `InterfaceCall`; trampolim pega ponteiro | verdadeira (campo) / trampolim não lido | `mir/data.rs:756` |
| rev 13: `I<A>` satisfaz `T: I<A>`; outro interface não | verdadeira | `layers/interface_value_bound.tn` |
| rev 12: E2405 alocado | verdadeira | `check.rs:2914` |
| rev 11: `==` em agregado aceito sem lowering | verdadeira e **mais ampla**: nenhum operador relacional/aritmético valida tipo | `check.rs:7598-7628` |
| rev 10: `Result.map_error` | verdadeira | `tests/methods/result_map_error*.tn` |
| rev 7: constrained-generic ranking no resolver de grupo livre; `for` default `read` | verdadeira | `overload/constrained_generic_rank.tn`, `receiver_access_loop_element.tn` |
| rev 8 "membros genéricos não expressíveis" | STALE (superado pela fase 48, o próprio banner diz) | `methods/generic_method_overload_rank.tn` |
| rev 5: E2803 para chamadas simples (concreto/default/interface value) | verdadeira | testes acima |
| rev 3: `overload { }` em `extend`; E2701/2702/2703 | verdadeira | `overload/method_overload*.tn` |
| "Dependencies: Phase 22, 23" | não verificável | — |
| "static dispatch" em Outputs | STALE (fases 26/27) | — |

## 4. Design ↔ spec
- Spec cobre contrato; `docs/design/interfaces-inheritance-dispatch.md` (relatório próprio) é fonte de E2502/E2506 e de object safety; a spec 24 §7 tem E2506 com texto errado vs uso real (object-safety).
- Conflito: spec 50 §3.2 usa **E2802** (ambiguidade) que o compilador não implementa → substituto E4805 (documentado no teste).
- Abertas §12: operadores sobrecarregados, associated types — nenhum código assume resposta; `object safety` já resolvida (STALE).

## 5. Qualidade da spec
| Item | Nota | Falta |
|---|---|---|
| modelo de dados | 1 | nomes não correspondem às tabelas reais |
| algoritmo por pass | 1 | resolução de método sem pseudo-código de tiers 1-3 reais; banner carrega a semântica (≈ 70 linhas) |
| exemplo trabalhado | 0 | nenhum |
| tabela de erros | 1 | E2402/E2404/E2503/E2504/E2802 não emitidos; E2506 reinterpretado; E2201 colide |
| interfaces | 1 | nomes fictícios |
| critérios | 1 | "Custom behavior works" vago |

## 6. Gaps candidatos
| Gap | Classe | Regra | Sev. | Dono |
|---|---|---|---|---|
| `==`,`!=`,`<`,`+`… aceitam qualquer par de tipos iguais (struct/enum/class/interface) sem lowering | impl-defect | P24.11.rev11 | alta | ty/check `check_binary` (+ Phase 46/50 `Equatable`) |
| E2402 inexistente (`for write` sem mutabilidade) | impl-defect | P24.5.6.3 | alta/UNVERIFIED | `Checker::check_stmt` (`For`/`Of` arm) |
| E2802/E2503/E2504/E2404 nunca emitidos; spec 50 depende de E2802 | spec-defect | §7 | média | spec 24/48 |
| Tier 3 UFCS (função livre como método) ausente ou sem teste | test-missing | P24.5.3.1 | média | ty/check |
| E2506 e E2201 com significados diferentes da spec | spec-defect | §7 | média | spec 24 |
| E2403 duplicata simples sem teste em tests/interfaces | test-missing | P24.5.6.4 | média | tests/interfaces |
| Spec banner (~70 linhas) mistura estado e regras | plan-defect | — | baixa | restruturação v2 |
| (**fechado**, A24-08) `Box2<i32> implements I` (bloco `implements` com argumentos concretos de um tipo genérico) era aceito na declaração e falhava dentro dos métodos com E0301/E2505, porque `self` mantinha o `T` livre. Decisão do dono (rev 22): a conformidade é por **definição de tipo**, então argumentos concretos são **E2407** no cabeçalho do `implements` e os métodos do bloco não são checados (`rejected_implements`). Fixtures `tests/interfaces/implements_concrete_generic_e2407.tn` e `implements_generic_params_self.tn`; probe `A24-08` `rejects:E0301` -> `rejects:E2407`. A linha deste gap foi removida em algum momento e a nota ficou órfã em `closed.tsv`; restaurada aqui quando o verificador de ids passou a acusar órfãos | impl-defect | P24.5.2.3, rev 22 | média | ty `check` (`rejected_implements`) |
| (**fechado**, A24-09) Um método padrão de interface cujo corpo chama outro método padrão da mesma interface não resolvia para um implementador que não sobrescreve nenhum dos dois: a chamada ligada monomorfizada olhava só os métodos do próprio implementador e dava E9002 "unresolved bound method call". Corrigido em `mir/lower.rs` (`implementer_default`): a chamada resolve para a instância do padrão para aquele receptor, a mesma que o implementador já gera. Fixture `tests/interfaces/default_method_calls_default.tn` (struct, classe, struct genérico, parâmetro ligado, valor de interface; sobrescrita vence); probe `A24-09` `rejects:E9002` -> `prints:16` | impl-defect | P24.5.5 | média | mir `lower` |
| (**fechado**, A24-10) Um método padrão com receptor `write self` chamado num implementador **classe** devolvia lixo (`k.b()` deveria ser 6; com `read self` funcionava). O tipo declarado do receptor do padrão é o `Self` desconhecido, então `param_is_by_ref` (backend LLVM) o tratava como valor por referência e o chamador passava o endereço do local, enquanto a instância, cujo receptor é um handle de classe, lê o handle. `call_args` agora decide pelo tipo do **argumento**: um handle de classe nunca passa por referência. Fixture `tests/interfaces/default_write_self_class.tn` (classe e struct; direto, valor de interface e parâmetro ligado; `6 12 12 12 6 12 12`, igual em -O0 e -O2); probe `A24-10` `prints:0` -> `prints:1` | impl-defect | P24.5.5 | alta | codegen-llvm `call_args` |

## 7. Dados de conversão v2
- Mover para `docs/status/phase-24.md`: banner L3-70 inteiro (rev 15..rev 2) e "Implementation status" L55-70; manter em §5.3/§5.5 só o texto normativo (E2803 bound, by-ref `write`), removendo "Revisions through rev 14 did not yet…".
- Mapa de código: resolução de método → `ty::check::Checker::check_method_call` (L13225-14850), overload → `check_overload_group`/`check_extension_overload` (L14240, L15480), bounds → `check_bounds`/`reject_weak_receiver_access`, iter → `check_for` L5215 (+`for_protocols`, `for_index_protocols`), dispatch → `mir::Rvalue::InterfaceCall`.
- A criar: validação de operandos de `==`/relacionais (trait `Equatable`/`Comparable` ou primitivo); E2402; E2802 (se mantido); tier UFCS.
- Exemplo trabalhado: `tests/interfaces/bound_receiver_access_satisfied.tn` (fonte → check → monomorfização) é verificável.
- Incógnita: onde o checker deveria rejeitar `==` em struct sem quebrar `Equatable`-via-método (spike).
