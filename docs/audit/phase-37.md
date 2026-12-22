# Auditoria — Phase 37 Relocation & Generated Type Operations

## 0. Cabeçalho
- spec: `docs/plans/phase-37-relocation-generated-type-ops.md`, Revision 7 (frozen).
- banner (1ª frase de status): "Done — with recorded deferrals. The generated per-element range helper is overlap-safe…"
- designs: `docs/design/address-pinning-relocation.md` §3–6, §29, §38 (ver `design-address-pinning-relocation.md`), `generic-type-infrastructure-ecs.md` §66.13–66.21.
- código verificado: `crates/ty/src/meta.rs` (RelocationInfo:910, combine_relocation, derive_relocation_of:961, derive_relocation_inner, TypeProperties:495), `crates/ty/src/check.rs` (relocate:12363-12395, move_range/relocate_range/drop_range:10987-11020), `crates/hir/src/lower.rs:4689` (Expr::Relocate), `crates/mir/src/lower.rs:2595` (Rvalue::Relocate; lower_operand:1912), `crates/analyses/src/{cfg.rs:narrow_rvalue_operands, mir_init.rs, mir_drops.rs:170, mir_liveness.rs:166, mir_ownership.rs:564}`, `crates/codegen-c/src/items.rs:879-1190` (tn_move_range_/tn_move_ glue, memmove), `crates/codegen-llvm/src/items.rs:148-192`, `body.rs:743`.
- testes: `tests/typepack/relocation{,_move,_non_movable}.tn`, `enum_relocation{,_non_movable}.tn`, `move_range_non_movable.tn`, `tests/storage/relocate_range_non_movable.tn`, `tests/trusted/relocate_pinned.tn`. Sem teste Rust localizado para a tabela de `derive_relocation` (§8 unit): UNVERIFIED (não pesquisado em `#[cfg(test)]` de meta.rs).

## 1. Inventário de regras

| ID | Regra | Fonte | Veredicto | Evidência | Nota |
|---|---|---|---|---|---|
| P37.2.1 | `TriviallyRelocatable(T)` ⇒ `relocate` = memmove | §2, §5 | OK | codegen-c items.rs:1154,1170,1188; `relocation.tn` | |
| P37.5.1 | `@fixed_address` ⇒ ¬movable ∧ ¬TR | §5, §11.5 | OK | meta.rs derive_relocation_inner Struct/Enum/Distinct arms; `relocation_non_movable.tn` | |
| P37.5.2 | `@fixed_after_pin` ⇒ ¬TR; Movable = (custom move existe) | §5 | DEVIATES | meta.rs: `fixed_after_pin → movable: true, TR: false` incondicional | spec §5 pseudocódigo "Movable = valid custom move exists"; banner/§4 rev 2 diz "movable but not TR". Spec internamente inconsistente; código segue o banner |
| P37.5.3 | custom move/relocate ⇒ Movable ∧ ¬TR | §5, §3 | DEFERRED | `RelocationInfo` (meta.rs:910) só tem 3 campos, sem `has_custom_move`/`has_custom_relocate` | dono Phase 28/37; "no source form is accepted". Confirmar diagnóstico: forma-fonte inexistente (nenhuma sintaxe) → sem aceitação silenciosa, UNVERIFIED negativo |
| P37.5.4 | inline fields: todos TR ⇒ TR; todos movable ⇒ movable | §5 | OK | meta.rs:combine_relocation; `relocation_move.tn` (Outer{Pinned}) | |
| P37.5.5 | enum combina payloads por variante | rev 7 | OK | meta.rs:Struct/Enum arm via `layout::enum_payload_tys`; `enum_relocation.tn`, `enum_relocation_non_movable.tn` | |
| P37.6.4 | mover container heap-backed não move elementos | §6.4, design §66.20 | DEVIATES | meta.rs derive_relocation_inner: `TyKind::Slice(inner) \| Optional \| Range*... => recurse(inner)` | um `Slice<Fixed>` (descritor de heap) herda ¬movable do elemento; segundo §6.4 o descritor é relocável. Sem teste. `string`/closure/class: `_ => default` OK |
| P37.4.1 | `TR ⇒ Movable` | §6.1 | OK (por construção) | combine_relocation: TR ⇒ default (movable) | sem teste que quebre |
| P37.6.2 | NeedsDrop não bloqueia TR | §6.2 | OK | meta.rs derive_relocation_of:961 (needs_drop separado) | teste direto `FileHandle{drop}` (§8) UNTESTED |
| P37.2.2 | `relocate(x)` lowers p/ `Rvalue::Relocate`; memmove vs `tn_move_<T>` | rev 3 | OK | mir/lower.rs:2595; `relocation_move.tn` | |
| P37.2.3 | ¬movable em `relocate` = E3701 | §7 | OK | check.rs:12383; `relocation_non_movable.tn` | mensagem diz "`@fixed_address` value" mesmo quando causa é campo/payload |
| P37.2.4 | `relocate` de valor pinned = E4006 | design | OK | check.rs:12370; `trusted/relocate_pinned.tn` | fora da tabela da spec (código Phase 40) |
| P37.2.5 | `move_range` não-movable = E3701 | rev 4 | OK | check.rs:11020; `move_range_non_movable.tn` | |
| P37.2.6 | `relocate_range` não-movable = E3704 | §7 | DEVIATES | emite **E4101** (check.rs:11010); E3704 nunca | banner reconhece E4101 (Phase 41); §7 STALE; `storage/relocate_range_non_movable.tn` |
| P37.2.7 | `relocate_range`/`move_range` seleciona por elemento (bulk/loop) | inc.3 | OK | codegen-c items.rs:921-936; codegen-llvm items.rs:192, body.rs:743; `relocation.tn` | |
| P37.2.8 | loop por elemento é overlap-safe (memmove semantics) | rev 5 | UNTESTED | codegen-c items.rs:936 comentário e código; nenhum `.tn` com intervalos sobrepostos | verificação só por leitura |
| P37.2.9 | PackElement recorre ao elemento | rev 4 | OK | meta.rs:PackElement arm; codegen glue | sem teste direto de glue com PackElement |
| P37.7.1 | E3702: fonte trivialmente relocada e depois dropada | §7 | DEFERRED | nenhuma emissão; banner: dono Phase 40 | forma-fonte aceita: `relocate_range(dst,src,n)` em `trusted` e depois `drop_range(src)` / uso de src compila sem diagnóstico (raw i64). Diagnóstico ausente, deferral documentada → OK conforme spec mas aceito silenciosamente dentro de `trusted` |
| P37.7.2 | E3703 custom move inválido | §7 | DEFERRED | nunca emitido | sem sintaxe |
| P37.6.6 | sem double-drop/use-after-move sob relocação (`relocate(x)`) | §6.6, §9.4 | PARTIAL | mir/lower.rs:2597 `lower_operand(value, true)` → `Operand::Move(local)` p/ local; analyses mir_drops.rs:170 | só para `HirExpr::Local`. `relocate(o.campo)`: lower_expr(Field) produz temp copiado marcado `Move(tmp)` (lower.rs:1922-1927) e o campo original continua owned → possível double drop se campo NeedsDrop. UNVERIFIED (sem teste, sem rejeição em check.rs:12363 para não-local). Ver G37-1 |
| P37.9.2 | TR+NeedsDrop+destrutor: relocate não dropa a fonte | §6.6, §8 | UNTESTED | nenhum teste `relocate(` com tipo `Drop` (rg tests: 6 arquivos, nenhum com destrutor) | |
| P37.2.10 | geração `drop<T>`, `copy<T>` (TypeOps) | §2, §3 | MISSING/STALE | `TypeOps<T>` e `copy<T>` não existem (rg); só `tn_move_<T>`/`tn_move_range_<T>` | spec §3 `TypeOps` e §2 `copy<T>` não implementados; §12 open "copy<T>" |
| P37.2.11 | relocate/range de `Vec<T>`/`SmallVec` (§8 run-pass) | §8 | UNTESTED | nenhum teste | |
| P37.2.12 | generated move para enum movível não-trivial | rev 7 | OK | `enum_relocation.tn` (tag-dispatch) | |

## 2. Diagnósticos

| Código | Spec | Emitido em | Teste | Veredicto |
|---|---|---|---|---|
| E3701 | §7 | check.rs:11020,12383; resolve stdlib.rs:1626 (texto) | relocation_non_movable, move_range_non_movable, enum_relocation_non_movable | OK |
| E3702 | §7 | nunca | — | DEFERRED (Phase 40) |
| E3703 | §7 | nunca | — | DEFERRED (sem sintaxe) |
| E3704 | §7 | nunca (E4101 em vez) | — | STALE |
| E4101 | (Ph.41) | check.rs:11010 | storage/relocate_range_non_movable | órfão da spec 37 (coberto em 41) |
| E4006 | (Ph.40) | check.rs:12372 | trusted/relocate_pinned.tn | fora |

## 3. Banner
| Afirmação | Veredicto |
|---|---|
| overlap-safe `tn_move_range_<T>` (rev 5) | verdadeira por leitura (items.rs:936); sem teste |
| `move_range` → E3701; `relocate_range` → E4101 | verdadeira (check.rs:11010-11020) |
| `relocate(x)` lowers a `Rvalue::Relocate`, memmove/glue | verdadeira |
| heap-backed handles (string, closures, slices, classes…) movem descritor bytewise | verdadeira para glue; mas `derive_relocation` de `Slice<Fixed>` diz ¬movable (inconsistência com a regra de glue) |
| "TypeProperties.movable reflects this derivation" | verdadeira (meta.rs:546-552) |
| "implemented today as `is_trivially_relocatable::<T>()`" | FALSA/STALE: `::` removido (E3510), a forma é `T.TriviallyRelocatable` |
| E3702/E3703 deferidos com dono | verdadeira (não emitidos) |
| "Done" | aceitável com ressalvas G37-1/G37-2 |

## 4. Design ↔ spec
- Design §29 (derivação) vs spec §5: `@fixed_after_pin` Movable condicionado a custom move na spec/§29, incondicional no código (ver P37.5.2).
- Design §38 `TypeOps` (drop/move/relocate/copy generated) vs spec §3: parcialmente implementado (só move). 
- Decisões OPEN §12: sintaxe custom move (aberta, sem código); `copy<T>` (aberta, sem código); estratégia relocate_range (fechada de fato por tipo — código assume); interação com Drop flags (aberta).
- Impacto dos achados cruzados: `narrow_rvalue_operands` oculta `MemCopy`/`Pin`/`Raw*`. Para 37: `relocate_range/move_range/drop_range` só existem em `trusted` com operandos `i64` (endereços) — sem obrigação de drop, logo o impacto em liveness/ownership é nulo para esses operandos; mas também significa que **nenhuma análise** pode implementar E3702 (uso/drop da fonte após `relocate_range`) enquanto os operandos de MemCopy forem invisíveis a liveness/ownership/access/alias (mir_init os vê, via rvalue_uses). `Rvalue::Relocate` NÃO é afetado (cfg.rs lista não o inclui; teste `narrow_shim_delegates_other_rvalues`). Escape analysis (hir/escape.rs:1097) trata `Relocate` visitando `value`.

## 5. Qualidade da spec
| Item | Nota | Falta |
|---|---|---|
| modelo de dados | 1 | `RelocationInfo` tem 5 campos na spec vs 3 reais; `TypeOps` inexistente |
| algoritmo | 1 | §5 não cobre containers (slice/optional/range), enum, distinct |
| exemplo trabalhado | 0 | nenhum |
| tabela de erros | 1 | E3704 stale, E4101/E4006 ausentes |
| interfaces | 1 | `generated_drop/move/relocate` não existem como funções |
| critérios | 1 | DoD §9.4 "no double-drop" sem teste |

## 6. Gaps candidatos
| Gap | Classe | Regra | Sev | Dono |
|---|---|---|---|---|
| G37-1: `relocate(<place não-local>)` pode duplicar drop (temp de Field marcado Move, campo-fonte ainda owned); sem diagnóstico | impl-defect | P37.6.6 | alta (miscompila: double drop) — UNVERIFIED, requer teste | mir/lower.rs:1912 lower_operand, check.rs:12363 |
| G37-2: `Slice<@fixed_address>`/Optional<slice> derivam ¬movable apesar de descritor heap | impl-defect | P37.6.4 | média | ty/meta.rs derive_relocation_inner |
| G37-3: nenhum teste de relocate com tipo Drop/NeedsDrop (no double-drop) nem overlap | test-missing | P37.2.8, P37.9.2 | média | 2026-11-01 |
| G37-4: E3702 dependente de operandos MemCopy visíveis às análises (narrow shim) | design-open | P37.7.1 | média | analyses/cfg.rs, Phase 40 |
| G37-5: spec §3/§7/§5 stale (TypeOps, E3704, pseudocódigo @fixed_after_pin) | spec-defect | vários | baixa | docs |
| G37-6: mensagem E3701 afirma "`@fixed_address` value" mesmo para causa indireta | impl-defect | P37.2.3 | baixa | ty/check.rs:12385 |
| G37-7 (**fechado**, rev 8, A37-07): `structural_attr_of` propaga `@fixed_after_pin` através de `Slice`/`OwnedSlice` (`const_.rs:121` só exclui `fixed_address`), então `Holder { items: Slice<P> }` reporta `FixedAfterPin = true` (verificado) enquanto `FixedAddress = false`, apesar de P37.6.4; decidir se a propagação deve parar na fatia | design-open | P37.6.4 | baixa | ty/const_.rs:84 + spec (fase 37) |
| G37-8 (**fechado como spec-defect**, rev 9, A37-08): P37.5.5 dizia `Movable = (valid custom move exists)` para um tipo `@fixed_after_pin`, o que tornava todo tipo nao-movivel e removia a unica fonte de `Movable` nao-trivial (o glue `tn_move`); a decisao do dono (2026-10-28) foi corrigir a spec: o `Movable` pre-pin segue a representacao inline e o custom move so e exigido numa relocacao pos-pin. P36.2.18 reescrito; nenhum codigo/teste mudou (o `movable=true` do caso comum e o comportamento correto). A borda de componente `@fixed_address` ficou como G37-9 | spec-defect | P37.5.5, P36.2.18 | media | docs/plans, ty/meta.rs:1132,1194 |
| G37-9 (**fechado**, A37-09): um tipo `@fixed_after_pin` com um componente (campo ou base distinct) `@fixed_address` reporta `Movable = true`: o ramo `@fixed_after_pin` de `derive_relocation_inner` retorna antes de inspecionar a representacao inline, entao `relocate` moveria um valor `@fixed_address`; P37.5.5 (rev 9) exige `Movable` por componente | impl-defect | P37.5.5, P37.6.4 | media | ty/meta.rs:1132,1194 |

## 7. Dados v2
- Mover banner (linhas 3–77) para `docs/status/phase-37.md`.
- Mapa: ty meta.rs (derive_relocation_of) → check.rs (relocate/move_range) → hir Expr::Relocate/MemCopy → mir Rvalue::Relocate/MemCopy{elem,moving} → analyses (mir_init vê tudo; demais via narrow) → codegen-c/llvm items.rs (glue) + body.rs.
- Falta criar: `has_custom_move/relocate` em RelocationInfo (se a sintaxe for adotada); `TypeOps`; teste de relocate com Drop; regra de place para `relocate`.
- Exemplo: `tests/typepack/relocation_move.tn` (Outer{a, Pinned}) → `tn_move_Outer` glue.
- Incógnitas: G37-1 exige spike (compilar `relocate(o.name)` com `string`).
