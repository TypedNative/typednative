# Auditoria — Phase 26 Class Inheritance & Virtual Dispatch

## 0. Cabeçalho
- spec: `docs/plans/phase-26-class-inheritance-virtual-dispatch.md`, Revision 2 (frozen). Banner: "Partial — layout, single inheritance, `virtual`/`override`, vtables, `VirtualCall`, and CHA-based devirtualization are implemented; flow-based devirtualization, broader storage-policy integration, and a precise GC stay deferred".
- designs: `docs/design/interfaces-inheritance-dispatch.md`, `docs/design/class-memory-model.md`.
- código verificado: `crates/ty/src/check.rs` (L3440-3478 `is_class_subtype`/`has_subclass_override`; L3560-3700 validação de override; L3703-3740 `assign_vtable_slots`; L3745+ `compute_class_layouts`; L13170 devirtualização no call), `crates/ty/src/tables.rs:514 compute_class_slots`, `tables.vtable_entries/vtable_slot/vtable_size/override_names/virtual_defs`, `crates/mir/src/data.rs:738 Rvalue::VirtualCall`, `crates/codegen-c/src/types.rs:81`, `crates/codegen-llvm/src/types.rs:109` (emissão de vtable), `crates/analyses/src/mir_access.rs:1182`.
- testes: `tests/classes/{extends,virtual_override,override_missing,override_signature,virtual_outside_class,generic_virtual,inheritance_cycle,is_check}.tn`; Rust: `crates/driver/tests/codegen.rs:7349 devirtualization`, `check.rs` unit test (L17050, `virtual_calls`).

## 1. Inventário de regras

| ID | Regra | Fonte | Veredicto | Evidência | Nota |
|---|---|---|---|---|---|
| P26.2.u1 | Layout: campos da base como prefixo, derivados depois | §2/§5.1/§6.3 | OK | `check.rs compute_class_layouts` (~L3745); `tests/classes/extends.tn(+.expected)` | |
| P26.5.1.1 | Construção base-first; base inicializada exatamente uma vez | §5.1 | PARTIAL | construtor recebe campos achatados (layout base-first); não há sintaxe/etapa de init de base (§12 Open "Constructor/base-initialization") | Sem diagnóstico possível; E2607 §7 sem sentido hoje |
| P26.5.2.1 | Slots: base-first, override reutiliza, novo virtual anexa | §5.2/§4/§6.4 | OK | `tables.rs:514 compute_class_slots`; `check.rs:3735 vtable_entries.insert`; `tests/classes/virtual_override.tn(+.expected)` | Slot por **nome** (sem sobrecarga) |
| P26.5.2.2 | vtable por classe concreta como array global de ponteiros | §5.2 | OK | `codegen-c/src/types.rs:81`, `codegen-llvm/src/types.rs:109` | Diferencial `.expected` roda em ambos |
| P26.4.u1 | `override` casa com virtual herdado (E2604) | §4/§7 | OK | `check.rs:3624`; `tests/classes/override_missing.tn` | |
| P26.4.u2 | Assinatura compatível (E2608) | §7 | OK | `check.rs:3647`; `override_signature.tn` | Compara `params` e `ret` por igualdade exata de `TyId` (sem covariância) |
| P26.4.u3 | Acesso do receptor do override não reforçado | (design / E2502) | OK | `check.rs:3670 E2502` | Não consta na spec 26 §7 |
| P26.7.E2605 | `virtual` fora de classe | §7 | OK | `check.rs:3528`; `tests/classes/virtual_outside_class.tn` | |
| P26.4.u4 | Método da derivada com mesmo nome de virtual da base **sem** `override` é erro | §11.1 "explicit virtual/override" | MISSING | `compute_class_slots` (L535-541): nome sem virtual/override é ignorado; `assign_vtable_slots` L3735 usa `find_method(cdef,name)` a partir da derivada, que acha o método não-marcado | Aceita silenciosamente e vira override na vtable **sem checar assinatura**: risco de miscompilação (UNVERIFIED por execução). Alta |
| P26.4.u5 | `override` de metodo herdado via classe intermediaria (`C: B: A`) | §5.2 | OK | `check.rs` percorre a cadeia de bases; `tests/classes/three_level_override.tn` (run-pass, `.expected` `2`) chama `C().tag()` e despacha ao `override` de `B`; `tests/classes/non_class_base_e2602.tn` fixa a base nao-classe (E2602) | cobertura verificada em 2026-11-01 |
| P26.5.3.1 | Chamada com receptor de tipo estático classe e virtual ⇒ `VirtualCall{slot}` | §5.3 | OK | `check.rs:13170`; `mir/data.rs:738`; `tests/classes/virtual_override.tn` | |
| P26.5.3.2 | Devirtualizacao somente quando semantica preservada (CHA) | §5.3/rev 2 | OK | `check.rs` `has_subclass_override` sobre `override_names` + `is_class_subtype`; o teste cobre 2 e 3 niveis (um `override` na neta desliga a devirtualizacao no base) e a rev 3 rejeita redefinicao sem `override` com **E2609**, entao `override_names` e exatamente o conjunto de overrides validos (A26-05) | `devirtualization` em `crates/driver/tests/codegen.rs` (2 e 3 niveis; E2609) |
| P26.6.2 | Dinâmico é opt-in; ordinários estáticos | §6.2 | OK | `check.rs:13170` condição `is_virtual` | |
| P26.6.5 | Semântica read/write/move inalterada pela forma de despacho | §6.5 | OK | `mir_access.rs:1182 push_dynamic_receiver_effect`; `tests/access/dynamic_dispatch_write_conflict.tn` | |
| P26.2.u2 | Sem herança múltipla de classe | §2/§6.1 | DEVIATES | ver fase 25 P25.5.2.4 (erro de parse, não E2601) | |
| P26.2.u3 | Sem casts/RTTI/downcasting (fora do escopo) | §2 | DEVIATES | `tests/classes/is_check.tn(+.expected)`: `is` com downcast em runtime (identidade dinâmica) | Fora-do-escopo da spec contradita pelo código; fase 52 |
| P26.2.u4 | Un-gate do codegen de classe | §2/§9.4 | OK | `.expected` rodam em ambos backends | |
| P26.9.2 | Dispatch idêntico nos dois backends | §9.2 | OK | `classes/virtual_override.expected` + `run_pass_expected_sidecars` | |
| P26.12.u1 | `final`/`sealed`; abstract; RTTI | §12 | DEFERRED | nenhum código; `abstract` não aceito: UNVERIFIED diagnóstico | |

## 2. Diagnósticos

| Código | Spec | Emitido em | Teste | Veredicto |
|---|---|---|---|---|
| E2601 | §7 | nunca (parser) | nenhum | MISSING/DEVIATES |
| E2602 | §7 | nunca | nenhum | MISSING |
| E2603 | §7 | `check.rs:3491` | `classes/inheritance_cycle.tn` | OK |
| E2604 | §7 | `check.rs:3624` | `classes/override_missing.tn` | OK |
| E2605 | §7 | `check.rs:3528` | `classes/virtual_outside_class.tn` | OK |
| E2607 | §7 "base class not initialized" (phase 25 §7: "handle used where value type required") | nunca | nenhum | MISSING + **conflito 25 vs 26** pelo mesmo código |
| E2608 | §7 | `check.rs:3647` | `override_signature.tn` | OK |
| E2502 | ausente em §7 | `check.rs:3670` | `interfaces/receiver_access_*` | órfão na 26 |
| E4809 | ausente (fase 48 §5.10) | `check.rs` (virtual genérico) | `classes/generic_virtual.tn` | órfão |
| E2606 | citado em comentários de teste | nunca | — | STALE em comentário `virtual_override.tn:3` |

## 3. Verificação do banner

| Afirmação | Veredicto | Evidência |
|---|---|---|
| rev 2: CHA — chamada direta quando nenhuma subclasse sobrescreve | verdadeira | `check.rs:3472`, `codegen.rs:7349` |
| "verified by a `--emit-llvm` regression test" | verdadeira | `codegen.rs:7349-7375` |
| "flow-based devirtualization remains Phase 29" | verdadeira (sem código) | ausência em `check.rs` |
| "layout, single inheritance, virtual/override, vtables, VirtualCall" | verdadeira | §1 |
| "GC stays conservative" | não verificável aqui (fase 18/46) | — |
| teste `virtual_override.tn` comenta que codegen "still gated with E2606" | falsa/STALE | comentário vs `.expected` |

## 4. Design ↔ spec
- Conflito de numeração: E2607 (25 vs 26); decidir um significado.
- Design de herança (`interfaces-inheritance-dispatch.md`) fala de override-checking via E2502 — a spec 26 §7 não o lista, embora o código emita (`check.rs:3670`).
- Abertas §12: `final/sealed`, abstract, downcasting. Downcasting já implementado via `is` (fase 52) — o código assume resposta.
- Open "Multiple-interface vtable composition" resolvida na fase 27.

## 5. Qualidade da spec
| Item | Nota | Falta |
|---|---|---|
| modelo de dados | 1 | `ClassLayout{header}` não reflete `vtable_entries`/`vtable_slot` |
| algoritmo | 1 | override/hide sem keyword não especificado |
| exemplo trabalhado | 0 | |
| erros | 1 | E2607 sem semântica; E2502/E4809 ausentes |
| interfaces | 1 | `assign_virtual_slots/validate_override` fictícios (`compute_class_slots`, bloco em `check.rs`) |
| aceite | 1 | genérico |

## 6. Gaps candidatos
| Gap | Classe | Regra | Sev. | Dono |
|---|---|---|---|---|
| Método da derivada que redefine virtual sem `override` é aceito e entra na vtable sem checar assinatura | impl-defect | P26.4.u4 | alta | ty/check (validação de override, L3560-3700) |
| E2607 sem emissor e com 2 significados | spec-defect | §7 | média | spec 25/26 |
| Ausência de teste para 3 níveis de herança e para base não-classe | test-missing | P26.4.u5 | média | tests/classes |
| `is` / downcast contradiz "Out of scope" | spec-defect | P26.2.u3 | baixa | spec |
| (**fechado**, A26-05) CHA depende de `override_names`, mas isso e **correto**: desde a rev 3 (A26-01) uma redefinicao de virtual sem `override` e **E2609**, entao todo override valido e explicito e esta em `override_names`. Cobertura nova de 3 niveis (override na neta desliga a devirtualizacao no base) e do proprio E2609 | impl-defect | P26.5.3.2 | media | ty/check |

## 7. Dados de conversão v2
- Mover para `docs/status/phase-26.md`: banner L3-13, a nota rev 2 de devirtualização.
- Mapa: slot → `ty::tables::compute_class_slots` + `check.rs assign_vtable_slots`; layout → `compute_class_layouts`; call → `check.rs:13170` produz `virtual_calls`; MIR → `Rvalue::VirtualCall`; backends → `codegen-{c,llvm}/src/types.rs` (vtable global).
- Criar: erro "redefinição de virtual sem `override`" (novo código), e uso de `virtual_defs` para CHA.
- Exemplo: `tests/classes/virtual_override.tn` (+ `.expected`) fonte→IR (via `codegen.rs:7349`).
- Incógnita: forma de inicialização da base (spike de sintaxe; hoje campos achatados).
