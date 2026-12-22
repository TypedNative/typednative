# Auditoria — Phase 38 Runtime TypeInfo + Opt-in Reflection

## 0. Cabeçalho
- spec: `docs/plans/phase-38-runtime-typeinfo-reflection.md`, Revision 6 (frozen).
- banner (1ª frase): "Done — with recorded deferrals. Compact on-demand `TypeInfo<T>` and `@reflect`-gated `ReflectionData<T>` are implemented in both backends…"
- designs: `docs/design/address-pinning-relocation.md` §55; `design-alignment.md` §28–32 (citado no banner, ver `trusted-design-alignment.md`); `generic-type-infrastructure-ecs.md` §32, §37, §66.22–24, §69.
- código verificado: `crates/ty/src/check.rs` (typeinfo:10333, reflection:10346-10385, reflection_* gate:10415), `crates/ty/src/meta.rs` (TYPEINFO_*:1090-1105, typeinfo_flags_of), `crates/hir/src/lower.rs:3549` (typeinfo), `crates/mir/src/lower.rs` (Rvalue::TypeInfo/Reflection), `crates/codegen-c/src/items.rs` (emit_typeinfos:1258, emit_drop_helpers:1239, collect_reflections:1296, emit_reflections:1316), `crates/codegen-llvm/src/items.rs`/`body.rs`.
- testes: `tests/typepack/typeinfo.tn`, `reflection.tn`, `reflection_gate.tn`, `reflection_accessor_gate.tn`; Rust: `crates/driver/tests/codegen.rs:5710 typeinfo`, `:5792 typeinfo_descriptor_on_demand`, `:5859 typeinfo_no_reflection_without_reflect`, `crates/ty/src/check.rs:17181` (flags vs derive_relocation).

## 1. Inventário de regras

| ID | Regra | Fonte | Veredicto | Evidência | Nota |
|---|---|---|---|---|---|
| P38.2.1 | `TypeInfo{id,size,alignment,flags,move_fn?,drop_fn?}` | §2, §3 | OK | codegen-c items.rs:709-716 (`tn_typeinfo`), :1281; `typeinfo.tn`; codegen.rs:5792 (LLVM `{ i64,i64,i64,i64,ptr,ptr }`) | |
| P38.2.2 | flags Copyable/Movable/TR/NeedsDrop/FixedAfterPin/FixedAddress | §2, §3 | OK | meta.rs TYPEINFO_* bits 0–5; check.rs:17181 unit | bit-layout: spec §12 deixa aberto; código fixou (1<<0 … 1<<5) — decisão sem registro |
| P38.2.3 | emissão sob demanda, dedup por tipo | §2, §4 | OK | items.rs:1258 (`typeinfos` set); codegen.rs:5792 asserts 1 descritor, nenhum sem uso | |
| P38.2.4 | programa só-TypeMeta não retém metadado | §6.6 | OK | codegen.rs:5792 Program A | só `Plain.Size/Movable/NeedsDrop`; sem teste para `for type`/`typeid()` |
| P38.2.5 | `move_fn` ligado a `tn_move_<T>` (Phase 37); null quando ausente | §3 | OK | items.rs:1266; codegen.rs:5820 (B') | para TR trivial: move_fn=0; consumidor deve cair em memcpy via flag — não documentado |
| P38.2.6 | `drop_fn` = `tn_drop_<T>` | §3 | OK | items.rs:1239,1275; codegen.rs:5812 | |
| P38.2.7 | `T.typeinfo()` → `Ptr<i64>`; leitura via trusted `raw_offset/raw_read` | rev 3 | DEVIATES | check.rs:10343 `Ptr(i64)`; spec §4 diz `Ptr<TypeInfo>` | deferral reconhecida (accessor tipado, dono Phase 38). Reler descritor exige `trusted` e conhecer offsets numéricos — frágil |
| P38.2.8 | `typeinfo::<T>()` explícito | §4 | DEVIATES | check.rs:10333 aceita nome `typeinfo` via call; `reflection::<T>()` idem | `::` foi removido (E3510); banner ainda cita `typeinfo::<T>()`/`reflection::<T>()` → STALE |
| P38.2.9 | `reflection::<T>() -> Option<*const ReflectionData>` | §4 | DEVIATES | retorna `Ptr<i64>` (check.rs:10383); `Option` não existe | banner: deferral "reflection::<T>() explicit-type form" |
| P38.2.10 | `@reflect` gate: `T.reflection()` sem `@reflect` = E3802 | §7 | OK | check.rs:10360; `reflection_gate.tn` | |
| P38.2.11 | `reflection_*` queries gated | inc.1 | OK | check.rs:10415-10432; `reflection_accessor_gate.tn` | |
| P38.2.12 | E3801 tipo incompleto/sem layout | §7 | OK | check.rs:10374 só para `reflection` em tipo ≠ struct/class/distinct | `typeinfo` NUNCA emite E3801 (nem para `Param` não resolvido); enum com `@reflect` recebe E3801 "no concrete layout" mesmo com layout concreto (Phase 46 / `ty::layout::enum_layout`) → STALE/DEVIATES. Sem teste de E3801 2026-10-25 (A38-02, phase 38 rev 7): E3801 for an `@opaque` receiver at the site and, for a generic `T`, at each instance (MIR lowering); enum `reflection` is E3804 (tests/typepack/typeinfo_opaque*.tn, reflection_enum.tn). |
| P38.2.13 | E3803 flags ≠ TypeMeta (ICE) | §7 | MISSING (como diag) | nenhum `"E3803"` em crates; invariante é teste unitário check.rs:17181 | aceitável como teste, spec lista como diagnóstico |
| P38.2.14 | `ReflectionData`: field_names (tn_string), field_types (typeinfo*), count | rev 4 | OK | items.rs:1316-1345; `reflection.tn` | |
| P38.2.15 | `ReflectionData.attributes` (selecionados) | §3 | DEFERRED | emitido vazio (banner) | consumidor lê `attr_count`=0 mesmo havendo atributos: "forma aceita, semântica ausente" sem diagnóstico. A spec adia com dono/gatilho; **não há diagnóstico** — leitura devolve 0 silenciosamente. Sev média |
| P38.2.16 | runtime field traversal hooks | §2 | DEFERRED | ausente | §12 open (callback vs offsets) |
| P38.2.17 | GC descriptor independente de TypeInfo | §6.5 | UNVERIFIED | `gc_desc` não existe como símbolo (rg); GC trace path separado em codegen? não auditado nesta fase | spec §4 `gc_desc(ty)` STALE/ausente |
| P38.2.18 | `TypeInfo` emitido só após move/drop/reloc finais | §6.4 | UNVERIFIED | `emit_typeinfos` usa `move_helpers`/`drop_helpers` coletados antes (items.rs:1262-1275) | dependência por ordem de chamada, sem verificação |
| P38.2.19 | typeinfo para tipos genéricos/PackElement | — | UNVERIFIED | dedup por `TyId` resolvido; `PackElement(T,read)` ≠ `T` gera 2 descritores | sem teste |
| P38.2.20 | `id` do descritor = `T.typeid()` | §3 | OK | items.rs:1281 `{id}` = TyId.0 = codegen TypeIdOf; `typeinfo.tn`? (compara?) UNVERIFIED teste | |

## 2. Diagnósticos

| Código | Spec | Emitido em | Teste | Veredicto |
|---|---|---|---|---|
| E3801 | §7 | check.rs:10374 (só reflection) | nenhum | PARTIAL/UNTESTED |
| E3802 | §7 | check.rs:10360,10423 | reflection_gate.tn, reflection_accessor_gate.tn | OK |
| E3803 | §7 | nunca (teste unitário) | check.rs:17181 | MISSING como diag |
| E3506 | (Ph.35) | check.rs:10336,10349 | — | reutilizado |

## 3. Banner
| Afirmação | Veredicto |
|---|---|
| inc.1: TypeInfo tupla `(id,size,alignment,flags)` | STALE: inc.2/3 substituíram por `Ptr<i64>`; `typeinfo_flags()` ainda existe (codegen.rs:5732) |
| inc.2: dedup, on-demand, move_fn→tn_move, drop_fn→tn_drop | verdadeira (items.rs:1258; testes codegen.rs) |
| binary-inspection tests | verdadeira (codegen.rs:5792, 5859) — são testes Rust de emissão de IR/C, não inspeção de binário real |
| inc.3: reflection descriptor `{field_count, names_ptr, types_ptr, attr_count, attr_names_ptr}`; E3801 em outros tipos | verdadeira (check.rs:10374); mensagem "no concrete layout" falsa p/ enums |
| ReflectionData attr list vazia | verdadeira (deferral) |
| rev 6: enum movable → `move_fn` tag-dispatch | UNVERIFIED teste direto (enum_relocation.tn testa relocate, não typeinfo) |

## 4. Design ↔ spec
- Design §69 (Program A/B/C): spec §8 pede 3 programas. Só A e B (e reflection sem @reflect) cobertos em Rust; "Program C emits ReflectionData" parcial (`codegen.rs:5859` testa presença `tn_reflection_types_`).
- §12 OPEN (bit layout, nome do tipo em TypeInfo, traversal, dedup key) — código decidiu: bits fixos; sem nome; sem traversal; chave = `TyId` resolvido (build-local). Nenhuma registrada em §11.
- Conflito: spec §4 `Ptr<TypeInfo>`/`Option<*const ReflectionData>` vs implementação `Ptr<i64>`.

## 5. Qualidade da spec
| Item | Nota | Falta |
|---|---|---|
| modelo de dados | 1 | layout concreto do descritor (offsets) só no código; §3 abstrato |
| algoritmo | 1 | ordem de emissão §2 sem passo/crate |
| exemplo trabalhado | 0 | nenhum |
| tabela de erros | 1 | E3801 semântica ambígua; E3803 não é diagnóstico |
| interfaces | 1 | tipos de retorno divergem |
| critérios | 2 | DoD §9 verificável |

## 6. Gaps candidatos
| Gap | Classe | Regra | Sev | Dono |
|---|---|---|---|---|
| G38-1: `ReflectionData.attributes` sempre vazio sem diagnóstico (consulta devolve 0) — **corrigido 2026-10-26 (A38-01, rev 8 P38.2.15)**: a lista retida é preenchida nos dois backends | impl-defect (deferral sem diag) | P38.2.15 | média (aceita silenciosamente) | codegen-c/llvm items.rs, ty/check.rs:10346 |
| G38-2: `typeinfo` sem E3801 para tipo não resolvido; E3801 enum stale | impl-defect | P38.2.12 | média | ty/check.rs:10333 |
| G38-3: descritor lido via `raw_offset(i)` com offsets numéricos mágicos (sem accessor tipado) | design-open | P38.2.7 | baixa | ty, prelude |
| G38-4: testes só em Rust (codegen.rs); nenhum `.tn` com `typeinfo` em genéricos/enum/PackElement | test-missing | P38.2.19 | baixa | 2026-11-01 |
| G38-5: banner/§4 stale (`::` forms, inc.1 tupla, `gc_desc`) | spec-defect | — | baixa | docs |

## 7. Dados v2
- Mover banner (linhas 3–57) para `docs/status/phase-38.md`.
- Mapa: ty check.rs (typeinfo/reflection) → hir lower.rs:3549 → mir `Rvalue::TypeInfo`/`Reflection` → collect_reflections/emit_typeinfos (codegen-c items.rs; codegen-llvm items.rs).
- Falta criar: typed accessor; atributos em ReflectionData; E3801 em `typeinfo`.
- Exemplo: `tests/typepack/typeinfo.tn` → `tn_typeinfo_<id>` + `tn_drop_<id>`.
- Incógnitas: política de alinhamento/padding do descritor em ABI de plugins (fase 53?) — não verificado.
