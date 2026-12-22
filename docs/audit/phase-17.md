# Auditoria — Phase 17 Closures

## 0. Cabeçalho
- spec: `docs/plans/phase-17-closures.md`, Revision 3 (frozen). Banner: "Implementation status: Partial — capture kinds (`ByCopy`/`ByMove`/`ByRead`/`ByWrite`), heap environments, thunks, non-escaping by-reference captures, and the transitive escape rule are implemented; **E1701** ... is reserved as an internal invariant and is not reported."
- designs: `docs/DESIGN.md` (closures como teste integrado, "design §37" citado na spec), `docs/design/design-adjust.md` (ver `design-design-adjust-g4.md`).
- código: `crates/hir/src/escape.rs` (`closure_escape_scan`, `capture_usage`), `crates/hir/src/lower.rs:lower_closure` (l.~780-900), `crates/hir/src/data.rs` (`CaptureMeta`/captures), `crates/mir/src/lower.rs` (`HirExpr::Closure` → `Rvalue::ClosureCtor`, l.3977), `crates/mir/src/data.rs` (`ClosureCtor`, `EnvLoad`, `EnvAddr`), backends (`emit_drop_value` `TyKind::Func`).
- testes: `tests/closures/*.tn` (5, todos run-pass), `tests/access/closure_call_*.tn` (4), `crates/driver/tests/codegen.rs::closures_make_counter`, `closure_capture_through_escaping_closure`, `closure_captures_string`.

## 1. Inventário de regras
| ID | Regra | Fonte | Veredicto | Evidência | Nota |
|---|---|---|---|---|---|
| P17.3.u1 | `CaptureKind = ByCopy|ByMove|ByRead|ByWrite` | §3 | DEVIATES | `CaptureMeta{ty,by_move,by_ref}` em `hir/lower.rs:~850`; só 3 estados (copy / move / ref); ByRead≡ByWrite | spec vs dado: não há enum; `by_ref` cobre read e write |
| P17.3.u2 | `Capture{kind,source,ty}` | §3 | PARTIAL | `Capture` em `hir/data.rs` com `source`, `by_move`, `by_ref` | idem |
| P17.3.u3 | `ClosureValue={fn, env}`; thunk recebe env primeiro | §3,§5.4,§11.3 | OK | `Rvalue::ClosureCtor` doc `{ fn_ptr, env_ptr }`; `Rvalue::CallClosure`; `tests/closures/make_counter.tn` | |
| P17.4.u1 | `capture_kinds`/`build_env_type`/`lower_closures`/`verify_escapes` | §4 | DEVIATES | Não existem; lógica inline em `lower_closure` | `verify_escapes` inexistente (ver E1701) |
| P17.5.1 | free(closure)=used\declared\params | §5.1 | OK | `collect_free_block` (hir/lower.rs); `by_ref_capture.tn` | sem teste de closure aninhada |
| P17.5.2a | Só-leitura Copy → ByCopy | §5.2 | OK | `lower_closure`: `(!copy,false)` → copy; `tests/closures/arrow_expression_body.tn` (`k`) | |
| P17.5.2b | Só-leitura não-Copy, não-escapa → ByRead | §5.2 | OK | `!escapes && (mutated||!copy)` → by_ref; `by_ref_capture.tn` (`big`) | |
| P17.5.2c | Só-leitura não-Copy, escapa → ByMove | §5.2 | OK | `(!copy,false)` → by_move; `capture_through_escaping_closure.tn` | |
| P17.5.2d | Mutado, escapa → ByMove | §5.2 | DEVIATES | Para tipo Copy mutado e escapando o código usa **ByCopy** (cópia no env), não move; spec §5.6 diz "`ByMove`" para `count` | semanticamente equivalente (env é dono); nome diverge |
| P17.5.2e | Movido/consumido no corpo → ByMove | §5.2 | OK | `capture_usage` → `moved` → by_move; `Operand::Move(cap.source)` em `mir/lower.rs:3987` | sem `.tn` dedicado a move-capture |
| P17.5.2f | Escape = classificação Phase 14 + regra transitiva (fixpoint) | §5.2 rev 3 | PARTIAL | `closure_escape_scan` (escape.rs:~605 fixpoint); `capture_through_escaping_closure.tn` | classificação é **HIR/AST-local** (let-bound + só callee), não a da Phase 14 MIR; walker tem lacunas (ver §6) |
| P17.5.3 | Env: ByCopy copia; ByMove move+limpa obrigação; ByRead/Write guarda ref | §5.3 | OK | `mir/lower.rs:3977-4000` (`AddressOf` / `Move` / `Copy`); unit `moved_closure_is_not_dropped` (mir_drops) | |
| P17.5.4 | Thunk liga nomes capturados ao env (deref p/ ref) | §5.4 | OK | `Rvalue::EnvLoad{by_ref}` / `EnvAddr` | |
| P17.5.5 | Escapa + ByRead/Write → E1701 | §5.5,§7 | OK | `analyses::mir_verify::verify_escaping_closure_captures` usa o escape da Fase 14 e os `EnvLoad`/`EnvAddr` by-ref do corpo da closure; `debug_assert!` tautológico removido (A17-03, 2026-10-29) | unit `a_by_ref_capture_in_an_escaping_closure_is_e1701`, `a_non_escaping_by_ref_capture_is_not_reported` |
| P17.5.6 | `makeCounter` persiste estado | §5.6,§9.1 | OK | `tests/closures/make_counter.tn`; `codegen.rs::closures_make_counter` | |
| P17.6.1 | Todo capture tem exatamente um kind | §6.1 | OK | `capture_metas` única por def (`capture_order.any(...)` dedupe) | sem teste |
| P17.6.2 | Closure escapante sem ByRead/ByWrite | §6.2 | PARTIAL | por construção em `lower_closure`; correção depende de `closure_escape_scan` | lacunas do scan (§6) |
| P17.6.3 | Env contém exatamente as free vars | §6.3 | UNTESTED | `capture_metas` | |
| P17.6.4 | ByMove limpa flag da fonte | §6.4 | OK | `Operand::Move` ⇒ `moves` em `elaborate_with`; unit `moved_closure_is_not_dropped` | |
| P17.6.6 | Env determinístico (owned) | §6.6 | PARTIAL | `TyKind::Func` drop = `tn_dealloc(env)` (C `body.rs:2722`) que é nop; env é GC | **não dropa os campos capturados** (ver §6) |
| P17.7.E1702 | Capturas conflitantes → E1702 | §7 | MISSING | nenhum `rg E1702` em `crates`/`tests` | declarado, nunca emitido; forma-fonte aceita sem diagnóstico |
| P17.7.n1 | E1701 inclui NOTE sugerindo `move`/managed | §7 | MISSING | E1701 não emitido | spec contraditória: "reserved, not emitted" + "includes a NOTE" |
| P17.8.u1 | Teste: closures aninhadas | §8 | MISSING | só 5 arquivos em `tests/closures`, nenhum aninhado | |
| P17.8.u2 | Teste: capture de Copy | §8 | OK | `arrow_expression_body.tn` | |
| P17.8.u3 | Teste: read capture não-escapante | §8 | OK | `by_ref_capture.tn` | |
| P17.8.u4 | Teste: transitivo | §8 | OK | `capture_through_escaping_closure.tn` | única forma: callee dentro de closure retornada |
| P17.8.u5 | invariante assert em lowering | §8 | OK | O assert tautológico foi substituído pelo verificador MIR (A17-03, 2026-10-29) | unit `mir_verify` |
| P17.8.u6 | differential C/LLVM | §8,§9.4 | OK | `driver/tests/codegen.rs` (`closures_make_counter` etc. rodam ambos) | |
| P17.11.4 | Capturas de campo parcial: só local inteiro | §11.4 | UNVERIFIED | `collect_free_block` por DefId do local | closure que usa `s.a` captura `s` inteiro; Phase 28 não revê |

## 2. Diagnósticos
| Código | Spec | Emitido em | Teste | Veredicto |
|---|---|---|---|---|
| E1701 | §5.5,§7 (reservado) | verifier `analyses/src/mir_verify.rs` (só em violação do invariante; nenhum programa válido) | unit `mir_verify` | OK (safety net; reservado para programas válidos) |
| E1702 | §7 | nunca | nenhum | MISSING |

## 3. Banner
| Afirmação | Veredicto | Evidência |
|---|---|---|
| capture kinds ByCopy/ByMove/ByRead/ByWrite implementados | PARCIAL | só 3 representações, ver P17.3.u1 |
| heap environments | VERDADEIRA | `ClosureCtor` aloca env |
| thunks | VERDADEIRA | EnvLoad no corpo do closure |
| non-escaping by-reference | VERDADEIRA | `by_ref_capture.tn` |
| transitive escape rule | VERDADEIRA com ressalvas | escape.rs fixpoint; lacunas de walker |
| E1701 reservado, não reportado | VERDADEIRA | rg |
| rev 2 "LLVM silently dropping unit-returning closure calls fixed" | UNVERIFIED | sem teste dedicado (`arrow_expression_body.tn` `announce()` cobre) |

## 4. Design ↔ spec
- Spec §5.2 "Escaping is determined by Phase 14's classification" ≠ implementação: HIR escape scan sintático (`closure_escape_scan`), sem usar `mir_escape`. `mir_storage_boundary.rs:22` comenta o invariante E1701 mas depende do mesmo scan.
- Spec §3 prevê E1702; nenhum design/código; decisão aberta (o que é "read e write da mesma fonte" já que write subsume).
- Spec §5.6 diz `count` "Heap + Owned" — código: env GC (`tn_gc_alloc`), sem classificação Phase 15.
- §2 "Moving GC interaction" fora de escopo; ok.

## 5. Qualidade da spec
| Item | Nota | Falta |
|---|---|---|
| modelo de dados | 1 | `CaptureKind` enum inexistente no código |
| algoritmo | 1 | critério de escape (forma-fonte exata) não especificado; só prosa de rev 3 |
| exemplo trabalhado | 1 | `makeCounter` sem MIR/C esperado |
| tabela de erros | 0 | E1701 "reservado" e "inclui NOTE"; E1702 sem gatilho definido |
| interfaces | 1 | funções §4 inexistentes |
| critérios de aceite | 2 | |

## 6. Gaps candidatos
| Gap | Classe | Regra | Sev. | Dono |
|---|---|---|---|---|
| Destrutores de valores capturados por movimento nunca rodam quando o closure é dropado: `emit_drop_value` `TyKind::Func` só `tn_dealloc(env)`; o tipo `Func` apaga o layout do env (`codegen-c/body.rs:2722`, `codegen-llvm/body.rs:~4695`) | impl-defect | P17.6.6 | alta | codegen-c/llvm + ty (env type) |
| `closure_escape_scan.scan_stmt` ignora `TaskScope`/`Spawn` (`_ => {}`, escape.rs:~350); um closure let-bound usado dentro de `spawn{}` não é visto → pode permanecer by-ref e ser executado fora do quadro | impl-defect | P17.5.2f | alta (silencioso, dangling) | hir |
| (**fechado**, A17-03) `debug_assert!` do E1701 é tautológico e some em release; nenhum verificador MIR de "frame-address em closure escapante" | impl-defect | P17.5.5 | média | hir/analyses |
| Candidato só se `let f = closure` direto; closure em campo/param/ternário é conservador (ok), mas uso por `Await` (`expr_children` `_ => {}`) não é varrido | impl-defect | P17.5.2f | baixa | hir |
| E1702 nunca emitido; semântica indefinida | spec-defect | P17.7.E1702 | baixa | spec |
| Sem teste de closures aninhadas / move-capture / capturar `write` param | test-missing | P17.8.u1 | média | 2026-11-01 |
| Captura de campo (`s.a`) captura `s` inteiro silenciosamente | design-open | P17.11.4 | média | phase 28 |

## 7. Dados de conversão v2
- Mover para `docs/status/phase-17.md`: banner rev 2/3 narrativo (l.3-20).
- Mapa de código: free vars `hir::lower::collect_free_block`; uso `hir::escape::capture_usage`; escape `closure_escape_scan`; kinds `lower_closure`; env `Rvalue::ClosureCtor`/`EnvLoad`/`EnvAddr` (`mir/data.rs`); drop `emit_drop_value(TyKind::Func)`.
- Falta criar: tipo de env por closure acessível ao drop (para glue de campos), verificador MIR de invariantes de captura, enum `CaptureKind` (opcional).
- Exemplo: `tests/closures/capture_through_escaping_closure.tn` (HIR captures → `ClosureCtor{captures:[Move]}` → C env struct).
- Incógnita: como o glue de drop do closure obtém o layout do env se `Func` é apagado (vtable de drop no env?) — spike.
