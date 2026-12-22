# Auditoria — Phase 40 Trusted Low-Level Operations + Pinning

## 0. Cabeçalho
- spec: `docs/plans/phase-40-trusted-low-level-pinning.md`, Revision 10 (frozen).
- banner (1ª frase): "**Done** (with recorded deferrals, below) — **increment 1**: `trusted function` declarations (free functions and methods) establish an audit boundary…"
- designs: `trusted-design-alignment.md`, `address-pinning-relocation.md` §13–§31, §53; `generic-type-infrastructure-ecs.md` §42–§44 (L1366+).
- código: `crates/ty/src/check.rs` (raw ops :10735-11075; `pin`/`unpin`/`relocate` :12240-12380; E4010 :6820; `same_address_expr` :11314; `is_direct_construction` :11349; lower_type Ptr/NonNull/Pinned :2136), `crates/resolve/src/lib.rs:93,102` (E4013/E4014), `crates/driver/src/pipeline.rs:745-770` (lint, E4015), `crates/analyses/src/cfg.rs:49 narrow_rvalue_operands`, `mir_init.rs:753` (cobertura ampla), `mir_ownership.rs:564`, `mir_access.rs:894`, `mir_liveness.rs:166`, `alias.rs:662`; MIR `Rvalue::{RawRead,RawWrite,PtrRead,PtrWrite,PtrOffset,Pin,MemCopy,SliceFromParts,IndexUnchecked,IntToPtr,PtrToInt}`.
- testes: `tests/trusted/*` (45 arquivos; ~24 compile-fail), `tests/storage/column_unchecked_trusted.tn`; Rust: `cfg.rs` unit `narrow_shim_hides_raw_ptr_operands` (AFIRMA o ocultamento).

## 1. Inventário de regras

| ID | Regra | Fonte | Veredicto | Evidência | Nota |
|---|---|---|---|---|---|
| P40.2.1 | `trusted function/method` = fronteira; sem blocos `trusted{}` | §2, §11.1 | OK | `trusted_depth` em check.rs; `trusted_budget.tn`; probe `trusted { }` → E0002 | |
| P40.4.1 | `raw_read/raw_write/raw_offset` só em trusted (E4001) | §4 | OK | check.rs:11036; `raw_requires_trusted.tn`, `ptr_requires_trusted.tn` | |
| P40.4.2 | `get_unchecked` fora de trusted = E4002 | §4 | OK | check.rs:12146; `unchecked_requires_trusted.tn` | |
| P40.4.3 | `raw_offset` escala por `T.Size` | banner inc.2 | OK | `raw_ops.tn`/`raw_memory.tn` | UNVERIFIED sem teste que afirma stride ≠ 1 em ambos backends |
| P40.4.4 | `Ptr<T>`/`NonNull<T>`, `.address()`, `from_address` trusted | inc.3 | OK | check.rs:10744; `ptr.tn`, `ptr_requires_trusted.tn` | |
| P40.4.5 | `NonNull` de nulo = E4004 | §4/§7 | PARTIAL | check.rs:10762/10867, só constante `0`/local não reatribuído (`nonnull_*.tn`, 7) | nulo dinâmico não detectado (inevitável); spec E4004 = "conversão inválida", reusado para nulo |
| P40.4.6 | `pin(move v)` requer `Movable`; `pin(T(..))` construção direta | §4, §5.5 | OK (corrigido 2026-10-21, A40-01) | check.rs:12293-12306 (E4003 só se `!movable && !direct`); `pin_fixed_address_live.tn`; `pin_use_after_move.tn` (E0801) | o `move` de `pin` já era aplicado; o resíduo era `RawWrite`/`PtrWrite` em corpo genérico (G40-1) |
| P40.4.7 | `unpin` proibido para `@fixed_after_pin` (E4011) / `@fixed_address` (E4005) | §4 | OK | check.rs:12341,12354; `unpin_fixed_after_pin.tn`, `unpin_fixed_address.tn` | |
| P40.4.8 | `unpin(move pinned)` consome o pin | §4 | **OK** (corrigido 2026-10-21, A40-01) | `unpin_use_after_move.tn` (compile-fail E0801): `let r = unpin(p); print(p.get().v)` | `unpin` já embrulha o handle em `Expr::Move`; o teste trava a regra |
| P40.4.9 | relocação de valor pinned = E4006 | §7 | OK | check.rs:12369 `contains_pinned`; `relocate_pinned.tn`; probe `relocate([pin(1),pin(2)])` → E4006 | só via `relocate(...)`; `move(p)` de Pinned não sondado (tipo `Pinned` não nomeável em struct, G40-4) |
| P40.4.10 | `@fixed_address` vivo não pode ser movido (E4010) | §7, §11.6 | PARTIAL | check.rs:8632-8643 (E4010 só no braço `ExprKind::Move`); `move_fixed_address.tn` | **G40-11**: só `move(f)` explícito é rejeitado; `let m = n`, argumento `move`, `return` de local, elemento de agregado e captura por valor são aceitos |
| P40.4.11 | `raw_move` ⇒ fonte morta | §3, §4 | DEVIATES | check.rs:10890-10930: `raw_copy`/`raw_move` só recebem `usize` (endereços); não há fonte a "matar"; E4005 para needs_drop | mesma semântica de `memmove`; spec desatualizada vs forma implementada |
| P40.4.12 | `raw_copy/raw_move` sobrepostos = E4008 | §7 | PARTIAL | check.rs:11314 `same_address_expr` (só mesma expr sintática); `raw_overlap.tn` | `a`/`a+1` ou intervalos parciais passam; raw_copy usa `memcpy`, `raw_move` `memmove` (UB para overlap de raw_copy) |
| P40.4.13 | `raw_*` em ZST = E4007 | §7 | PARTIAL | check.rs:11049 só em `raw_read/raw_write` (não `raw_offset`); `raw_zst.tn` | `raw_offset` de ZST, `raw_copy` com count/elem ZST, `from_raw_parts` ZST sem E4007 |
| P40.4.14 | `from_raw_parts`, `raw_slice_from_parts`, `from_ptr`, `assume_aligned` trusted | inc.5/7 | OK | check.rs:12246, 10934, 10798; `from_raw_parts.tn`, `ptr_cast_*.tn`, `assume_aligned_bad.tn` | |
| P40.4.15 | `assume_aligned` → `AlignedPtr<T,N>` | §11.9 deferral | STALE | check.rs:10838-10845 retorna `TyKind::AlignedPtr` (Phase 54 §2.11) | spec §11.9 / banner ainda dizem identidade `Ptr<T>`; deferral G14 já cumprida |
| P40.4.16 | `Layout` agregado | §3, §11.9 | DEFERRED | tests/layers/alloc_layout_validation.tn existe (fase 50) | STALE: Layout já usado em alloc (Phase 50); deferral para Phase 41 não reflete |
| P40.4.17 | `ValidHandle`/`Initialized<T>`/`MappedMemory<T>` | §2, §11.9 | DEFERRED | `rg` sem símbolo | listados em §2 "In scope" E §11.9 deferrals: contradição interna |
| P40.4.18 | `Pinned<T>` é um tipo nomeável | §3, §12 | OK | `check.rs:2377` lower_type → `TyKind::Pinned`; `resolve/prelude.rs` e `resolve/table.rs` incluem `Pinned` (rev 10); `tests/trusted/pinned_nameable.tn` (imprime `3`, duas backends) | §12 fechada: tipo distinto e nomeável (`write p: Pinned<Node>`), não só anotação |
| P40.5.1 | final stable storage escolhido antes do pin; sem promoção | §5.5, §6.8 | UNVERIFIED | `pin` sempre aloca (`tn_alloc`); sem análise | acaba trivial (E4012 não-evento) |
| P40.5.2 | drop de objeto inteiro só para `Live` | §5.6 | DEVIATES | probe q40e/u40d: `pin(R(7))` com `drop`: destrutor NUNCA roda (saída `1` sem `107`); `unpin(p)` → local também não é dropado | G40-2 |
| P40.6.1 | trusted não revoga pin/fixed-address; não permite double-drop | §4, §6.9 | **OK** (corrigido 2026-10-21, A40-01) | probe r40a hoje é **E0801**; análise de ownership vê o valor de `RawWrite`/`PtrWrite` em corpo genérico também | o raio de ação era o corpo genérico; `pin`/`unpin` e o corpo não genérico já consumiam |
| P40.7.1 | E4001 | §7 | OK | 10 sítios (check.rs); `raw_requires_trusted.tn` | |
| P40.7.2 | E4002 | §7 | OK | check.rs:11875,12146,12164 | |
| P40.7.3 | E4003 | §7 | OK | check.rs:10818,10828,12306; `assume_aligned_bad.tn`, `pin_fixed_address_live.tn` | |
| P40.7.4 | E4004 | §7 | OK | 7 sítios; `cast_invalid.tn`, `nonnull_*.tn`, `ptr_cast_*.tn` | |
| P40.7.5 | E4009 `trusted call` | §7, §11.9 | DEFERRED | nenhum emissor; `trusted f()` → E0002 genérico (probe) | forma não aceita (OK); banner declara |
| P40.7.6 | E4012 | §7 | DEFERRED (não-evento) | sem emissor | ver G40-5: `address_of(local)` retornado como `usize` é aceito |
| P40.7.7 | E4013/E4014 | §7 | OK | resolve/lib.rs:93,102; `deny_trusted.tn`, `trusted_budget.tn` | |
| P40.7.8 | E4015 / `tn lint trusted` | §7 | UNTESTED | pipeline.rs:745-770; nenhum `.tn`/teste Rust em crates/driver/tests (rg) | lint não tem diretiva `//@` |
| P40.8.1 | `--trusted-report` | §8 | OK | `trusted_report.tn` + `.expected` | |
| P40.8.2 | Diferenciais C vs LLVM para toda op raw | §9.4 | UNVERIFIED | `//@ run-pass` nos 20 run-pass; não verifiquei se o runner compara backends nem `raw_overlap`/`get_unchecked` bounds | |
| P40.8.3 | `Vec`-like em primitivas | §8 | OK | `vec_like.tn` | |
| P40.8.4 | contract/debug validation | §5.7 | DEFERRED | ausente | opcional |

## 2. Diagnósticos
| Código | Spec | Emitido | Teste | Veredicto |
|---|---|---|---|---|
| E4001–E4004 | §7 | check.rs (acima) | tests/trusted | OK |
| E4005 | §7 | check.rs:10904 (raw_copy needs_drop), 12341 (unpin fixed) | `unpin_fixed_address.tn` | OK p/ unpin; raw_copy needs_drop sem teste (UNTESTED) |
| E4006 | §7 | check.rs:12369 | `relocate_pinned.tn` | OK |
| E4007 | §7 | check.rs:11053 | `raw_zst.tn` | PARTIAL |
| E4008 | §7 | check.rs:10915 | `raw_overlap.tn` | PARTIAL |
| E4009, E4012 | §7 | — | — | DEFERRED/non-event |
| E4010 | §7 | check.rs:6820 | `move_fixed_address.tn` | OK |
| E4011 | §7 | check.rs:12354 | `unpin_fixed_after_pin.tn` | OK |
| E4013, E4014 | §7 | resolve/lib.rs | `deny_trusted.tn`, `trusted_budget.tn` | OK |
| E4015 | §7 | pipeline.rs:759,765 | — | UNTESTED |
| E4103 | — (fase 41) | check.rs:10966 | — | órfão desta fase |

## 3. Banner
| Afirmação | Veredicto |
|---|---|
| inc.1–3 raw read/write/offset, Ptr/NonNull | verdadeira |
| inc.4 `unpin` move o valor de volta; "`<pinned>.address()`" | parcial: `unpin` aceito sem consumir (u40a/u40b); destrutor não executa |
| inc.5 `raw_ptr_cast` → `from_ptr` | verdadeira |
| inc.7 "E4006 relocation of a pinned value" | verdadeira para `relocate(...)` |
| `assume_aligned` é identidade `Ptr<T>` (deferral AlignedPtr) | falsa (retorna `AlignedPtr`, Phase 54) |
| "`pin(v)` ... Pinned<T>" como tipo | falsa para nomeação (E0202) |
| "no raw cast is deferred" | verdadeira |
| E4012 "cannot arise: pin sempre heap" | verdadeira p/ pin; mas não cobre `address_of(stack)` |
| "Done" | contestável (G40-1/2) |

## 4. Design ↔ spec
- Spec §4 `ptr.raw_copy(dst, src, count)` com `ptr`; código: `T.raw_copy(addr,addr,n)` com 3 `usize`. DEVIATES (reconciliado só para `from_ptr`).
- Design trusted §10 (tipos que carregam invariante) vs deferral `ValidHandle/...`: spec §2 os lista "In scope" e §11.9 como adiados — contradição interna.
- Design address-pinning (valor `Live→Moved` / lifecycle) §5.5 spec: lifecycle Uninitialized→Live→Moved/Dropped não existe como estado; só `mir_init`.
- Abertos §12: `trusted call`, `trusted module`, capabilities, "Pinned distinct type": código assumiu `TyKind::Pinned` distinto (decisão tomada sem registro).

## 5. Impacto de `narrow_rvalue_operands` (pedido)
`cfg.rs:49` devolve vazio para `RawRead/RawWrite/IndexUnchecked/IntToPtr/PtrToInt/PtrRead/PtrWrite/PtrOffset/Pin/MemCopy/SliceFromParts`. Consumidores: `mir_ownership.rs:564` (moves), `mir_access.rs:894` (read/write/move), `mir_liveness.rs:166`, `alias.rs:662`. `mir_init.rs` usa cobertura completa (`rvalue_uses`), portanto init é visto, mas **moves, acessos e usos de liveness não**.

| Operação | Efeito semântico invisível | Probe (tn run, scratchpad) | Resultado |
|---|---|---|---|
| `pin(r)` | `r` movido para o armazenamento pinned | `let p = pin(r); print(r.v)` (q40g); `let q=r; pin(r)` (s40d); `pin(r)` 2× (s40c); `let a=x; pin(x)` (s40b) | aceitos silenciosamente. Controle: `let q=r; print(r.v)` → E0801 "use of moved value" |
| `pin(x)` com `x: read R` | move de parâmetro read | s40a | aceito |
| `R.raw_write(addr, r)` / `p.raw_write(r)` | `r` movido para memória | r40a, r40c | aceitos; `r` usado depois e dropado 2× (`107107`) → double-drop/free para tipos com recursos |
| `PtrRead`/`raw_read` de needs_drop | duplica posse | r40b | duas cópias sem checagem de posse (nenhum drop das cópias: vazamento) |
| `MemCopy` / `SliceFromParts` | aliasing e escrita via endereço | não sondado | access/alias cegos (por desenho: operandos são `usize`) |

Escape analysis (só `Rvalue::Call` com corpo): `address_of(x)` retornado como `usize` e relido em outro frame (t40b) é aceito e lê lixo (`5`); sem E4012 equivalente. Ptr/pin não são rastreados por escape.
Conclusão: o shim é a causa direta de G40-1; spec §6.3/§4 ("trusted não permite double-drop/use-after-move por operações tipadas") é violada por `raw_write`/`pin`, que são operações tipadas no sentido ordinário. O ocultamento foi escolhido para "não mudar comportamento" (cfg.rs:46-48) e o teste unitário o cristaliza; widening é "spec change" (comentário em mir_ownership.rs:563).

## 6. Gaps candidatos
| Gap | Classe | Regra | Sev | Dono |
|---|---|---|---|---|
| G40-1: `pin(v)`, `raw_write(addr, v)`, `unpin(p)` não movem o operando: use-after-move aceito, double-drop | impl-defect — **corrigido 2026-10-21 (A40-01)** | P40.4.6/4.8/6.1 | **alta** (aceita silenciosamente; double-drop com `drop`) | `analyses/cfg.rs:narrow_rvalue_operands` (já ampliado em `e8b7467`); resíduo em `mir/lower.rs`: `RawWrite`/`PtrWrite` só consumiam em corpo não genérico — agora `lower_stored_value` consome place owned em qualquer corpo e lê binding `read`/`write`; probe A40-01 `accepts` → `rejects:E0801` |
| G40-2: destrutor de valor pinned/unpinned nunca roda (`pin(R(7))` e `unpin`) | impl-defect | P40.5.2 | **alta** (vazamento/destrutor omitido) | mir lower / codegen drop de `Pinned<T>` |
| G40-3: sem teste de drop/move interagindo com pin, raw_write | test-missing | P40.5.2/6.1 | média | tests/trusted |
| G40-4: `Pinned<T>` não nomeável (E0202) | impl-defect | P40.4.18 | média | resolve prelude.rs:208/table.rs:308 |
| G40-5: `address_of(local)` escapa como `usize`; sem diagnóstico | design-open | P40.7.6 | média | ty/analyses |
| G40-6: E4008 só sintático; `raw_copy`=memcpy com intervalos sobrepostos | impl-defect | P40.4.12 | **alta** | ty check.rs:11314 |
| G40-7: E4007 cobre só raw_read/raw_write | impl-defect | P40.4.13 | baixa | ty check.rs:11049 |
| G40-8: E4015/`tn lint` sem teste; raw_copy needs_drop (E4005) sem teste | test-missing | P40.7.8 | baixa | driver tests |
| G40-10: `raw_copy`/`raw_read` de elemento `@fixed_address`/Pinned aceitos sem diagnóstico (probes f1x/f2x; só `move_range` dá E3701), contra design address-pinning §53/inv.31 "raw relocation must reject FixedAddress/Pinned" | impl-defect | P40.6.1 | **alta** (aceita silenciosamente; duplica/realoca valor de endereço fixo) | ty check.rs:10890-10930 (raw_copy), :11036 (raw_read) |
| G40-9: spec stale: AlignedPtr, Layout, raw_copy forma, §2×§11.9 | spec-defect | P40.4.15—17 | baixa | docs |
| G40-11: consumo implícito de valor `@fixed_address` aceito: `let m = n`, argumento de parâmetro `move`, `return` de local, elemento de tupla/struct/array e captura por valor de closure não passam por E4010; o receptor `move self` (extensão, default e inerente/overload) segue a mesma regra | impl-defect | P40.4.10 / design §13 | **alta** | ty/check.rs (E4010 só em `ExprKind::Move`; as demais posições de consumo e o receptor não consultam `FixedAddress`) |
| G40-12: qualidade do **E0801** de uso após um receptor `move self` num tipo não-`Copyable`: o diagnóstico aponta para a declaração `let s = ...` (span do local) e nomeia o local MIR (`%0`) em vez do call site `s.take()`; a regra é a certa, mas span/label não localizam o consumo | impl-defect (diagnostic quality) | P40.4.10 / fase 08 E0801 | baixa | analyses/mir_ownership.rs (`moved_error`/`read_base_only` usam `local_span` e `%{local}`; o MIR não guarda o span do uso) |
| G40-13 (**fechado**, rev 11, A40-13): `unpin` checa só o atributo próprio (`check.rs:16218`), não a propriedade `T.FixedAfterPin`; `struct H { p: P }` com `P` `@fixed_after_pin` aceita `pin`+`unpin` embora `H.FixedAfterPin = true` (P40.4.7) | impl-defect | P40.4.7 | média | ty/check.rs:16218 |
| G40-14 (**fechado**, A40-14): E4005 (`unpin`) checa so o atributo proprio `@fixed_address` do tipo do valor, nao a propriedade estrutural `T.FixedAddress`; `struct H { f: F }` com `F` `@fixed_address` e aceito em `pin` por construcao direta e depois despinado, embora um valor `@fixed_address` nunca possa voltar a ser livremente movel (P40.4.7). Simetrico ao G40-13, que a rev 11 corrigiu so para E4011 | impl-defect | P40.4.7 | media | ty/check.rs E4005 |

## 7. Qualidade da spec
| item | 0-2 | falta |
|---|---|---|
| modelo de dados | 1 | `Pinned`, `Layout`, `AlignedPtr` descritos mas implementação diverge |
| algoritmo | 1 | lifecycle de pin e drop de Pinned sem especificar `Live→Dropped` de `Pinned<T>` |
| exemplo trabalhado | 0 | nenhum |
| tabela de erros | 1 | E4003/E4004/E4005 sobrecarregados |
| interfaces | 1 | stale (raw_copy, assume_aligned) |
| critérios | 1 | DoD §9.4 diferencial não verificável por script |

## 8. Dados v2
- Banner (linhas 3–81) → `docs/status/phase-40.md`.
- Mapa: parser (`trusted`) → resolve `res.trusted` → ty check.rs trusted_depth → hir lower → mir `Rvalue::{Raw*,Ptr*,Pin,MemCopy}` → analyses (mir_init amplo; ownership/access/liveness/alias estreitos) → codegen C/LLVM.
- Falta criar: operandos de Pin/RawWrite/PtrWrite/MemCopy visíveis a ownership (move); drop glue de `Pinned<T>`; resolve de `Pinned`.
- Exemplo sugerido: `tests/trusted/pinned.tn` + variante com `R implements ops.Drop`.
- Incógnitas: ownership model de `Pinned<T>` (handle copiável — `let q = p` copia, u40c) vs "move pinned" da spec: qual vence?
- Sem auditar: bounds de `get_unchecked`/`IndexUnchecked` em LLVM, diferencial C/LLVM, `IntToPtr/PtrToInt`.
