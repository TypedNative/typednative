# Auditoria — Phase 25 Classes: Reference Semantics

## 0. Cabeçalho
- spec: `docs/plans/phase-25-classes-reference-semantics.md`, Revision 4 (frozen). Banner: "Partial — reference/handle semantics, the class runtime, explicit move-of-handle ownership (rev 3 … `E0801`), and alias-aware handle analysis (rev 4: flow-linked handle groups) are implemented."
- designs: `docs/design/class-memory-model.md` (relatório `design-class-memory-model.md`), `docs/design/interfaces-inheritance-dispatch.md`.
- código verificado: `crates/parser/src/item.rs:1070 parse_class`, `crates/resolve/src/lower.rs:692 define_class` / L843 (resolução de `base`), `crates/ty/src/check.rs` (L1636-1665 registro de classe/base; L3479 `check_inheritance`/E2603; L3528 E2605; L3624 E2604; L3647 E2608), `crates/analyses/src/mir_access.rs:48 HandleGroups`, `crates/analyses/src/alias.rs:244 class_overlap`, `crates/analyses/src/mir_ownership.rs:218 E0801`.
- testes: `tests/classes/` (9 .tn run/compile-fail + 8 sidecars: `extends`, `frontend`, `handle_*`, `inheritance_cycle`, `is_check`, `override_*`, `virtual_*`), `tests/move/handle_move.tn`, `handle_use_after_move.tn`.

## 1. Inventário de regras

| ID | Regra | Fonte | Veredicto | Evidência | Nota |
|---|---|---|---|---|---|
| P25.2.u1 | `class` com campos e métodos parseia/resolve/checa | §2/§8 | OK | `parser/src/item.rs:1070`; `resolve/lower.rs:692`; `tests/classes/frontend.tn(+.expected)` | |
| P25.2.u2 | `let b = a` copia o handle; ambos observam o mesmo objeto | §2/§5.1/§6.3 | OK | `tests/classes/handle_alias_conflict.tn`, `handle_alias_independent.tn(+.expected)`, `handle_storage_traced.tn(+.expected)` | |
| P25.5.1.1 | Handles de tipo sobreposto são aliases; construções independentes não se fundem | §5.1/§8 | OK | `mir_access.rs:48 HandleGroups`, `alias.rs:244 class_overlap`; `handle_alias_independent.tn` | Rev 4 |
| P25.5.2.1 | `class Dog extends Animal` ⇒ `Dog <: Animal` | §5.2 | OK | `check.rs:1636-1650 class_base.insert`; `tests/classes/extends.tn(+.expected)` | |
| P25.5.2.2 | Upcast aceito sem slicing; objeto dinâmico permanece `Dog` | §5.2/§6.4 | OK | `tests/classes/virtual_override.tn(+.expected)`, `is_check.tn(+.expected)` | |
| P25.5.2.3 | Base deve ser uma classe (E2602 base desconhecida) | §7 | MISSING | `check.rs:1640-1645`: qualquer `def_of(base.id)` entra em `class_base`; nenhum teste/diagnóstico `E2602` (`rg` vazio) | Base `struct`/`enum`/`interface` aparentemente aceita sem erro (UNVERIFIED end-to-end) — alta |
| P25.5.2.4 | No máximo uma base (E2601) | §7/§11.3 | DEVIATES | `parser/item.rs:1076` aceita 1 tipo; 2ª base cai em erro genérico de parse ao esperar `{`; E2601 nunca emitido | Diagnosticado, mas com código de parser |
| P25.5.3.1 | `let move b = a` invalida `a` (E0801) | §5.3 | OK | `mir_ownership.rs:218`; `tests/move/handle_move.tn(+.expected)`, `handle_use_after_move.tn` | |
| P25.5.4.1 | Gate E2606 aposentado | §5.4 | STALE/OK | nenhuma emissão de E2606 em `crates` (`rg`); comentários de teste `tests/classes/extends.tn` ainda citam "codegen is gated with E2606" | Comentário de teste desatualizado |
| P25.6.2 | `struct` nunca vira referência | §6.2 | UNVERIFIED | sem teste dedicado nesta rodada | |
| P25.6.5 | `class` não implica GC; storage é eixo separado | §6.5 | PARTIAL | `tests/classes/handle_storage_traced.tn` (traced); sem caso de classe não-escapante em região/stack | Dono: fase 15/46 |
| P25.6.6 | Access read/write/move ortogonal para handles | §6.6 | OK | `tests/move/handle_move.tn`, `access` + `classes/handle_alias_conflict.tn` | |
| P25.2.u3 | Classe implementa interfaces e recebe `extend` | §2 | OK | `tests/methods/generic_extension_class.tn`, `generic_method_class.tn`, `interfaces/heterogeneous.tn` | |
| P25.4.u1 | `check_class`, `is_class_handle_subtype` | §4 | STALE | sem símbolos (`rg`); subtipagem em `check.rs` via `class_base` | |
| P25.3.u1 | `ClassInfo{def,fields,base,object_safe}` | §3 | DEVIATES | tabelas `class_base`, `class_base_args`, `field_tys` (`check.rs:1643-1648`); não há struct `ClassInfo` | |
| P25.8.u1 | Teste: múltiplas bases E2601 | §8 | MISSING | sem `E2601` em tests | |
| P25.7.E2607 | "class handle used where a value type is required" | §7 | MISSING | `rg E2607` vazio em crates e tests | Semântica não definida em lugar nenhum |
| P25.12.u1 | Construtor / ordem de init de base | §12 | DEFERRED | resolvido de fato na fase 26 (`super`?) — UNVERIFIED | |

## 2. Diagnósticos

| Código | Spec | Emitido em | Teste | Veredicto |
|---|---|---|---|---|
| E2601 | §7 | nunca (parser: erro genérico) | nenhum | MISSING/DEVIATES |
| E2602 | §7 | nunca | nenhum | MISSING |
| E2603 | §7 | `check.rs:3491` | `tests/classes/inheritance_cycle.tn` | OK |
| E2604 | (fase 26) | `check.rs:3624` | `override_missing.tn` | órfão na 25 (pertence à 26) |
| E2605 | (fase 26) | `check.rs:3528` | `virtual_outside_class.tn` | idem |
| E2606 | §7 "retired" | nunca | `rg` em tests só em comentários | OK (aposentado) |
| E2607 | §7 | nunca | nenhum | MISSING |
| E2608 | (fase 26) | `check.rs:3647` | `override_signature.tn`, `generic_virtual.tn` | órfão |
| E0801 (use after move) | banner | `mir_ownership.rs:218,247,307` | `move/handle_use_after_move.tn` | OK; colide com E0801 do backend LLVM (`codegen-llvm/src/body.rs:1781`) |
| E1001 | citado no banner (E1001 checks) | `mir_access.rs` | `classes/handle_alias_conflict.tn` | OK, ausente de §7 |

## 3. Verificação do banner

| Afirmação | Veredicto | Evidência |
|---|---|---|
| rev 4: handle groups via cópia e `read`-borrow, tipos sobrepostos; access/move/call-effect/E1001 consultam grupos | verdadeira | `mir_access.rs:48-70`, `alias.rs:244` |
| rev 3: mover handle invalida origem; `E0801` | verdadeira | `tests/move/handle_use_after_move.tn` |
| rev 2: E2606 não emitido | verdadeira | `rg` |
| "class runtime landed in Phases 26–27" | verdadeira (testes `.expected`) | `tests/classes/virtual_override.expected` |
| "Partial" | plausível; E2601/E2602/E2607 sem implementação | §2 |
| rev 4 "access, move… consult groups" (move) | não verificado em `mir_ownership.rs` | UNVERIFIED |

## 4. Design ↔ spec
- `docs/design/class-memory-model.md` rege `class != GC`; spec cobre (§1), mas não há regra normativa para "storage de objeto: stack/region/heap" (ver `design-class-memory-model.md`).
- Abertas §12: "equals/identity comparison operators" — código aceita `==` em classes (ver fase 24, `check_binary`: sem restrição) — código já assume resposta (comparação por valor/ponteiro?) UNVERIFIED qual.
- "Physical handle representation (ABI)": código fixa `(8,8)` (`ty/src/layout.rs:36 Class => (8,8)`) – assume ponteiro de 8 bytes.

## 5. Qualidade da spec
| Item | Nota | Falta |
|---|---|---|
| modelo de dados | 1 | `ClassInfo` fictício |
| algoritmo | 1 | construção dos handle groups não descrita (L97-99 só prosa) |
| exemplo | 0 | nenhum |
| erros | 1 | E2601/2602/2607 sem correspondência |
| interfaces | 0 | nomes fictícios |
| aceite | 1 | "demonstrated by a test" ok; sem lista |

## 6. Gaps candidatos
| Gap | Classe | Regra | Sev. | Dono |
|---|---|---|---|---|
| `extends` com base não-classe (struct/enum/interface) sem diagnóstico | impl-defect | P25.5.2.3 | alta (UNVERIFIED silencioso) | ty/check L1636 |
| E2601/E2602/E2607 não emitidos, sem teste | impl-defect/test-missing | §7 | média | ty/resolve |
| Spec lista E2606 aposentado + banner mistura estado | spec-defect | — | baixa | spec |
| `==` em classe: semântica de identidade indefinida | design-open | §12 | média | fase 24/25 |
| `struct` nunca vira referência: sem teste | test-missing | P25.6.2 | baixa | tests/classes |
| `class` com campo do próprio tipo opcional (`next: Node?`, lista encadeada) ou ciclo `A` ↔ `B?` não compila no backend C: `tn_opt_N` é usado na struct da classe antes de ser declarado (E0702); o LLVM aceita | impl-defect | P25.6.2 | alta | codegen-c |
| **Handle de classe move, a spec diz copiar**: a Fase 25 §5.1 (“assignment/parameter passing copies the handle”) contradiz `type_copyable_of` (`TyKind::Class => false`) e a análise de posse, então `let b = a; print(a.v)` é **E0801** (sonda `probes/A25-07.tn`) | impl-defect | P25.5.1 | média | `ty/meta.rs` (`type_copyable_of`), Phase 25 |

## 7. Dados de conversão v2
- Mover para `docs/status/phase-25.md`: banner L3-16, §5.4 inteiro (retirado), notas "(Rev 4: …)" de §5.1.
- Mapa: base → `ty::check` L1636 (`class_base`), ciclo → `check_inheritance` L3479, handle groups → `analyses::mir_access::HandleGroups`, overlap → `analyses::alias::class_overlap`, move → `analyses::mir_ownership` (E0801).
- Criar: `check_class_base` (kind==Class, E2602), arity E2601 no parser (ou documentar erro de parse), definição de E2607 ou remoção.
- Exemplo: `tests/classes/handle_alias_independent.tn` (fonte → grupos) verificável.
- Incógnita: o que E2607 pretendia (nenhum design cita) — decidir remover.
