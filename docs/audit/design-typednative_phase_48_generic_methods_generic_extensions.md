# Auditoria de design — `typednative_phase_48_generic_methods_generic_extensions.md` (Draft Rev 2)

Spec destino: `docs/plans/phase-48-generic-methods-extensions.md` (rev 11), mais o Feature Plan `docs/plans/phase-48-generic-methods-extensions-plan.md`. Relatório de regras: `docs/audit/phase-48.md`. O design tem 54 seções; a spec foi promovida deste design (rev 8, G14).

| § | Decisão | Destino | Observação / conflito |
|---|---|---|---|
| 1 | Objetivo (generalizar sem segundo mecanismo) | adotada→P48 §1 | — |
| 2 | Extensão genérica básica | adotada→P48.5.1 | OK |
| 3 | Escopos de parâmetros (bloco vs método; sem sombra) | adotada→E4801/E4802 | OK |
| 4 | Inferência de método genérico (receptor-primeiro) | adotada→P48.5.3 | passos 3–8 em `check_extension_call`; passo "inferir método antes de predicados" UNVERIFIED |
| 5 | Restrições de extensão (aplicabilidade) | adotada→E4803 | **diagnóstico menos rico que o design**: sem "candidate extension requires: Foo implements Comparable" (nota só aponta a declaração) |
| 6 | Restrições de método (`where`) | adotada→E4804 | classe ainda emite E4201 |
| 7 | Extensões const-genéricas | adotada→I3 | **código existe** (`tests/arrays/const_generic_extend.tn`); spec diz "blocked" (STALE) |
| 8 | Predicados const | adotada→Fase 54 §23 | `const_generic_predicate.tn` run-pass; sem compile-fail "inferred N = 0" do §49 |
| 9 | Relações de padrão de receptor (repetição = igualdade) | adotada→P48.5.5 | `generic_extension_repeated*.tn` |
| 10 | Sem prioridade de especialização | adotada→E4805 | `generic_extension_ambiguity.tn` |
| 11 | Overloads explícitos continuam autoritativos | adotada→P48.5.3.d | `generic_method_overload_rank.tn` |
| 12 | Acesso do receptor | adotada→E2803 | OK |
| 13 | Identidade de extensão (`ExtensionDefId`) | adotada→P48 §3 | identidade = `DefId` de `DefKind::Extension`; `MethodInstanceId` não existe como tipo (instâncias = `(DefId, GenericArgs)`) |
| 14–15 | Extensões nomeadas / nomeadas genéricas | adotada→I2 | `named_extension_qualified.tn`; genérica nomeada: teste não localizado (UNVERIFIED) |
| 16–18 | Exportadas / anônimas / nomeadas não exportadas | adotada→E4807/E4806 | OK |
| 19–21 | Ativação explícita, import, alias | adotada→P48.5.6 | `named_ext_*` |
| 22–23 | Sem reexport / wildcard | adotada→Fase 43 | `re_export.tn` |
| 24 | Chamada qualificada explícita | adotada→P48.5.8 | falta negativo qualificado |
| 25–27 | Ambiente de definição / modelo | adotada→P48.5.9 (estratégia A por `span.src`) | **sem teste** (§48 "Definition-site generic environment" requerido pelo design) |
| 28 | Visibilidade ≠ aplicabilidade | adotada→P48.6.3 | UNTESTED |
| 29 | Exemplo genérico válido | — | sem fixture correspondente identificada |
| 30 | Despacho estático | adotada→P48.5.10 | OK |
| 31 | Interface e despacho dinâmico (E2506) | adotada | OK |
| 32 | `extend` não implica `implements` | adotada→P48.6.6 | UNTESTED |
| 33 | Evolução de biblioteca | adotada→P48.5.11 | documental |
| 34 | Modelo de resolvedor | adotada em substância | active set por `SourceId` (`res.active_extensions`) |
| 35 | Ambiguidade de candidatos | adotada→E4805 | mensagem não lista candidatos nem "qualify" como help (só nota genérica) |
| 36–39 | Fase 24: decisões preservadas/alinhamento | adotada→P48 §0/§8 | CHANGELOG não verificado nesta auditoria |
| 40–43 | Fase 43: migração (explicit import) | adotada→I2 | OK (`modules/named_ext_*`) |
| 44 | Requisitos de changelog | adotada→P48 §8 | — |
| 45–47 | Representação, processamento de import, HIR genérico (estratégia A/B) | adotada (impl livre) | `pipeline.rs:check_extension_visibility` só se `multi_module`; ver P48.5.9 |
| 48 | Testes requeridos (16 categorias) | parcial | **faltam**: "Definition-site generic environment", "Generic applicability"(deferred predicates), "Containing-module import" em modo compile único vs múltiplo, "Const generic extension" negativo |
| 49 | Diagnósticos (exemplos) | parcial | exemplos de E4803/E4805 mais ricos que a implementação |
| 50 | 25 decisões a congelar | adotada→P48 §12 (16 itens consolidados) | spec §12 consolida 25 em 16; nenhum conflito |
| 51 | Aberto/deferido | adotada→P48 §2/§13 | — |
| 52–53 | Posição final; alinhamento obrigatório | adotada | — |
| 54 | Acréscimos Rev 2 (tier compartilhado inerente+extensão; `Copyable` em resize) | **parcial** | "Inherent and active candidates share the first tier" **não** implementado (`find_method`/`or_insert`, phase-48 G2); resize: `tests/layers/core_array_resize_*` cobre `Copyable` |

Conflitos a registrar: (a) §54 tier compartilhado inerente×extensão vs código (inerente vence); (b) §7 I3 landed vs spec "blocked"; (c) §49 mensagens ricas não implementadas; (d) §48 testes de ambiente de definição ausentes.
