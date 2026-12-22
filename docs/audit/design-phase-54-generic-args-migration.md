# Auditoria de design — phase-54-generic-args-migration.md

Documento: nota de design (104 linhas), "Status: design note for review". Base: spec Phase 54 §2.3 item 5 e §5 (obrigação Phase 22). Relatório da fase: `docs/audit/phase-54.md`.

| Design § | Decisão | Destino | Evidência no código |
|---|---|---|---|
| 1 Problema | `TyKind::Struct/Enum/Class/Interface(def, substs)` sem canal para const args; fix só no registry é inválido | adotada→P54.2.3.5 | `crates/ty/src/kind.rs:62` `GenericArgs { types, consts }` |
| 2 Abordagem | um `GenericArgs` por aplicação, quatro variantes o carregam; alternativa "terceiro campo" rejeitada | adotada→P54.2.3.5 | kind.rs:62-74 (`GenericArgs::types_only`); a nota previa `.types` como campo — código usa campo `types` + construtor/acessor `types()` (mir/lower.rs:call_name `args.types()`) |
| 3 Chave de identidade | `MonoInstanceId{def,types,consts}` chaveia `push_struct_instance`/`record_instance`/`register_new_instances` e símbolo físico | adotada→P54.2.3.5 | `crates/ty/src/const_generic.rs:258` `MonoInstanceId`; unit `instance_identity_distinguishes_const_arguments`; T: tests/arrays/fixed_array_const_instances.tn |
| 4 Substituição | `substitute_type` também mapeia const params → `ConstValue` | adotada | `Checker::substitute_const` (check.rs ~9864), `ty::substitute_const_term` (mir/lower.rs:call_name) |
| 5 Ripple (ty/hir/mir/codegen) | mudar construções/matches em ty, hir, mir, codegens | adotada | mir/lower.rs:call_name usa `args.consts`; banner da spec cita "HIR/MIR per-node instance keys" |
| 6 Sequenciamento 1–4 | refactor puro → canal const → aceitação §27 → E5401/5402/5406/5407 | superada por spec §6 I1 (54.1–54.5 landed); **E5401 ficou reservado e não emitido** (spec rev 2) | `rg "E5401" crates` = 0 |
| 7 Perguntas abertas 1–4 | forma do passo 1; nome `GenericArgs`; classes/interfaces; avaliador | resolvidas na prática (GenericArgs em `kind.rs`, avaliador = `normalize`) | const_generic.rs:77 |
| 8 Plano de testes | unit `MonoInstanceId`, registry 2 N→2 instâncias, gate 935/935 | adotada | unit tests const_generic.rs:388,401; check.rs:16104,16122. Contagem da suíte hoje: 966 (linha de base da tarefa) — o "935/935" é STALE |

## Observações

- Status "design note for review" está **STALE**: a migração está completa (spec banner: "`GenericArgs` in `TyKind`"). A nota deve ser arquivada como histórico ou marcada "landed".
- Caveat registrado (spec §6): `struct_instance_fields`/`enum_payloads` seguem chaveadas só por type args até o trabalho de const aninhado; `rewrite_type` copia termo simbólico em vez de substituir. A nota não os menciona (lacuna da nota; está na spec e no plano).
- Nenhum conflito com a spec.
