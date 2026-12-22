# Auditoria — Phase 06 MIR

## 0. Cabeçalho
- spec: `docs/plans/phase-06-mir.md`, Revision 3 (frozen). Banner: "Done — MIR with monomorphizing lowering, stable printer, and structural verifier landed (rev 3: `IndexSet` covers `Slice` for G22 store-back)."
- designs: `docs/DESIGN.md` (MIR/acesso/armazenamento), `docs/design/design-alignment.md` (não consultado em detalhe: sem item específico de MIR localizado por `rg "MIR"`).
- código verificado: `crates/mir/src/{data.rs (MirBody l.904, Rvalue l.144 ~100 variantes, Stmt l.767, Terminator l.854), lower.rs (FnBuilder, 4515 linhas), verify.rs, dump.rs, walk.rs, lib.rs}`; consumo em `crates/driver/src/pipeline.rs:1048-1054` (`mir::verify`).
- testes: `crates/mir/src/lib.rs` (11 `#[test]`: lowering 5 + verify 5+), `crates/driver/tests/mir_markers.rs`, todo o corpus `tests/**/*.tn` (indiretamente); `dump.rs` sem testes.

## 1. Inventário de regras

| ID | Regra | Fonte | Veredicto | Evidência | Nota |
|---|---|---|---|---|---|
| P06.3.1 | `Place{local, proj[]}` com `Projection` (Field/Index/ConstIndex/Deref/Downcast) | §3 | DEVIATES | `rg "Place\b|Projection" data.rs` sem tipo; operandos são só `LocalId` (`data.rs:Operand`), campos via `Rvalue::Field/MoveField/AccessRef{path}`, `Stmt::StoreField` | modelo de dados da spec não existe; é o ponto estrutural central |
| P06.3.2 | `Operand = Copy(Place)|Move(Place)|Const` | §3 | DEVIATES | `data.rs:Operand` (Copy(LocalId)/Move(LocalId)/Const) | |
| P06.3.3 | `Constant`: Int/UInt/Float/Bool/Char/Unit/Str | §3 | UNVERIFIED | `data.rs:Const` não lido em detalhe | |
| P06.3.4 | `Rvalue` ~10 variantes | §3 | STALE | `data.rs:Rvalue` ≈100 variantes (SIMD, Atomic, Raw*, Closure*, Interface*, Parallel*…) | spec cobre <10%; sem `Ref(Place,kind)` → `AccessRef`; `Discriminant` → `HasVariant/Is`; `Cast` → `Convert/Saturating/Wrapping/IntWrap…` |
| P06.3.5 | `Stmt`: Assign(Place,..), SetDiscriminant, Drop(Place), Alloc{place} | §3 | DEVIATES | `data.rs:Stmt` — `Assign(LocalId,Rvalue)`, `StoreField/StoreEnv/GlobalStore/StaticStore`, `Drop(LocalId)`, `DropIfFlag`, `RegionEnter/Exit`, `Parallel*`, `CancelCheck`; sem `SetDiscriminant` | |
| P06.3.6 | `Terminator` = Goto/Switch/Call/Return/Unreachable | §2/§3 | DEVIATES | `data.rs:Terminator` = Goto, Branch, Return, Unreachable; `Rvalue::Call` (chamada não é terminador) | sem Switch/SwitchInt |
| P06.3.7 | `MirBody{owner,arg_count,locals,blocks,access: Map,var_debug}` | §3 | DEVIATES | `data.rs:MirBody` (+`key`,`name`,`closure`,`capture_tys`,`has_env`,`ret`,`read_spans`); `access: Vec`; sem `var_debug` | |
| P06.3.8 | `LocalDecl{user,copy,mutable,...}`; flag `copy` §3.1 | §3.1 | DEVIATES | `data.rs:LocalDecl` sem `copy`/`user`/`mutable`; copyability calculada por `lower.rs:is_copy_ty` | |
| P06.4.1 | `build_mir(hir, cfg)`; `print`; `verify` | §4 | PARTIAL | `mir/src/lib.rs`, `dump.rs`, `verify.rs:verify`; consome HIR sem CFG separada | |
| P06.4.2 | Pós: todo `Place` tem tipo derivável | §4 | MISSING | sem verificação de tipos em `verify.rs` | |
| P06.4.3 | Pós: leitura entre `StorageLive` e `StorageDead` | §4/§5.6/§6.1 | MISSING | `rg "Stmt::StorageLive\(" crates` — nunca construído; só consumido como no-op (`codegen-c/src/body.rs:592`, analyses) | marcadores declarados, nunca emitidos |
| P06.4.4 | Pos: `AccessId` <=1 `EndAccess`; verificador sinaliza duplicata (E0602) | §4/§6.4/§7 | OK | `verify.rs` conta `AccessDecl.id` e reporta **E0602** para duplicata e para `ReadAccess`/`WriteAccess`/`EndAccess` com id nao declarado | `verify_rejects_a_duplicate_access_id`, `verify_rejects_an_undeclared_access_marker` |
| P06.5.1 | Alocação de locais: um por param/let/handle + temporários | §5.1 | OK | `lower.rs:lower_body` copia `function.body.locals`; `FnBuilder::temp` | `tests/**` indiretamente; sem teste dedicado |
| P06.5.2 | `place_of` central com asserções | §5.2 | MISSING | não existe; `access_base`/`access_typed_path` em lower.rs | sem asserções de tipo |
| P06.5.3 | Lowering de expressões (literal, binário, call, ctor, if/block, is, template, result, range) | §5.3 | OK | `lower.rs:lower_expr`; `tests/**` (corpus), `lib.rs:lowers_arithmetic/template_is_total` | |
| P06.5.4 | Atribuição de campo `Assign(Place{user,[Field]})` | §5.4 | OK (forma diferente) | `lower.rs:HirStmt::Assign` → `Stmt::StoreField` | |
| P06.5.5 | **Atribuição a alvo não-local/campo/global/static** (índice de array fixo, deref, campo de elemento) | §5.4 (omissa) | MISSING (silencioso) | `lower.rs:1417` `HirExpr::Index => { self.lower_expr(value); }` e `_ => {}`; em `lower_expr` `HirExpr::Assign` (l.4127-4160) sem `else`: **nem avalia o RHS**. `hir/src/lower.rs:3358-3405` só roteia `Slice`/`RawColumn` para `IndexSet` ("Any other base kind keeps its old behavior") | `a[i] = v` em `[T;N]` (e similares) é aceito pelo checker (`ty/check.rs:6968` não restringe) e a escrita é descartada. Ver §6 |
| P06.5.6 | Handles read/write: `Ref`+`ReadAccess`/`WriteAccess`, Deref | §5.5 | DEVIATES | `Rvalue::AccessRef`, `Rvalue::AccessIndexRef`; `register_access` | sem marcadores |
| P06.5.7 | `EndAccess` inserido por Fase 11 | §5.5 | UNVERIFIED | `rg "EndAccess("` nenhuma construção | |
| P06.5.8 | Marcadores de armazenamento no entry/exit | §5.6 | MISSING | ver P06.4.3 | |
| P06.5.9 | `Len`/`ReadElement` para `for…of` | §5.7 | OK | `data.rs:Len`, `ReadElement` l.634-635; `tests/**` for-of | |
| P06.5.10 | `IndexSet` para `for write … of` e `col.set` (rev 3) | §5.7 | OK | `data.rs:IndexSet` l.551; `hir/lower.rs:2390`; `tests/**` (`alloc_io_*`) | `driver/tests/codegen.rs:for_write_break_discards_current_element` |
| P06.5.11 | `Discriminant`/`Payload` para `if let`/`while let` | §5.7 | DEVIATES | `Rvalue::HasVariant`, `Is`, `Payload` (l.623-646); sem `Discriminant`/`SetDiscriminant` | |
| P06.5.12 | Dedicado `SwitchInt` para `match` (rev 2) | cabeçalho rev 2 | DEVIATES/STALE | `rg SwitchInt|Switch crates/mir` vazio; `match` reduz-se a cadeia `Branch` no HIR (`HirStmt` sem Match; `lower.rs` sem match) | banner/rev 2 afirma algo que não existe |
| P06.5.13 | Printer canônico estável | §5.8 | UNTESTED | `mir/src/dump.rs` (formato diferente do de §5.8: sem `StorageLive`); 0 testes em `dump.rs` | |
| P06.6.1 | Local declarado uma vez, com `StorageLive` | §6.1 | MISSING | ver P06.4.3 | |
| P06.6.2 | Projecoes type-consistent | §6.2 | PARTIAL | `verify_with_context` (E0601) confere pertinencia do campo em `Struct`/`Class` (cadeia `class_base`), indice de tupla e tipo do elemento em `Index`/`TupleField`; a igualdade do tipo do campo em instancia generica fica adiada (as tabelas entregues guardam o tipo declarado) e E0301 cobre o caso tipado | `verify_context_rejects_a_foreign_field`; `tn test tests` 1617 |
| P06.6.3 | `Move` só em locais não-copy | §6.3 | UNVERIFIED | `lower.rs:lower_operand(consume)`; sem verificação em `verify.rs` | |
| P06.6.4 | AccessId com exatamente um `AccessDecl` | §6.4 | OK | contagem em `verify` -> E0602 (declaracao duplicada e marcador sem declaracao) | `verify_rejects_a_duplicate_access_id`, `verify_rejects_an_undeclared_access_marker` |
| P06.6.5 | `Alloc` sobre locais | §6.5 | PARTIAL | `Stmt::Alloc{local,storage}` só aceita local por tipo | |
| P06.6.6 | `Switch` cases únicos | §6.6 | STALE | sem Switch | |
| P06.6.7 | Nenhum `Infer` no MIR | §6.7 | OK | `verify_with_context` resolve locais, retorno, capturas, operandos e os tipos de resultado dos rvalues que inspeciona; um `Infer` e **E9001** | `verify_context_rejects_an_inference_variable` |
| P06.8.* | Plano de testes: snapshots `--emit-mir`, round-trip/re-print | §8 | MISSING | só `driver/tests/mir_markers.rs` (conta `CancelCheck`); nenhum snapshot de dump | |
| P06.9.1 | MIR para todo corpo HIR | §9 | PARTIAL | `lower_body`; erros E2509/E9002 abortam parcialmente | |
| P06.9.3 | Verificador passa no corpus | §9 | OK | o driver roda `mir::verify_with_context` por corpo (pipeline) e `tn test tests` passa 1617 | `tn test tests` |
| P06.9.5 | `--emit-mir` determinístico | §9 | UNTESTED | `cli.rs:emit_mir`, ordens por `Vec`/`HashMap`? `read_spans: HashMap` em `MirBody` (iteração em dump precisa checar) | sem teste |

## 2. Diagnósticos

| Código | Spec | Emitido em | Teste | Veredicto |
|---|---|---|---|---|
| E0601 | "projection type mismatch" | `verify.rs` (pertinencia de campo/indice de tupla/tipo do elemento) | `verify_context_rejects_a_foreign_field` | OK |
| E0602 | duplicate access id | `verify.rs` | `verify_rejects_a_duplicate_access_id` | OK |
| E0603 | malformed aggregate/arity | `verify.rs` (shape de tupla/array/vetor e `MaybeCtor`) | `verify_context_rejects_a_wrong_tuple_arity` | OK |
| E9001 | invalid MIR (ICE) | `verify.rs` (local/bloco desconhecido, drop/escopo, `Infer`) | `verify_rejects_entry_out_of_range`, `verify_context_rejects_an_inference_variable` | OK |
| E0605 | — | aposentado (o structural usa E9001) | — | OK (substituido) |
| E0606/E0607 | — | aposentados (o structural usa E9001) | — | OK (substituido) |
| E9002 | — | `lower.rs:2756,2815` (bound method não resolvido) | nenhum | órfão, sem teste |
| E2509 | — | `lower.rs:1708,1715,1738,1774…` (partial move não suportado) | sob fase 28 | órfão em 06 (pertence a 28) |
| E0301 | — | `lower.rs:1289` (reuso do código de mismatch) | — | órfão |

## 3. Verificação do banner
| Afirmação | Veredicto | Evidência |
|---|---|---|
| "MIR with monomorphizing lowering" | verdadeira | `lower.rs` (subst, `BodyKey`, `instance_names`) |
| "stable printer" | não verificável (sem testes) | `dump.rs` |
| "structural verifier landed" | verdadeira porém mínima | `verify.rs` (167 linhas; sem tipos/storage/access) |
| rev 3 "`IndexSet` covers `Slice`" | verdadeira | `data.rs:551`, `hir/lower.rs:2390` |
| rev 2 "dedicated `SwitchInt`-based lowering for `match`" | **falsa** | sem `SwitchInt` no crate |
| "Destination/direct construction for `@fixed_address` (Phase 37/40) will extend" | não verificável | — |

## 4. Design ↔ spec
- A spec permanece no modelo de §3 (places/projections) e §5.6 (marcadores), que o código nunca adotou; as fases analíticas (9+) já operam sobre o modelo real (`AccessRef`, `AccessDecl{base,path}`), sem spec correspondente.
- §12 aberto "Payload distinto ou projeção": decidido no código (rvalue distinto). "Range layout": `Rvalue::Range` existe.
- `Terminator::Call` na spec vs `Rvalue::Call`: decisão tomada no código, não registrada.

## 5. Qualidade da spec
| Item | Nota | Falta |
|---|---|---|
| modelo de dados | 0 | descreve IR que não existe (places, 10 rvalues) |
| algoritmo por pass | 1 | §5 só esboça lowering; reduções HIR (match→if, while→loop) ausentes |
| exemplo trabalhado | 1 | só printer §5.8, formato divergente |
| tabela de erros | 1 | E0601-3,E9001 sem uso real |
| interfaces | 1 | `build_mir(hir,cfg)` sem cfg |
| critérios de aceite | 1 | DoD sem fixture de snapshot |

## 6. Gaps candidatos
| Gap | Classe | Regras | Sev. | Dono |
|---|---|---|---|---|
| Atribuição a `a[i]` (array fixo/outras bases não-Slice), deref etc. descartada silenciosamente; RHS nem avaliado em `HirExpr::Assign` | impl-defect | P06.5.5 | **alta** | mir/lower.rs:1417,4127 + hir/lower.rs:3358 (ou checker deve rejeitar) |
| Verificador não checa tipos, storage, access ids, Infer | impl-defect/spec-defect | P06.4.2-4, 6.* | média | mir/verify.rs |
| Marcadores StorageLive/Dead/ReadAccess/WriteAccess/EndAccess nunca emitidos | spec-defect (spec obsoleta) | 4.3, 5.5, 5.6 | média | spec 06 |
| Banner/rev 2 afirma `SwitchInt` inexistente | spec-defect | 5.12 | baixa | docs |
| Sem testes de printer/determinismo | test-missing | 5.13, 9.5 | média | mir/dump.rs, tests |
| E9002 sem teste; retorna `Const::Unit` silenciosamente após erro | test-missing | — | baixa | mir/lower.rs |
| `HirExpr::Error` vira `Const::Unit` sem diagnóstico (se alcançasse MIR) | impl-defect? | — | baixa | mir/lower.rs:4157 |
| Atribuição a `a[i]` com base **ponteiro/deref** (`Pinned::get()`, `raw_read`): a base não é um *place* (retorna valor/`read` view; P06.5.2 `place_of` não a define), então o checker rejeita o alvo com **E0305** desde 2026-10-20 — antes era o E9002 interno do lowering. O elemento indexado (`rows[0][j] = v`, qualquer profundidade) e o `write` param aninhado são lowered (2026-10-19). Resíduo encerrado: não há store correto a implementar, só o diagnóstico. | impl-defect | P06.5.5, P03.5.5b | baixa | ty/check.rs (`is_assignable_place`) |

## 7. Dados de conversão v2
- Mover para `docs/status/phase-06.md`: banner l.12-20 de rev 2/3 (prosa de status), "Implementation status" l.14.
- Reescrever §3 a partir de `mir/src/data.rs` (agrupar rvalues por família: scalar/aggregate/access/memory/SIMD/atomic/closure/interface/parallel); registrar decisões: chamada como Rvalue, ausência de Place, acesso por `AccessDecl{base,path}`.
- Mapa: lowering `mir/lower.rs:FnBuilder`; verificação `mir/verify.rs`; printer `mir/dump.rs`; walkers `mir/walk.rs`.
- Falta criar: verificação de tipos por `Rvalue`, `Infer`-free, unicidade de AccessDecl; decisão de rejeitar vs lowerar `HirStmt::Assign` com alvo `Index` de array fixo.
- Exemplo sugerido: `let a: [i32;3] = [1,2,3]; a[1] = 9; print(a[1]);` (deve imprimir 9; hoje provavelmente imprime 2) — spike para confirmar via `tn run`.
- Incógnitas: se o checker rejeita índice-escrita em `[T;N]` por outro caminho (não encontrado por `rg`); spike necessário.
